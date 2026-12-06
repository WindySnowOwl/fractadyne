//! MOTION REFRESHES FROM THE SECOND GPU (design/multi-gpu-live.md L3).
//!
//! While the view moves, the worker (`gpu_worker`) renders whole frames of it through the live
//! renderer and sends back their G-buffers; the window adopts each one that is newer than the
//! frame on screen as the frame it reprojects. The window's own refreshes carry on, on their own
//! clock (`RefCache::local_l2`), so the two GPUs' frames interleave and the display always shows
//! the newest real one.
//!
//! - **Offer** (`FractadyneApp::live_offer`, end of `build_params`): with the worker idle, a moving
//!   frame's params go to the worker as a whole frame of the LIVE view at the worker's own
//!   resolution, with a ticket recording the view. A pin frame's params describe the pinned view;
//!   they are re-aimed at the live view when it lies inside the pinned one, where every
//!   approximation made for the pinned view (series skip, BLA radii) still holds ([`LiveAim`]).
//!   A pan drag's frame computes no reference offset and offers nothing.
//! - **Collect** (`FractadyneApp::pump_live`): a finished frame waits in `Perf::live_ready`; a newer one
//!   replaces it.
//! - **Adopt** (`FractadyneApp::live_take`, in `build_params` once the frame's kind is known): only a
//!   frame that shows the live view better than the one on screen ([`frame_quality`]: sharper once
//!   magnified, and covering it), and only where it can be shown ([`adopt_target`]). While a
//!   worker frame is on screen, a window pin that cannot show the view better is abandoned
//!   (`PinStop::Superseded`). At equal resolutions the newest frame wins; a worker that has
//!   dropped its resolution does not replace a sharper pin with a blurrier frame.
//! - **Values** (stage 3, `VALUE_REFRESH` 2): a frame carries the custom formula's values it renders,
//!   goes on screen only on a frame that draws those values ([`takes_values`]), and ends only a pin
//!   of them ([`supersedes_values`]); the screen then holds a picture of known values.

use std::sync::Arc;
use std::time::Instant;

use crate::FractadyneApp;

/// What the app keeps of a motion refresh it gave the worker: the view the frame shows.
#[derive(Clone)]
pub(crate) struct LiveTicket {
    pub(crate) gen: u64,
    /// The frame whose params it renders — compared with `RefCache::frozen_frame`.
    pub(crate) frame: u64,
    pub(crate) center_bf: [fractadyne_core::BigFloat; 2],
    pub(crate) log2mag: f64,
    /// The rotation it renders at (design/view-rotation.md), held turned if the view turns on.
    pub(crate) rotation: f64,
    pub(crate) res: [u32; 2],
    /// log2 of its texels across the panel's width (`RefCache::frozen_res`).
    pub(crate) res_log2: f64,
    /// Its reference stopped short of the frame's ask (`render::ref_clamps`).
    pub(crate) clamped: bool,
    pub(crate) at: Instant,
    /// The custom formula's values it renders (`custom_key_for`, 0 for none): the values the frame
    /// that offered it drew ([`takes_values`]).
    pub(crate) values: u64,
}

/// A finished motion refresh waiting to be adopted.
pub(crate) struct LiveDelivery {
    pub(crate) ticket: LiveTicket,
    pub(crate) frame: Arc<fractadyne_gpu::AdoptFrame>,
    /// Its escape range (`GBuffer::escape_range`), fed to the window's palette normalization when
    /// the frame is adopted.
    pub(crate) esc_range: Option<(f32, f32)>,
    /// …and its fine escape histogram (`GBuffer::escape_hist`), whose quantile is the palette
    /// window's top.
    pub(crate) esc_hist: Option<fractadyne_gpu::NormHist>,
}

/// The live view a pin frame's params are re-aimed at (`build_params` saves it before shadowing
/// the view with the pin's): center, magnification, and span as the GPU takes it.
pub(crate) struct LiveAim {
    pub(crate) center_bf: [fractadyne_core::BigFloat; 2],
    pub(crate) log2mag: f64,
    pub(crate) delta_exp: i32,
    pub(crate) span: fractadyne_core::SpanMantissa,
    pub(crate) precision: usize,
}

