//! Auto-zoom autopilot: a hands-free dive toward detail (View menu / A key; Esc or any input stops).
//!
//! ⭐**The goal is a point IN THE FRACTAL, and it is a point ON THE BOUNDARY.** The first version
//! re-picked the single highest-scoring cell of its probe every evaluation and eased a screen-space
//! pivot toward it. Measured from a user's 2.6e19 spiral view (2026-09-19): consecutive picks
//! jumped a median 0.37 screen heights, 72% of evaluations jumped over a quarter of the screen, and
//! the pivot — chasing picks that alternated between clusters in opposite corners — settled on
//! their AVERAGE, which is the flat gap between them. Every pick was detail; the point actually
//! being zoomed was not, and after 89 s the dive reached 1e37 with no boundary left in view. So:
//!
//! - the goal is scored on the shader's distance estimate and must itself be a boundary cell —
//!   only boundary points have unbounded detail, so zooming about one never runs out of it. What
//!   the score MAXIMIZES is how many octaves the dive can descend about the cell ([`Probe::depth`],
//!   floored at the depth the estimate is trustworthy to); boundary density over a neighborhood
//!   and nearness to the center only discount that. Maximizing the DENSITY instead — which is what
//!   the first rewrite did — aims at the centroid of the structure, and the centroid of a spiral is
//!   its empty eye;
//! - it is carried through every zoom and pan (`after_zoom`), so it stays on its content between
//!   evaluations instead of staying on a SCREEN position the content has moved away from;
//! - it is kept on its piece of the edge — each look moves it back onto the edge ACROSS the edge
//!   only, using the probe's distance estimate and normal, never along it (`project_onto_edge`) —
//!   and abandoned only for a region twice as APPEALING (with a cooldown), when its own runway
//!   runs out, or when it is lost. ⭐Depth ranks candidates but must never be the thing compared
//!   in that ratio: it saturates, and `best` is a maximum over the whole frame, so a depth-weighted
//!   ratio sits pinned at the cap and retargets on any dip — see the rule in `choose_goal`;
//! - the camera eases: the aim closes on the goal, the aim drifts to the center of the screen, and
//!   the zoom speed ramps in and slows through a turn.

use crate::{FractadyneApp, ZOOM_RATE};
use eframe::egui;

/// Auto-zoom autopilot: baseline seconds between target re-evaluations (grows adaptively with
/// depth, since deep frames are slower — see `autopilot_step`).
const AUTOPILOT_EVAL_INTERVAL: f64 = 0.35;
/// Depth (log₂ magnification) up to which the dive glides smoothly. Past this, each frame is too
/// slow to animate a continuous glide, so the autopilot switches to a stepped dive: pick a target,
/// then jump the zoom by a fixed factor. Choppy, but it keeps descending toward detail at extreme
/// depth. The overall stop depth is the user's dive limit (`autopilot_dive_log2`).
const AUTOPILOT_SMOOTH_LOG2: f64 = 900.0; // ≈ 1e271×
/// Stepped-dive magnification jump per re-evaluation, in log₂ (2.0 ⇒ ×4 per step).
const AUTOPILOT_STEP_LOG2: f64 = 2.0;
/// Cells in the steering probe (the old 56×56), laid out at the view's aspect so they are square.
const PROBE_CELLS: f64 = 3136.0;
/// Time constant (s) of EACH of the two eases that carry the aim onto the goal (see `glide_step`),
/// net of the zoom pushing the goal away — so the approach takes the same time at every zoom-rate
/// setting. Two stages of 0.35 s settle 95% of a turn in ≈1.7 s.
const AIM_TAU: f64 = 0.35;
/// Time constant (s, at the default zoom rate) of the aim drifting to the middle of the screen.
const CENTER_TAU: f64 = 2.0;
/// How far off center (fraction of the screen's short side) the aim may sit before the pan above
/// touches it at all. Inside this, the dive is a pure zoom and the picture does not slide.
const CENTER_DEAD: f64 = 0.10;
/// Time constant (s) of every zoom-speed change: the start, a slow-down for a turn, the resume.
const SPEED_TAU: f64 = 0.4;
/// Seconds after a retarget during which only a LOST goal may retarget again.
const RETARGET_COOLDOWN: f64 = 1.5;
/// Pinned walks that complete with no escaped pixel, in a row, before the dive is called a dead
/// end: the view has nothing at this iteration count, and diving blind only magnifies the hold.
const BLANK_WALKS_DEAD_END: u32 = 3;
/// The longest a dive holds still for its reference (`RefWait`) before calling the view a dead
/// end after all. The settled build at the user's 2^594 stop took 1.1 s; this bounds one that
/// cannot grow.
pub(crate) const REF_WAIT_MAX: f64 = 60.0;
/// A stepped dive that has waited this long for a frame at its depth is logged as stalled (seconds).
pub(crate) const STEP_WAIT_WARN: f64 = 10.0;

/// Whether the frame on screen, adopted at `2^frozen_l2`, lets a stepped dive at `2^l2` take its
/// next step: it must be within an octave of the dive's depth. The render path asks the same before
/// letting a worker frame stop the refresh that would provide one.
pub(crate) fn step_frame_ready(l2: f64, frozen_l2: f64) -> bool {
    l2 - frozen_l2 < 1.0
}

/// Whether a stepped dive waiting since `since` has stalled by `now` ([`STEP_WAIT_WARN`]).
pub(crate) fn step_stalled(since: Option<f64>, now: f64) -> bool {
    since.is_some_and(|t0| now - t0 > STEP_WAIT_WARN)
}
/// Iterations below a probe's cap at which an escaped cell counts as having run up to it (smooth
/// counts land within about one iteration of the step a pixel escaped on).
const CAP_MARGIN: f32 = 4.0;

/// What a dive does about a reference that is clamping its view (`RefCache::growth_deferred`).
///
/// ⭐**An empty view under a truncated reference is not a dead end** (2026-11-01, the user's
/// "it stopped because it couldn't find detail", twice, at 2^585 and 2^594). A reference that
/// stops at a minibrot's period serves a view exactly while the period's wrap error is small
/// against it; dive deeper and the same orbit counts as truncated (`partial`). A MOVING view's
/// reference may not grow (`render::live_orbit_cap`, which bounds motion frames' cost), so every
/// frame and every steering probe was capped at ~259,050 iterations while the pixels escape at
/// 259,04x to 259,12x: the probe read all-interior one look after reading every cell escaped,
/// and the dive stopped. A hand-driven view grows its reference as soon as it stops moving; a
/// dive never stops, so it holds still until the reference serves the view, then carries on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RefWait {
    /// Not holding: steer as usual.
    Steer,
    /// Hold still: the view settles and the reference grows by the settled path.
    Hold,
    /// The reference no longer clamps the view: dive on.
    Resume,
    /// Held `REF_WAIT_MAX` and it still clamps: a dead end after all.
    GiveUp,
}

/// The hold's next step, from when it began (`None` = not holding), the app time, and whether the
/// reference still clamps the view.
pub(crate) fn ref_wait_step(since: Option<f64>, now: f64, growth_deferred: bool) -> RefWait {
    match since {
        None => RefWait::Steer,
        Some(_) if !growth_deferred => RefWait::Resume,
        Some(t0) if now - t0 > REF_WAIT_MAX => RefWait::GiveUp,
        Some(_) => RefWait::Hold,
    }
}

/// What the dive puts first (the panel's Navigate ▸ Auto-zoom ▸ Priority; `--autopilot-priority`).
///
/// Either way the screen never shows a frame that has not been proven to hold a picture
/// (design/verified-present.md); the priorities differ in what a refresh must reach before it
/// replaces the picture, and in whether the zoom waits for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AutopilotPriority {
    /// Zoom at the set rate. A refresh lands as soon as its picture has stopped changing
    /// (`render::RefreshPolicy::Converged`), at the adaptive motion resolution; between refreshes
    /// the held frame follows the zoom and softens.
    #[default]
    Speed,
    /// Every refresh is a fully resolved frame at native resolution, and the zoom is paced so
    /// the held frame never magnifies far before the next one lands (`quality_speed_cap`): a
    /// slower dive that is crisp at every moment.
    Quality,
}

impl AutopilotPriority {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Speed => "speed",
            Self::Quality => "quality",
        }
    }

    pub(crate) fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "speed" => Some(Self::Speed),
            "quality" => Some(Self::Quality),
            _ => None,
        }
    }
}

/// What the dive aims at (the panel's Navigate ▸ Auto-zoom ▸ Target; `--autopilot-target`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AutopilotTarget {
    /// The detail-richest point of the fractal's edge in view, re-chosen as the dive goes
    /// (`choose_goal`), steered by the shader's distance estimate.
    #[default]
    Detail,
    /// The nearest Misiurewicz point: detected and solved once, to the dive limit's depth, then
    /// held EXACTLY — its screen position is recomputed from the arbitrary-precision coordinate
    /// every frame, never carried as a screen fraction. Around a Misiurewicz point the structure
    /// repeats every log₂|λ| octaves, so this dive never runs out of detail.
    Misiurewicz,
}

impl AutopilotTarget {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Detail => "detail",
            Self::Misiurewicz => "misiurewicz",
        }
    }

    pub(crate) fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "detail" => Some(Self::Detail),
            "misiurewicz" | "misi" => Some(Self::Misiurewicz),
            _ => None,
        }
    }
}

/// A Misiurewicz point the dive is locked onto, exact to the depth it was solved for.
#[derive(Clone, Debug)]
pub(crate) struct MisiTarget {
    pub(crate) cx: fractadyne_core::BigFloat,
    pub(crate) cy: fractadyne_core::BigFloat,
    pub(crate) preperiod: u32,
    pub(crate) period: u32,
    /// `log₂|λ|`: octaves per repeat of the structure, when the multiplier could be computed.
    pub(crate) repeat_oct: Option<f64>,
    pub(crate) twist_deg: Option<f64>,
    /// The depth (log₂ magnification) the coordinate is accurate to.
    pub(crate) solved_l2: f64,
    /// Solved by the last stage planned: to the dive limit the solve started under.
    pub(crate) complete: bool,
}

/// The off-thread detect + solve that produces a [`MisiTarget`] (the same worker shape as the
/// Go-to dialog's "Find near view": detection at the view's scale, then Newton). ⭐**In STAGES**
/// ([`misi_stages`]): first a little past the view, so the dive starts in seconds, then deeper,
/// each stage seeded by the last, while the dive runs. Solving straight for the dive's limit ran
/// every Newton step at the limit's precision: at 1e5000× (~16,700 bits) and a ~260k-iteration
/// orbit, the dive sat still for minutes with nothing to show (the user, 2026-11-01).
///
/// Dropping it stops the worker (`cancel`): a stopped dive, or a new solve, does not leave a core
/// busy with the old one.
pub(crate) struct MisiSolve {
    pub(crate) rx: std::sync::mpsc::Receiver<MisiMsg>,
    pub(crate) started: std::time::Instant,
    /// When the progress toast was last refreshed (app time).
    pub(crate) toast_t: f64,
    pub(crate) cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The worker's latest report, for the toasts.
    pub(crate) progress: std::sync::Arc<std::sync::Mutex<MisiProgress>>,
    /// The dive has caught up with the solved depth and is waiting (logged once per stage).
    pub(crate) waiting: Option<u32>,
}

