//! The glide home: its timing, stops and animation.

use super::*;

/// "Zoom home" animation pacing: seconds per octave-ish of zoom-out, clamped so a
/// shallow view still glides and an extreme one doesn't take forever.
const HOME_SECONDS_PER_LOGMAG: f64 = 0.45;

/// The natural-log magnification a Home glide starts from, taken in LOG space. `magnification()`
/// is an `f64` and overflows to ∞ past ~1e308× (2^1024); from `ln(∞)` every frame of the glide
/// set the scale to 2^(−∞), which `mul_pow2` makes NaN, while the center stayed finite
/// (1 − e^(−∞) = 1). The view guard restored the last view and the glide poisoned it again, every
/// frame for its whole 9 s, then the view jumped to Home: the user's 2026-10-25 session, Home
/// clicked at 2^1214 during an auto-zoom dive; reproduced from 2^1663. Never below Home (0), and 0
/// for an unusable view, which Home then simply resets.
pub(crate) fn home_start_logmag(vp: &fractadyne_core::Viewport) -> f64 {
    let l2 = vp.log2_magnification();
    if l2.is_finite() { l2.max(0.0) * std::f64::consts::LN_2 } else { 0.0 }
}

#[cfg(test)]
#[path = "../tests/unit/home_anim/home_glide.rs"]
mod home_glide;

const HOME_MIN_SECONDS: f64 = 1.5;

const HOME_MAX_SECONDS: f64 = 9.0;

/// How long a Home glide over `logmag` (natural log of the magnification) takes.
pub(crate) fn home_glide_seconds(logmag: f64) -> f64 {
    (logmag * HOME_SECONDS_PER_LOGMAG).clamp(HOME_MIN_SECONDS, HOME_MAX_SECONDS)
}

/// ⭐A STEPPED HOME. Deeper than this (log₂ of the magnification, ≈1.8e19×) Home makes stops on
/// the way out ([`home_stops`]) and glides only from [`HOME_SMOOTH_LOG2`]. A glide is at most
/// [`HOME_MAX_SECONDS`], and from 1e4850× that is ~1,800 octaves a second: every frame is a new
/// view whose walk has just begun, shown with no pixel finished, and the held picture shrinks to a
/// speck in its average color — 9 s of solid panels of color (the user's recording, 2026-10-26).
/// No renderer draws that depth at that rate; a stop is a still view, which renders.
pub(crate) const HOME_STEP_FROM_LOG2: f64 = 64.0;

/// Where the stops end and the glide takes over (≈4,096×). Measured on PLUTO's RTX 3070 (dev.46,
/// 2^1663 at 4M auto iterations): a glide from 2^128 showed no live frame and finished no refresh
/// until ~2^13 — 7 s of the last stop's picture shrinking into its average color.
pub(crate) const HOME_SMOOTH_LOG2: f64 = 12.0;

/// The most stops a stepped Home makes.
pub(crate) const HOME_MAX_STOPS: usize = 12;

/// The longest a stop waits for its picture, and how long a finished one stays on screen. On PLUTO
/// uncapped, stops between 2^1088 and 2^128 took 0.9–1.5 s; deeper ones need longer.
pub(crate) const HOME_STOP_MAX_SECONDS: f64 = 3.0;
pub(crate) const HOME_STOP_SHOW_SECONDS: f64 = 0.5;

/// The depths (log₂ magnification) a Home from `start_l2` stops at on the way out, deepest first:
/// evenly spaced in the LOG of the depth — each about half the last, so few stops where they are
/// costly and more where they are cheap — at most [`HOME_MAX_STOPS`], the last at
/// [`HOME_SMOOTH_LOG2`] where the glide takes over. None from [`HOME_STEP_FROM_LOG2`] or shallower
/// (or for no number): those glide as before.
pub(crate) fn home_stops(start_l2: f64) -> Vec<f64> {
    if !(start_l2 > HOME_STEP_FROM_LOG2) {
        return Vec::new();
    }
    let n = ((start_l2 / HOME_SMOOTH_LOG2).log2().round() as usize).clamp(1, HOME_MAX_STOPS);
    let r = (HOME_SMOOTH_LOG2 / start_l2).powf(1.0 / n as f64);
    (1..=n).map(|k| if k == n { HOME_SMOOTH_LOG2 } else { start_l2 * r.powi(k as i32) }).collect()
}

/// Whether a stop reached at `arrived` is done at `now`: its picture (finished at `finished`) has
/// been on screen [`HOME_STOP_SHOW_SECONDS`], or none came in [`HOME_STOP_MAX_SECONDS`] and the
/// previous one, still held, gives way.
pub(crate) fn home_stop_done(now: f64, arrived: f64, finished: Option<f64>) -> bool {
    match finished {
        Some(f) => now - f >= HOME_STOP_SHOW_SECONDS,
        None => now - arrived >= HOME_STOP_MAX_SECONDS,
    }
}