/// Whether a view of span `(lx, ly)` centered `(dx, dy)` from another view's center lies inside
/// that view, of span `(tx, ty)` — all in one exponent's units.
pub(crate) fn view_inside(dx: f64, dy: f64, lx: f64, ly: f64, tx: f64, ty: f64) -> bool {
    let slack = 1.0 + 1.0e-9;
    dx.abs() + 0.5 * lx <= 0.5 * tx * slack && dy.abs() + 0.5 * ly <= 0.5 * ty * slack
}

/// One motion's worth of counts, logged when the motion ends.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LiveStats {
    pub(crate) offered: u32,
    pub(crate) delivered: u32,
    pub(crate) adopted_live: u32,
    pub(crate) adopted_hold: u32,
    /// No better than the frame already on screen when it came to be adopted ([`frame_quality`]).
    pub(crate) stale: u32,
    /// Overtaken by a real frame of this device at the current view.
    pub(crate) overtaken: u32,
    /// Window pins abandoned because an adopted frame was newer.
    pub(crate) superseded: u32,
    pub(crate) failed: u32,
    /// Pin frames that offered nothing: the live view had left the pinned one.
    pub(crate) outside: u32,
    /// Mostly interior under a cut-off reference while the autopilot dives: not adopted
    /// (`render::clamped_blackout`).
    pub(crate) cut_off: u32,
    /// Of other values than the frame that came to adopt it draws (stage 3, [`takes_values`]): not
    /// adopted.
    pub(crate) other_values: u32,
    pub(crate) ms_sum: f64,
    pub(crate) passes: u32,
    pub(crate) max_pass_ms: f64,
}

/// Where a worker frame goes on this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Adopt {
    /// This frame renders the current view itself and latches it: the worker's is older.
    Drop,
    /// Into the live G-buffer: this frame reprojects it, or snapshots it into the hold
    /// (`hold_copy`) before a walk composes over the live texture.
    Live,
    /// Into the hold the display serves while a walk composes underneath.
    Hold,
}

/// [`Adopt`] for a frame that is `real` (it iterates the current view and latches it: not a
/// reprojection, pin pass, pin start or split start), with the display gate as decided.
pub(crate) fn adopt_target(real: bool, display_hold: bool, hold_copy: bool) -> Adopt {
    if real {
        Adopt::Drop
    } else if display_hold && !hold_copy {
        Adopt::Hold
    } else {
        Adopt::Live
    }
}

/// Stage 3 (`VALUE_REFRESH` 2, `value_motion`): whether a worker frame of `ticket` values may go on
/// screen on a frame that draws `drawing` values. ⛔Adopted by its view alone, a value drag's worker
/// frames took the screen with their values unknown, and ended every value refresh on the window
/// (2026-12-05, step 4 case 4: 147 into the hold, 117 pins superseded, 84 value passes untimed, no
/// value picture). With stage 3 off, any frame, as before.
pub(crate) fn takes_values(value_motion: bool, ticket: u64, drawing: u64) -> bool {
    !value_motion || ticket == drawing
}

/// Stage 3: whether a worker frame on screen, a picture of `shown` values, may end a window pin of
/// `pin` values (`PinStop::Superseded`): only a pin of the same values, which it shows as well. A pin
/// of other values goes on to draw them. With stage 3 off, any pin, as before.
pub(crate) fn supersedes_values(value_motion: bool, shown: Option<u64>, pin: u64) -> bool {
    !value_motion || shown == Some(pin)
}

/// Whether a moving frame is one to offer the worker: no orbit statistics, and a family the chunk
/// passes draw (`live_offer` says why).
pub(crate) fn worker_draws(params: &fractadyne_gpu::MandelbrotParams) -> bool {
    params.iter_stats().is_empty() && params.resumable()
}

/// A worker pass at least this long is logged (`pump_live`): a single draw the card does not
/// interrupt, against a pass target of a few milliseconds.
pub(crate) const WORKER_LONG_PASS_MS: f64 = 100.0;

