//! The self-test `value-motion`: stage 3 (`VALUE_REFRESH` 2), where a moving deep view draws the values
//! it is at, within its limits (`render::value_refresh::Limits`, design/custom-formulas.md 4.10), with a
//! MADE-UP GPU.
//!
//! The frames are planned (`build_params`) and NOTHING IS DRAWN, as in `value_stop`. What a GPU would
//! do is made up here, in the order the app's `update` takes it in. A pass finishes after the time its
//! case gives it, behind the passes before it: the pin gate's count goes down and its completion is
//! stamped. Its GPU time comes in on the next frame by the app's own reading path
//! (`Perf::record_gpu_reading`, and the parked pass's reading as the drain parks it), or never, for a
//! card that drops its times. A large dispatch the motion jam counted (`Perf::full_inflight`) is
//! taken off its count as it finishes: left on, the jam held every pass to the opening guess. A pin's pass's content reading says that pixels escaped, so a finished
//! walk adopts. Each frame takes its case's time, so references come as late as they would.
//!
//! What must hold, whatever the case, judged by what the made-up GPU was given and not by what the app
//! says of itself: no value pass goes out while another pass of the view is in flight; a refresh's first
//! pass is no larger than the start-up budget, and no pass of it larger than its first unless its own
//! GPU readings allowed it; once a value pass's time of 50 ms or more is in, no value refresh runs or
//! starts until the view is still; a value refresh whose pass runs past the pin gate's wait stops; no
//! frame has a refresh of other values than those drawn; and once still, the picture is whole and of the
//! values set. Each case must also have seen what it is there for (pictures shown, a refresh that grew,
//! the cut-out, the late stop, the start-up budget binding), or it fails: a check with nothing to check
//! is no check.

use super::value_stop::{BUDGET, FORMULA, PANEL};
use super::SelfCheck;
use crate::custom_formula::CustomFormula;
use crate::render::value_refresh::{seen, CUT_OUT_MS, PASS_TARGET_MS};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;
use super::{push_check, Suite};

const NAME: &str = "a moving deep view draws the values it is at, within its limits";
/// How long past the pin gate's wait a value refresh may still run with its pass in flight, µs: the
/// frame or two it takes for the app to ask, in a slow build.
const LATE_SLACK_US: u64 = 250_000;
/// The most frames a stretch of a drag takes while it waits for what it is there to see.
const MOST: usize = 240;
/// How many sets of values are made: a drag goes round them. (One that comes round to the values
/// shown wants no picture, and the next is taken up.)
const SETS: usize = 64;

/// What a case gives a value pass, by its order among the case's value passes (others take
/// `steps / rate`): its time in ms, or never.
#[derive(Clone, Copy, Debug)]
enum Odd {
    None,
    Slow(usize, f64),
    Never(usize),
    /// Every value pass takes this long.
    All(f64),
}

/// What a case is there to see.
#[derive(Clone, Copy, Debug, Default)]
struct Want {
    /// Pictures shown while it moved, and a refresh of more than one pass, one larger than its first.
    pictures: usize,
    multi: bool,
    grew: bool,
    /// While held, moving, the picture of the newest values comes up.
    newest: bool,
    /// The cut-out stops value refreshes, and after a still frame they start again.
    cut: bool,
    /// A refresh whose pass runs late stops.
    late: bool,
    /// The start-up budget bounds a refresh's first pass.
    bound: bool,
    /// The control: nothing goes out while it moves.
    none: bool,
    /// After a late pass's refresh stopped, a still frame (which ends the cut-out, not the late pass)
    /// and new values: refreshes are wanted, and held while that pass runs.
    again: bool,
    /// At least this many passes in one refresh.
    passes: usize,
}

#[derive(Clone, Copy, Debug)]
struct Case {
    name: &'static str,
    frame_ms: u64,
    panel: [u32; 2],
    budget: u64,
    /// The made-up GPU's speed, steps per ms, and whether its times come in.
    rate: f64,
    keep: bool,
    odd: Odd,
    /// `VALUE_REFRESH` 2, or 1 (the control).
    on: bool,
    /// The card's worst measured rate is low (`Meter::mode_rate`, as one slow reading leaves it), so
    /// the start-up budget is small: the floor of the opening guess, or the calibrated opening.
    low_rate: bool,
    want: Want,
}

