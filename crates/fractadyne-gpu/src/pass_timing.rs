//! The GPU timing around the live passes: the iterate pass's timestamp ring, the pass clock and its readings, the witness stamp, and the counter readback (`CounterRead` and its `pump`).

use super::*;

/// GPU-timestamp capture around the LIVE `iterate_pass`, so the app can size deep frames against what
/// the iterate ACTUALLY costs on this GPU at this view.
///
/// Every cheaper proxy was tried and is wrong. A wall-clock frame interval is dominated by repaint
/// scheduling (~420 ms here regardless of frame size). CPU time around the offscreen `render_iter` is
/// ~440 ms of fixed per-call overhead. And the offscreen `render_export` pass — even timestamped — runs
/// ~25× slower per step than the live pass, so it under-reads the rate and shrinks the view to a
/// postage stamp. Only the live pass measures the live pass.
///
/// The result lands two frames late (record → submit → map), which is fine: the budget it feeds is a
/// slow-moving control, and until it arrives the frame uses the tiny bootstrap budget.
pub(crate) struct IterTiming {
    pub(crate) qs: wgpu::QuerySet,
    /// `resolve_query_set` target (QUERY_RESOLVE | COPY_SRC), then copied into `read`.
    pub(crate) resolve: wgpu::Buffer,
    /// MAP_READ staging copy: two u64 ticks.
    pub(crate) read: wgpu::Buffer,
    /// Nominal step count of the pass currently being timed, captured when the timestamps were
    /// recorded and published back together with the milliseconds. The app cannot pair these
    /// itself: the readback lands 2-3 frames later, and during a tiled settle a fresh dispatch
    /// goes out every frame, so a single app-side "last steps" slot is always describing a LATER
    /// tile than the one the timing measured. Every reading was then priced against the wrong
    /// (usually smaller, clamped-edge) tile and discarded as undersized, which froze the budget.
    pub(crate) steps: u64,
    /// [`MandelbrotParams::pass_frame`] of the frame that recorded the timed pass, published with
    /// the reading so the app can hold it against that frame's CPU-side completion window.
    pub(crate) frame: u64,
    /// The app's clock (µs) when the timer was armed — after one poll, before the frame's submit —
    /// published with the reading: the start of the app's CPU-side window for this pass (0 = none).
    pub(crate) armed_us: u64,
    /// The timed pass's [`Provenance`], published with the reading.
    pub(crate) prov: Provenance,
    pub(crate) state: TimingState,
    /// `map_async` outcome for the in-flight readback, written by the callback thread:
    /// [`MAP_PENDING`] / [`MAP_OK`] / [`MAP_ERR`]. Distinguishing error from pending is what lets a
    /// failed map RESET the machine to `Idle` instead of stranding it in `Mapping` forever (the old
    /// `AtomicBool` recorded only success, so an error looked identical to "not ready yet").
    status: Arc<std::sync::atomic::AtomicU8>,
    /// Consecutive map failures — only to rate-limit the diagnostic; the machine recovers regardless.
    fails: u32,
}

/// The iterate timers each view keeps ([`MandelbrotParams::timer_slots`] of them may be armed): a
/// reading lands two frames after its pass, so three cover a pass every frame.
pub const TIMER_RING: usize = 3;

/// `IterTiming`/`CounterRead` `map_async` status codes (see [`IterTiming::status`]).
const MAP_PENDING: u8 = 0;
const MAP_OK: u8 = 1;
const MAP_ERR: u8 = 2;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum TimingState {
    /// Nothing in flight — the next iterate may bracket itself with timestamps.
    Idle,
    /// Timestamps written + resolved into `read`; the encoder has not been submitted yet.
    Recorded,
    /// `map_async` issued; waiting for the callback.
    Mapping,
    /// Mapped and read to publish: a slot of the iterate timer's ring ([`MandelbrotParams::timer_slots`])
    /// waits here when another finished first, since the app drains one reading a frame.
    Ready,
}

