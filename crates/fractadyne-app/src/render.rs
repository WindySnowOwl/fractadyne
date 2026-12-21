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
fn texels_at(plane: &[f32], list: &[usize]) -> Vec<f32> {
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

/// A completed reference recompute (orbit + series-approximation + BLA), ready to install into a
/// view's reference cache. Produced by [`recompute_worker`], off the render thread, so the slow
/// deep-zoom bignum work never blocks a frame.
///
/// `Clone` is cheap on purpose (the orbit and BLA are `Arc`s): the coarse-preview probe clones a
/// result to render a 56×56 verdict frame before deciding whether to install the original.
#[derive(Clone)]
pub(crate) struct RecomputeResult {
    pub(crate) orbit: std::sync::Arc<Vec<[f32; 4]>>,
    pub(crate) orbit_len: u32,
    /// A Julia view's CRITICAL ORBIT ([`critical_orbit`]); empty for every other build.
    pub(crate) crit: std::sync::Arc<Vec<[f32; 4]>>,
    pub(crate) rp: [fractadyne_core::BigFloat; 2],
    pub(crate) sa: fractadyne_core::SeriesSkip,
    /// The worst-case log₂ |δc| `sa` was validated for (`NEG_INFINITY` without one): see
    /// `RefCache::sa_log2_dc`.
    pub(crate) sa_log2_dc: f64,
    /// Whether `sa` keeps to the orbit's shape's cap at `sa_log2_dc` (`RefCache::sa_shape_ok`).
    pub(crate) sa_shape_ok: bool,
    /// THE RENORMALIZED STEP for this reference (`fractadyne_core::RenormStep`); `None` unless the
    /// orbit is periodic, Mandelbrot, not Julia, and a step holds near it.
    pub(crate) rn: Option<fractadyne_core::RenormStep>,
    /// The u-space BLA for `rn` (`fractadyne_core::renorm_bla_gpu`), built with the BLA's `dc_max`;
    /// empty without one.
    pub(crate) rn_bla: std::sync::Arc<Vec<[f32; 4]>>,
    pub(crate) bla: std::sync::Arc<Vec<[f32; 4]>>,
    /// With the masses' momentum (design/masses.md §17), the reference's velocity beside each
    /// sample (core `reference_orbit_masses_vt`), where the tree would go; empty otherwise (and then
    /// `bla` is empty: a frame with momentum takes no tree).
    pub(crate) masses_v: std::sync::Arc<Vec<[f32; 4]>>,
    pub(crate) bla_dc_max_log2: f64,
    /// Stripe frequency the BLA's `agg_stripe` lane was built with, so the live path can detect a
    /// frequency-slider change against it and rebuild (see `RefCache::bla_stripe_freq`).
    pub(crate) bla_stripe_freq: f64,
    /// Stripe tail's α the `agg_stripe` lane was built with (0 = the plain sum; same purpose).
    pub(crate) bla_stripe_tail: f64,
    /// The trap (shape and placement) the BLA's `agg_trap` lane was built with (same
    /// rebuild-on-change purpose).
    pub(crate) bla_trap: crate::Trap,
    /// Precision the orbit was BUILT at — `req_prec + REF_PREC_HEADROOM` on a fresh build, or the
    /// (already headroom-inflated) precision of the orbit a reuse extended.
    pub(crate) prec: usize,
    /// ⭐Precision this build was REQUESTED at, i.e. the caller's `vp.precision`. Recorded because
    /// `prec` is a DERIVED value — see [`precomputed_matches`], whose predecessor compared `prec`
    /// against the request and was therefore unsatisfiable for four years' worth of callers.
    pub(crate) req_prec: usize,
    pub(crate) iter: u32,
    pub(crate) ref_ms: f64,
    /// Per-stage timings (for the export `--profile` breakdown; the live path uses only `ref_ms`).
    pub(crate) series_ms: f64,
    pub(crate) bla_ms: f64,
    /// True when the orbit was TRUNCATED (built to a coarse iteration cap without escaping) — i.e.
    /// a progressive cold-start's fast first stage. The render then caps `max_iter` to the orbit
    /// length so it never rebases past the short reference (which would glitch at extreme depth).
    /// False for a full or escaped orbit.
    pub(crate) partial: bool,
    /// True ONLY for the throwaway first stage of a progressive cold start — the 16,384-iteration
    /// preview `recompute_worker_staged` sends ahead of the full build. The install path parks
    /// these for a usefulness probe instead of installing them sight-unseen: at a deep Misiurewicz
    /// view the preview renders 100% capped, i.e. a SOLID BLACK frame replacing the reprojected
    /// image, held for the minutes the full build takes (field report at 2.37e4000×: 283 s of
    /// black). A coarse build that ESCAPED within the cap is complete, serves as the final result,
    /// and carries `false` here.
    pub(crate) coarse_stage: bool,
    /// Full-precision running state at the orbit's end, cached so a deeper same-point rebuild can
    /// extend it (see [`RefCache::orbit_tail`]). `None` when the orbit escaped (complete) or is empty.
    /// (The precision it was built at — depth precision + reuse HEADROOM — travels in `prec`.)
    pub(crate) orbit_tail: Option<fractadyne_core::OrbitTail>,
    /// The view's `orbit_id` when this build was spawned (see `RecomputeInputs::spawn_orbit_id`).
    pub(crate) spawn_orbit_id: u64,
    /// What its step read besides the formula id ([`reference_step_key`]): the picture key of the
    /// custom formula it was built for, its parameters' values included, and the masses (0 for a
    /// built-in without them): its orbit serves no other value's.
    pub(crate) custom: u64,
    /// The live-render panel's (role, build id) for this build (see `RecomputeInputs::blinken`).
    pub(crate) blinken: (u32, u32),
    /// True when this came from EXTENDING a cached reference ([`try_reuse_reference`]) rather than
    /// picking and building a fresh one.
    ///
    /// ⚠**Exists so an A/B on reuse cannot pass vacuously.** Reuse declines silently — wrong
    /// precision, drifted point, no prefix — and falls back to a fresh build, so "fresh and reused
    /// render the same" is trivially true when the reused arm never reused anything. Every check
    /// that compares the two must assert this first. (The same rule the chunking A/Bs learned:
    /// assert the mechanism RAN before believing a null result.)
    pub(crate) reused: bool,
    /// True when the reused reference came from the ON-DISK orbit cache (`refcache_persist`)
    /// rather than from the live view's memory — the same non-vacuity purpose as `reused`, for
    /// the `orbit-cache` selftest: "the worker found the entry unaided" must be asserted, not
    /// assumed, because a lookup that silently misses falls back to a fresh build that renders
    /// the same picture.
    pub(crate) from_disk: bool,
    /// What became of the speculative CENTER build [`pick_and_build`] runs beside the pick:
    /// `"centre"` (the pick was the center, and this is that build), `"discarded"` (another point
    /// won), `""` (no speculation — every other path). The same non-vacuity purpose as `reused`.
    pub(crate) spec_build: &'static str,
    /// The pick took its walks of the center (phase 2's deep walk and its samples) off that
    /// speculative build instead of walking the center again (`RefPickDiag::centre_from_build`).
    /// The same non-vacuity purpose as `spec_build`.
    pub(crate) pick_centre_from_build: bool,
    /// Where the series skip came from: `"overlap"` (the walk that ran beside the build, kept
    /// under `series_skip_holds_for`), `"walk"` (walked after the build), `""` (no SA).
    pub(crate) sa_from: &'static str,
}

/// A cached reference the worker may EXTEND instead of rebuilding from scratch: the prior orbit's
/// point, df32 samples, full-precision tail, and the precision it was built at. Supplied by
/// `build_params` when the current recompute is a deeper zoom at a still-in-view reference, and
/// by the on-disk orbit cache (`refcache_persist`) for a location visited in an earlier session,
/// and by `--render-expmap`, whose strips all share the dive's one reference.
#[derive(Clone)]
pub(crate) struct ReuseRef {
    pub(crate) point: [fractadyne_core::BigFloat; 2],
    pub(crate) prefix: std::sync::Arc<Vec<[f32; 4]>>,
    pub(crate) tail: fractadyne_core::OrbitTail,
    pub(crate) prec: usize,
}

/// Which queued lookahead slot the dive has ARRIVED at: the DEEPEST ready target at or below the
/// current depth `cur_l2`, or `None` if every ready slot is still ahead of the view. Slots ahead of
/// the view must be HELD, never dropped — dropping them is what turned this queue into a ~400
/// build/s spin through beta.37 (see `playback_ref_prefetch`). Deepest-first because a fast dive
/// can cross several targets between pumps. Pure, so the rule is pinned by `--selftest`.
pub(crate) fn prefetch_reached(cur_l2: f64, slots: &[(f64, bool)]) -> Option<usize> {
    slots
        .iter()
        .enumerate()
        .filter(|(_, (target, ready))| *ready && cur_l2 >= target - PREFETCH_REACH_SLACK)
        .max_by(|a, b| a.1 .0.total_cmp(&b.1 .0))
        .map(|(i, _)| i)
}

/// Lookahead queue length for an interactive glide at `oct_per_s`: enough slots (at
/// `PREFETCH_OCT` spacing) to cover `PREFETCH_RUNWAY_S` of zoom, never fewer than the tour's
/// `PREFETCH_SLOTS`, never more than `PREFETCH_SLOTS_MAX`. Pure, pinned by `--selftest`.
pub(crate) fn prefetch_slots_for(oct_per_s: f64) -> usize {
    let wanted = (oct_per_s.max(0.0) * PREFETCH_RUNWAY_S / PREFETCH_OCT).ceil();
    (wanted as usize).clamp(PREFETCH_SLOTS, PREFETCH_SLOTS_MAX)
}

/// One point on a predicted camera path, in the shape the lookahead prices a build from — the
/// subset of a tour `Sampled` the queue actually reads.
pub(crate) struct TrajSample {
    pub(crate) l2: f64,
    pub(crate) cx: fractadyne_core::BigFloat,
    pub(crate) cy: fractadyne_core::BigFloat,
    pub(crate) fractal: FractalKind,
    pub(crate) julia: bool,
    pub(crate) dual: bool,
}

/// An interactive continuous zoom, predicted forward in CLOSED FORM. The app's glide integrates
/// `zoom_vel += (target − zoom_vel)·(1 − e^(−dt/EASE_TAU))` then `zoom_at(anchor, e^(−vel·dt))`
/// every frame (`ui/central.rs`); that is the exact discretization of `dv/dt = (T − v)/τ`, whose
/// integral is `nepers(τ) = T·τ + (v₀ − T)·τₑ·(1 − e^(−τ/τₑ))`. Because the anchor pixel maps to
/// the SAME complex point every frame, the whole τ-second glide collapses to one
/// `zoom_at(anchor, e^(−nepers))`: centre(τ) = a + e^(−nepers)·(c − a). The autopilot is
/// predicted as the same shape about its goal (`v₀` = its current speed, `T = rate`): its slower
/// ease and turn slow-down reach each depth later than that, and its centering pan only brings the
/// center nearer the goal than predicted. Two effects are knowingly
/// left out, both on the safe side: the pipeline pacer only SLOWS the real dive (targets arrive
/// later than predicted — a prefetch is early, never late), and a moving cursor moves `a` — the
/// queue is re-derived from the live anchor every frame and a build whose center drifted still
/// installs while within `reuse_drift`, else it is superseded exactly like a tour back-out.
pub(crate) struct Glide {
    /// Current log2 magnification and center.
    pub(crate) l2: f64,
    pub(crate) center: (fractadyne_core::BigFloat, fractadyne_core::BigFloat),
    /// Complex point the zoom keeps fixed (under the cursor / the autopilot pivot).
    pub(crate) anchor: (fractadyne_core::BigFloat, fractadyne_core::BigFloat),
    /// Zoom velocity now and the value the easing is heading to, nepers/s (+ = in).
    pub(crate) v0: f64,
    pub(crate) target_v: f64,
    /// Depth past which nothing is predicted (autopilot dive limit; a harness's tour end).
    pub(crate) horizon_l2: f64,
    pub(crate) precision: usize,
    pub(crate) fractal: FractalKind,
}

impl Glide {
    /// Nepers of zoom-in accumulated `tau` seconds from now (see the type doc).
    pub(crate) fn nepers(&self, tau: f64) -> f64 {
        let t = self.target_v;
        t * tau + (self.v0 - t) * crate::EASE_TAU * (1.0 - (-tau / crate::EASE_TAU).exp())
    }

    /// Steady-state zoom speed the slider selects, octaves/s — what sizes the queue.
    pub(crate) fn oct_per_s(&self) -> f64 {
        self.target_v.max(self.v0).max(0.0) / std::f64::consts::LN_2
    }
}

/// Where the camera will be `tau` seconds from now — the ONE thing the reference lookahead needs,
/// abstracted over who knows it: a tour script (today's behavior, byte for byte) or an
/// interactive glide predicted from the zoom-rate slider (see [`Glide`]).
pub(crate) enum Trajectory<'a> {
    Playback { pb: &'a crate::scripting::Playback, e: f64 },
    Glide(Glide),
}

impl Trajectory<'_> {
    /// log2 magnification `tau` seconds ahead. Cheap — the bracket/bisection calls this.
    pub(crate) fn l2_at(&self, tau: f64) -> f64 {
        const LN_2: f64 = std::f64::consts::LN_2;
        match self {
            // `tau == 0` reads the tour exactly where `playback_ref_prefetch` always did (no clamp).
            Trajectory::Playback { pb, e } if tau == 0.0 => pb.sample(*e).logmag / LN_2,
            Trajectory::Playback { pb, e } => pb.sample((e + tau).min(pb.total)).logmag / LN_2,
            Trajectory::Glide(g) => g.l2 + g.nepers(tau) / LN_2,
        }
    }

    /// The full view `tau` seconds ahead (center at the depth's precision).
    pub(crate) fn at(&self, tau: f64) -> TrajSample {
        const LN_2: f64 = std::f64::consts::LN_2;
        match self {
            Trajectory::Playback { pb, e } => {
                let s = pb.sample((e + tau).min(pb.total));
                TrajSample {
                    l2: s.logmag / LN_2,
                    cx: s.cx,
                    cy: s.cy,
                    fractal: s.fractal,
                    julia: s.julia,
                    dual: s.dual,
                }
            }
            Trajectory::Glide(g) => {
                let nep = g.nepers(tau);
                let l2 = g.l2 + nep / LN_2;
                let p = fractadyne_core::precision_for_octaves(l2.max(0.0).ceil() as u64)
                    .max(g.precision);
                let f = (-nep).exp();
                TrajSample {
                    l2,
                    cx: fractadyne_core::lerp_bf(&g.anchor.0, &g.center.0, f, p),
                    cy: fractadyne_core::lerp_bf(&g.anchor.1, &g.center.1, f, p),
                    fractal: g.fractal,
                    julia: false,
                    dual: false,
                }
            }
        }
    }

    /// Depth the prediction stops at (`INFINITY` for a tour — its own clamp at `total` applies).
    pub(crate) fn horizon_l2(&self) -> f64 {
        match self {
            Trajectory::Playback { .. } => f64::INFINITY,
            Trajectory::Glide(g) => g.horizon_l2,
        }
    }
}