/// The worst rate, steps per ms, of a card with `Case::low_rate`.
const LOW_RATE: f64 = 1.0e4;

/// What the made-up GPU is calibrated as on every card (`calibration::pin`): the RTX 3080's table
/// entry, and the 3x a custom formula is priced at before one is applied (`in_planned_value_view`
/// applies none), which the cases were written with. The calibration sizes the passes planned here
/// (the dispatch ceiling, the opening, the knee, the fixed pass cost), so on another card a case ran
/// other logic. On this PC's RTX 3070, on the table's default (9.9e-8 ms a df32 step, knee 524,288
/// px), the ceiling at the moving frames' 16x16 was 657,617 steps and held every value refresh's
/// first pass to 2,568 iterations, under the start-up budget of 4e6 the low-rate case is there to see
/// bind: 0 of 17 first passes bound, where the RTX 3080's ceiling there (4,717,693) let its third
/// refresh open at 4e6 exactly (2026-12-08). The RX 6800 XT's own entry puts it at 1.3e6.
const CALIBRATION: crate::calibration::Pinned = crate::calibration::Pinned {
    costs: crate::calibration::Costs {
        df32_pert: 2.76e-8,
        direct: 5.35e-9,
    },
    knee_px: 262_144,
    pass_fixed_ms: 0.21,
    own_entry: true,
    custom_factor: 3.0,
};

/// A pass the made-up GPU runs.
#[derive(Clone, Copy, Debug)]
struct Pass {
    frame: u64,
    steps: u64,
    px: u64,
    /// A pin's pass: its walk's tag (the pin's first frame) and where its walk is after it.
    pin: Option<(u64, u32)>,
    /// A value refresh's: that refresh's first frame.
    value: Option<u64>,
    /// The motion jam counted it (`Perf::full_inflight`).
    full: bool,
    sent_us: u64,
    /// When it finishes (µs, `app_micros`), behind the passes before it; `None`: never.
    done_us: Option<u64>,
    ms: f64,
}

/// The made-up GPU.
struct MadeUpGpu {
    rate: f64,
    keep: bool,
    odd: Odd,
    queue: VecDeque<Pass>,
    /// Finished: their readings come in at the next frame.
    finished: Vec<Pass>,
    value_sent: usize,
    /// The times the app was given, by their pass's frame: the frame they came in on, the time, and
    /// whether the pass was a value refresh's.
    given: HashMap<u64, (u64, f64, bool)>,
    /// When the last pass in the queue finishes; `None`: never.
    tail_us: Option<u64>,
}

impl MadeUpGpu {
    fn new(c: &Case) -> Self {
        Self {
            rate: c.rate,
            keep: c.keep,
            odd: c.odd,
            queue: VecDeque::new(),
            finished: Vec::new(),
            value_sent: 0,
            given: HashMap::new(),
            tail_us: Some(0),
        }
    }

    /// A pass goes out: it runs after the passes before it, for the time its case gives it.
    fn send(&mut self, mut p: Pass) {
        let mut ms = Some(p.steps as f64 / self.rate);
        if p.value.is_some() {
            let k = self.value_sent;
            self.value_sent += 1;
            match self.odd {
                Odd::Slow(at, slow) if at == k => ms = Some(slow),
                Odd::Never(at) if at == k => ms = None,
                Odd::All(each) => ms = Some(each),
                _ => {}
            }
        }
        p.ms = ms.unwrap_or(f64::INFINITY);
        p.done_us = match (self.tail_us, ms) {
            (Some(tail), Some(ms)) => Some(tail.max(p.sent_us) + (ms * 1000.0) as u64),
            _ => None,
        };
        self.tail_us = p.done_us;
        self.queue.push_back(p);
    }

    fn pins_in_flight(&self) -> usize {
        self.queue.iter().filter(|p| p.pin.is_some()).count()
    }
}