impl IterTiming {
    pub(crate) fn new(device: &wgpu::Device) -> Option<Self> {
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        let buf = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        Some(Self {
            qs: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("fractadyne.iterate_ts"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolve: buf(
                "fractadyne.iterate_ts.resolve",
                wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            ),
            read: buf(
                "fractadyne.iterate_ts.read",
                wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            ),
            steps: 0,
            frame: 0,
            armed_us: 0,
            prov: Provenance::default(),
            state: TimingState::Idle,
            status: Arc::new(std::sync::atomic::AtomicU8::new(MAP_PENDING)),
            fails: 0,
        })
    }

    /// Advance the readback state machine and publish a finished reading (ms, f64 bits, into `out`,
    /// its count, frame, arming stamp and provenance first). Called once per `prepare`, before the
    /// pass is (re)recorded: [`Self::advance`] then [`Self::publish`].
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn pump(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_steps: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_frame: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_armed: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_prov: Option<&ProvenanceSink>,
    ) {
        if self.state == TimingState::Mapping {
            let _ = device.poll(wgpu::Maintain::Poll);
        }
        self.advance();
        self.publish(queue, out, out_steps, out_frame, out_armed, out_prov);
    }

    /// Move the readback on: a recorded pass's copy is in the queue now, so its `map_async` is issued;
    /// a finished map is `Ready` to publish; a failed one recovers to `Idle`. (Polling the device is
    /// the caller's, once for every timer it advances.)
    pub(crate) fn advance(&mut self) {
        use std::sync::atomic::Ordering::SeqCst;
        match self.state {
            // The encoder that wrote these timestamps was submitted after last frame's `prepare`
            // returned, so the copy is queued now and `map_async` can be issued against it.
            TimingState::Recorded => {
                self.status.store(MAP_PENDING, SeqCst);
                let status = self.status.clone();
                self.read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                    status.store(if r.is_ok() { MAP_OK } else { MAP_ERR }, SeqCst);
                });
                self.state = TimingState::Mapping;
            }
            TimingState::Mapping => match self.status.load(SeqCst) {
                MAP_OK => {
                    self.fails = 0;
                    self.state = TimingState::Ready;
                }
                // Map failed: the buffer is NOT mapped, so do not read or unmap it — just
                // recover to Idle and let the next frame re-arm. Without this the machine used
                // to sit in Mapping forever, silently killing adaptive iterate timing.
                MAP_ERR => {
                    self.fails += 1;
                    if self.fails == 1 || self.fails.is_multiple_of(600) {
                        eprintln!(
                            "[fd-gpu] iterate-timing readback map failed ({} in a row) — skipping this reading",
                            self.fails
                        );
                    }
                    self.state = TimingState::Idle;
                }
                _ => {} // still pending — keep polling next frame
            },
            TimingState::Idle | TimingState::Ready => {}
        }
    }

    /// Publish a `Ready` reading into the sinks and free the slot.
    pub(crate) fn publish(
        &mut self,
        queue: &wgpu::Queue,
        out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_steps: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_frame: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_armed: Option<&Arc<std::sync::atomic::AtomicU64>>,
        out_prov: Option<&ProvenanceSink>,
    ) {
        use std::sync::atomic::Ordering::SeqCst;
        if self.state != TimingState::Ready {
            return;
        }
        {
            let data = self.read.slice(..).get_mapped_range();
            let ticks: [u64; 2] = bytemuck::pod_read_unaligned(&data[..16]);
            let ns = ticks[1].saturating_sub(ticks[0]) as f64 * queue.get_timestamp_period() as f64;
            // Steps FIRST: the app treats a non-zero `iterate_ms` as "a reading is
            // ready" and reads the paired count in the same breath, so publishing the
            // time first would expose one frame's timing against the previous count.
            if let Some(o) = out_prov {
                if let Ok(mut g) = o.lock() {
                    *g = self.prov;
                }
            }
            if let Some(o) = out_steps {
                o.store(self.steps, SeqCst);
            }
            if let Some(o) = out_frame {
                o.store(self.frame, SeqCst);
            }
            if let Some(o) = out_armed {
                o.store(self.armed_us, SeqCst);
            }
            if let Some(o) = out {
                o.store((ns / 1.0e6).to_bits(), SeqCst);
            }
        }
        self.read.unmap();
        self.state = TimingState::Idle;
    }
}