/// The always-on line for a worker pass of at least [`WORKER_LONG_PASS_MS`], out of a walk of
/// `passes`: what it ran, and what the pass before it took (what sized it).
pub(crate) fn long_pass_line(lp: &fractadyne_gpu::LongestPass, passes: u32) -> String {
    let what = if lp.cap > 0 {
        format!("up to {} steps for each of {} running samples", lp.cap, lp.samples)
    } else {
        format!("iterations [{}, {}) over {} samples", lp.range[0], lp.range[1], lp.samples)
    };
    let before = match (lp.index, lp.cap) {
        (0, _) => "the first of its walk".to_string(),
        (_, 0) => format!("the pass before it took {:.1} ms over {} iterations", lp.prev_ms, lp.prev_work),
        _ => format!("the pass before it took {:.1} ms for {} sample-steps", lp.prev_ms, lp.prev_work),
    };
    format!("⚠long worker pass: {:.0} ms, {what} (pass {} of {passes}); {before}", lp.ms, lp.index + 1)
}

/// A worker frame is aimed at this long from offer to answer.
pub(crate) const LIVE_TARGET_MS: f64 = 150.0;
/// The worker's resolution, as a fraction of the panel's, stays within this.
pub(crate) const LIVE_RES_MIN: f64 = 0.25;
pub(crate) const LIVE_RES_START: f64 = 0.5;

/// The worker's resolution moves on a ladder of this many rungs an octave of the panel's width
/// (`live_res_next`), each ~9% a side.
pub(crate) const LIVE_RES_RUNGS: f64 = 8.0;

/// The worker's next resolution fraction after a frame at `s` took `ms`: the area follows the
/// time (`√(target / ms)` on each side, at most a quarter either way per frame), on a ladder of
/// [`LIVE_RES_RUNGS`] rungs an octave, moving only when the time asks for a whole rung or more —
/// a frame within ~19% of the target (126–178 ms) keeps its size. A frame at a new size makes its
/// walk's state textures again: its first pass took a median 41.5 ms on the RTX 3080 against 7.3
/// at the size before (a Home-glide repro, 142 walks against 5, 2026-10-22), and following the
/// time continuously changed the size on nearly every frame.
pub(crate) fn live_res_next(s: f64, ms: f64) -> f64 {
    if !(ms.is_finite() && ms > 0.0) {
        return s;
    }
    let f = (LIVE_TARGET_MS / ms).sqrt().clamp(0.8, 1.25);
    let rung = |x: f64| x.log2() * LIVE_RES_RUNGS;
    let k = rung(s).round();
    let want = rung((s * f).clamp(LIVE_RES_MIN, 1.0));
    let k = if want >= k + 1.0 {
        want.floor()
    } else if want <= k - 1.0 {
        want.ceil()
    } else {
        k
    };
    2f64.powf(k / LIVE_RES_RUNGS).clamp(LIVE_RES_MIN, 1.0)
}

/// A walk's first pass at the size before it took at most about this long (a median 7–14 ms on
/// the RTX 3080, 2026-10-22); at a new size, what it took beyond this was the state textures made
/// again ([`live_res_after`]).
pub(crate) const LIVE_FIRST_PASS_MS: f64 = 15.0;

/// The worker's resolution after a delivered frame at `res` texels took `ms`, its walk's first
/// pass `first_ms`, the frame delivered before it having been at `last` ([`live_res_next`]). A
/// frame at a new size is judged without what its first pass spent making the walk's state
/// textures again: judged with it, the controller shrank after every change and grew back after
/// every frame that kept its size (the sizes cycling 2.1M, 3.0M, 2.5M, 2.5M, 3.6M samples, RTX
/// 3080, 2026-10-22); not judged at all, it shrank half as fast into a costly view (443 ms frames
/// against 275 in a Home glide).
pub(crate) fn live_res_after(s: f64, ms: f64, first_ms: f64, res: [u32; 2], last: Option<[u32; 2]>) -> f64 {
    let rebuild = if last != Some(res) && first_ms.is_finite() { (first_ms - LIVE_FIRST_PASS_MS).max(0.0) } else { 0.0 };
    live_res_next(s, ms - rebuild)
}