/// What a case's drag saw.
#[derive(Debug, Default)]
struct Watch {
    frames: usize,
    refreshes: usize,
    passes: usize,
    pictures: usize,
    largest: u64,
    /// A refresh of more than one pass, and the most passes one had; one larger than its first; first
    /// passes the start-up budget bound.
    multi: bool,
    most: usize,
    grew: bool,
    bound: usize,
    /// The cut-out took effect, and the frames since; a late pass's refresh stopped, and the frames
    /// since; value refreshes started after the view was still.
    cut: bool,
    cut_frames: usize,
    late: bool,
    late_frames: usize,
    after_still: usize,
    /// Moving frames after a still one on which a limit held a wanted value refresh back.
    held_after: usize,
    /// Passes of any kind while it moved (the control's).
    moving_passes: usize,
    /// The newest values' picture came up while it still moved.
    newest: bool,
    /// The picture once still: whole, and of the values set.
    whole: bool,
    wrong: Vec<String>,
    /// From this frame, no value refresh may run or start until the view is still.
    cut_from: Option<u64>,
    stilled: bool,
    /// Each value refresh's passes: (frame, steps).
    by_refresh: HashMap<u64, Vec<(u64, u64)>>,
    took_ms: u64,
    /// The least start-up budget a frame had.
    startup: u64,
}

impl Watch {
    fn note(&mut self, what: String) {
        if self.wrong.len() < 6 {
            self.wrong.push(what);
        }
    }
}

impl crate::FractadyneApp {
    /// What came of the made-up GPU since the last frame, as `update` takes it in: the readings of the
    /// passes that finished before the last frame, then the passes that have finished since.
    fn made_up_come_in(&mut self, gpu: &mut MadeUpGpu) {
        let next = self.perf.frame_idx + 1;
        for p in std::mem::take(&mut gpu.finished) {
            if let Some((tag, cursor)) = p.pin {
                let px = u32::try_from(p.px).unwrap_or(u32::MAX);
                self.perf.content[0].feed(fractadyne_gpu::ContentReading {
                    tag,
                    cursor,
                    escaped: px / 2,
                    px,
                    esc_min_bits: u32::MAX,
                    esc_max_bits: 0,
                    esc_hist: [0; fractadyne_gpu::ESC_HIST_BUCKETS],
                    walk: 0,
                    running: 0,
                    prov: Default::default(),
                });
            }
            if gpu.keep && p.ms.is_finite() {
                let parked = self.perf.chunk_late[0].iter().flatten().any(|l| l.2 == p.frame);
                if parked && !self.perf.late_readings[0].iter().any(|r| r.0 == p.frame) {
                    self.perf.late_readings[0].push((p.frame, p.ms));
                }
                self.perf.record_gpu_reading(0, p.ms, p.steps, crate::ReadShape { pin: p.pin.is_some(), samples: p.px });
                gpu.given.insert(p.frame, (next, p.ms, p.value.is_some()));
            }
        }
        let now = crate::app_micros();
        while gpu.queue.front().is_some_and(|p| p.done_us.is_some_and(|t| t <= now)) {
            let Some(p) = gpu.queue.pop_front() else { break };
            if p.pin.is_some() {
                self.perf.pin_inflight[0] = self.perf.pin_inflight[0].saturating_sub(1);
                self.perf.pin_done_at[0].store(p.done_us.unwrap_or(now), SeqCst);
            }
            if p.full {
                self.perf.full_inflight[0] = self.perf.full_inflight[0].saturating_sub(1);
            }
            gpu.finished.push(p);
        }
        // `update` arms the completions it owes for last frame's passes.
        self.perf.pin_reg_pending[0] = 0;
        self.perf.full_reg_pending[0] = 0;
    }