/// The timing witness's arming stamp: poll once, so a completion callback for work that has
/// already finished runs (and stamps its time) before this moment, then read the app's clock.
/// Called only on the frames the pricer's timer arms (about one in three); 0 without a clock.
pub(crate) fn witness_stamp(device: &wgpu::Device, now_us: Option<fn() -> u64>) -> u64 {
    now_us.map_or(0, |now| {
        let _ = device.poll(wgpu::Maintain::Poll);
        now()
    })
}

/// One live pass timed by the diagnostic PASS CLOCK (see [`PassClock`]).
///
/// Times are absolute GPU nanoseconds (timestamp ticks × the queue's period) on this queue's
/// clock, so consecutive readings can be laid end to end: a pass whose `t0` falls before the
/// previous pass's `t1` began before that one finished.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PassClockReading {
    /// [`MandelbrotParams::pass_frame`] of the frame that recorded the pass.
    pub frame: u64,
    /// The iteration range of a chunked pass (`None` = a whole-frame or tile iterate).
    pub chunk: Option<[u32; 2]>,
    /// A scissored settle tile rather than the whole frame.
    pub tiled: bool,
    /// The pass's nominal step count ([`MandelbrotParams::nominal_steps`]).
    pub steps: u64,
    /// The pricer's own timer was armed on this pass, so the app's budget saw THIS reading.
    pub priced: bool,
    /// Iterate pass begin / end, GPU ns.
    pub t0: f64,
    pub t1: f64,
    /// The chunked frame's resolve pass begin / end, GPU ns (both 0 on an unchunked frame).
    pub r0: f64,
    pub r1: f64,
    /// CALIBRATION: an EMPTY render pass (no draw) recorded immediately before the iterate pass,
    /// and another immediately after the last pass (the resolve, or the iterate when unchunked).
    /// Each does no work, so on a faithful clock its interval is ~0 and it abuts its neighbor;
    /// milliseconds here are time the clock charges to a pass that did not spend it.
    pub m0: f64,
    pub m1: f64,
    pub p0: f64,
    pub p1: f64,
    /// Passes the clock had to leave untimed so far (ring full), cumulative.
    pub missed: u64,
}

/// Where the pass clock publishes finished readings; the app drains it (see
/// [`MandelbrotParams::pass_clock`]).
pub type PassClockSink = Arc<std::sync::Mutex<Vec<PassClockReading>>>;

/// Passes the clock can have in flight per view. A reading lands 2-3 frames after its pass, and
/// a chunked walk records one pass per frame, so eight keeps every pass timed with room to spare;
/// a pass that finds no free slot is simply not timed (counted in [`PassClock::missed`]).
const PASS_CLOCK_RING: usize = 8;

/// Timestamp queries per slot: iterate begin/end (0, 1 — FIRST, so the pricer's 16-byte copy is
/// exactly the iterate), pre-marker (2, 3), post-marker (4, 5), resolve (6, 7; chunked only).
pub(crate) const PASS_CLOCK_Q: u32 = 8;

pub(crate) struct PassClockSlot {
    /// The slot's ticks, in query order (QUERY_RESOLVE | COPY_SRC).
    pub(crate) resolve: wgpu::Buffer,
    /// MAP_READ staging copy of `resolve`.
    pub(crate) read: wgpu::Buffer,
    pub(crate) state: TimingState,
    status: Arc<std::sync::atomic::AtomicU8>,
    /// How many ticks this pass wrote (6 unchunked, 8 with a resolve pass).
    pub(crate) ticks: u32,
    pub(crate) meta: PassClockReading,
}

