//! Render-request builders — the performance-critical bridge from app state to the GPU.
//! Picks/caches the arbitrary-precision reference orbit, computes the series-approximation
//! skip, and assembles the live (`MandelbrotParams`) and offscreen (`ExportRequest`) jobs,
//! choosing the direct / df32-perturbation / floatexp render mode by depth.

use crate::blinken::events as bl;
use crate::{harness::profile, zoom_iter_cap, FractadyneApp, FractalKind, RenderMode, PERT_FE_THRESHOLD};
use fractadyne_core::Viewport;
use fractadyne_gpu::{ContentReading, MandelbrotParams, RefOffset};
use std::time::{Duration, Instant};

// The cost/watchdog constants this file is built around now live in `crate::tunables` (one place,
// each with the incident that set it). Re-exported so `crate::render::TDR_*` keeps resolving for
// the self-test and the harnesses that read them.
pub(crate) use crate::tunables::*;

/// How a view is classified for cost purposes, and the per-frame GPU work budget that follows.
///
/// Split out of `build_params` so the classification is testable: `is_pert` **must** agree with
/// [`crate::RenderMode::select`], because the motion/hold machinery (reuse-hold, `will_reproject`,
/// prefer-detail) keys off it — if the two disagree, a view is treated as one regime by the
/// renderer and the other by the pacer. That was previously guaranteed only by a comment; it is
/// now pinned by `frame_cost_agrees_with_render_mode`.
pub(crate) struct FrameCost {
    /// Any perturbation regime (mode 0 or 2), i.e. not the cheap direct path.
    pub(crate) is_pert: bool,
    /// Nominal GPU work this frame may spend (texels × iterations).
    pub(crate) budget: u64,
    pub(crate) iter_cap: u32,
}

/// Classify a frame by its `mode` and derive its per-frame work budget.
///
/// A *moving* frame gets a fraction of the budget so that RESOLUTION, not the iteration count,
/// absorbs the cost — a hard cap on iterations starves deep views of the steps they need to
/// escape, and past ~1e420× everything then reads as interior and the moving frame goes solid
/// black. Settled frames get the full `wb·6`, so the final image is unaffected by any of this.
///
/// ⭐Classified by the mode the renderer chose (`FractadyneApp::render_mode`, the one place that is
/// decided), never by its depth a second time: a classification of its own disagreed with the
/// renderer the moment the df32 band could run floatexp (`BAND_FLOATEXP`).
pub(crate) fn frame_cost(work_budget: u64, mode: crate::RenderMode, interacting: bool) -> FrameCost {
    let is_fe = mode.is_floatexp();
    let is_pert = !mode.is_direct();
    let budget = if interacting {
        if is_fe {
            work_budget / 6
        } else if is_pert {
            work_budget / 4
        } else {
            work_budget // direct/shallow: already cheap
        }
    } else {
        work_budget.saturating_mul(6)
    };
    FrameCost { is_pert, budget, iter_cap: crate::MAX_ITER_LIMIT }
}

#[cfg(test)]
#[path = "../tests/unit/render/frame_cost_tests.rs"]
mod frame_cost_tests;

/// What a settle grid refines: `(orbit_id, gpu_iter, view_gen, panel_px, settings_hash)` (see
/// [`TileGrid::key`]).
pub(crate) type GridKey = (u64, u32, u64, [u32; 2], u64);

/// One view's tiled-settle progress. `None` geometry = ARMED: the view has rendered its coarse
/// single-dispatch frame under this key and the next settled frame may start the grid. Tiles then
/// advance one per app frame, center-out.
pub(crate) struct TileGrid {
    /// `(orbit_id, gpu_iter, view_gen, panel_px, settings_hash)` — identifies the exact frame
    /// content being refined. The generation counter stands in for the view position: at 1e106× the
    /// f64 center is degenerate (nearby views project to identical values), so instead ANY motion
    /// frame (interacting, reproject, autopilot) bumps the generation, invalidating the grid.
    /// Composing tiles over a texture whose content belongs to a different view would splice two
    /// views into one image. `panel_px` is the RAW panel resolution, before any budget-derived
    /// shrink: the shrunk resolution jitters with the budget (that jitter is exactly what the
    /// geometry pin exists to absorb), but the panel itself only changes on a real window/layout
    /// resize — which must invalidate the grid, or a completed pin would keep serving the old-size
    /// frame forever. `settings_hash` covers every iterate-affecting setting the GPU's IterKey
    /// watches (coloring method / stripe / trap / SA / BLA / Julia c): a setting change under a
    /// pinned grid must re-arm it, because the GPU-side re-render is scissored to the current tile
    /// and would otherwise splice new-settings data into an old-settings frame.
    pub key: GridKey,
    /// `(resolution, ss, tile side in base px)` — frozen when the grid starts, so a budget update
    /// mid-grid can't reshape the rects underneath the cursor. `None` until the first tiled frame.
    pub geo: Option<(Resolution, u32, u32)>,
    /// Next tile index (in center-out order) to render.
    pub next: u32,
    /// Rows of tile `next` already sent: a tile larger than the admission goes out as strips
    /// (`render::settle_strip`). 0 = none yet.
    pub row: u32,
    /// The last rect sent, which a completed grid repeats so the GPU dedupes it.
    pub last: [u32; 4],
}