    /// One frame of a case's drag: what came in, the frame planned (nothing drawn), what it sent, and
    /// what is watched.
    #[inline(never)]
    fn value_motion_frame(&mut self, c: &Case, gpu: &mut MadeUpGpu, w: &mut Watch, moving: bool) {
        self.made_up_come_in(gpu);
        // The frame's time, as `update` measures it: the pin gate's wait and a completion's stand-in
        // are of it.
        (self.perf.last_dt_ms, self.perf.frame_period_ms) = (c.frame_ms as f64, c.frame_ms as f64);
        if c.low_rate {
            self.perf.meter.mode_rate[0] = [LOW_RATE; crate::render::MODE_RATE_SLOTS];
        }
        let busy = gpu.pins_in_flight();
        let startup = self.perf.bootstrap_steps(0);
        w.startup = if w.startup == 0 { startup } else { w.startup.min(startup) };
        let shown_before = self.ref_cache[0].shown_values;
        // As `planned_value_frame_of`, but nothing is said to have landed: the made-up GPU says that.
        self.perf.fe_budget = [c.budget; 2];
        self.perf.fe_budget_ok = [true; 2];
        self.perf.frame_idx += 1;
        self.perf.fed_frame = [self.perf.frame_idx; 2];
        let frame = self.perf.frame_idx;
        let center_bf = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let (center, span) = (self.viewport.center_f64(), self.viewport.complex_span_fe());
        let (mag, l2) = (self.viewport.magnification(), self.viewport.log2_magnification());
        let iters = self.render_cfg.max_iter;
        let full_before = self.perf.full_inflight[0];
        let params = self.build_params(center_bf, center, span, mag, l2, self.fractal, false, iters, moving, 1, c.panel, 0, None);
        let full = self.perf.full_inflight[0] > full_before;
        let r = &self.perf.rec[0];
        let (bits, dispatched, inflight) = (r.val_bits, r.dispatched, r.pin_inflight);
        let px = u64::from(r.res_w) * u64::from(r.res_h) * u64::from(r.ss.max(1)).pow(2);
        // The GPU's account of the live texture: a frame that renders draws all of it.
        if params.reproject == 0 {
            let stamp = self.perf.content[0].live_stamp;
            self.perf.pixels_stamp[0].store(stamp, SeqCst);
        }
        let pin = self.perf.pin[0].as_ref().map(|p| (p.started_frame, p.value));
        let now = crate::app_micros();
        let sent = if self.perf.pin_pass_frame[0] == frame {
            let (tag, value) = pin.unwrap_or((0, false));
            Some(Pass {
                frame,
                steps: self.perf.pin_pass_steps[0],
                px,
                pin: Some((tag, self.perf.chunk_cursor[0])),
                value: value.then_some(tag),
                full,
                sent_us: self.perf.pin_dispatch_at[0],
                done_us: None,
                ms: 0.0,
            })
        } else if params.reproject == 0 && dispatched {
            Some(Pass { frame, steps: self.perf.fe_steps_last[0], px, pin: None, value: None, full, sent_us: now, done_us: None, ms: 0.0 })
        } else {
            None
        };

        // ---- what is watched ----
        w.frames += 1;
        if bits & seen::REFRESH_DIFFERS != 0 {
            w.note(format!("frame {frame}: a refresh of other values than those drawn"));
        }
        if w.stilled && moving && bits & seen::VALUE_HELD != 0 {
            w.held_after += 1;
        }
        if !moving {
            (w.cut_from, w.stilled) = (None, true);
        }
        let value_pin = pin.filter(|p| p.1).map(|p| p.0);
        if value_pin.is_some() && inflight >= 2 {
            w.note(format!("frame {frame}: {inflight} passes in the queue, of a value refresh"));
        }
        // A value pass's time of 50 ms or more came in this frame: the cut-out, from here.
        let slow_in = gpu.given.values().any(|&(at, ms, value)| value && at == frame && ms >= CUT_OUT_MS);
        if slow_in && moving && w.cut_from.is_none() {
            w.cut_from = Some(frame);
        }
        if let Some(from) = w.cut_from.filter(|&f| frame >= f) {
            if value_pin.is_some() {
                w.note(format!("frame {frame}: a value refresh runs while cut out (from frame {from})"));
            } else if bits & seen::VALUE_CUT != 0 {
                w.cut = true;
                w.cut_frames += 1;
            }
        }
        // A value pass in flight past the pin gate's wait: its refresh must have stopped.
        let wait = crate::render::pin_gate_timeout_us(true, self.perf.last_dt_ms, crate::tunables::cost().pin_timeout_scaled == 1);
        if let Some(p) = gpu.queue.iter().find(|p| p.value.is_some()) {
            let age = now.saturating_sub(p.sent_us);
            let same = value_pin.is_some() && value_pin == p.value;
            if age > wait + LATE_SLACK_US && same {
                w.note(format!("frame {frame}: a value refresh runs with its pass in flight for {} ms", age / 1000));
            } else if age > wait && !same {
                w.late = true;
            }
        }
        if w.late {
            w.late_frames += 1;
        }
        if moving && sent.is_some() {
            w.moving_passes += 1;
        }
        if let Some((refresh, pass)) = sent.and_then(|p| p.value.map(|r| (r, p))) {
            w.passes += 1;
            w.largest = w.largest.max(pass.steps);
            if busy > 0 {
                w.note(format!("frame {frame}: a value pass went out with {busy} passes in flight"));
            }
            let earlier = w.by_refresh.get(&refresh).cloned().unwrap_or_default();
            if refresh == frame {
                w.refreshes += 1;
                w.after_still += usize::from(w.stilled);
                if let Some(from) = w.cut_from.filter(|&f| frame >= f) {
                    w.note(format!("frame {frame}: a value refresh started while cut out (from frame {from})"));
                }
                if pass.steps > startup {
                    w.note(format!("frame {frame}: a first pass of {} steps, over the start-up budget of {startup}", pass.steps));
                }
                w.bound += usize::from(pass.steps + px > startup);
            } else {
                // No larger than its first, unless one of its passes' GPU readings, in by now, allowed it.
                let first = earlier.first().map_or(0, |&(_, s)| s);
                let allowed = earlier
                    .iter()
                    .filter_map(|&(f, s)| {
                        let &(at, ms, _) = gpu.given.get(&f)?;
                        (at <= frame && ms > 0.0 && ms <= PASS_TARGET_MS).then(|| s.saturating_mul(2).min((s as f64 * PASS_TARGET_MS / ms) as u64))
                    })
                    .fold(first, u64::max);
                if pass.steps > allowed {
                    w.note(format!("frame {frame}: a pass of {} steps, where its refresh's readings allow {allowed}", pass.steps));
                }
                w.grew |= pass.steps > first;
                w.multi = true;
            }
            let list = w.by_refresh.entry(refresh).or_default();
            list.push((frame, pass.steps));
            w.most = w.most.max(list.len());
        }
        let shown = self.ref_cache[0].shown_values;
        if moving && shown.is_some() && shown != shown_before {
            w.pictures += 1;
        }
        let set = self.custom.as_ref().map(|f| f.shader.picture);
        if moving && shown.is_some() && shown == set && w.pictures > 0 {
            w.newest = true;
        }
        if let Some(pass) = sent {
            gpu.send(pass);
        }
        // A planned frame logs nothing, and the cases take ~25 s: the work is alive.
        crate::diag::alive();
        std::thread::sleep(std::time::Duration::from_millis(c.frame_ms));
    }