/// ⭐DIAGNOSTIC INSTRUMENT (`FRACTADYNE_PASS_CLOCK=1`): GPU timestamps on EVERY live iterate pass.
///
/// [`IterTiming`] is one-in-flight by design — the budget wants a clean reading, not a stream —
/// so it brackets roughly one pass in three and says nothing about the others. The 2026-09-27
/// storm check on the RX 6800 XT found a reading of 110-116 ms paired with a chunked walk's EMPTY
/// tail pass (`[4627,4627)`, which iterates nothing), after an untimed storm chunk: which pass
/// the time belonged to is exactly what one-in-flight cannot say. This clock times all of them
/// and lays them end to end.
///
/// It changes no decision. When the pricer's timer is armed on a pass, the pricer's reading is
/// copied from this clock's ticks for that same pass, so the budget sees what it would have seen.
pub(crate) struct PassClock {
    pub(crate) qs: wgpu::QuerySet,
    pub(crate) slots: Vec<PassClockSlot>,
    next: usize,
    /// Passes recorded with every slot still in flight (not timed).
    pub(crate) missed: u64,
    /// 1×1 target for the empty calibration marker passes (a render pass needs an attachment).
    marker: wgpu::TextureView,
}

impl PassClock {
    pub(crate) fn new(device: &wgpu::Device) -> Option<Self> {
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        let buf = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 8 * PASS_CLOCK_Q as u64,
                usage,
                mapped_at_creation: false,
            })
        };
        let marker = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("fractadyne.pass_clock.marker"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let slots = (0..PASS_CLOCK_RING)
            .map(|_| PassClockSlot {
                resolve: buf(
                    "fractadyne.pass_clock.resolve",
                    wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                ),
                read: buf(
                    "fractadyne.pass_clock.read",
                    wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                ),
                state: TimingState::Idle,
                status: Arc::new(std::sync::atomic::AtomicU8::new(MAP_PENDING)),
                ticks: 0,
                meta: PassClockReading::default(),
            })
            .collect();
        Some(Self {
            qs: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("fractadyne.pass_clock"),
                ty: wgpu::QueryType::Timestamp,
                count: PASS_CLOCK_Q * PASS_CLOCK_RING as u32,
            }),
            slots,
            next: 0,
            missed: 0,
            marker,
        })
    }

    /// An empty render pass bracketed by queries `first`, `first + 1` — the calibration marker.
    pub(crate) fn marker_pass(&self, encoder: &mut wgpu::CommandEncoder, first: u32) {
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fractadyne.pass_clock.marker"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.marker,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
                query_set: &self.qs,
                beginning_of_pass_write_index: Some(first),
                end_of_pass_write_index: Some(first + 1),
            }),
            occlusion_query_set: None,
        });
    }

    /// The slot the next pass may use, or `None` (and a miss) when it is still in flight.
    pub(crate) fn take(&mut self) -> Option<usize> {
        let k = self.next;
        if self.slots[k].state == TimingState::Idle {
            self.next = (k + 1) % PASS_CLOCK_RING;
            Some(k)
        } else {
            self.missed += 1;
            None
        }
    }

    /// Advance every slot's readback — the same three-state machine as [`IterTiming::pump`],
    /// once per slot — and publish each finished pass into `out`.
    pub(crate) fn pump(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, out: Option<&PassClockSink>) {
        use std::sync::atomic::Ordering::SeqCst;
        let period = queue.get_timestamp_period() as f64;
        let mut polled = false;
        for s in self.slots.iter_mut() {
            match s.state {
                TimingState::Recorded => {
                    s.status.store(MAP_PENDING, SeqCst);
                    let status = s.status.clone();
                    s.read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                        status.store(if r.is_ok() { MAP_OK } else { MAP_ERR }, SeqCst);
                    });
                    s.state = TimingState::Mapping;
                }
                TimingState::Mapping => {
                    if !polled {
                        let _ = device.poll(wgpu::Maintain::Poll);
                        polled = true;
                    }
                    match s.status.load(SeqCst) {
                        MAP_OK => {
                            {
                                let data = s.read.slice(..).get_mapped_range();
                                let t: [u64; PASS_CLOCK_Q as usize] = bytemuck::pod_read_unaligned(
                                    &data[..8 * PASS_CLOCK_Q as usize],
                                );
                                let ns = |i: usize| t[i] as f64 * period;
                                let mut m = s.meta;
                                (m.t0, m.t1) = (ns(0), ns(1));
                                (m.m0, m.m1) = (ns(2), ns(3));
                                (m.p0, m.p1) = (ns(4), ns(5));
                                if s.ticks == 8 {
                                    (m.r0, m.r1) = (ns(6), ns(7));
                                }
                                if let Some(Ok(mut v)) = out.map(|o| o.lock()) {
                                    v.push(m);
                                }
                            }
                            s.read.unmap();
                            s.state = TimingState::Idle;
                        }
                        MAP_ERR => s.state = TimingState::Idle,
                        _ => {}
                    }
                }
                TimingState::Idle | TimingState::Ready => {} // (a ring's state; never this one's)
            }
        }
    }
}