/// Result of a multi-reference glitch-corrected iteration render (`render_corrected_iter`):
/// the merged raw iteration buffer plus per-render telemetry summed across the base pass and
/// every correction pass (so a colored corrected export can report real GPU counters/time
/// instead of the zeros `color_iter_buffer` alone produces).
pub(crate) struct CorrectedIter {
    pub pixels: Vec<f32>,
    /// The aux plane, when the frame carries the final angle ([`fractadyne_gpu::render_iter_tiled_aux`]),
    /// each corrected pixel's its own; else empty.
    pub aux: Vec<f32>,
    pub refs_used: usize,
    pub residual: usize,
    pub counters: [u64; fractadyne_gpu::COUNTER_SLOTS],
    pub iterate_ms: f64,
    /// Longest single GPU submission across the base pass and every correction pass, wall-clock ms.
    /// ⭐This path is where the app lost the device twice, and until now it threw the number away —
    /// a glitch-corrected export logged `max_dispatch=0ms` no matter what it had just done. It is
    /// also the field instrument for the gather's one assumption: a gather batch cannot be split
    /// along the iteration axis, so `gather_dispatch_safe` predicts rather than measures its wall.
    pub max_dispatch_ms: f64,
}

/// The four floats of each listed texel of a plane, in the list's order (none for an empty plane).
pub(crate) fn texels_at(plane: &[f32], list: &[usize]) -> Vec<f32> {
    if plane.is_empty() {
        return Vec::new();
    }
    list.iter().flat_map(|&i| plane[i * 4..i * 4 + 4].iter().copied()).collect()
}

// `FRACTADYNE_TRACE` tracing moved to `diag` (categories: req, ref, gpu, tile, glitch —
// see diag::trace_on). The per-frame GPU sizing trace is the `tile` category below: deep-zoom
// frames are sized by a feedback loop against the GPU watchdog and the UI thread, and its
// inputs are invisible from outside — a device-lost crash and a hung window can both come from
// the same over-large dispatch, while the obvious knobs (`max_iter`, `aa`) turn out not to move
// it at all because the resolution shrink normalizes the frame back onto the budget. Reading
// the real numbers settles in one run what guessing at the constants does not.

/// Serializing a reference orbit so an extreme location can be returned to in seconds
/// instead of an hour. See the module for why the artifact is far smaller than it sounds.
pub(crate) mod orbit_blob;
/// The frame-pricing family: what a dispatch costs, what the next one may cost, and the backstops
/// (design/live-render-robustness.md §5.1). Re-exported, so every caller names it as before.
pub(crate) mod pricing;
pub(crate) use pricing::*;
pub(crate) mod actuators;
pub(crate) use actuators::Actuators;
/// What a live frame is, and the identity of the walk it belongs to (design/live-render-robustness.md
/// §5.3, W4): `FrameKind`, decided once from what the frame handed the GPU, and `WalkSig`, built in
/// one place.
pub(crate) mod frame_plan;
pub(crate) mod value_refresh;
pub(crate) use frame_plan::{Resolution, WalkSig};
/// The live frame's decisions as pure functions over a recorded inputs struct, and their recorder
/// (design/live-render-robustness.md §5.4, W5); `--replay` (src/harness/replay.rs) replays them.
pub(crate) mod decide;
/// The start-up speed probe: on a card the calibration table has no entry for, what one nominal
/// step costs in each precision mode, so the first frame's budget and the dispatch ceiling are not
/// guesses made on fast cards (`STARTUP_PROBE`).
pub(crate) mod speed_probe;
/// The self-test's and the UI test's ways into the live reference pipeline: harness code, filed
/// under `src/harness/`, attached here because it needs `render`'s private machinery.
#[path = "harness/render/selfcheck.rs"]
pub(crate) mod selfcheck;
mod types;
pub(crate) use types::*;
mod reference;
pub(crate) use reference::*;
mod pre_switch;
pub(crate) use pre_switch::*;
mod install;
pub(crate) use install::*;
mod prefetch;
pub(crate) use prefetch::*;
mod norm;
pub(crate) use norm::*;
mod export_request;
pub(crate) use export_request::*;
mod corrected;
pub(crate) use corrected::*;
mod settle;
pub(crate) use settle::*;
mod frame_budget;
pub(crate) use frame_budget::*;
mod chunk_walk;
pub(crate) use chunk_walk::*;
mod build_params;
pub(crate) use build_params::*;
mod pin;
pub(crate) use pin::*;
mod live_refresh;
pub(crate) use live_refresh::*;
mod series;
pub(crate) use series::*;