/// An in-progress zoom-out to the home view (started by the Home button): the stops of a stepped
/// Home, if any, then a smooth glide.
pub(crate) struct HomeAnim {
    pub(crate) start_time: f64,
    pub(crate) duration: f64,
    /// Mandelbrot/main view: center when the animation began + its ln(magnification).
    pub(crate) m_start_center: (fractadyne_core::BigFloat, fractadyne_core::BigFloat),
    pub(crate) m_start_logmag: f64,
    /// The views' rotations when Home was pressed: they turn back to 0 along the way.
    pub(crate) m_start_rot: f64,
    pub(crate) j_start_rot: f64,
    /// Dual Julia view (only used when `dual`).
    pub(crate) j_start_center: (fractadyne_core::BigFloat, fractadyne_core::BigFloat),
    pub(crate) j_start_logmag: f64,
    pub(crate) dual: bool,
    /// The share of the start's log magnification the glide starts from: 1, or the last stop's
    /// after a stepped Home (the center still lerps from the start's, so the two phases join).
    pub(crate) glide_from: f64,
    /// A stepped Home's stops still to make (`None` once the glide has begun).
    pub(crate) steps: Option<HomeSteps>,
}

/// The stops of a stepped Home ([`home_stops`]): each a still view the app renders before the next.
pub(crate) struct HomeSteps {
    /// The deepest of the two views' log₂ magnifications at the start, and the stops (log₂, deepest
    /// first); each view stops at its own share of the start's depth.
    pub(crate) deepest_l2: f64,
    pub(crate) stops: Vec<f64>,
    /// The stop on screen, or next.
    pub(crate) next: usize,
    /// When the view reached it and the frame that rendered it first: a picture of the stop is a
    /// render tagged at or after that frame.
    pub(crate) arrived: Option<(f64, u64)>,
    /// When that picture was complete.
    pub(crate) finished: Option<f64>,
}

impl FractadyneApp {
    /// Begin a smooth zoom-out back to the home view. If already at (or near) home,
    /// just snaps via `reset_view`. `now` is the current app time (`ctx.input.time`).
    pub(crate) fn zoom_home(&mut self, now: f64) {
        // A universe has no 1× to glide back to: Home frames the pattern (and a drawing, the
        // drawing).
        if matches!(self.fractal, FractalKind::Life | FractalKind::LSystem) {
            self.reset_view();
            return;
        }
        let m_logmag = home_start_logmag(&self.viewport);
        let j_logmag = if self.dual { home_start_logmag(&self.julia_viewport) } else { 0.0 };
        let deepest = m_logmag.max(j_logmag);
        if deepest < 0.02 {
            self.reset_view();
            return;
        }
        let deepest_l2 = deepest / std::f64::consts::LN_2;
        let stops = home_stops(deepest_l2);
        let steps = (!stops.is_empty()).then_some(HomeSteps { deepest_l2, stops, next: 0, arrived: None, finished: None });
        // The glide after the stops covers what is left from the last one (`glide_from`).
        let glide_from = steps.as_ref().map_or(1.0, |s| HOME_SMOOTH_LOG2 / s.deepest_l2);
        self.home_anim = Some(HomeAnim {
            start_time: now,
            duration: home_glide_seconds(deepest * glide_from),
            m_start_center: (self.viewport.center_x.clone(), self.viewport.center_y.clone()),
            m_start_logmag: m_logmag,
            j_start_center: (
                self.julia_viewport.center_x.clone(),
                self.julia_viewport.center_y.clone(),
            ),
            j_start_logmag: j_logmag,
            m_start_rot: self.viewport.rotation,
            j_start_rot: self.julia_viewport.rotation,
            dual: self.dual,
            glide_from,
            steps,
        });
        self.center_expr = None; // heading home leaves the anchor behind
        self.pointer.zoom_vel = 0.0;
    }

    /// Put both views at the share `f` of their start depth on the Home path (the center lerps
    /// toward Home as the glide's does).
    fn home_place(&mut self, anim: &HomeAnim, f: f64) {
        self.viewport.home_lerp(self.fractal.default_center(), &anim.m_start_center, anim.m_start_logmag * f);
        // The turn goes back with the depth, the short way (the angle is in (-180, 180]).
        self.viewport.rotation = anim.m_start_rot * f.clamp(0.0, 1.0);
        if anim.dual {
            self.julia_viewport.home_lerp((0.0, 0.0), &anim.j_start_center, anim.j_start_logmag * f);
            self.julia_viewport.rotation = anim.j_start_rot * f.clamp(0.0, 1.0);
        }
    }