impl Drop for MisiSolve {
    fn drop(&mut self) {
        self.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// What the solve worker sends.
pub(crate) enum MisiMsg {
    /// The detector named the point, after `secs`.
    Detected { preperiod: u32, period: u32, secs: f64 },
    /// Stage `stage` of `stages` solved: the target, exact to its `solved_l2`.
    Stage { target: MisiTarget, stage: u32, stages: u32, secs: f64 },
    /// It failed (at stage `stage`; 0 = before any solved).
    Failed { why: MisiMiss, stage: u32 },
}

/// Where the solve worker has got to.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MisiProgress {
    /// The point, once detected.
    pub(crate) kp: Option<(u32, u32)>,
    /// The stage being solved (from 1; 0 = still detecting), of `stages`, and its depth.
    pub(crate) stage: u32,
    pub(crate) stages: u32,
    pub(crate) stage_l2: f64,
    /// The core's latest report.
    pub(crate) last: Option<fractadyne_core::SolveProgress>,
}

/// The depths a Misiurewicz target is solved to, in order, ending at `target_l2`: `cur_l2` plus
/// `first_oct` (`tunables::MISI_FIRST_STAGE_OCT_DEFAULT`), then doubling, each stage at least
/// `first_oct` deeper. Newton seeded from a stage converges at twice its precision in a step or
/// two, so the schedule costs about two steps at the final precision, where one solve at the
/// target from the view took five to eight.
pub(crate) fn misi_stages(cur_l2: f64, target_l2: f64, first_oct: f64) -> Vec<f64> {
    let cur = cur_l2.max(0.0);
    let first = first_oct.max(1.0);
    let mut out = Vec::new();
    let mut next = (cur + first).min(target_l2);
    loop {
        out.push(next);
        if next >= target_l2 {
            return out;
        }
        next = (next * 2.0).max(next + first).min(target_l2);
    }
}

/// The solve worker's stages, after detection named `kp`: each of `stages` in order, seeded by the
/// last stage's point (the first by `center`), sending a `Stage` for each that solves and a
/// `Failed` for the first that does not; nothing for a canceled one, or once the dive has dropped
/// the solve. `solve` is one stage's Newton solve (`find_misiurewicz_with`); the "is this the
/// point in view?" test stays about the view the dive started from (`log2_seed` = `cur_l2`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_misi_stages(
    center: [fractadyne_core::BigFloat; 2],
    kp: (u32, u32),
    cur_l2: f64,
    stages: &[f64],
    progress: &std::sync::Mutex<MisiProgress>,
    tx: &std::sync::mpsc::Sender<MisiMsg>,
    t0: std::time::Instant,
    mut solve: impl FnMut(
        &[fractadyne_core::BigFloat; 2],
        fractadyne_core::SolveScale,
    ) -> Result<fractadyne_core::Misiurewicz, fractadyne_core::MisiurewiczMiss>,
) {
    let (k, p) = kp;
    let n = stages.len() as u32;
    let mut seed = center;
    let mut lam: Option<fractadyne_core::Multiplier> = None;
    for (i, &stage_l2) in stages.iter().enumerate() {
        let stage = i as u32 + 1;
        if let Ok(mut g) = progress.lock() {
            g.kp = Some(kp);
            g.stage = stage;
            g.stage_l2 = stage_l2;
            g.last = None;
        }
        let why = match solve(&seed, fractadyne_core::SolveScale { log2_seed: cur_l2, log2_target: stage_l2 }) {
            Ok(m) => {
                // The multiplier once, at the first stage's precision: the octaves per repeat and
                // the twist need only a few digits.
                if lam.is_none() {
                    let prec = fractadyne_core::precision_for_octaves(stage_l2.max(0.0).ceil() as u64);
                    lam = fractadyne_core::misiurewicz_multiplier(&m.cx, &m.cy, m.preperiod, m.period, 0, prec);
                }
                seed = [m.cx.clone(), m.cy.clone()];
                let target = MisiTarget {
                    cx: m.cx,
                    cy: m.cy,
                    preperiod: m.preperiod,
                    period: m.period,
                    repeat_oct: lam.as_ref().map(|l| l.log2_abs),
                    twist_deg: lam.as_ref().map(|l| l.arg.to_degrees()),
                    solved_l2: stage_l2,
                    complete: stage == n,
                };
                let secs = t0.elapsed().as_secs_f64();
                if tx.send(MisiMsg::Stage { target, stage, stages: n, secs }).is_err() {
                    return;
                }
                continue;
            }
            Err(fractadyne_core::MisiurewiczMiss::Cancelled) => return,
            Err(fractadyne_core::MisiurewiczMiss::TooFar { log2_view_widths }) => {
                MisiMiss::OffScreen { preperiod: k, period: p, log2_view_widths }
            }
            Err(fractadyne_core::MisiurewiczMiss::NotPreperiodic { .. }) | Err(fractadyne_core::MisiurewiczMiss::NotConverged) => {
                MisiMiss::NotSolved { preperiod: k, period: p }
            }
            Err(fractadyne_core::MisiurewiczMiss::BadRequest) => MisiMiss::Refused,
        };
        let _ = tx.send(MisiMsg::Failed { why, stage });
        return;
    }
}

/// What a Misiurewicz dive does at depth `l2` with a target exact to `solved_l2`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MisiGate {
    /// Dive on: short of the solved depth, or the target is solved to the dive's limit.
    Dive,
    /// Wait as a moving view: the dive caught up with a refinement still running.
    Hold,
    /// Stop here: the coordinate is exact no deeper.
    Stop(MisiStop),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MisiStop {
    /// A later stage failed.
    RefineFailed,
    /// Every stage solved, to the limit the dive had when it started; the limit was raised since.
    LimitRaised,
}

/// [`MisiGate`] for a target exact to `solved_l2` (`complete`: by the last stage planned), at depth
/// `l2` of a dive whose limit is now `dive_log2`, while a refinement is (`refining`) or is not
/// running. Past `solved_l2` the dive would steer onto the coordinate's error.
pub(crate) fn misi_gate(l2: f64, solved_l2: f64, complete: bool, dive_log2: f64, refining: bool) -> MisiGate {
    if l2 < solved_l2 || solved_l2 >= dive_log2 {
        MisiGate::Dive
    } else if refining {
        MisiGate::Hold
    } else if complete {
        MisiGate::Stop(MisiStop::LimitRaised)
    } else {
        MisiGate::Stop(MisiStop::RefineFailed)
    }
}

/// The share of the current phase done, 0..=100, from a core report.
pub(crate) fn misi_percent(p: Option<fractadyne_core::SolveProgress>) -> u32 {
    use fractadyne_core::SolveProgress as P;
    let (done, of) = match p {
        Some(P::Detect { done, of }) | Some(P::Newton { done, of, .. }) | Some(P::Verify { done, of }) => (done, of),
        None => (0, 1),
    };
    ((done as f64 / of.max(1) as f64) * 100.0).clamp(0.0, 100.0) as u32
}

/// The Newton step a core report is in (1 before any).
pub(crate) fn misi_step(p: Option<fractadyne_core::SolveProgress>) -> u32 {
    match p {
        Some(fractadyne_core::SolveProgress::Newton { step, .. }) => step,
        _ => 1,
    }
}

/// A depth (log2 magnification) as the toasts write it: `1e400×`.
pub(crate) fn misi_depth(l2: f64) -> String {
    format!("1e{:.0}×", l2 * std::f64::consts::LOG10_2)
}

/// Why the Misiurewicz target could not be had. The user is told in a toast, in the language in
/// use; the log gets the same in English.
pub(crate) enum MisiMiss {
    /// The detector found no preperiodic point near the view.
    NotFound,
    /// The nearest point is this many (log2) view widths away.
    OffScreen { preperiod: u32, period: u32, log2_view_widths: f64 },
    /// The point was found but did not solve.
    NotSolved { preperiod: u32, period: u32 },
    /// The solver refused the pair.
    Refused,
}

impl MisiMiss {
    /// The toast: two deliberate lines, the verdict and then what to do about it.
    fn toast(&self) -> String {
        match *self {
            MisiMiss::NotFound => tr!(autopilot_misi_not_found),
            MisiMiss::OffScreen { preperiod, period, log2_view_widths } => tr!(
                autopilot_misi_off_screen,
                preperiod = preperiod.to_string(),
                period = period.to_string(),
                widths = format!("{log2_view_widths:.0}")
            ),
            MisiMiss::NotSolved { preperiod, period } => tr!(
                autopilot_misi_not_solved,
                preperiod = preperiod.to_string(),
                period = period.to_string()
            ),
            MisiMiss::Refused => tr!(autopilot_misi_refused),
        }
    }

    /// The same, for the log.
    fn log_text(&self) -> String {
        match *self {
            MisiMiss::NotFound => "no Misiurewicz point found near this view".to_string(),
            MisiMiss::OffScreen { preperiod, period, log2_view_widths } => format!(
                "the nearest Misiurewicz point ({preperiod},{period}) is off screen, \
                 ~2^{log2_view_widths:.0} screen widths away"
            ),
            MisiMiss::NotSolved { preperiod, period } => {
                format!("the Misiurewicz point ({preperiod},{period}) near this view did not solve")
            }
            MisiMiss::Refused => "Misiurewicz solve refused (bad pair)".to_string(),
        }
    }
}

/// The dive's label once a Misiurewicz target is in hand.
fn misi_diving_label(m: &MisiTarget) -> String {
    let (preperiod, period) = (m.preperiod.to_string(), m.period.to_string());
    match (m.repeat_oct, m.twist_deg) {
        (Some(r), Some(t)) => tr!(
            autopilot_misi_diving_repeat,
            preperiod = preperiod,
            period = period,
            octaves = crate::i18n::decimal(r, 2),
            twist = crate::i18n::decimal_signed(t, 1)
        ),
        _ => tr!(autopilot_misi_diving, preperiod = preperiod, period = period),
    }
}

/// The solve in hand (callers have just matched it).
fn solve_mut(s: &mut Option<MisiSolve>) -> &mut MisiSolve {
    s.as_mut().expect("the solve the caller matched")
}

/// Where a fixed fractal coordinate sits on screen, as the fraction the autopilot steers in.
/// Exact at any depth (`Viewport::complex_to_pixel` works on the reference-offset mantissa), so a
/// dive that recomputes its goal from this every frame cannot drift off the point.
pub(crate) fn goal_of_point(
    vp: &fractadyne_core::Viewport,
    cx: &fractadyne_core::BigFloat,
    cy: &fractadyne_core::BigFloat,
) -> (f64, f64) {
    let (px, py) = vp.complex_to_pixel(cx, cy);
    (px / vp.width_px.max(1.0), py / vp.height_px.max(1.0))
}

/// Seconds between the steering's target re-evaluations: `AUTOPILOT_EVAL_INTERVAL`, stretched to
/// 1.5 frames when frames are slower than that (`frame_ms`, the smoothed work per frame, cap sleep
/// excluded) so a deep dive evaluates about once per rendered frame. The stretch is the COST loop's
/// doing (U53): it is recorded (`ap_eval_s`) and logged, not hidden.
pub(crate) fn steering_eval_interval(frame_ms: f64) -> f64 {
    (1.5 * (frame_ms / 1000.0).max(0.0)).max(AUTOPILOT_EVAL_INTERVAL)
}

