//! Feature solve (minibrot, Misiurewicz point): the reticle and the background solves.

use super::*;

/// Diameter of the precision reticle, in physical pixels. Kept modest: it is rendered live at the
/// post-click magnification, and it has to be cheap enough to follow a moving cursor.
pub(crate) const RETICLE_PX: u32 = 224;

/// How many frames at the opening of a glide report what was actually presented
/// ([`Perf::glide_probe_left`]) — about a third of a second at 60 fps, which is the window the
/// "goes black when pressing space" report is about.
pub(crate) const GLIDE_PROBE_FRAMES: u32 = 20;

/// How much of the hand's movement the reticle's aim point takes while Shift is held: a quarter, so
/// aiming is 4× finer than the cursor.
///
/// ⛔**The OS pointer speed is not ours to change.** The 2026-09-17 pass asked to "slow mouse
/// acceleration when the reticle is shown", and the literal reading — `SystemParametersInfo` with
/// `SPI_SETMOUSESPEED` — is a machine-wide setting belonging to the user's desktop, which an app
/// must not reach into for its own convenience (and would leave altered if we crashed while it was
/// held). What actually needs to slow down is the AIM, not the cursor, so the aim is mapped from
/// the cursor instead: `aim = anchor + (cursor − anchor) × GAIN`, re-anchored each time Shift goes
/// down. ⭐Absolute rather than accumulated on purpose — an integrating version drifts away from
/// the hand and can never be walked back, while this one is exactly reversible: return the cursor
/// to where Shift was pressed and the aim returns with it.
pub(crate) const RETICLE_AIM_GAIN: f32 = 0.25;

/// What part of the reticle's crosshair a pixel belongs to. `Core` and `Outline` take OPPOSITE
/// inks, so the mark contrasts with its own edge as well as with the fractal under it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ReticleMark {
    None,
    Core,
    Outline,
}

/// Classify one reticle pixel, at `(dx, dy)` from the center in physical pixels, against a reticle
/// of radius `r`. Four arms that stop short of the center, plus a ring marking the exact point.
///
/// ⭐**The arms stop at `GAP` so the pixel under test is never painted over.** The whole purpose of
/// the reticle is to show what is at that point; a crosshair that covers it defeats the feature.
/// The ring is what marks it, which is also why the ring is worth having at all.
pub(crate) fn reticle_mark(dx: f32, dy: f32, r: f32) -> ReticleMark {
    const GAP: f32 = 9.0; // arms start here
    const RING: f32 = 5.0; // radius of the ring around the exact point
    const CORE: f32 = 1.0; // half-thickness of the mark (≈2 px wide)
    const EDGE: f32 = 2.2; // half-thickness including the contrast outline
    let end = (r - 10.0).max(GAP + 4.0); // stop short of the rim stroke
    let (ax, ay) = (dx.abs(), dy.abs());
    let d = (dx * dx + dy * dy).sqrt();
    // An arm runs `along` one axis and is thin `across` the other; `t` widens it in BOTH
    // directions, so the tips and the gap ends get an outline cap too rather than a bare cut.
    let arm = |along: f32, across: f32, t: f32| {
        along >= GAP - t && along <= end + t && across <= t
    };
    let hit = |t: f32| arm(ax, ay, t) || arm(ay, ax, t) || (d - RING).abs() <= t;
    if hit(CORE) {
        ReticleMark::Core
    } else if hit(EDGE) {
        ReticleMark::Outline
    } else {
        ReticleMark::None
    }
}

#[cfg(test)]
#[path = "../tests/unit/feature_solve/reticle_mark_tests.rs"]
mod reticle_mark_tests;