/// Async readback of the LIVE iterate pass's event counters — feeds the app's adaptive
/// iteration budget (the `maxiter` slot says how many pixels exhausted the budget, i.e. how
/// starved the live view is). Mirrors [`IterTiming`]'s three-state machine exactly: armed by
/// `prepare` when a FULL-frame iterate is recorded (the counters buffer is zeroed before the
/// pass and copied into `read` after it), mapped on a later frame, published into the sink the
/// app passes via [`MandelbrotParams::maxiter_count`]. No device features required.
pub(crate) struct CounterRead {
    /// MAP_READ staging copy of the whole counters buffer.
    pub(crate) read: wgpu::Buffer,
    pub(crate) state: TimingState,
    /// `map_async` outcome ([`MAP_PENDING`]/[`MAP_OK`]/[`MAP_ERR`]) — see [`IterTiming::status`].
    status: Arc<std::sync::atomic::AtomicU8>,
    /// Consecutive map failures — rate-limits the diagnostic only.
    fails: u32,
    /// Iterated pixel count (texture px incl. ss) of the armed frame — the fraction denominator,
    /// recorded at copy time so it always matches the copied counters.
    pub(crate) px: u64,
    /// `max_iter` of the armed frame — published with the reading so the app can discard STALE
    /// readings measured at a superseded budget (the readback lands ~2 frames late; adapting on a
    /// pre-raise reading falsely reads "the raise didn't help" and latches the interior plateau).
    pub(crate) max_iter: u32,
    /// The live-normalization view signature of the frame that SUBMITTED this reading.
    ///
    /// ⭐⭐**Attribution by construction.** The escape-range and gradient readings land ~2-3 frames
    /// after the render that produced them, and the app used to compute their signature from the
    /// viewport AT DRAIN TIME — so at any jump the old view's in-flight reading adopted under the
    /// NEW view's signature. The decide-once-and-hold mapping could therefore lock onto a range
    /// measured somewhere else. It healed within one reading, so nothing was visible for long;
    /// carrying the signature removes the race rather than recovering from it.
    ///
    /// Same idea as `px` and `max_iter` above, and recorded in the same breath at copy time so it
    /// cannot disagree with the counters it accompanies.
    pub(crate) norm_sig: u64,
    /// The submitting frame's `MandelbrotParams::norm_complete`, recorded with `norm_sig`.
    pub(crate) norm_complete: bool,
    /// The submitting frame's `MandelbrotParams::norm_base`, recorded with `norm_sig`: what its
    /// fine escape histogram's buckets were measured from.
    pub(crate) norm_base: f32,
    /// The submitting frame's `MandelbrotParams::stat_hist`: what its statistics histograms were
    /// binned over.
    pub(crate) stat_hist: StatHistRange,
    /// The count base its pass stored at (coloring plan D2), recorded with `norm_sig`: the escape
    /// range is handed on as the counts themselves.
    pub(crate) count_base: u32,
    /// The submitting frame's `MandelbrotParams::content_tag` and the end of its chunk range —
    /// stamped at copy time like `norm_sig`, published in the [`ContentReading`].
    pub(crate) content_tag: u64,
    pub(crate) content_cursor: u32,
    /// The armed pass's [`MandelbrotParams::chunk_walk`] when it COUNTED its running pixels, else 0.
    pub(crate) walk: u64,
    /// The armed pass's [`Provenance`], published in the [`ContentReading`].
    pub(crate) prov: Provenance,
    /// The settle grid the counts are of, first piece to last (`GridTally::grid`); 0: one pass's.
    pub(crate) grid: u64,
}