/// The zoom speed (nepers/s) the Quality priority allows, given how long a refresh currently
/// takes and how far the held frame has already been magnified.
///
/// The bound is `HELD_MAX_OCT`: the held frame may not magnify past it before the next resolved
/// frame lands, so the speed is what covers that many octaves in one refresh period. A frame that
/// is ALREADY older than the bound slows the zoom further in proportion (the refresh in flight
/// will land staler than the period predicted), and no period at all — the first refresh of a
/// dive — leaves the rate alone. Never below `QUALITY_MIN_SPEED_FRAC` of the rate: a governor with
/// no floor stalls when refreshes stop, and a stalled dive cannot produce the refresh that would
/// release it.
pub(crate) fn quality_speed_cap(refresh_period_s: f64, held_age_oct: f64, rate: f64) -> f64 {
    let held_max = crate::tunables::HELD_MAX_OCT;
    let base = if refresh_period_s > 0.0 && refresh_period_s.is_finite() {
        held_max * std::f64::consts::LN_2 / refresh_period_s
    } else {
        rate
    };
    // (`NaN > x` is false, so a garbage age leaves the pace alone; an infinite one floors it.)
    let governor = if held_age_oct > held_max { held_max / held_age_oct } else { 1.0 };
    let floor = rate * crate::tunables::QUALITY_MIN_SPEED_FRAC;
    (base * governor).clamp(floor.min(rate), rate.max(0.0))
}

impl FractadyneApp {
    /// When a pinned refresh may replace the picture on screen — see `render::RefreshPolicy`.
    pub(crate) fn refresh_policy(&self) -> crate::render::RefreshPolicy {
        if self.autopilot.active && self.autopilot.priority == AutopilotPriority::Speed {
            crate::render::RefreshPolicy::Converged
        } else {
            crate::render::RefreshPolicy::Full
        }
    }

    /// How long (frames) a reference install at another point waits behind a young pinned
    /// refresh (`PIN_INSTALL_DEFER_FRAMES`). Under the Quality priority the zoom is paced to
    /// the refreshes, so the reference goes stale slowly and a full-ask walk may take longer
    /// than half a second: it gets four times the room. Speed, and every manual glide, keep the
    /// short deferral — at 4× the reference is too stale to paint 0.7 s after its install, and a
    /// pin that outlives that is discarded by the freeze anyway.
    pub(crate) fn install_defer_frames(&self) -> u64 {
        let base = crate::tunables::PIN_INSTALL_DEFER_FRAMES;
        if self.autopilot.active && self.autopilot.priority == AutopilotPriority::Quality {
            base * 4
        } else {
            base
        }
    }

    /// Whether moving refreshes render at NATIVE resolution: the user's "Prefer detail while
    /// zooming", overridden by the autopilot's priority while it dives (Quality = native, Speed =
    /// adaptive — "as fast as possible" cannot mean waiting for full-size frames).
    pub(crate) fn prefer_detail_effective(&self) -> bool {
        if self.autopilot.active {
            self.autopilot.priority == AutopilotPriority::Quality
        } else {
            self.render_cfg.prefer_detail
        }
    }

    /// Toggle the auto-zoom autopilot (single view only).
    pub(crate) fn toggle_autopilot(&mut self, ctx: &egui::Context) {
        // A Life universe or an L-system drawing has no fractal edge to dive into: the probe below
        // renders an escape-time picture, not the cells or the curve, and on a Life universe the
        // dive left the pattern for the Mandelbrot set's edge and ended inside one cell
        // (2026-12-18). The menus gray it and the toolbar leaves it out; the A key lands here, and
        // says why.
        if !self.autopilot.active && !self.fractal.is_escape_time() {
            self.set_toast(tr!(menu_autopilot_none, name = self.fractal.display_name()), ctx);
            return;
        }
        self.autopilot.active = !self.autopilot.active;
        if self.autopilot.active {
            self.autopilot.aim = (0.5, 0.5);
            self.autopilot.lead = (0.5, 0.5);
            self.autopilot.goal = None;
            self.autopilot.speed = 0.0;
            self.autopilot.retarget_t = f64::NEG_INFINITY;
            self.autopilot.eval_t = 0.0; // force an evaluation next frame
            self.autopilot.misi = None;
            self.autopilot.misi_turn_anchor = None;
            self.autopilot.misi_solve = None;
            self.autopilot.ref_wait = None;
            self.autopilot.step_wait = None;
            self.autopilot.step_wait_logged = false;
            // The Quality pacer measures the time between refreshes from here; a settled view's
            // last adoption may be minutes old and would read as a stalled dive.
            let ct = &mut self.perf.content[0];
            ct.adopt_at_us = crate::app_micros();
            ct.refresh_period_s = 0.0;
            ct.blank_walks = 0;
            self.home_anim = None;
            self.perf.hold_home_step = [false; 2];
            self.stop_playback();
            if self.autopilot.target == AutopilotTarget::Misiurewicz {
                self.start_misi_target_solve(ctx);
            } else {
                self.set_toast(tr!(autopilot_on_detail), ctx);
            }
        } else {
            self.pointer.zoom_vel = 0.0;
            self.autopilot.stepping = false;
            self.autopilot.misi_solve = None;
            self.set_toast(tr!(autopilot_off), ctx);
        }
    }

    /// Start the off-thread search for the Misiurewicz point nearest the view, solved to the
    /// dive limit's depth (capped at `MAX_SOLVE_OCTAVES`). The dive holds still until it lands.
    /// Misiurewicz points are a Mandelbrot-set feature: any other formula, or Julia mode, dives
    /// toward detail instead and says so.
    fn start_misi_target_solve(&mut self, ctx: &egui::Context) {
        if !self.caps_now().feature_solvers || self.julia_mode {
            // With masses the plain set's Misiurewicz points are not this picture's (`caps_now`).
            let why = if self.fractal.caps().feature_solvers && !self.julia_mode {
                tr!(masses_no_solver)
            } else {
                tr!(autopilot_misi_needs_mandelbrot)
            };
            self.set_toast(why, ctx);
            return;
        }
        let center = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let cur_l2 = self.viewport.log2_magnification();
        // The detector's own cost budget bounds the critical-orbit walk (see `goto_feature`).
        let iters = self
            .viewport
            .recommended_max_iter(self.render_cfg.max_iter)
            .clamp(256, 2_000_000);
        let precision = self.viewport.precision;
        let span_log2 = self.viewport.units_per_pixel.log2() + self.viewport.width_px.log2();
        // Solve for the depth the dive will reach, so the coordinate stays exact all the way down
        // (the solve's precision follows the ask); an octave past the view at the very least.
        let solve_l2 = self.autopilot.dive_log2.max(cur_l2 + 1.0).min(crate::MAX_SOLVE_OCTAVES);
        let stages = misi_stages(cur_l2, solve_l2, crate::tunables::cost().misi_first_stage_oct);
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let progress = std::sync::Arc::new(std::sync::Mutex::new(MisiProgress {
            stages: stages.len() as u32,
            ..MisiProgress::default()
        }));
        let (w_cancel, w_progress) = (cancel.clone(), progress.clone());
        std::thread::spawn(move || {
            let t0 = std::time::Instant::now();
            let report = |r: fractadyne_core::SolveProgress| {
                if let Ok(mut g) = w_progress.lock() {
                    g.last = Some(r);
                }
            };
            let ctl = fractadyne_core::SolveControl { cancel: Some(&w_cancel), progress: Some(&report) };
            let stopped = || w_cancel.load(std::sync::atomic::Ordering::Relaxed);
            let found = fractadyne_core::detect_misiurewicz_at_scale_with(
                &center[0],
                &center[1],
                0,
                iters,
                1_024,
                precision,
                Some(span_log2),
                &ctl,
            );
            if stopped() {
                return;
            }
            let Some((k, p)) = found else {
                let _ = tx.send(MisiMsg::Failed { why: MisiMiss::NotFound, stage: 0 });
                return;
            };
            let _ = tx.send(MisiMsg::Detected { preperiod: k, period: p, secs: t0.elapsed().as_secs_f64() });
            // `FRACTADYNE_MISI_FAIL_STAGE=N`: stage N fails as if Newton had not converged, so the
            // dive's handling of a failed refinement can be run on purpose.
            let fail_stage = crate::tunables::instrument("FRACTADYNE_MISI_FAIL_STAGE");
            let mut stage = 0;
            let solve = |seed: &[fractadyne_core::BigFloat; 2], scale: fractadyne_core::SolveScale| {
                stage += 1;
                if stage == fail_stage {
                    crate::diag::log_line("instrument", &format!("MISI_FAIL_STAGE={stage}: the stage to 2^{:.1} fails", scale.log2_target));
                    return Err(fractadyne_core::MisiurewiczMiss::NotConverged);
                }
                fractadyne_core::find_misiurewicz_with(seed, k, p, scale, 0, &ctl)
            };
            run_misi_stages(center, (k, p), cur_l2, &stages, &w_progress, &tx, t0, solve);
        });
        self.autopilot.misi_solve = Some(MisiSolve {
            rx,
            started: std::time::Instant::now(),
            toast_t: f64::NEG_INFINITY,
            cancel,
            progress,
            waiting: None,
        });
        self.set_toast(tr!(autopilot_on_misi), ctx);
        crate::diag::log_line(
            "autopilot",
            &format!("misiurewicz target: detecting from 2^{cur_l2:.4}, solving to 2^{solve_l2:.1}"),
        );
    }

    /// Collect the Misiurewicz solve's stages as they land; keep the user informed while it runs
    /// (`misi_progress_toast`); stop the dive, with the reason, when it fails before any stage.
    fn poll_misi_target(&mut self, ctx: &egui::Context, now: f64) {
        loop {
            let Some(solve) = self.autopilot.misi_solve.as_mut() else { return };
            match solve.rx.try_recv() {
                Ok(MisiMsg::Detected { preperiod, period, secs }) => {
                    crate::diag::log_line(
                        "autopilot",
                        &format!("misiurewicz target: ({preperiod},{period}) detected in {secs:.1} s"),
                    );
                }
                Ok(MisiMsg::Stage { target: m, stage, stages, secs }) => {
                    let first = self.autopilot.misi.is_none();
                    crate::diag::log_line(
                        "autopilot",
                        &format!(
                            "misiurewicz target: ({},{}) solved to 2^{:.1} at {secs:.1} s (stage {stage} of {stages}){}",
                            m.preperiod,
                            m.period,
                            m.solved_l2,
                            if first { format!(", repeat {:?} oct", m.repeat_oct) } else { String::new() }
                        ),
                    );
                    if first || stage == stages {
                        self.set_toast(misi_diving_label(&m), ctx);
                        self.autopilot.eval_t = 0.0;
                    }
                    // The counter-rotation turns from the view as the dive locks on.
                    if first {
                        self.autopilot.misi_turn_anchor = Some((self.viewport.rotation, self.viewport.log2_magnification()));
                    }
                    self.autopilot.misi = Some(m);
                    if stage == stages {
                        self.autopilot.misi_solve = None;
                        return;
                    }
                    solve_mut(&mut self.autopilot.misi_solve).waiting = None;
                }
                Ok(MisiMsg::Failed { why, stage }) => {
                    crate::diag::log_line(
                        "autopilot",
                        &format!("misiurewicz target: {} (stage {stage})", why.log_text()),
                    );
                    self.autopilot.misi_solve = None;
                    if self.autopilot.misi.is_none() {
                        self.autopilot.active = false;
                        self.autopilot.stepping = false;
                        self.pointer.zoom_vel = 0.0;
                        self.set_toast(why.toast(), ctx);
                    }
                    // Past the first stage the dive goes on to the depth it has, and stops there
                    // (`autopilot_step`).
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    if now - solve.toast_t > 1.0 {
                        solve.toast_t = now;
                        let label = self.misi_progress_toast();
                        self.set_toast(label, ctx);
                    }
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    crate::diag::log_line("autopilot", "misiurewicz target: the solver stopped without an answer");
                    self.autopilot.misi_solve = None;
                    if self.autopilot.misi.is_none() {
                        self.autopilot.active = false;
                        self.autopilot.stepping = false;
                        self.pointer.zoom_vel = 0.0;
                        self.set_toast(tr!(autopilot_misi_stopped), ctx);
                    }
                    return;
                }
            }
        }
    }