    /// The stop's own picture is on screen: each view's live texture holds a render complete for
    /// its ask (`ContentTrack::live_complete`) that is the stop's — this device's own render, tagged
    /// at or after the frame the view reached the stop, or a frame captured then at its depth
    /// (`RefCache::frozen_frame` / `frozen_l2`: a worker frame's ticket). ⚠A worker frame's tag
    /// carries `LIVE_TAG_BIT` and out-ranks every frame index, so a worker frame of the view BEFORE
    /// the jump, adopted just after it, passed for the stop's picture (stop 1 "finished" in 0.07 s,
    /// the start view held). ⚠The frozen latch is perturbation-only, so a DIRECT stop (2^12) never
    /// moved it and gave way with its picture on screen: the device's own render counts too —
    /// checked against the GPU's own account of the pixels (`ContentTrack::live_pixels_ok`) and the
    /// view this frame asked for, because a frame that dispatches nothing still stamps its tag, and
    /// the jump frame stamped the start view's complete picture as the stop's (stop 1 in 0.05 s).
    fn home_stop_pictured(&self, since_frame: u64, dual: bool) -> bool {
        let done = |v: usize, l2: f64| {
            let c = &self.perf.content[v];
            let r = &self.ref_cache[v];
            let reported = self.perf.pixels_stamp[v].load(std::sync::atomic::Ordering::SeqCst);
            let own = c.live_tag & crate::motion_worker::LIVE_TAG_BIT == 0
                && c.live_tag >= since_frame
                && c.live_stamp == self.perf.content_stamp_asked[v]
                && c.live_pixels_ok(reported);
            let latched = r.frozen_frame >= since_frame && (r.frozen_l2 - l2).abs() < 0.5;
            c.live_complete && (own || latched)
        };
        done(0, self.viewport.log2_magnification())
            && (!dual || done(1, self.julia_viewport.log2_magnification()))
    }

    /// A stepped Home's frame (`advance_home_anim`): reach the next stop, or wait at this one for its
    /// picture, show it, and move on; after the last, hand over to the glide. The views stand still
    /// at a stop — no interaction is stamped — so the app renders them as settled views and holds
    /// the last finished picture (at full size, `Perf::hold_home_step`) until the stop's own is.
    fn advance_home_steps(&mut self, anim: &mut HomeAnim, now: f64) {
        let Some(steps) = anim.steps.as_mut() else { return };
        match steps.arrived {
            None => {
                let f = steps.stops[steps.next] / steps.deepest_l2;
                steps.arrived = Some((now, self.perf.frame_idx));
                steps.finished = None;
                self.perf.hold_home_step = [true; 2];
                crate::diag::log_line(
                    "home",
                    &format!(
                        "stepped Home: stop {} of {} at 2^{:.1} (from 2^{:.1})",
                        steps.next + 1,
                        steps.stops.len(),
                        steps.stops[steps.next],
                        steps.deepest_l2,
                    ),
                );
                self.home_place(anim, f);
            }
            Some((at, since)) => {
                if steps.finished.is_none() && self.home_stop_pictured(since, anim.dual) {
                    steps.finished = Some(now);
                    crate::diag::log_line(
                        "home",
                        &format!("stepped Home: stop {} pictured after {:.2} s", steps.next + 1, now - at),
                    );
                }
                if home_stop_done(now, at, steps.finished) {
                    if steps.finished.is_none() {
                        crate::diag::log_line(
                            "home",
                            &format!(
                                "stepped Home: stop {} gave way after {HOME_STOP_MAX_SECONDS} s with no finished picture",
                                steps.next + 1
                            ),
                        );
                    }
                    steps.next += 1;
                    steps.arrived = None;
                    if steps.next >= steps.stops.len() {
                        // The last stop is the glide's start: from here, as an ordinary Home.
                        anim.steps = None;
                        anim.start_time = now;
                        self.perf.hold_home_step = [false; 2];
                    }
                }
            }
        }
    }

    /// Advance the active zoom-home animation by one frame. Returns true while it is
    /// still running (so the caller can keep requesting repaints).
    pub(crate) fn advance_home_anim(&mut self, ctx: &egui::Context) -> bool {
        let Some(mut anim) = self.home_anim.take() else {
            return false;
        };
        // Let the user grab control: any pan/zoom input cancels the glide in place.
        let interrupted = ctx.input(|i| {
            i.pointer.primary_down()
                || i.key_down(egui::Key::Space)
                || i.smooth_scroll_delta.y != 0.0
        });
        if interrupted {
            self.perf.hold_home_step = [false; 2];
            return false;
        }
        let now = ctx.input(|i| i.time);
        if anim.steps.is_some() {
            self.advance_home_steps(&mut anim, now);
            if anim.steps.is_some() {
                self.home_anim = Some(anim);
                return true;
            }
            // The last stop is done: the glide starts on THIS frame, from the stop's own view
            // (u = 0), so no settled frame comes between them. One did: no longer a stop, it began a
            // full-size walk, and the glide's hold served that walk's first pass — a black frame
            // between the last stop's picture and the glide (2^1663, 2026-10-26).
        }
        let u = ((now - anim.start_time) / anim.duration).clamp(0.0, 1.0);
        if u >= 1.0 {
            self.reset_view(); // exact home (center + zoom), invalidates references
            return false;
        }
        // Ease in/out (smoothstep) on the remaining log-magnification.
        let e = u * u * (3.0 - 2.0 * u);
        let remain = 1.0 - e;
        self.home_place(&anim, anim.glide_from * remain);
        // Treat the glide as interaction so AA stays off and references aren't
        // recomputed every frame (rebasing covers the motion; quality on settle).
        self.pointer.settle_t = [now; 2];
        self.home_anim = Some(anim);
        true
    }
}