/// What the draw phase saw under the cursor, for the update phase to render a reticle from.
#[derive(Clone)]
pub(crate) struct ReticleAt {
    /// Full-precision complex point under the cursor. An f64 center is useless past ~1e240×, and
    /// the whole point of this feature is aiming at depth.
    pub(crate) cx: fractadyne_core::BigFloat,
    pub(crate) cy: fractadyne_core::BigFloat,
    /// Magnification to render the reticle AT — the view's, times the click factor, so what the
    /// reticle shows is literally what the click is about to give you.
    pub(crate) log2mag: f64,
    pub(crate) precision: usize,
    /// The AIM point in egui points — the damped position the click will take, which the bubble is
    /// placed beside and the connector line runs to.
    pub(crate) screen: egui::Pos2,
    /// Where the hand actually is. Kept separately because [`RETICLE_AIM_GAIN`] holds the two
    /// apart, and a magnifier that does not show the user which of the two it obeys is a trap.
    pub(crate) cursor: egui::Pos2,
}

/// A nucleus solve started by a snapping click-to-zoom. Deliberately NOT [`FeatureSolve`]: that one
/// is owned by the Go-to dialog, is abandoned when the dialog closes, and writes its failures into
/// the dialog's message line. A click has no dialog to report into and must never block, so it gets
/// its own channel and fails silently — the user keeps the view the click gave them, which is a
/// perfectly good answer, just not a snapped one.
pub(crate) struct SnapSolve {
    pub(crate) rx: std::sync::mpsc::Receiver<Option<fractadyne_core::Nucleus>>,
    /// The view the click landed on. If the user has moved since, the answer is stale and is
    /// dropped rather than yanking them somewhere they have already left.
    pub(crate) at_sig: u64,
    pub(crate) started: Instant,
}

/// A feature solve (Go-to ▸ nearest minibrot / Misiurewicz) running OFF the UI thread.
///
/// ⭐These are arbitrary-precision Newton solves whose cost grows with depth, and at depth they
/// are not "slow", they are *seconds to minutes*: a field report at 2.63e58899× (precision 195,724
/// bits) froze the window hard enough for Windows to paint "(Not Responding)" on the title bar. A
/// modal that stops repainting cannot even show progress, so the work has to leave the UI thread.
///
/// The worker runs only the pure `fractadyne-core` calls; everything that needs `&self` — the
/// Newton-Raphson zoom target, the label, the navigation — happens on the main thread when the
/// result arrives.
pub(crate) struct FeatureSolve {
    pub(crate) rx: std::sync::mpsc::Receiver<FeatureOutcome>,
    pub(crate) started: Instant,
    /// The zoom the user asked to land at, carried across so the reply does not have to re-parse.
    pub(crate) zoom_to: Option<f64>,
    /// Set when the requested depth is past what the solver can express, so the reply can say so
    /// instead of navigating to a depth the answer is not accurate for.
    pub(crate) depth_capped: Option<f64>,
    /// The formula the search ran against, so the reply sizes the atom with the same family it was
    /// found in rather than with whatever is selected when it lands.
    pub(crate) formula: u32,
    /// Whether the Go-to dialog is waiting for this answer.
    ///
    /// ⛔**A solve with no dialog must not be judged by the dialog's state.** `poll_feature_solve`
    /// abandons a solve whose dialog has closed — correct for a dialog request, and fatal for the
    /// `M` key, whose request never opens one: the answer was dropped on arrival, every time, with
    /// no jump and no message. It also decides where a FAILURE goes, since there is no message line
    /// to write into when nobody opened the dialog.
    pub(crate) from_dialog: bool,
}

/// What a [`FeatureSolve`] worker computed.
pub(crate) enum FeatureOutcome {
    Nucleus(Option<fractadyne_core::Nucleus>),
    Misiurewicz {
        /// The pair used: detected from the orbit when the user left the boxes blank.
        k: u32,
        p: u32,
        /// Whether that pair was auto-detected (so the UI can fill the boxes in).
        detected: bool,
        outcome: Result<fractadyne_core::Misiurewicz, fractadyne_core::MisiurewiczMiss>,
    },
    /// Auto-detection found no pair at all, so there was nothing to solve for.
    NoPairDetected,
}