    /// The progress toast while the solve runs: finding the point, solving its first stage,
    /// refining it while the dive goes on, or holding the dive until the refinement catches up.
    fn misi_progress_toast(&self) -> String {
        let Some(solve) = self.autopilot.misi_solve.as_ref() else { return String::new() };
        let pr = solve.progress.lock().map(|g| g.clone()).unwrap_or_default();
        let seconds = crate::i18n::decimal(solve.started.elapsed().as_secs_f64(), 0);
        let percent = misi_percent(pr.last).to_string();
        let step = misi_step(pr.last).to_string();
        let (Some((k, p)), Some(m)) = (pr.kp, self.autopilot.misi.as_ref()) else {
            return match pr.kp {
                None => tr!(autopilot_misi_detecting, percent = percent, seconds = seconds),
                Some((k, p)) => tr!(
                    autopilot_misi_solving,
                    preperiod = k.to_string(),
                    period = p.to_string(),
                    depth = misi_depth(pr.stage_l2),
                    step = step,
                    percent = percent,
                    seconds = seconds
                ),
            };
        };
        let (stage, stages) = (pr.stage.to_string(), pr.stages.to_string());
        if solve.waiting.is_some() {
            tr!(
                autopilot_misi_waiting,
                preperiod = k.to_string(),
                period = p.to_string(),
                exact = misi_depth(m.solved_l2),
                stage = stage,
                stages = stages,
                step = step,
                percent = percent
            )
        } else {
            tr!(
                autopilot_misi_refining,
                preperiod = k.to_string(),
                period = p.to_string(),
                exact = misi_depth(m.solved_l2),
                target = misi_depth(pr.stage_l2),
                stage = stage,
                stages = stages,
                step = step,
                percent = percent
            )
        }
    }

    /// One frame of the auto-zoom autopilot: glide into the tracked goal, re-evaluating it every
    /// `AUTOPILOT_EVAL_INTERVAL` from a small probe render of the view (`choose_goal`). Stops on
    /// manual input, a dead end (no boundary anywhere in view), or the depth cap.
    pub(crate) fn autopilot_step(
        &mut self,
        ctx: &egui::Context,
        gpu: &Option<(eframe::wgpu::Device, eframe::wgpu::Queue)>,
    ) {
        if !self.autopilot.active {
            self.autopilot.stepping = false;
            // A stopped dive's solve stops with it (`MisiSolve`'s drop cancels the worker).
            self.autopilot.misi_solve = None;
            return;
        }
        // Any manual navigation, Esc, or dual view hands control back to the user; so does a switch
        // to a family with no fractal edge to dive into (`toggle_autopilot`).
        let interrupted = ctx.input(|i| {
            i.pointer.any_down()
                || i.smooth_scroll_delta.y != 0.0
                || i.key_down(egui::Key::Space)
                || i.key_down(egui::Key::Escape)
        });
        if interrupted || self.dual || !self.fractal.is_escape_time() {
            self.autopilot.active = false;
            self.autopilot.stepping = false;
            self.pointer.zoom_vel = 0.0;
            return;
        }
        // Stop at the user's dive limit.
        let l2 = self.viewport.log2_magnification();
        if l2 >= self.autopilot.dive_log2 {
            self.autopilot.active = false;
            self.autopilot.stepping = false;
            self.pointer.zoom_vel = 0.0;
            let limit = format!("1e{:.0}", self.autopilot.dive_log2 / std::f64::consts::LOG2_10);
            self.set_toast(tr!(autopilot_dive_limit, limit = limit), ctx);
            return;
        }
        let now = ctx.input(|i| i.time);
        // Holding still for the view's shaders (`render::shader_wait`): the picture on screen is the last
        // one, and steering by it would dive blind.
        if self.waiting_for_shaders(0) {
            self.autopilot.speed = 0.0;
            self.hold_stamp(now);
            self.schedule_repaint(ctx);
            return;
        }
        // Holding still for the reference (see `RefWait`): no zoom and no probe. The view still
        // counts as MOVING (`hold_stamp`), and the render path lifts the motion cap on a holding
        // dive's reference (`render::holding_for_reference`), so it grows without the view settling.
        match ref_wait_step(self.autopilot.ref_wait, now, self.ref_cache[0].growth_deferred) {
            RefWait::Steer => {}
            RefWait::Hold => {
                self.autopilot.speed = 0.0;
                self.hold_stamp(now);
                self.schedule_repaint(ctx);
                return;
            }
            RefWait::Resume => {
                let waited = now - self.autopilot.ref_wait.unwrap_or(now);
                crate::diag::log_line(
                    "autopilot",
                    &format!(
                        "resuming after {waited:.1} s: the reference now serves this view ({} samples)",
                        self.ref_cache[0].orbit_len
                    ),
                );
                self.autopilot.ref_wait = None;
                // Blank refreshes counted under the clamp said nothing about the view.
                self.perf.content[0].blank_walks = 0;
                self.autopilot.eval_t = 0.0; // look again at once, with the grown reference
            }
            RefWait::GiveUp => {
                crate::diag::log_line(
                    "autopilot",
                    &format!(
                        "gave up after {REF_WAIT_MAX:.0} s: the reference is still truncated at {} samples",
                        self.ref_cache[0].orbit_len
                    ),
                );
                self.autopilot.ref_wait = None;
                self.autopilot_dead_end(l2, ctx);
                return;
            }
        }
        // Refreshes that complete with no escaped pixel: the view has nothing at this iteration
        // count (the verified-present policy keeps those frames off the screen, so without this
        // the dive would carry on magnifying the held frame into a flat color).
        if self.perf.content[0].blank_walks >= BLANK_WALKS_DEAD_END {
            if self.autopilot_hold_for_reference(now, l2, "refreshes came back blank") {
                self.schedule_repaint(ctx);
                return;
            }
            self.autopilot_dead_end(l2, ctx);
            return;
        }
        let dt = (ctx.input(|i| i.stable_dt) as f64).clamp(0.0, 0.1);

        // A Misiurewicz target whose first stage is still being solved: hold the view — no zoom,
        // no probe, and no interaction stamp, so the picture settles while the solver works.
        if self.autopilot.misi_solve.is_some() {
            self.poll_misi_target(ctx, now);
            if !self.autopilot.active
                || (self.autopilot.misi_solve.is_some() && self.autopilot.misi.is_none())
            {
                self.schedule_repaint(ctx);
                return;
            }
        }
        // …and one the dive has caught up with: the coordinate is exact only to `solved_l2`, and
        // past it the dive would steer onto the error. Hold (as a moving view, like `RefWait`)
        // until the next stage lands; with none coming, stop here (`misi_gate`).
        if let Some(m) = self.autopilot.misi.as_ref() {
            let (exact, kp) = (m.solved_l2, (m.preperiod, m.period));
            let refining = self.autopilot.misi_solve.is_some();
            match misi_gate(l2, m.solved_l2, m.complete, self.autopilot.dive_log2, refining) {
                MisiGate::Dive => {}
                MisiGate::Hold => {
                    let solve = solve_mut(&mut self.autopilot.misi_solve);
                    let stage = solve.progress.lock().map(|g| g.stage).unwrap_or(0);
                    if solve.waiting != Some(stage) {
                        solve.waiting = Some(stage);
                        solve.toast_t = f64::NEG_INFINITY;
                        crate::diag::log_line(
                            "autopilot",
                            &format!(
                                "misiurewicz target: the dive reached 2^{l2:.1}, where the point is exact; \
                                 holding for stage {stage}"
                            ),
                        );
                    }
                    self.autopilot.speed = 0.0;
                    self.hold_stamp(now);
                    self.schedule_repaint(ctx);
                    return;
                }
                MisiGate::Stop(why) => {
                    crate::diag::log_line(
                        "autopilot",
                        &format!(
                            "misiurewicz target: stopping at 2^{exact:.1}, the depth the point was solved to ({})",
                            match why {
                                MisiStop::RefineFailed => "a later stage failed",
                                MisiStop::LimitRaised => "the dive limit was raised after the solve",
                            }
                        ),
                    );
                    self.autopilot.active = false;
                    self.autopilot.stepping = false;
                    self.pointer.zoom_vel = 0.0;
                    let (preperiod, period, exact) = (kp.0.to_string(), kp.1.to_string(), misi_depth(exact));
                    let toast = match why {
                        MisiStop::RefineFailed => {
                            tr!(autopilot_misi_refine_failed, preperiod = preperiod, period = period, exact = exact)
                        }
                        MisiStop::LimitRaised => {
                            tr!(autopilot_misi_limit_raised, preperiod = preperiod, period = period, exact = exact)
                        }
                    };
                    self.set_toast(toast, ctx);
                    return;
                }
            }
        }
        // The goal of a Misiurewicz dive is the point itself, projected exactly every frame.
        let misi_goal = self
            .autopilot
            .misi
            .as_ref()
            .map(|m| goal_of_point(&self.viewport, &m.cx, &m.cy));

        // Past the smooth regime, animating a continuous glide stalls (each frame takes too long),
        // so switch to a stepped dive: on each re-evaluation, snap to the target and JUMP the zoom.
        let stepping = l2 >= AUTOPILOT_SMOOTH_LOG2;
        // Tells the render path to render real frames between jumps (and hold the last full frame
        // meanwhile) instead of the smooth-motion freeze that would blank the screen.
        self.autopilot.stepping = stepping;

        // Adaptive re-evaluation: the target-field render + reference recompute slow down with
        // depth, so evaluate less often as frames slow (≈ once per rendered frame when deep) while
        // staying snappy when shallow.
        let eval_interval = steering_eval_interval(self.perf.frame_ms);
        self.autopilot.eval_interval = eval_interval;
        // ⚠The COST loop sets this cadence (U53): frames slowed by an oversized or mispriced dispatch
        // stretch the steering with them. Say so once per episode rather than let it happen silently.
        let stretched = eval_interval > 2.0 * AUTOPILOT_EVAL_INTERVAL;
        if stretched && !self.autopilot.cadence_stretched {
            crate::diag::log_line(
                "autopilot",
                &format!(
                    "steering re-evaluates every {eval_interval:.2} s ({:.1}× its {AUTOPILOT_EVAL_INTERVAL} s \
                     base): frames average {:.0} ms of work, so the cost loop is slowing the dive's steering",
                    eval_interval / AUTOPILOT_EVAL_INTERVAL,
                    self.perf.frame_ms
                ),
            );
        }
        self.autopilot.cadence_stretched = stretched;

        // In stepped mode, only advance once a real (settled) frame has actually rendered at the
        // current depth (frozen_l2 caught up to now) — so each full frame stays on screen while the
        // next one computes, instead of jumping onto blanks faster than the deep reference rebuilds.
        let ready = !stepping || step_frame_ready(l2, self.ref_cache[0].frozen_l2);
        // A stepped dive waits for that frame with nothing on the log; say so once if it waits long
        // (2026-11-01: it waited forever, a worker frame superseding every refresh, see render.rs).
        if stepping && !ready {
            let since = *self.autopilot.step_wait.get_or_insert(now);
            if step_stalled(Some(since), now) && !self.autopilot.step_wait_logged {
                self.autopilot.step_wait_logged = true;
                crate::diag::log_line(
                    "autopilot",
                    &format!(
                        "stepped dive at 2^{l2:.2} has waited {:.0} s for a frame at its depth (the last \
                         adopted one is at 2^{:.2})",
                        now - since,
                        self.ref_cache[0].frozen_l2
                    ),
                );
            }
        } else {
            self.autopilot.step_wait = None;
            self.autopilot.step_wait_logged = false;
        }

        if let Some(g) = misi_goal {
            // Locked on a Misiurewicz point: no probe, no retargets. The goal is the point's
            // exact screen position this frame; the glide (or the stepped jump) closes on it.
            self.autopilot.goal = Some(g);
            if ready && now - self.autopilot.eval_t > eval_interval {
                self.autopilot.eval_t = now;
                if crate::diag::trace_on("autopilot") {
                    let m = self.autopilot.misi.as_ref().unwrap();
                    crate::diag::trace(
                        "autopilot",
                        format!(
                            "eval t={now:.3} l2={l2:.4} goal_was={:?} aim={:?} speed={:.3} \
                             pick={:?} retarget=false misi=({},{}) cx={} cy={}",
                            self.autopilot.goal,
                            self.autopilot.aim,
                            self.autopilot.speed,
                            Some(g),
                            m.preperiod,
                            m.period,
                            fractadyne_core::to_decimal_string(&self.viewport.center_x),
                            fractadyne_core::to_decimal_string(&self.viewport.center_y),
                        ),
                    );
                }
                if stepping {
                    self.autopilot.aim = g;
                    self.autopilot.lead = g;
                    let factor = (-AUTOPILOT_STEP_LOG2 * std::f64::consts::LN_2).exp();
                    self.autopilot_zoom(g, factor);
                    let a = self.autopilot.aim;
                    self.autopilot_pan(((0.5 - a.0) * 0.5, (0.5 - a.1) * 0.5));
                }
            }
        } else if ready && now - self.autopilot.eval_t > eval_interval {
            self.autopilot.eval_t = now;
            if let Some((dev, q)) = gpu {
                // ⚠A synchronous GPU render on the UI thread (U38): timed into `offscreen_ms`, so
                // the tripwire subtracts it from this frame's interval as it does a CLI render, and
                // recorded (`probe_ms`), so its cost is no longer invisible to every accounting.
                let t0 = std::time::Instant::now();
                let probe = self.autopilot_probe(dev, q);
                let probe_ms = t0.elapsed().as_secs_f64() * 1000.0;
                self.perf.offscreen_ms += probe_ms;
                self.perf.probe_ms = self.perf.probe_ms.max(0.0) + probe_ms;
                // An interior the reference's clamp may have made (`Probe::interior_at_cap`) would
                // steer the dive onto a contour of the cap: hold for the reference instead.
                if probe.as_ref().is_some_and(Probe::interior_at_cap)
                    && self.autopilot_hold_for_reference(now, l2, "the probe's interior meets its iteration cap")
                {
                    self.schedule_repaint(ctx);
                    return;
                }
                let aspect = self.viewport.width_px / self.viewport.height_px;
                let may_retarget = now - self.autopilot.retarget_t > RETARGET_COOLDOWN;
                let steer = probe.as_ref().and_then(|p| {
                    choose_goal(p, aspect, self.autopilot.goal, may_retarget)
                });
                if crate::diag::trace_on("autopilot") {
                    crate::diag::trace(
                        "autopilot",
                        format!(
                            "eval t={now:.3} l2={l2:.4} goal_was={:?} aim={:?} speed={:.3} \
                             pick={:?} retarget={} n={} cx={} cy={}",
                            self.autopilot.goal,
                            self.autopilot.aim,
                            self.autopilot.speed,
                            steer.map(|s| s.goal),
                            steer.is_some_and(|s| s.retarget),
                            probe.as_ref().map_or("-".into(), |p| format!("{}x{}", p.w, p.h)),
                            fractadyne_core::to_decimal_string(&self.viewport.center_x),
                            fractadyne_core::to_decimal_string(&self.viewport.center_y),
                        ),
                    );
                }
                match steer {
                    Some(s) => {
                        if s.retarget {
                            self.autopilot.retarget_t = now;
                        }
                        self.autopilot.goal = Some(s.goal);
                        if stepping {
                            // Stepped dive: snap the aim to the goal, jump the zoom by a fixed
                            // factor (2^AUTOPILOT_STEP_LOG2×) about it, then bring it halfway to
                            // the center — each step is a full re-render, so there is no glide to
                            // ease through.
                            self.autopilot.aim = s.goal;
                            self.autopilot.lead = s.goal;
                            let factor = (-AUTOPILOT_STEP_LOG2 * std::f64::consts::LN_2).exp();
                            self.autopilot_zoom(s.goal, factor);
                            let a = self.autopilot.aim;
                            self.autopilot_pan(((0.5 - a.0) * 0.5, (0.5 - a.1) * 0.5));
                        }
                    }
                    None => {
                        if self.autopilot_hold_for_reference(now, l2, "the probe found no boundary in view") {
                            self.schedule_repaint(ctx);
                            return;
                        }
                        self.autopilot_dead_end(l2, ctx);
                        return;
                    }
                }
            }
        }

        if !stepping {
            if let Some(goal) = self.autopilot.goal {
                self.autopilot_glide(goal, dt);
            }
        }
        self.pointer.settle_t = [now; 2]; // treat as interaction (AA off, throttled reference refresh)
        self.schedule_repaint(ctx);
    }