    /// A case's drag, from a whole picture of `f[0]`. `None`: that picture never came.
    #[inline(never)]
    fn value_motion_drag(&mut self, c: &Case, f: &[Arc<CustomFormula>]) -> Option<Watch> {
        self.perf.value_refresh = true;
        self.perf.value_motion = c.on;
        self.perf.value_limits = Default::default();
        // The made-up GPU is the whole GPU here: nothing of an earlier group's frames is in flight, and
        // nothing they measured sizes these passes. Run after the rest of the self-test, the motion jam
        // counted their dispatches, which no completion ever took off, and held every pass of the
        // case where the start-up budget binds to the opening guess: it never saw its bound (792 of 793,
        // 2026-12-01). `value_motion_case` puts all of it back.
        self.perf.meter = Default::default();
        (self.perf.motion_step_last, self.perf.motion_work_last) = ([0; 2], [0; 2]);
        (self.perf.full_inflight, self.perf.full_reg_pending) = (Default::default(), Default::default());
        self.perf.chunk_late[0] = Default::default();
        self.perf.late_readings[0].clear();
        self.perf.chunk_pass_dt[0] = 0.0;
        self.perf.chunk_bands[0] = [0; crate::tunables::CHUNK_BANDS];
        // ⛔The viewport keeps its size (a larger panel is the same view in more pixels, of the same
        // shape): resized, the view would be another depth, with a reference still to build.
        if !self.planned_whole_picture(c.panel, c.budget) {
            return None;
        }
        let t0 = std::time::Instant::now();
        let mut gpu = MadeUpGpu::new(c);
        let mut w = Watch::default();
        let mut next = 1;
        let mut new_values = |app: &mut Self| {
            app.value_drawn_set(&f[next]);
            next = next % (f.len() - 1) + 1;
        };
        let want = c.want;
        // New values on every frame, until it has seen what it is there for.
        let enough = |w: &Watch| {
            if want.none {
                w.frames >= 40
            } else if want.cut {
                w.cut && w.cut_frames >= 3
            } else if want.late {
                w.late && w.late_frames >= 10
            } else if want.bound {
                w.bound >= 1
            } else {
                w.pictures >= want.pictures && (!want.multi || w.multi) && (!want.grew || w.grew) && w.most >= want.passes
            }
        };
        for _ in 0..MOST {
            new_values(self);
            self.value_motion_frame(c, &mut gpu, &mut w, true);
            if enough(&w) {
                break;
            }
        }
        // Still for a frame, which ends the cut-out but not a late pass, and new values: none may start
        // while it runs. (A resize would not do: it starts an ordinary refresh, as a zoom does.)
        if want.again {
            self.value_motion_frame(c, &mut gpu, &mut w, false);
            for _ in 0..MOST {
                new_values(self);
                self.value_motion_frame(c, &mut gpu, &mut w, true);
                if w.held_after >= 10 {
                    break;
                }
            }
        }
        // Held, still moving: the newest values' picture comes up.
        if want.newest {
            for _ in 0..MOST {
                self.value_motion_frame(c, &mut gpu, &mut w, true);
                if w.newest {
                    break;
                }
            }
        }
        // Still for a frame, which ends the cut-out, and new values again.
        if want.cut {
            self.value_motion_frame(c, &mut gpu, &mut w, false);
            for _ in 0..MOST {
                new_values(self);
                self.value_motion_frame(c, &mut gpu, &mut w, true);
                if w.after_still > 0 {
                    break;
                }
            }
        }
        // Still, until the picture is whole: of the values set.
        for _ in 0..MOST {
            self.value_motion_frame(c, &mut gpu, &mut w, false);
            let bits = self.perf.rec[0].val_bits;
            if self.perf.content[0].live_complete && bits & (seen::SET_DIFFERS | seen::SHOWN_DIFFERS | seen::SHOWN_UNKNOWN) == 0 {
                w.whole = true;
                break;
            }
        }
        w.took_ms = t0.elapsed().as_millis() as u64;
        Some(w)
    }

