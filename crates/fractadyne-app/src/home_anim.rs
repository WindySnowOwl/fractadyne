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