    /// Stop the dive at a dead end, with the toast worded for its cause (`dead_end_message`).
    fn autopilot_dead_end(&mut self, l2: f64, ctx: &egui::Context) {
        self.autopilot.active = false;
        self.autopilot.stepping = false;
        self.pointer.zoom_vel = 0.0;
        let range_hi = self.perf.norm_range[0].map(|(_, hi)| hi as f64);
        let msg = dead_end_message(l2, self.render_cfg.max_iter, self.render_cfg.auto_iter, range_hi);
        self.set_toast(msg, ctx);
    }

    /// Keep a holding dive's view counted as MOVING. A hold that let the view settle (0.18 s,
    /// `SETTLE_DELAY`) started a settled render against the truncated reference: shown, its clamped
    /// interior read as solid black over the picture; abandoned at the resume, its unfinished
    /// texture was what the next moving frame reprojected, black until a motion refresh landed
    /// (2026-11-01, the user's recording: 0.17-0.2 s of black after each hold). Moving, the screen
    /// keeps the last verified picture, as it does through the rest of a dive.
    fn hold_stamp(&mut self, now: f64) {
        self.pointer.settle_t = [now; 2];
    }

    /// A view that reads empty while its reference is CLAMPED short of what the view asks for
    /// (`RefCache::growth_deferred`) is not a dead end: start holding still so the reference can
    /// grow (`RefWait`). `true` = holding. `why` = what read empty, for the log.
    fn autopilot_hold_for_reference(&mut self, now: f64, l2: f64, why: &str) -> bool {
        if !self.ref_cache[0].growth_deferred {
            return false;
        }
        if self.autopilot.ref_wait.is_none() {
            crate::diag::log_line(
                "autopilot",
                &format!(
                    "{why} at 2^{l2:.2}, but the reference is truncated at {} samples, short of this \
                     view's ask: holding still so it can grow, not stopping",
                    self.ref_cache[0].orbit_len
                ),
            );
            self.autopilot.ref_wait = Some(now);
        }
        self.autopilot.speed = 0.0;
        self.hold_stamp(now);
        true
    }

    /// One frame of the smooth dive. Every change is eased, so nothing the camera does is a step:
    /// the zoom speed ramps toward its target (slower through a big turn), the aim closes on the
    /// goal, and the aim drifts to the middle of the screen. All three act on points that are
    /// carried through the motion, so an ease never chases a stale screen position.
    fn autopilot_glide(&mut self, goal: (f64, f64), dt: f64) {
        let rate = ZOOM_RATE * self.render_cfg.zoom_rate as f64;
        let aspect = self.viewport.width_px / self.viewport.height_px;
        // Quality: pace the zoom to the refreshes actually landing (see `quality_speed_cap`).
        let speed_cap = match self.autopilot.priority {
            AutopilotPriority::Speed => f64::INFINITY,
            AutopilotPriority::Quality => {
                let period = self.perf.content[0].refresh_period_now(crate::app_micros());
                let rc = &self.ref_cache[0];
                let held_age = if rc.frozen_center.is_some() {
                    (self.viewport.log2_magnification() - rc.frozen_l2).max(0.0)
                } else {
                    0.0
                };
                quality_speed_cap(period, held_age, rate)
            }
        };
        self.autopilot.speed_cap = speed_cap;
        let a = &self.autopilot;
        let g = glide_step(a.aim, a.lead, goal, a.speed, rate, speed_cap, aspect, dt);
        self.autopilot.speed = g.speed;
        self.autopilot.lead = g.lead;
        self.autopilot.aim = g.aim;
        self.autopilot_zoom(g.aim, g.factor);
        self.autopilot_pan(g.pan);
        self.autopilot_counter_turn();
    }

    /// Hold a Misiurewicz dive's spiral still (design/view-rotation.md R4b): the structure there
    /// repeats every `log2|λ|` octaves turned by `arg λ`, so the view turns by as much, at the rate
    /// the dive deepens ([`misi_counter_turn`]). The tracked screen points turn with the content,
    /// about the screen's center, as they follow its zooms.
    fn autopilot_counter_turn(&mut self) {
        let (Some(m), Some((rot0, l20))) = (self.autopilot.misi.as_ref(), self.autopilot.misi_turn_anchor) else {
            return;
        };
        let (Some(repeat), Some(twist)) = (m.repeat_oct, m.twist_deg) else {
            return;
        };
        let Some(want) = misi_counter_turn(rot0, l20, self.viewport.log2_magnification(), repeat, twist) else {
            return;
        };
        let d = fractadyne_core::wrap_rotation(want - self.viewport.rotation);
        if d == 0.0 {
            return;
        }
        self.viewport.rotation = want;
        let (w, h) = (self.viewport.width_px, self.viewport.height_px);
        let a = &mut self.autopilot;
        a.aim = after_turn(a.aim, d, w, h);
        a.lead = after_turn(a.lead, d, w, h);
        a.goal = a.goal.map(|g| after_turn(g, d, w, h));
    }

