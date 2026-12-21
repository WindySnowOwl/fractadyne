//! Settling the view: resolution and idle tests, the settle tiles and their grid, the view's activity and quiescence, and the reuse tests.

use super::*;

/// One view's activity, as the quiescence test reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ViewActivity {
    /// A tiled settle grid is mid-refinement.
    pub tile_pending: bool,
    /// A chunked iteration walk is mid-progression.
    pub chunk_pending: bool,
    /// A reference-orbit build is in flight for this view.
    pub building: bool,
    /// Frames since this view last ENCODED an iterate pass (`fe_dispatch_frame`).
    pub frames_since_dispatch: u64,
}

/// Quiet frames after the last dispatch before a view counts as settled. The tail exists because
/// a dispatch is not the end of the work: the timestamp that prices it comes back up to two
/// frames later, and a settle ramp re-arms on the frame after that. Eight frames is ~2 s at the
/// overlay's own 4 Hz floor — long enough for the per-second rate counters to flush to zero, so
/// standing down cannot freeze a stale non-zero readout on screen.
pub(crate) const IDLE_DISPATCH_FRAMES: u64 = 8;

/// Is the app QUIESCENT — is there nothing left that could change the picture?
///
/// True only when neither view is refining (settle grid or chunk walk), no reference is
/// building, nothing is on a clock (`animating` — animation, scripted playback, the autopilot),
/// and neither view has dispatched an iterate pass for [`IDLE_DISPATCH_FRAMES`]. `rates_clear`
/// additionally says the overlay's per-second counters have already reached zero, so nothing is
/// left mid-decay.
///
/// ⭐**ONE predicate, two readers**, deliberately: the performance panel prints this state as
/// "idle", and it is the same test that stands the overlay's repaint heartbeat down — so the
/// word on screen and the GPU's actual state agree BY CONSTRUCTION rather than by two
/// hand-maintained conditions that drift (the `live_iter_budget` lesson). Before this, the panel
/// said "idle" while the heartbeat kept re-rendering the frame that said it: a fresh default
/// session ticked 3.7 fps and 2.8% CPU forever at the home view, and ~25% GPU duty at a deep
/// view whose color pass costs ~234 ms, redrawing a picture already on screen.
///
/// ⚠**Every mistake here must bias toward BEATING.** A false "busy" costs one cosmetic
/// heartbeat (today's behavior); a false "idle" would stop refreshing the readouts. It can
/// never stall the RENDERER: egui takes the earliest of all requested repaints, so withholding
/// this one cannot suppress another source's, and every real activity source — settle walks,
/// in-flight recomputes, palette/DE/light/orbit animation, tours, autopilot, toasts — already
/// requests its own repaint. `--no-perf` has always run with no heartbeat at all, which is the
/// standing proof that nothing depends on it.
pub(crate) fn render_quiescent(
    views: [ViewActivity; 2],
    animating: bool,
    rates_clear: bool,
) -> bool {
    !animating
        && rates_clear
        && views.iter().all(|v| {
            !v.tile_pending
                && !v.chunk_pending
                && !v.building
                && v.frames_since_dispatch > IDLE_DISPATCH_FRAMES
        })
}

#[cfg(test)]
#[path = "../../tests/unit/render/settle/render_quiescent_tests.rs"]
mod render_quiescent_tests;

#[cfg(test)]
#[path = "../../tests/unit/render/settle/controller_props.rs"]
mod controller_props;

#[cfg(test)]
#[path = "../../tests/unit/render/settle/reuse_tests.rs"]
mod reuse_tests;