// ================================================================================================
// impl FractadyneApp - the live reference pipeline: install, prefetch, persist, rebuild
// ================================================================================================





// ================================================================================================
// impl FractadyneApp - offline/export render requests
// ================================================================================================




// ================================================================================================
// impl FractadyneApp - glitch-corrected + normalized offline renders
// ================================================================================================


// ================================================================================================
// impl FractadyneApp - view state queries
// ================================================================================================


// ================================================================================================
// impl FractadyneApp - build_params - the live frame request, staged
// ================================================================================================








// ================================================================================================
// Pure frame-controller functions + their property tests (extracted so they can be
// tested without an app; each test module sits beside its subject)
// ================================================================================================








/// What the `FRACTADYNE_REF_ESCAPE_AT=n` instrument does to a reference of `orbit_len` samples
/// whose series skip is `sa_skip`: `None` = leave it (instrument off, or the orbit already ends by
/// `n`); `Some(keep_sa)` = truncate to `n` samples, mark it complete, drop its BLA, and keep the
/// series skip only if it still lands inside the shortened orbit.
pub(crate) fn escape_instrument_plan(orbit_len: u32, sa_skip: u32, n: u32) -> Option<bool> {
    // `then`, not `then_some`: the argument of `then_some` is evaluated even when the condition is
    // false, and `n - 1` underflows for n = 0 — the instrument's OFF state, i.e. every frame.
    (n >= 2 && orbit_len > n).then(|| sa_skip < n - 1)
}

#[cfg(test)]
#[path = "../tests/unit/render/probe_price_tests.rs"]
mod probe_price_tests;

#[cfg(test)]
#[path = "../tests/unit/render/budget_blind_tests.rs"]
mod budget_blind_tests;

#[cfg(test)]
#[path = "../tests/unit/render/motion_jam.rs"]
mod motion_jam;
#[cfg(test)]
#[path = "../tests/unit/render/trajectory_tests.rs"]
mod trajectory_tests;


/// Has the window's DPI state moved enough to be worth a trace line?
///
/// Both comparisons are loose on purpose. `pixels_per_point` is a float that can jitter in its
/// last bits without anything having happened, and the logical size wobbles by fractions of a
/// point as panels settle; logging either would bury the event under noise. A real monitor change
/// moves the scale factor by whole steps (1.0 ↔ 1.25 ↔ 1.5 ↔ 1.75) and the size by many pixels.
///
/// ⭐Reports the size in PHYSICAL pixels because that is the quantity the user sees grow. A
/// window dragged between monitors is *supposed* to keep its logical size and change its physical
/// one; the bug is when the physical size ratchets up past what the new scale factor accounts for.
pub(crate) fn dpi_changed(prev: DpiState, now: DpiState) -> bool {
    (prev.ppp - now.ppp).abs() > 1.0e-4
        || (prev.logical[0] - now.logical[0]).abs() > 0.5
        || (prev.logical[1] - now.logical[1]).abs() > 0.5
}

#[cfg(test)]
#[path = "../tests/unit/render/dpi_trace_tests.rs"]
mod dpi_trace_tests;


#[cfg(test)]
#[path = "../tests/unit/render/coarse_preview_gate_tests.rs"]
mod coarse_preview_gate_tests;