impl CounterRead {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        Self {
            read: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("fractadyne.counters.read"),
                size: (COUNTER_SLOTS * 4) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            state: TimingState::Idle,
            status: Arc::new(std::sync::atomic::AtomicU8::new(MAP_PENDING)),
            fails: 0,
            px: 0,
            max_iter: 0,
            norm_sig: 0,
            norm_complete: true,
            norm_base: 0.0,
            stat_hist: StatHistRange::default(),
            count_base: 0,
            content_tag: 0,
            content_cursor: 0,
            walk: 0,
            prov: Provenance::default(),
            grid: 0,
        }
    }

    /// Advance the readback; publishes the last completed full-frame iterate's MAXITER FRACTION
    /// into `out` as `(frac_f32_bits << 32) | armed_max_iter` (the budget tag lets the app discard
    /// stale readings) — only from a pass whose range reached the ask — and the frame's escaped
    /// smooth-iteration RANGE into `norm_out` as `(min_bits << 32) | max_bits` (f32 bit patterns;
    /// `min_bits == 0xFFFFFFFF` = no escaped pixels). The app drains both with `swap(u64::MAX)`;
    /// `u64::MAX` = no fresh reading.
    ///
    /// ⚠A settle grid's reading (`grid`) publishes what COLORS the picture and nothing else: the ranges,
    /// the histograms and the step between pixels. The capped share would hand the adaptive iterations a
    /// reading they never had from a grid, whose raise would throw the finished grid away; the content
    /// reading is one pass's, by its tag; and the work counters of a panel that shows a frame's.
    pub(crate) fn pump(
        &mut self,
        device: &wgpu::Device,
        out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        norm_out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        grad_out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        hist_out: Option<&GradHistSink>,
        work_out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        norm_sig_out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        norm_complete_out: Option<&Arc<std::sync::atomic::AtomicBool>>,
        content_out: Option<&ContentSink>,
        step_out: Option<&StepSink>,
        norm_hist_out: Option<&NormHistSink>,
        trap_out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        trap_dist_out: Option<&TrapDistSink>,
        inside_out: Option<&Arc<std::sync::atomic::AtomicU64>>,
        stat_out: Option<&StatFitSink>,
        grid_out: Option<&Arc<std::sync::atomic::AtomicU64>>,
    ) {
        use std::sync::atomic::Ordering::SeqCst;
        let one_pass = self.grid == 0;
        let (out, content_out) = (out.filter(|_| one_pass), content_out.filter(|_| one_pass));
        let (work_out, step_out) = (work_out.filter(|_| one_pass), step_out.filter(|_| one_pass));
        match self.state {
            TimingState::Recorded => {
                self.status.store(MAP_PENDING, SeqCst);
                let status = self.status.clone();
                self.read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                    status.store(if r.is_ok() { MAP_OK } else { MAP_ERR }, SeqCst);
                });
                self.state = TimingState::Mapping;
            }
            TimingState::Mapping => {
                let _ = device.poll(wgpu::Maintain::Poll);
                match self.status.load(SeqCst) {
                    MAP_OK => {
                        {
                        let data = self.read.slice(..).get_mapped_range();
                        let slots: [u32; COUNTER_SLOTS] =
                            bytemuck::pod_read_unaligned(&data[..COUNTER_SLOTS * 4]);
                        // ⭐Only a pass that REACHED THE ASK can say how many pixels exhaust it. A
                        // chunked walk's earlier passes count `ST_INTERIOR` pixels, which exist only
                        // at `iter >= max_iter`, so mid-walk they read 0% by construction (see
                        // `fs_resolve`) — and published under the same budget tag as the completing
                        // pass, that 0% became the adaptive probe's baseline before every raise, so
                        // a raise that changed nothing (3.04% → 3.04% at 1x, a view whose capped
                        // pixels are interior) never read as flat: five raises to boost 10.5, carried
                        // into every later frame as 10x the iterations anyone could see.
                        if let Some(o) = out.filter(|_| self.content_cursor >= self.max_iter) {
                            let frac = (slots[CTR_MAXITER] as f64 / self.px.max(1) as f64) as f32;
                            // (frac f32 bits << 32) | armed max_iter — the app checks the budget
                            // tag against the CURRENT budget and discards stale readings.
                            let packed = ((frac.to_bits() as u64) << 32) | self.max_iter as u64;
                            o.store(packed, SeqCst);
                        }
                        if let Some(o) = grid_out {
                            o.store(self.grid, SeqCst);
                        }
                        // The fine escape histogram first: a drain that sees the range below is
                        // then guaranteed to find the histogram measured with it.
                        if let Some(o) = norm_hist_out {
                            if let Ok(mut g) = o.lock() {
                                *g = Some(NormHist::from_slots(&slots, self.norm_base));
                            }
                        }
                        if let Some(o) = norm_out {
                            let (lo, hi) = escape_range_of(&slots, self.count_base);
                            o.store(((lo as u64) << 32) | hi as u64, SeqCst);
                        }
                        // The orbit trap's palette window, when the frame counted any (only an
                        // orbit-trap frame does): `(lo_bits << 32) | hi_bits`. Its distribution
                        // first (C6c), as the escape histogram goes before the range: a drain that
                        // sees the window finds the distribution measured with it.
                        let trap_hist = &slots[CTR_TRAP_HIST..CTR_TRAP_HIST + TRAP_HIST_BUCKETS];
                        if let Some((lo, hi)) = trap_out.and_then(|_| trap_window(trap_hist, TRAP_WINDOW_QUANTILES)) {
                            if let Some(o) = trap_dist_out {
                                if let Ok(mut g) = o.lock() {
                                    *g = trap_quantiles(trap_hist);
                                }
                            }
                            if let Some(o) = trap_out {
                                o.store(((lo.to_bits() as u64) << 32) | hi.to_bits() as u64, SeqCst);
                            }
                        }
                        // ...and the inside's own (C4), from the interior pixels' histogram.
                        if let Some((lo, hi)) = inside_out.and_then(|_| {
                            trap_window(&slots[CTR_TRAP_HIST_IN..CTR_TRAP_HIST_IN + TRAP_HIST_BUCKETS], INSIDE_WINDOW_QUANTILES)
                        }) {
                            if let Some(o) = inside_out {
                                o.store(((lo.to_bits() as u64) << 32) | hi.to_bits() as u64, SeqCst);
                            }
                        }
                        // ...and the layer's fit: the statistics' histograms, with the range each
                        // was binned over (a frame that counted none publishes nothing).
                        let lanes = [0, 1].map(|i| {
                            let start = CTR_STAT_HIST + i * STAT_HIST_BUCKETS;
                            self.stat_hist.lanes[i].and_then(|r| stat_reading(&slots[start..start + STAT_HIST_BUCKETS], r))
                        });
                        if let Some(o) = stat_out.filter(|_| lanes.iter().any(Option::is_some)) {
                            if let Ok(mut g) = o.lock() {
                                *g = Some(StatReadings { lanes, range: self.stat_hist });
                            }
                        }
                        // The frame's content, tagged with the render that produced it (the
                        // app matches the tag against what its live texture holds NOW — the
                        // reading lands 2-3 frames after its render, like every other one).
                        if let Some(o) = content_out {
                            if let Ok(mut g) = o.lock() {
                                *g = Some(ContentReading {
                                    tag: self.content_tag,
                                    cursor: self.content_cursor,
                                    // Counted on a 4x4 grid (see the shader's
                                    // `esc_count_commit`); scaled back to a whole-frame
                                    // estimate so the app's threshold stays in frame terms.
                                    // Saturating, so a full frame of escapes cannot wrap, and
                                    // CLAMPED AT `px`: the grid is an estimator, so a frame
                                    // whose sampled texels escape a little more densely than
                                    // average scales past the frame (measured 100.32% on a
                                    // fully-escaped view), and a reader seeing "escaped >
                                    // pixels" would reasonably conclude the counter is broken.
                                    escaped: slots[CTR_ESC_COUNT]
                                        .saturating_mul(ESC_COUNT_SUBSAMPLE)
                                        .min(self.px.min(u32::MAX as u64) as u32),
                                    px: self.px.min(u32::MAX as u64) as u32,
                                    esc_min_bits: slots[CTR_ESC_MIN],
                                    esc_max_bits: slots[CTR_ESC_MAX],
                                    esc_hist: {
                                        let mut h: EscHist = [0; ESC_HIST_BUCKETS];
                                        h.copy_from_slice(&slots[CTR_ESC_HIST..CTR_ESC_HIST + ESC_HIST_BUCKETS]);
                                        h
                                    },
                                    walk: self.walk,
                                    running: if self.walk != 0 { slots[CTR_CHUNK_RUNNING] } else { 0 },
                                    prov: self.prov,
                                });
                            }
                        }
                        // ⭐The SUBMITTING frame's signature, stored BEFORE the two readings it
                        // describes so a drain that sees a fresh reading is guaranteed to see the
                        // signature that goes with it. Both norm and grad come from this same
                        // armed frame, so one signature covers both.
                        if let Some(o) = norm_sig_out {
                            o.store(self.norm_sig, SeqCst);
                        }
                        // Whether that frame's range covered its whole ask — same ordering rule.
                        if let Some(o) = norm_complete_out {
                            o.store(self.norm_complete, SeqCst);
                        }
                        // Local escape gradient: (Σ×16) << 32 | sample count. `+1` on the count
                        // biases so "published with no samples" is distinguishable from "never
                        // published" — the same idiom as the work counters below.
                        if let Some(o) = grad_out {
                            let packed = ((slots[CTR_GRAD_SUM] as u64) << 32)
                                | (slots[CTR_GRAD_N] as u64 + 1);
                            o.store(packed, SeqCst);
                        }
                        // The step histogram from the same armed frame, so the one signature
                        // stored above covers it too.
                        if let Some(o) = hist_out {
                            if let Ok(mut g) = o.lock() {
                                *g = Some(grad_hist_from_slots(&slots));
                            }
                        }
                        // ⭐Rebases and BLA skips, published live. All eight slots have always been
                        // read here and only two were forwarded, so the live path could not see its
                        // own BLA effectiveness — the exact blind spot that let a period-626
                        // reference cost ~1 s a frame for a whole release cycle while every
                        // diagnosis argued about frame budgets. `+1` biases so a real zero is
                        // distinguishable from "never published".
                        if let Some(o) = work_out {
                            let packed = (((slots[CTR_REBASE] as u64) + 1) << 32)
                                | ((slots[CTR_BLA_SKIP] as u64) + 1);
                            o.store(packed, SeqCst);
                        }
                        // The step accounting from the same frame: loop trips executed against
                        // iterations advanced, for the app's live-render panel.
                        if let Some(o) = step_out {
                            if let Ok(mut g) = o.lock() {
                                *g = Some(StepStats::from_slots(&slots));
                            }
                        }
                        }
                        self.read.unmap();
                        self.fails = 0;
                        self.state = TimingState::Idle;
                    }
                    // Map failed: the buffer is NOT mapped — recover to Idle without reading it,
                    // rather than stranding the counter readback (and so the adaptive iteration
                    // budget + live normalization) in Mapping forever.
                    MAP_ERR => {
                        self.fails += 1;
                        if self.fails == 1 || self.fails.is_multiple_of(600) {
                            eprintln!(
                                "[fd-gpu] counter readback map failed ({} in a row) — skipping this reading",
                                self.fails
                            );
                        }
                        self.state = TimingState::Idle;
                    }
                    _ => {} // still pending — keep polling next frame
                }
            }
            TimingState::Idle | TimingState::Ready => {} // (a ring's state; never this one's)
        }
    }
}