/// How well a frame rendered at magnification `2^l2_frame`, with `2^res_log2` texels across the
/// panel's width, shows the view at `2^l2_now`, as a log2: the texels a screen pixel gets once it
/// is magnified (capped at 1), times the share of the screen it covers (a deeper frame shrinks to a
/// patch on a zoom out). 0 = sharp and whole. Two frames rank the same at every later view of a
/// dive: both are magnified alike from here on.
pub(crate) fn frame_quality(res_log2: f64, l2_frame: f64, l2_now: f64) -> f64 {
    (res_log2 + l2_frame - l2_now).min(0.0) + (l2_now - l2_frame).min(0.0)
}

/// Content tags of adopted worker frames (`ContentTrack::live_tag`): apart from every frame index.
pub(crate) const LIVE_TAG_BIT: u64 = 1 << 62;

impl FractadyneApp {
    /// The worker's next motion refresh, offered at the end of `build_params` for view 0. `real`:
    /// `params` describe a whole frame of the view at `center_bf` / `log2mag` (a perturbation mode
    /// with its reference, not a pan drag). `aim`: on a pin frame, the live view to re-aim them at.
    /// `values`: the custom formula's values `params` draw. Off the moment the view stops moving: the
    /// job in flight is canceled and the motion's counts are logged.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn live_offer(
        &mut self,
        params: &fractadyne_gpu::MandelbrotParams,
        interacting: bool,
        real: bool,
        center_bf: &[fractadyne_core::BigFloat; 2],
        log2mag: f64,
        aim: Option<LiveAim>,
        panel: [u32; 2],
        values: u64,
    ) {
        let v = 0;
        let Some(w) = self.gpu_worker.as_ref().filter(|w| w.alive()) else { return };
        let Some(window) = self.render_state.as_ref().map(|r| r.device.clone()) else { return };
        if crate::tunables::cost().worker_motion == 0 {
            return;
        }
        if !interacting {
            if let Some(t) = self.perf.live_job[v].take() {
                w.cancel_live(t.gen);
            }
            self.perf.live_ready[v] = None;
            let s = std::mem::take(&mut self.perf.live_stats[v]);
            if s.offered > 0 {
                crate::diag::log_line(
                    "worker",
                    &format!(
                        "motion: {} frames from the worker GPU ({} offered, {:.0} ms each, {:.1} passes, longest pass {:.0} ms, \
                         res {:.2}); adopted {} live + {} into the hold; {} no better than the screen, {} overtaken, {} pins superseded, \
                         {} pin frames outside{}{}{}",
                        s.delivered,
                        s.offered,
                        s.ms_sum / s.delivered.max(1) as f64,
                        s.passes as f64 / s.delivered.max(1) as f64,
                        s.max_pass_ms,
                        self.perf.live_res[v],
                        s.adopted_live,
                        s.adopted_hold,
                        s.stale,
                        s.overtaken,
                        s.superseded,
                        s.outside,
                        if s.cut_off > 0 { format!(", {} mostly interior under a cut-off reference (held back)", s.cut_off) } else { String::new() },
                        if s.other_values > 0 { format!(", {} of other values than drawn (not adopted)", s.other_values) } else { String::new() },
                        if s.failed > 0 { format!(", {} failed", s.failed) } else { String::new() },
                    ),
                );
            }
            return;
        }
        if !real || self.perf.live_job[v].is_some() || self.perf.worker_job.is_some() {
            return;
        }
        // ⭐A frame that accumulates ORBIT STATISTICS is not offered (2026-11-19): the twin cannot
        // walk it (`fractadyne_gpu::walkable` — a walk's aux plane comes back `AUX_NONE`, which
        // stripe-average coloring showed as one flat color on most frames of a deep zoom), and in one
        // pass it fits only where the window is quick anyway (≤ 1e9 pixel-steps against the
        // maintainer's 294,202 px × 17,185 iterations); offered, every such frame failed on the
        // worker. The settled samples (L2, the export renderer) still go to the worker.
        // Decomposition's final angle alone could walk on the twin since coloring plan B8 (its
        // resolve writes the angle), but the worker's aux readback and the window's adoption of it
        // have no test of their own, so it is not offered either (TODO.md).
        // ⭐Nor is a frame of a family the twin cannot walk (2026-11-29, `MandelbrotParams::resumable`),
        // for the same reason: one pass holds it only where the window is quick anyway.
        if !worker_draws(params) {
            return;
        }
        // Within the second device's reference budget (`gpu_worker::reference_budget`): a moving
        // reference is small, but a frame may still carry a settled one.
        if crate::gpu_worker::reference_bytes(params) > self.worker_ref_budget {
            return;
        }
        let s = self.perf.live_res[v];
        let res = [
            ((panel[0] as f64 * s).round() as u32).max(16),
            ((panel[1] as f64 * s).round() as u32).max(16),
        ];
        let mut p = params.headless();
        p.tile = None;
        p.chunk_range = None;
        p.chunk_idx = 0;
        p.split = [1, 0];
        p.ss = 1;
        p.jitter = [0.0, 0.0];
        p.probe_nonce = 0;
        p.chunk_walk = 0;
        p.resolution = res;
        // A pin frame's params describe the pinned view: re-aim them at the live one, if it lies
        // inside the pinned view (so the pin's approximations hold for it) — else offer nothing.
        let (center_bf, log2mag) = match &aim {
            None => (center_bf.clone(), log2mag),
            Some(a) => {
                let Some(rp) = self.ref_cache[v].ref_pt.as_ref() else { return };
                let de = params.delta_exp;
                let dx = fractadyne_core::ref_offset_mantissa(&a.center_bf[0], &center_bf[0], de, a.precision);
                let dy = fractadyne_core::ref_offset_mantissa(&a.center_bf[1], &center_bf[1], de, a.precision);
                // The spans are along the screen's axes: so must the offset be, on a turned view.
                let (dx, dy) = fractadyne_core::plane_in_screen_axes(params.rotation, (dx, dy));
                let k = ((a.delta_exp - de) as f64).exp2();
                if !view_inside(dx, dy, a.span.x * k, a.span.y * k, params.span_mantissa.x, params.span_mantissa.y) {
                    self.perf.live_stats[v].outside += 1;
                    return;
                }
                p.ref_offset = fractadyne_gpu::RefOffset::from_df32(
                    fractadyne_core::ref_offset_mantissa(&a.center_bf[0], &rp[0], a.delta_exp, a.precision),
                    fractadyne_core::ref_offset_mantissa(&a.center_bf[1], &rp[1], a.delta_exp, a.precision),
                );
                p.delta_exp = a.delta_exp;
                p.span_mantissa = a.span;
                (a.center_bf.clone(), a.log2mag)
            }
        };
        self.perf.live_gen += 1;
        let gen = self.perf.live_gen;
        let job = crate::gpu_worker::LiveJob {
            view: v,
            gen,
            with_aux: !params.iter_stats().is_empty(),
            params: p,
            window,
            pass_ms: crate::tunables::cost().worker_pass_ms,
        };
        if w.submit_live(job) {
            self.perf.live_job[v] = Some(LiveTicket {
                gen,
                frame: self.perf.frame_idx,
                center_bf,
                log2mag,
                rotation: params.rotation,
                res,
                res_log2: (res[0] as f64 / panel[0].max(1) as f64).log2(),
                // `live_ref_fields` clamps a partial reference's count to `orbit_len - 1`.
                clamped: self.ref_cache[v].partial && params.max_iter >= self.ref_cache[v].orbit_len.saturating_sub(1),
                at: Instant::now(),
                values,
            });
            self.perf.live_stats[v].offered += 1;
        }
    }

    /// Collect the worker's finished motion refreshes (from `pump_worker`).
    pub(crate) fn pump_live(&mut self) {
        let Some(w) = self.gpu_worker.as_ref() else { return };
        let mut answers = Vec::new();
        while let Some(d) = w.try_recv_live() {
            answers.push(d);
        }
        for d in answers {
            let v = d.view.min(1);
            let Some(ticket) = self.perf.live_job[v].take_if(|t| t.gen == d.gen) else { continue };
            let ms = ticket.at.elapsed().as_secs_f64() * 1000.0;
            let st = &mut self.perf.live_stats[v];
            match d.frame {
                Some(frame) => {
                    st.delivered += 1;
                    st.ms_sum += ms;
                    st.passes += d.walk.passes;
                    st.max_pass_ms = st.max_pass_ms.max(d.walk.max_pass_ms);
                    // A worker pass this long held up the card: on a same-card worker, every frame
                    // the window draws waits behind it. Always logged, with what sized it.
                    if let Some(lp) = d.walk.longest.filter(|lp| lp.ms >= WORKER_LONG_PASS_MS) {
                        crate::diag::log_line("worker", &long_pass_line(&lp, d.walk.passes));
                    }
                    self.perf.live_res[v] = live_res_after(self.perf.live_res[v], ms, d.walk.first_ms, ticket.res, self.perf.live_res_size[v]);
                    self.perf.live_res_size[v] = Some(ticket.res);
                    // The worker GPU's time on this frame (its walk), for the panel's engine room.
                    crate::blinken::events::emit(
                        v,
                        crate::blinken::events::Kind::PassTimed,
                        crate::blinken::events::Pass::Worker as u32,
                        ticket.frame as u32,
                        d.walk.ms as f32,
                    );
                    if crate::diag::trace_on("live") {
                        crate::diag::trace(
                            "live",
                            format!(
                                "worker v={v} f={} frame of f{} at {}x{} in {ms:.0} ms ({} passes, walk {:.0} ms, longest {:.0}, read {:.1}, \
                                 upload {:.1}) next res {:.2}",
                                self.perf.frame_idx,
                                ticket.frame,
                                ticket.res[0],
                                ticket.res[1],
                                d.walk.passes,
                                d.walk.ms,
                                d.walk.max_pass_ms,
                                d.read_ms,
                                d.upload_ms,
                                self.perf.live_res[v],
                            ),
                        );
                    }
                    // The autopilot keeps its last valid frame rather than this one, as it does a pin's.
                    let px = (ticket.res[0] as u64 * ticket.res[1] as u64).min(u32::MAX as u64) as u32;
                    let escaped = (d.escaped_share * px as f64).round() as u32;
                    if v == 0 && self.autopilot.active && crate::render::clamped_blackout(ticket.clamped, escaped, px) {
                        self.perf.live_stats[v].cut_off += 1;
                        continue;
                    }
                    self.perf.live_ready[v] = Some(LiveDelivery { ticket, frame, esc_range: d.esc_range, esc_hist: d.esc_hist });
                }
                None => {
                    if let Some(e) = d.err {
                        st.failed += 1;
                        if st.failed == 1 {
                            crate::diag::log_line("worker", &format!("a motion refresh failed on the worker GPU: {e}"));
                        }
                    }
                }
            }
        }
    }

    /// The worker frame to adopt on this frame of view `v` (the live view at `2^l2_now`, drawing the
    /// custom formula's `drawing` values), and whether it goes into the hold — `None` when there is
    /// none, it is of other values ([`takes_values`]), or it does not show the view better than the
    /// frame on screen ([`frame_quality`]; a tie goes to the newer), or this frame renders the current
    /// view itself ([`adopt_target`]).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn live_take(
        &mut self,
        v: usize,
        interacting: bool,
        l2_now: f64,
        real: bool,
        display_hold: bool,
        hold_copy: bool,
        drawing: u64,
    ) -> Option<(LiveDelivery, bool)> {
        if v != 0 || !interacting {
            return None;
        }
        let d = self.perf.live_ready[v].take()?;
        if !takes_values(self.perf.value_motion, d.ticket.values, drawing) {
            self.perf.live_stats[v].other_values += 1;
            return None;
        }
        let rc = &self.ref_cache[v];
        let better = rc.frozen_center.is_none() || {
            let new = frame_quality(d.ticket.res_log2, d.ticket.log2mag, l2_now);
            let old = frame_quality(rc.frozen_res, rc.frozen_l2, l2_now);
            new > old + 1.0e-9 || (new >= old - 1.0e-9 && d.ticket.frame > rc.frozen_frame)
        };
        let st = &mut self.perf.live_stats[v];
        if !better {
            st.stale += 1;
            return None;
        }
        match adopt_target(real, display_hold, hold_copy) {
            Adopt::Drop => {
                st.overtaken += 1;
                None
            }
            Adopt::Live => {
                st.adopted_live += 1;
                self.perf.live_adopted_total[v] += 1;
                Some((d, false))
            }
            Adopt::Hold => {
                st.adopted_hold += 1;
                self.perf.live_adopted_total[v] += 1;
                Some((d, true))
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/motion_worker/tests.rs"]
mod tests;