/// Whether the INTERACTIVE lookahead may run in this process: never under a task invocation
/// (`--livetest`, `--motiontest`, `--autodive`, … keep their recorded baselines and the tour
/// lookahead they already exercise; `--divetest`'s glide mode calls the pump directly). Read once.
pub(crate) fn interactive_prefetch_allowed() -> bool {
    !crate::launched_as_task()
}

/// One script-playback lookahead slot: an in-flight (or finished, held) future-reference build,
/// tagged with the log2 magnification it targets so the queue spaces targets without duplicates.
/// See [`FractadyneApp::playback_ref_prefetch`].
pub(crate) struct RefPrefetchSlot {
    pub(crate) rx: Option<std::sync::mpsc::Receiver<RecomputeResult>>,
    pub(crate) ready: Option<RecomputeResult>,
    pub(crate) target_l2: f64,
}

/// The NEXT HOLD keyframe's reference, building at the hold's own explicit ask and destination
/// precision DURING the glide toward it — see [`FractadyneApp::playback_hold_prefetch`].
pub(crate) struct HoldPrefetch {
    /// The hold's window `[at, until]` in tour seconds: the build installs from `at` (or as soon
    /// as it lands inside the window) and is orphaned once `until` passes unserved.
    pub(crate) at: f64,
    pub(crate) until: f64,
    pub(crate) slot: RefPrefetchSlot,
}