    /// One case, on the planned view; everything it changed is put back.
    #[inline(never)]
    fn value_motion_case(&mut self, c: &Case, f: &[Arc<CustomFormula>]) -> Option<Watch> {
        let saved = (
            self.perf.value_motion,
            self.perf.value_limits,
            self.perf.meter,
            self.perf.motion_step_last,
            self.perf.motion_work_last,
            self.perf.chunk_late,
            self.perf.late_readings.clone(),
            (self.perf.pin_pass_steps, self.perf.pin_pass_frame, self.perf.pin_pass_gpu_ms, self.perf.pin_dispatch_at),
            (self.perf.pin_escapes, self.perf.pin_reg_pending, self.perf.pin_done_at[0].load(SeqCst)),
            self.perf.chunk_pass_dt,
            (self.perf.last_dt_ms, self.perf.frame_period_ms),
            (self.perf.full_inflight, self.perf.full_reg_pending),
        );
        // Planned on the made-up GPU's calibration, whatever the card's.
        let card = crate::calibration::pin(Some(CALIBRATION));
        let out = self.in_planned_value_view(&f[0], |app| app.value_motion_drag(c, f)).flatten();
        crate::calibration::pin(card);
        let (motion, limits, meter, step_last, work_last, late, readings, pin_pass, (escapes, reg, done), pass_dt, dt, full) = saved;
        (self.perf.last_dt_ms, self.perf.frame_period_ms) = dt;
        (self.perf.full_inflight, self.perf.full_reg_pending) = full;
        (self.perf.value_motion, self.perf.value_limits, self.perf.meter) = (motion, limits, meter);
        (self.perf.motion_step_last, self.perf.motion_work_last) = (step_last, work_last);
        (self.perf.chunk_late, self.perf.late_readings) = (late, readings);
        (self.perf.pin_pass_steps, self.perf.pin_pass_frame, self.perf.pin_pass_gpu_ms, self.perf.pin_dispatch_at) = pin_pass;
        (self.perf.pin_escapes, self.perf.pin_reg_pending, self.perf.chunk_pass_dt) = (escapes, reg, pass_dt);
        self.perf.pin_done_at[0].store(done, SeqCst);
        out
    }