    /// Zoom about the screen-fraction `pivot`, carrying the tracked points with their content.
    fn autopilot_zoom(&mut self, pivot: (f64, f64), factor: f64) {
        let (w, h) = (self.viewport.width_px, self.viewport.height_px);
        self.viewport.zoom_at(pivot.0 * w, pivot.1 * h, factor);
        let a = &mut self.autopilot;
        a.aim = after_zoom(a.aim, pivot, factor);
        a.lead = after_zoom(a.lead, pivot, factor);
        a.goal = a.goal.map(|g| after_zoom(g, pivot, factor));
    }

    /// Move the content by `d` (screen fractions), carrying the tracked points with it.
    fn autopilot_pan(&mut self, d: (f64, f64)) {
        let (w, h) = (self.viewport.width_px, self.viewport.height_px);
        self.viewport.pan_pixels(d.0 * w, d.1 * h);
        let a = &mut self.autopilot;
        let shift = |p: (f64, f64)| (p.0 + d.0, p.1 + d.1);
        a.aim = shift(a.aim);
        a.lead = shift(a.lead);
        a.goal = a.goal.map(shift);
    }

    /// Render the steering probe: a small iteration field of the current view, `PROBE_CELLS` cells
    /// laid out at the view's aspect. Square cells matter: the shader measures its distance
    /// estimate in HORIZONTAL steps, so only a square cell makes that estimate read in cells on
    /// both axes. (The old probe was 56×56 on a 16:10 view.) `None` = the render failed.
    fn autopilot_probe(&self, dev: &eframe::wgpu::Device, q: &eframe::wgpu::Queue) -> Option<Probe> {
        let aspect = (self.viewport.width_px / self.viewport.height_px).clamp(0.25, 4.0);
        let w = (PROBE_CELLS * aspect).sqrt().round().clamp(16.0, 128.0) as usize;
        let h = (PROBE_CELLS / w as f64).round().clamp(16.0, 128.0) as usize;
        // ⭐Borrows the LIVE view's resident reference instead of building a full-appetite one on
        // this thread. The probe is a HEURISTIC for choosing a pivot: it wants the picture on
        // screen, not export accuracy, and it used to buy that picture with a synchronous bignum
        // reference build per evaluation. See `autopilot_probe_request`.
        let mut req = self.autopilot_probe_request(&self.viewport, self.julia_mode);
        req.width = w as u32;
        req.height = h as u32;
        req.ss = 1;
        // The builder above stamped the crash manifest with the PANEL dims before these
        // overrides — in the Radeon autodive triage (crash-1787261212-0) that stamp read as a
        // 3840x2903 ss=2 export and misdirected the diagnosis toward the export path, when the
        // probe merely SURFACED a loss the inflated budget had already caused. State what this
        // probe actually submits, so the next crash report names the right suspect.
        crate::diag::set_manifest(format!(
            "PROBE {w}x{h} ss=1 mode={} (autopilot target probe, synchronous)",
            req.mode
        ));
        let px = fractadyne_gpu::render_iter(dev, q, &req).ok()?.pixels;
        if px.len() < w * h * 4 {
            return None;
        }
        // Dev hook (DIAGNOSTICS.md): every probe as raw f32, so a reported dive can be replayed and
        // the chooser judged on the fields it actually saw.
        if let Ok(dir) = std::env::var("FRACTADYNE_AUTOPILOT_DUMP") {
            use std::sync::atomic::{AtomicU32, Ordering};
            static SEQ: AtomicU32 = AtomicU32::new(0);
            let k = SEQ.fetch_add(1, Ordering::Relaxed);
            let bytes: Vec<u8> = px.iter().flat_map(|v| v.to_le_bytes()).collect();
            let _ = std::fs::write(format!("{dir}/probe-{k:05}.f32"), bytes);
        }
        // Texels are (smooth_iter, normal.x, normal.y, DE_log2) — see `fractadyne_gpu::render_iter`.
        Some(Probe {
            w,
            h,
            iter: px.chunks_exact(4).take(w * h).map(|t| t[0]).collect(),
            de_log2: px.chunks_exact(4).take(w * h).map(|t| t[3]).collect(),
            normal: px.chunks_exact(4).take(w * h).map(|t| (t[1], t[2])).collect(),
            // Already clamped to a truncated reference's length (`live_ref_fields`).
            cap: req.max_iter,
        })
    }
}

// ---- Steering: pure functions of the probe, so they can be tested without a GPU. ----

/// Distance-estimate sentinel: at or above this the cell has no estimate (interior, or a family
/// whose shader tracks no derivative — the iterate pass writes 1e30).
const DE_NONE: f32 = 1.0e29;
/// Radius (cells) of the neighborhood the detail density is averaged over. Averaging is what
/// makes the score a smooth field: the old per-cell argmax flipped between clusters every look.
const DENSITY_R: usize = 3;
/// How far (cells) an evaluation may look for the edge again when the goal has drifted off it,
/// without that counting as a retarget.
const SNAP_R: usize = 2;
/// A cell is ON the boundary — a legal goal — at or above this weight.
const ON_BOUNDARY: f32 = 0.5;
/// The farthest (cells) a cell's distance estimate is trusted to locate the edge: past this the
/// straight-edge approximation behind [`Probe::project_onto_edge`] is not local any more.
const EDGE_TRUST: f64 = 2.0;
/// A region elsewhere must beat the current goal's APPEAL by this factor to take over. ⚠Appeal
/// only — see the retarget rule in [`choose_goal`] for why depth must not be compared this way.
const RETARGET_GAIN: f64 = 2.0;
/// Octaves of descent below which a tracked goal is abandoned whatever else is on offer: at about
/// an octave of zoom per evaluation, a goal with less than this left would be magnified past within
/// a couple of looks. This is depth's whole job in the retarget decision — a threshold on the
/// goal's OWN runway, never a comparison against the best reading in the frame.
const RETARGET_MIN_DEPTH: f64 = 3.0;
/// Width of the center preference, as a fraction of the screen's short side. Tight on purpose: at
/// the old probe's 40%-at-the-edge bias, picks sat a median 0.32 screen heights off center.
const CENTER_SIGMA: f64 = 0.25;
/// The deepest distance estimate the shader is trusted to report, in log₂ cells.
///
/// ⚠**The deepest readings are fantasies, and a chooser that maximizes depth would chase exactly
/// them.** Checked against an independent 260-digit distance estimate on the probes of a reported
/// dive (2026-09-19, 2^486→2^548): the shader's estimate is EXACT — 0.00 octaves of error — for
/// every reading down to about −12, drifts ~2 octaves by −16, and is **22 to 28 octaves wrong**
/// below −32 (a cell reporting −35.4 was really at −11.2). The extremes come from pixels whose
/// perturbation has lost its derivative, and they are the ones a depth-ranking score would pick
/// first. So every reading is floored here: a cell may be credited with at most 12 octaves of
/// descent, which is still twelve times what one evaluation interval spends.
const DE_TRUST_LOG2: f32 = -12.0;
/// How far from the center (fraction of the screen's short side) a NEW target may be chosen. A
/// target beyond this is a long pan at depth, so the search stays inside this region unless there
/// is no boundary in it at all.
const TARGET_MAX_OFF: f64 = 0.35;
/// How far a target already being tracked may be carried before it is dropped for a fresh one
/// inside [`TARGET_MAX_OFF`]. The gap between the two is hysteresis: without it a goal resting just
/// inside the bound would be re-picked every look.
const TARGET_KEEP_OFF: f64 = 0.45;

/// The steering probe: a small render of the current view with square cells. Per cell: the smooth
/// escape count (`< 0` = interior), the distance estimate as log₂ CELLS (`>= DE_NONE` = none), and
/// the unit gradient of the escape potential in COMPLEX orientation (+y = +imaginary; `(0, 0)` =
/// none) — it points away from the set, so the edge lies along its negative.
pub(crate) struct Probe {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) iter: Vec<f32>,
    pub(crate) de_log2: Vec<f32>,
    pub(crate) normal: Vec<(f32, f32)>,
    /// The iteration cap the probe was rendered with: a pixel still running there reads interior.
    pub(crate) cap: u32,
}

/// What an evaluation decided: the goal (screen fraction) and whether it moved to a different
/// region rather than refining the one it had.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Steer {
    pub(crate) goal: (f64, f64),
    pub(crate) retarget: bool,
}

impl Probe {
    fn interior(&self, k: usize) -> bool {
        self.iter[k] < 0.0
    }

    /// Whether the probe's interior may be its CAP's rather than the set's: interior cells beside
    /// escaped cells that ran right up to the cap. A real minibrot's interior does that too when
    /// the cap is short of its neighbors' escapes, so this says "unproven", never "fake"; the
    /// caller acts on it only while the reference is known to be clamping (`RefWait`).
    ///
    /// ⚠Every escaped cell beside such an interior counts as the set's edge (`boundary_weights`),
    /// so a clamped probe hands the steering a FAKE edge: a contour of the cap, straight across a
    /// smooth field. At the user's 2^648 replay (2026-11-01) three probes had a straight diagonal
    /// "interior" with every escaped cell at 259,134 or 259,135, the dive aimed along it, and one
    /// look later the grown reference showed a smooth field with no boundary at all: a dead end
    /// the steering was led into.
    pub(crate) fn interior_at_cap(&self) -> bool {
        let at_cap = self.cap as f32 - CAP_MARGIN;
        self.iter.iter().any(|&s| s < 0.0) && self.iter.iter().any(|&s| s >= at_cap)
    }