/// Owned, `Send` inputs for an off-thread reference recompute.
pub(crate) struct RecomputeInputs {
    /// Which path asked for this build (`live` / `lookahead` / `export`), for the breadcrumb only.
    /// Every build logs the same line, so a runaway shows up as thousands of indistinguishable
    /// entries — naming the caller is the difference between reading a 5 MB log and knowing which
    /// queue is spinning.
    pub(crate) origin: &'static str,
    /// The live-render panel's (role, build id): `blinken::events::RefRole` as u32 and an id from
    /// `next_build_id`, so the panel can follow a build from launch to install or drop.
    /// `bl::NO_PANEL_ROLE` for builds the panel does not show (exports).
    pub(crate) blinken: (u32, u32),
    pub(crate) center_bf: [fractadyne_core::BigFloat; 2],
    pub(crate) span: (fractadyne_core::FloatExp, fractadyne_core::FloatExp),
    pub(crate) span_mantissa: fractadyne_core::SpanMantissa,
    pub(crate) delta_exp: i32,
    pub(crate) gpu_iter: u32,
    /// Ceiling on the reference-orbit LENGTH (samples) for THIS build, on top of the global
    /// device-buffer cap. The LIVE path sets it to `LIVE_REF_CAP` so the reference + BLA stay
    /// small (freeze-safe) while pixels iterate PAST it to `gpu_iter` by rebasing — decoupling the
    /// preview's iteration depth from the reference size. Export sets `u32::MAX` (full appetite;
    /// only the device buffer bounds it). See `build_reference_from_point`.
    pub(crate) orbit_len_cap: u32,
    pub(crate) precision: usize,
    pub(crate) julia: bool,
    pub(crate) formula: u32,
    /// The custom formula the orbit is built from when `formula` is `formula::CUSTOM` (the id
    /// alone names no step). Such a build takes its own path — see [`center_reference`].
    pub(crate) custom: Option<std::sync::Arc<crate::custom_formula::CustomFormula>>,
    /// The masses every step of the orbit adds (design/masses.md step 4; `masses_now`: only ones
    /// that move an orbit, on a fractal that takes them). Such a build takes the custom formula's
    /// path ([`center_reference`]): none of the shortcuts that assume the fractal's own step.
    pub(crate) masses: Option<fractadyne_core::masses::Masses>,
    pub(crate) julia_c: (f64, f64),
    pub(crate) do_sa: bool,
    pub(crate) bla_dc_max: Option<fractadyne_core::FloatExp>,
    /// Stripe-average frequency to bake into the BLA `agg_stripe` lane (the aggregate is
    /// freq-specific). Irrelevant unless the stripe coloring rides BLA, but always carried.
    pub(crate) stripe_freq: f64,
    /// The stripe tail's α to bake into the same lane (`fc::stripe_tail_alpha`; 0 = tail off): with
    /// the tail on the lane is the window-weighted sum, not the plain one (`fc::merge_stripe`).
    pub(crate) stripe_tail_alpha: f64,
    /// The orbit trap (shape and placement) to bake into the BLA `agg_trap` lane (the aggregate
    /// is the trap's own). Irrelevant unless orbit-trap rides BLA, but always carried.
    pub(crate) trap: crate::Trap,
    /// The view's outline, which an Outline trap's lane measures from (F4 part 4).
    pub(crate) outline: Option<std::sync::Arc<fractadyne_core::outline::Outline>>,
    /// A prior reference the worker may extend instead of rebuilding (deeper zoom, same in-view
    /// point). `None` forces a fresh best-reference pick + full orbit build.
    pub(crate) reuse: Option<ReuseRef>,
    /// A cap the build obeys if it is LOWERED while the build runs (Mandelbrot builds only; see
    /// `fractadyne_core::reference_orbit_periodic_until`). Only the early `--render` reference
    /// carries one: it starts before the device's orbit cap is known.
    pub(crate) stop_at: Option<std::sync::Arc<std::sync::atomic::AtomicU32>>,
    /// The view's `orbit_id` when this build was SPAWNED — its staleness stamp. A deep build runs
    /// for seconds while other builders (lookahead, hold prefetch) finish and install, so a result
    /// can land against a reference that is already BETTER than the one it started from. Measured
    /// at the 6.5e94× hold: the hold's 4,008,193-sample reference installed, and **97 ms later** an
    /// in-flight reactive build landed 2,008,236 samples on top of it and threw it away. See
    /// `install_recompute`, which drops exactly that: older stamp AND shorter orbit.
    pub(crate) spawn_orbit_id: u64,
    /// The pick may take a nucleus in the view as the reference
    /// (`fractadyne_core::best_reference_diag_nucleus`): an export while the tunable `NUCLEUS_REF`
    /// is on and no audit has turned it off ([`nucleus_pick_enabled`]); the live view's builds
    /// while `NUCLEUS_REF_LIVE` is on as well ([`nucleus_pick_live_enabled`]).
    pub(crate) nucleus: bool,
}