    /// The group's checks (see the module).
    #[inline(never)]
    pub(super) fn value_motion_checks(&mut self) -> Vec<SelfCheck> {
        let all: Vec<_> = (0..SETS)
            .filter_map(|k| {
                // Compiling them logs nothing, and takes seconds in a debug build: the work is alive.
                crate::diag::alive();
                CustomFormula::compile(FORMULA, &[(1e-13 + 2e-15 * k as f64, 0.0)]).map(Arc::new).ok()
            })
            .collect();
        let keys: std::collections::HashSet<u64> = all.iter().map(|f| f.shader.picture).collect();
        let able = keys.len() == SETS;
        let base = Case {
            name: "",
            frame_ms: 18,
            panel: PANEL,
            budget: BUDGET,
            rate: 1.0e6,
            keep: true,
            odd: Odd::None,
            on: true,
            low_rate: false,
            want: Want::default(),
        };
        let cases = [
            Case {
                name: "fast frames, 18 ms",
                want: Want { pictures: 2, multi: true, grew: true, newest: true, ..Want::default() },
                ..base
            },
            Case { name: "slow frames, 47 ms", frame_ms: 47, want: Want { pictures: 1, multi: true, ..Want::default() }, ..base },
            Case { name: "very slow frames, 120 ms", frame_ms: 120, want: Want { pictures: 1, ..Want::default() }, ..base },
            Case { name: "a pass of 60 ms", odd: Odd::Slow(2, 60.0), want: Want { cut: true, ..Want::default() }, ..base },
            // Just past the pin gate's 170 ms wait it finishes within a frame of it, before any frame can
            // see it late: its time, when it comes, cuts value refreshes out.
            Case { name: "a pass of 180 ms", odd: Odd::Slow(1, 180.0), want: Want { cut: true, ..Want::default() }, ..base },
            Case { name: "a pass of 300 ms, past the pin gate's wait", odd: Odd::Slow(1, 300.0), want: Want { late: true, ..Want::default() }, ..base },
            Case { name: "a pass that never finishes", odd: Odd::Never(1), want: Want { late: true, again: true, ..Want::default() }, ..base },
            // ⛔No pictures asked: with no reading its passes stay at their first size (limit 4), and a
            // picture here would take hundreds of them. What is asked is that none grows. Each takes 45 ms,
            // so its completion's stand-in, less two 18 ms frames, is 9 ms: within the target, where a
            // GPU reading would let the next grow.
            // A completion's stand-in comes PIN_PRICE_WAIT_FRAMES after its pass, by when the next has gone
            // out at the same size: only later passes could show a growth, so eight are asked for. Each
            // takes 40 ms, so its stand-in, less two 18 ms frames, is ~4 ms: where a GPU reading would let
            // the next pass double.
            Case {
                name: "a card that drops its times: no pass grows",
                keep: false,
                odd: Odd::All(40.0),
                want: Want { multi: true, passes: 8, ..Want::default() },
                ..base
            },
            // The start-up budget is then the floor of the opening guess (4e6 steps), above the calibrated
            // opening (12,899 steps): under the 8e6 the passes grow to, and under the dispatch ceiling at
            // the moving frames' 16x16 (4,717,693 on `CALIBRATION`), so it is what binds.
            Case {
                name: "a card whose worst rate is low, where the start-up budget binds",
                low_rate: true,
                want: Want { bound: true, ..Want::default() },
                ..base
            },
            Case { name: "the control, stage 2 (VALUE_REFRESH 1)", on: false, want: Want { none: true, ..Want::default() }, ..base },
        ];
        cases
            .iter()
            .map(|c| {
                let watch = able.then(|| self.value_motion_case(c, &all)).flatten();
                let (pass, result) = match &watch {
                    Some(w) => {
                        let want = c.want;
                        let mut missing = Vec::new();
                        let mut need = |ok: bool, what: &str| {
                            if !ok {
                                missing.push(what.to_string());
                            }
                        };
                        need(w.pictures >= want.pictures, "pictures while it moved");
                        need(!want.multi || w.multi, "a refresh of several passes");
                        need(!want.grew || w.grew, "a pass larger than its refresh's first");
                        need(!want.newest || w.newest, "the newest values' picture while it moved");
                        need(!want.cut || (w.cut && w.after_still > 0), "the cut-out, and refreshes again once still");
                        need(!want.again || (w.held_after >= 10 && w.after_still == 0), "refreshes wanted after a still frame and held while the late pass runs");
                        need(w.most >= want.passes, "that many passes in one refresh");
                        need(!want.late || w.late, "a late pass's refresh stopped");
                        need(!want.bound || w.bound > 0, "the start-up budget binding");
                        need(!want.none || (w.moving_passes == 0 && w.refreshes == 0), "nothing sent while it moved");
                        need(want.none || w.refreshes > 0, "a value refresh");
                        need(w.whole, "a whole picture of the values set, once still");
                        let secs = (w.took_ms as f64 / 1000.0).max(1e-3);
                        (
                            w.wrong.is_empty() && missing.is_empty(),
                            format!(
                                "{} frames in {secs:.1} s: {} value refreshes, {} passes ({:.1} a second, the largest {} steps), \
                                 {} pictures while it moved, {} first passes the start-up budget ({} at least) bound{}{}{}{}",
                                w.frames,
                                w.refreshes,
                                w.passes,
                                w.passes as f64 / secs,
                                w.largest,
                                w.pictures,
                                w.bound,
                                w.startup,
                                if w.cut { ", cut out" } else { "" },
                                if w.late { ", a late pass's refresh stopped" } else { "" },
                                if missing.is_empty() { String::new() } else { format!("; NOT SEEN: {}", missing.join(", ")) },
                                if w.wrong.is_empty() { String::new() } else { format!("; WRONG: {}", w.wrong.join("; ")) },
                            ),
                        )
                    }
                    None => (false, format!("no {SETS} formulas of {SETS} keys, no reference in 30 s, or no first picture")),
                };
                SelfCheck {
                    category: "Live budget",
                    name: format!("{NAME} ({})", c.name),
                    params: format!(
                        "{FORMULA} at 3.9e12x, {}x{}, planned and not drawn; a made-up GPU of {:.0e} steps a ms, times {}; {} ms a frame",
                        c.panel[0],
                        c.panel[1],
                        c.rate,
                        if c.keep { "kept" } else { "dropped" },
                        c.frame_ms,
                    ),
                    result,
                    threshold: "no value pass with another in flight; no first pass over the start-up budget, no pass over \
                                what its refresh's readings allow; none while cut out; a late pass stops its refresh; no \
                                mixing; whole once still; and what the case is there to see, seen",
                    pass,
                }
            })
            .collect()
    }
}

impl crate::FractadyneApp {
    // ---- stage 3: a moving deep view draws the values it is at, with a made-up GPU: `value_motion` ----
    pub(super) fn group_value_motion(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.value_motion_checks() {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