    fn neighbours(&self, i: usize, j: usize) -> impl Iterator<Item = usize> + '_ {
        let (w, h) = (self.w, self.h);
        [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)].into_iter().filter_map(move |(di, dj)| {
            let (ni, nj) = (i as isize + di, j as isize + dj);
            (ni >= 0 && nj >= 0 && (ni as usize) < w && (nj as usize) < h)
                .then(|| nj as usize * w + ni as usize)
        })
    }

    /// How many octaves the view can descend about this cell before the set's nearest point is off
    /// screen: the UNCLAMPED form of the middle case of [`Probe::boundary_weights`], floored at
    /// [`DE_TRUST_LOG2`]. Cells with no estimate fall back to their boundary weight (the abs
    /// families carry no derivative, so depth is not available to rank them by).
    ///
    /// ⭐⭐**A SCORE CANNOT RANK WHAT IT SATURATES ON.** `boundary_weights` reaches 1.0 at a HALF
    /// CELL and stays there — and on a deep view a half cell is ~11 screen pixels, so a median 42%
    /// of the eligible cells were tied at exactly 1.0 (measured over the 69 probes of a reported
    /// dive). The chooser maximized a DENSITY of those tied weights, and the maximum of a density
    /// over a blob is the blob's CENTROID — which, for the spiral that dominates every deep view,
    /// is the smooth eye. That is the "it zooms into a flat region" report, exactly: the goal had a
    /// median 4.0 octaves of descent in it (worst 0.8) while a fully credible 12 was available
    /// inside the bound at every single look. Ranking by depth costs nothing elsewhere — the
    /// deepest cell is also the DENSER one (0.884 against 0.798 over the same probes).
    fn depth(&self, k: usize, weights: &[f32]) -> f64 {
        if self.interior(k) {
            return 0.0;
        }
        if self.de_log2[k] >= DE_NONE {
            return weights[k] as f64;
        }
        (1.0 - self.de_log2[k].max(DE_TRUST_LOG2) as f64).max(0.0)
    }

    /// How surely the set's boundary passes through each cell: 1 = on it, 0 = well clear of it.
    /// Interior cells are 0 — never a goal. This is the QUALIFIER (is this cell a legal goal at
    /// all); [`Probe::depth`] is what ranks the cells that qualify.
    pub(crate) fn boundary_weights(&self) -> Vec<f32> {
        let mut out = vec![0.0f32; self.w * self.h];
        for j in 0..self.h {
            for i in 0..self.w {
                let k = j * self.w + i;
                if self.interior(k) {
                    continue;
                }
                out[k] = if self.neighbours(i, j).any(|n| self.interior(n)) {
                    1.0 // the set's edge runs between this cell and its interior neighbor
                } else if self.de_log2[k] < DE_NONE {
                    // Estimate ≤ ½ cell → 1, ≥ 2 cells → 0, log-linear between. Measured on the
                    // report's probes: flat exterior reads 4–16 cells, structure far below one.
                    ((1.0 - self.de_log2[k]) * 0.5).clamp(0.0, 1.0)
                } else {
                    // No estimate: the escape-count step to a neighbor stands in for it
                    // (≈1.4 counts per cell puts the boundary about a cell away).
                    let c = self.iter[k];
                    let g = self
                        .neighbours(i, j)
                        .filter(|&n| !self.interior(n))
                        .map(|n| (self.iter[n] - c).abs())
                        .fold(0.0f32, f32::max);
                    (g - 0.5).clamp(0.0, 1.0)
                };
            }
        }
        out
    }

    /// Move the screen-fraction point `g` onto the edge line of cell `(i, j)`: the line through
    /// the cell's own edge estimate (center − DE·n) perpendicular to its normal `n`. `None` when
    /// the cell carries no usable estimate (interior, a family without one, a degenerate normal, or
    /// an edge farther than [`EDGE_TRUST`]).
    ///
    /// ⭐⭐**Across the edge, never along it.** Keeping a goal on the boundary used to mean snapping
    /// it to the CENTER of a boundary cell. At the 4× zoom-speed setting the view grows almost an
    /// octave between looks, so that sub-cell error nearly doubles each time: the goal slid off the
    /// edge, was snapped to another center up to two cells away, slid off again — a random walk the
    /// camera chased across a third of the screen in 3.5 s (a user's 1e118 dive, 2026-09-19). The
    /// projection removes only the component of the error that takes the goal OFF the edge; its
    /// place along the edge — which piece of structure the dive is heading into — is left alone.
    /// Verified on real probe fields: one step along −n (screen y flipped) halves the distance to
    /// the edge (median 2.0 → 0.9 cells); along +n it lands on the edge 0% of the time.
    pub(crate) fn project_onto_edge(&self, g: (f64, f64), i: usize, j: usize) -> Option<(f64, f64)> {
        let k = j * self.w + i;
        if self.interior(k) || self.de_log2[k] >= DE_NONE {
            return None;
        }
        let d = (self.de_log2[k] as f64).exp2();
        let (nx, ny) = (self.normal[k].0 as f64, -(self.normal[k].1 as f64)); // screen y is down
        if !(d <= EDGE_TRUST) || nx.hypot(ny) < 0.5 {
            return None;
        }
        // In cell units, where the cells are square.
        let (w, h) = (self.w as f64, self.h as f64);
        let (ex, ey) = (i as f64 + 0.5 - d * nx, j as f64 + 0.5 - d * ny);
        let (gx, gy) = (g.0 * w, g.1 * h);
        let off = (gx - ex) * nx + (gy - ey) * ny;
        if off.abs() > SNAP_R as f64 + 1.0 {
            return None; // not this cell's edge
        }
        Some(((gx - off * nx) / w, (gy - off * ny) / h))
    }
}