impl RecomputeResult {
    /// What its step read besides the formula id ([`reference_step_key`]), else 0.
    pub(crate) fn custom_key(&self) -> u64 {
        self.custom
    }
}

/// What a reference's step reads besides the formula id, as one key: a custom formula's picture
/// key (`CustomShader::picture`, its values included) and the masses (`Masses::key`, every
/// setting's bits; design/masses.md step 4); 0 for a built-in without masses. Every test that holds
/// a reference to the custom formula's values (`RecomputeResult::custom`, `RefCache::ref_values`,
/// `view_reference_key`) holds it to the masses too, so a reference built for other masses never
/// draws a frame.
pub(crate) fn reference_step_key(
    picture: u64,
    masses: Option<&fractadyne_core::masses::Masses>,
) -> u64 {
    picture ^ masses.map_or(0, fractadyne_core::masses::Masses::key)
}

impl RecomputeInputs {
    /// Hand the worker `r` to reuse — extend, or take as it is — instead of picking and building
    /// afresh. `try_reuse_reference` still checks its precision and its drift against this view,
    /// and a reference that fails either is replaced by a fresh pick.
    pub(crate) fn with_reuse(mut self, r: ReuseRef) -> Self {
        self.reuse = Some(r);
        self
    }
}

impl RecomputeResult {
    /// This reference, for another view's build to reuse (`None` when it kept no tail to extend).
    pub(crate) fn reuse_ref(&self) -> Option<ReuseRef> {
        self.orbit_tail.clone().map(|tail| ReuseRef {
            point: self.rp.clone(),
            prefix: self.orbit.clone(),
            tail,
            prec: self.prec,
        })
    }

    /// Whether this result reused a reference rather than picking and building one.
    pub(crate) fn was_reused(&self) -> bool {
        self.reused
    }
}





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