/// Mean of `v` over the `(2r+1)²` window around every cell, clipped at the edges.
fn box_mean(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f64> {
    // Summed-area table with a zero row and column in front.
    let mut sat = vec![0.0f64; (w + 1) * (h + 1)];
    for j in 0..h {
        let mut row = 0.0;
        for i in 0..w {
            row += v[j * w + i] as f64;
            sat[(j + 1) * (w + 1) + i + 1] = sat[j * (w + 1) + i + 1] + row;
        }
    }
    let mut out = vec![0.0; w * h];
    for j in 0..h {
        for i in 0..w {
            let (i0, i1) = (i.saturating_sub(r), (i + r + 1).min(w));
            let (j0, j1) = (j.saturating_sub(r), (j + r + 1).min(h));
            let s = sat[j1 * (w + 1) + i1] - sat[j0 * (w + 1) + i1] - sat[j1 * (w + 1) + i0]
                + sat[j0 * (w + 1) + i0];
            out[j * w + i] = s / ((i1 - i0) * (j1 - j0)) as f64;
        }
    }
    out
}

/// Choose the goal for the next stretch of the dive.
///
/// `aspect` = view width / height. `current` = the goal being tracked (screen fraction, already
/// carried through every zoom and pan since it was chosen), `None` on the first evaluation.
/// `may_retarget` = false inside the cooldown after a retarget; a LOST goal (off screen, or no
/// boundary within reach) retargets regardless. `None` = no boundary anywhere in view: a genuine
/// dead end.
pub(crate) fn choose_goal(
    p: &Probe,
    aspect: f64,
    current: Option<(f64, f64)>,
    may_retarget: bool,
) -> Option<Steer> {
    let (w, h) = (p.w, p.h);
    let wt = p.boundary_weights();
    let density = box_mean(&wt, w, h, DENSITY_R);
    let inside: Vec<f32> = p.iter.iter().map(|&s| if s < 0.0 { 1.0 } else { 0.0 }).collect();
    let inside = box_mean(&inside, w, h, DENSITY_R);
    // Richness of a cell's neighborhood: boundary density, discounted where the interior (flat
    // black) fills it.
    let rich = |k: usize| density[k] * (1.0 - 0.5 * inside[k]);
    let frac = |i: usize, j: usize| ((i as f64 + 0.5) / w as f64, (j as f64 + 0.5) / h as f64);
    let short = aspect.min(1.0);
    let centre_w = |f: (f64, f64)| {
        let r = ((f.0 - 0.5) * aspect).hypot(f.1 - 0.5) / short;
        (-r * r / (2.0 * CENTER_SIGMA * CENTER_SIGMA)).exp()
    };
    // How APPEALING a place is: how much structure surrounds it and how short the journey to it is.
    // Both are fractions, so this is bounded and changes smoothly — which is what makes it safe to
    // compare two places by RATIO (see the retarget rule below).
    let appeal = |k: usize, at: (f64, f64)| rich(k) * centre_w(at);
    // What a candidate is worth to RANK them against each other: appeal, led by how far the dive
    // can descend about it ([`Probe::depth`] — the term that was saturated, and the reason the old
    // score settled in the eye of a spiral).
    let score = |k: usize, at: (f64, f64)| p.depth(k, &wt) * appeal(k, at);

    // ⭐⭐**A NEW TARGET MUST FIT THE BOUNDED REGION AROUND THE CENTER.** The center preference only
    // discourages an edge target; it does not forbid one, and a target near the edge is a long pan
    // — at depth the camera would travel most of a screen to reach it. Candidates are therefore
    // limited to `TARGET_MAX_OFF` of the screen's short side from the center, and only when NOTHING
    // qualifies does the search widen — and then to the boundary cell CLOSEST to the center, the
    // shortest journey to structure, rather than the richest one wherever it happens to be.
    let off_centre = |f: (f64, f64)| ((f.0 - 0.5) * aspect).hypot(f.1 - 0.5) / short;
    let mut best: Option<(usize, usize, f64)> = None;
    let mut nearest: Option<(usize, usize, f64)> = None;
    for j in 0..h {
        for i in 0..w {
            let k = j * w + i;
            if wt[k] < ON_BOUNDARY {
                continue;
            }
            let f = frac(i, j);
            let d = off_centre(f);
            if nearest.is_none_or(|b| d < b.2) {
                nearest = Some((i, j, d));
            }
            if d > TARGET_MAX_OFF {
                continue;
            }
            let s = score(k, f);
            if best.is_none_or(|b| s > b.2) {
                best = Some((i, j, s));
            }
        }
    }
    // A new goal goes ON the edge its cell's estimate locates, not at the cell's center.
    let on_edge = |i: usize, j: usize| p.project_onto_edge(frac(i, j), i, j).unwrap_or(frac(i, j));
    let (bi, bj, _) = match (best, nearest) {
        (Some(b), _) => b,
        // Nothing within the bound: head for the closest structure instead, at its own score.
        (None, Some((i, j, _))) => (i, j, score(j * w + i, frac(i, j))),
        (None, None) => return None, // no boundary anywhere in view: a genuine dead end
    };
    let global = Steer { goal: on_edge(bi, bj), retarget: true };

    // A goal the view has carried past the bound is not kept: the dive re-picks inside it rather
    // than panning back across the screen. The slack over `TARGET_MAX_OFF` is what stops a goal
    // sitting just inside the bound from being re-picked every look.
    let in_bounds = |g: &(f64, f64)| {
        (0.0..1.0).contains(&g.0) && (0.0..1.0).contains(&g.1) && off_centre(*g) <= TARGET_KEEP_OFF
    };
    let Some(g) = current.filter(in_bounds) else {
        return Some(global); // the first pick, or the goal left the bounded region
    };
    let gi = ((g.0 * w as f64) as usize).min(w - 1);
    let gj = ((g.1 * h as f64) as usize).min(h - 1);
    // The cell whose edge the goal belongs to: its own while that is still on the boundary, else
    // the NEAREST boundary cell within reach (the richest one was a hill-climb, and at the 4×
    // zoom-speed setting a hill-climb re-aimed every look is exactly the wandering this prevents).
    let anchor = if wt[gj * w + gi] >= ON_BOUNDARY {
        Some((gi, gj))
    } else {
        let mut nearest: Option<(usize, usize, f64)> = None;
        for j in gj.saturating_sub(SNAP_R)..(gj + SNAP_R + 1).min(h) {
            for i in gi.saturating_sub(SNAP_R)..(gi + SNAP_R + 1).min(w) {
                if wt[j * w + i] < ON_BOUNDARY {
                    continue;
                }
                let d = (i as f64 - gi as f64).hypot(j as f64 - gj as f64);
                if nearest.is_none_or(|b| d < b.2) {
                    nearest = Some((i, j, d));
                }
            }
        }
        nearest.map(|(i, j, _)| (i, j))
    };
    let Some((ai, aj)) = anchor else {
        return Some(global); // lost: the goal drifted off the boundary into flat or interior
    };
    // Back onto the edge, moving only across it. Without an estimate (a family with no distance
    // estimate, or an interior-adjacent cell) the goal stays put on its own cell, or takes the
    // center of the nearest boundary cell.
    let refined = p
        .project_onto_edge(g, ai, aj)
        .unwrap_or(if (ai, aj) == (gi, gj) { g } else { frac(ai, aj) });
    // ⭐**Score the goal where it IS, not at the cell that located its edge.** The anchor is only
    // the cell whose estimate the projection used; when the goal had drifted, that is a cell up to
    // `SNAP_R` OFF the edge, and its own depth is the depth of a point off the edge. Judging the
    // goal by it under-rates the goal by exactly the amount the projection just recovered — enough,
    // on a plain straight edge, to lose the goal to a retarget every other look.
    let ri = ((refined.0 * w as f64) as usize).min(w - 1);
    let rj = ((refined.1 * h as f64) as usize).min(h - 1);
    let (rk, ak) = (rj * w + ri, aj * w + ai);

    // ⭐⭐**DEPTH RANKS CANDIDATES; IT MUST NOT DECIDE THE RETARGET.** Depth is a count of OCTAVES —
    // a logarithm — and it saturates at the cap wherever the estimate stops being trustworthy. Put
    // it in a `best > 2 × kept` ratio and both facts bite at once: `best` is the MAXIMUM over ~900
    // cells, so it sits pinned at the cap on 100% of looks (measured over a 2^633 dive), while
    // `kept` is a SINGLE cell's reading that dips as the view grows and the goal drifts off its
    // edge. The test then stops asking "is anywhere twice as good?" and starts asking "has this
    // one reading dipped below half the cap?", which fired on 29 of 68 looks and swung the camera
    // every few seconds — the user's "it keeps zooming somewhere off screen", 2026-09-20.
    //
    // So the two questions are asked separately, each in a currency that can answer it:
    //   • **Is somewhere much more appealing?** A ratio, on the bounded `appeal` terms alone —
    //     exactly the comparison that held the goal steady before depth existed (2 retargets in 56
    //     looks on the user's own dive), and single-cell against single-cell, so no extreme value.
    //   • **Has this goal run out of room?** A THRESHOLD on its own depth, which is what depth is
    //     for. Below `RETARGET_MIN_DEPTH` octaves the dive would magnify past it within a couple of
    //     evaluations, so it goes regardless of what is on offer elsewhere.
    let out_of_runway = p.depth(rk, &wt).max(p.depth(ak, &wt)) < RETARGET_MIN_DEPTH;
    let kept_appeal = appeal(rk, refined).max(appeal(ak, refined));
    let best_appeal = appeal(bj * w + bi, on_edge(bi, bj));
    if may_retarget && (out_of_runway || best_appeal > RETARGET_GAIN * kept_appeal) {
        return Some(global);
    }
    Some(Steer { goal: refined, retarget: false })
}

/// The toast for a dead end — the probe found no boundary anywhere in view — worded for its cause.
///
/// ⭐**"No detail ahead" is the wrong conclusion to hand a user whose iteration count ran out.**
/// A dive at 2^1908 with iterations fixed at 10,000 (2026-09-20) "lost detail" and stopped: its
/// escape range read `[9998, 9998]` — every pixel that escaped did so at the cap and the rest
/// never did — so the probe saw nothing but capped pixels and reported a dead end. The fractal had
/// plenty ahead; the count did not. Two witnesses say which it was: the depth heuristic behind the
/// deep-jump warning (`deep_jump_iter_shortfall`), and the view's own escape range sitting at the
/// cap. Either is enough, and only with auto-iterations OFF — with them on, the budget follows the
/// dive and a dead end is what it says it is.
pub(crate) fn dead_end_message(l2: f64, max_iter: u32, auto_iter: bool, range_hi: Option<f64>) -> String {
    let at_cap = !auto_iter
        && range_hi.is_some_and(|hi| hi.is_finite() && hi >= max_iter as f64 * 0.995);
    match crate::deep_jump_iter_shortfall(l2, max_iter, auto_iter) {
        // Two deliberate lines: the verdict, then the fix (a toast wraps a long line wherever
        // the width falls, which broke mid-parenthesis).
        Some((have, typical)) => tr!(autopilot_dead_end_short, have = have, typical = typical),
        None if at_cap => tr!(autopilot_dead_end_cap, limit = max_iter),
        None => tr!(autopilot_dead_end),
    }
}

/// Where a screen-fraction point lands after `Viewport::zoom_at(pivot, factor)`: the pivot's
/// content stays put and everything else scales away from it by `1/factor`.
pub(crate) fn after_zoom(x: (f64, f64), pivot: (f64, f64), factor: f64) -> (f64, f64) {
    (pivot.0 + (x.0 - pivot.0) / factor, pivot.1 + (x.1 - pivot.1) / factor)
}

/// Which way the counter-rotation turns, pinned by the self-test's Tan Lei check (`view-rotation`
/// group): a Misiurewicz view `|λ|` times deeper turned by `+arg λ` draws the same picture, so a
/// dive holds its spiral still by turning `+arg λ` every `log2|λ|` octaves.
pub(crate) const MISI_TWIST_SIGN: f64 = 1.0;

/// The rotation that holds a Misiurewicz dive's spiral still at depth `l2` (log2 magnification):
/// the angle at the anchor (`rot0` at `l20`) plus `MISI_TWIST_SIGN · twist` for every `repeat`
/// octaves since, wrapped. `None` for a repeat that is not a positive number.
pub(crate) fn misi_counter_turn(rot0: f64, l20: f64, l2: f64, repeat: f64, twist: f64) -> Option<f64> {
    (repeat.is_finite() && repeat > 1e-9 && twist.is_finite() && l2.is_finite())
        .then(|| fractadyne_core::wrap_rotation(rot0 + MISI_TWIST_SIGN * twist * (l2 - l20) / repeat))
}

/// A screen fraction `x` after the view turns by `deg` (the picture counterclockwise on screen,
/// about the screen's center), on a screen `w` x `h` pixels: the content under `x` moves there.
pub(crate) fn after_turn(x: (f64, f64), deg: f64, w: f64, h: f64) -> (f64, f64) {
    let (c, s) = fractadyne_core::rotation_cos_sin(deg);
    // In pixels, y up: turned counterclockwise.
    let (dx, dy) = ((x.0 - 0.5) * w, (0.5 - x.1) * h);
    let (rx, ry) = (c * dx - s * dy, s * dx + c * dy);
    (0.5 + rx / w, 0.5 - ry / h)
}

/// One frame of the smooth dive's camera, decided: zoom about the new `aim` by `factor`, then move
/// the content by `pan` (screen fractions).
#[derive(Clone, Copy, Debug)]
pub(crate) struct GlideStep {
    pub(crate) aim: (f64, f64),
    pub(crate) lead: (f64, f64),
    pub(crate) speed: f64,
    pub(crate) factor: f64,
    pub(crate) pan: (f64, f64),
}

/// The smooth dive's camera for one frame of `dt` seconds at zoom `rate` (nepers/s).
///
/// The aim follows the goal through a `lead` point — two cascaded eases rather than one, because a
/// single ease answers a goal that moves with an instant jump in the camera's VELOCITY, a visible
/// jolt at every retarget. Cascaded, the velocity starts from zero and builds; only acceleration
/// changes abruptly, which the eye does not read as a jerk.
pub(crate) fn glide_step(
    aim: (f64, f64),
    lead: (f64, f64),
    goal: (f64, f64),
    speed: f64,
    rate: f64,
    speed_cap: f64,
    aspect: f64,
    dt: f64,
) -> GlideStep {
    // How far the aim still has to turn, in short-side screen units: through a big turn the zoom
    // eases down to half speed, so the dive visibly steers rather than overshooting. The cap is
    // the Quality priority's pace (`quality_speed_cap`; infinite for Speed) — applied to the
    // WANTED speed, so it is eased into like every other change and never a step.
    let turn = ((goal.0 - aim.0) * aspect).hypot(goal.1 - aim.1) / aspect.min(1.0);
    let want = (rate * (1.0 - 0.5 * (turn / 0.25).clamp(0.0, 1.0))).min(speed_cap.max(0.0));
    let speed = speed + (want - speed) * (1.0 - (-dt / SPEED_TAU).exp());
    // Close each stage. Zooming about the aim scales every distance on screen by e^(speed·dt), so
    // that is added to the closing rate: the NET approach runs at AIM_TAU per stage at any zoom
    // rate (the old fixed 0.5 s ease only just outran the zoom at the slider's 4× setting).
    let close = 1.0 - (-(1.0 / AIM_TAU + speed) * dt).exp();
    let lead = (lead.0 + (goal.0 - lead.0) * close, lead.1 + (goal.1 - lead.1) * close);
    let aim = (aim.0 + (lead.0 - aim.0) * close, aim.1 + (lead.1 - aim.1) * close);
    // ⭐⭐**A TARGET NEAR THE MIDDLE IS LEFT ALONE.** Zooming about a point keeps that point where
    // it is on screen, so the picture only flows outward from it — no sideways motion at all. Any
    // pan on top of that IS sideways motion, and a user sees it: centering on a fixed two seconds
    // left a 4× dive's target 3–5% off center and drifting one way then the other ("sliding"),
    // and simply centering faster made the slide faster rather than removing it. So the pan has a
    // DEAD ZONE: inside `CENTER_DEAD` the aim is left exactly where it is and the dive is a pure
    // zoom; outside, only the excess is eased away (measured in zoom, not seconds, so it behaves
    // the same at every zoom-rate setting). Detail can sit a little off center — it cannot wander
    // to the edge, and it never slides while it is comfortable.
    //
    // ⭐⭐**AND IT IS MEASURED IN THE ZOOM THAT IS HAPPENING, NOT THE ONE THAT WAS ASKED FOR.** The
    // centering used to scale with `rate` — the zoom-rate SETTING — but the zoom speed ramps in over
    // `SPEED_TAU`, so at the moment a dive starts there is a full-rate pan with essentially no zoom
    // underneath it. That is a pure sideways slide, and it is the first thing the user sees: "I
    // still see it start to panning quickly on zoom" (2026-09-20), after the dead zone had already
    // fixed the steady-state drift. Scaling by `speed` keeps the original intent exactly — once the
    // ramp is done `speed` IS `rate` — while making the centering arrive with the zoom instead of
    // before it. It also eases centering off through a turn, when `speed` is deliberately halved:
    // the camera should not slide sideways while it is already steering.
    let short = aspect.min(1.0);
    let (ox, oy) = ((0.5 - aim.0) * aspect / short, (0.5 - aim.1) / short);
    let off = ox.hypot(oy);
    let pan = if off > CENTER_DEAD {
        let c = 1.0 - (-dt * (speed / ZOOM_RATE) / CENTER_TAU).exp();
        let keep = (off - CENTER_DEAD) / off; // ease away only what is past the dead zone
        ((0.5 - aim.0) * c * keep, (0.5 - aim.1) * c * keep)
    } else {
        (0.0, 0.0)
    };
    GlideStep { aim, lead, speed, factor: (-speed * dt).exp(), pan }
}

#[cfg(test)]
#[path = "../tests/unit/autopilot/steering_tests.rs"]
mod steering_tests;
#[cfg(test)]
#[path = "../tests/unit/autopilot/priority_tests.rs"]
mod priority_tests;
#[cfg(test)]
#[path = "../tests/unit/autopilot/target_tests.rs"]
mod target_tests;
#[cfg(test)]
#[path = "../tests/unit/autopilot/ref_wait_tests.rs"]
mod ref_wait_tests;

#[cfg(test)]
#[path = "../tests/unit/autopilot/counter_turn_tests.rs"]
mod counter_turn_tests;

#[cfg(test)]
#[path = "../tests/unit/autopilot/misi_stage_tests.rs"]
mod misi_stage_tests;
