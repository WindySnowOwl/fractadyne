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

/// A completed reference recompute (orbit + series-approximation + BLA), ready to install into a
/// view's reference cache. Produced by [`recompute_worker`], off the render thread, so the slow
/// deep-zoom bignum work never blocks a frame.
///
/// `Clone` is cheap on purpose (the orbit and BLA are `Arc`s): the coarse-preview probe clones a
/// result to render a 56×56 verdict frame before deciding whether to install the original.
#[derive(Clone)]
pub(crate) struct RecomputeResult {
    orbit: std::sync::Arc<Vec<[f32; 4]>>,
    pub(crate) orbit_len: u32,
    /// A Julia view's CRITICAL ORBIT ([`critical_orbit`]); empty for every other build.
    crit: std::sync::Arc<Vec<[f32; 4]>>,
    rp: [fractadyne_core::BigFloat; 2],
    sa: fractadyne_core::SeriesSkip,
    /// The worst-case log₂ |δc| `sa` was validated for (`NEG_INFINITY` without one): see
    /// `RefCache::sa_log2_dc`.
    sa_log2_dc: f64,
    /// Whether `sa` keeps to the orbit's shape's cap at `sa_log2_dc` (`RefCache::sa_shape_ok`).
    sa_shape_ok: bool,
    /// THE RENORMALIZED STEP for this reference (`fractadyne_core::RenormStep`); `None` unless the
    /// orbit is periodic, Mandelbrot, not Julia, and a step holds near it.
    rn: Option<fractadyne_core::RenormStep>,
    /// The u-space BLA for `rn` (`fractadyne_core::renorm_bla_gpu`), built with the BLA's `dc_max`;
    /// empty without one.
    rn_bla: std::sync::Arc<Vec<[f32; 4]>>,
    bla: std::sync::Arc<Vec<[f32; 4]>>,
    /// With the masses' momentum (design/masses.md §17), the reference's velocity beside each
    /// sample (core `reference_orbit_masses_vt`), where the tree would go; empty otherwise (and then
    /// `bla` is empty: a frame with momentum takes no tree).
    pub(crate) masses_v: std::sync::Arc<Vec<[f32; 4]>>,
    bla_dc_max_log2: f64,
    /// Stripe frequency the BLA's `agg_stripe` lane was built with, so the live path can detect a
    /// frequency-slider change against it and rebuild (see `RefCache::bla_stripe_freq`).
    bla_stripe_freq: f64,
    /// Stripe tail's α the `agg_stripe` lane was built with (0 = the plain sum; same purpose).
    bla_stripe_tail: f64,
    /// The trap (shape and placement) the BLA's `agg_trap` lane was built with (same
    /// rebuild-on-change purpose).
    bla_trap: crate::Trap,
    /// Precision the orbit was BUILT at — `req_prec + REF_PREC_HEADROOM` on a fresh build, or the
    /// (already headroom-inflated) precision of the orbit a reuse extended.
    prec: usize,
    /// ⭐Precision this build was REQUESTED at, i.e. the caller's `vp.precision`. Recorded because
    /// `prec` is a DERIVED value — see [`precomputed_matches`], whose predecessor compared `prec`
    /// against the request and was therefore unsatisfiable for four years' worth of callers.
    req_prec: usize,
    iter: u32,
    ref_ms: f64,
    /// Per-stage timings (for the export `--profile` breakdown; the live path uses only `ref_ms`).
    series_ms: f64,
    bla_ms: f64,
    /// True when the orbit was TRUNCATED (built to a coarse iteration cap without escaping) — i.e.
    /// a progressive cold-start's fast first stage. The render then caps `max_iter` to the orbit
    /// length so it never rebases past the short reference (which would glitch at extreme depth).
    /// False for a full or escaped orbit.
    partial: bool,
    /// True ONLY for the throwaway first stage of a progressive cold start — the 16,384-iteration
    /// preview `recompute_worker_staged` sends ahead of the full build. The install path parks
    /// these for a usefulness probe instead of installing them sight-unseen: at a deep Misiurewicz
    /// view the preview renders 100% capped, i.e. a SOLID BLACK frame replacing the reprojected
    /// image, held for the minutes the full build takes (field report at 2.37e4000×: 283 s of
    /// black). A coarse build that ESCAPED within the cap is complete, serves as the final result,
    /// and carries `false` here.
    coarse_stage: bool,
    /// Full-precision running state at the orbit's end, cached so a deeper same-point rebuild can
    /// extend it (see [`RefCache::orbit_tail`]). `None` when the orbit escaped (complete) or is empty.
    /// (The precision it was built at — depth precision + reuse HEADROOM — travels in `prec`.)
    orbit_tail: Option<fractadyne_core::OrbitTail>,
    /// The view's `orbit_id` when this build was spawned (see `RecomputeInputs::spawn_orbit_id`).
    spawn_orbit_id: u64,
    /// What its step read besides the formula id ([`reference_step_key`]): the picture key of the
    /// custom formula it was built for, its parameters' values included, and the masses (0 for a
    /// built-in without them): its orbit serves no other value's.
    custom: u64,
    /// The live-render panel's (role, build id) for this build (see `RecomputeInputs::blinken`).
    blinken: (u32, u32),
    /// True when this came from EXTENDING a cached reference ([`try_reuse_reference`]) rather than
    /// picking and building a fresh one.
    ///
    /// ⚠**Exists so an A/B on reuse cannot pass vacuously.** Reuse declines silently — wrong
    /// precision, drifted point, no prefix — and falls back to a fresh build, so "fresh and reused
    /// render the same" is trivially true when the reused arm never reused anything. Every check
    /// that compares the two must assert this first. (The same rule the chunking A/Bs learned:
    /// assert the mechanism RAN before believing a null result.)
    reused: bool,
    /// True when the reused reference came from the ON-DISK orbit cache (`refcache_persist`)
    /// rather than from the live view's memory — the same non-vacuity purpose as `reused`, for
    /// the `orbit-cache` selftest: "the worker found the entry unaided" must be asserted, not
    /// assumed, because a lookup that silently misses falls back to a fresh build that renders
    /// the same picture.
    from_disk: bool,
    /// What became of the speculative CENTER build [`pick_and_build`] runs beside the pick:
    /// `"centre"` (the pick was the center, and this is that build), `"discarded"` (another point
    /// won), `""` (no speculation — every other path). The same non-vacuity purpose as `reused`.
    spec_build: &'static str,
    /// The pick took its walks of the center (phase 2's deep walk and its samples) off that
    /// speculative build instead of walking the center again (`RefPickDiag::centre_from_build`).
    /// The same non-vacuity purpose as `spec_build`.
    pick_centre_from_build: bool,
    /// Where the series skip came from: `"overlap"` (the walk that ran beside the build, kept
    /// under `series_skip_holds_for`), `"walk"` (walked after the build), `""` (no SA).
    sa_from: &'static str,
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
    rx: Option<std::sync::mpsc::Receiver<RecomputeResult>>,
    ready: Option<RecomputeResult>,
    target_l2: f64,
}

/// The NEXT HOLD keyframe's reference, building at the hold's own explicit ask and destination
/// precision DURING the glide toward it — see [`FractadyneApp::playback_hold_prefetch`].
pub(crate) struct HoldPrefetch {
    /// The hold's window `[at, until]` in tour seconds: the build installs from `at` (or as soon
    /// as it lands inside the window) and is orphaned once `until` passes unserved.
    at: f64,
    until: f64,
    slot: RefPrefetchSlot,
}

/// Owned, `Send` inputs for an off-thread reference recompute.
pub(crate) struct RecomputeInputs {
    /// Which path asked for this build (`live` / `lookahead` / `export`), for the breadcrumb only.
    /// Every build logs the same line, so a runaway shows up as thousands of indistinguishable
    /// entries — naming the caller is the difference between reading a 5 MB log and knowing which
    /// queue is spinning.
    origin: &'static str,
    /// The live-render panel's (role, build id): `blinken::events::RefRole` as u32 and an id from
    /// `next_build_id`, so the panel can follow a build from launch to install or drop.
    /// `bl::NO_PANEL_ROLE` for builds the panel does not show (exports).
    blinken: (u32, u32),
    center_bf: [fractadyne_core::BigFloat; 2],
    span: (fractadyne_core::FloatExp, fractadyne_core::FloatExp),
    span_mantissa: fractadyne_core::SpanMantissa,
    delta_exp: i32,
    gpu_iter: u32,
    /// Ceiling on the reference-orbit LENGTH (samples) for THIS build, on top of the global
    /// device-buffer cap. The LIVE path sets it to `LIVE_REF_CAP` so the reference + BLA stay
    /// small (freeze-safe) while pixels iterate PAST it to `gpu_iter` by rebasing — decoupling the
    /// preview's iteration depth from the reference size. Export sets `u32::MAX` (full appetite;
    /// only the device buffer bounds it). See `build_reference_from_point`.
    orbit_len_cap: u32,
    precision: usize,
    julia: bool,
    formula: u32,
    /// The custom formula the orbit is built from when `formula` is `formula::CUSTOM` (the id
    /// alone names no step). Such a build takes its own path — see [`center_reference`].
    custom: Option<std::sync::Arc<crate::custom_formula::CustomFormula>>,
    /// The masses every step of the orbit adds (design/masses.md step 4; `masses_now`: only ones
    /// that move an orbit, on a fractal that takes them). Such a build takes the custom formula's
    /// path ([`center_reference`]): none of the shortcuts that assume the fractal's own step.
    masses: Option<fractadyne_core::masses::Masses>,
    julia_c: (f64, f64),
    do_sa: bool,
    bla_dc_max: Option<fractadyne_core::FloatExp>,
    /// Stripe-average frequency to bake into the BLA `agg_stripe` lane (the aggregate is
    /// freq-specific). Irrelevant unless the stripe coloring rides BLA, but always carried.
    stripe_freq: f64,
    /// The stripe tail's α to bake into the same lane (`fc::stripe_tail_alpha`; 0 = tail off): with
    /// the tail on the lane is the window-weighted sum, not the plain one (`fc::merge_stripe`).
    stripe_tail_alpha: f64,
    /// The orbit trap (shape and placement) to bake into the BLA `agg_trap` lane (the aggregate
    /// is the trap's own). Irrelevant unless orbit-trap rides BLA, but always carried.
    trap: crate::Trap,
    /// The view's outline, which an Outline trap's lane measures from (F4 part 4).
    outline: Option<std::sync::Arc<fractadyne_core::outline::Outline>>,
    /// A prior reference the worker may extend instead of rebuilding (deeper zoom, same in-view
    /// point). `None` forces a fresh best-reference pick + full orbit build.
    reuse: Option<ReuseRef>,
    /// A cap the build obeys if it is LOWERED while the build runs (Mandelbrot builds only; see
    /// `fractadyne_core::reference_orbit_periodic_until`). Only the early `--render` reference
    /// carries one: it starts before the device's orbit cap is known.
    stop_at: Option<std::sync::Arc<std::sync::atomic::AtomicU32>>,
    /// The view's `orbit_id` when this build was SPAWNED — its staleness stamp. A deep build runs
    /// for seconds while other builders (lookahead, hold prefetch) finish and install, so a result
    /// can land against a reference that is already BETTER than the one it started from. Measured
    /// at the 6.5e94× hold: the hold's 4,008,193-sample reference installed, and **97 ms later** an
    /// in-flight reactive build landed 2,008,236 samples on top of it and threw it away. See
    /// `install_recompute`, which drops exactly that: older stamp AND shorter orbit.
    spawn_orbit_id: u64,
    /// The pick may take a nucleus in the view as the reference
    /// (`fractadyne_core::best_reference_diag_nucleus`): an export while the tunable `NUCLEUS_REF`
    /// is on and no audit has turned it off ([`nucleus_pick_enabled`]); the live view's builds
    /// while `NUCLEUS_REF_LIVE` is on as well ([`nucleus_pick_live_enabled`]).
    nucleus: bool,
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

impl FractadyneApp {
    /// The stripe tail's α the BLA tree's stripe lane is built with (`fc::stripe_tail_alpha`): the
    /// live setting, 0 with the tail off. The orbit's shape's under its method (it takes the lane:
    /// [`crate::ColoringConfig::lane_tail`]).
    pub(crate) fn bla_tail_alpha(&self) -> f64 {
        let (on, len) = self.coloring.lane_tail(self.coloring.color_method);
        fractadyne_core::stripe_tail_alpha(on, len)
    }

    /// The stripe lane's parameter as BLA trees, their caches and the iteration's hash know it: the
    /// stripe density, or under the orbit-shape method, whose sums take the lane (coloring plan
    /// F3), −1 − its kind's number, which no density is ([`shape_of_lane_freq`] reads it back). So
    /// every comparison that rebuilds or patches the lanes for a new density does so for a new kind.
    pub(crate) fn bla_lane_freq(&self) -> f64 {
        if self.coloring.color_method == crate::ColorMethod::OrbitShape {
            -1.0 - f64::from(self.coloring.orbit_shape.gpu_id())
        } else {
            f64::from(self.coloring.stripe_freq)
        }
    }
}

/// The orbit's shape a stripe lane parameter names ([`FractadyneApp::bla_lane_freq`]), if any.
pub(crate) fn shape_of_lane_freq(freq: f64) -> Option<fractadyne_core::coloring::ShapeKind> {
    if freq < 0.0 {
        fractadyne_core::coloring::ShapeKind::ALL
            .get((-1.0 - freq).round() as usize)
            .copied()
    } else {
        None
    }
}

/// Aux coloring aggregates for the BLA tree, derived from a reference orbit and the coloring
/// settings. Triangle-inequality needs `cmag` (= |c_ref| = |Z_1|, since Z_0 = 0 ⇒ Z_1 = c) and the
/// formula's degree `power`, both fixed by the reference. The stripe and trap aggregates depend on
/// the stripe density and the trap shape, so a stripe or trap tree is rebuilt when either changes.
pub(crate) fn aux_agg_from_orbit(
    orbit: &[[f32; 4]],
    stripe_freq: f64,
    stripe_tail_alpha: f64,
    trap: crate::Trap,
    outline: Option<std::sync::Arc<fractadyne_core::outline::Outline>>,
    power: u32,
) -> fractadyne_core::AuxAggParams {
    let cmag = orbit
        .get(1)
        .map(|z| {
            // `sample_xy` decodes extended-range dip samples (NaN-marked); orbit[1] = c is never
            // one in practice, but stay marker-safe.
            let (x, y) = fractadyne_core::sample_xy(z);
            (x * x + y * y).sqrt()
        })
        .unwrap_or(0.0);
    // `stripe_freq` and `trap` must be the LIVE values: the aux aggregates they select
    // (stripe's Σ(0.5+0.5·sin(freq·arg Z)); trap's running min of its distance from Z) are
    // parameter-specific, so a stripe/cross/circle-trap BLA tree rebuilds when its slider changes
    // (see the live rebuild in build_params). `power` is the formula's degree, the
    // triangle-inequality term's (BLA runs for every `z^d + c` family).
    fractadyne_core::AuxAggParams {
        trap_type: trap.shape,
        trap_place: trap.place,
        trap_in: trap.inside,
        outline,
        stripe_freq,
        cmag,
        power: f64::from(power),
        stripe_tail_alpha,
        trap_tail: trap.tail,
        // The orbit's shape takes the stripe's lanes, named by the lane parameter (F3).
        shape: shape_of_lane_freq(stripe_freq),
    }
}

/// Device-derived ceiling on the stored reference-orbit LENGTH (in samples), set once at startup
/// from `max_storage_buffer_binding_size`. The orbit and its BLA tree upload together as one storage
/// buffer sized ~9× the orbit (16 B/sample).
///
/// ⭐This is a BUILD BUDGET, not the hard safety boundary (audit F-05). The hard boundary is the
/// EXACT clamp in `ensure_orbit_capacity` (`fractadyne-gpu::lib`), which clamps the orbit buffer to
/// `max_storage_buffer_binding_size / 16` slots so the bind can NEVER exceed the GPU limit — and
/// because WGSL storage reads are bounds-checked, an under-margined build yields at worst a
/// truncated orbit (wrong pixels), never a `create_bind_group` panic. (Export's analogous exact
/// guard is `check_orbit_binding`, which returns `OrbitTooLarge` rather than clamping.) This cap
/// only keeps the app from spending time BUILDING an orbit that would then be clamped away.
///
/// We cap the orbit BUILD, never the render's `max_iter`: a deep INTERIOR reference that never
/// escapes is truncated to fit, while pixels still iterate to the full count by REBASING past the
/// truncated orbit. An escaping reference shorter than the cap (every corpus location — loc 15's
/// 918 516-sample orbit sits just under the ~928 k cap on a 128 MB device) is therefore untouched.
/// Unset (tests / before device init) ⇒ `u32::MAX`, i.e. no cap.
static ORBIT_LEN_CAP: std::sync::OnceLock<u32> = std::sync::OnceLock::new();

/// Record the orbit-length ceiling from the GPU's storage-buffer binding limit (bytes). Called once
/// at startup from the render state. Orbit + BLA share one binding and total ~9× the orbit at 16 B
/// each, so the orbit budget is `limit / 16 / 9`, less a margin for the BLA's exact ratio varying a
/// little above 8×. First value wins (idempotent).
pub(crate) fn init_orbit_len_cap(max_storage_buffer_binding_size: u32) {
    let limit = max_storage_buffer_binding_size as u64;
    let device_cap = (limit / 16 / 9).saturating_sub(4096).clamp(4096, u32::MAX as u64) as u32;
    // `--set ORBIT_LEN_CAP=N` pins the cap (a render farm passes its smallest machine's, so every
    // machine truncates a deep reference at the same length). More than this GPU holds is refused:
    // lowering it quietly would bring back the per-machine difference the setting exists to remove.
    let requested = crate::tunables::cost().orbit_len_cap;
    let cap = match requested {
        0 => device_cap,
        n if n > device_cap as u64 => {
            eprintln!(
                "fractadyne: --set ORBIT_LEN_CAP={n} is more than this GPU can hold ({device_cap} samples, storage-binding limit {limit} B)."
            );
            crate::exit(2);
        }
        n => n as u32,
    };
    let _ = ORBIT_LEN_CAP.set(cap);
    crate::diag::log_line(
        "gpu",
        &if requested == 0 {
            format!("reference-orbit length cap = {cap} samples (storage-binding limit {limit} B)")
        } else {
            format!("reference-orbit length cap = {cap} samples (--set ORBIT_LEN_CAP; this GPU allows {device_cap})")
        },
    );
}

/// The orbit-build length ceiling — `u32::MAX` (no cap) when unset (tests / before device init).
pub(crate) fn orbit_len_cap() -> u32 {
    ORBIT_LEN_CAP.get().copied().unwrap_or(u32::MAX)
}

/// Reference-orbit length cap for a LIVE build.
///
/// While interacting, `LIVE_REF_CAP` — a short reference keeps every dive-refresh build cheap, and
/// any truncation blobs are transient motion frames. Settled, the cap follows the build's
/// iteration budget: the adaptive iteration boost now routinely raises the settled budget past
/// `LIVE_REF_CAP`, and a NON-ESCAPING reference truncated below the budget comes back
/// `partial=true`, which clamps pixels to the short orbit (`shader_iter` in `build_params`) — the
/// 6.3e63× Misiurewicz-spar "blobs": pixels had budget 351k against a 256k reference. Rebasing
/// past a partial reference is NOT an option (the pixel's δ would be absorbed into the O(1)
/// reference value at sample precision — only escaped-end rebases are sound), so the reference
/// itself must reach the budget. The device binding cap still bounds the build downstream
/// (`orbit_len_cap()`, orbit + BLA sized together), so GPU memory is safe at any value here.
/// `FRACTADYNE_NO_PREFETCH=1`: disable script-playback reference prefetching (both the dive
/// lookahead and the hold prefetch), so a tour exercises the REACTIVE rebuild path alone — the
/// path a GUI user at a deep view has. Diagnostic only; read once.
pub(crate) fn no_prefetch() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| std::env::var("FRACTADYNE_NO_PREFETCH").is_ok_and(|v| v != "0"))
}

/// ⭐`have_len` — the orbit ALREADY INSTALLED for this view — is a FLOOR on the motion cap, and it
/// is what stops a motion-time rebuild from TRUNCATING a deep reference. Measured at the 2e82×
/// hold (`validation/e72-handoff.toml` with `FRACTADYNE_NO_PREFETCH=1`): a rebuild during the glide
/// whose reuse was refused (the cached orbit's precision band ran out) fell back to a FRESH pick,
/// built it to `LIVE_REF_CAP`, and installed **256,001 samples over the installed 1,208,193** — the
/// view then arrived at the hold clamped to a quarter of the orbit it had a moment earlier and
/// rendered **100% black**. The cap exists so a dive's REFRESH builds stay cheap, not so a dive can
/// destroy the reference it is already rendering with; keeping the length we have costs nothing on
/// the reuse path (`extend_reference_orbit` returns the prefix) and costs a re-anchor exactly what
/// the reference on screen already cost.
///
/// It deliberately does NOT let the orbit GROW during motion: `needs_quality` mins the ask with
/// this cap, and at a deep view `min(ask, have_len) == have_len`, so the gate stays quiet and
/// growth still waits for the view to settle (the freeze-safety contract below is untouched).
pub(crate) fn live_orbit_cap(interacting: bool, ref_build_iter: u32, have_len: u32) -> u32 {
    if interacting {
        // ⚠The floor is `have_len` capped by THIS view's ask, not `have_len` outright. Zooming OUT
        // lowers the ask, and a bare floor would make every re-anchor on the way out rebuild the
        // deepest orbit the session ever held (up to the ~7.4M device cap ≈ 10 s of bignum) to
        // serve a view that needs a fraction of it. The truncation this guards against is always
        // `ask > have_len` (the view wants MORE than it has), so the min leaves it untouched.
        crate::LIVE_REF_CAP.max(have_len.min(ref_build_iter))
    } else {
        crate::LIVE_REF_CAP.max(ref_build_iter)
    }
}

/// A dive holding still for its truncated reference (`AutopilotState::ref_wait`, view 0): its
/// reference may GROW as a settled view's does (`live_orbit_cap` without the motion floor), though
/// the view still counts as moving. Holding is what the dive does instead of settling: a settled
/// render at the truncated reference showed its clamped interior, black over the picture, and one
/// abandoned at the resume left its unfinished texture to be reprojected (2026-11-01).
pub(crate) fn holding_for_reference(view: usize, autopilot_active: bool, ref_wait: bool) -> bool {
    view == 0 && autopilot_active && ref_wait
}

/// Is a reference computed off-thread still the right one for a frame wanting `(eff_iter,
/// precision)`? Both sides are the build's INPUTS, so this is satisfiable and the accepted result is
/// the one a synchronous build would have produced — `recompute_worker` is deterministic in its
/// inputs, so reusing it renders byte-identically.
///
/// ⚠**This used to read `r.prec == precision`, which could never be true.** `prec` is the precision
/// the orbit was BUILT at, and a fresh build is always `inp.precision + REF_PREC_HEADROOM` (128) —
/// so the test asked for `precision + 128 == precision`. Every caller silently took the synchronous
/// main-thread fallback: the tour pipeline that computes frame N+1's reference while frame N
/// renders, the normalized tour path, and the deep-export prep whose own comment says it "keeps the
/// UI alive during the (long) bignum reference build". The work was done twice and the second copy
/// won; nothing failed and nothing warned.
/// ⭐**A feature guarded by an impossible condition is indistinguishable from one that is merely
/// slow** — which is why this compares recorded INPUTS, never a derived value, and why
/// `precomputed_matches_a_fresh_build` exists to keep it that way.
///
/// Deliberately `==` and not `>=`: a reference built at a DIFFERENT precision is not always the same
/// df32 samples. A bounded orbit is; an orbit on a repelling cycle (a Misiurewicz point's) parts
/// where the lower precision's rounding has grown into it, and escapes at another iteration
/// (measured 2026-10-17: `precision_tail` in fractadyne-core), so "at least as precise" would not be
/// pixel-identical to the fresh build it replaces.
///
/// ⭐The BLA tree's aggregate lanes are inputs too ([`BlaAux`]): a tour whose trap's phase turns from
/// frame to frame (a keyframe `trap_phase`) builds frame N+1's reference while frame N renders, and a
/// tree folded for frame N's phase would skip frame N+1's orbits by the wrong trap distances.
///
/// ⭐So are a custom formula and its values (`custom`, [`FractadyneApp::custom_reference_key`]). Until
/// 2026-11-30 they were not compared, and a tour whose values changed from frame to frame drew each
/// deep frame about the reference of the values before it (the self-test `tour-formula-values`).
///
/// ⭐And a series skip only where this frame allows one (`skip_ok`: its own build's `do_sa`). A
/// coloring that reads the whole orbit (the stripe average, the trap, the orbit's shape) blocks the
/// skip, and an export takes the reference's skip as it is: until 2026-12-08 a tour whose keyframe
/// switched Smooth to the stripe average drew that frame about the reference built for Smooth, its
/// skipped iterations missing from every pixel's average (the self-test `tour-coloring`).
fn precomputed_matches(
    r: &RecomputeResult,
    eff_iter: u32,
    precision: usize,
    aux: BlaAux,
    custom: u64,
    skip_ok: bool,
) -> bool {
    r.iter == eff_iter
        && r.req_prec == precision
        && BlaAux::of(r) == aux
        && r.custom == custom
        && (skip_ok || r.sa.skip == 0)
}

/// What a reference's BLA tree folds into its aggregate lanes, as the app's coloring sets it: the
/// stripe density, the stripe tail's α and the trap. One function fills a build's inputs with it
/// ([`FractadyneApp::bla_aux`]), so [`precomputed_matches`] compares exactly what the build used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BlaAux {
    pub(crate) stripe_freq: f64,
    pub(crate) stripe_tail_alpha: f64,
    pub(crate) trap: crate::Trap,
}

impl BlaAux {
    /// The lanes a built reference's tree carries.
    fn of(r: &RecomputeResult) -> BlaAux {
        BlaAux { stripe_freq: r.bla_stripe_freq, stripe_tail_alpha: r.bla_stripe_tail, trap: r.bla_trap }
    }
}

/// Pick a reference (once) then build its orbit + series-approximation skip + BLA tree to
/// `inp.gpu_iter` — the slow arbitrary-precision work. Pure and `Send`, so it runs on a worker
/// thread; mirrors the synchronous `compute_reference` + `series_skip_for` + `build_bla`. The
/// progressive cold start (`recompute_worker_staged`) reuses the `pick`/`build` split below.
pub(crate) fn recompute_worker(inp: RecomputeInputs) -> RecomputeResult {
    // The bignum orbit build is the longest silent phase in the app — name it for the
    // watchdog/crash report before starting (D1.2).
    // Memory on the line: a deep reference build is the app's largest allocation by a wide margin
    // (millions of samples plus BLA levels at hundreds of bits), and it is what an out-of-memory
    // abort dies inside — 2026-08-08, `iter=10000000 prec=380` was the last thing the log held
    // before the process vanished. Without a size here the report can name the phase but not say
    // how close it was to the wall.
    crate::diag::build_crumb_start(
        format!(
            "building reference [{}]: iter={} prec={} ({})",
            inp.origin,
            inp.gpu_iter,
            inp.precision,
            crate::diag::memory_summary()
        ),
        u64::from(inp.gpu_iter),
        inp.precision,
    );
    if inp.custom.is_some() || inp.masses.is_some() {
        return center_reference(&inp);
    }
    // Deep-dive reuse: when the prior reference is still valid for this (deeper) frame, EXTEND its
    // orbit instead of recomputing every bignum step (the orbit build dominates a deep frame). Falls
    // back to a fresh pick + full build when there's no reusable orbit or it no longer qualifies.
    let key = orbit_key_for(&inp);
    if let Some(res) = try_reuse_reference(&inp) {
        offer_to_orbit_cache(&res, key, inp.origin);
        return res;
    }
    // ⭐⭐**The on-disk orbit cache, consulted BEFORE the pick.** A location visited in an earlier
    // session — or a view NEAR one — has its orbit on disk, keyed on the reference point, and
    // the lookup admits any entry whose point this view could reuse (the same test as above).
    // Before the pick, not after it, because the pick is not cheap where this matters: at
    // 2.37e4000× the candidate scoring cost 113.7 s against 32.8 s for the orbit itself, so a
    // cache that paid the pick to find its key would leave most of the saving on the table.
    let mut inp = inp;
    if let Some(reuse) = orbit_cache_lookup(&inp, key) {
        inp.reuse = Some(reuse);
        if let Some(mut res) = try_reuse_reference(&inp) {
            res.from_disk = true;
            offer_to_orbit_cache(&res, key, inp.origin);
            return res;
        }
        inp.reuse = None; // cannot happen (the lookup used the same test) — build fresh if it does
    }
    let res = pick_and_build(&inp, crate::tunables::cost().ref_overlap == 1);
    offer_to_orbit_cache(&res, key, inp.origin);
    res
}

/// A custom formula's reference, or one with masses: its orbit from the IR interpreter in bignum
/// (`ir::reference_orbit`), or the fractal's step with the masses' pull
/// (`reference_orbit_masses_t`), with none of the built-ins' machinery — no candidate pick
/// (`best_reference` iterates the built-in steps), no extension of a previous orbit, no disk cache
/// (keyed on the formula id), no series approximation (none is derived for a custom step or the
/// masses' pull; `do_sa` arrives off, and `finish_reference` runs none with masses), and BLA only for
/// masses, from their own 2×2 tree (design/masses.md §16; a custom formula's capabilities leave
/// `bla_dc_max` off). The reference is the view center; when the center
/// escapes early, a 3×3 grid of points a quarter-span apart is tried and the longest orbit kept (the
/// first to reach the cap wins). Pixels past a short reference's end rebase, so the choice is speed
/// and fewer rebases, not correctness.
fn center_reference(inp: &RecomputeInputs) -> RecomputeResult {
    use fractadyne_core as fc;
    let cap = build_cap(inp.gpu_iter, inp);
    let mut best = (inp.center_bf.clone(), build_orbit(&inp.center_bf, inp.gpu_iter, inp, false));
    if best.1.tail.escaped && best.1.len.saturating_mul(2) < cap {
        let prec = inp.precision + REF_PREC_HEADROOM;
        'grid: for (i, j) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
            let p = [
                fc::add_floatexp(&inp.center_bf[0], inp.span.0.mul_f64(0.25 * i as f64), prec),
                fc::add_floatexp(&inp.center_bf[1], inp.span.1.mul_f64(0.25 * j as f64), prec),
            ];
            let b = build_orbit(&p, inp.gpu_iter, inp, false);
            let done = !b.tail.escaped;
            if b.len > best.1.len {
                best = (p, b);
            }
            if done {
                break 'grid;
            }
        }
    }
    let (rp, mut b) = best;
    // An explosive formula's escaping sample can be past what the GPU holds (`trim_reference`);
    // the momentum's V samples keep one beside each that stays, and the mirrors' and lenses' record
    // goes after them once the orbit is the length it will be (⛔cut with the V samples, it lost
    // every step past the orbit's length: a frame read them as zeros, 2026-12-14).
    let len = fractadyne_gpu::custom::trim_reference(&mut b.o);
    b.v.truncate(b.o.len());
    let v = after_orbit(&b.o, b.v, inp, &b.trace);
    finish_reference(
        rp,
        b.o,
        len,
        b.tail,
        b.orbit_prec,
        inp.gpu_iter,
        false,
        inp,
        b.ref_ms,
        None,
        v,
    )
}

/// Pick a reference and build it. With `overlap`, the CENTER's walks run beside the pick instead
/// of after it, and the pick takes its walks of the center off the center's build.
///
/// Why: the sequential order walks the same orbit up to four times. At 4.6e1105× (4K export,
/// the center is the pick) that was phase 2 scoring the center, the rescue re-scoring it, the
/// build walking it again, and the series walk re-iterating it — pick 2.8 s + orbit 1.3 s +
/// series 2.1 s of a 6.2 s reference window.
///
/// The center is candidate 0, deep-scored first, and the likeliest pick, so its build (at the
/// build precision and cap) and its series walk start on their own threads BEFORE the pick. When
/// the pick is the center, that build is the one `build_reference_from_point` would have made —
/// same point, same cap, same precision. The pick's phase 2 and its rescue walk the center at
/// that same precision, so both are read off the build (`centre_walk_from_build`; the build
/// records the extended-range samples phase 2 scores against when the pick would want them,
/// `pick_records_centre`) — before this the pick walked the center again beside the build: two
/// 100,000-bit walks of one orbit at 1e30000×. The series walk runs against an upper bound on
/// the orbit length and is kept under `series_skip_holds_for`, else walked again. Any other pick
/// cancels the series walk, drops the build, and builds as before. The result is therefore
/// byte-identical to `overlap = false`; only the wall-clock changes (`ref-overlap-identical`
/// selftest).
fn pick_and_build(inp: &RecomputeInputs, overlap: bool) -> RecomputeResult {
    use fractadyne_core as fc;
    use std::sync::atomic::{AtomicBool, Ordering};
    // The rescue scores at the pick's precision + REF_RESCUE_EXTRA_BITS and the build runs at
    // + REF_PREC_HEADROOM: the same walk only while these agree.
    const _: () = assert!(crate::tunables::REF_PREC_HEADROOM == fc::REF_RESCUE_EXTRA_BITS);
    // pick_reference scores candidate orbits in bignum; at extreme depth (cold, no reusable
    // reference) this is the DOMINANT export cost — ~7 s of a ~15 s me148 render, far more
    // than the orbit build (~1 s) or BLA build (~0.8 s). Timed here so the lever is visible.
    let pick_trace = |t: Instant, how: &str| {
        if crate::diag::trace_on("ref") {
            crate::diag::trace(
                "ref",
                format!(
                    "pick_reference (candidate scoring) took {:.0}ms{how}",
                    t.elapsed().as_secs_f64() * 1000.0
                ),
            );
        }
    };
    if !overlap {
        let t_pick = Instant::now();
        let rp = pick_reference(inp, None).0;
        pick_trace(t_pick, "");
        return build_reference_from_point(rp, inp.gpu_iter, inp.do_sa, inp);
    }
    let centre = &inp.center_bf;
    // `finish_reference` runs SA for `do_sa`, or for a short escaper, which needs a BLA view.
    // (A BLA view may want SA back for a short escaper — only a formula that HAS one: the folds take
    // a BLA tree but have no series.)
    let sa_may_run = inp.do_sa
        || (inp.bla_dc_max.is_some() && fractadyne_core::formula::caps(inp.formula).series_approximation);
    let cancel_sa = AtomicBool::new(false);
    let record = fc::pick_records_centre(inp.formula, inp.julia, [inp.span.0, inp.span.1]);
    let standing = fractadyne_core::worker_priority::current();
    std::thread::scope(|s| {
        let (tx, rx) = std::sync::mpsc::channel();
        s.spawn(move || {
            standing.adopt();
            let _ = tx.send(build_orbit(centre, inp.gpu_iter, inp, record));
        });
        let cancel = &cancel_sa;
        let sa = sa_may_run.then(|| {
            s.spawn(move || {
                standing.adopt();
                let t = Instant::now();
                let log2_dc = sa_log2_max_dc(inp, centre);
                let skip = fc::series_skip_in_cancellable(
                    fc::selected_backend(),
                    &centre[0],
                    &centre[1],
                    log2_dc,
                    inp.gpu_iter,
                    // An UPPER BOUND on the orbit length: the build stores at most cap + 1 samples.
                    build_cap(inp.gpu_iter, inp).saturating_add(1),
                    inp.formula,
                    inp.precision,
                    Some(cancel),
                );
                SaPre { skip, max_iter: inp.gpu_iter, ms: t.elapsed().as_secs_f64() * 1000.0, log2_dc }
            })
        });
        let built: std::cell::RefCell<Option<BuiltOrbit>> = std::cell::RefCell::new(None);
        let take = || {
            if built.borrow().is_none() {
                *built.borrow_mut() = rx.recv().ok();
            }
        };
        let centre_walk = |want_samples: bool| {
            take();
            let mut b = built.borrow_mut();
            let b = b.as_mut()?;
            // The `c` the center's walks iterate with: the center itself, or Julia's constant.
            let (cx, cy) = if inp.julia {
                (
                    fc::BigFloat::from_f64(inp.julia_c.0, b.orbit_prec),
                    fc::BigFloat::from_f64(inp.julia_c.1, b.orbit_prec),
                )
            } else {
                (centre[0].clone(), centre[1].clone())
            };
            // Phase 2 asks for the samples once; they move to it.
            let fe = if want_samples { b.fe.take() } else { None };
            fc::centre_walk_from_build(
                b.len, &b.tail, fe, &cx, &cy, inp.formula, inp.gpu_iter, b.orbit_prec, want_samples,
            )
        };
        // Phase 2 waits for the build only when the build runs to the pick's own cap: then it holds
        // the whole of the center's walk whatever the orbit does. The live view caps its builds
        // short; there phase 2 walks the center beside phase 1 as before.
        let src = fc::CentreSource { walk: &centre_walk, whole: build_cap(inp.gpu_iter, inp) >= inp.gpu_iter };
        let t_pick = Instant::now();
        let (rp, pick_diag) = pick_reference(inp, Some(src));
        pick_trace(t_pick, " (overlapped with the center's build)");
        let is_centre = same_point(&rp, centre);
        if is_centre {
            take();
        }
        let mut built = built.into_inner();
        if let Some(b) = built.as_mut() {
            b.fe = None; // the pick is done with the recording
        }
        let spec_ms = built.as_ref().map_or(0.0, |b| b.ref_ms);
        let res = match built.filter(|_| is_centre) {
            Some(b) => {
                let sa_wanted = inp.do_sa || sa_short_escaper(inp, b.len, !b.tail.escaped);
                if !sa_wanted {
                    cancel_sa.store(true, Ordering::Relaxed);
                }
                let sa_pre = sa.and_then(|h| h.join().ok()).filter(|_| sa_wanted);
                let v = after_orbit(&b.o, b.v, inp, &b.trace);
                let mut res = finish_reference(
                    rp,
                    b.o,
                    b.len,
                    b.tail,
                    b.orbit_prec,
                    inp.gpu_iter,
                    inp.do_sa,
                    inp,
                    b.ref_ms,
                    sa_pre,
                    v,
                );
                res.spec_build = "centre";
                res.pick_centre_from_build = pick_diag.centre_from_build;
                res
            }
            None => {
                cancel_sa.store(true, Ordering::Relaxed);
                refwaste_log(inp.origin, "SPECULATIVE-DISCARDED", spec_ms);
                let mut res = build_reference_from_point(rp, inp.gpu_iter, inp.do_sa, inp);
                res.spec_build = "discarded";
                res
            }
        };
        if crate::diag::trace_on("ref") {
            crate::diag::trace(
                "ref",
                format!(
                    "[{}] overlap: center build {} ({spec_ms:.0}ms beside the pick), sa={}",
                    inp.origin,
                    if res.spec_build == "centre" { "USED" } else { "DISCARDED" },
                    if res.sa_from.is_empty() { "none" } else { res.sa_from },
                ),
            );
        }
        res
    })
}

/// Exact equality of two bignum points (the pick returns a clone of the center when it picks it).
fn same_point(a: &[fractadyne_core::BigFloat; 2], b: &[fractadyne_core::BigFloat; 2]) -> bool {
    let eq = |x: &fractadyne_core::BigFloat, y: &fractadyne_core::BigFloat| x.cmp(y).is_some_and(|o| o == 0);
    eq(&a[0], &b[0]) && eq(&a[1], &b[1])
}

/// A `--render`'s reference build, started by `main` before the window and GPU device exist
/// ([`FractadyneApp::start_early_cli_reference`]), with a second copy of the inputs it was
/// started from (built by the same call) for [`take_early_reference`]'s exact-match test.
struct EarlyRef {
    inputs: RecomputeInputs,
    handle: std::thread::JoinHandle<RecomputeResult>,
    started: Instant,
    /// The running build's cap, lowered when the device's turns out smaller (see
    /// `take_early_reference`).
    stop_at: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

static EARLY_REF: std::sync::Mutex<Option<EarlyRef>> = std::sync::Mutex::new(None);

/// The early `--render` reference, if one was started and it was started from exactly
/// `inputs`: then it is the build `recompute_worker(inputs)` would make now, and this waits for
/// it. One-shot. Anything else — no early build, a differing input, or a device orbit-length
/// cap that binds (the early build ran before the device reported it, with `orbit_len_cap()`
/// still unbounded) — returns `None` and the caller builds as always; a discard is logged with
/// the field that differed, since a silent miss would just look like a slower render.
/// Headroom to leave free beyond the references — in-flight encode buffers (~1 GB), GPU staging,
/// general slack. A tour's reference lookahead, and an orbit taken from the cache beside the build
/// it abandons, are skipped when they would eat into it.
pub(crate) const REF_MEM_MARGIN: u64 = 1_500_000_000;

/// Conservative peak-build footprint of one reference: the CPU bignum orbit (length ≈ max_iter,
/// ~prec bits/sample + Vec/enum overhead) plus its BLA table. Deliberately high — over-estimating
/// only costs a little overlap, under-estimating risks an out-of-memory abort.
pub(crate) fn est_ref_bytes(max_iter: u32, prec: usize) -> u64 {
    let per_sample = (prec as u64 / 8) * 4 + 128;
    (max_iter as u64).saturating_mul(per_sample)
}

/// How often a render waiting on a reference build looks in the orbit cache.
const WATCH_EVERY: Duration = Duration::from_secs(2);

/// A reference building on another thread, and the same request, kept to watch the orbit cache
/// with while it builds ([`wait_reference_watching`]). A tour's lookahead.
pub(crate) struct PendingReference {
    rx: std::sync::mpsc::Receiver<RecomputeResult>,
    watch: Option<RecomputeInputs>,
    /// What the cache held for the request when its build began ([`cache_best`]).
    known: Option<(std::path::PathBuf, u32)>,
}

impl PendingReference {
    /// Its result — or an admissible orbit that lands in the cache first. The build began a frame
    /// ago, so the cache is looked in at once.
    pub(crate) fn wait(self) -> Option<RecomputeResult> {
        wait_reference_watching(&self.rx, self.watch, self.known, Duration::ZERO)
    }
}

/// The cache's best entry for `inp` right now (path and orbit length), as the build's own lookup
/// would choose it — without reading the orbit.
fn cache_best(inp: &RecomputeInputs) -> Option<(std::path::PathBuf, u32)> {
    if !crate::refcache_persist::enabled() || inp.custom.is_some() {
        return None;
    }
    let fits = |h: &orbit_blob::Header| cache_fit(inp, h);
    crate::refcache_persist::find(&crate::refcache_persist::Query { key: orbit_key_for(inp), fits: &fits }).map(|h| (h.path, h.orbit_len))
}

/// The disk cache's admissibility test for `inp`, shared by every lookup: the entry's fitness for
/// the ask (`reuse_fit`; on disk a complete orbit is an escaped one) and its drift (`reuse_drift`).
fn cache_fit(inp: &RecomputeInputs, h: &orbit_blob::Header) -> Option<f64> {
    if !reuse_fit(inp.gpu_iter, h.orbit_len, !h.partial, crate::tunables::cost().reuse_max_wraps) {
        return None;
    }
    reuse_drift(inp, &h.point, h.prec)
}

/// What one look does with an orbit that arrived in the cache while its build runs.
#[derive(Debug, PartialEq, Eq)]
enum PickupLook {
    /// Read it and take it.
    Take,
    /// No room for it yet: look again at the next look, and `say` so the first time only.
    Short { say: bool },
}

/// Whether an orbit of `orbit_len` samples has room beside the build it would abandon (which keeps
/// its memory until it ends): a few times the orbit's own 16 bytes a sample, plus
/// [`REF_MEM_MARGIN`]; `available` unknown counts as room. Judged from the cache entry's length,
/// before the orbit is read. ⚠Not `est_ref_bytes` — that sizes a second BIGNUM build at `max_iter`:
/// 13.6 GB at the e4000 gate, whose build peaked at 0.47 GB, and it refused every pickup on a
/// machine with 1.9 GB free.
///
/// ⭐Asked at EVERY look, not once: memory is often short only while something else ends. On a render
/// farm at 9.98e60205× (2026-10-29) the controller's own pre-build was finishing as its orbit
/// arrived; the watch ended at that first refusal, the build went on for 100 s more until the stall
/// rule canceled it, and the next run took the same orbit at once.
fn pickup_look(orbit_len: u32, available: Option<u64>, short_said: bool) -> PickupLook {
    let need = (orbit_len as u64).saturating_mul(16 * 4);
    if available.is_none_or(|a| need.saturating_add(REF_MEM_MARGIN) < a) {
        PickupLook::Take
    } else {
        PickupLook::Short { say: !short_said }
    }
}

#[cfg(test)]
#[path = "../tests/unit/render/pickup_tests.rs"]
mod pickup_tests;

/// Wait for a reference building on another thread, stamping liveness once a second (`diag::alive`):
/// a deep build takes minutes, and that is not a hang. ⚠Without the stamp, a tour render that waited
/// 46–90 s on a 2.37e4000× reference logged "possible hang" lines, and its log check turned a
/// successful render's exit 0 into 1 (measured 2026-10-04, in a render farm, whose client then
/// took the renders for crashes). And, with the orbit cache on, look in it
/// every [`WATCH_EVERY`] for an orbit that serves `watch`'s view (the test the lookup before a
/// build uses). ⭐A render farm drops other machines' orbits into a render's cache (design §8):
/// measured 2026-10-04 on the 2.37e4000× gate tour, PLUTO's orbit arrived 31 s into this
/// machine's 91 s build of a reference it would have served, and the build ran to its end. An
/// orbit taken here is a cache hit like any other (`from_disk`, `ref=cache`). The abandoned build
/// is not stopped — reference builds have no cooperative cancel — so it runs to its end on its
/// own, offers its orbit to the cache, and is discarded; and an orbit is taken only with room in
/// memory for it beside that build, asked again at every look ([`pickup_look`]).
fn wait_reference_watching(
    rx: &std::sync::mpsc::Receiver<RecomputeResult>,
    watch: Option<RecomputeInputs>,
    known: Option<(std::path::PathBuf, u32)>,
    first_look: Duration,
) -> Option<RecomputeResult> {
    use std::sync::mpsc::{RecvTimeoutError, TryRecvError};
    // Only a request the cache could serve: a built-in formula (a custom one's orbit is never
    // cached), a fresh build (an extension is quick), the cache on.
    let mut watch = watch.filter(|w| w.custom.is_none() && w.reuse.is_none() && crate::refcache_persist::enabled());
    let key = watch.as_ref().map(orbit_key_for);
    let started = Instant::now();
    let mut next = started + first_look;
    // An orbit arrived with no room for it yet, and the log has said so.
    let mut short_said = false;
    loop {
        match rx.try_recv() {
            Ok(v) => return Some(v),
            Err(TryRecvError::Disconnected) => return None,
            Err(TryRecvError::Empty) => {}
        }
        if let (Some(w), Some(key)) = (watch.as_mut(), key) {
            if Instant::now() >= next {
                next = Instant::now() + WATCH_EVERY;
                // ⚠Only an orbit that ARRIVED: one the cache already held when the build began is
                // the build's own cache hit, being prepared on the worker — taking it again here
                // did that work twice, side by side (frames of the e4000 gate went 6.7 → 10.5 s).
                let arrived = cache_best(w).filter(|now| known.as_ref() != Some(now));
                match arrived.map(|(_, len)| pickup_look(len, crate::sysinfo::available_memory(), short_said)) {
                    Some(PickupLook::Short { say }) => {
                        if say {
                            crate::diag::log_line("ref", "an orbit for this view arrived in the cache, but there is no memory for it beside the build yet — the build continues, and the orbit is taken once there is");
                            short_said = true;
                        }
                    }
                    Some(PickupLook::Take) => {
                        if let Some(reuse) = orbit_cache_lookup(w, key) {
                            w.reuse = Some(reuse);
                            match try_reuse_reference(w) {
                                Some(mut res) => {
                                    res.from_disk = true;
                                    crate::diag::log_line(
                                        "ref",
                                        &format!(
                                            "an orbit for this view arrived in the cache {:.1} s into the wait for its build{} — taken; the build is abandoned and finishes on its own",
                                            started.elapsed().as_secs_f64(),
                                            if short_said { ", once there was memory for it" } else { "" },
                                        ),
                                    );
                                    return Some(res);
                                }
                                None => w.reuse = None,
                            }
                        }
                    }
                    None => {}
                }
            }
        }
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(v) => return Some(v),
            Err(RecvTimeoutError::Timeout) => crate::diag::alive(),
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}

/// Build `inputs`' reference on a worker thread and wait for it ([`wait_reference_watching`],
/// with `watch`, the same request). The worker's own lookup has just looked in the cache, so the
/// first look here is a [`WATCH_EVERY`] later.
pub(crate) fn build_reference_watching(name: &'static str, inputs: RecomputeInputs, watch: Option<RecomputeInputs>) -> RecomputeResult {
    let known = cache_best(&inputs);
    let (tx, rx) = std::sync::mpsc::channel();
    spawn_named(name, move || {
        let _ = tx.send(recompute_worker(inputs));
    });
    wait_reference_watching(&rx, watch, known, WATCH_EVERY).unwrap_or_else(|| panic!("{name}: the reference worker died"))
}

fn take_early_reference(inputs: &RecomputeInputs) -> Option<RecomputeResult> {
    let early = EARLY_REF.lock().ok()?.take()?;
    let why = early_inputs_differ(&early.inputs, inputs);
    // The device's orbit cap was unknown when the early build started. If it binds, TELL the
    // running build (it stops after that many steps, exactly where a build capped there stops)
    // instead of discarding it: a periodic or escaping orbit usually ends long before either cap,
    // and a discard built the same reference twice (a 1e30000 minibrot: 220 s, twice, in
    // parallel). A build already past the cap, or a family the cap cannot reach (it is watched by
    // the Mandelbrot probe), still comes back too long, and is discarded below.
    let device_cap = build_cap(inputs.gpu_iter, inputs);
    let device_binds = device_cap != inputs.gpu_iter.min(inputs.orbit_len_cap);
    if why.is_none() && device_binds {
        early.stop_at.store(device_cap, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(what) = why {
        crate::diag::log_line(
            "ref",
            &format!("early reference DISCARDED — its {what} differs from the export's; building fresh"),
        );
        return None; // the early thread is left to finish on its own
    }
    let asked = early.started.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    let res = early.handle.join().ok()?;
    if device_binds && res.orbit_len > device_cap.saturating_add(1) {
        crate::diag::log_line(
            "ref",
            &format!(
                "early reference DISCARDED — {} samples, past the device's orbit cap {device_cap}; building fresh",
                res.orbit_len
            ),
        );
        return None;
    }
    crate::diag::log_line(
        "ref",
        &format!(
            "early reference USED — started {asked:.0} ms before the export asked for it, which then waited {:.0} ms",
            t.elapsed().as_secs_f64() * 1000.0
        ),
    );
    Some(res)
}

/// The first input that differs between two reference requests, by name; `None` = the same
/// request (every field `recompute_worker` reads, and neither carries a reuse).
fn early_inputs_differ(a: &RecomputeInputs, b: &RecomputeInputs) -> Option<&'static str> {
    let custom = |i: &RecomputeInputs| i.custom.as_ref().map(|c| c.shader.picture);
    // Every setting's bits (`Masses::key`): at depth a bit apart is another picture.
    let masses = |i: &RecomputeInputs| i.masses.as_ref().map(fractadyne_core::masses::Masses::key);
    let fields: [(&'static str, bool); 19] = [
        ("center", !same_point(&a.center_bf, &b.center_bf)),
        ("span", a.span != b.span),
        ("span mantissa", a.span_mantissa != b.span_mantissa),
        ("delta exponent", a.delta_exp != b.delta_exp),
        ("iteration budget", a.gpu_iter != b.gpu_iter),
        ("orbit-length cap", a.orbit_len_cap != b.orbit_len_cap),
        ("precision", a.precision != b.precision),
        ("Julia flag", a.julia != b.julia),
        ("formula", a.formula != b.formula),
        ("custom formula", custom(a) != custom(b)),
        ("masses", masses(a) != masses(b)),
        ("Julia c", a.julia_c.0.to_bits() != b.julia_c.0.to_bits() || a.julia_c.1.to_bits() != b.julia_c.1.to_bits()),
        ("series approximation flag", a.do_sa != b.do_sa),
        ("BLA radius", a.bla_dc_max != b.bla_dc_max),
        ("stripe frequency", a.stripe_freq.to_bits() != b.stripe_freq.to_bits()),
        ("stripe tail", a.stripe_tail_alpha.to_bits() != b.stripe_tail_alpha.to_bits()),
        ("trap", a.trap != b.trap),
        ("reuse", a.reuse.is_some() || b.reuse.is_some()),
        ("nucleus pick", a.nucleus != b.nucleus),
    ];
    fields.iter().find(|(_, d)| *d).map(|(what, _)| *what)
}

impl FractadyneApp {
    /// The reference inputs a fresh single-view export of `vp` builds from — the prefix of
    /// `build_export_request`, which uses this too, so the two cannot drift. `None` for a
    /// direct-mode view (no reference).
    fn export_fresh_reference_inputs(&self, vp: &Viewport, julia: bool) -> Option<RecomputeInputs> {
        let eff_iter = self.export_eff_iter(vp, julia);
        let mode = self.render_mode(self.fractal, julia, vp.magnification());
        if mode.is_direct() {
            return None;
        }
        let scale = vp.gpu_scale();
        Some(self.export_reference_inputs(vp, julia, mode, eff_iter, vp.precision, scale.span_mantissa, scale.delta_exp))
    }

    /// ⭐Start a plain single-view `--render`'s reference build NOW, on its own thread — `main`
    /// calls this right after [`FractadyneApp::new_state`], before eframe creates the window and
    /// GPU device, which takes ~0.7 s the build would otherwise wait out. The export takes the
    /// result only if its own inputs match these exactly (`take_early_reference`), so a render
    /// that differs in any way just builds as before. Tours, dual views, iteration EXRs and
    /// glitch audits are left alone.
    pub(crate) fn start_early_cli_reference(&self) {
        let rc = &self.render_cli;
        if crate::tunables::cost().early_ref != 1
            || !rc.run
            || rc.iter_mode
            || rc.expmap.is_some()
            || rc.audit.is_some()
            || rc.tour.is_some()
            || self.dual
        {
            return;
        }
        let (vp, julia) = (&self.viewport, self.julia_mode);
        let (Some(mut inputs), Some(copy)) =
            (self.export_fresh_reference_inputs(vp, julia), self.export_fresh_reference_inputs(vp, julia))
        else {
            return;
        };
        let stop_at = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(u32::MAX));
        inputs.stop_at = Some(stop_at.clone());
        let spawned = std::thread::Builder::new()
            .name("early-reference".into())
            .spawn(move || recompute_worker(inputs));
        if let (Ok(handle), Ok(mut slot)) = (spawned, EARLY_REF.lock()) {
            *slot = Some(EarlyRef { inputs: copy, handle, started: Instant::now(), stop_at });
            crate::diag::log_line("ref", "early reference build started before the window and GPU (--render)");
        }
    }
}

/// The identity of the orbit `inp` would build: formula, Julia c, and the backend a fresh build
/// would run in. (An EXTENDED orbit keeps the backend of its tail; `offer_to_orbit_cache`
/// substitutes that.)
fn orbit_key_for(inp: &RecomputeInputs) -> orbit_blob::OrbitKey {
    orbit_blob::OrbitKey {
        formula_id: inp.formula,
        julia: inp.julia,
        julia_c: [inp.julia_c.0, inp.julia_c.1],
        backend: fractadyne_core::selected_backend().bit(),
    }
}

/// ⭐⭐**The ONE admissibility test for reusing a reference**, whether it comes from the live
/// view's memory (`inp.reuse`) or from the disk cache: built at a precision this depth can use,
/// and its point still inside the view. Returns the drift in spans (the larger axis) when the
/// reference may be reused.
///
/// The disk lookup calls THIS through `refcache_persist::Query::fits`, and `try_reuse_reference`
/// calls it on what the lookup returns — the producer is gated on the consumer's predicate, so a
/// cache entry can never be selected by one rule and refused by another.
fn reuse_drift(inp: &RecomputeInputs, point: &[fractadyne_core::BigFloat; 2], prec: usize) -> Option<f64> {
    use fractadyne_core as fc;
    if prec < inp.precision {
        return None;
    }
    let dx = fc::ref_offset_mantissa(&inp.center_bf[0], &point[0], inp.delta_exp, inp.precision)
        / inp.span_mantissa.x;
    let dy = fc::ref_offset_mantissa(&inp.center_bf[1], &point[1], inp.delta_exp, inp.precision)
        / inp.span_mantissa.y;
    if dx.abs() > REUSE_MAX_DRIFT || dy.abs() > REUSE_MAX_DRIFT {
        return None;
    }
    Some(dx.abs().max(dy.abs()))
}

/// Of `candidates`, the reference a build of `inp` should reuse: one the reuse test admits
/// ([`reuse_drift`]: its precision enough for this view, its point inside it), the nearest the
/// view's center; `None` when none is. A tour rendered deepest first offers each frame the deeper
/// frames' references it has seen (`scripting::RefChain`) and the tour's deepest frame's.
pub(crate) fn pick_reuse<'a>(inp: &RecomputeInputs, candidates: &[&'a ReuseRef]) -> Option<&'a ReuseRef> {
    candidates
        .iter()
        .filter(|r| !r.prefix.is_empty())
        .filter_map(|r| reuse_drift(inp, &r.point, r.prec).map(|d| (d, *r)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, r)| r)
}

/// §5.8 REFERENCE FITNESS: may an orbit of `orbit_len` samples serve an iteration `ask`? An ESCAPED
/// orbit ends where the reference escaped, so every pixel the ask runs past it rebases off it again
/// and again; past `max_wraps` (`REUSE_MAX_WRAPS`, 0 = off) it is refused and a fresh pick replaces
/// it. A partial orbit is extended and a periodic one wraps by design, so neither is refused.
///
/// ⭐The live reuse passes `tail.escaped`; the disk cache passes `!partial`, which on disk means the
/// same thing because `orbit_blob::encode` never writes a periodic orbit (pinned by
/// `a_cached_complete_orbit_is_an_escaped_one`). One predicate for both, as `reuse_drift` is.
pub(crate) fn reuse_fit(ask: u32, orbit_len: u32, escaped: bool, max_wraps: f64) -> bool {
    max_wraps <= 0.0 || !escaped || ask as f64 <= max_wraps * orbit_len as f64
}

/// Look for an orbit on disk this build could reuse. `None` when the cache is off, holds nothing
/// admissible, or the chosen entry failed to verify (in which case it has been removed).
fn orbit_cache_lookup(inp: &RecomputeInputs, key: orbit_blob::OrbitKey) -> Option<ReuseRef> {
    if !crate::refcache_persist::enabled() {
        return None;
    }
    let t = Instant::now();
    let fits = |h: &orbit_blob::Header| cache_fit(inp, h);
    let hit = crate::refcache_persist::find(&crate::refcache_persist::Query { key, fits: &fits })?;
    let decoded = crate::refcache_persist::load(&hit.path);
    // The index said `len`/`prec`; the rest comes from the file itself, once it has verified.
    let on_disk = decoded
        .as_ref()
        .map(|d| format!(" (built for ask={} at req_prec={}, partial={})", d.header.iter, d.header.req_prec, d.header.partial))
        .unwrap_or_default();
    crate::diag::log_line(
        "cache",
        &format!(
            "orbit cache {} [{}]: {} len={} prec={}{on_disk} drift={:.3} spans ({} of this identity, {} admissible{}) for ask={} in {:.0} ms",
            if decoded.is_some() { "HIT" } else { "entry REFUSED" },
            inp.origin,
            hit.path.file_name().and_then(|f| f.to_str()).unwrap_or("?"),
            hit.orbit_len,
            hit.prec,
            hit.drift,
            hit.candidates,
            hit.admissible,
            hit.runner_up.as_ref().map_or(String::new(), |r| format!(
                "; next len={} partial={} built for ask={} drift={:.3}",
                r.orbit_len, r.partial, r.iter, r.drift
            )),
            inp.gpu_iter,
            t.elapsed().as_secs_f64() * 1000.0,
        ),
    );
    decoded.map(|d| d.reuse)
}

/// Hand a finished build to the on-disk cache, on a detached thread so the worker returns at once.
/// The store decides whether it is worth a file (build-time threshold for a new identity; only a
/// LONGER orbit replaces an existing one), and this checks that first so the common case — a
/// cheap shallow build — costs one lock and no clone.
fn offer_to_orbit_cache(res: &RecomputeResult, key: orbit_blob::OrbitKey, origin: &'static str) {
    if !crate::refcache_persist::enabled() || res.coarse_stage || res.orbit.is_empty() {
        return;
    }
    let Some(tail) = &res.orbit_tail else { return };
    let key = orbit_blob::OrbitKey { backend: tail.backend, ..key };
    let id = orbit_blob::key_id(&key, res.prec, &res.rp);
    if !crate::refcache_persist::wanted(id, res.orbit_len, res.ref_ms) {
        return;
    }
    crate::refcache_persist::offer_async(res.clone(), key, origin);
}

/// Set by `--pick-audit` to render a view with the plain pick, for comparison with the nucleus pick.
pub(crate) static NUCLEUS_PICK_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether an export's pick may take a nucleus as its reference: the tunable `NUCLEUS_REF`, unless
/// an audit has turned it off (`NUCLEUS_PICK_OFF`).
pub(crate) fn nucleus_pick_enabled() -> bool {
    crate::tunables::cost().nucleus_ref == 1 && !NUCLEUS_PICK_OFF.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the live view's pick may: as an export's, and `NUCLEUS_REF_LIVE` on. One answer for the
/// live, hold and tour-lookahead builds, since `nucleus` is part of what makes two builds the same
/// build ([`early_inputs_differ`]): a lookahead picked by another rule could never serve the frame.
pub(crate) fn nucleus_pick_live_enabled() -> bool {
    nucleus_pick_enabled() && crate::tunables::cost().nucleus_ref_live == 1
}

/// Choose the reference point for `inp`. The ranking scan is internally capped (`REF_SCORE_SCAN`),
/// so this is cheap and deterministic — the SAME point comes back for any iteration budget past the
/// cap, which is why a coarse and a full stage share it exactly. `centre`: the pick's walks of the
/// center, from a build of the center ([`pick_and_build`]); `None` walks them here.
fn pick_reference(
    inp: &RecomputeInputs,
    centre: Option<fractadyne_core::CentreSource<'_>>,
) -> ([fractadyne_core::BigFloat; 2], fractadyne_core::RefPickDiag) {
    let (center, span, julia_c) = (&inp.center_bf, [inp.span.0, inp.span.1], [inp.julia_c.0, inp.julia_c.1]);
    // The pick's scoring fans out across every core (fractadyne-core's scoped pool).
    let _pool = crate::blinken::registry::busy_n(
        crate::blinken::registry::Role::Pool,
        std::thread::available_parallelism().map_or(1, |n| n.get()) as u32,
    );
    let (point, diag) = match centre {
        _ if inp.nucleus => fractadyne_core::best_reference_diag_nucleus(
            center, span, inp.formula, inp.julia, julia_c, inp.gpu_iter, inp.precision, centre,
        ),
        Some(centre) => fractadyne_core::best_reference_diag_from_build(
            center, span, inp.formula, inp.julia, julia_c, inp.gpu_iter, inp.precision, centre,
        ),
        None => fractadyne_core::best_reference_diag(
            center, span, inp.formula, inp.julia, julia_c, inp.gpu_iter, inp.precision,
        ),
    };
    if crate::diag::trace_on("ref") {
        // Offset of the pick from the view center, in spans — the same normalization the reuse
        // drift gate uses, so a pick and its later reuse verdicts read in one unit.
        let dx = fractadyne_core::ref_offset_mantissa(
            &inp.center_bf[0],
            &point[0],
            inp.delta_exp,
            inp.precision,
        ) / inp.span_mantissa.x;
        let dy = fractadyne_core::ref_offset_mantissa(
            &inp.center_bf[1],
            &point[1],
            inp.delta_exp,
            inp.precision,
        ) / inp.span_mantissa.y;
        crate::diag::trace(
            "ref",
            format!(
                "pick [{}]: ask={} scored@{}bits survivors={} winner_len={}{}{}{} offset=({dx:.3},{dy:.3}) spans{}{}{}",
                inp.origin,
                inp.gpu_iter,
                diag.scoring_prec,
                diag.survivors,
                diag.winner_len,
                diag.rescued.map(|r| format!(" RESCUED={r}")).unwrap_or_default(),
                if diag.fallback_escaper { " FALLBACK-ESCAPER" } else { "" },
                if diag.centre_from_build { " centre=build" } else { "" },
                // The redesigned phase-2 engine, when it scored anyone (design/pick-redesign.md):
                // appended so every existing `pick [..]:` consumer keeps parsing unchanged.
                if diag.deep_perturb {
                    format!(
                        " deep=perturb(scored={} rb={} fb={})",
                        diag.deep_scored, diag.perturb_rebases, diag.perturb_fallbacks
                    )
                } else {
                    String::new()
                },
                // Phase 1 by perturbation (design/precision-schedule.md P0), likewise appended.
                if diag.scan_perturb { format!(" scan=perturb(rewalked={})", diag.scan_rewalked) } else { String::new() },
                // The nucleus pick, likewise appended.
                diag.nucleus.map(|n| format!(" nucleus={n}")).unwrap_or_default(),
            ),
        );
    }
    (point, diag)
}

/// Build the orbit (to `orbit_iter`, at reuse-headroom precision) + series-approximation skip + BLA
/// tree for a PRE-CHOSEN reference point `rp`. Split out of `recompute_worker` so a progressive cold
/// start builds a short (coarse) orbit and the full one from the SAME point (no pop on refine).
fn build_reference_from_point(
    rp: [fractadyne_core::BigFloat; 2],
    orbit_iter: u32,
    do_sa: bool,
    inp: &RecomputeInputs,
) -> RecomputeResult {
    let b = build_orbit(&rp, orbit_iter, inp, false);
    let v = after_orbit(&b.o, b.v, inp, &b.trace);
    finish_reference(
        rp,
        b.o,
        b.len,
        b.tail,
        b.orbit_prec,
        orbit_iter,
        do_sa,
        inp,
        b.ref_ms,
        None,
        v,
    )
}

/// What follows a built orbit in the reference buffer (`RecomputeResult::masses_v`): the momentum's V
/// samples, and with mirrors or lenses their record after them ([`fractadyne_gpu::masses_after_orbit`]).
fn after_orbit(
    o: &[[f32; 4]],
    v: Vec<[f32; 4]>,
    inp: &RecomputeInputs,
    trace: &fractadyne_core::optics::OpticsTrace,
) -> Vec<[f32; 4]> {
    match &inp.masses {
        Some(m) => fractadyne_gpu::masses_after_orbit(o, v, m, trace),
        None => v,
    }
}

/// A fresh orbit build of one point: what `finish_reference` takes, plus its cost.
struct BuiltOrbit {
    o: Vec<[f32; 4]>,
    /// The masses' momentum's V samples, one beside each of `o`'s; empty without momentum.
    v: Vec<[f32; 4]>,
    /// What each step's hop met, with mirrors or lenses (design/optics.md §13); empty without.
    trace: fractadyne_core::optics::OpticsTrace,
    len: u32,
    tail: fractadyne_core::OrbitTail,
    orbit_prec: usize,
    ref_ms: f64,
    /// The orbit recorded extended-range, when asked for: what the pick's phase 2 scores the
    /// other survivors against (`fractadyne_core::centre_walk_from_build`).
    fe: Option<Vec<fractadyne_core::CFloatExp>>,
}

/// The iteration cap a fresh build of `orbit_iter` walks to. Cap the stored orbit LENGTH to the
/// smaller of this build's cap (`inp.orbit_len_cap` — the LIVE path keeps the reference small for
/// freeze safety) and the GPU storage-binding limit (`orbit_len_cap()`). `orbit_iter` (the
/// render's iteration budget, passed unchanged to `finish_reference`) is untouched — pixels rebase
/// past the truncated orbit to reach the full count. An escaping reference shorter than the cap
/// builds identically (it stops at escape). The build stores at most `cap + 1` samples.
fn build_cap(orbit_iter: u32, inp: &RecomputeInputs) -> u32 {
    orbit_iter.min(inp.orbit_len_cap).min(orbit_len_cap())
}

/// log₂ of the view's larger extent — what a periodic reference is judged against
/// ([`fractadyne_core::OrbitPeriod::valid_for`]).
fn log2_view_span(inp: &RecomputeInputs) -> f64 {
    inp.span.0.log2().max(inp.span.1.log2())
}

/// Build the orbit of `rp` (to `build_cap`, at reuse-headroom precision). Everything the fresh
/// build path walks, in one place, so the speculative center build in [`pick_and_build`] is the
/// same build by construction. `record`: also record it extended-range for the pick (c-plane
/// builds only — a Julia pick never asks).
fn build_orbit(rp: &[fractadyne_core::BigFloat; 2], orbit_iter: u32, inp: &RecomputeInputs, record: bool) -> BuiltOrbit {
    use fractadyne_core as fc;
    let t = Instant::now();
    let orbit_prec = inp.precision + REF_PREC_HEADROOM;
    let zero = fc::BigFloat::from_f64(0.0, orbit_prec);
    let (z0x, z0y, cx0, cy0) = if inp.julia {
        (
            rp[0].clone(),
            rp[1].clone(),
            fc::BigFloat::from_f64(inp.julia_c.0, orbit_prec),
            fc::BigFloat::from_f64(inp.julia_c.1, orbit_prec),
        )
    } else {
        (zero.clone(), zero, rp[0].clone(), rp[1].clone())
    };
    let cap = build_cap(orbit_iter, inp);
    let mut fe = Vec::new();
    let mut v = Vec::new();
    let mut trace = fractadyne_core::optics::OpticsTrace::default();
    let (o, len, tail) = match &inp.custom {
        // Only a formula with a perturbed step reaches here, and those evaluate in bignum (no
        // division or functions) with every parameter supplied.
        Some(c) => {
            let offset = c.offset(inp.julia, orbit_prec);
            let offset = offset.as_ref().map(|[re, im]| [re, im]);
            fc::ir::reference_orbit_sliced(c.drawn(), &z0x, &z0y, &cx0, &cy0, &c.values(inp.julia), offset, cap, orbit_prec)
                .expect("a perturbable custom formula evaluates in bignum")
        }
        None => match &inp.masses {
            // With masses: every step at full precision, no periodic stop (design/masses.md step 4),
            // with their momentum the velocity beside each sample (§17), and with mirrors or lenses
            // what each step's hop met (design/optics.md §13), after them.
            Some(m) => {
                let (o, len, tail, mv, tr) = fc::reference_orbit_masses_ovt(
                    &z0x,
                    &z0y,
                    &cx0,
                    &cy0,
                    inp.formula,
                    m,
                    cap,
                    orbit_prec,
                    inp.julia,
                );
                v = mv;
                trace = tr;
                (o, len, tail)
            }
            None => plain_orbit(
                &z0x,
                &z0y,
                &cx0,
                &cy0,
                cap,
                orbit_prec,
                inp,
                record.then_some(&mut fe),
            ),
        },
    };
    let fe = (record && inp.custom.is_none() && inp.masses.is_none() && !inp.julia).then_some(fe);
    BuiltOrbit {
        o,
        v,
        trace,
        len,
        tail,
        orbit_prec,
        ref_ms: t.elapsed().as_secs_f64() * 1000.0,
        fe,
    }
}

/// [`build_orbit`]'s build of the fractal's own orbit: periodic in the c plane, scheduled for a
/// Julia view.
#[allow(clippy::too_many_arguments)]
fn plain_orbit(
    z0x: &fractadyne_core::BigFloat,
    z0y: &fractadyne_core::BigFloat,
    cx0: &fractadyne_core::BigFloat,
    cy0: &fractadyne_core::BigFloat,
    cap: u32,
    orbit_prec: usize,
    inp: &RecomputeInputs,
    fe: Option<&mut Vec<fractadyne_core::CFloatExp>>,
) -> (Vec<[f32; 4]>, u32, fractadyne_core::OrbitTail) {
    use fractadyne_core as fc;
    if inp.julia {
        // A Julia view: the precision schedule follows dZ/dZ_0 (design/precision-schedule.md P2).
        fc::reference_orbit_julia_t(z0x, z0y, cx0, cy0, inp.formula, cap, orbit_prec)
    } else {
        // ⭐A minibrot-centered view's orbit closes on itself: the build stops at the period and
        // the shader wraps (see `OrbitPeriod`), instead of walking the whole cap — at 1e10000×,
        // 137,396 steps instead of 4.12 million. Julia's orbit starts at the center, not 0.
        fc::reference_orbit_periodic_until(
            z0x,
            z0y,
            cx0,
            cy0,
            inp.formula,
            cap,
            orbit_prec,
            log2_view_span(inp),
            inp.stop_at.as_deref(),
            fe,
        )
    }
}

/// THE CRITICAL ORBIT of a Julia view: the same map's orbit of the critical point,
/// `W_0 = 0, W_{k+1} = W_k² + c` (the family's own step), to the reference's own cap and at its
/// precision. The shader rebases a pixel onto it when that leaves a smaller δz than the reference's
/// start does (`crit_on` in mandelbrot.wgsl): `Z_0` is the reference pixel, and a δz of its size
/// lost the pixel in df32 — the straight-edged smooth patch in a dual-view Julia panel (2026-11-19).
///
/// Built by the Julia builder from `Z_0 = 0`, so it is the main reference's map by construction
/// (its `c`, and Phoenix's previous term — though Phoenix is left out, below). Its schedule then
/// keeps full precision throughout (`dZ/dZ_0` is 0 past the first step), as it must: nothing
/// shrinks a rounding error on its way back to a start that is exactly 0.
///
/// Empty — the rule before — for a Mandelbrot view, a custom formula (its module rebases in its
/// own code, `@@CUSTOM_REBASE`), Phoenix (a rebased δz_{n-1} is the full previous value onto either
/// start, so nothing is gained), and a build with a BLA tree (none for a Julia view, but the shader's
/// buffer layout has no room for both, `fractadyne_gpu::crit_span`). It depends only on the formula,
/// `c`, the cap and the precision, so the last few are kept: the Julia view's reference is rebuilt on
/// every pan, its `c` only when the main view moves.
fn critical_orbit(inp: &RecomputeInputs, orbit_iter: u32, orbit_prec: usize) -> std::sync::Arc<Vec<[f32; 4]>> {
    use fractadyne_core as fc;
    type Key = (u32, u64, u64, u32, usize);
    static KEPT: std::sync::Mutex<Vec<(Key, std::sync::Arc<Vec<[f32; 4]>>)>> = std::sync::Mutex::new(Vec::new());
    const KEEP: usize = 4;
    // Nor with masses: the critical orbit would be the fractal's own (the shader's `crit_on` agrees).
    if !inp.julia
        || inp.custom.is_some()
        || inp.masses.is_some()
        || inp.formula == fc::formula::PHOENIX
        || inp.bla_dc_max.is_some()
    {
        return std::sync::Arc::new(Vec::new());
    }
    let cap = build_cap(orbit_iter, inp);
    let key: Key = (inp.formula, inp.julia_c.0.to_bits(), inp.julia_c.1.to_bits(), cap, orbit_prec);
    if let Some((_, o)) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(k, _)| *k == key) {
        return o.clone();
    }
    let t = Instant::now();
    let zero = fc::BigFloat::from_f64(0.0, orbit_prec);
    let cx = fc::BigFloat::from_f64(inp.julia_c.0, orbit_prec);
    let cy = fc::BigFloat::from_f64(inp.julia_c.1, orbit_prec);
    let (o, len, tail) = fc::reference_orbit_julia_t(&zero, &zero, &cx, &cy, inp.formula, cap, orbit_prec);
    if crate::diag::trace_on("ref") {
        crate::diag::trace(
            "ref",
            format!(
                "[{}] critical orbit: len={len} escaped={} cap={cap} prec={orbit_prec} | {:.1}ms",
                inp.origin,
                tail.escaped,
                t.elapsed().as_secs_f64() * 1000.0
            ),
        );
    }
    let o = std::sync::Arc::new(o);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if kept.len() >= KEEP {
        kept.remove(0);
    }
    kept.push((key, o.clone()));
    o
}

/// A series skip walked BEFORE the orbit length was known (beside the build, in
/// [`pick_and_build`]), against an upper bound on it. `finish_reference` keeps it only under
/// `series_skip_holds_for` and the same iteration budget.
struct SaPre {
    skip: fractadyne_core::SeriesSkip,
    max_iter: u32,
    ms: f64,
    /// The radius it was walked for ([`sa_log2_max_dc`] about the center).
    log2_dc: f64,
}

/// log₂ of the series approximation's worst-case |δc| for reference `rp`: its offset from the
/// view center plus the half-diagonal, in the view's delta exponent.
fn sa_log2_max_dc(inp: &RecomputeInputs, rp: &[fractadyne_core::BigFloat; 2]) -> f64 {
    series_log2_dc(&inp.center_bf, rp, inp.delta_exp, inp.precision, inp.span_mantissa)
}

/// log₂ of the worst-case |δc| a view asks of a series about reference `rp`: the reference's offset
/// from the view's `centre` plus the half-diagonal of a view `span_mantissa` × 2^`delta_exp` across.
/// What a build validates its series for ([`sa_log2_max_dc`]), and what each frame asks of it
/// ([`series_fits`]).
pub(crate) fn series_log2_dc(
    centre: &[fractadyne_core::BigFloat; 2],
    rp: &[fractadyne_core::BigFloat; 2],
    delta_exp: i32,
    precision: usize,
    span_mantissa: fractadyne_core::SpanMantissa,
) -> f64 {
    use fractadyne_core as fc;
    let dx = fc::ref_offset_mantissa(&centre[0], &rp[0], delta_exp, precision);
    let dy = fc::ref_offset_mantissa(&centre[1], &rp[1], delta_exp, precision);
    let roff = (dx * dx + dy * dy).sqrt();
    let half_diag = 0.5 * (span_mantissa.x * span_mantissa.x + span_mantissa.y * span_mantissa.y).sqrt();
    delta_exp as f64 + (roff + half_diag).max(1e-300).log2()
}

/// A SHORT ESCAPED reference (deep EXTERIOR): the orbit escapes early (e.g. ~3.3k iters at 1e261×)
/// and this orbit geometry has an EARLY-ITERATION perturbation glitch. A BLA view normally turns
/// SERIES APPROXIMATION off ("BLA subsumes SA") — which leaves that glitch EXPOSED and shatters the
/// view into "distorted overlapping tiles" (the e260 exterior artifact; confirmed headlessly:
/// independent of BLA eps / dc_max / max-skip-level — it was never the skip validity). SA masks the
/// glitch by seeding δz analytically PAST the early iterations, so `finish_reference` forces it
/// back on for one. The BLA is KEPT (SA seeds, the BLA skips from there): dropping it instead would
/// make a nearby MINIBROT's interior/late-escaping boundary pixels iterate to max_iter
/// un-accelerated (slow, and a capped stand-in gives a hard borderless minibrot). Surviving
/// references (partial: reached the cap without escaping) already run SA-or-BLA correctly. Gate on
/// the escape being well short of the budget so this only touches genuine short escapers.
/// ⚠Only for a formula with a series: since the power families' phase 4 the folds take a BLA tree
/// too, and none has a series (forcing one would walk z²'s for a Burning Ship reference).
fn sa_short_escaper(inp: &RecomputeInputs, len: u32, partial: bool) -> bool {
    inp.bla_dc_max.is_some()
        && inp.masses.is_none()
        && fractadyne_core::formula::caps(inp.formula).series_approximation
        && !partial
        && short_escaper_ask(len, inp.gpu_iter)
}

/// Assemble a `RecomputeResult` from an already-built (fresh or extended) orbit: derive the
/// truncated/`partial` flag + the extendable `orbit_tail`, then build the series-approximation skip
/// and the BLA tree. Shared by the fresh build and the reuse/extend path so both produce identical
/// downstream fields for a given orbit. `partial` (never escaped) marks a truncated reference — the
/// render caps iterations to it, and only such an orbit carries a tail worth extending.
#[allow(clippy::too_many_arguments)] // REFACTOR-PLAN Phase 2/4: fold into a reference-inputs struct
fn finish_reference(
    rp: [fractadyne_core::BigFloat; 2],
    o: Vec<[f32; 4]>,
    len: u32,
    tail: fractadyne_core::OrbitTail,
    orbit_prec: usize,
    orbit_iter: u32,
    do_sa: bool,
    inp: &RecomputeInputs,
    ref_ms: f64,
    sa_pre: Option<SaPre>,
    masses_v: Vec<[f32; 4]>,
) -> RecomputeResult {
    use fractadyne_core as fc;
    // A periodic orbit valid for this view is the WHOLE orbit: not partial, so pixels are not
    // clamped to its length — they wrap at its end, which the period makes exact.
    let period = tail.period.filter(|pp| pp.valid_for(log2_view_span(inp)));
    let partial = !tail.escaped && period.is_none();
    // ⚠The trace below used to print `orbit_tail.is_none() && !partial`, which has been
    // HARDCODED FALSE ever since the tail became unconditional (see `orbit_tail` below) — a dead
    // field that read as "this reference never escaped" for every reference in the log. It cost a
    // wrong root cause: `len=626 partial=false escaped=false` was read as a period-626 nucleus
    // when it is an orbit that ESCAPED at 626.
    let tail_escaped = tail.escaped;
    // SA is forced back on for a short escaper even in a BLA view — see `sa_short_escaper`.
    let short_escaper = sa_short_escaper(inp, len, !tail.escaped);
    // Keep the tail even for a COMPLETE (escaped) orbit: it can't be EXTENDED, but it can still be
    // REUSED as-is (same point + orbit) so a rebuild doesn't re-pick a fresh reference — which at
    // extreme depth renders a hair differently each time and makes the view "jump" on zoom.
    let orbit_tail = Some(tail);
    let orbit = std::sync::Arc::new(o);
    // Series approximation for the chosen reference (at the exact depth precision, not the headroom).
    // Forced on for a short escaper (see above) even though `do_sa` was cleared by BLA eligibility.
    // A skip walked beside the build (`sa_pre`, same point and inputs) stands when the bound rule
    // says the walk to this `len` would stop at the same index; its time is its own walk's.
    let t_sa = Instant::now();
    let shows = inp.blinken.0 != bl::NO_PANEL_ROLE;
    if shows && (do_sa || short_escaper) {
        bl::emit(inp.julia as usize, bl::Kind::Series, inp.blinken.0, inp.blinken.1, 0.0);
    }
    let mut sa_from = "";
    let mut pre_ms = None;
    // A periodic orbit repeats past its last sample, so the series may skip up to the period
    // itself (one more than a truncated orbit allows): the shader wraps a pixel seeded there
    // before its first step. Without it a nucleus view's skip came out one short (997 for period
    // 998) and every pixel past it differed from the full-length render.
    let sa_len = if period.is_some() { len + 1 } else { len };
    // The orbit's shape folds the series' prefix from the reference, which holds only while every
    // pixel stays within a BLA step's radius of it (coloring plan F3, `shape_series_cap`): its
    // series stops there.
    let (eps, power) = (
        crate::tunables::cost().bla_eps,
        fc::formula::power(inp.formula),
    );
    let sa_len = if (do_sa || short_escaper) && shape_of_lane_freq(inp.stripe_freq).is_some() {
        sa_len.min(
            fc::shape_series_cap(&orbit, sa_log2_max_dc(inp, &rp), eps, power).saturating_add(2),
        )
    } else {
        sa_len
    };
    // The radius the series is validated for travels with it (`RefCache::sa_log2_dc`).
    let (sa, sa_log2_dc) = if do_sa || short_escaper {
        match sa_pre.filter(|pre| pre.max_iter == orbit_iter && fc::series_skip_holds_for(&pre.skip, sa_len)) {
            Some(pre) => {
                sa_from = "overlap";
                pre_ms = Some(pre.ms);
                (pre.skip, pre.log2_dc)
            }
            None => {
                sa_from = "walk";
                let log2_max_dc = sa_log2_max_dc(inp, &rp);
                let skip = fc::series_skip(
                    &rp[0],
                    &rp[1],
                    log2_max_dc,
                    orbit_iter,
                    sa_len,
                    inp.formula,
                    inp.precision,
                );
                (skip, log2_max_dc)
            }
        }
    } else {
        (fc::SeriesSkip::NONE, f64::NEG_INFINITY)
    };
    let sa_shape_ok = fc::shape_series_holds(&orbit, sa.skip, sa_log2_dc, eps, power);
    let series_ms = pre_ms.unwrap_or_else(|| t_sa.elapsed().as_secs_f64() * 1000.0);
    if shows && (do_sa || short_escaper) {
        bl::emit(inp.julia as usize, bl::Kind::Series, inp.blinken.0, inp.blinken.1, series_ms.max(0.001) as f32);
    }
    // BLA tree (deep `z^d + c` only — `FormulaCaps::bla`; empty otherwise). Built with the same conservative dc_max the
    // live path uses so the main thread reuses it across pans.
    //
    // SKIP the BLA for a SHORT ESCAPED reference (deep EXTERIOR). At such a spot every candidate
    // orbit escapes early (e.g. ~3.3k iters at 1e261×) and most pixels escape in tens of iterations,
    // so the BLA saves almost nothing — but its linear skips accumulate df32 coefficient error at
    // this orbit geometry and shatter the view into "distorted overlapping tiles" (confirmed
    // headlessly: BLA on = blocks, BLA off = pristine, independent of eps / dc_max / max-skip-level).
    // A SURVIVING reference (`partial`: reached the iter cap without escaping — deep interior/
    // boundary) KEEPS its BLA: there it's both essential for speed and accurate. Gate on the escape
    // being well short of the budget so a rare long escaper (where the skip still pays for itself)
    // keeps its tree.
    let t_bla = Instant::now();
    // With masses, the 2×2 tree of their step (design/masses.md §16), never the fractal's own; none
    // with their momentum (§17: its state is four-dimensional, and its V samples go where a tree would).
    let (bla, bla_dc_max_log2) = match inp.bla_dc_max.filter(|_| masses_v.is_empty()) {
        Some(dc_max) => {
            let power = fc::formula::power(inp.formula);
            let aux = aux_agg_from_orbit(
                &orbit,
                inp.stripe_freq,
                inp.stripe_tail_alpha,
                inp.trap,
                inp.outline.clone(),
                power,
            );
            let eps = crate::tunables::cost().bla_eps;
            let tree = match inp.masses.as_ref() {
                Some(m) => fc::bla_tree_masses_gpu(&orbit, dc_max, eps, aux, inp.formula, m),
                None => fc::bla_tree_gpu(&orbit, dc_max, eps, aux, inp.formula),
            };
            (std::sync::Arc::new(tree), dc_max.log2())
        }
        _ => (std::sync::Arc::new(Vec::new()), f64::NEG_INFINITY),
    };
    let bla_ms = t_bla.elapsed().as_secs_f64() * 1000.0;
    // ⭐THE RENORMALIZED STEP (`fc::RenormStep`): near the minibrot a periodic reference is centered
    // on, a pixel takes a whole period (or its parent's) per step as u ↦ u² + c′. One pass over the
    // orbit in an extended-range accumulator; periodic orbits only, which bounds that pass.
    let t_rn = Instant::now();
    let rn = period
        .filter(|_| crate::tunables::cost().renorm == 1)
        .filter(|_| inp.formula == fc::formula::MANDELBROT && !inp.julia && inp.custom.is_none())
        .and_then(|_| fc::renorm_step(&orbit));
    // Its u-space BLA, under the same `dc_max` as the z-space tree (and only where there is one).
    let rn_bla = match (rn.as_ref(), inp.bla_dc_max) {
        (Some(step), Some(dc_max)) if crate::tunables::cost().renorm_bla == 1 => std::sync::Arc::new(
            fc::renorm_bla_gpu(&orbit, step, dc_max, crate::tunables::cost().bla_eps),
        ),
        _ => std::sync::Arc::new(Vec::new()),
    };
    let rn_ms = t_rn.elapsed().as_secs_f64() * 1000.0;
    // A Julia view's critical orbit, for the shader's rebase (`critical_orbit`); empty otherwise.
    let crit = if bla.is_empty() && rn_bla.is_empty() {
        critical_orbit(inp, orbit_iter, orbit_prec)
    } else {
        std::sync::Arc::new(Vec::new())
    };
    crate::diag::build_crumb_done(format!(
        "reference built [{}]: len={len} iter={orbit_iter} prec={orbit_prec}",
        inp.origin
    ));
    if shows {
        bl::emit(inp.julia as usize, bl::Kind::RefBuilt, inp.blinken.0, inp.blinken.1, 0.0);
    }
    if crate::diag::trace_on("ref") {
        // Timing is on the line now (design/diagnostics.md F14): the cold export reference
        // build dominates a deep render (~12 s of a ~15 s 2560×1440 me148 render, vs ~2.7 s
        // GPU), and this splits it into orbit / SA / BLA so the lever is visible. `ref_ms` is
        // the orbit build (fresh, or the reuse/extend time on that path).
        crate::diag::trace(
            "ref",
            format!(
                "[{}] len={len} iter={orbit_iter} prec={orbit_prec} partial={partial} \
                 escaped={}{}{} sa_skip={} bla_dc_max_log2={bla_dc_max_log2:.1} bla_nodes={} \
                 | orbit_ms={ref_ms:.0} sa_ms={series_ms:.0} bla_ms={bla_ms:.0} rn_ms={rn_ms:.0}",
                inp.origin,
                tail_escaped,
                period
                    .map(|pp| format!(" periodic={} (|Z|=2^{:.0}, |D|=2^{:.0})", pp.period, pp.log2_z, pp.log2_d))
                    .unwrap_or_default(),
                rn.map(|r| format!(
                    " renorm={} (R=2^{:.0}, |dc|<=2^{:.0}, |kappa|=2^{:.0}, u-bla nodes {})",
                    r.len, r.log2_r, r.log2_dc_max, r.log2_kappa, rn_bla.len() / fc::BLA_NODE_VEC4S,
                ))
                .unwrap_or_default(),
                sa.skip,
                bla.len(),
            ),
        );
    }
    RecomputeResult {
        orbit,
        orbit_len: len,
        crit,
        rp,
        sa,
        sa_log2_dc,
        sa_shape_ok,
        rn,
        rn_bla,
        bla,
        masses_v: std::sync::Arc::new(masses_v),
        bla_dc_max_log2,
        bla_stripe_freq: inp.stripe_freq,
        bla_stripe_tail: inp.stripe_tail_alpha,
        bla_trap: inp.trap,
        prec: orbit_prec,
        req_prec: inp.precision,
        iter: orbit_iter,
        ref_ms,
        series_ms,
        bla_ms,
        partial,
        coarse_stage: false,
        orbit_tail,
        spawn_orbit_id: inp.spawn_orbit_id,
        custom: reference_step_key(
            inp.custom.as_ref().map_or(0, |c| c.shader.picture),
            inp.masses.as_ref(),
        ),
        blinken: inp.blinken,
        // The reuse path sets this on the way out; every other caller of `finish_reference` built
        // the orbit from a fresh pick. `from_disk` likewise, by `recompute_worker`.
        reused: false,
        from_disk: false,
        spec_build: "",
        pick_centre_from_build: false,
        sa_from,
    }
}

/// Extend a cached reference (`inp.reuse`) to the current depth instead of rebuilding it from
/// scratch — the deep-dive win (the bignum orbit build dominates a deep frame). Returns `None`
/// (→ fresh build) when there's no reusable reference, it lacks the precision headroom for this
/// depth, or its point has drifted too far to remain a valid in-view reference. A COMPLETE (escaped)
/// orbit IS reusable — `extend_reference_orbit` returns it unchanged — which keeps the SAME reference
/// across rebuilds instead of re-picking a fresh one (at extreme depth, re-picking a different valid
/// reference every ~0.16 octave made the view "jump" on zoom, since the render isn't perfectly
/// invariant there). Perturbation is invariant to *which* valid in-view reference is used, so a
/// reused reference renders the same image as a fresh one — the drift gate keeps it valid.
fn try_reuse_reference(inp: &RecomputeInputs) -> Option<RecomputeResult> {
    use fractadyne_core as fc;
    let reuse = inp.reuse.as_ref()?;
    if reuse.prefix.is_empty() {
        return None;
    }
    // Re-verify the point is still a good in-view reference at a usable precision (defense in
    // depth; the caller already gated on `!out_of_view`, but this snapshot could in principle
    // lag). ⭐The same test the disk lookup selects by — see `reuse_drift`.
    reuse_drift(inp, &reuse.point, reuse.prec)?;
    // §5.8: an escaped orbit the ask runs too many times past is refused, so a fresh pick replaces it
    // (off unless REUSE_MAX_WRAPS is set). The disk lookup applies the same `reuse_fit`.
    let wraps = crate::tunables::cost().reuse_max_wraps;
    if !reuse_fit(inp.gpu_iter, reuse.prefix.len() as u32, reuse.tail.escaped, wraps) {
        crate::diag::log_line(
            "ref",
            &format!(
                "reuse REFUSED [{}]: escaped orbit len={} against ask={} ({:.1} wraps, REUSE_MAX_WRAPS {wraps}) - a fresh pick replaces it",
                inp.origin,
                reuse.prefix.len(),
                inp.gpu_iter,
                inp.gpu_iter as f64 / reuse.prefix.len().max(1) as f64
            ),
        );
        return None;
    }
    let t = Instant::now();
    let (cx0, cy0) = if inp.julia {
        (
            fc::BigFloat::from_f64(inp.julia_c.0, reuse.prec),
            fc::BigFloat::from_f64(inp.julia_c.1, reuse.prec),
        )
    } else {
        (reuse.point[0].clone(), reuse.point[1].clone())
    };
    // Same caps as the fresh build (see `orbit_len_cap`): don't extend a reused orbit past this
    // build's length cap (LIVE freeze safety) or the GPU buffer. `inp.gpu_iter` (the render
    // budget) still flows to `finish_reference` below unchanged — only the stored length is bounded.
    let target = inp.gpu_iter.min(inp.orbit_len_cap).min(orbit_len_cap());
    // A period found for another view may not be exact enough for this one (a deeper view has
    // smaller pixels): then it is not the whole orbit here, and the true orbit continues from the
    // tail — which is the state at that step, so the extension is the fresh build's.
    let mut reuse_tail = reuse.tail.clone();
    if reuse_tail.period.is_some_and(|pp| !pp.valid_for(log2_view_span(inp))) {
        reuse_tail.period = None;
    }
    let (o, len, tail) = fc::extend_reference_orbit(
        &reuse.prefix,
        &reuse_tail,
        &cx0,
        &cy0,
        inp.formula,
        target,
        reuse.prec,
    );
    // ⭐Which of the three caps actually bound this extension, and whether it moved at all. Added
    // chasing the e72 deadlock (TODO.md), where the reactive rebuild returns EXACTLY the length it
    // already has while the ask climbs — the trace above reports the ask and the result but not
    // the target between them, which is the number that identifies the culprit.
    if crate::diag::trace_on("ref") {
        crate::diag::trace(
            "ref",
            format!(
                "reuse-extend [{}]: prefix={} → len={} (target {target} = min(gpu_iter {}, \
                 orbit_len_cap {}, device {})){}",
                inp.origin,
                reuse.prefix.len(),
                len,
                inp.gpu_iter,
                inp.orbit_len_cap,
                orbit_len_cap(),
                if len <= reuse.prefix.len() as u32 { "  ⚠DID NOT GROW" } else { "" }
            ),
        );
    }
    let ref_ms = t.elapsed().as_secs_f64() * 1000.0;
    let mut res = finish_reference(
        reuse.point.clone(),
        o,
        len,
        tail,
        reuse.prec,
        inp.gpu_iter,
        inp.do_sa,
        inp,
        ref_ms,
        None,
        // A reused orbit is never the masses' (their references are built afresh, `center_reference`).
        Vec::new(),
    );
    res.reused = true;
    Some(res)
}

/// Off-thread cold-start build with a PROGRESSIVE fast path. Picks the reference once, then — when
/// `progressive` and the full build is deep enough to be slow — sends a COARSE truncated orbit first
/// (so a real, if partial, image appears in ~1-2 s and panning has a frame to track), followed by
/// the FULL orbit for final detail, both from the SAME reference point so the refine doesn't shift.
/// A non-progressive call (a drift/dive refresh, which already draws real content) just sends the
/// single full build. The receiver installs each stage and keeps the channel open until this returns.
fn recompute_worker_staged(
    inp: RecomputeInputs,
    tx: std::sync::mpsc::Sender<RecomputeResult>,
    progressive: bool,
) {
    // Coarse-first only helps when the full orbit would run far past this cap; the render's own
    // `gpu_iter` is already below it at shallow depth (until ~1e17×), so this naturally no-ops for
    // normal views → a single full build.
    const COARSE_ITER: u32 = 16384;
    if progressive && COARSE_ITER < inp.gpu_iter && inp.custom.is_none() && inp.masses.is_none() {
        // ⭐A cold start at a location the on-disk cache holds is not cold: the full orbit is
        // there, and a coarse preview would only put a capped frame on screen for the instant
        // it takes to load. Same lookup as `recompute_worker`, and for the same reason it comes
        // before the pick. This is also how a restored session gets its deep view back.
        let key = orbit_key_for(&inp);
        let mut inp = inp;
        if let Some(reuse) = orbit_cache_lookup(&inp, key) {
            inp.reuse = Some(reuse);
            if let Some(mut res) = try_reuse_reference(&inp) {
                res.from_disk = true;
                offer_to_orbit_cache(&res, key, inp.origin);
                let _ = tx.send(res);
                return;
            }
            inp.reuse = None;
        }
        let rp = pick_reference(&inp, None).0;
        // Coarse stage skips series approximation: its `series_skip` is a bignum coefficient pass
        // that costs seconds at extreme depth (≈ as much as the whole reference), and this stage
        // exists only to put a fast, BLA-accelerated, iteration-capped preview on screen so panning
        // has a frame to track. SA travels with the FULL stage.
        let mut coarse = build_reference_from_point(rp.clone(), COARSE_ITER, false, &inp);
        // Report the FULL iteration budget so `needs_quality` doesn't re-fire every frame during the
        // refine (the full stage is pipelined via the kept channel, not that signal).
        coarse.iter = inp.gpu_iter;
        if !coarse.partial {
            let _ = tx.send(coarse); // escaped within the cap → already the complete reference
            return;
        }
        // Past the completeness check, so the flag never marks a coarse build that is actually
        // the final answer — only the truncated preview the receiver may decline to show.
        coarse.coarse_stage = true;
        if tx.send(coarse).is_err() {
            // Receiver dropped (view/formula changed) → abandon the full stage. The coarse preview
            // itself (~16384 iters) was cheap; the win is skipping the full build below.
            refwaste_log(inp.origin, "COARSE-DROPPED-full-skipped", 0.0);
            return; // receiver dropped (view/formula changed) → abandon the full stage
        }
        let full = build_reference_from_point(rp, inp.gpu_iter, inp.do_sa, &inp);
        offer_to_orbit_cache(&full, key, inp.origin);
        let cost = full.ref_ms + full.series_ms + full.bla_ms;
        if tx.send(full).is_err() {
            // The full build finished, but by then nobody was listening: its whole cost was spent
            // on a reference that will never be displayed.
            refwaste_log(inp.origin, "DROPPED-full", cost);
            bl::emit(inp.julia as usize, bl::Kind::RefDropped, inp.blinken.0, inp.blinken.1, 0.0);
        }
    } else {
        let res = recompute_worker(inp);
        let cost = res.ref_ms + res.series_ms + res.bla_ms;
        if tx.send(res).is_err() {
            refwaste_log("shallow", "DROPPED", cost);
        }
    }
}

/// Reference-build waste accounting (see the `refwaste` trace category). One line per terminal
/// build outcome — `USED` / `SUPERSEDED` (installed vs discarded-stale) from the main thread,
/// `DROPPED` (receiver gone before the result could be sent) from the worker thread — each with the
/// build's CPU cost in ms, so a dive's log sums to useful-vs-wasted reference CPU. Pure diagnostics;
/// gated off unless `FRACTADYNE_TRACE=refwaste` (or `=1`).
fn refwaste_log(origin: &str, outcome: &str, cost_ms: f64) {
    if crate::diag::trace_on("refwaste") {
        crate::diag::trace("refwaste", format!("[{origin}] {outcome} cost={cost_ms:.0}ms"));
    }
}

/// The pre-switch probe's window (`PRE_SWITCH_PROBE`): the view at `l2` is below the floatexp
/// switch at `switch_l2` by no more than `oct` octaves.
pub(crate) fn pre_switch_window(l2: f64, switch_l2: f64, oct: f64) -> bool {
    l2.is_finite() && l2 < switch_l2 && switch_l2 - l2 <= oct
}

/// One frame interval of a view's observed zoom speed (`Perf::zoom_oct_s`, and the dual view's
/// Julia panel's `julia_zoom_oct_s`), octaves per second: an EMA of |Δlog2mag| per interval of
/// `dt_ms`, from `cur`. A step of two octaves or more in ONE interval is a jump (a load, a
/// click-zoom, Home, a harness teleport), not a glide speed: it resets the estimate.
pub(crate) fn zoom_rate_step(cur: f64, last_l2: f64, l2: f64, dt_ms: f64) -> f64 {
    let d = (l2 - last_l2).abs();
    if d >= 2.0 || dt_ms <= 0.0 {
        0.0
    } else {
        let inst = d / dt_ms * 1000.0;
        cur + (inst - cur) * 0.3
    }
}

/// The pre-switch probe's square side and iteration count: the occupancy knee's pixels (below it a
/// pass costs its iteration window, so a smaller probe would price floatexp up to knee/px too
/// dear and gain nothing), and as many iterations as `steps` buys there, at least 8 so the fixed
/// cost of a pass does not dominate, at most `max_iter`.
pub(crate) fn pre_switch_probe_shape(knee_px: u64, steps: u64, max_iter: u32) -> (u32, u32) {
    let side = (knee_px.max(1) as f64).sqrt().ceil().clamp(64.0, 1024.0) as u32;
    let px = u64::from(side) * u64::from(side);
    let iters = (steps / px).clamp(8, 256) as u32;
    (side, iters.min(max_iter.max(1)))
}

/// Whether a pre-switch probe's pass priced what it claims: the fraction of its `w × h` pixels still
/// running at its last iteration (`px` from `render_iter`, `r = -1` = reached `max_iter`; a
/// glitched pixel's -2 left the loop early), and whether that is nearly all of them. A pass whose
/// pixels left early ran fewer steps than it counts, so it would price floatexp CHEAP — the
/// direction that lost the device at this switch.
pub(crate) fn pre_switch_probe_representative(px: &[f32], w: u32, h: u32) -> (f64, bool) {
    let n = (w as usize) * (h as usize);
    if n == 0 || px.len() < n * 4 {
        return (f64::NAN, false);
    }
    let running = (0..n).filter(|i| (px[i * 4] + 1.0).abs() < 0.5).count();
    let frac = running as f64 / n as f64;
    (frac, frac >= 0.98)
}

/// The floatexp rate a pre-switch probe may record: its SLOWEST timed pass (`ms`, at least two,
/// `steps` each), and no faster than `df32` — this view's measured df32 rate — over `ratio_min`.
/// Measured on the RTX 3080 at 2^91, no-BLA floatexp ran ~11× slower per step than df32 (the
/// RX 6800 XT field loss: ~152×); a probe reading faster than df32/`ratio_min` is a misreading,
/// and it would size the switch's opening dispatch. `None` = no usable time.
pub(crate) fn pre_switch_probe_rate(steps: u64, ms: &[f64], df32: f64, ratio_min: f64) -> Option<f64> {
    if ms.len() < 2 || steps == 0 || !ms.iter().all(|&t| t > 0.0 && t.is_finite()) {
        return None;
    }
    let slowest = ms.iter().copied().fold(0.0, f64::max);
    let rate = steps as f64 / slowest;
    let cap = if df32 > 0.0 && df32.is_finite() { df32 / ratio_min.max(1.0) } else { return None };
    Some(rate.min(cap))
}

/// A timed probe pass's time: the GPU's own (no submission or queue wait in it) when the card gave
/// one, else the wall from its submission to its completion.
pub(crate) fn pre_switch_pass_ms([ts, wall]: [f64; 2]) -> f64 {
    if ts > 0.0 && ts.is_finite() { ts } else { wall }
}

/// A pre-switch floatexp probe running on its own thread (`FractadyneApp::pre_switch_probe`).
pub(crate) struct PreSwitchJob {
    /// The timed passes (`[GPU ms, wall ms]`) and the final pass's running fraction and verdict
    /// (`pre_switch_probe_representative`), or why there are none.
    rx: std::sync::mpsc::Receiver<Result<(Vec<[f64; 2]>, f64, bool), String>>,
    /// The view it measures (0, or a dual view's Julia panel 1), whose meter it opens.
    view: usize,
    l2: f64,
    side: u32,
    iters: u32,
    /// This view's df32 rate when the probe started (the cap, `pre_switch_probe_rate`).
    df32: f64,
    /// UI-thread time spent starting it, ms.
    setup_ms: f64,
    started: Instant,
}

#[cfg(test)]
#[path = "../tests/unit/render/pre_switch_tests.rs"]
mod pre_switch_tests;

/// Verdict on a coarse-preview probe frame: `(escaped_fraction, worth_showing)`.
///
/// `px` is `render_iter` output — `r < 0` = did not escape (interior OR capped; at the coarse
/// cap the two are indistinguishable and equally invisible). A frame where ~nothing escapes is a
/// single flat color, and a flat color must not replace the reprojected image the user still
/// has.
///
/// ⛔An unreadable probe fails CLOSED (W6, U45): not worth showing. It used to fail open, on the
/// grounds that the gate must never remove a good preview on a hiccup of its own — but what it
/// guards is the reprojected image the user already has, and the full reference lands through the
/// same channel whatever this says, so a refusal costs a preview while a wrong yes puts an
/// unverified frame on screen. Its bar is higher than the live presenters'
/// (`COARSE_PREVIEW_MIN_ESCAPED` against `CONTENT_MIN_ESCAPED`) on purpose: they ask whether a
/// texture is a picture at all, this asks whether a 56×56 probe beats the picture already shown.
pub(crate) fn coarse_preview_has_content(px: &[f32], w: u32, h: u32) -> (f64, bool) {
    let n = (w as usize) * (h as usize);
    if n == 0 || px.len() < n * 4 {
        return (f64::NAN, false);
    }
    let escaped = (0..n).filter(|i| px[i * 4] >= 0.0).count();
    let frac = escaped as f64 / n as f64;
    (frac, frac >= crate::COARSE_PREVIEW_MIN_ESCAPED)
}

/// The iteration settings a reference build is priced with.
///
/// ⭐Explicit, and required at every call site, because it must be the budget of the frame the
/// reference is FOR — which is not always the app's current one. The tour pipeline prefetches
/// frame N+1's reference while `render_cfg` still holds frame N's per-keyframe count, and
/// per-keyframe `max_iter` interpolates geometrically, so reading `self` there priced the
/// prefetch for the wrong frame and `precomputed_matches` then rejected it — measured at **30
/// prefetched, 25 rebuilt on the main thread anyway**. Passing it in makes that mistake visible at
/// the call site instead of silent.
#[derive(Clone, Copy)]
pub(crate) struct IterBudget {
    pub(crate) max_iter: u32,
    pub(crate) auto_iter: bool,
}

impl IterBudget {
    /// The app's current settings — correct whenever the reference is for the view on screen.
    pub(crate) fn current(app: &FractadyneApp) -> Self {
        Self { max_iter: app.render_cfg.max_iter, auto_iter: app.render_cfg.auto_iter }
    }
}

/// Where an export request's reference comes from. Existing callers use `Fresh`/`Precomputed`
/// exactly as before; `Live` exists for the autopilot's steering probe, which needs a *picture*
/// rather than an export.
enum RefSource {
    /// Build one now, synchronously. The export default: correct at any depth, and slow — at
    /// extreme depth `pick_reference` alone is ~7 s of a ~15 s render.
    Fresh,
    /// A reference computed off-thread for this exact frame; see [`precomputed_matches`]. Falls
    /// back to `Fresh` when it does not match.
    Precomputed(Box<RecomputeResult>),
    /// ⭐Borrow the LIVE view's already-resident reference: **no bignum at all**. Only valid for a
    /// request at the live viewport, and it renders what the live view would render — including
    /// the live path's truncation clamp. Falls back to `Fresh` when the cache cannot serve it.
    Live,
    /// Use this reference UNCONDITIONALLY — no `precomputed_matches`, and above all **no `Fresh`
    /// fallback**, which is a synchronous full-depth bignum build on the calling thread. Only for
    /// the coarse-preview probe, which is sound with ANY reference for this view because it then
    /// clamps its own `max_iter` to the reference's orbit length — no pixel can outrun the orbit.
    /// The exact-match check cannot serve that caller: a LIVE spawn stamps its own headroomed ask
    /// (measured 208,192 against the export derivation's 200,000), so equality never holds.
    ProbeOnly(Box<RecomputeResult>),
}

/// The reference-dependent fields of an `ExportRequest`, assembled from a `RecomputeResult`.
/// Shared by the synchronous export path and the pipelined (precomputed) tour path so both derive
/// these fields identically.
struct RefFields {
    ref_offset: RefOffset,
    orbit: std::sync::Arc<Vec<[f32; 4]>>,
    orbit_len: u32,
    crit: std::sync::Arc<Vec<[f32; 4]>>,
    sa: fractadyne_core::SeriesSkip,
    rn: Option<fractadyne_core::RenormStep>,
    rn_bla: std::sync::Arc<Vec<[f32; 4]>>,
    bla: std::sync::Arc<Vec<[f32; 4]>>,
    bla_on: u32,
    /// The masses' momentum's V samples (`RecomputeResult::masses_v`); empty without momentum.
    masses_v: std::sync::Arc<Vec<[f32; 4]>>,
}

impl Default for RefFields {
    fn default() -> Self {
        Self {
            ref_offset: RefOffset::ZERO,
            orbit: std::sync::Arc::new(Vec::new()),
            orbit_len: 0,
            crit: std::sync::Arc::new(Vec::new()),
            sa: fractadyne_core::SeriesSkip::NONE,
            rn: None,
            rn_bla: std::sync::Arc::new(Vec::new()),
            bla: std::sync::Arc::new(Vec::new()),
            bla_on: 0,
            masses_v: std::sync::Arc::new(Vec::new()),
        }
    }
}

/// THE RENORMALIZED STEP's uniform (off for `None`). Each pixel checks its own `|δc|` against the
/// model in the shader, so a panned or zoomed view can keep the step its reference chose.
fn renorm_uniform(step: Option<&fractadyne_core::RenormStep>) -> fractadyne_gpu::Renorm {
    step.map(fractadyne_gpu::Renorm::from_step).unwrap_or_default()
}

/// Turn a completed reference recompute into the GPU request's reference fields: the δ-offset of the
/// view center from the reference, the orbit, the series-approximation skip, and the BLA table.
fn assemble_ref_fields(vp: &Viewport, precision: usize, delta_exp: i32, res: RecomputeResult) -> RefFields {
    let dx = fractadyne_core::ref_offset_mantissa(&vp.center_x, &res.rp[0], delta_exp, precision);
    let dy = fractadyne_core::ref_offset_mantissa(&vp.center_y, &res.rp[1], delta_exp, precision);
    let bla_on = if res.bla.is_empty() { 0 } else { 1 };
    RefFields {
        ref_offset: RefOffset::from_df32(dx, dy),
        orbit: res.orbit,
        orbit_len: res.orbit_len,
        crit: res.crit,
        sa: res.sa,
        rn: res.rn,
        rn_bla: res.rn_bla,
        bla: res.bla,
        bla_on,
        masses_v: res.masses_v,
    }
}

impl FractadyneApp {
    /// What the USER set that decides the palette-range map (not the measured window, which the
    /// map follows on its own): a held frame's frozen map gives way the moment this changes (W6, U43).
    pub(crate) fn norm_user_sig(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let c = &self.coloring;
        c.cycle.to_bits().hash(&mut h);
        c.iter_div.hash(&mut h);
        c.offset.to_bits().hash(&mut h);
        self.shown_method().gpu_id().hash(&mut h);
        c.transfer.hash(&mut h);
        c.equalize.to_bits().hash(&mut h);
        c.normalize_live.hash(&mut h);
        c.normalize_fit.hash(&mut h);
        self.color_cycle().to_bits().hash(&mut h);
        h.finish()
    }
}

/// The orbit trap's two histograms of the frame `req` draws (the whole frame's, then the
/// inside's: `CTR_TRAP_HIST`, `CTR_TRAP_HIST_IN`), from a render of it at its own size without
/// supersampling ([`FractadyneApp::fit_trap_to_frame`]'s pre-pass). ⚠Never inlined: the render's
/// counters are inline in its result, some 23 KB, which would otherwise sit on the tour loop's
/// stack for the whole frame (a self-test that rendered a tour inside the self-test's own deep
/// stack overflowed the main thread's, 2026-11-26).
#[inline(never)]
pub(crate) fn trap_histograms(
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
    req: &fractadyne_gpu::ExportRequest,
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<(Vec<u32>, Vec<u32>)> {
    use fractadyne_gpu::{CTR_TRAP_HIST, CTR_TRAP_HIST_IN, TRAP_HIST_BUCKETS};
    let mut pre = Box::new(req.clone());
    pre.width = req.width.max(16);
    pre.height = req.height.max(16);
    pre.ss = 1;
    // Unlit: the histograms need no light, and a lit export's tiles iterate an apron that
    // their neighbors iterate too, whose values the counters would then hold twice.
    pre.light = 0;
    let progress = std::sync::atomic::AtomicU32::new(0);
    let r = fractadyne_gpu::render_export(device, queue, &pre, &progress, cancel).ok()?;
    let hist = |at: usize| -> Vec<u32> { r.counters[at..at + TRAP_HIST_BUCKETS].iter().map(|&n| n.min(u64::from(u32::MAX)) as u32).collect() };
    Some((hist(CTR_TRAP_HIST), hist(CTR_TRAP_HIST_IN)))
}

/// What [`FractadyneApp::fit_trap_to_frame`] measured on a frame: the trap's palette window over
/// the whole frame and over the inside, and how many values it took them from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TrapFrameFit {
    pub window: Option<(f32, f32)>,
    pub inside: Option<(f32, f32)>,
    pub samples: u64,
}

/// A resolved palette-range mapping: the affine `cycle`/`offset` the shader applies, plus which
/// transform to apply first (`mode` 0 = linear, 1 = log about `lo`, the other curves of C2), and the
/// histogram equalization mixed in after it (`eq`, coloring plan C6). A map with an `eq` measures
/// from `lo` in every mode, a linear one too, its offset the user's alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NormMap {
    pub(crate) cycle: f32,
    pub(crate) offset: f32,
    pub(crate) mode: u32,
    pub(crate) lo: f32,
    pub(crate) eq: Option<fractadyne_gpu::Equalize>,
}

impl NormMap {
    /// The palette coordinate of escape value `v` under this map, before the wrap: the color pass's
    /// `coord_under` for the Smooth count, the CPU twin every frame-to-frame judgment of a map
    /// evaluates it with (the carried phase, the dissolve's jump test). A curve map (coloring plan
    /// C2) takes `v` to T(max(v − lo, 0)) (`Transfer::apply`, the shader's `transfer_of`); a linear
    /// one leaves it as it is.
    pub(crate) fn coord(&self, v: f64) -> f64 {
        let curve = fractadyne_core::coloring::Transfer::from_gpu_id(self.mode).filter(|_| self.mode != 0);
        if let Some(e) = self.eq.filter(|e| e.share > 0.0 && e.sweeps > 0.0) {
            // An equalized map (C6, the shader's `map_value`): from its floor, the remap mixed in.
            let d = v - self.lo as f64;
            let x = curve.map_or(d, |t| t.apply(d)) * self.cycle as f64;
            return fractadyne_core::coloring::equalized(x, e.share as f64, e.sweeps as f64, &e.knots) + self.offset as f64;
        }
        let x = match curve {
            Some(t) => t.apply(v - self.lo as f64),
            None => v,
        };
        x * self.cycle as f64 + self.offset as f64
    }

    /// This map one iteration on: a value `v` colors as `v + 1` does under `self` (coloring plan
    /// C11). The Julia count at z = c is the Mandelbrot count at c minus 1, exactly: measured in the
    /// app (`--render-iter`), 16.902029 against 15.902029 at c = -0.75+0.2i and 24.1249 against
    /// 23.1249 at -0.1+0.9i. Linear (`v·cycle + offset`): the offset gains one cycle. A curve, log
    /// or any other (`T(max(v − lo, 0))·cycle + offset`): the floor drops by one.
    pub(crate) fn one_iteration_on(self) -> NormMap {
        // ⚠Every curve measures from its floor (C2), not only log: a square-root map shifted by a
        // cycle colored z = c 0.15 of a cycle off the set's c (2026-11-23).
        if self.mode != 0 || self.eq.is_some() {
            NormMap { lo: self.lo - 1.0, ..self }
        } else {
            NormMap { offset: self.offset + self.cycle, ..self }
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/render/norm_map_tests.rs"]
mod norm_map_tests;

// ================================================================================================
// impl FractadyneApp - live palette auto-normalization
// ================================================================================================

impl FractadyneApp {

    /// The live auto-normalized `(cycle, offset)` for view `vi`, when active: "Normalize deep
    /// colors" on, Smooth method, and a live-measured escaped smooth-iter range wider than the
    /// threshold. Maps the range to `0.5 + cycle·6` palette sweeps (the `--normalize` export
    /// formula) with the user's offset as a phase shift. `None` = classic coloring. Also consulted
    /// when building EXPORT requests so a GUI export matches the screen (WYSIWYG); headless CLI
    /// runs never render live frames, so `norm_range` stays `None` there and CLI/corpus renders
    /// keep their explicit `--normalize`-only semantics.
    /// The share of view `vi`'s sampled pixel pairs whose palette step passes Nyquist at the cycle
    /// the classic mapping is using right now — the statistic the normalization guard decides on,
    /// and the one its trace prints. `None` until a step histogram has arrived for the view.
    ///
    /// ⛔⭐⭐**Three statistics have been wrong here, and each looked right from its own side:**
    /// 1. An absolute escape SPAN (`NORM_RANGE_MIN`): shallow views span a hundred sweeps and look
    ///    perfect; deep dense fields alias on a far narrower span. Aliasing is LOCAL.
    /// 2. `mean step × SLIDER`: the slider is not what the shader multiplies by — it feeds
    ///    `color_cycle()` = `0.004 + slider·0.06` — so at the default slider of 0 the product was
    ///    identically zero and the guard could never engage, anywhere.
    /// 3. `mean step × color_cycle()`: the right units, and still wrong, because a MEAN is diluted by
    ///    any smooth region sharing the frame. A 1.08e66 Julia panel — half cream exterior, half dense
    ///    body — scored 0.494 against a 0.5 limit and was declined while visibly speckling
    ///    (2026-09-19). The old slider mis-scale (~15×) had been silently compensating for this.
    ///
    /// ⭐The fraction does not dilute: a body that aliases is counted as aliasing, whatever else is on
    /// screen. And because it is read from the stored DISTRIBUTION against the current cycle, moving
    /// the cycle slider re-decides immediately, without a new render.
    pub(crate) fn norm_alias_fraction(&self, vi: usize) -> Option<f32> {
        self.perf.norm_hist[vi.min(1)]
            .map(|h| alias_fraction(&h, self.color_cycle(), ALIAS_PHASE_LIMIT))
    }

    pub(crate) fn live_norm_cycle_offset(&self, vi: usize) -> Option<NormMap> {
        self.live_norm_window(vi).map(|(mn, mx)| self.norm_map_view(vi, mn, mx))
    }

    /// Whether the dual view's Julia pane is colored with the set's palette map, one iteration on
    /// (coloring plan C11): asked for, the dual view on, and the view colored by `method` the
    /// escape count. Only Smooth's value is the orbit's count; a stripe, a trap, a distance or an
    /// angle is each plane's own, and the two planes' differ.
    pub(crate) fn julia_linked_for(&self, method: crate::ColorMethod) -> bool {
        self.coloring.julia_linked && self.dual && method == crate::ColorMethod::Smooth
    }

    /// [`Self::julia_linked_for`] the method on screen (a method sheet preview included).
    pub(crate) fn julia_linked(&self) -> bool {
        self.julia_linked_for(self.shown_method())
    }

    /// The palette map an export colors with, `julia` its pane (WYSIWYG): the live view's
    /// normalized map while one is active (a headless run has no live range, so the classic map;
    /// `--normalize` keeps its own two-pass path), and a linked Julia pane the set's, one iteration
    /// on (C11). A tour's dual frames come here too.
    pub(crate) fn export_map(&self, julia: bool) -> NormMap {
        let own = |vi: usize| {
            self.live_norm_cycle_offset(vi).unwrap_or(NormMap {
                cycle: self.color_cycle_for(self.coloring.color_method),
                offset: self.coloring.offset,
                mode: 0,
                lo: 0.0,
                eq: None,
            })
        };
        let vi = (self.dual && julia) as usize;
        if vi == 1 && self.julia_linked_for(self.coloring.color_method) {
            own(0).one_iteration_on()
        } else {
            own(vi)
        }
    }

    /// Whether method `m` colors by the frame's own values through its own fit: the orbit's shape
    /// always (coloring plan F3), the orbit trap with "Always fit range" ([`fits_own_values`]).
    pub(crate) fn own_fit_on(&self, m: crate::ColorMethod) -> bool {
        m == crate::ColorMethod::OrbitShape
            || (m == crate::ColorMethod::OrbitTrap && self.coloring.normalize_fit)
    }

    /// Whether an offline frame fits the orbit trap's palettes to its own values, as the live view
    /// fits them to the screen's ([`Self::fit_trap_to_frame`]): the trap method with "Always fit
    /// range", the orbit's shape (always fitted, F3), or the inside colored by the trap with its fit
    /// (C4).
    pub(crate) fn trap_fit_wanted(&self) -> bool {
        let method = self.coloring.color_method;
        self.own_fit_on(method) || self.inside_fits(self.interior_shading_for(method))
    }

    /// Fit `req`'s orbit trap palettes to the frame it draws, as the live view fits them to the
    /// screen (user, 2026-11-26: a tour of a view with "Always fit range" and the inside's fit came
    /// out pale, its palettes at the fixed rate, where the screen spread them over the values in
    /// view). The frame is drawn once more at its own size without supersampling, for the trap's
    /// values on the shader's 4x4 grid (`CTR_TRAP_HIST`, and `CTR_TRAP_HIST_IN` for the inside):
    /// the windows the live view would read from them (`trap_window` at its quantiles, and
    /// Equalize colors' distribution) go where the live view keeps its own, for the time it takes
    /// to rebuild the request's colors through the same code an export uses (`export_map`,
    /// `interior_shade_for`), and are put back. ⭐A frame's colors are its own: no smoothing
    /// across frames, so a frame depends on its view and coloring alone, and a turning phase gives
    /// back the first frame after a whole turn (one turn rendered loops seamlessly). ⚠Its own size,
    /// not half: the window's top is the 99.5th percentile, out in the few closest approaches, and
    /// half the size read it 3.6% of the window low against the live view's (18.98 for 19.49, the
    /// user's scene at 975x735, 2026-11-26), its own size 1.2% (19.31), from as many values as the
    /// screen's; and a denser count steadies a tour's windows from frame to frame. The pre-pass
    /// costs about a quarter of a frame supersampled 2x2. `None` when it could not be drawn or
    /// measured; the request is then left at the fixed rate. A dual frame's panes each to its own
    /// values (`req.julia` says which pane's readings it stands in for), as the live view fits
    /// each pane's; the normalized path colors as before.
    pub(crate) fn fit_trap_to_frame(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        req: &mut fractadyne_gpu::ExportRequest,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Option<TrapFrameFit> {
        let (all, inside) = trap_histograms(device, queue, req, cancel)?;
        let fit = TrapFrameFit {
            window: fractadyne_gpu::trap_window(&all, fractadyne_gpu::TRAP_WINDOW_QUANTILES),
            inside: fractadyne_gpu::trap_window(&inside, fractadyne_gpu::INSIDE_WINDOW_QUANTILES),
            samples: all.iter().map(|&n| u64::from(n)).sum(),
        };
        let eq = fractadyne_gpu::trap_quantiles(&all).map(Box::new);
        let vi = (self.dual && req.julia != 0) as usize;
        let saved = (
            self.perf.trap_pal[vi],
            self.perf.trap_shown[vi],
            self.perf.trap_eq_shown[vi].take(),
            self.perf.inside_pal[vi],
            self.perf.inside_shown[vi],
        );
        (self.perf.trap_pal[vi], self.perf.trap_shown[vi], self.perf.trap_eq_shown[vi]) = (fit.window, fit.window, eq);
        (self.perf.inside_pal[vi], self.perf.inside_shown[vi]) = (fit.inside, fit.inside);
        let m = self.export_map(req.julia != 0);
        (req.cycle, req.offset, req.norm_mode, req.norm_lo, req.equalize) = (m.cycle, m.offset, m.mode, m.lo, m.eq);
        req.interior = self.interior_shade_for(self.coloring.color_method, vi);
        (
            self.perf.trap_pal[vi],
            self.perf.trap_shown[vi],
            self.perf.trap_eq_shown[vi],
            self.perf.inside_pal[vi],
            self.perf.inside_shown[vi],
        ) = saved;
        Some(fit)
    }

    /// The escape window the live color map is built from ([`Self::live_norm_cycle_offset`]), or
    /// `None` for the classic coloring.
    pub(crate) fn live_norm_window(&self, vi: usize) -> Option<(f32, f32)> {
        // ⭐THE ORBIT TRAP fits its OWN values: "Always fit range" spreads the palette over the trap
        // values on screen (`trap_window_drain`); the aliasing guard below is Smooth's and stays
        // out of it. Off, the trap keeps its fixed scaling. The orbit's shape shares the histogram
        // and is always fitted (F3).
        if fits_own_values(self.shown_method()) {
            return if self.own_fit_on(self.shown_method()) {
                self.perf.trap_shown[vi.min(1)].or(self.perf.trap_pal[vi.min(1)])
            } else {
                None
            };
        }
        // ⭐⭐**THE PREDICATE IS AN ALIASING TEST, NOT A SPAN TEST.** It used to be
        // `mx - mn > NORM_RANGE_MIN` with `NORM_RANGE_MIN = 20_000` — an ABSOLUTE escape span,
        // which cannot decide this. Aliasing is LOCAL: what matters is how far the palette moves
        // between NEIGHBORING pixels, `mean|Δ smooth-iter| × cycle`. A shallow view spans a
        // hundred palette sweeps and still looks perfect, because neighbors differ by ≪1
        // iteration; a deep dense field turns to speckle on a far narrower span.
        //
        // ⛔The span test got a real user's 9.83e27 view wrong in exactly that way: measured span
        // 18,661 — just under the constant — so "Normalize deep colors" silently did nothing while
        // the exterior aliased into confetti. And the same constant, approached from the other
        // side, is what makes a shallow high-iteration view go FLAT GRAY (filed below): there the
        // span clears 20,000 on a handful of outlier pixels while the visible field needs no
        // normalization at all.
        //
        // ⭐The SHOWN window, not the fed one: the feed moves in steps (one per reading) and the
        // shown window glides between them (`norm_glide_step`). Before the first reading has
        // glided anywhere there is nothing shown yet, so fall back to the fed value — otherwise
        // the very first settled frame would paint unnormalized and then correct itself.
        let window = self.perf.norm_shown[vi.min(1)].or(self.perf.norm_pal[vi.min(1)]);
        match (window, self.perf.norm_grad[vi.min(1)]) {
            (Some((mn, mx)), Some(_))
                if (self.coloring.normalize_live || self.coloring.normalize_fit)
                    && self.shown_method() == crate::ColorMethod::Smooth
                    // A degenerate range would divide by ~0 below; the step histogram decides the rest.
                    && mx - mn > 1.0
                    // ⭐**Two questions, two controls.** "Always fit range" asks for the remap
                    // outright and skips the aliasing test entirely; `normalize_live` is the guard
                    // that decides for itself. Both still need a MEASURED range — neither invents one.
                    && (self.coloring.normalize_fit
                        || self
                            .norm_alias_fraction(vi)
                            .is_some_and(|f| f > crate::tunables::ALIAS_FRACTION_LIMIT)) =>
            {
                // ⭐⭐**A HEAVY-TAILED RANGE TAKES THE LOG MAPPING EVEN IF THE USER DID NOT ASK
                // FOR IT.** Normalizing LINEARLY is right when the escaped values sit in a narrow
                // high band — the deep field this feature was built for (measured at 9.8e27×:
                // `[45075, 63736]`, a ratio of 1.4). It is badly wrong when the range is skewed:
                // escape counts near the boundary are heavy-tailed, so a shallow view with a large
                // iteration budget spans something like `[1, 7925]`. Two palette sweeps across THAT
                // put the whole visible exterior — which escapes in 1..30 — inside the first 0.4%
                // of the palette, i.e. one flat color, with only the boundary filaments lit.
                //
                // ⛔Reported 2026-08-25 as "coloring that looks like cities at night" at 19.88×
                // with 350,000 iterations, and it is the same defect as the older
                // flat-gray-at-shallow-zoom report. ⚠I had closed that item the day before on the
                // argument that the aliasing predicate would refuse to engage at shallow depth.
                // That was WRONG: the predicate engages correctly here (`phase/px 1.325`) because
                // the field genuinely aliases — the bug was never in WHETHER to normalize, it was
                // in WHICH mapping to use once you do.
                //
                // The log form is already implemented for the `log_palette` checkbox; a skewed
                // range simply routes to it. ⭐Ratio, not span: `[45075, 63736]` is wide in
                // absolute terms and must stay LINEAR, while `[1, 7925]` is narrower in absolute
                // terms and must not. (`norm_map_for` makes that choice.)
                Some((mn, mx))
            }
            _ => None,
        }
    }

    /// Feed view `vb`'s orbit-trap window from the GPU's latest reading (`Perf::trap_sink`), and
    /// glide the shown one toward it. Every frame, so the glide is one frame's step however sparse
    /// the readings; cleared when the method is not the orbit trap, so a later return starts from
    /// the picture then on screen rather than from a window measured somewhere else. `at_rest`:
    /// nothing is moving the view, so a window already taken for this same view is held
    /// ([`trap_window_feed`]).
    pub(crate) fn trap_window_drain(&mut self, vb: usize, at_rest: bool) {
        use std::sync::atomic::Ordering::SeqCst;
        let r = self.perf.trap_sink[vb].swap(u64::MAX, SeqCst);
        if !fits_own_values(self.shown_method()) {
            self.perf.trap_pal[vb] = None;
            self.perf.trap_shown[vb] = None;
            self.perf.trap_sig[vb] = 0;
            self.perf.trap_eq_fed[vb] = None;
            self.perf.trap_eq_shown[vb] = None;
            return;
        }
        if r != u64::MAX {
            let (lo, hi) = (f32::from_bits((r >> 32) as u32), f32::from_bits(r as u32));
            // The distribution published with this window, just before it (coloring plan C6c).
            let dist = self.perf.trap_dist_sink[vb].lock().ok().and_then(|mut g| g.take());
            if lo.is_finite() && hi.is_finite() && hi > lo {
                let before = self.perf.trap_pal[vb];
                let sig = self.perf.norm_sig[vb];
                let held = at_rest && self.perf.trap_sig[vb] == sig;
                let fed = trap_window_feed(before, (lo, hi), held);
                self.perf.trap_pal[vb] = Some(fed);
                self.perf.trap_sig[vb] = sig;
                // Equalize colors' distribution, under the window's decision (C6c).
                self.perf.trap_eq_fed[vb] = trap_dist_feed(self.perf.trap_eq_fed[vb].take(), dist, Some(fed) != before);
                if crate::diag::trace_on("accum") {
                    crate::diag::trace(
                        "accum",
                        format!(
                            "trap reading v={vb} f={}: [{lo:.4},{hi:.4}] window {before:?} → {:?}{}",
                            self.perf.frame_idx,
                            self.perf.trap_pal[vb],
                            if held { " (held: at rest on this view)" } else { "" }
                        ),
                    );
                }
            }
        }
        // The distribution jumps with the window when the window takes another picture outright.
        let snap = matches!((self.perf.trap_shown[vb], self.perf.trap_pal[vb]), (Some(s), Some(t)) if norm_glide_is_reacquire(s, t));
        self.perf.trap_shown[vb] =
            self.perf.trap_pal[vb].map(|target| norm_glide_step(self.perf.trap_shown[vb], target, false, self.norm_pace(vb)));
        self.perf.trap_eq_shown[vb] =
            eq_glide(self.perf.trap_eq_shown[vb].take(), self.perf.trap_eq_fed[vb].as_deref(), snap, (self.perf.last_dt_ms / 1000.0) as f32);
    }

    /// Feed view `vb`'s INSIDE window (C4) from the GPU's latest reading (`Perf::inside_sink`) and
    /// glide the shown one toward it: [`Self::trap_window_drain`]'s rules (held at rest on the view
    /// it was taken for, unless [`TRAP_WINDOW_BREAK`] moves it).
    ///
    /// ⚠**Fed whenever the trap colors the inside, the fit on or not**, as the trap's own window is
    /// fed whenever the trap is shown: a settled view runs no new pass when the fit is ticked, so a
    /// window taken only while it was on never came (`--uitest` inside-fit, 2026-11-13: "window
    /// None"). It colors the frame, and restarts the average, only with the fit on
    /// (`inside_windows`). Cleared when neither the trap nor the orbit's shape (§15, always fitted)
    /// colors the inside.
    pub(crate) fn inside_window_drain(&mut self, vb: usize, at_rest: bool) {
        use std::sync::atomic::Ordering::SeqCst;
        let r = self.perf.inside_sink[vb].swap(u64::MAX, SeqCst);
        let m = self.shown_method();
        let inside = self.coloring.interior_of(m);
        // What the inside's histogram holds (the shader's `trap_hist_commit`): the trap's values
        // where the inside reads the trap, else under Orbit shape the shape's (§15), whatever colors
        // the inside now. ⚠Fed for the shape under a solid inside too: choosing the shape inside
        // then only recolors, no pass runs, and a window fed only once it colored the inside never
        // came (`--uitest` inside-shape, 2026-12-19: "window None").
        let shape = !self.coloring.inside_reads_trap(m) && m == crate::ColorMethod::OrbitShape;
        if inside != crate::InteriorMode::Trap && !shape {
            self.perf.inside_pal[vb] = None;
            self.perf.inside_shown[vb] = None;
            self.perf.inside_sig[vb] = 0;
            return;
        }
        if r != u64::MAX {
            let (lo, hi) = (f32::from_bits((r >> 32) as u32), f32::from_bits(r as u32));
            if lo.is_finite() && hi.is_finite() && hi > lo {
                let before = self.perf.inside_pal[vb];
                // ⭐⭐**DECIDED ONCE AT REST: no reading moves it there**, not even past the trap's
                // 25% break. The inside is a small, heavy-tailed population, and its 99th percentile
                // moves with the supersampling's jitter: at 1e30x with 1,500 iterations (2026-11-13)
                // the top read 8.24 and 9.36 by turns (a third of the window), every reading broke
                // the hold, each restarted the average, whose first samples gave the same two readings
                // again: no convergence in 119 s (`--shot`), against 3 s without the fit. The trap
                // fit's own lesson (2026-11-07): decide once at rest rather than size a hold for the
                // wobble. "The same view" is the escape signature AND the trap's shape, which it does
                // not hash and which changes every value (for the orbit's shape, its kind and tail).
                let key = {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    if shape {
                        let c = &self.coloring;
                        (self.perf.norm_sig[vb], c.orbit_shape, c.shape_tail, c.shape_tail_len).hash(&mut h);
                    } else {
                        (self.perf.norm_sig[vb], self.coloring.trap().key_bits()).hash(&mut h);
                    }
                    h.finish()
                };
                let decided = at_rest && before.is_some() && self.perf.inside_sig[vb] == key;
                if !decided {
                    self.perf.inside_pal[vb] = Some(trap_window_feed(before, (lo, hi), false));
                    self.perf.inside_sig[vb] = key;
                }
                let held = decided;
                if crate::diag::trace_on("accum") {
                    crate::diag::trace(
                        "accum",
                        format!(
                            "inside reading v={vb} f={}: [{lo:.4},{hi:.4}] window {before:?} → {:?}{}",
                            self.perf.frame_idx,
                            self.perf.inside_pal[vb],
                            if held { " (held: at rest on this view)" } else { "" }
                        ),
                    );
                }
            }
        }
        self.perf.inside_shown[vb] =
            self.perf.inside_pal[vb].map(|target| norm_glide_step(self.perf.inside_shown[vb], target, false, self.norm_pace(vb)));
    }

    /// How the palette windows of view `vb` may move this frame (`norm_glide_step`): the frame's
    /// time step, the user's coloring, and whether a cut may be taken (no dissolve under way).
    pub(crate) fn norm_pace(&self, vb: usize) -> NormPace {
        NormPace {
            dt_s: (self.perf.last_dt_ms / 1000.0) as f32,
            shape: NormShape { sweeps: 0.5 + self.coloring.cycle * 6.0, transfer: self.coloring.transfer },
            can_cut: self.perf.palette_fade[vb.min(1)].weight() == 0.0,
        }
    }

    /// The normalized color map for an escape range `[mn, mx]` under the user's coloring (the
    /// mapping half of [`Self::live_norm_cycle_offset`], whose predicate decides whether to map at
    /// all): log for a heavy-tailed range or when asked, linear otherwise.
    pub(crate) fn norm_map_for(&self, mn: f32, mx: f32) -> NormMap {
        match norm_map_transfer(mn, mx, self.coloring.transfer) {
            fractadyne_core::coloring::Transfer::Linear => self.norm_map_linear(mn, mx),
            t => self.norm_map_curve(mn, mx, t),
        }
    }

    /// (The LOG mapping, the only curve before C2, is [`Self::norm_map_curve`] with `Transfer::Log`:
    /// the shader compresses to log(v − mn + 1), so the range spans log(mx − mn + 1). The shader
    /// subtracts `mn` itself, so the offset is the user's phase alone — no `−mn·cycle` term as in
    /// the linear case.)
    /// [`Self::norm_map_for`]'s mapping of `[mn, mx]` through the curve `t` (coloring plan C2): the
    /// shader takes v to T(v − mn), so the range spans T(mx − mn) and the window holds the same
    /// sweeps under every curve. Log's span is computed as it always was, bit for bit.
    pub(crate) fn norm_map_curve(&self, mn: f32, mx: f32, t: fractadyne_core::coloring::Transfer) -> NormMap {
        let sweeps = 0.5 + self.coloring.cycle * 6.0;
        let span = curve_span(mx - mn, t);
        NormMap { cycle: sweeps / span, offset: self.coloring.offset, mode: t.gpu_id(), lo: mn, eq: None }
    }

    /// [`Self::norm_map_for`]'s LINEAR mapping of `[mn, mx]`.
    pub(crate) fn norm_map_linear(&self, mn: f32, mx: f32) -> NormMap {
        let sweeps = 0.5 + self.coloring.cycle * 6.0;
        let c = sweeps / (mx - mn).max(1.0e-6);
        NormMap { cycle: c, offset: self.coloring.offset - mn * c, mode: 0, lo: 0.0, eq: None }
    }

    /// [`Self::norm_map_for`] with view `vi`'s Equalize colors (coloring plan C6): its held
    /// distribution remapped over the window, when one is held: the escape count's
    /// (`Perf::eq_shown`), or under the orbit trap its values' (`Perf::trap_eq_shown`, C6c).
    pub(crate) fn norm_map_view(&self, vi: usize, mn: f32, mx: f32) -> NormMap {
        let q = if fits_own_values(self.shown_method()) {
            &self.perf.trap_eq_shown
        } else {
            &self.perf.eq_shown
        };
        self.equalized_map(self.norm_map_for(mn, mx), mn, mx, q[vi.min(1)].as_deref())
    }

    /// `m`, the normalized map of the window `[mn, mx]`, with Equalize colors mixed in (coloring
    /// plan C6): the share asked for, of the remap of the escape values' distribution `q` over the
    /// window's fitted coordinate (`fractadyne_core::coloring::eq_knots`). As it is for a share of
    /// 0, a method other than Smooth and the orbit trap (C6c: `q` its values' distribution, the
    /// window its fit's), or no distribution. A linear map is rewritten about its floor (the same
    /// colors), which an equalized map needs.
    pub(crate) fn equalized_map(&self, m: NormMap, mn: f32, mx: f32, q: Option<&fractadyne_core::coloring::Quantiles>) -> NormMap {
        let share = self.coloring.equalize;
        let equalizes = matches!(
            self.shown_method(),
            crate::ColorMethod::Smooth
                | crate::ColorMethod::OrbitTrap
                | crate::ColorMethod::OrbitShape
        );
        let Some(q) = q.filter(|_| share > 0.0 && mx > mn && equalizes) else {
            return m;
        };
        let t = norm_map_transfer(mn, mx, self.coloring.transfer);
        let sweeps = 0.5 + self.coloring.cycle * 6.0;
        let base = if m.mode == 0 {
            NormMap { cycle: sweeps / (mx - mn).max(1.0e-6), offset: self.coloring.offset, mode: 0, lo: mn, eq: None }
        } else {
            m
        };
        let knots = fractadyne_core::coloring::eq_knots(q, mn as f64, mx as f64, t);
        NormMap { eq: Some(fractadyne_gpu::Equalize { share, sweeps, knots }), ..base }
    }
}

// ================================================================================================
// impl FractadyneApp - the live reference pipeline: install, prefetch, persist, rebuild
// ================================================================================================

impl FractadyneApp {

    /// Install a finished reference build — unless it would abort a young pinned refresh, in
    /// which case it is parked and lands when the pin ends (`flush_deferred_install`). A build at
    /// the pin's own point only extends it and installs at once (the pin re-keys and continues).
    fn install_recompute(&mut self, vi: usize, res: RecomputeResult) {
        let vb = vi.min(1);
        let limit = self.install_defer_frames();
        let defer = self.perf.pin[vb].as_ref().is_some_and(|pin| {
            pin.ref_pt.as_ref() != Some(&res.rp)
                && self.perf.frame_idx.saturating_sub(pin.started_frame) < limit
        });
        if defer {
            if crate::diag::trace_on("ref") {
                crate::diag::trace(
                    "ref",
                    format!(
                        "install DEFERRED v{vi}: len={} — a pin started at f={} is {} frames old{}",
                        res.orbit_len,
                        self.perf.pin[vb].as_ref().map_or(0, |p| p.started_frame),
                        self.perf.pin[vb]
                            .as_ref()
                            .map_or(0, |p| self.perf.frame_idx.saturating_sub(p.started_frame)),
                        if self.pending_install[vb].is_some() { " (replaces a parked build)" } else { "" },
                    ),
                );
            }
            self.pending_install[vb] = Some(res);
            return;
        }
        self.install_recompute_now(vi, res);
    }

    /// Land a parked build once the view's pin has ended or aged past the deferral.
    pub(crate) fn flush_deferred_install(&mut self, vi: usize) {
        let vb = vi.min(1);
        if self.pending_install[vb].is_none() {
            return;
        }
        let limit = self.install_defer_frames();
        let pin_blocks = self.perf.pin[vb].as_ref().is_some_and(|pin| {
            self.perf.frame_idx.saturating_sub(pin.started_frame) < limit
        });
        if pin_blocks {
            return;
        }
        if let Some(res) = self.pending_install[vb].take() {
            if crate::diag::trace_on("ref") {
                crate::diag::trace("ref", format!("deferred install lands v{vi}: len={}", res.orbit_len));
            }
            self.install_recompute_now(vi, res);
        }
    }

    /// Record where a reference about to be used came from — the costliest since the last tour
    /// frame wins (fresh > cache > reused) — for that frame's `ref=` line (design §8).
    pub(crate) fn note_ref_source(&self, res: &RecomputeResult) {
        let rank = if res.from_disk { 2 } else if res.reused { 1 } else { 3 };
        self.ref_source.fetch_max(rank, std::sync::atomic::Ordering::Relaxed);
    }

    /// Install a finished recompute into view `vi`'s reference cache (bumps `orbit_id`, refreshes
    /// SA + BLA), and record the recompute cost. Called on the main thread for both the sync
    /// (cold-start) path and completed async jobs.
    ///
    /// FREEZE GUARD: a `partial` result LONGER than `LIVE_REF_CAP` is REFUSED. The settled
    /// extension (`live_orbit_cap`) builds past the cap hoping the orbit ESCAPES just above it
    /// (the 6.3e63× spar: escape at 256,753 → complete reference → blobs fixed). But when the
    /// orbit is genuinely non-escaping (the e21000 tip), installing the long partial lifts the
    /// pixel clamp with it — and a full-budget frame against a long non-escaping reference wedges
    /// the GPU present. MEASURED here, not hypothetical: at the tip, the 256k reference presents
    /// fine, and installing the extended 500k one (4M-node BLA) hung the window within one frame
    /// (watchdog: "no activity — last activity: reference built: len=500001"). Dropping it keeps
    /// the previous safe reference on screen; `ref_ext_futile` remembers the verdict so the
    /// quality gate doesn't re-request the same doomed build every settle (cleared with the view).
    fn install_recompute_now(&mut self, vi: usize, mut res: RecomputeResult) {
        // ⛔One for other values than the view draws is never its reference: with `VALUE_REFRESH`, a
        // build started ahead (a tour's, a glide's) is for the values SET.
        if self.perf.value_refresh && res.custom != self.view_reference_key(vi.min(1)) {
            self.perf.other_values_refs[vi.min(1)] += 1;
            refwaste_log("install", "OTHER-VALUES", res.ref_ms + res.series_ms + res.bla_ms);
            return;
        }
        if !res.coarse_stage {
            self.note_ref_source(&res);
        }
        // `orbit_len` counts SAMPLES (`iters + 1`): a build capped at exactly `LIVE_REF_CAP`
        // iterations stores `LIVE_REF_CAP + 1` samples and must install normally.
        //
        // The guard is LOAD-BEARING, re-proven 2026-08-07: bypassing it at the e21000 tip
        // (derate + restart nets active) TDR'd on the first frame after the 508k-partial install,
        // and the main thread then blocked inside a wgpu wait on the dead device — the historical
        // wedge. Views whose reference stays partial at the device cap (the 2e95× spar) therefore
        // keep the clamp and render under-resolved live; that is the accepted trade until the
        // install frame itself can be cost-bounded.
        // ⭐LONG-PARTIAL INSTALLS ARE NOW ACCEPTED, AT THE FLOOR BUDGET (2026-08-09,
        // `design/reference-lifecycle.md` L2). This used to be a REFUSAL ("freeze guard"): a
        // partial longer than `LIVE_REF_CAP + 1` was dropped and the pixel clamp kept, because an
        // install that lifts the clamp raises per-frame cost discontinuously and the e21000
        // guard-bypass experiment TDR'd on exactly that first frame. The refusal's own comment
        // said it stood "until the install frame itself can be cost-bounded" — and beta.48's
        // `TDR_MIN_STEPS` is that bound: reset the frame budget to the FLOOR (a ~10 ms dispatch
        // even in the worst regime measured, mode 2 with useless BLA) and let the controller
        // re-climb from there; the resolution shrink sizes the next frames to the floor, and the
        // beta.48 clamp fix means the controller can keep shrinking if even the floor measures
        // slow. The old world's missing valves — the budget floor, the deferred wall probe, the
        // mode-switch unmeasured rule — all exist now.
        //
        // What the refusal actually cost, measured on the grand tour: the settled extension at a
        // deep hold was BUILT (seconds of bignum), refused, and re-requested forever (the A3
        // refusal loop — 258,193 → 408,193 → 508,193 → 2,008,193 at the gauntlet); the pixel
        // clamp then never lifted, which is the direct mechanism of the black e63/e72/e82 holds.
        // And the ONLY reason those holds ever looked healthy historically was a numerically
        // ESCAPED (precision-cliff) orbit laundering itself past this guard — see
        // `escape_length_of_rounded_centre`. A correct camera (exact pinned-center glides) makes
        // truthful long partials the NORM at deep holds, so they must be installable.
        // ⭐STALE-CLOBBER GUARD. A deep build runs for seconds, and four builders (reactive,
        // lookahead, hold prefetch, cold start) feed this one cache — so a result can land against
        // a reference INSTALLED AFTER IT WAS SPAWNED and strictly better than the one it started
        // from. Measured on the grand tour at the 6.5e94× hold: `hold-prefetch install: len=4008193`
        // at +448.012 s, then at +448.109 s — 97 MILLISECONDS later — an in-flight reactive build
        // landed `len=2008236` on top of it, and the hold lost the reference it had been building
        // for 190 seconds. Drop a result that is BOTH older than the current reference (its
        // `spawn_orbit_id` predates the installed `orbit_id`) AND shorter than it: older-but-longer
        // still installs (a deep extension that overtakes a small refresh is exactly what we want),
        // and every zoom-out re-anchor is younger than what it replaces, so shrinking on the way
        // out is untouched.
        if res.spawn_orbit_id < self.ref_cache[vi].orbit_id
            && res.orbit_len < self.ref_cache[vi].orbit_len
        {
            if crate::diag::trace_on("ref") {
                crate::diag::trace(
                    "ref",
                    format!(
                        "stale install DROPPED v{vi}: len={} (spawned at orbit_id {}) vs installed \
                         len={} (orbit_id {})",
                        res.orbit_len,
                        res.spawn_orbit_id,
                        self.ref_cache[vi].orbit_len,
                        self.ref_cache[vi].orbit_id,
                    ),
                );
            }
            refwaste_log("install", "SUPERSEDED", res.ref_ms + res.series_ms + res.bla_ms);
            if res.blinken.0 != bl::NO_PANEL_ROLE {
                bl::emit(vi, bl::Kind::RefDropped, res.blinken.0, res.blinken.1, 0.0);
            }
            return;
        }
        // ⭐A coarse preview stage is PARKED for a usefulness probe, not installed sight-unseen.
        // Installing is what flips `will_reproject` off and replaces the reprojected old frame
        // with whatever the preview renders — measured at 2.37e4000× (and reproduced at the e500
        // hero): 100% of pixels capped, a solid black frame, held for the minutes the full build
        // takes. The probe (`probe_pending_coarse`, next update, where the GPU handles live)
        // renders 56×56 with this reference at its own cap and installs only if something escapes;
        // a probed-and-kept result comes back through here with the flag cleared.
        if res.coarse_stage {
            if crate::diag::trace_on("ref") {
                crate::diag::trace(
                    "ref",
                    format!("coarse stage parked for probe v{vi}: len={}", res.orbit_len),
                );
            }
            self.pending_coarse[vi.min(1)] = Some(res);
            return;
        }
        // Any real install supersedes a parked preview — most importantly the FULL stage of the
        // same cold start, which must never lose to its own throwaway forerunner.
        self.pending_coarse[vi.min(1)] = None;
        // ⭐DIAGNOSTIC INSTRUMENT `FRACTADYNE_REF_ESCAPE_AT=N` (off by default; design §6.7, W9).
        // Every device loss on the RX 6800 XT ran on a SHORT ESCAPED reference against a much larger
        // iteration ask — 2026-09-21: `orbit_len=655 partial=false` at `iter=4627`, BLA off, 25–33 M
        // rebases a frame — and a live view that picks its own reference does not land there on
        // demand (the chunk sweep at that exact view settled on a 37,936-sample orbit). This makes
        // every installed reference that shape: truncated to N samples, COMPLETE, no BLA.
        // Done here — after the stale / coarse checks, BEFORE the no-op check — so a later build of
        // the same point truncates to the same orbit and is skipped as a no-op instead of
        // re-installing it on every landing.
        // ⚠`instrument_truncated` exempts THIS install from the derates below. The collapse derate
        // exists for a PICKER collapse and would see exactly this shape (short and complete), cap the
        // budget at the bootstrap and force chunking — the safe regime, the opposite of the field's
        // frozen 1.515e11 budget with `chunk_over` false. The rung would run, look busy and test
        // nothing (the design names this as the whole difficulty of the instrument).
        let mut instrument_truncated = false;
        let escape_at = crate::Perf::ref_escape_at();
        if let Some(keep_sa) = escape_instrument_plan(res.orbit_len, res.sa.skip, escape_at) {
            let from = res.orbit_len;
            let keep = (escape_at as usize).min(res.orbit.len());
            res.orbit = std::sync::Arc::new(res.orbit[..keep].to_vec());
            res.orbit_len = keep as u32;
            res.partial = false;
            res.orbit_tail = None;
            res.bla = std::sync::Arc::new(Vec::new());
            res.rn = None; // no longer the periodic orbit
            res.rn_bla = std::sync::Arc::new(Vec::new());
            if !keep_sa {
                res.sa = fractadyne_core::SeriesSkip::NONE;
                res.sa_log2_dc = f64::NEG_INFINITY;
            }
            instrument_truncated = true;
            crate::diag::log_line(
                "instrument",
                &format!(
                    "REF_ESCAPE_AT={escape_at}: v{vi} reference {from} → {escape_at} samples, complete, BLA off, \
                     sa_skip {}; install derate SKIPPED (budget stays {:.3e})",
                    res.sa.skip,
                    self.perf.fe_budget[vi.min(1)] as f64
                ),
            );
        }
        // ⭐A NO-OP INSTALL IS DROPPED (design/live-zoom-smoothing.md P-B.1). During a glide the
        // lookahead (and the reactive path alike) keeps landing the orbit that is ALREADY
        // installed — same point, same length, same tables (`reuse-extend … ⚠DID NOT GROW`,
        // `install v0: len=11412 (was len=11412)`, one every 0.12–0.19 s at 4.0×) — and every one
        // of them bumped `orbit_id`, which is what abandons a pinned refresh (`PinStop::Orbit`)
        // and re-uploads the orbit. Measured at the 1e4 hand-over: six such installs in 1.1 s,
        // no refresh completed, the hand-over frame shown at 10×. Identity is the reference POINT
        // plus everything the shader reads off the build; a result that is not at least as
        // precise as what is installed is a downgrade and also dropped.
        // The lanes compared are a BLA tree's, which only floatexp builds: its statistics (B3).
        if same_reference(&self.ref_cache[vi], &res, self.coloring.orbit_stats(RenderMode::Floatexp)) {
            // ...except its SERIES, when it was validated for a wider view than the installed one
            // (`series_fits`): a zoom-out's rebuild of the same orbit brings the series for the
            // radius the view asks now, and dropping it with the orbit left the view a series
            // walked for a deeper one. Taken in place; the orbit and its id stay.
            let wider_series = res.sa_log2_dc > self.ref_cache[vi].sa_log2_dc;
            if wider_series {
                let vc = &mut self.ref_cache[vi];
                vc.sa = res.sa;
                vc.sa_log2_dc = res.sa_log2_dc;
                vc.sa_shape_ok = res.sa_shape_ok;
            }
            if crate::diag::trace_on("ref") {
                crate::diag::trace(
                    "ref",
                    format!(
                        "no-op install SKIPPED v{vi}: len={} prec={} — identical to the installed reference (orbit_id {} kept){}",
                        res.orbit_len,
                        res.prec,
                        self.ref_cache[vi].orbit_id,
                        if wider_series {
                            format!("; its series taken (skip {}, validated to 2^{:.2})", res.sa.skip, res.sa_log2_dc)
                        } else {
                            String::new()
                        },
                    ),
                );
            }
            refwaste_log("install", "NOOP", res.ref_ms + res.series_ms + res.bla_ms);
            return;
        }
        let long_partial = res.partial && res.orbit_len > crate::LIVE_REF_CAP.saturating_add(1);
        if long_partial && crate::diag::trace_on("ref") {
            crate::diag::trace(
                "ref",
                format!(
                    "long-partial install: len={} (clamp was {}) — accepted",
                    res.orbit_len, self.ref_cache[vi].orbit_len
                ),
            );
        }
        // Every install, traced: the e82/e94 livetest drift shows a reference that was BUILT
        // ~100 s before the checkpoint yet absent at capture — whether it was never installed,
        // installed late, or installed and then overwritten by a shorter rebuild is exactly what
        // this line disambiguates.
        if crate::diag::trace_on("ref") {
            crate::diag::trace(
                "ref",
                format!(
                    "install v{vi}: len={} partial={} prec={} (was len={} partial={})",
                    res.orbit_len,
                    res.partial,
                    res.prec,
                    self.ref_cache[vi].orbit_len,
                    self.ref_cache[vi].partial,
                ),
            );
        }
        // A reference install that changes the pixel COST MODEL discontinuously invalidates the
        // measured frame budget. The budget controller sizes dispatches in NOMINAL steps against
        // measured GPU time; BLA/SA skip-effectiveness and the partial-clamp make real cost per
        // nominal step data-dependent, and the controller's measurement lands ~2 frames late with
        // growth clamped — it handles drift, not steps. When a big reference lifts the clamp
        // (pixels jump from `orbit_len` to the full budget) the first full-res frame renders at a
        // stale calibration: measured 2026-08-06 as a REAL CRASH — a 499,493-sample complete
        // reference installed at the 2.6e72× spar, the next 3840×3042 ss2 frame at 500k iters blew
        // the Windows GPU watchdog, the device was lost, and the app panicked. Derate to a safe
        // size and let the controller re-climb (its climb path is overshoot-safe by design); the
        // cost is one or two coarser frames right after such an install. Gradual dive installs
        // (lookahead's 0.5-octave spacing) don't trip either trigger, so dive quality is untouched.
        {
            let vb = vi.min(1);
            let old = &self.ref_cache[vi];
            let clamp_lifted = old.partial && !res.partial && res.orbit_len > old.orbit_len;
            // ×1.5, not ×2: the e21000 experiment's killer install was a 1.985× length jump
            // (256,001 → 508,193 — pixel clamp and therefore per-frame cost nearly DOUBLED) and
            // sailed under a ×2 trigger. Dive installs advance ~0.5 octave ≈ ×1.1–1.2 in orbit
            // length, so ×1.5 still never fires on the smooth path.
            let big_jump = old.orbit_len > 0
                && res.orbit_len as u64 * 2 > old.orbit_len as u64 * 3;
            // ⚠PURE PARTIAL GROWTH DOES NOT DERATE (2026-08-09, field report "past 3:35 it
            // pixellates badly" — two prior shapes tried and reverted the same day: a floor reset
            // on long-partial installs, then ÷8 via `big_jump`). The budget is denominated in
            // NOMINAL STEPS, which already include the iteration count: when an install raises
            // the pixel clamp, the resolution shrink automatically sizes the next frame smaller
            // for the same step budget, so a partial orbit growing longer changes per-step cost
            // almost not at all — there is nothing discontinuous to re-measure. And with TRUTHFUL
            // references (the beta.49 sampler fix) partial growth is the NORM: deep-glide
            // lookahead installs land every ~300 ms with ×2.3 length jumps (measured), so any
            // derate wired to them pins the budget at its floor and the whole deep chapter
            // renders pixelated. The derate is for PER-STEP cost discontinuities: a clamp LIFT
            // (partial → complete, BLA character changes end-to-end) and length jumps between
            // ESCAPED orbits (a different orbit shape under the same BLA machinery).
            let growth_only = old.partial && res.partial;
            // The mirror-image discontinuity, found by crash-1786506241 (beta.65, mid-zoom):
            // a long reference COLLAPSING to a short ESCAPED one (millions → 90 samples) while the
            // pixel ask stays huge (explicit 4M). Per-step cost EXPLODES — pixels rebase every
            // ≤90 steps with zero BLA coverage — so a budget measured at deep skip-effectiveness
            // (it was at the 3e11 ceiling) misprices the next frame by an order of magnitude or
            // more: one 2.99e11-nominal dispatch at rebase-grind cost → device lost. The growth
            // trigger above can never see this (new < old), and partial→partial shrink is exempt
            // for the same reason growth is: a shorter PARTIAL lowers the pixel clamp, so cost
            // scales DOWN with it — the danger is specifically short-and-COMPLETE (rebase machinery
            // live, pixels run the full budget). ×1.5 margin mirrors `big_jump`: smooth zoom-out
            // re-picks shrink ~×0.85 per install and never trip it. (Pinned as the pure predicate
            // `install_collapse` — a scripted glide can't reproduce the interactive wheel-jump
            // that trips it, so the unit checks are its regression net.)
            let big_collapse = install_collapse(old.orbit_len, res.orbit_len, res.partial);
            // (The two length triggers are mutually exclusive, and a clamp lift is growth.)
            let trigger = if big_collapse {
                Some(DerateTrigger::LengthCollapse)
            } else if clamp_lifted {
                Some(DerateTrigger::ClampLifted)
            } else if big_jump && !growth_only {
                Some(DerateTrigger::LengthJump)
            } else {
                None
            };
            // Did the outgoing reference let pixels skip iterations? (See `install_derate`.)
            let old_skipped = old.sa.skip > 0 || !old.bla.is_empty() || old.rn.is_some();
            // An instrument truncation derates nothing (see `instrument_truncated` above).
            if let Some(trigger) = trigger.filter(|_| !instrument_truncated) {
                let cur = self.perf.fe_budget[vb];
                // A collapse invalidates the measured cost model WHOLESALE (the beta.47 precedent:
                // "mode switch ⇒ budget unmeasured"), so it caps at the bootstrap opening guess,
                // not merely ÷8 — the mispricing scales with the collapse ratio (3,333× here),
                // and the budget re-climbs within a few measured frames if the frame is cheap.
                let derated = install_derate(
                    cur,
                    trigger,
                    old_skipped,
                    crate::tunables::cost().tdr_bootstrap_steps,
                    pricing::tdr_min_steps(),
                );
                if let Some(derated) = derated {
                    self.perf.fe_budget[vb] = derated;
                    self.perf.fe_budget_ok[vb] = false; // tiling re-arms once re-converged
                }
                crate::diag::trace(
                    "gpu",
                    format!(
                        "install derate: orbit {}→{} ({}, skipped={old_skipped}) — budget {:.2e}→{}",
                        old.orbit_len,
                        res.orbit_len,
                        trigger.label(),
                        cur as f64,
                        derated.map_or_else(|| "unchanged".to_string(), |d| format!("{:.2e}, re-converging", d as f64)),
                    ),
                );
            }
        }
        // A different reference POINT is a different orbit with its own cost structure along
        // the iteration axis: the chunk band ledger (kept across the pins of a glide) restarts
        // at the floor. So does a different LENGTH of the same point: the rebase storm of an
        // escaped reference sits at cur ≈ orbit_len, so a new length moves the storm into a band
        // the ledger had priced cheap — measured as one 150 ms pass per move in the 1e12–1e40
        // bands of a 1.0× dive (54 frames over 100 ms where the unpaced build had none).
        // ⭐…at HALF its licenses, not at zero (2026-09-20). Zeroing sent every pin after every
        // lookahead install (a different point, every ~0.3 s at 4×) back to the floor in every
        // band, and the floor is sized from the worst rate ever measured in the mode — on a
        // user's 2^584 dive that was 12-iteration passes through the bands below the view's
        // first escape at ~4,400 (`pin-price band=1 size=12`), a second of walking before any
        // pixel could appear, longer than the 2-octave drift window at 4×. A neighboring orbit
        // has the same cost structure along its iteration axis to within a band; half the
        // license is a priced prior for it, the band clip still stops a pass at the next band's
        // edge, and the cliff rule still quarters a surprise.
        if self.ref_cache[vi].ref_pt.as_ref() != Some(&res.rp)
            || self.ref_cache[vi].orbit_len != res.orbit_len
        {
            let vb = vi.min(1);
            for b in self.perf.chunk_bands[vb].iter_mut() {
                *b /= 2;
            }
            // …and a span's costs predicted at twice what they were (`PIN_SPAN_PRICED`): the same
            // caution, in the other unit.
            for m in self.perf.chunk_band_ms[vb].iter_mut() {
                *m *= 2.0;
            }
            self.perf.chunk_pass_dt[vb] = 0.0;
        }
        let vc = &mut self.ref_cache[vi];
        vc.ref_pt = Some(res.rp);
        vc.ref_values = res.custom;
        vc.orbit = res.orbit;
        vc.orbit_len = res.orbit_len;
        vc.crit = res.crit;
        vc.masses_v = res.masses_v;
        vc.orbit_prec = res.prec;
        vc.orbit_iter = res.iter;
        vc.partial = res.partial; // always written, so the full stage clears a prior coarse's flag
        vc.orbit_tail = res.orbit_tail; // extendable tail for the next deeper rebuild (None if escaped)
        vc.orbit_id = vc.orbit_id.wrapping_add(1);
        vc.last_recompute = Some(Instant::now());
        vc.sa = res.sa;
        vc.sa_log2_dc = res.sa_log2_dc;
        vc.sa_shape_ok = res.sa_shape_ok;
        vc.sa_key = (vc.orbit_id, res.iter);
        vc.rn = res.rn;
        vc.bla = res.bla;
        vc.bla_id = vc.orbit_id;
        vc.bla_dc_max_log2 = res.bla_dc_max_log2;
        vc.bla_stripe_freq = res.bla_stripe_freq;
        vc.bla_stripe_tail = res.bla_stripe_tail;
        vc.bla_trap = Some(res.bla_trap);
        self.perf.recompute_ms = res.ref_ms;
        self.perf.recompute_total += 1;
        self.perf.rate_count += 1;
        // res.orbit etc. are moved above; ref_ms/series_ms/bla_ms are Copy and still readable.
        refwaste_log("install", "USED", res.ref_ms + res.series_ms + res.bla_ms);
        if res.blinken.0 != bl::NO_PANEL_ROLE {
            bl::emit(vi, bl::Kind::RefInstalled, res.blinken.0, res.blinken.1, 0.0);
        }
    }

    /// The viewport view `v` renders and whether it is a Julia plane, as the live frame draws it:
    /// a dual view's Julia panel (1), or the main viewport (0) — the Mandelbrot plane in a dual
    /// view (its left panel, `nav_and_draw`), else whatever the single view shows.
    fn view_and_plane(&self, v: usize) -> (&Viewport, bool) {
        if v == 1 {
            (&self.julia_viewport, true)
        } else {
            (&self.viewport, self.julia_mode && !self.dual)
        }
    }

    /// ⭐BEFORE A DIVE REACHES FLOATEXP, MEASURE IT (`PRE_SWITCH_PROBE`, 2026-10-18). At the 2^93
    /// switch the frame budget is unmeasured in the new mode and opens at df32's rate ÷
    /// `MODE_RATE_UNKNOWN_MARGIN` (256): ~4e6 steps on the RTX 3080, 8 iterations a pass at 813×606,
    /// re-climbing ×1.5 a reading — the first floatexp pin of a 4× dive held the picture 1.4–3
    /// octaves. The rule that opening keeps — a budget that has measured nothing IN THIS MODE may
    /// only bound the first dispatch — holds just as well when this mode HAS been measured, here, on
    /// this card: within `PRE_SWITCH_OCT` below the switch, while zooming in, a floatexp pass of
    /// the current view at the occupancy knee's size, a few dozen iterations from iteration 0 with
    /// BLA and the series skip OFF. That is the regime the first frames after the switch can be in
    /// (no valid BLA tree yet: the 2026-08-15 loss, every nominal step a real one, ~152× df32's), so
    /// its GPU time prices floatexp's worst case at this view, and the switch opens at that rate ×
    /// `TDR_BOOTSTRAP_MS` (still clamped to `TDR_BOOTSTRAP_STEPS`). It sets that opening and nothing
    /// else (`Meter::opening_rate`): recorded as a reading, its no-BLA rate sized every refresh after
    /// the switch and halved the detail on screen.
    ///
    /// The pass runs on a WORKER THREAD in the window's queue (`render_iter_timed`), warmed once and
    /// then timed `PRE_SWITCH_PROBE_REPS` times; it counts only when its pixels ran every iteration
    /// (`pre_switch_probe_representative`), at its slowest pass, and no faster than this view's df32
    /// rate over `PRE_SWITCH_FLOATEXP_RATIO_MIN` (`pre_switch_probe_rate`). On this thread, two cold
    /// `render_iter` calls cost 47–69 ms a probe for ~3 ms of GPU work each (2026-10-18: a frame over
    /// 50 ms in every probed dive) — the shader parse, the pipeline, the drain of the frames already
    /// queued, the readback. It borrows the live reference or does not run: a fresh build here would
    /// be a synchronous bignum stall.
    pub(crate) fn pre_switch_probe(&mut self, dev: &eframe::wgpu::Device, q: &eframe::wgpu::Queue) {
        if let Some(job) = &self.pre_switch_job {
            let got = match job.rx.try_recv() {
                Ok(got) => got,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Err("its thread ended without a reading".to_string())
                }
            };
            let job = self.pre_switch_job.take().expect("checked above");
            self.pre_switch_count(job, got);
            return;
        }
        // ⛔Not on OpenGL: the probe compiles its own pipelines on its worker thread
        // (`render_iter_timed`, 12-26 s on Intel HD Graphics 4400), and wgpu's OpenGL backend
        // PANICS when a thread waits more than a second for its context lock, which the worker
        // holds through the compile (the background speed re-check died that way on Eris,
        // 2026-11-10). The switch then opens as it did before the probe existed.
        let gl = self.render_state.as_ref().is_some_and(|rs| rs.adapter.get_info().backend == eframe::wgpu::Backend::Gl);
        if crate::tunables::cost().pre_switch_probe != 1 || self.render_cli.run || gl {
            return;
        }
        if self.perf.frame_idx < self.perf.pre_switch_probe_next {
            return;
        }
        let t0 = Instant::now();
        let floatexp = RenderMode::Floatexp.to_u32();
        // ⭐EITHER PANEL OF A DUAL VIEW (2026-11-19). As first written the probe skipped a dual view
        // and watched the main viewport's zoom alone, so the panels that cross at 2^93 there opened
        // unmeasured: the Julia panel always (a Julia view never takes the band's floatexp +
        // BLA, `band_bla`), and the main view under a coloring that keeps it in df32 (orbit
        // statistics). The maintainer's Julia panel (b6953, a stripe-average dual view) opened its
        // floatexp at 5.77e6 steps — 16x16 on a 1679x2060 panel — and its first readings, of passes
        // that small, priced floatexp ~100x too dear (the occupancy knee): live 16x16 frames for
        // 2.7 s of motion, then a ×1.5 climb, ~15 s before the panel was sharp. Each panel is now
        // probed as the single view is, at its own depth and zoom speed, into its own meter: the
        // first that qualifies, one probe at a time.
        let views: &[usize] = if self.dual { &[0, 1] } else { &[0] };
        let Some(v) = views.iter().copied().find(|&v| {
            let (vp, julia) = self.view_and_plane(v);
            let zooming = if v == 1 { self.perf.julia_zoom_oct_s } else { self.perf.zoom_oct_s } > 0.0;
            self.live_render_mode(self.fractal, julia, vp.magnification()) == RenderMode::Df32Pert
                && pre_switch_window(vp.log2_magnification(), PERT_FE_THRESHOLD.log2(), crate::tunables::PRE_SWITCH_OCT)
                && zooming
                && !self.perf.mode_rate_known(v, floatexp)
        }) else {
            return;
        };
        let (vp, julia) = self.view_and_plane(v);
        let vp = vp.clone();
        self.perf.pre_switch_probe_next = self.perf.frame_idx + crate::tunables::PRE_SWITCH_PROBE_RETRY_FRAMES;
        // Its cap is this view's df32 rate, so it waits for one.
        let Some(df32) = self.perf.worst_rate_steps_per_ms(v) else { return };
        let scale = vp.gpu_scale();
        let eff_iter = self.export_eff_iter(&vp, julia);
        if self.live_ref_fields(&vp, julia, eff_iter, scale.delta_exp, vp.precision).is_none() {
            return;
        }
        let mut req = self.build_export_request(&vp, julia, RefSource::Live);
        let (side, iters) = pre_switch_probe_shape(
            crate::calibration::knee_px(),
            crate::tunables::PRE_SWITCH_PROBE_STEPS,
            req.max_iter.min(req.orbit_len.saturating_sub(1).max(1)),
        );
        req.width = side;
        req.height = side;
        req.ss = 1;
        req.mode = floatexp;
        req.bla_on = 0;
        req.bla = std::sync::Arc::new(Vec::new());
        req.rn = fractadyne_gpu::Renorm::default();
        req.rn_bla = std::sync::Arc::new(Vec::new());
        req.sa_skip = 0;
        req.glitch_on = 0;
        req.max_iter = iters;
        let (tx, rx) = std::sync::mpsc::channel();
        let (dev, q) = (dev.clone(), q.clone());
        spawn_named("fd-preswitch", move || {
            let _busy = crate::blinken::registry::busy(crate::blinken::registry::Role::Probe);
            crate::diag::breadcrumb(format!("pre-switch probe: {side}x{side} floatexp BLA off iter={iters}"));
            let got = fractadyne_gpu::render_iter_timed(&dev, &q, &req, crate::tunables::PRE_SWITCH_PROBE_REPS)
                .map(|(r, reps)| {
                    let (running, ok) = pre_switch_probe_representative(&r.pixels, side, side);
                    (reps, running, ok)
                })
                .map_err(|e| e.to_string());
            let _ = tx.send(got);
        });
        self.pre_switch_job = Some(PreSwitchJob {
            rx,
            view: v,
            l2: vp.log2_magnification(),
            side,
            iters,
            df32,
            setup_ms: t0.elapsed().as_secs_f64() * 1000.0,
            started: Instant::now(),
        });
    }

    /// A pre-switch probe's reading has landed (`pre_switch_probe`): record it as this view's
    /// floatexp rate if it is usable and floatexp is still unmeasured, and log what it read.
    fn pre_switch_count(&mut self, job: PreSwitchJob, got: Result<(Vec<[f64; 2]>, f64, bool), String>) {
        let floatexp = RenderMode::Floatexp.to_u32();
        let PreSwitchJob { view, l2, side, iters, df32, setup_ms, started, .. } = job;
        let took_ms = started.elapsed().as_secs_f64() * 1000.0;
        let px = u64::from(side) * u64::from(side);
        let steps = px * u64::from(iters);
        let head = format!(
            "pre-switch floatexp probe at 2^{l2:.1} (view {view}): {side}x{side} x {iters} iterations, BLA off \
             ({setup_ms:.1} ms on the UI thread, {took_ms:.0} ms on its own)"
        );
        let line = match got {
            Err(e) => format!("{head} NOT counted: {e}"),
            Ok((_, running, false)) => {
                format!("{head} NOT counted: {:.1}% of pixels still running (need 98%)", running * 100.0)
            }
            Ok((reps, _, true)) => {
                let times: Vec<f64> = reps.iter().map(|&r| pre_switch_pass_ms(r)).collect();
                let shown = reps
                    .iter()
                    .map(|&[ts, wall]| format!("{ts:.2} ({wall:.2} wall)"))
                    .collect::<Vec<_>>()
                    .join(" / ");
                if self.perf.mode_rate_known(view, floatexp) {
                    format!("{head}, {shown} ms NOT counted: floatexp was measured before it landed")
                } else {
                    let ratio = crate::tunables::PRE_SWITCH_FLOATEXP_RATIO_MIN;
                    match pre_switch_probe_rate(steps, &times, df32, ratio) {
                        Some(rate) => {
                            self.perf.record_opening_rate(view, floatexp, rate);
                            format!(
                                "{head}, {shown} ms ⇒ {:.2e} steps/ms (df32 {df32:.2e}, cap 1/{ratio}) ⇒ {rate:.2e}; \
                                 the switch will open at {:.2e} steps",
                                steps as f64 / times.iter().copied().fold(0.0, f64::max),
                                crate::render::bootstrap_steps(rate, 0.0) as f64,
                            )
                        }
                        None => format!("{head} NOT counted: unusable times {shown} ms"),
                    }
                }
            }
        };
        crate::diag::log_line("render", &line);
    }

    /// Probe a parked coarse-preview reference (56×56, at the preview's own iteration cap) and
    /// install it only when the frame it would produce shows something. Runs in `update()`, which
    /// owns the GPU handles the install path lacks — the autopilot steering probe set the pattern.
    ///
    /// ⚠**Every uncertain path fails OPEN** (install unprobed = the old behavior). In particular
    /// the request builder's `Precomputed` arm falls back to a SYNCHRONOUS full-depth reference
    /// build on any mismatch — 400 s on this thread at the reported view — so the exact-match
    /// inputs (`precomputed_matches`) are mirrored and checked HERE, before the builder can reach
    /// that fallback. The mirror must stay in lock-step with `build_export_request`.
    pub(crate) fn probe_pending_coarse(
        &mut self,
        dev: &eframe::wgpu::Device,
        q: &eframe::wgpu::Queue,
    ) {
        for vi in 0..2 {
            let Some(mut res) = self.pending_coarse[vi].take() else { continue };
            // A probed result re-enters `install_recompute`; without this it would just re-park.
            res.coarse_stage = false;
            let (vp, julia) = if vi == 1 {
                (self.julia_viewport.clone(), true)
            } else {
                (self.viewport.clone(), self.julia_mode)
            };
            // The one real precondition: the view must not have changed DEPTH mid-build, or the
            // probe judges the wrong frame. Depth shows up as precision moving by tens-to-hundreds
            // of bits — while ±a few bits is ordinary drift (measured at corpus 06: the precision
            // ticked 144→145 during the ~1 s build and an exact-equality guard failed open on it).
            // The probe itself is precision-agnostic (it clamps to the coarse orbit), so the
            // tolerance costs nothing. The iteration ask is deliberately NOT compared — a LIVE
            // spawn's headroomed ask (measured 208,192) never equals the export derivation
            // (200,000), and the probe does not care.
            if res.req_prec.abs_diff(vp.precision) > 8 {
                if crate::diag::trace_on("ref") {
                    crate::diag::trace(
                        "ref",
                        format!(
                            "coarse probe v{vi}: view moved (prec {} vs {}) — installing unprobed",
                            res.req_prec, vp.precision
                        ),
                    );
                }
                self.install_recompute(vi, res);
                continue;
            }
            const N: u32 = 56;
            let cap = res.orbit_len.saturating_sub(1).max(64);
            let mut req = self.current_export_request_probe(&vp, julia, res.clone());
            req.width = N;
            req.height = N;
            req.ss = 1;
            // Iterate to the PREVIEW'S cap, exactly the budget the live frame would have (the
            // partial clamp), and never past the short orbit.
            req.max_iter = req.max_iter.min(cap);
            crate::diag::set_manifest(format!(
                "PROBE {N}x{N} ss=1 iter={} (coarse-preview gate, synchronous)",
                req.max_iter
            ));
            let (frac, keep) = match fractadyne_gpu::render_iter(dev, q, &req) {
                Ok(r) => coarse_preview_has_content(&r.pixels, N, N),
                Err(_) => (f64::NAN, false), // unreadable probe → fail closed (U45)
            };
            if crate::diag::trace_on("ref") {
                crate::diag::trace(
                    "ref",
                    format!(
                        "coarse probe v{vi}: {:.1}% escaped at cap {cap} → {}",
                        frac * 100.0,
                        if keep { "preview installed" } else {
                            "preview SUPPRESSED (flat frame), holding reprojection for the full build"
                        }
                    ),
                );
            }
            if keep {
                self.install_recompute(vi, res);
            }
            // else: drop it. `will_reproject` stays true (no reference), the reprojected frame
            // stays on screen, and the full stage lands through the still-open channel.
        }
    }

    /// Script-playback reference LOOKAHEAD: a tour knows its whole future camera path, so build the
    /// references the dive is ABOUT to need on otherwise-idle cores while the current one serves the
    /// view. A small QUEUE of slots covers the next `PREFETCH_SLOTS × PREFETCH_OCT` octaves
    /// concurrently, so even the fastest dive phase always has the next reference finished before it
    /// arrives. Each pump: (1) collect finished builds, (2) install the one whose depth-validity
    /// window the dive has reached (the same `0.85..1.1` BLA-lag window `build_params` steers by, so
    /// it reads as freshly built), (3) top the queue back up, each new slot `PREFETCH_OCT` octaves
    /// past the deepest queued target, built exactly as `build_params` would build it there.
    ///
    /// Purely ADDITIVE to the reactive rebuild path: a build that misses its window (or a tour that
    /// pans/changes fractal) is simply dropped and the reactive path covers it as before. Cleared on
    /// tour start/end and `invalidate_refs` so a stale prefetch can never install.
    pub(crate) fn playback_ref_prefetch(&mut self, pb: &crate::scripting::Playback, e: f64) {
        // ⭐DIAGNOSTIC: `FRACTADYNE_NO_PREFETCH=1` turns both tour prefetchers off, leaving the
        // REACTIVE rebuild path alone to serve every frame — which is exactly the situation of a
        // user parked at a deep view in the GUI, where no script says where the camera is going.
        // The e72 defect (TODO.md) hides behind the prefetch: a hold whose reference lands short
        // is rescued by the prefetch install, so the livetest verdict is a race and flips on any
        // recompile. With this set, the tour measures the reactive path and nothing else.
        if no_prefetch() {
            return;
        }
        let traj = Trajectory::Playback { pb, e };
        let cur_l2 = traj.l2_at(0.0);
        self.lookahead_collect_install(cur_l2);
        // The upcoming HOLD's full-ask reference (the queue above deliberately builds with the
        // short motion cap — see `playback_hold_prefetch` for why holds need their own build).
        self.playback_hold_prefetch(pb, e);
        self.lookahead_refill(&traj, cur_l2, PREFETCH_SLOTS);
    }

    /// Lookahead steps (1)+(2): collect finished builds and install the one the dive has arrived
    /// at. Shared by the tour and interactive pumps — the queue does not care who filled it.
    fn lookahead_collect_install(&mut self, cur_l2: f64) {
        // 1) Collect finished builds into their slots.
        for slot in &mut self.ref_prefetch {
            if let Some(rx) = slot.rx.take() {
                match rx.try_recv() {
                    Ok(res) => slot.ready = Some(res),
                    Err(std::sync::mpsc::TryRecvError::Empty) => slot.rx = Some(rx),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {} // worker died → culled
                }
            }
        }
        // 2) Install the deepest READY slot the dive has already ARRIVED AT; HOLD every slot it
        //    hasn't reached yet; drop the ones the install supersedes, and dead workers.
        //
        // The clock is the slot's own `target_l2` against the script's current depth. Through
        // beta.37 it was the slot's BLA `dc_max` against the view's — an indirect measure of the
        // same thing, read with the SIGN BACKWARDS. That lag GROWS as the dive descends (a tree
        // built for a target Δ octaves ahead starts at `1 − Δ` and rises one per octave), so
        // `lag < 0.86` meant "not there yet"; the code took it for "window missed" and CULLED. Any
        // time a build finished faster than the dive covered `PREFETCH_OCT`, every result was
        // discarded the moment it landed and the queue instantly rebuilt the same six targets.
        // Field-measured at a short-escaping reference where builds cost <1 ms: **~400 reference
        // builds a second, six threads per frame, ~92 000 in a single 230 s playback.** Comparing
        // depths directly removes the trap and also covers slots with no BLA at all, which the lag
        // form could not time (`NEG_INFINITY`) and therefore also spun on.
        self.ref_prefetch.retain(|slot| slot.rx.is_some() || slot.ready.is_some());
        let queued: Vec<(f64, bool)> =
            self.ref_prefetch.iter().map(|s| (s.target_l2, s.ready.is_some())).collect();
        let mut install: Option<RecomputeResult> = None;
        if let Some(i) = prefetch_reached(cur_l2, &queued) {
            let target = self.ref_prefetch[i].target_l2;
            install = self.ref_prefetch[i].ready.take();
            // Everything at or above this depth is superseded — including still-building slots,
            // whose result would land for a depth the dive has left.
            for slot in self.ref_prefetch.iter().filter(|s| s.target_l2 <= target) {
                if let Some(r) = &slot.ready {
                    bl::emit(0, bl::Kind::RefDropped, r.blinken.0, r.blinken.1, 0.0);
                }
            }
            self.ref_prefetch.retain(|s| s.target_l2 > target);
        }
        if let Some(res) = install {
            if res.prec >= self.viewport.precision {
                if crate::diag::trace_on("ref") {
                    crate::diag::trace(
                        "ref",
                        format!("lookahead install: len={} prec={}", res.orbit_len, res.prec),
                    );
                }
                self.perf.lookahead_installs += 1;
                self.install_recompute(0, res); // seamless swap — no reactive stall
            }
        }
    }

    /// Lookahead step (3): top the queue back up along `traj`, each new slot `PREFETCH_OCT`
    /// octaves past the deepest queued target, up to `slots` slots — priced exactly as
    /// `build_params` will price the frame when the dive gets there.
    fn lookahead_refill(&mut self, traj: &Trajectory, cur_l2: f64, slots: usize) {
        // 3) Top the queue back up (single main view only; a future fractal/julia/dual switch
        //    means a prefetched reference wouldn't match — stop at those segments).
        if self.dual || self.julia_mode {
            return;
        }
        // Only while the tour is actually DIVING. On a hold, a pan, or a back-out there is nothing
        // to prepare — and the queue's housekeeping below is keyed off the CURRENT depth, so as
        // `cur_l2` falls, `max_ahead` sweeps down through the queued targets and culls them, the
        // refill rebuilds the same set for the next chapter's dive, and the pair spins. Measured on
        // the grand tour's back-out chapters: **214 lookahead builds in one second, none installed.**
        // The tour still reaches those depths later; the lookahead re-queues them when it resumes
        // descending, and the reactive path covers everything in between as it always has.
        if traj.l2_at(DIVE_PROBE_S) <= cur_l2 {
            return;
        }
        // Hard backstop on the spawn rate, independent of any reasoning about the queue. Three
        // separate spins have now been traced to this loop; a bound that does not depend on getting
        // the logic right is worth the one line. Legitimate lookahead is one build per install
        // (~2 installs/octave, ~10 octaves/s at the fastest dive phase).
        if self.perf.prefetch_count >= crate::PREFETCH_BUILDS_PER_S {
            return;
        }
        // Cull overshot slots: a slot targeting far past the queue's span can only exist if the
        // tour was re-timed or a target overshot — it would sit "held" for minutes, wasting its
        // queue position while the reactive path fills the gap (exactly the beta.9 field failure:
        // coarse probe steps on an easing tour built slots +46…+293 octaves ahead).
        let max_ahead = cur_l2 + PREFETCH_OCT * (slots as f64 + 1.0) + 1.0;
        self.ref_prefetch.retain(|s| s.target_l2 <= max_ahead);
        while self.ref_prefetch.len() < slots
            && self.ref_prefetch.iter().filter(|s| s.rx.is_some()).count() < PREFETCH_MAX_INFLIGHT
        {
            // Next target: PREFETCH_OCT octaves past the deepest queued target (or the current
            // depth). Find the first script time that reaches it — a coarse scan for a bracket,
            // then BISECTION to the crossing (samples are cheap keyframe interpolation), so the
            // built target sits AT next_l2 rather than wherever a coarse probe step lands (on an
            // easing tour those overshoot by orders of magnitude → far-future dead slots). No
            // bracket ⇒ the tour is slow/at rest/zooming out — nothing to prefetch.
            let deepest = self
                .ref_prefetch
                .iter()
                .map(|s| s.target_l2)
                .fold(cur_l2, f64::max);
            let next_l2 = deepest + PREFETCH_OCT;
            let reaches = |tau: f64| traj.l2_at(tau) >= next_l2;
            let (mut lo, mut hi) = (0.0_f64, f64::NAN);
            for tau in [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0] {
                if reaches(tau) {
                    hi = tau;
                    break;
                }
                lo = tau;
            }
            if !hi.is_finite() {
                break;
            }
            for _ in 0..24 {
                let mid = 0.5 * (lo + hi);
                if reaches(mid) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            let s = traj.at(hi);
            if s.fractal != self.fractal || s.julia || s.dual || s.l2 > traj.horizon_l2() {
                break;
            }
            // Build the FUTURE frame's recompute inputs exactly as `build_params` will when the
            // dive gets there (same precision/iter/caps/BLA dc_max), so the installed result is
            // indistinguishable from a reactive rebuild at that depth.
            let target_l2 = s.l2;
            let mut vp =
                fractadyne_core::Viewport::new(self.viewport.width_px, self.viewport.height_px);
            vp.set_center_log2mag(s.cx, s.cy, target_l2);
            let mag = vp.magnification();
            let mode = self.live_render_mode(self.fractal, false, mag);
            if mode.is_direct() {
                break; // shallow frames rebuild in microseconds — nothing to prefetch
            }
            let l2 = vp.log2_magnification();
            let precision = fractadyne_core::precision_for_octaves(l2.max(0.0).ceil() as u64);
            let eff_iter = if self.render_cfg.auto_iter {
                vp.recommended_max_iter(self.render_cfg.max_iter)
            } else {
                self.render_cfg.max_iter
            };
            let gpu_iter = eff_iter.min(crate::MAX_ITER_LIMIT).min(crate::zoom_iter_cap(l2).max(256));
            let ref_build_iter = gpu_iter.saturating_add(32 * 256).min(crate::MAX_ITER_LIMIT);
            let span = vp.complex_span_fe();
            let scale = vp.gpu_scale();
            let (span_mantissa, delta_exp) = (scale.span_mantissa, scale.delta_exp);
            let bla_will_build = self.bla_eligible(mode, false);
            let do_sa = self.fractal.caps().series_approximation
                && !self.coloring.orbit_stats(mode).blocks_iter_skip()
                && self.render_cfg.series_approx
                && !bla_will_build;
            // Hand the worker the cached orbit for extend/as-is reuse — `try_reuse_reference`
            // re-validates drift/precision against the FUTURE frame and falls back to a fresh pick.
            let vc = &self.ref_cache[0];
            let reuse = match (vc.ref_pt.clone(), vc.orbit_tail.clone()) {
                (Some(point), Some(tail)) if !vc.orbit.is_empty() => Some(ReuseRef {
                    point,
                    prefix: vc.orbit.clone(),
                    tail,
                    prec: vc.orbit_prec,
                }),
                _ => None,
            };
            let bid = bl::next_build_id();
            let inputs = RecomputeInputs {
                origin: "lookahead",
                blinken: (bl::RefRole::Ahead as u32, bid),
                center_bf: [vp.center_x.clone(), vp.center_y.clone()],
                span,
                span_mantissa,
                delta_exp,
                gpu_iter: ref_build_iter,
                // Playback prefetch is by definition mid-motion: keep the short cap so lookahead
                // builds stay cheap and the queue keeps pace with the dive (`live_orbit_cap`'s
                // settled extension happens on the main build once the dive pauses) — but never
                // BELOW the orbit this build would replace on install, or a lookahead whose reuse
                // is refused truncates the live reference (see `live_orbit_cap`).
                orbit_len_cap: live_orbit_cap(true, ref_build_iter, self.ref_cache[0].orbit_len),
                precision,
                julia: false,
                formula: self.fractal.formula_id(),
                custom: self.custom_reference_formula_for(self.fractal),
                // The live view's references carry the masses at any depth (design/masses.md §14).
                masses: self.masses_now(),
                julia_c: self.julia_c,
                do_sa,
                bla_dc_max: bla_will_build
                    .then(|| Self::bla_dc_max(span_mantissa, delta_exp).mul_pow2(1.0)),
                stripe_freq: self.bla_lane_freq(),
                stripe_tail_alpha: self.bla_tail_alpha(),
                trap: self.coloring.trap(),
                outline: self.coloring.outline_for(self.coloring.trap()),
                reuse,
                stop_at: None,
                spawn_orbit_id: self.ref_cache[0].orbit_id,
                nucleus: nucleus_pick_live_enabled(),
            };
            let (tx, rx) = std::sync::mpsc::channel();
            spawn_named("fd-ref-lookahead", move || {
                fractadyne_core::worker_priority::enter_background();
                let _busy = crate::blinken::registry::busy(crate::blinken::registry::Role::Reference);
                let origin = inputs.origin;
                let tag = inputs.blinken;
                let res = recompute_worker(inputs);
                let cost = res.ref_ms + res.series_ms + res.bla_ms;
                if tx.send(res).is_err() {
                    refwaste_log(origin, "DROPPED-prefetch", cost);
                    bl::emit(0, bl::Kind::RefDropped, tag.0, tag.1, 0.0);
                }
            });
            bl::emit(0, bl::Kind::RefLaunch, bl::RefRole::Ahead as u32, bid, target_l2 as f32);
            self.perf.build_count += 1;
            self.perf.prefetch_count += 1;
            self.ref_prefetch.push(RefPrefetchSlot { rx: Some(rx), ready: None, target_l2 });
        }
    }

    /// The INTERACTIVE counterpart of `playback_ref_prefetch`: a hold-Space glide or the autopilot
    /// has no script, but its camera path is closed-form ([`Glide`]), so the same lookahead queue
    /// can build the references the dive is about to need — sized by the zoom-rate slider
    /// (`prefetch_slots_for`). Called once per frame from `update()` BEFORE the draw, so an arrived
    /// slot installs before `build_params` decides whether to rebuild; and by `--divetest`'s glide
    /// mode. `oracle` is `None` whenever nothing predictable is happening, which also CANCELS: the
    /// queue is dropped (in-flight workers finish and are discarded) the first frame the guard
    /// fails — a glide-out coming to rest, a Shift reversal, the autopilot stopping. A running tour
    /// owns the queue; the interactive pump stands aside while one plays.
    pub(crate) fn interactive_ref_prefetch_with(&mut self, oracle: Option<Glide>) {
        let tour_playing = self.playback.is_some();
        let oracle = if tour_playing || self.dual || self.julia_mode || no_prefetch() {
            None
        } else {
            oracle
        };
        let Some(g) = oracle else {
            if self.ref_prefetch_interactive {
                self.ref_prefetch_interactive = false;
                // A tour that started mid-glide owns the queue now (it cleared and refilled it
                // in `advance_playback_core`, before this pump ran) — drop only OUR queue.
                if !tour_playing {
                    self.ref_prefetch.clear();
                }
            }
            return;
        };
        self.ref_prefetch_interactive = true;
        let cur_l2 = self.viewport.log2_magnification();
        self.lookahead_collect_install(cur_l2);
        let slots = prefetch_slots_for(g.oct_per_s());
        self.lookahead_refill(&Trajectory::Glide(g), cur_l2, slots);
    }

    /// The glide the GUI is performing, if any: the hold-Space zoom about the cursor (`target_v` =
    /// the velocity the key is easing toward this frame, 0 once released) or the autopilot's
    /// smooth phase about its goal. `ppp` = egui pixels-per-point (the cursor is in points,
    /// the viewport in device pixels). `None` = nothing to predict (idle, zooming out, autopilot
    /// stepping past `AUTOPILOT_SMOOTH_LOG2`).
    pub(crate) fn interactive_glide_oracle(&self, target_v: f64, ppp: f64) -> Option<Glide> {
        let rate = crate::ZOOM_RATE * self.render_cfg.zoom_rate as f64;
        let (w, h) = (self.viewport.width_px, self.viewport.height_px);
        let (px, py, v0, target_v, horizon_l2) = if self.autopilot.active {
            if self.autopilot.stepping {
                return None;
            }
            // Anchor on the GOAL — the fractal point the dive converges on (the aim eases onto it
            // and the centering pan brings it to the middle), easing from the current speed to the
            // full rate. The real dive eases more slowly and slows through a turn, so it reaches
            // each predicted depth LATER: a prefetch that is early is the safe side (see `Glide`).
            let (tx, ty) = self.autopilot.goal.unwrap_or(self.autopilot.aim);
            (tx * w, ty * h, self.autopilot.speed, rate, self.autopilot.dive_log2)
        } else {
            let v0 = self.pointer.zoom_vel;
            // Zooming IN: the key is held inward, or the glide-out after a release still moves.
            let diving = target_v > 0.0 || (target_v == 0.0 && v0 > 1e-3);
            if !diving {
                return None;
            }
            // Same anchor `draw_central` zooms about: the cursor, in panel-local device pixels.
            let (px, py) = match self.pointer.last_cursor {
                Some(c) if self.central_rect_px[2] > 0 => (
                    c.x as f64 * ppp - self.central_rect_px[0] as f64,
                    c.y as f64 * ppp - self.central_rect_px[1] as f64,
                ),
                _ => (w * 0.5, h * 0.5),
            };
            (px, py, v0, target_v, f64::INFINITY)
        };
        let anchor = self.viewport.pixel_to_complex(px.clamp(0.0, w), py.clamp(0.0, h));
        Some(Glide {
            l2: self.viewport.log2_magnification(),
            center: (self.viewport.center_x.clone(), self.viewport.center_y.clone()),
            anchor,
            v0,
            target_v,
            horizon_l2,
            precision: self.viewport.precision,
            fractal: self.fractal,
        })
    }

    /// Build the NEXT HOLD keyframe's reference at the hold's OWN explicit ask, during the glide.
    ///
    /// The ordinary lookahead queue keeps the short motion cap (`live_orbit_cap(true, ..)` =
    /// `LIVE_REF_CAP`) so its stream of 0.5-octave builds stays cheap — correct for the dive, and
    /// exactly wrong for a deep HOLD with a large per-keyframe `max_iter`: the reference
    /// extension a hold needs (2M → 4M ≈ 25–90 s of bignum at deep precision) could not even
    /// START until the camera arrived and `interacting` dropped, so the hold spent its window
    /// clamped at the previous ask. Measured on the grand-tour gauntlet (livetest, 2026-08-13):
    /// hold-e82 showed a 20.6 s-stale reprojection; hold-e94 rendered 100% capped-black at the
    /// stale 2M orbit while its 3.63M reference was still building — and at capture the trace
    /// showed extensions during the approach returning UNCHANGED in ~5 ms (`n >= max_iter`
    /// against the 256k motion cap; the 2M orbit was grandfathered, never growable mid-glide).
    ///
    /// Up to TWO entries, independent of the queue and its in-flight bound — one READY result
    /// waiting for its window while the NEXT hold's build already runs. With a single slot held
    /// until install, each hold's build could not start until the previous hold was served, so
    /// mid-gauntlet holds (every ~20 tour-seconds, asks growing 500k → 1.2M → 2M) got only the
    /// inter-hold gap of lead where the build needs 8–20 s of wall clock — hold-e72 lost that
    /// race on a livetest re-run (captured at the PREVIOUS ask's 508k clamp, 27.6% black). One
    /// build in flight at a time (a bignum build fans out across cores); install inside the hold
    /// window (the destination center may differ from the current view mid-glide, so installing
    /// early would hand the live path an out-of-view reference); a build that misses its window
    /// is orphaned exactly like a missed queue slot.
    fn playback_hold_prefetch(&mut self, pb: &crate::scripting::Playback, e: f64) {
        const LN_2: f64 = std::f64::consts::LN_2;
        // Poll every entry, install the one whose window the clock is inside, drop expired ones.
        let mut entries = std::mem::take(&mut self.hold_prefetch);
        let mut install: Option<RecomputeResult> = None;
        entries.retain_mut(|hp| {
            if let Some(rx) = hp.slot.rx.take() {
                match rx.try_recv() {
                    Ok(res) => hp.slot.ready = Some(res),
                    Err(std::sync::mpsc::TryRecvError::Empty) => hp.slot.rx = Some(rx),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {} // worker died → culled
                }
            }
            if e > hp.until {
                // Window passed unserved — the reactive path at the (already past) hold covered
                // what it could.
                return false;
            }
            if hp.slot.ready.is_some() && e >= hp.at && install.is_none() {
                let res = hp.slot.ready.take().unwrap();
                if crate::diag::trace_on("ref") {
                    crate::diag::trace(
                        "ref",
                        format!(
                            "hold-prefetch install: len={} prec={} (window {:.1}..{:.1}s)",
                            res.orbit_len, res.prec, hp.at, hp.until
                        ),
                    );
                }
                install = Some(res);
                return false;
            }
            hp.slot.ready.is_some() || hp.slot.rx.is_some()
        });
        self.hold_prefetch = entries;
        if let Some(res) = install {
            if res.prec >= self.viewport.precision {
                self.install_recompute(0, res);
            }
        }
        // Spawn the next build: at most 3 entries (up to two READY results waiting for their
        // windows + one building), only one BUILDING at a time, never a duplicate of a hold
        // already covered. Two was one window too tight: the next build could not start until
        // the previous hold INSTALLED, so a deep mid-gauntlet build (e72: ~52 s wall) raced the
        // checkpoint against the oracle renders' all-core reference scoring and lost by seconds
        // — deterministically, twice, at 27.6% black on the full livetest.
        if self.dual
            || self.julia_mode
            || self.hold_prefetch.len() >= 3
            || self.hold_prefetch.iter().any(|h| h.slot.rx.is_some())
        {
            return;
        }
        // The next hold NOT already covered: search past the latest covered window.
        let from = self
            .hold_prefetch
            .iter()
            .map(|h| h.until)
            .fold(e, f64::max);
        let Some((at, until)) = pb.next_hold_after(from) else { return };
        if at - e > HOLD_PREFETCH_LEAD_S {
            return;
        }
        let s = pb.sample((at + 1e-3).min(pb.total));
        if s.fractal != self.fractal || s.julia || s.dual {
            return;
        }
        // Only holds with an EXPLICIT per-keyframe ask past the motion cap need this: auto-iter
        // holds climb via the boost (extensions amortized), and asks under the cap are what the
        // ordinary lookahead already builds.
        let Some(ask) = s.max_iter else { return };
        let ref_build_iter = ask.saturating_add(32 * 256).min(crate::MAX_ITER_LIMIT);
        if ref_build_iter <= crate::LIVE_REF_CAP {
            return;
        }
        // Nothing to gain when the cache already serves the ask (or escaped below it — complete
        // references are final; pixels past the escape rebase). A READY-but-uninstalled entry
        // counts as prospective cache.
        let best_ready = self
            .hold_prefetch
            .iter()
            .filter_map(|h| h.slot.ready.as_ref())
            .max_by_key(|r| r.orbit_len);
        let have_len = best_ready.map(|r| r.orbit_len).unwrap_or(0).max(self.ref_cache[0].orbit_len);
        let vc = &self.ref_cache[0];
        let needed = vc.ref_pt.is_none()
            || (vc.partial && ref_build_iter.min(orbit_len_cap()) > have_len);
        if !needed {
            return;
        }
        let target_l2 = s.logmag / LN_2;
        let mut vp = fractadyne_core::Viewport::new(self.viewport.width_px, self.viewport.height_px);
        vp.set_center_log2mag(s.cx, s.cy, target_l2);
        let mag = vp.magnification();
        let mode = self.live_render_mode(self.fractal, false, mag);
        if mode.is_direct() {
            return;
        }
        let l2 = vp.log2_magnification();
        let precision = fractadyne_core::precision_for_octaves(l2.max(0.0).ceil() as u64);
        let span = vp.complex_span_fe();
        let scale = vp.gpu_scale();
        let (span_mantissa, delta_exp) = (scale.span_mantissa, scale.delta_exp);
        let bla_will_build = self.bla_eligible(mode, false);
        let do_sa = self.fractal.caps().series_approximation
            && !self.coloring.orbit_stats(mode).blocks_iter_skip()
            && self.render_cfg.series_approx
            && !bla_will_build;
        // Seed the extension from the LONGEST orbit available — a ready-but-uninstalled entry
        // beats the cache (e.g. e82's 2M build seeding from e72's ready 1.2M instead of redoing
        // the 508k→1.2M stretch from the installed cache).
        let seed_ready = self
            .hold_prefetch
            .iter()
            .filter_map(|h| h.slot.ready.as_ref())
            .filter(|r| r.orbit_len > vc.orbit_len)
            .max_by_key(|r| r.orbit_len);
        let reuse = if let Some(r) = seed_ready {
            r.orbit_tail.clone().map(|tail| ReuseRef {
                point: r.rp.clone(),
                prefix: r.orbit.clone(),
                tail,
                prec: r.prec,
            })
        } else {
            match (vc.ref_pt.clone(), vc.orbit_tail.clone()) {
                (Some(point), Some(tail)) if !vc.orbit.is_empty() => Some(ReuseRef {
                    point,
                    prefix: vc.orbit.clone(),
                    tail,
                    prec: vc.orbit_prec,
                }),
                _ => None,
            }
        };
        let bid = bl::next_build_id();
        let inputs = RecomputeInputs {
            origin: "hold",
            blinken: (bl::RefRole::Hold as u32, bid),
            center_bf: [vp.center_x.clone(), vp.center_y.clone()],
            span,
            span_mantissa,
            delta_exp,
            gpu_iter: ref_build_iter,
            // SETTLED semantics — the whole point: the hold's ask, not the motion cap.
            orbit_len_cap: live_orbit_cap(false, ref_build_iter, self.ref_cache[0].orbit_len),
            precision,
            julia: false,
            formula: self.fractal.formula_id(),
            custom: self.custom_reference_formula_for(self.fractal),
            // The live view's references carry the masses at any depth (design/masses.md §14).
            masses: self.masses_now(),
            julia_c: self.julia_c,
            do_sa,
            bla_dc_max: bla_will_build
                .then(|| Self::bla_dc_max(span_mantissa, delta_exp).mul_pow2(1.0)),
            stripe_freq: self.bla_lane_freq(),
            stripe_tail_alpha: self.bla_tail_alpha(),
            trap: self.coloring.trap(),
                outline: self.coloring.outline_for(self.coloring.trap()),
            reuse,
            stop_at: None,
            spawn_orbit_id: self.ref_cache[0].orbit_id,
            nucleus: nucleus_pick_live_enabled(),
        };
        if crate::diag::trace_on("ref") {
            crate::diag::trace(
                "ref",
                format!(
                    "hold-prefetch spawn: ask={ask} (build {ref_build_iter}) for hold at {at:.1}s \
                     (e={e:.1}, target 2^{target_l2:.0})"
                ),
            );
        }
        let (tx, rx) = std::sync::mpsc::channel();
        spawn_named("fd-ref-hold", move || {
            fractadyne_core::worker_priority::enter_background();
            let _busy = crate::blinken::registry::busy(crate::blinken::registry::Role::Reference);
            let origin = inputs.origin;
            let tag = inputs.blinken;
            let res = recompute_worker(inputs);
            let cost = res.ref_ms + res.series_ms + res.bla_ms;
            if tx.send(res).is_err() {
                refwaste_log(origin, "DROPPED-prefetch", cost);
                if tag.0 != bl::NO_PANEL_ROLE {
                    bl::emit(0, bl::Kind::RefDropped, tag.0, tag.1, 0.0);
                }
            }
        });
        bl::emit(0, bl::Kind::RefLaunch, bl::RefRole::Hold as u32, bid, target_l2 as f32);
        self.perf.build_count += 1;
        self.hold_prefetch.push(HoldPrefetch {
            at,
            until,
            slot: RefPrefetchSlot { rx: Some(rx), ready: None, target_l2 },
        });
    }

    /// Is a hold-prefetch reference still IN FLIGHT for the hold containing tour-time `t`? The
    /// pacer holds the clock at such a hold: an in-flight entry is a live progress signal (its
    /// worker dying culls it on the next poll), so waiting is bounded and the alternative —
    /// walking through the hold and capturing/showing the PREVIOUS ask's clamped render — is the
    /// intermittent hold-e72 livetest failure (27.6% black whenever the ~52 s extension lost its
    /// race against the oracle renders' CPU).
    pub(crate) fn hold_prefetch_pending_for(&self, t: f64) -> bool {
        self.hold_prefetch.iter().any(|h| t >= h.at && t <= h.until)
    }

    /// Pick a reference point and compute its high-precision orbit for the current
    /// formula, arranging `Z₀`/`c` for Mandelbrot vs Julia mode. Returns the orbit,
    /// its length, and the chosen reference point (for the δ-offset).
    pub(crate) fn compute_reference(
        &self,
        center_bf: &[fractadyne_core::BigFloat; 2],
        span: (fractadyne_core::FloatExp, fractadyne_core::FloatExp),
        eff_iter: u32,
        precision: usize,
        julia: bool,
        ref_override: Option<[fractadyne_core::BigFloat; 2]>,
    ) -> (
        std::sync::Arc<Vec<[f32; 4]>>,
        u32,
        [fractadyne_core::BigFloat; 2],
        // With the masses' momentum, the reference's V samples (design/masses.md §17); else empty.
        std::sync::Arc<Vec<[f32; 4]>>,
    ) {
        let formula = self.fractal.formula_id();
        let (jcx, jcy) = self.julia_c;
        // A correct perturbation render is invariant to which valid in-view reference is
        // used; `ref_override` lets the validator force a specific reference (Phase 1.2).
        let rp = ref_override.unwrap_or_else(|| {
            fractadyne_core::best_reference(
                center_bf,
                [span.0, span.1],
                formula,
                julia,
                [jcx, jcy],
                eff_iter,
                precision,
            )
        });
        let zero = fractadyne_core::BigFloat::from_f64(0.0, precision);
        let (z0x, z0y, cx0, cy0) = if julia {
            (
                rp[0].clone(),
                rp[1].clone(),
                fractadyne_core::BigFloat::from_f64(jcx, precision),
                fractadyne_core::BigFloat::from_f64(jcy, precision),
            )
        } else {
            (zero.clone(), zero, rp[0].clone(), rp[1].clone())
        };
        // With masses, their orbit: a correction pass's pixels take the masses' term at every step,
        // so the reference they are perturbed from must too (design/masses.md §16 item 5), and with
        // their momentum its velocity (§17).
        let (o, l, v) = match self.masses_now() {
            Some(m) => {
                let (o, l, _, v, trace) = fractadyne_core::reference_orbit_masses_ovt(
                    &z0x, &z0y, &cx0, &cy0, formula, &m, eff_iter, precision, julia,
                );
                let v = fractadyne_gpu::masses_after_orbit(&o, v, &m, &trace);
                (o, l, v)
            }
            None => {
                let (o, l) = fractadyne_core::reference_orbit(
                    &z0x, &z0y, &cx0, &cy0, formula, eff_iter, precision,
                );
                (o, l, Vec::new())
            }
        };
        (std::sync::Arc::new(o), l, rp, std::sync::Arc::new(v))
    }

    /// Assemble an export request's reference fields by BORROWING the live view's resident
    /// reference, plus the iteration ceiling that reference can honestly support. `None` when the
    /// cache cannot serve this view, and the caller must build a fresh one.
    ///
    /// Everything here is a clone of an `Arc` or a small subtraction — no orbit build, no candidate
    /// scan, no BLA build. That is the entire point: this is what makes the autopilot probe cost
    /// nothing instead of a full bignum reference per evaluation.
    ///
    /// The rules below are the LIVE path's rules, deliberately, not simplified versions of them:
    ///
    /// - ⚠**The truncation clamp is `partial`-only.** A `partial` reference stopped at a cap
    ///   without escaping, so a pixel iterating past `orbit_len` rebases past the end of it into
    ///   df32-inaccurate territory and speckles. An ESCAPED-short reference must NOT be clamped:
    ///   those pixels escape rather than rebase, and clamping them collapses every late-escaping
    ///   BOUNDARY pixel to interior — a hard black border with no filament detail, which for the
    ///   probe would read as a huge fake `touches_interior` bonus exactly where it steers.
    /// - ⚠**BLA is speed, never correctness**, so a stale tree is DROPPED rather than rebuilt
    ///   (rebuilding is the cost we came here to avoid). Same staleness tests as the live path: a
    ///   tree built for this orbit, for a `dc_max` at least as large as this view needs, and — when
    ///   the active coloring bakes a parameter into the aggregate lane — for the current parameter.
    /// - SA is carried while this view is inside the radius its build validated it for
    ///   ([`series_fits`]): a dived-in view is, and a wider one is refused it, as the live frame is
    ///   ([`Self::drop_series_past_radius`]).
    fn live_ref_fields(
        &self,
        vp: &Viewport,
        julia: bool,
        eff_iter: u32,
        delta_exp: i32,
        precision: usize,
    ) -> Option<(RefFields, u32)> {
        let vi = (self.dual && julia) as usize;
        let vc = &self.ref_cache[vi];
        let rp = vc.ref_pt.as_ref()?;
        if vc.orbit_len == 0 || vc.orbit.is_empty() {
            return None; // cold start: nothing resident to borrow
        }
        // Nor one built for other values or masses than the view has now (`RefCache::ref_values`):
        // a frame drops such a reference before it draws (`drop_refs_of_other_values`), but an export
        // can be asked between a change and the next frame.
        if vc.ref_values != self.custom_reference_key() {
            return None;
        }
        // Same clamp the live renderer applies to its own dispatch — see the note above.
        let max_iter = partial_ref_cap(vc.partial, eff_iter, vc.orbit_len);
        if max_iter == 0 {
            return None;
        }
        let dx = fractadyne_core::ref_offset_mantissa(&vp.center_x, &rp[0], delta_exp, precision);
        let dy = fractadyne_core::ref_offset_mantissa(&vp.center_y, &rp[1], delta_exp, precision);
        // Keep the cached tree only while it is valid for THIS view; otherwise render without one.
        // The tree's lanes, which only floatexp builds: floatexp's statistics (B3).
        let aux_stale = aux_lanes_stale(
            self.coloring.orbit_stats(RenderMode::Floatexp),
            self.bla_lane_freq() as f32,
            self.bla_tail_alpha(),
            self.coloring.trap(),
            vc,
        );
        let need_log2 = Self::bla_dc_max(vp.gpu_scale().span_mantissa, delta_exp).log2();
        let bla_ok = !vc.bla.is_empty()
            && vc.bla_id == vc.orbit_id
            && need_log2 <= vc.bla_dc_max_log2 + 1.0e-6
            && !aux_stale;
        let (bla, bla_on) = if bla_ok {
            (vc.bla.clone(), 1)
        } else {
            (std::sync::Arc::new(Vec::new()), 0)
        };
        let sa_fits = vc.sa.skip == 0 || {
            let centre = [vp.center_x.clone(), vp.center_y.clone()];
            series_fits(vc.sa_log2_dc, series_log2_dc(&centre, rp, delta_exp, precision, vp.gpu_scale().span_mantissa))
        };
        Some((
            RefFields {
                ref_offset: RefOffset::from_df32(dx, dy),
                orbit: vc.orbit.clone(),
                orbit_len: vc.orbit_len,
                crit: vc.crit.clone(),
                sa: if sa_fits && self.shape_series_ok(vc.sa.skip, vc.sa_shape_ok) {
                    vc.sa
                } else {
                    fractadyne_core::SeriesSkip::NONE
                },
                rn: vc.rn,
                rn_bla: std::sync::Arc::new(Vec::new()),
                bla,
                bla_on,
                masses_v: vc.masses_v.clone(),
            },
            max_iter,
        ))
    }

    /// Build the BLA tree (GPU-flattened) for a Mandelbrot deep view, or `None` when BLA
    /// doesn't apply (disabled, not floatexp/Mandelbrot/non-Julia, or an aux coloring method
    /// that BLA would skip). `dx`/`dy` are the reference-offset mantissas and `span_mantissa`
    /// the view span — both scaled by `2^delta_exp` — used for the worst-case `|δc|`.
    /// Whether BLA applies to this render (deep floatexp `z^d + c`, non-Julia, non-aux coloring).
    fn bla_eligible(&self, mode: RenderMode, julia: bool) -> bool {
        // Accumulated statistics block iteration-skipping — EXCEPT those whose per-BLA-node
        // aggregate is folded on each skip (GPU-validated: the fold render matches the full render),
        // which ride BLA at full speed instead of paying full floatexp iterations, and the final
        // angle, read off the final z, which BLA keeps (coloring plan B8: measured within a nudge of
        // a thousandth of a pixel in every floatexp view of the coloring matrix).
        let orbit_stats = self.coloring.orbit_stats(mode);
        // Statistics with a GPU-validated BLA-skip fold: orbit-trap (all trap types — the `agg_trap`
        // lane is built for the live trap), triangle-inequality (reference-intrinsic aggregate),
        // and stripe-average (Σ stripe terms — freq-specific). The trap-type/frequency the aggregate
        // was built with is tracked so the tree rebuilds when the slider changes (see build_params).
        self.render_cfg.use_bla
            && mode.is_floatexp()
            && !julia
            && self.fractal.caps().bla
            && orbit_stats.rides_bla()
    }

    /// The series approximation view `vi`'s live frames apply: the reference's own, when the view
    /// runs the series (`do_sa`) or the reference is a SHORT ESCAPER — the deep-exterior case a BLA
    /// view runs it for anyway (`sa_short_escaper`: it seeds δz past an early-iteration glitch) —
    /// else none.
    ///
    /// ⭐Decided by the REFERENCE: from the ask it was built for (`orbit_iter`), as `finish_reference`
    /// decided whether to compute the series at all, not from this frame's ask. The live rule read
    /// the frame's `ref_build_iter`, which falls with the depth on a zoom out — crash-1792627197
    /// (2026-10-21), a Home glide from 2^248: the escaped 298,416-sample reference carried a
    /// 298,404-iteration skip, the moving ask fell below twice the orbit (592,562 → 490,875), the
    /// rule dropped the skip, and every pixel went from ~70 iterations to ~300,000 in one pass sized
    /// on the skip's budget. A per-frame check could only ever turn the series OFF (a reference
    /// built without it carries none) and the series stays valid at any ask (`shader_series`
    /// handles an ask below the skip), so it bought nothing but the flip.
    ///
    /// ⚠Valid at any ASK, not at any RADIUS: a view wider than the one its build validated it for
    /// is refused it before this is asked ([`Self::drop_series_past_radius`]), and the flip that
    /// makes is caught by [`series_collapse`] like any other.
    pub(crate) fn live_series(&self, vi: usize, mode: RenderMode, julia: bool, do_sa: bool) -> fractadyne_core::SeriesSkip {
        let rc = &self.ref_cache[vi];
        let short_escaper = self.bla_eligible(mode, julia)
            && self.fractal.caps().series_approximation
            && !rc.partial
            && short_escaper_ask(rc.orbit_len, rc.orbit_iter);
        if (do_sa || short_escaper) && self.shape_series_ok(rc.sa.skip, rc.sa_shape_ok) {
            rc.sa
        } else {
            fractadyne_core::SeriesSkip::NONE
        }
    }

    /// Whether a series of `skip` may seed this frame: any, unless the frame accumulates the orbit's
    /// shape, whose prefix fold holds only while every pixel stays within a BLA step's radius of the
    /// reference (`fractadyne_core::shape_series_cap`; `shape_ok`, `RefCache::sa_shape_ok`): a
    /// reference built for another method can carry a longer one, which the frame then goes without
    /// (BLA alone) until the next build.
    pub(crate) fn shape_series_ok(&self, skip: u32, shape_ok: bool) -> bool {
        skip == 0 || self.coloring.color_method != crate::ColorMethod::OrbitShape || shape_ok
    }

    /// ⭐THE SERIES RADIUS. Drops view `vi`'s series when this view (`centre`, `span_mantissa` ×
    /// 2^`delta_exp`) asks more of it than its build validated ([`series_fits`]), and says whether
    /// it did. A series is walked for one radius (`sa_log2_max_dc`: the reference's offset plus the
    /// half-diagonal) and travels with its reference; the BLA tree is rebuilt when a zoom-out
    /// outgrows it, but nothing re-checked the series, and one rebuild at a time cannot keep up with
    /// a fast zoom-out at depth (~1.1 s a reference at 2^1663: 40 octaves of a Home glide).
    ///
    /// 2026-10-26, the Home glide from 2^1663 on the RTX 3080 (nvlddmkm 153): every frame applied
    /// the 2^1663 series (skip 115,914 of 116,901) to views up to 38 octaves wider. Outside its
    /// radius the seed is wrong: every pixel escaped, each walk read 0.9 ms for 3.46e10 nominal
    /// steps, and the budget sat at its ceiling on a picture that was wrong. Near 2^1625 one
    /// 68,758-iteration tail pass on that budget ran past a second, and the device was lost 3 s
    /// later. The share the budget was measured on never moved (the series never left), so
    /// [`series_collapse`] could not see it. Dropped, the series' share
    /// jumps and the collapse holds this frame and sends the budget back to the bootstrap, where
    /// the honest readings re-climb it. A fresh series comes with the next reference (the zoom-out
    /// rebuild, `bla_out_of_range`) or, for the same orbit, through its no-op install.
    fn drop_series_past_radius(
        &mut self,
        vi: usize,
        centre: &[fractadyne_core::BigFloat; 2],
        delta_exp: i32,
        precision: usize,
        span_mantissa: fractadyne_core::SpanMantissa,
    ) -> bool {
        let vc = &self.ref_cache[vi];
        let Some(rp) = vc.ref_pt.as_ref().filter(|_| vc.sa.skip > 0) else {
            return false;
        };
        let asks = series_log2_dc(centre, rp, delta_exp, precision, span_mantissa);
        let (skip, built) = (vc.sa.skip, vc.sa_log2_dc);
        if series_fits(built, asks) {
            return false;
        }
        let vc = &mut self.ref_cache[vi];
        vc.sa = fractadyne_core::SeriesSkip::NONE;
        vc.sa_log2_dc = f64::NEG_INFINITY;
        let n = &mut self.perf.series_drops[vi.min(1)];
        *n += 1;
        let line = format!(
            "series past its radius v{vi}: skip {skip} validated to |δc| 2^{built:.2}, this view asks 2^{asks:.2} \
             ({:+.2} octaves) — dropped (drop {n} this session)",
            asks - built,
        );
        if n.is_power_of_two() {
            crate::diag::log_line("render", &line);
        } else if crate::diag::trace_on("ref") {
            crate::diag::trace("ref", line);
        }
        true
    }

    /// A [`series_collapse`] on view `vi`: its budget becomes unmeasured, as at an arithmetic-mode
    /// switch (the pacer's memory and the moving scale with it), and `share` becomes the regime the
    /// next readings measure. Always logged: a collapse is a near miss of the lethal band.
    fn series_collapse_reset(&mut self, vi: usize, share: f32, skip: u32) {
        let vb = vi.min(1);
        let (cur, was) = (self.perf.fe_budget[vb], self.perf.series_share[vb]);
        let skip_was = was.map_or(self.perf.last_sa_skip_v[vb], |(_, s)| s);
        self.perf.fe_budget[vb] = 0;
        self.perf.fe_budget_ok[vb] = false; // tiling re-arms once re-converged
        self.perf.motion_step_last[vb] = 0;
        self.perf.motion_work_last[vb] = 0;
        self.reset_moving_scale(vb);
        self.perf.pin_frames_last[vb] = 0;
        self.perf.series_share[vb] = Some((share, skip));
        crate::diag::log_line(
            "render",
            &format!(
                "series collapse v{vi}: skip {skip_was} → {skip}, the pixels' share of the iterations {:.2e} → {share:.2e} \
                 — budget {:.3e} → unmeasured (bootstrap {:.3e}); this frame holds",
                was.map_or(0.0, |(s, _)| s),
                cur as f64,
                self.perf.bootstrap_steps(vb) as f64,
            ),
        );
    }

    /// Conservative worst-case `|δc|` (absolute, `·2^delta_exp`) for any pixel a reference serves:
    /// the view half-diagonal plus the drift the reference stays valid over (recomputed past ~1.5
    /// spans). Deliberately **independent of the current center offset**, so the BLA tree built
    /// with it is valid for every pixel across pans within one reference — letting it be cached per
    /// `orbit_id` instead of rebuilt each frame. A larger `dc_max` only shrinks the skip radii
    /// (safer, never wrong); the few skips lost vs. a per-frame-tight bound are bought back many
    /// times over by not rebuilding the tree every frame.
    pub(crate) fn bla_dc_max(span_mantissa: fractadyne_core::SpanMantissa, delta_exp: i32) -> fractadyne_core::FloatExp {
        let diag = (span_mantissa.x * span_mantissa.x + span_mantissa.y * span_mantissa.y).sqrt();
        fractadyne_core::FloatExp::from_f64((2.5 * diag).max(1e-300)).mul_pow2(delta_exp as f64)
    }

    /// Build the BLA tree (GPU-packed) for a reference orbit + worst-case `|δc|`. `None` if BLA
    /// produced no usable levels. Eligibility (`bla_eligible`) is the caller's gate.
    fn build_bla(
        &self,
        orbit: &[[f32; 4]],
        dc_max: fractadyne_core::FloatExp,
    ) -> Option<std::sync::Arc<Vec<[f32; 4]>>> {
        // None with the masses' momentum (design/masses.md §17): its state is four-dimensional, and its
        // V samples go where a tree would (`RefCache::masses_v`).
        if self.masses_now().is_some_and(|m| m.momentum() != 0.0) {
            return None;
        }
        let formula = self.fractal.formula_id();
        let power = fractadyne_core::formula::power(formula);
        let eps = crate::tunables::cost().bla_eps;
        let aux = aux_agg_from_orbit(
            orbit,
            self.bla_lane_freq(),
            self.bla_tail_alpha(),
            self.coloring.trap(),
            self.coloring.outline_for(self.coloring.trap()),
            power,
        );
        // With masses, their step's tree (design/masses.md §16): the cached reference is theirs (one
        // for other values is dropped before a frame draws, `drop_refs_of_other_values`), and so is
        // its orbit id, which the tree's cache is keyed on.
        let tree = match self.masses_now() {
            Some(m) => fractadyne_core::bla_tree_masses_gpu(orbit, dc_max, eps, aux, formula, &m),
            None => fractadyne_core::bla_tree_gpu(orbit, dc_max, eps, aux, formula),
        };
        if tree.is_empty() {
            return None;
        }
        Some(std::sync::Arc::new(tree))
    }
}

// ================================================================================================
// impl FractadyneApp - offline/export render requests
// ================================================================================================

impl FractadyneApp {

    /// Owned, `Send` inputs for the reference recompute of an **export** view (single view or one
    /// panel of the dual). Mirrors the live path's `RecomputeInputs`, but with export-appropriate
    /// choices: the orbit is built to exactly `eff_iter` (no live-style spare headroom), and the BLA
    /// `dc_max` is the per-frame-tight bound (no `×2` pan-reuse margin). `None` for the direct path
    /// (`mode == 1`), which iterates from 0 with no reference. Series approximation applies to the
    /// holomorphic polynomial families (Mandelbrot / Multibrot 3-8) with a non-aux coloring method.
    #[allow(clippy::too_many_arguments)] // REFACTOR-PLAN Phase 2/4: fold into a reference-inputs struct
    /// What an export reference's BLA tree folds into its aggregate lanes now ([`BlaAux`]).
    pub(crate) fn bla_aux(&self) -> BlaAux {
        BlaAux {
            stripe_freq: self.bla_lane_freq(),
            stripe_tail_alpha: self.bla_tail_alpha(),
            trap: self.coloring.trap(),
        }
    }

    fn export_reference_inputs(
        &self,
        vp: &Viewport,
        julia: bool,
        mode: RenderMode,
        eff_iter: u32,
        precision: usize,
        span_mantissa: fractadyne_core::SpanMantissa,
        delta_exp: i32,
    ) -> RecomputeInputs {
        let bla_dc_max = self
            .bla_eligible(mode, julia)
            .then(|| Self::bla_dc_max(span_mantissa, delta_exp));
        // BLA subsumes SA: when a BLA tree is built for this render it skips the same initial
        // iterations the series seed would (measured: gpu-it 22→27 ms at 1e1105×), while the SA
        // coefficient pass is the DOMINANT deep build cost (~9.4 s of a ~10.8 s build at 1e1105×,
        // ~8× the whole build). So compute SA only when no BLA tree will exist for this view
        // (df32-pert mode 0, Multibrot, BLA off/aux-gated) — there it remains the only skip.
        let do_sa = (!mode.is_direct())
            && !julia
            && self.fractal.caps().series_approximation
            && !self.coloring.orbit_stats(mode).blocks_iter_skip()
            && self.render_cfg.series_approx
            && bla_dc_max.is_none();
        let aux = self.bla_aux();
        RecomputeInputs {
            origin: "export",
            blinken: (bl::NO_PANEL_ROLE, 0),
            center_bf: [vp.center_x.clone(), vp.center_y.clone()],
            span: vp.complex_span_fe(),
            span_mantissa,
            delta_exp,
            gpu_iter: eff_iter,
            orbit_len_cap: u32::MAX, // export: full appetite (only the device buffer bounds it)
            precision,
            julia,
            formula: self.fractal.formula_id(),
            custom: self.custom_reference_formula_for(self.fractal),
            masses: self.masses_now(),
            julia_c: self.julia_c,
            do_sa,
            bla_dc_max,
            stripe_freq: aux.stripe_freq,
            stripe_tail_alpha: aux.stripe_tail_alpha,
            trap: aux.trap,
            outline: self.coloring.outline_for(aux.trap),
            // ⭐⭐**MEASURED, and deliberately left OFF.** A GUI export could hand the worker the
            // live view's resident reference and EXTEND it instead of picking and building a
            // fresh one — `try_reuse_reference` does exactly that for the live path, and the
            // saving looked large because `pick_reference` is documented as ~7 s of a ~15 s
            // extreme-depth render.
            //
            // It is not, for an export. Measured by the `RefReuse` selftest case on a 200k-iter
            // orbit: **175 ms fresh vs 159 ms extend at 1e30x, 218 vs 195 at 1e100x** — about a
            // tenth of the REFERENCE build, which is itself a fraction of an export. The pick is
            // the only part reuse skips, and next to iterating 180,000 bignum steps it is small;
            // the 7-of-15-seconds case is one where the pick dominates, not a deep export.
            //
            // ⚠A fresh build is also the SIMPLER contract: an export then depends on nothing but
            // its own request, so a GUI export and a headless `--render` of the same location
            // cannot diverge. Buying ~10% of one phase is not worth giving that up.
            //
            // ⭐The plumbing and the gate both exist, so flipping this is a one-line experiment
            // with a check standing under it — see `selfcheck_reference_reuse`.
            reuse: None,
            stop_at: None,
            spawn_orbit_id: 0, // export never installs into a live cache
            nucleus: nucleus_pick_enabled(),
        }
    }

    /// Can the LIVE view lend its reference orbit for `vp`, right now, with no bignum work?
    ///
    /// ⭐Asks by CALLING `live_ref_fields`, the same function `build_export_request` will call,
    /// rather than by re-deriving its preconditions — a cheaper copy of that test would
    /// eventually disagree with it, and the failure mode is the one below.
    pub(crate) fn live_ref_can_serve(&self, vp: &Viewport, julia: bool) -> bool {
        let eff_iter = self.export_eff_iter(vp, julia);
        let delta_exp = vp.gpu_scale().delta_exp;
        self.live_ref_fields(vp, julia, eff_iter, delta_exp, vp.precision)
            .is_some()
    }

    /// Render the current view small, as a base64 PNG for embedding in a saved view.
    ///
    /// ⭐**Why a `.fdn` wants a picture.** A folder of deep locations is a folder of coordinate
    /// files that look identical; with a thumbnail the same folder becomes a catalog.
    ///
    /// ⛔⭐⭐**IT MUST NEVER BUILD A REFERENCE ORBIT.** The first version called
    /// `current_export_request_for`, which builds a FRESH one synchronously on the UI thread.
    /// At shallow depth that is milliseconds and invisible. At 9.98e60205× with 2,000,000
    /// iterations it is minutes of arbitrary-precision arithmetic, and the app goes
    /// "(Not Responding)" the moment you press Save .fdn — reported from a real session, and
    /// the deeper the view the more certain the hang, which is exactly backwards from where a
    /// user most wants their location saved.
    ///
    /// ⭐So it BORROWS the live view's already-resident orbit (`RefSource::Live`) — no bignum at
    /// all — and returns `None` rather than falling back to building one. ⚠⚠That fallback is
    /// inside `build_export_request` and is silent, so the guard has to happen BEFORE the call:
    /// `RefSource::Live` degrades to a fresh build when the cache cannot serve it.
    ///
    /// ⚠Unlike the Misiurewicz explorer's tiles, this KEEPS the live normalization. That code
    /// documents why a FOREIGN view must not wear the live palette mapping — but this is not a
    /// foreign view, it is the view itself, and the thumbnail's job is to look like the screen.
    pub(crate) fn render_view_thumbnail(
        &self,
        dev: &eframe::wgpu::Device,
        q: &eframe::wgpu::Queue,
    ) -> Option<String> {
        use std::sync::atomic::{AtomicBool, AtomicU32};
        let vp = self.viewport.clone();
        let julia = self.julia_mode;
        // Direct mode needs no reference at all; perturbation modes need one we can borrow.
        let mode = self.render_mode(self.fractal, julia, vp.magnification());
        if !mode.is_direct() && !self.live_ref_can_serve(&vp, julia) {
            crate::diag::log_line(
                "view",
                "thumbnail skipped: no resident reference to borrow, and building one here \
                 would freeze the UI",
            );
            return None;
        }
        let mut req = self.build_export_request(&vp, julia, RefSource::Live);
        req.width = crate::VIEW_THUMB_W;
        req.height = crate::VIEW_THUMB_H;
        // ⭐Supersampled: at 128×96 a deep view is mostly filigree, and one sample per texel
        // turns it into noise that is both uglier and (being noise) markedly larger as a PNG.
        req.ss = 2;
        let (sx, sy) = crate::contain_span(
            req.span_mantissa.x,
            req.span_mantissa.y,
            crate::VIEW_THUMB_W as f64,
            crate::VIEW_THUMB_H as f64,
        );
        req.span_mantissa = fractadyne_core::SpanMantissa::new(sx, sy);
        let progress = AtomicU32::new(0);
        let cancel = AtomicBool::new(false);
        let res = fractadyne_gpu::render_export(dev, q, &req, &progress, &cancel).ok()?;
        // ⚠`to_srgb8`, NOT `to_srgb8_dithered`. The dither exists to hide banding in a big
        // export; here it is per-pixel noise PNG cannot compress, and measured it made the
        // encoded thumbnail LARGER THAN RAW RGB.
        let bytes = fractadyne_export::to_srgb8(&res.pixels);
        let png = fractadyne_export::encode_png_rgba8(res.width, res.height, &bytes).ok()?;
        // ⚠A thumbnail that would dominate the file it rides in is not worth carrying.
        if png.len() > crate::VIEW_THUMB_MAX_BYTES {
            crate::diag::log_line(
                "view",
                &format!(
                    "thumbnail dropped: {} bytes exceeds the {}-byte cap",
                    png.len(),
                    crate::VIEW_THUMB_MAX_BYTES
                ),
            );
            return None;
        }
        Some(fractadyne_text::base64::encode(&png))
    }

    /// The reference-recompute inputs for an export view, or `None` for the direct path (`mode == 1`,
    /// no reference). Computes `mode` / `eff_iter` / `precision` / scale exactly as
    /// The auto-iter zoom cap for exports, scaled by the view's live adaptive `iter_boost`: a GUI
    /// export of a view whose live budget was raised (near-Misiurewicz dense fields escape past
    /// the cap's 256/octave slope — a capped export renders them interior-black, the "black
    /// export" of the 1.7e55× spar view) gets at least the iterations the SCREEN resolved.
    /// Headless CLI runs never adapt (boost stays 1.0), so `--render`/tour/corpus semantics are
    /// unchanged; still bounded by `recommended_max_iter`'s appetite at the call sites.
    fn export_auto_iter_cap(&self, log2mag: f64, julia: bool) -> u32 {
        // A TOUR render has no on-screen view to match, and no live probe ever runs, so the boost
        // stays 1.0 and this "match the screen" cap collapses to the bare `zoom_iter_cap` — the
        // very under-budget the live probe exists to correct. Measured: every deep frame of
        // tours/grand-tour.toml rendered FLAT at iter=82,627 (the cap at 1e94×) while the same
        // view resolves at 545k (maxiter=11 of 129,600 px). Offline video is exactly where the
        // full appetite matters, so the cap does not apply there.
        if self.render_cli.tour.is_some() {
            return u32::MAX;
        }
        let vi = (self.dual && julia) as usize;
        ((zoom_iter_cap(log2mag).max(256) as f64) * self.perf.iter_boost[vi]) as u32
    }

    /// [`current_export_request_with_ref`], so a result built from these inputs matches that frame's
    /// synchronous reference. Used by the tour pipeline to precompute the next frame's reference.
    pub(crate) fn export_reference_inputs_for(
        &self,
        vp: &Viewport,
        julia: bool,
        budget: IterBudget,
    ) -> Option<RecomputeInputs> {
        let log2mag = vp.log2_magnification();
        let mag = vp.magnification();
        let mode = self.render_mode(self.fractal, julia, mag);
        if mode.is_direct() {
            return None;
        }
        let eff_iter = if budget.auto_iter {
            vp.recommended_max_iter(budget.max_iter)
                .min(self.export_auto_iter_cap(log2mag, julia))
        } else {
            // Auto-iter OFF is an explicit instruction — honor the count verbatim. The cap is an
            // auto-mode nicety; applied here it silently rendered deep validation-corpus locations
            // interior-black (their structure escapes above the cap) while Fraktaler-3 used the
            // full count, breaking the corpus contract of "same iterations, both apps".
            budget.max_iter
        };
        let scale = vp.gpu_scale();
        Some(self.export_reference_inputs(vp, julia, mode, eff_iter, vp.precision, scale.span_mantissa, scale.delta_exp))
    }

    /// Kick off an export reference recompute on a worker thread, returning a channel to await it.
    /// The tour renderer spawns frame N+1's reference here while frame N renders on the GPU, then
    /// feeds the result to [`current_export_request_with_ref`]. `None` for the direct path.
    pub(crate) fn spawn_export_reference(
        &self,
        vp: &Viewport,
        julia: bool,
        budget: IterBudget,
    ) -> Option<std::sync::mpsc::Receiver<RecomputeResult>> {
        Some(spawn_reference_build(self.export_reference_inputs_for(vp, julia, budget)?))
    }

    /// [`Self::spawn_export_reference`], keeping the request to watch the orbit cache with while it
    /// builds ([`PendingReference::wait`]) — a tour's lookahead — and handed `reuse`, references it
    /// may take instead of building (the tour's deepest frame's, `scripting::DeepReference`, and in
    /// deepest-first order the deeper frames' already rendered, `scripting::RefChain`): the one
    /// [`pick_reuse`] chooses is taken where the reuse gates admit it for this view
    /// ([`try_reuse_reference`]: its point in the view, its precision enough) and extended where the
    /// view wants more iterations; a fresh one is built where none is admitted.
    pub(crate) fn spawn_export_reference_reusing(&self, vp: &Viewport, julia: bool, budget: IterBudget, reuse: &[&ReuseRef]) -> Option<PendingReference> {
        let watch = self.export_reference_inputs_for(vp, julia, budget);
        let known = watch.as_ref().and_then(cache_best);
        let mut inputs = self.export_reference_inputs_for(vp, julia, budget)?;
        if let Some(r) = pick_reuse(&inputs, reuse) {
            inputs = inputs.with_reuse(r.clone());
        }
        Some(PendingReference { rx: spawn_reference_build(inputs), watch, known })
    }
}

/// An export reference build on a worker thread ([`FractadyneApp::spawn_export_reference`]).
fn spawn_reference_build(inputs: RecomputeInputs) -> std::sync::mpsc::Receiver<RecomputeResult> {
    let (tx, rx) = std::sync::mpsc::channel();
    // Fire-and-forget deep-export reference build (see the live-path note above): if the caller
    // drops the returned `rx` (export canceled) the worker finishes and its send is discarded —
    // bounded, self-terminating, not a leak. NOTE for a future `fractadyne-render` extraction:
    // this raw `Receiver` + the `pub` `ExportPrep.rx` should be wrapped behind a method API
    // before crossing a crate boundary.
    spawn_named("fd-ref-export", move || {
        let _busy = crate::blinken::registry::busy(crate::blinken::registry::Role::Export);
        let origin = inputs.origin;
        let tag = inputs.blinken;
        let res = recompute_worker(inputs);
        let cost = res.ref_ms + res.series_ms + res.bla_ms;
        if tx.send(res).is_err() {
            refwaste_log(origin, "DROPPED-prefetch", cost);
            if tag.0 != bl::NO_PANEL_ROLE {
                bl::emit(0, bl::Kind::RefDropped, tag.0, tag.1, 0.0);
            }
        }
    });
    rx
}

impl FractadyneApp {
    /// Build an export request for a given viewport + Julia flag at the export
    /// resolution. Recomputes a fresh reference orbit (deep) without touching the live
    /// cache. Height is derived from the viewport's aspect (square pixels).
    pub(crate) fn current_export_request_for(
        &self,
        vp: &Viewport,
        julia: bool,
    ) -> fractadyne_gpu::ExportRequest {
        self.build_export_request(vp, julia, RefSource::Fresh)
    }

    /// ⭐The autopilot's steering-probe request: identical to [`current_export_request_for`] except
    /// that it BORROWS the live view's resident reference instead of building a fresh one.
    ///
    /// The probe renders a 56x56 field of the CURRENT view to decide where to zoom next, and it ran
    /// through the export builder — which sets `orbit_len_cap: u32::MAX` ("full appetite") and then
    /// runs `recompute_worker` SYNCHRONOUSLY inside `update()`. Measured: 882 `building reference
    /// [export]` builds on the main thread during one dive, frames CPU-bound at body 200-639 ms
    /// against 1-2 ms of GPU wait, ~5 s per decade of dive — and the frame-cost controller STARVED
    /// rather than stressed (peak measured iterate 42.9 ms against a 900 ms band), because the GPU
    /// never gets a large dispatch while the main thread is doing bignum.
    ///
    /// Borrowing is not an approximation: `autopilot_step` runs before the central panel draws, so
    /// `ref_cache[0]` holds the reference the last displayed frame used, paired with the current
    /// viewport — exactly the pairing a "where is the detail on screen" heuristic wants. It also
    /// inherits the live path's truncation clamp, so the probe scores the picture the user is
    /// actually looking at.
    pub(crate) fn autopilot_probe_request(
        &self,
        vp: &Viewport,
        julia: bool,
    ) -> fractadyne_gpu::ExportRequest {
        self.build_export_request(vp, julia, RefSource::Live)
    }

    /// Whether [`Self::autopilot_probe_request`] for `vp` is served without building a reference:
    /// the view needs none, or the live view's resident one serves it. The builder's own two
    /// questions (`render_mode`, `live_ref_fields`), so the answer cannot drift from what it does.
    /// Asked first where its fallback would be wrong: a full-depth bignum build, synchronous, on
    /// the calling thread (the method sheet's cells, `ui::sheet_render`).
    pub(crate) fn live_reference_serves(&self, vp: &Viewport, julia: bool) -> bool {
        self.render_mode(self.fractal, julia, vp.magnification()).is_direct()
            || self.live_ref_fields(vp, julia, self.export_eff_iter(vp, julia), vp.gpu_scale().delta_exp, vp.precision).is_some()
    }

    /// As [`current_export_request_for`], but reuse a `precomputed` reference recompute when it was
    /// built for this exact frame (matching iteration count + precision) — the tour pipeline
    /// computes frame N+1's reference on a worker while frame N renders. A stale/absent precompute
    /// falls back to a synchronous `recompute_worker`, which is always correct.
    pub(crate) fn current_export_request_with_ref(
        &self,
        vp: &Viewport,
        julia: bool,
        precomputed: Option<RecomputeResult>,
    ) -> fractadyne_gpu::ExportRequest {
        self.build_export_request(
            vp,
            julia,
            precomputed.map_or(RefSource::Fresh, |r| RefSource::Precomputed(Box::new(r))),
        )
    }

    /// The coarse-preview probe's request: this exact reference, no matching, no fallback —
    /// see [`RefSource::ProbeOnly`]. The caller MUST clamp `max_iter` to the orbit length.
    pub(crate) fn current_export_request_probe(
        &self,
        vp: &Viewport,
        julia: bool,
        res: RecomputeResult,
    ) -> fractadyne_gpu::ExportRequest {
        self.build_export_request(vp, julia, RefSource::ProbeOnly(Box::new(res)))
    }

    /// The iteration count an export request for `vp` asks for (before `partial_ref_cap`, which only
    /// a reference that stops short can apply): the auto-iter zoom cap, or the configured count
    /// verbatim when auto-iter is off. Split out of `build_export_request` so ADMISSION PRICING —
    /// the glitch corrector prices its front reference build with this before paying for it —
    /// can never drift from what the builder actually asks.
    pub(crate) fn export_eff_iter(&self, vp: &Viewport, julia: bool) -> u32 {
        if self.render_cfg.auto_iter {
            // Cap at the zoom-appropriate count (boosted by the live adaptive budget — see
            // `export_auto_iter_cap`): avoids noise from over-resolving sub-pixel dust, and keeps
            // the export fast/responsive.
            vp.recommended_max_iter(self.render_cfg.max_iter)
                .min(self.export_auto_iter_cap(vp.log2_magnification(), julia))
        } else {
            // Auto-iter OFF is an explicit instruction — honor the count verbatim (must stay in
            // lock-step with `export_reference_inputs_for` above). Capping it silently rendered
            // deep validation-corpus locations interior-black (their structure escapes above the
            // cap) while Fraktaler-3 used the full count — breaking the corpus contract of "same
            // iterations, both apps".
            self.render_cfg.max_iter
        }
    }

    /// The cycle a Julia view's inside settles onto, when the inside is colored by its basins
    /// (coloring plan D4): found once per Julia constant and degree (`fractadyne_core::cycle`), the
    /// point measured against the cycle's farthest from its barycenter (pauldelbrot's choice: the
    /// count's bands then run one way through every pool). The parameter plane, a family that is not
    /// `z^d + c`, or a constant with no attracting cycle get a basin of period 0, which colors the
    /// inside one color (`fractadyne_gpu::Basin`). `None` when the inside is not the basins.
    pub(crate) fn basin_for(&self, julia: bool) -> Option<fractadyne_gpu::Basin> {
        if self.coloring.interior_of(self.coloring.color_method) != crate::InteriorMode::Basin {
            return None;
        }
        let none = fractadyne_gpu::Basin {
            point: [0.0, 0.0],
            period: 0,
            log2_multiplier: 0.0,
            degree: 2,
            plane: false,
        };
        // `z^d + c`: the families the series approximation covers (Mandelbrot, Multibrot 3-8), and
        // without masses, which move the cycle the CPU would find for the plain step (design/masses.md
        // §11), and whose plane has no period walk (the shader's `period_walk_on`).
        if !self.fractal.caps().series_approximation || self.masses_now().is_some() {
            return Some(none);
        }
        let d = fractadyne_core::formula::power(self.fractal.formula_id());
        // The parameter plane (D4 point 4): each pixel's own cycle, which the period's walk finds.
        if !julia {
            return Some(fractadyne_gpu::Basin::plane(d));
        }
        let key = (self.julia_c.0.to_bits(), self.julia_c.1.to_bits(), d);
        if let Some((k, b)) = self.basin_cache.borrow().as_ref() {
            if *k == key {
                return *b;
            }
        }
        let b = fractadyne_core::cycle::attracting_cycle([self.julia_c.0, self.julia_c.1], d, 200_000, 256).map(|cy| {
            let n = cy.points.len() as f64;
            let (bx, by) = cy.points.iter().fold((0.0, 0.0), |s, p| (s.0 + p[0] / n, s.1 + p[1] / n));
            let point = *cy
                .points
                .iter()
                .max_by(|a, b| (a[0] - bx).hypot(a[1] - by).total_cmp(&(b[0] - bx).hypot(b[1] - by)))
                .expect("a cycle has a point");
            fractadyne_gpu::Basin {
                point,
                period: cy.period() as u32,
                log2_multiplier: cy.log2_multiplier,
                degree: d,
                plane: false,
            }
        });
        let b = Some(b.unwrap_or(none));
        *self.basin_cache.borrow_mut() = Some((key, b));
        b
    }

    /// The masses every frame iterates with (design/masses.md), live and exported, at any depth: the
    /// session's, while one moves an orbit and the fractal takes them ([`FractalKind::takes_masses`]);
    /// else `None`, the fractal's own step bit for bit. A live frame with them is priced at their
    /// cost in the band's own steps ([`Self::trap_price`], `fractadyne_gpu::masses_step_weight`) and
    /// walks in iteration windows like any resumable frame ([`Self::resumable`]; design/masses.md §14).
    /// With a motion, the masses where it has them at its time ([`Self::masses_moved`], design §18),
    /// never with a motion of their own.
    pub(crate) fn masses_now(&self) -> Option<fractadyne_core::masses::Masses> {
        if !self.fractal.takes_masses() {
            return None;
        }
        self.masses_moved()
            .filter(fractadyne_core::masses::Masses::active)
    }

    /// The fractal's capabilities as the view has them now (design/masses.md §11, §15): its own
    /// (`FractalKind::caps`), with the distance estimate, the minibrot finder and the feature solvers
    /// off while masses move the orbits (no derivative is carried, and the plain set's features are not
    /// this picture's). Every control that asks those three asks this, and gives the reason
    /// [`Self::no_derivative_reason`] or `masses_no_solver` when the masses, not the family, are why.
    pub(crate) fn caps_now(&self) -> fractadyne_core::formula::FormulaCaps {
        let mut caps = self.fractal.caps();
        if self.masses_now().is_some() {
            caps.distance_estimate = false;
            caps.nucleus_finder = false;
            caps.feature_solvers = false;
        }
        caps
    }

    /// Why there is no distance estimate here, for a control it grays out: the masses where the family
    /// has one, else the family.
    pub(crate) fn no_derivative_reason(&self) -> String {
        if self.fractal.caps().distance_estimate {
            tr!(masses_no_derivative)
        } else {
            tr!(
                coloring_needs_derivative,
                family = self.fractal.display_name()
            )
        }
    }

    /// The early stop for a view's inside pixels (coloring plan D4 point 3): a Julia view's cycle point
    /// and the radius within which an orbit is settled (`fractadyne_core::cycle::stop_radius`), for an
    /// inside that needs nothing more from the orbit: one color (Solid, or the method's own when it is
    /// not the trap's) or the basins (the shader stops only once their count is read). `None` on the
    /// parameter plane, for another family, a constant that attracts none, a radius below what f32
    /// resolves about the point, an inside that reads the rest of the orbit, a frame that holds the
    /// trap but for the basins (a recolor preview could show it), and with `CYCLE_STOP` 0. Found once
    /// per constant and degree.
    pub(crate) fn cycle_stop_for(&self, julia: bool) -> Option<[f64; 3]> {
        use fractadyne_core::coloring::{InteriorShading, Stat};
        // Not with masses: the cycle and its radius are the plain step's (`attracting_cycle` iterates
        // z^d + c), and the masses move it, so a pixel passing through the plain cycle's disk would be
        // stopped as the inside (design/masses.md §11, §14).
        if !julia
            || crate::tunables::cost().cycle_stop != 1
            || !self.fractal.caps().series_approximation
            || self.masses_now().is_some()
        {
            return None;
        }
        let m = self.coloring.color_method;
        let shading = self.interior_shading_for(m);
        let settled_is_enough = match shading {
            InteriorShading::Solid | InteriorShading::Basin => true,
            InteriorShading::Method => m != crate::ColorMethod::OrbitTrap,
            _ => false,
        };
        let holds_trap = self
            .coloring
            .orbit_stats(RenderMode::Direct)
            .has(Stat::Trap);
        if !settled_is_enough || (holds_trap && shading != InteriorShading::Basin) {
            return None;
        }
        let d = fractadyne_core::formula::power(self.fractal.formula_id());
        let key = (self.julia_c.0.to_bits(), self.julia_c.1.to_bits(), d);
        if let Some((k, s)) = self.cycle_stop_cache.borrow().as_ref() {
            if *k == key {
                return *s;
            }
        }
        let c = [self.julia_c.0, self.julia_c.1];
        let s = fractadyne_core::cycle::attracting_cycle(c, d, 200_000, 256).and_then(|cy| {
            let r = fractadyne_core::cycle::stop_radius(&cy, c, d, Self::CYCLE_STOP_CAP)?;
            let a = cy.points[0];
            (r >= 1.0e-5 * a[0].hypot(a[1]).max(1.0)).then_some([a[0], a[1], r])
        });
        *self.cycle_stop_cache.borrow_mut() = Some((key, s));
        s
    }

    /// The early stop's largest radius (coloring plan D4 point 3): `stop_radius` halves from it until the
    /// period's map sends the disk into a smaller copy of itself.
    const CYCLE_STOP_CAP: f64 = 1.0e-2;

    /// The shared body of the three request builders above; `src` selects where the reference comes
    /// from and changes NOTHING else.
    fn build_export_request(
        &self,
        vp: &Viewport,
        julia: bool,
        src: RefSource,
    ) -> fractadyne_gpu::ExportRequest {
        let width = self.export.width.max(1);
        // height from aspect: span_y/span_x = height_px/width_px (the scale cancels).
        let height = ((width as f64) * vp.height_px / vp.width_px).round().max(1.0) as u32;
        let mag = vp.magnification(); // saturates to ∞ past 1e308×; fine for the mode compares
        let eff_iter = self.export_eff_iter(vp, julia);
        let mode = self.render_mode(self.fractal, julia, mag);
        let precision = vp.precision; // maintained by the viewport; valid at any depth
        let (cx, cy) = vp.center_f64();
        let scale = vp.gpu_scale();
        let delta_exp = scale.delta_exp;

        // Reference orbit + series-approximation + BLA — the slow bignum bundle, computed via the
        // shared `recompute_worker` (same code the live view + the pipelined tour path use, so all
        // three produce byte-identical references). Split timings recorded for `--profile`.
        // Iteration ceiling: lowered only to a PARTIAL reference's last sample (`partial_ref_cap`),
        // by `live_ref_fields` for a borrowed reference and below for a built one.
        let mut req_max_iter = eff_iter;
        let probe = matches!(src, RefSource::ProbeOnly(_));
        let RefFields {
            ref_offset,
            orbit,
            orbit_len,
            crit,
            sa,
            rn,
            rn_bla,
            bla,
            bla_on,
            masses_v,
        } = if !mode.is_direct() {
            // ⭐Borrowed live reference: no bignum, and no `prof.set` (the probe fires many times a
            // second and would otherwise clobber the `--profile` breakdown of the real render).
            // `None` = the cache cannot serve this view, so fall through to a fresh build.
            match match src {
                RefSource::Live => self.live_ref_fields(vp, julia, eff_iter, delta_exp, precision),
                _ => None,
            } {
                Some((fields, capped_iter)) => {
                    req_max_iter = capped_iter;
                    fields
                }
                None => {
                    // ⚠A `Live` request that lands here re-arms the very stall this exists to remove
                    // (cold start, after `invalidate_refs`, or the direct->perturbation crossover of a
                    // dive). Say so: the fallback's own breadcrumb reads `building reference [export]`,
                    // which is indistinguishable from a real export - and counting those crumbs is how
                    // this regression was measured in the first place. An unmeasurable fallback is how
                    // it would come back unnoticed.
                    if matches!(src, RefSource::Live) {
                        crate::diag::breadcrumb(
                            "autopilot probe: no resident reference to borrow - falling back to a fresh main-thread build".to_string(),
                        );
                    }
                    // Reuse the precomputed reference only if it was built for this exact frame's
                    // iteration count + precision; otherwise (stale, or none) compute it now.
                    // Fallback is always safe.
                    let res = match src {
                        RefSource::Precomputed(r)
                            if precomputed_matches(
                                &r,
                                eff_iter,
                                precision,
                                self.bla_aux(),
                                self.custom_reference_key(),
                                self.export_fresh_reference_inputs(vp, julia)
                                    .is_none_or(|i| i.do_sa),
                            ) =>
                        {
                            *r
                        }
                        RefSource::ProbeOnly(r) => *r,
                        _ => {
                            let inputs = self
                                .export_fresh_reference_inputs(vp, julia)
                                .expect("a perturbation view has reference inputs");
                            // A `--render` may have started exactly this build before the window
                            // existed (`start_early_cli_reference`).
                            // Otherwise on a worker, waited for with liveness stamped (a deep build
                            // takes minutes, and that is not a hang) — and an orbit for this view
                            // that lands in the cache meanwhile, a render farm's, is taken
                            // (`wait_reference_watching`, watching with the same request).
                            let watch = self.export_fresh_reference_inputs(vp, julia);
                            take_early_reference(&inputs).unwrap_or_else(|| build_reference_watching("fd-ref-export", inputs, watch))
                        }
                    };
                    self.prof.set(profile::ProfSetup {
                        reference_ms: res.ref_ms,
                        series_ms: res.series_ms,
                        bla_ms: res.bla_ms,
                    });
                    // The tour's frame line says where this frame's reference came from.
                    self.note_ref_source(&res);
                    // ⭐A reference that stopped short of the ask without escaping (the card's orbit
                    // limit, `--set ORBIT_LEN_CAP`) caps the render at its last sample, as the live
                    // view caps its own (`partial_ref_cap`): past it the shader's rebase drew false
                    // escapes inside minibrots. The coarse-preview probe is capped by its caller as
                    // well, and fires too often to log.
                    req_max_iter = partial_ref_cap(res.partial, eff_iter, res.orbit_len);
                    if req_max_iter < eff_iter && !probe {
                        crate::diag::log_line(
                            "ref",
                            &format!(
                                "export: the reference stopped at {} samples without escaping (the orbit \
                                 length limit) - iterations capped at {req_max_iter} of {eff_iter}",
                                res.orbit_len
                            ),
                        );
                    }
                    assemble_ref_fields(vp, precision, delta_exp, res)
                }
            }
        } else {
            RefFields::default()
        };

        let cxh = cx as f32;
        let cyh = cy as f32;
        let center = [cxh, cyh, (cx - cxh as f64) as f32, (cy - cyh as f64) as f32];
        let (jcx, jcy) = self.julia_c;
        let jcxh = jcx as f32;
        let jcyh = jcy as f32;
        let julia_c = [jcxh, jcyh, (jcx - jcxh as f64) as f32, (jcy - jcyh as f64) as f32];
        let (lut, lut_smooth) = self.active_lut();
        // The effective render manifest: kept globally for crash reports (D1.3) and printed
        // under the `req` trace category. This is the record that killed F8 — it states what
        // a render was *actually* asked to do, not what the caller believed.
        let manifest = format!(
            "mode={} iter={eff_iter} orbit_len={orbit_len} sa_skip={} bla_on={bla_on} \
             delta_exp={delta_exp} span_m=({:.6e},{:.6e}) ref_off={:?} prec={precision} \
             size={width}x{height} ss={}",
            mode.to_u32(),
            sa.skip,
            scale.span_mantissa.x,
            scale.span_mantissa.y,
            ref_offset,
            self.export.ss.max(1),
        );
        crate::diag::set_manifest(manifest.clone());
        crate::diag::trace("req", manifest);

        fractadyne_gpu::ExportRequest {
            basin: self.basin_for(julia),
            cycle_stop: self.cycle_stop_for(julia),
            // At any depth, the coarse-preview probe's too (its reference is the live view's, which
            // carries them: design/masses.md §14).
            masses: self.masses_now(),
            width,
            height,
            work_budget: None, // default export tile budget; the tour path overrides per frame
            pass_ms: None,
            tile_px_max: None,
            // The view's rotation (design/view-rotation.md).
            rotation: vp.rotation,
            // Measured by the render when the counts can run that high (coloring plan D2).
            count_base: fractadyne_gpu::CountBase::Auto,
            jitter: [0.0, 0.0],
            ss: self.export.ss.max(1),
            span_mantissa: scale.span_mantissa,
            center,
            ref_offset,
            delta_exp,
            sa_skip: usable_sa_skip(sa.skip, req_max_iter),
            glitch_on: 0, // enabled per-pass by the multi-reference correction path
            vignette: Default::default(), // set per-frame by the tour renderer; off for normal exports
            sa_a: sa.a,
            sa_a_exp: sa.a_exp,
            sa_b: sa.b,
            sa_b_exp: sa.b_exp,
            sa_c: sa.c,
            sa_c_exp: sa.c_exp,
            rn: renorm_uniform(rn.as_ref()),
            rn_bla,
            map: fractadyne_gpu::StripMap::default(), // the affine grid; `--render-expmap` sets a strip
            julia_c,
            orbit,
            orbit_len,
            crit,
            bla,
            bla_on,
            masses_v,
            max_iter: req_max_iter,
            mode: mode.to_u32(),
            formula: self.fractal.formula_id(),
            custom: self.custom_shader_for(self.fractal, julia),
            color_hook: self.color_hook_for(self.fractal),
            hook_params: self.coloring.hook.gpu_params(),
            wrap: self.coloring.wrap.gpu_id(),
            band_texture: self.coloring.band_texturing(),
            stat_layer: self.coloring.stat_layering(),
            stat_bump: self.coloring.stat_bumping(),
            stat_gloss: self.coloring.stat_glossing(),
            // The screen's fit, as the trap's palettes take the screen's window; an offline render
            // measures its own (`fit_layer_to_frame`).
            stat_fit: self.stat_fits_shown((self.dual && julia) as usize),
            stat_hist: Default::default(),
            steps: self.coloring.steps as f32,
            edge: self.effects.edge_shade(),
            grid: self.effects.grid_lines(self.coloring.rays),
            angle: self.coloring.angle_coloring(),
            relief: self.effects.relief_light(),
            julia: julia as u32,
            // WYSIWYG: a GUI export bakes in the live view's auto-normalized palette mapping when
            // it's active (headless CLI runs have no live range → always classic; `--normalize`
            // keeps its own exact two-pass path).
            cycle: self.export_map(julia).cycle,
            offset: self.export_map(julia).offset,
            norm_mode: self.export_map(julia).mode,
            norm_lo: self.export_map(julia).lo,
            equalize: self.export_map(julia).eq,
            palette_fade: fractadyne_gpu::PaletteFade::default(),
            aa_palette: self.palette_aa(),
            aa_sample: 0,
            lut,
            lut_smooth,
            light: self.effects.light as u32,
            light_angle: self.effects.light_angle.to_radians(),
            light_height: self.effects.light_height,
            de_on: self.effects.de as u32,
            de_strength: self.effects.de_strength,
            de_width: self.effects.de_width,
            de_phase: self.effects.de_phase,
            color_method: self.coloring.color_method.gpu_id(),
            // What the picture reads, without the deep G-buffer bundle (`export_orbit_stats`).
            orbit_stats: self.coloring.export_orbit_stats(mode),
            stripe_freq: self.coloring.stripe_freq,
            // The lane statistic's tail: the stripe's, or the orbit's shape's (F3).
            stripe_tail: self.coloring.lane_tail(self.coloring.color_method).0,
            stripe_tail_len: self.coloring.lane_tail(self.coloring.color_method).1,
            shape_kind: self.coloring.orbit_shape,
            trap_type: self.coloring.trap_type.gpu_id(),
            trap_place: self.coloring.trap().place,
            trap_in: self.coloring.trap().inside,
            outline: self.coloring.outline_gpu_for(self.coloring.trap()),
            trap_tail: self.coloring.trap().tail,
            aa_filter: 1,
            interior_col: self.interior_color(),
            // The chosen method's interior: an export never shows a preview.
            interior: self.interior_shade_for(self.coloring.color_method, (self.dual && julia) as usize),
        }
    }
}

/// Convert a live `MandelbrotParams` into an `ExportRequest` that renders the SAME view reusing
/// its already-computed reference orbit (no recompute) — lets the frame-timing harness render each
/// frame exactly as the live view would, without paying the reference cost twice.
pub(crate) fn params_to_request(p: &fractadyne_gpu::MandelbrotParams) -> fractadyne_gpu::ExportRequest {
    fractadyne_gpu::ExportRequest {
        width: p.resolution[0].max(1),
        height: p.resolution[1].max(1),
        work_budget: None,
        pass_ms: None,
        tile_px_max: None,
        rotation: p.rotation,
        basin: p.basin,
        cycle_stop: p.cycle_stop,
        masses: p.masses.clone(),
        masses_v: p.masses_v.clone(),
        // The live view stores its counts as they are (coloring plan D2, stage 1), and so does a
        // render of its frame.
        count_base: fractadyne_gpu::CountBase::Fixed(0),
        jitter: [0.0, 0.0],
        ss: p.ss.max(1),
        span_mantissa: p.span_mantissa,
        center: p.center,
        ref_offset: p.ref_offset,
        delta_exp: p.delta_exp,
        sa_skip: p.sa_skip,
        // Profiling measures cost, not color: the mapping never affects iterate time, so this
        // path stays on the classic linear map regardless of the session's setting.
        norm_mode: 0,
        norm_lo: 0.0,
        equalize: None,
        palette_fade: fractadyne_gpu::PaletteFade::default(),
        aa_palette: fractadyne_gpu::PaletteAa::Off,
        aa_sample: 0,
        glitch_on: 0,
        vignette: p.vignette,
        sa_a: p.sa_a,
        sa_a_exp: p.sa_a_exp,
        sa_b: p.sa_b,
        sa_b_exp: p.sa_b_exp,
        sa_c: p.sa_c,
        sa_c_exp: p.sa_c_exp,
        rn: p.rn,
        rn_bla: p.rn_bla.clone(),
        map: fractadyne_gpu::StripMap::default(),
        julia_c: p.julia_c,
        orbit: p.orbit.clone(),
        orbit_len: p.orbit_len,
        crit: p.crit.clone(),
        bla: p.bla.clone(),
        bla_on: p.bla_on,
        max_iter: p.max_iter,
        mode: p.mode,
        formula: p.formula,
        custom: None,
        // Profiling colors as the method does; `params_to_request_exact` carries the hook.
        color_hook: None,
        hook_params: [0.0; 4],
        wrap: p.wrap,
        band_texture: p.band_texture,
        stat_layer: p.stat_layer,
        stat_bump: p.stat_bump,
        stat_gloss: p.stat_gloss,
        stat_fit: p.stat_fit,
        // A worker's passes count nothing for the window (`twin::headless` drops the sink too).
        stat_hist: Default::default(),
        steps: p.steps,
        edge: p.edge,
        grid: p.grid,
        angle: p.angle,
        relief: p.relief,
        julia: p.julia,
        cycle: p.cycle,
        offset: p.offset,
        lut: p.lut.clone(),
        lut_smooth: p.lut_smooth,
        light: p.light,
        light_angle: p.light_angle,
        light_height: p.light_height,
        de_on: p.de_on,
        de_strength: p.de_strength,
        de_width: p.de_width,
        de_phase: p.de_phase,
        color_method: p.color_method,
        orbit_stats: p.orbit_stats,
        stripe_freq: p.stripe_freq,
        stripe_tail: p.stripe_tail,
        stripe_tail_len: p.stripe_tail_len,
        shape_kind: p.shape_kind,
        trap_type: p.trap_type,
        trap_place: p.trap_place,
        trap_in: p.trap_in,
        outline: p.outline.clone(),
        trap_tail: p.trap_tail,
        aa_filter: p.aa_filter,
        interior_col: p.interior_col,
        interior: p.interior.clone(),
    }
}

/// [`params_to_request`] for COLOR too, at sample position `jitter` (display pixels): the frame's
/// own normalization map, palette anti-aliasing and custom formula. What a supersampling sample
/// rendered on another device must use to fold into the live average (`gpu_worker`,
/// `design/multi-gpu-live.md` L2) — the profiling conversion keeps the linear map on purpose.
pub(crate) fn params_to_request_exact(p: &fractadyne_gpu::MandelbrotParams, jitter: [f32; 2]) -> fractadyne_gpu::ExportRequest {
    fractadyne_gpu::ExportRequest {
        norm_mode: p.norm_mode,
        norm_lo: p.norm_lo,
        equalize: p.equalize,
        aa_palette: p.aa_palette,
        aa_sample: p.aa_sample,
        custom: p.custom.clone(),
        color_hook: p.color_hook.clone(),
        hook_params: p.hook_params,
        wrap: p.wrap,
        band_texture: p.band_texture,
        stat_layer: p.stat_layer,
        stat_bump: p.stat_bump,
        stat_gloss: p.stat_gloss,
        steps: p.steps,
        jitter,
        ..params_to_request(p)
    }
}

// ================================================================================================
// impl FractadyneApp - glitch-corrected + normalized offline renders
// ================================================================================================

impl FractadyneApp {

    /// Render the iteration buffer with **multi-reference glitch correction** (offscreen). Renders
    /// with the base reference (Pauldelbrot flagging on), then repeatedly drops a fresh reference
    /// into the largest remaining glitched region, re-renders, and adopts the now-correct pixels —
    /// until nothing is glitched or `max_refs` is hit. Returns the merged raw RGBA32F iteration
    /// buffer (`w*h*4`) plus `(references_used, residual_glitches)`. Single-texture (bounded by the
    /// GPU max dim); the caller colors the result. Perturbation modes only (direct has no glitches).
    #[allow(clippy::too_many_arguments)] // REFACTOR-PLAN Phase 2/4: fold into a render-request struct
    pub(crate) fn render_corrected_iter(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        vp: &Viewport,
        julia: bool,
        width: u32,
        height: u32,
        max_refs: usize,
        req: Option<&fractadyne_gpu::ExportRequest>,
        budget: CorrectionBudget,
    ) -> Option<CorrectedIter> {
        // Per-dispatch work budget for the tiled correction renders (nominal steps = tile²·max_iter).
        // Smaller than the export path's (fractadyne-gpu `TILE_WORK_BUDGET` = 2e10) because
        // correction passes run with BLA OFF, so deep-interior "dark core" pixels cost ~50× the
        // nominal per-pixel work; small tiles keep each GPU dispatch well inside the TDR window.
        // This is the fix for the >1h uninterruptible-dispatch pathology (TODO.md Open bugs).
        // The LOOP is bounded by `budget` — admission-priced work, never a wall clock (a
        // wall-clock cut made corrected output load-dependent; see [`CorrectionBudget`]).
        // ⭐⭐**Clone the caller's reference rather than building a second one.** The base pass
        // here wants the SAME orbit the caller already has — same viewport, same julia flag, so
        // `current_export_request_for` returns an identical build (measured at 2.37e4000×: both
        // came back `len=443144 iter=2008192 prec=13481`). At that depth the rebuild costs **387 s**
        // against the old 120 s wall-clock deadline, so the correction was three times blown before
        // its first tile and the whole pass was discarded — 387 s spent to throw away. The clone
        // copies the orbit (~7 MB there), which is nothing beside that.
        //
        // ⚠Only the frame size is checked, because `ss` and `glitch_on` are overridden below and
        // the reference does not depend on them; a request for a different SIZE would be wrong.
        let mut cpu_spent = 0u64;
        let mut gpu_spent = 0u64;
        let mut req = match req {
            Some(r) if r.width == width && r.height == height => r.clone(),
            _ => {
                // The build in FRONT of the loop, priced BEFORE it is paid — the other half
                // of the old defect: at 2.37e4000× this build alone took 387 s against a
                // 120 s deadline that only started counting afterwards, so the whole render
                // was spent to be thrown away. If the front build cannot fit the budget,
                // decline up front and let the caller fall back to the plain export.
                let ask = self.export_eff_iter(vp, julia);
                let price = glitch_build_price(ask, vp.precision);
                if price > budget.cpu_bits2 {
                    crate::diag::breadcrumb(format!(
                        "glitch correction: declined — front reference build priced {price} against a {} steps·bits² budget",
                        budget.cpu_bits2
                    ));
                    return None;
                }
                cpu_spent += price;
                self.current_export_request_for(vp, julia)
            }
        };
        req.width = width;
        req.height = height;
        req.ss = 1;
        req.glitch_on = 1;
        // Accumulate GPU counters + iterate time across the base pass and every correction
        // pass, so the colored result carries real telemetry (color_iter_buffer alone reports
        // zeros, which is why a glitch-corrected export used to log all-zero counters).
        let mut counters = [0u64; fractadyne_gpu::COUNTER_SLOTS];
        let mut iterate_ms = 0.0f64;
        let mut max_dispatch_ms = 0.0f64;
        // The base render is NOT priced against the budget: it is the frame itself — the
        // caller's fallback renders the exact same frame uncorrected, so declining it here
        // cannot save any work, only degrade the output. (Its nominal steps also wildly
        // overprice a BLA/SA-skipping deep frame: the 2.37e4000× base measured 0.58 s of GPU.)
        // The budget bounds the CORRECTION OVERHEAD — the optional passes beyond this frame.
        // Per-dispatch TDR safety inside the base is CORRECT_WORK_BUDGET's tiling, unchanged.
        // Iterate scaffold (shader + pipeline) built ONCE and reused across the base pass and every
        // ROI correction pass below — the same laziness as `gather`. The corrector can call
        // `render_iter_tiled` up to `max_refs` (≤64) times, and its per-call setup was measured at
        // ~7 s over a correction-heavy render (14.3 → 21.7 s); reuse removes all but the first build.
        let iter_scaffold = fractadyne_gpu::IterScaffold::new(device);
        let base = fractadyne_gpu::render_iter_tiled_aux(device, queue, &req, CORRECT_WORK_BUDGET, None, None, Some(&iter_scaffold)).ok()?;
        for (c, v) in counters.iter_mut().zip(base.counters) {
            *c += v;
        }
        iterate_ms += base.iterate_ms;
        max_dispatch_ms = max_dispatch_ms.max(base.max_dispatch_ms);
        let mut merged = base.pixels;
        let mut merged_aux = base.aux;
        // Direct path never glitches; nothing to correct.
        if RenderMode::from_u32(req.mode).is_direct() {
            return Some(CorrectedIter {
                pixels: merged, aux: merged_aux, refs_used: 1, residual: 0, counters, iterate_ms, max_dispatch_ms,
            });
        }
        let center_bf = [vp.center_x.clone(), vp.center_y.clone()];
        let span = vp.complex_span_fe();
        let precision = vp.precision;
        let eff_iter = req.max_iter;
        let delta_exp = req.delta_exp;
        let (w, h) = (width as usize, height as usize);
        let mut refs_used = 1usize;
        // The multi-reference loop is the app's worst historical time sink (>1 h at 1e500×,
        // F3/F14) — every pass names itself for the watchdog and, under the `glitch` trace
        // category, reports its cost, so "slow" and "hung" are distinguishable.
        let t_glitch = Instant::now();
        // Built at most once per render, and only if a pass actually reaches the gather (same
        // laziness as the chunker): the pipeline costs ~11 ms to create against the ~3 ms dispatch
        // it drives, so building it per pass would cost nearly 4x the work it does.
        let mut gather: Option<fractadyne_gpu::GatherPass> = None;

        for _ in 1..max_refs {
            // Glitched pixels carry the -2 sentinel (r < -1.5); interior is -1, escaped ≥ 0.
            let glitch: Vec<usize> = (0..w * h).filter(|&i| merged[i * 4] < -1.5).collect();
            if glitch.is_empty() {
                break;
            }
            crate::diag::breadcrumb(format!(
                "glitch correction: pass {}/{max_refs}, {} px glitched, {:.1}s elapsed",
                refs_used,
                glitch.len(),
                t_glitch.elapsed().as_secs_f64(),
            ));
            // New reference at the glitched pixel nearest the region's centroid.
            let (mut sx, mut sy) = (0.0f64, 0.0f64);
            for &i in &glitch {
                sx += (i % w) as f64;
                sy += (i / w) as f64;
            }
            let n = glitch.len() as f64;
            let (cxp, cyp) = (sx / n, sy / n);
            let seed = *glitch
                .iter()
                .min_by(|&&a, &&b| {
                    let da = ((a % w) as f64 - cxp).powi(2) + ((a / w) as f64 - cyp).powi(2);
                    let db = ((b % w) as f64 - cxp).powi(2) + ((b / w) as f64 - cyp).powi(2);
                    da.partial_cmp(&db).unwrap()
                })
                .unwrap();
            // Bignum coordinate of that export pixel's CENTER (the +0.5 matches the shader's texel
            // center), mapped into the viewport's pixel space. Getting this exact makes δc = 0 at
            // the seed pixel, so it renders exactly and can't glitch against its own reference —
            // which guarantees each pass resolves at least the seed and the loop converges.
            let vpx = ((seed % w) as f64 + 0.5) * (vp.width_px / w as f64);
            let vpy = ((seed / w) as f64 + 0.5) * (vp.height_px / h as f64);
            let (rx, ry) = vp.pixel_to_complex(vpx, vpy);
            // WORK-box — both halves admitted here, BEFORE the pass pays for anything, so
            // the loop's cut point is a function of the request, never of machine load (the
            // wall-clock predecessor cut two identical runs at different passes, 3–101 bytes
            // apart, whenever the box was busy). CPU: this pass's fresh orbit + BLA tree.
            // GPU: the pass renders exactly the glitched pixels (an admitted pass then runs
            // to completion; per-dispatch TDR bounds are separate and unchanged). Checking
            // GPU admission up here too keeps a GPU-refused pass from paying a CPU build
            // it would then throw away.
            let build_price = glitch_build_price(eff_iter, precision);
            if cpu_spent.saturating_add(build_price) > budget.cpu_bits2 {
                crate::diag::breadcrumb(format!(
                    "glitch correction: work-boxed (CPU) after {refs_used} refs — next build priced {build_price}, {cpu_spent} of {} spent",
                    budget.cpu_bits2
                ));
                break;
            }
            let pass_steps = (glitch.len() as u64).saturating_mul(eff_iter.max(1) as u64);
            if gpu_spent.saturating_add(pass_steps) > budget.gpu_steps {
                crate::diag::breadcrumb(format!(
                    "glitch correction: work-boxed (GPU) after {refs_used} refs — next pass priced {pass_steps} nominal steps, {gpu_spent} of {} spent",
                    budget.gpu_steps
                ));
                break;
            }
            cpu_spent += build_price;
            gpu_spent += pass_steps;
            let (orbit, len, rp, masses_v) = self.compute_reference(
                &center_bf,
                span,
                eff_iter,
                precision,
                julia,
                Some([rx, ry]),
            );
            let dx =
                fractadyne_core::ref_offset_mantissa(&center_bf[0], &rp[0], delta_exp, precision);
            let dy =
                fractadyne_core::ref_offset_mantissa(&center_bf[1], &rp[1], delta_exp, precision);
            // Re-reference pass: fresh orbit, and — ⭐since the e100 device loss — a FRESH BLA
            // TREE to go with it. The base reference's tree cannot be reused (it approximates
            // THAT orbit), which is why this used to run with `bla_on = 0`; but "cannot reuse"
            // was silently taken to mean "cannot have one", and a correction pass with no
            // iteration skip at all is a different renderer from the one that produced the base
            // image. Measured at 7.885e100× with 4M iterations: a correction tile ran at
            // **0.04 Gsteps/s against the base pass's 174** — 4000× slower, in the same frame —
            // which is what put a "bounded" 7×7 tile (49 px!) past the OS watchdog and lost the
            // device, deterministically. The tree costs one build per pass and buys back that
            // factor, so the pass is bounded by the same arithmetic that bounds every other
            // render instead of by hope. SA stays off (it seeds from the base reference's point).
            // (None with the masses' momentum, design/masses.md §17: its V samples go where it would.)
            let bla_dc_max = self
                .bla_eligible(RenderMode::from_u32(req.mode), julia)
                .then(|| Self::bla_dc_max(req.span_mantissa, delta_exp))
                .filter(|_| masses_v.is_empty());
            let (bla, bla_on) = match bla_dc_max {
                Some(dc_max) => {
                    let power = fractadyne_core::formula::power(req.formula);
                    let eps = crate::tunables::cost().bla_eps;
                    let aux = aux_agg_from_orbit(
                        &orbit,
                        self.bla_lane_freq(),
                        self.bla_tail_alpha(),
                        self.coloring.trap(),
                        self.coloring.outline_for(self.coloring.trap()),
                        power,
                    );
                    // The request's masses: the tree of the step its pixels take (design/masses.md §16).
                    let tree = match req.masses.as_ref() {
                        Some(m) => fractadyne_core::bla_tree_masses_gpu(
                            &orbit,
                            dc_max,
                            eps,
                            aux,
                            req.formula,
                            m,
                        ),
                        None => {
                            fractadyne_core::bla_tree_gpu(&orbit, dc_max, eps, aux, req.formula)
                        }
                    };
                    let on = u32::from(!tree.is_empty());
                    (std::sync::Arc::new(tree), on)
                }
                None => (std::sync::Arc::new(Vec::new()), 0),
            };
            let mut r = req.clone();
            r.orbit = orbit;
            r.orbit_len = len;
            r.masses_v = masses_v;
            r.ref_offset = RefOffset::from_df32(dx, dy);
            r.sa_skip = 0;
            // The renormalized step described the PRIMARY reference's orbit, not this one's.
            r.rn = fractadyne_gpu::Renorm::default();
            r.rn_bla = std::sync::Arc::new(Vec::new());
            r.bla_on = bla_on;
            r.bla = bla;
            // ⭐⭐A correction pass exists to repair `glitch`, and the adoption below reads NOTHING
            // else — so ask the GPU for exactly those pixels and nothing else. `render_iter_gather`
            // renders a tiny ceil(sqrt(N))-wide texture whose texel i takes its coordinate from the
            // list, which is ~4,000× less work per pass at the measured 1.3e6× scene (489 glitched
            // of 2,073,600) and reads back 2 KB instead of ~33 MB. Output is bit-identical by
            // construction: the gather entry point and `fs_iterate` share the same kernel and are
            // handed the same texel-center coordinate, so this is cost removal, not a quality trade.
            //
            // The tiled + ROI path stays as the fallback for the one regime the gather cannot bound:
            // a gather batch is a handful of pixels, so its dispatch is one pixel's entire dependent
            // chain and no batch size shortens it, whereas a tile can be split along the ITERATION
            // axis. `gather_dispatch_safe` asks the chunk pricer the same question it asks for a
            // tile, so the two agree on what "too long for one dispatch" means. Either way an
            // ADMITTED pass runs to completion (its steps are already spent against the budget);
            // an `Err` is a genuine device failure, and we keep the merge earlier passes built.
            let coords: Vec<[u32; 2]> =
                glitch.iter().map(|&i| [(i % w) as u32, (i / w) as u32]).collect();
            // Both branches yield the same thing: the G-buffer for `glitch` (and its aux plane, when
            // the frame carries the final angle), in `glitch` order.
            let (pass, pass_aux) = if fractadyne_gpu::gather_dispatch_safe(&r) {
                let gp = gather.get_or_insert_with(|| fractadyne_gpu::GatherPass::new(device));
                match gp.run(device, queue, &r, &coords, CORRECT_WORK_BUDGET, None) {
                    Ok(g) => {
                        for (c, v) in counters.iter_mut().zip(g.counters) {
                            *c += v;
                        }
                        max_dispatch_ms = max_dispatch_ms.max(g.max_dispatch_ms);
                        debug_assert_eq!(g.pixels.len(), glitch.len() * 4);
                        (g.pixels, g.aux)
                    }
                    Err(_) => break,
                }
            } else {
                let mut roi = vec![false; w * h];
                for &i in &glitch {
                    roi[i] = true;
                }
                match fractadyne_gpu::render_iter_tiled_aux(
                    device, queue, &r, CORRECT_WORK_BUDGET, None, Some(&roi), Some(&iter_scaffold),
                ) {
                    Ok(p) => {
                        for (c, v) in counters.iter_mut().zip(p.counters) {
                            *c += v;
                        }
                        iterate_ms += p.iterate_ms;
                        max_dispatch_ms = max_dispatch_ms.max(p.max_dispatch_ms);
                        (texels_at(&p.pixels, &glitch), texels_at(&p.aux, &glitch))
                    }
                    Err(_) => break,
                }
            };
            refs_used += 1;
            // Adopt pixels this reference resolved (no longer glitched). `k` indexes the pass
            // result, `i` the full frame — the pass only ever held the glitched pixels.
            for (k, &i) in glitch.iter().enumerate() {
                if pass[k * 4] >= -1.5 {
                    merged[i * 4..i * 4 + 4].copy_from_slice(&pass[k * 4..k * 4 + 4]);
                    if !merged_aux.is_empty() {
                        merged_aux[i * 4..i * 4 + 4].copy_from_slice(&pass_aux[k * 4..k * 4 + 4]);
                    }
                }
            }
        }
        // Residual glitches after the final pass (0 = fully corrected). `residual` keeps meaning
        // "pixels correction could not resolve" — the selftest's convergence checks assert it
        // reaches 0 — even though they are now filled below instead of left as sentinels.
        let leftover: Vec<usize> = (0..w * h).filter(|&i| merged[i * 4] < -1.5).collect();
        let residual = leftover.len();
        // ⭐THE RESIDUAL WAS PAINTED BLACK. A pixel still flagged when the loop stopped (its
        // reference cap or work box) kept the -2 sentinel, and the color pass renders anything
        // negative as INTERIOR. `--glitch-audit` (2026-09-28) checked the pixels correction changes
        // against the arbitrary-precision oracle. EVERY one it made worse was one of these: 15 of
        // 120 sampled, with 312–2,892 such pixels per scene. The plain render of the same pixel
        // agreed with the oracle. So they get the base reference's plain value: the base pass with
        // flagging off, which is exactly what `--no-glitch` computes.
        if !leftover.is_empty() {
            let mut r = req.clone();
            r.glitch_on = 0;
            let coords: Vec<[u32; 2]> = leftover.iter().map(|&i| [(i % w) as u32, (i / w) as u32]).collect();
            let plain: Option<(Vec<f32>, Vec<f32>)> = if fractadyne_gpu::gather_dispatch_safe(&r) {
                let gp = gather.get_or_insert_with(|| fractadyne_gpu::GatherPass::new(device));
                gp.run(device, queue, &r, &coords, CORRECT_WORK_BUDGET, None).ok().map(|g| {
                    for (c, v) in counters.iter_mut().zip(g.counters) {
                        *c += v;
                    }
                    max_dispatch_ms = max_dispatch_ms.max(g.max_dispatch_ms);
                    (g.pixels, g.aux)
                })
            } else {
                let mut roi = vec![false; w * h];
                for &i in &leftover {
                    roi[i] = true;
                }
                fractadyne_gpu::render_iter_tiled_aux(device, queue, &r, CORRECT_WORK_BUDGET, None, Some(&roi), Some(&iter_scaffold))
                    .ok()
                    .map(|p| {
                        for (c, v) in counters.iter_mut().zip(p.counters) {
                            *c += v;
                        }
                        iterate_ms += p.iterate_ms;
                        max_dispatch_ms = max_dispatch_ms.max(p.max_dispatch_ms);
                        (texels_at(&p.pixels, &leftover), texels_at(&p.aux, &leftover))
                    })
            };
            // A device error here keeps the sentinels, exactly as before this pass existed.
            if let Some((px, aux)) = plain {
                for (k, &i) in leftover.iter().enumerate() {
                    merged[i * 4..i * 4 + 4].copy_from_slice(&px[k * 4..k * 4 + 4]);
                    if !merged_aux.is_empty() {
                        merged_aux[i * 4..i * 4 + 4].copy_from_slice(&aux[k * 4..k * 4 + 4]);
                    }
                }
            }
        }
        if crate::diag::trace_on("glitch") {
            crate::diag::trace(
                "glitch",
                format!(
                    "correction done: refs={refs_used} residual={residual} in {:.1}s, max_dispatch={max_dispatch_ms:.0}ms",
                    t_glitch.elapsed().as_secs_f64()
                ),
            );
        }
        Some(CorrectedIter { pixels: merged, aux: merged_aux, refs_used, residual, counters, iterate_ms, max_dispatch_ms })
    }

    /// Full glitch-corrected offscreen render → colored image. Runs multi-reference correction on
    /// the iteration buffer, then colors it. Returns `None` (caller falls back to a normal export)
    /// when the size exceeds the GPU's single-texture limit — tiling is future work — or the
    /// coloring needs running orbit statistics the merged buffer can't carry (it carries the final
    /// angle, which is read off the final z).
    /// `req` is the caller's already-built request, reused for the COLOR pass. ⭐⭐**Passing it
    /// saves a whole second reference build** — the color pass reads the merged iteration buffer
    /// and never touches the orbit, so building one here was pure waste. Measured at 2.37e4000×:
    /// two identical bignum builds of 430 s and 400 s for a render whose GPU work was **0.58 s**,
    /// and the second existed only to fill in a struct the colorer ignores. `None` (the selftest,
    /// which has no request) falls back to building one exactly as before.
    pub(crate) fn render_export_corrected(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        vp: &Viewport,
        julia: bool,
        width: u32,
        height: u32,
        req: Option<&fractadyne_gpu::ExportRequest>,
        budget: CorrectionBudget,
    ) -> Option<fractadyne_gpu::ExportResult> {
        // The multi-reference ITERATION is tiled + work-bounded (see render_corrected_iter),
        // but the final COLOR pass still colors the merged buffer in one un-tiled texture set
        // (≈ 32 B/px), so this path is still bounded by the GPU's max 2-D texture dimension and a
        // conservative area cap to avoid OOM. Above either, fall back to the tiled (uncorrected)
        // path. ~32 MP covers 4K/5K/6K comfortably. `budget` work-boxes the correction loop.
        const MAX_CORRECT_PX: u64 = 32_000_000;
        // ⛔⭐The export's supersampling. This path used to iterate and color at ONE sample a pixel
        // whatever the export asked for, and said nothing: every view it corrects (the
        // non-holomorphic families, and every Julia view) lost its `--ss` / Anti-alias setting. Now
        // the correction runs on the supersampled frame — `ss` texels a pixel along each axis, the
        // normalized export's shape — and the color pass averages them as `render_export` does.
        // (`None`, the selftest's correction checks, has no export settings: one sample, as before.)
        let ss = req.map_or(1, |r| r.ss.max(1));
        let (iw, ih) = (width * ss, height * ss);
        let max_dim = device.limits().max_texture_dimension_2d;
        if self.coloring.accumulates_as_it_runs() {
            return None;
        }
        if iw > max_dim || ih > max_dim || (iw as u64) * (ih as u64) > MAX_CORRECT_PX {
            // Said, not silent: the caller's fallback is the plain export, which keeps the
            // supersampling and does not correct.
            crate::diag::log_line(
                "export",
                &format!(
                    "glitch correction: skipped — {width}x{height} at {ss}x{ss} samples is {iw}x{ih}, past the corrected path's {} Mpx; rendering uncorrected",
                    MAX_CORRECT_PX / 1_000_000
                ),
            );
            return None;
        }
        // The correction loop's request at the supersampled size (its reference is the caller's,
        // cloned — only the frame grows). At `ss = 1` the caller's own request, as before.
        let grown;
        let iter_req = match req {
            Some(r) if ss > 1 && r.width == width && r.height == height => {
                let mut q = r.clone();
                q.width = iw;
                q.height = ih;
                q.ss = 1;
                grown = q;
                Some(&grown)
            }
            other => other,
        };
        let ci = self.render_corrected_iter(device, queue, vp, julia, iw, ih, 64, iter_req, budget)?;
        // ⚠The size guard is load-bearing: a request built for a different frame size would color
        // the merged buffer against the wrong dimensions. Both real callers pass their own
        // `req.width`/`req.height` as `width`/`height`, so it holds; anything else rebuilds.
        let built;
        let req = match req {
            Some(r) if r.width == width && r.height == height => r,
            _ => {
                let mut q = self.current_export_request_for(vp, julia);
                q.width = width;
                q.height = height;
                built = q;
                &built
            }
        };
        let mut res = fractadyne_gpu::color_iter_aux_ss(device, queue, req, &ci.pixels, &ci.aux, ss).ok()?;
        // color_iter_aux_ss only colors; carry the correction's accumulated counters/time so
        // the perf line and counters reflect what the multi-reference render actually did.
        res.counters = ci.counters;
        res.iterate_ms = ci.iterate_ms;
        // The color pass is one small dispatch; the correction loop is where a submission can run
        // long, so the reported peak must be the max of the two rather than the colorer's alone.
        res.max_dispatch_ms = res.max_dispatch_ms.max(ci.max_dispatch_ms);
        Some(res)
    }

    /// Map the palette onto the escape range `[clo, chi]` in `req`, as a normalized export does: with
    /// normalize on, the `cycle` slider means palette SWEEPS across the range; log only when the
    /// user asked for it (`log_palette`) — never switched by the range itself, so a sequence of frames
    /// whose range crosses a threshold keeps one mapping. Shared with zoom-video assembly.
    pub(crate) fn apply_norm_range(&self, req: &mut fractadyne_gpu::ExportRequest, clo: f32, chi: f32) {
        let range = (chi - clo).max(1.0);
        let sweeps = 0.5 + self.coloring.cycle * 6.0;
        if self.coloring.transfer != fractadyne_core::coloring::Transfer::Linear {
            // A curve (log, the roots, square: C2) — the shader takes v to T(v − lo), so the span is
            // measured through the curve and it subtracts `lo` itself (hence no −clo·cycle term).
            req.norm_mode = self.coloring.transfer.gpu_id();
            req.norm_lo = clo;
            req.cycle = sweeps / curve_span(range, self.coloring.transfer);
            req.offset = self.coloring.offset;
        } else {
            req.cycle = sweeps / range;
            req.offset = -clo * req.cycle + self.coloring.offset;
        }
    }

    /// Equalize colors on a normalized export's map ([`Self::apply_norm_range`]'s, coloring plan C6):
    /// the share asked for, of the remap of `q`, the frame's own escape values, over the window
    /// `[clo, chi]` and its curve (the user's, as the export's map: never switched by the range). A
    /// linear map is rewritten about its floor, the same colors. Smooth only.
    pub(crate) fn apply_norm_eq(&self, req: &mut fractadyne_gpu::ExportRequest, clo: f32, chi: f32, q: &fractadyne_core::coloring::Quantiles) {
        let share = self.coloring.equalize;
        if !(share > 0.0) || self.coloring.color_method != crate::ColorMethod::Smooth || !(chi > clo) {
            return;
        }
        let t = self.coloring.transfer;
        let sweeps = 0.5 + self.coloring.cycle * 6.0;
        if t == fractadyne_core::coloring::Transfer::Linear {
            req.norm_mode = 0;
            req.norm_lo = clo;
            req.cycle = sweeps / (chi - clo).max(1.0);
            req.offset = self.coloring.offset;
        }
        let knots = fractadyne_core::coloring::eq_knots(q, clo as f64, chi as f64, t);
        req.equalize = Some(fractadyne_gpu::Equalize { share, sweeps, knots });
    }

    /// **Auto-normalized** export: color the smooth-iter field with the palette CYCLE mapped to the
    /// frame's actual escape-value range, instead of the fixed `cycle`. At extreme depth the
    /// smooth-iter counts are ~1e5–1e6 and vary steeply, so a fixed cycle aliases a correct escape
    /// field into per-pixel speckle (corpus 14/15). Two passes: the tiled iteration buffer
    /// (`render_iter_tiled`, any size), then a CPU min/max over the escaped pixels to set
    /// `cycle = sweeps/range`, `offset = -min·cycle`, then color; supersampled and box-downsampled.
    /// Returns `None` (caller falls back to the normal export) for a method not colored by the escape
    /// count (any but Smooth: its value is not in the count's range), a frame that accumulates a
    /// statistic (the final angle alone, for the angle colorings, is carried), an all-interior
    /// frame (nothing to normalize), or a supersampled size past the single-texture color cap.
    /// `prev_smoothed` carries the EMA of the escape-value range from earlier frames of a TOUR, so
    /// the palette mapping does not BREATHE frame to frame: normalizing each frame to its own
    /// independent min/max makes a video shimmer as the range wanders. `None` (a single GUI export)
    /// colors with the frame's own measured range, unchanged. Returns the new smoothed range for
    /// the caller to carry forward.
    pub(crate) fn render_export_normalized(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        vp: &Viewport,
        julia: bool,
        width: u32,
        height: u32,
        ss: u32,
        norm: NormRange,
        precomputed: Option<RecomputeResult>,
        base: Option<&fractadyne_gpu::ExportRequest>,
        work_budget: u64,
    ) -> Option<(fractadyne_gpu::ExportResult, NormReading)> {
        const MAX_PX: u64 = 40_000_000; // single-texture color pass (~6K·6K); above → fall back
        // Legacy render-order smoothing (see [`NormRange::Ema`]): α = 0.2 lags a range that only
        // grows, and the distribution with it.
        const NORM_EMA_ALPHA: f32 = 0.2;
        let ss = ss.max(1);
        let (iw, ih) = (width * ss, height * ss);
        let max_dim = device.limits().max_texture_dimension_2d;
        if iw > max_dim
            || ih > max_dim
            || (iw as u64) * (ih as u64) > MAX_PX
            || self.coloring.accumulates_as_it_runs()
            || !self.coloring.color_method.can(crate::Capability::NormalizedExport)
        {
            return None;
        }
        // Reuse the tour pipeline's precomputed reference when present (the normalized path builds
        // the same reference the normal path would, so the pipeline's cost-hiding still applies).
        //
        // ⭐Or the CALLER's request, when it has one (`base`): a CLI `--render --normalize` had
        // already built it, and this built it again — the same orbit twice on the main thread
        // (2026-09-27, 4.2e275 corpus scene: two identical `building reference [export]` crumbs,
        // 0.64 s each). The caller's request is also the one carrying the export's aspect FIT
        // (`build_export_job`'s contain span), which a fresh build here does not apply — though no
        // case has been measured where that changed the picture (the two corpus scenes checked
        // came out pixel-identical either way).
        let mut req = match (base, precomputed) {
            (Some(b), None) => b.clone(),
            (_, precomputed) => self.current_export_request_with_ref(vp, julia, precomputed),
        };
        req.width = iw;
        req.height = ih;
        req.ss = 1;
        // Pass 1 — supersampled iteration buffer (tiled → bounded dispatches, any size). The
        // caller-supplied `work_budget` keeps each tile's dispatch under the OS watchdog for a
        // shallow-view/high-iter tour frame (see `render_export`'s `work_budget`).
        let iter = self.normalized_iterate(device, queue, &req, work_budget)?;
        let (clo, chi) = match norm {
            // A time-keyed range is applied EXACTLY — no measurement reduction, and no
            // all-interior fallback: a frame with nothing escaped keeps the sequence's mapping
            // (the interior color is range-independent anyway) instead of silently flipping to
            // the un-normalized path for one frame, which was itself a mapping discontinuity.
            NormRange::Fixed(r, _) => r,
            NormRange::OwnFrame | NormRange::Anchor | NormRange::Ema(_) => {
                // Escape-value range over escaped pixels (channel 0 = smooth iter; < 0 = interior).
                let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                for px in iter.pixels.chunks_exact(4) {
                    let v = px[0];
                    if v >= 0.0 {
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                }
                if hi < lo {
                    return None; // all-interior frame: nothing to normalize → normal path
                }
                // A single export (`OwnFrame`, and `Ema(None)`) uses the frame's own range,
                // byte-identical to the original behavior.
                match norm {
                    NormRange::Ema(Some(((plo, phi), _))) => (
                        plo + NORM_EMA_ALPHA * (lo - plo),
                        phi + NORM_EMA_ALPHA * (hi - phi),
                    ),
                    _ => (lo, hi),
                }
            }
        };
        self.apply_norm_range(&mut req, clo, chi);
        // Equalize colors (C6): the distribution the map is equalized by. A single export's is the
        // frame's own; a tour frame's the blend of its keyframes' (C6b: time-keyed like its range,
        // so its colors do not flicker as a distribution measured frame by frame would); the legacy
        // fallback's eased as its range is. A keyframe's measurement always takes it, for the frames
        // around it to blend; the others only when the map is equalized.
        let equalizing = self.coloring.equalize > 0.0;
        let eq = match norm {
            NormRange::Fixed(_, q) => q,
            NormRange::Anchor => buffer_quantiles(&iter.pixels),
            NormRange::OwnFrame => equalizing.then(|| buffer_quantiles(&iter.pixels)).flatten(),
            NormRange::Ema(prev) => equalizing.then(|| buffer_quantiles(&iter.pixels)).flatten().map(|own| match prev.and_then(|p| p.1) {
                Some(p) => fractadyne_core::coloring::quantiles_zip(&p, &own, |a, b| a + NORM_EMA_ALPHA * (b - a)),
                None => own,
            }),
        };
        if let Some(q) = &eq {
            self.apply_norm_eq(&mut req, clo, chi, q);
        }
        // Pass 2 — color the buffer with the normalized cycle.
        let mut res = fractadyne_gpu::color_iter_aux_ss(device, queue, &req, &iter.pixels, &iter.aux, 1).ok()?;
        // Box-downsample the supersampled colored buffer to the output resolution.
        if ss > 1 {
            let (ow, oh) = (width as usize, height as usize);
            let sw = iw as usize;
            let inv = 1.0 / (ss * ss) as f32;
            let mut out = vec![0.0f32; ow * oh * 4];
            for oy in 0..oh {
                for ox in 0..ow {
                    for c in 0..4 {
                        let mut s = 0.0f32;
                        for dy in 0..ss as usize {
                            for dx in 0..ss as usize {
                                s += res.pixels[((oy * ss as usize + dy) * sw + ox * ss as usize + dx) * 4 + c];
                            }
                        }
                        out[(oy * ow + ox) * 4 + c] = s * inv;
                    }
                }
            }
            res.pixels = out;
        }
        res.width = width;
        res.height = height;
        res.ss = ss;
        res.iterate_ms = iter.iterate_ms;
        res.counters = iter.counters;
        // Same as the corrected path: the iterate pass is where a submission runs long, so the
        // reported peak is the max of the two, not the colorer's 0.0 alone.
        res.max_dispatch_ms = res.max_dispatch_ms.max(iter.max_dispatch_ms);
        res.tiles_total = iter.tiles_total;
        res.tiles_chunked = iter.tiles_chunked;
        res.chunk_passes = iter.chunk_passes;
        res.max_dispatch_work = iter.max_dispatch_work;
        Some((res, ((clo, chi), eq)))
    }

    /// Pass 1 of [`Self::render_export_normalized`]: the iteration buffer, split across the cards
    /// `--render … --gpus` opened (`export_extra`) when the request splits, else on `device` alone.
    /// ⭐Before this, a normalized export never split: 17 of the benchmark kit's 35 scenes
    /// (2026-11-15, every one of them `--normalize`) opened the second card, rendered on the first
    /// and logged neither "split across" nor "cannot be split". The split gives the single card's
    /// iteration values (same tile grid; same-class cards compute them alike), so the range and
    /// the colors that follow are the same.
    fn normalized_iterate(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        req: &fractadyne_gpu::ExportRequest,
        work_budget: u64,
    ) -> Option<fractadyne_gpu::ExportResult> {
        // A frame that carries the final angle (coloring plan D1) splits too: each card reads back
        // its tiles' aux plane beside their iteration values (`TileOut::aux`).
        if !self.export_extra.is_empty() {
            let (devices, names, adapters) =
                crate::export::split_devices((device, queue, &self.gpu_name), &self.export_extra);
            let limits: Vec<eframe::wgpu::Limits> = devices.iter().map(|(d, _)| d.limits()).collect();
            if devices.len() > 1 && req.ss == 1 && fractadyne_gpu::export_splits(&limits, req) {
                let (progress, cancel) = (std::sync::atomic::AtomicU32::new(0), std::sync::atomic::AtomicBool::new(false));
                let t = std::time::Instant::now();
                match fractadyne_gpu::render_iter_multi(&devices, &adapters, req, &progress, &cancel) {
                    Ok((r, shares)) => {
                        crate::export::log_split(&names, &shares, t);
                        return Some(r);
                    }
                    Err(e) => crate::diag::log_line(
                        "render",
                        &format!("--gpus: the normalized iterate could not split ({e}); the window's card renders it"),
                    ),
                }
            } else {
                crate::diag::log_line(
                    "render",
                    "--gpus: this normalized render cannot be split by tile (outside the chunked iterate): the window's card renders it",
                );
            }
        }
        fractadyne_gpu::render_iter_tiled_aux(device, queue, req, work_budget, None, None, None).ok()
    }
}

// ================================================================================================
// impl FractadyneApp - view state queries
// ================================================================================================

impl FractadyneApp {

    /// Has the live view finished resolving — is there anything left for the renderer to do?
    ///
    /// "Resolved" is deliberately NOT "most pixels escaped": a minibrot interior is legitimately
    /// black, and demanding escapes there would wait forever. It is "there is a SETTLED
    /// measurement of this view at its current budget, and either almost nothing is still capped
    /// or the budget cannot be raised any further" — precisely the state in which waiting longer
    /// cannot change the picture. `None` means no settled reading exists yet (the view is moving,
    /// or its first settled frame hasn't landed), which is never "resolved".
    pub(crate) fn view_resolved(&self, view: usize) -> bool {
        let v = view.min(1);
        // (A view whose reference is terminally clamped once short-circuited to `true` here, from a
        // freeze-guard REFUSAL record. Guard v2 (v0.2.40-beta.49/50) installs long partial
        // references at a floor budget instead of refusing them, so nothing is ever refused and
        // that path is gone; a clamped-but-improving view now resolves through the normal settled
        // reading below. See git history / TODO.md for the refusal-loop saga.)
        match self.perf.capped_frac[v] {
            None => false,
            Some(frac) => {
                frac < 0.02
                    || self.perf.budget_maxed[v]
                    || self.perf.iter_plateau[v]
                    || self.perf.iter_exhausted[v]
            }
        }
    }

    /// Is view `view` completely idle — settled, nothing in flight, and no new counter reading to
    /// act on? A settled view that needs no re-iterate produces no counter at all, so "no reading"
    /// on its own is ambiguous: it means either *finished* or *hasn't started yet*. The caller
    /// disambiguates with time (see the settle grace period in `advance_playback_core`); this is
    /// only the "nothing is happening" half.
    pub(crate) fn view_idle(&self, view: usize) -> bool {
        let v = view.min(1);
        self.perf.capped_frac[v].is_none()
            && self.recompute_rx[v].is_none()
            && !self.perf.tile_pending[v]
    }
}

// ================================================================================================
// impl FractadyneApp - the tiled settle
// ================================================================================================

impl FractadyneApp {

    /// Advance a view's tiled settle by one tile and return its rect (base px). Grid geometry is
    /// frozen at grid start; the cursor walks the tiles CENTER-OUT, so the part of the image the
    /// user is looking at sharpens first. Returns a zero-area "hold" rect when another view already
    /// spent this frame's tile (two budget-sized dispatches in one submission could pair up past the
    /// watchdog), and repeats the final rect once the grid is complete (the GPU dedupes it, so a
    /// finished view costs nothing per frame).
    /// How many budget-sized dispatches this view's settle may spend, taken from what the FRAME
    /// needs rather than from how large its budget happens to be.
    ///
    /// The fixed 16 was the binder on settled resolution, and it is why an explicit iteration count
    /// could not be honored. At the 8.8e94× three-spar the field HUD reads `iterate 1.3 ms (GPU)`
    /// against `budget 3.00e11` — the budget is pinned at `TDR_STEPS_CEIL`, so a "budget-sized"
    /// tile actually costs 1.3 ms, not the ~900 ms the count of 16 was chosen against. Sixteen of
    /// those is ~21 ms of GPU work, and the frame STILL renders shrunk because 16 × 3e11 cannot
    /// cover it. None of that is a cost the hardware refused to pay; it is an allowance nobody
    /// measured.
    ///
    /// ⚠**The allowance IS the settled resolution ceiling**: the shrink below fits
    /// `frame_px · iter ≤ tdr_steps × max_tiles`, so a view can never render more than
    /// `max_tiles × budget` pixels' worth however long it sits there. That is why the replaced
    /// form — `TDR_TILES_CEIL` once `budget_base(fe_budget) >= EXPLICIT_DISPATCH_CAP`, else
    /// `TDR_MAX_TILES` — was wrong in a way no amount of waiting could recover from. A CONVERGED
    /// budget is by construction "whatever measured `TDR_EXPLICIT_BUDGET_MS`", so thresholding on
    /// its magnitude is a per-step RATE test in disguise: a view slower than ~2e10 nominal steps
    /// per 400 ms (≈50 Gsteps/s) earned sixteen dispatches and stayed a mosaic, while a view one
    /// percent faster got 512 and went native in the same frame. Measured 2026-08-15 on the
    /// reporter's own view and gesture (`validation/pixellation-repro.ps1`, 3 runs):
    ///
    /// ```text
    /// 14.869s  bud=1.538e10  maxt=16   res=81x46      ← 4% of a 1920x1102 panel
    /// 14.923s  bud=2.307e10  maxt=512  res=100x57     ← the budget crossed 2e10
    /// 14.942s  bud=2.307e10  maxt=512  res=1920x1102  ← native, one frame later
    /// 22.163s  install v0: len=256001 partial → 3554457 complete   (clamp lifted ⇒ budget ÷8)
    /// 22.316s  bud=6.487e9   maxt=16   res=53x30      ← native to 3% linear, for 2.2 s
    /// ```
    ///
    /// The reported "pixelated until I nudge the window" is that same step function seen from the
    /// losing side: a nudge moves the view a fraction of a percent onto a reference on the other
    /// side of the threshold. Nothing about the picture, the reference, or the hardware changes.
    ///
    /// ⚠**This raises the NUMBER of safe dispatches, never the size of one** — the tiles are still
    /// individually sized by `tdr_steps`, so per-dispatch watchdog exposure is unchanged. That
    /// distinction is the whole reason the fix goes here and NOT into `TDR_STEPS_CEIL`: cost is
    /// data-dependent, not hardware-dependent (the same nominal count measured 114 ms at one
    /// location and 1147 ms at another on the SAME GPU), so a budget allowed to outgrow the ceiling
    /// on a BLA-effective view would submit a multi-second dispatch the instant the view panned
    /// into an interior where BLA cannot skip. A tile COUNT carries no such hazard: a costly tile
    /// measures slow, and the next grid is smaller.
    fn settle_max_tiles(&self, vidx: usize, frame_px: u64, gpu_iter: u32, tdr_steps: u64) -> u64 {
        // While the budget is still CLIMBING, keep the allowance at the old fixed count. Not for
        // safety — each tile is budget-sized either way — but for feedback: a short grid completes
        // quickly, and completing is what lets the geometry pin step aside and re-form sharper at
        // the larger budget. Handing a still-climbing budget what the frame needs would be far
        // worse than merely wasteful at a high explicit count: at the 4.0e8 bootstrap and 4,000,000
        // iterations the need is ~21,000 tiles, so it would clamp to 512 tiles of TEN pixels a
        // side — each one latency-bound at a few hundred ms regardless of how few pixels it
        // covers — and the geometry pin would hold that 296×170 grid for every one of those frames
        // before it could re-form. Sixteen tiles gets the same information in sixteen frames.
        // (`fe_budget == 0` — never measured — is the same case: the first reading moves it off
        // zero, and the wall-clock fallback guarantees readings even without TIMESTAMP_QUERY.)
        if !self.perf.fe_budget_ok[vidx] {
            return crate::tunables::cost().tdr_max_tiles;
        }
        // CONVERGED: grant exactly what native resolution costs, and nothing beyond it. `ss` is not
        // in this estimate — it is capped later against the same budget and the AA ramp only runs
        // after the grid completes, so counting it here would shrink the resolution to buy
        // supersampling, which is the wrong trade for a view that is currently a mosaic.
        let need = frame_px.saturating_mul(gpu_iter.max(1) as u64).div_ceil(tdr_steps.max(1));
        need.clamp(crate::tunables::cost().tdr_max_tiles, crate::tunables::cost().tdr_tiles_ceil)
    }

    fn next_settle_tile(
        &mut self,
        vidx: usize,
        resolution: Resolution,
        ss: u32,
        gpu_iter: u32,
        tdr_steps: u64,
    ) -> ([u32; 4], bool) {
        // ⭐A grid about to FREEZE its geometry waits while the learned budget is unconfident (B4;
        // `GRID_CONFIDENCE_WAIT_FRAMES`). The side is sized from `tdr_steps` here, which is the
        // admission, and an unconfident admission is the opening guess; a view is often unconfident
        // for the first frames of a settle, and a grid sized then keeps tiles of the guess for its
        // whole life (5.4e7 steps against 1.45e10 on the RTX 3080 trap). The coarse arm frame's own
        // reading usually lands a few frames later; past the wait the grid starts at the admission.
        let freezes = !matches!(
            self.perf.tile_state[vidx].as_ref().and_then(|g| g.geo),
            Some(g) if g.0 == resolution && g.1 == ss
        );
        if freezes && !self.perf.admission[vidx].2 && crate::tunables::cost().admission == 1 {
            let since = *self.perf.grid_wait_from[vidx].get_or_insert(self.perf.frame_idx);
            if self.perf.frame_idx.saturating_sub(since) < crate::tunables::GRID_CONFIDENCE_WAIT_FRAMES {
                self.perf.tile_pending[vidx] = true;
                return ([0, 0, 0, 0], false);
            }
        } else {
            self.perf.grid_wait_from[vidx] = None;
        }
        // Read before `state` borrows the grid (the hold below uses them).
        let outstanding = self.perf.view_outstanding(vidx);
        let last_done = self.perf.view_last_done(vidx);
        let reg_age = crate::app_micros().saturating_sub(self.perf.view_reg_at[vidx]);
        let Some(state) = self.perf.tile_state[vidx].as_mut() else {
            return ([0, 0, 0, 0], false); // unreachable: `tiling` guarantees an armed state
        };
        // Freeze geometry on the first tile: the side is what one dispatch budget affords at this
        // ss/iteration count, so every tile lands near TDR_BUDGET_MS. A mid-grid budget update
        // reshapes nothing; it applies to the NEXT grid (or the next ss stage).
        let (res, geo_ss, side) = match state.geo {
            Some(g) if g.0 == resolution && g.1 == ss => g,
            _ => {
                let per_px = (gpu_iter.max(1) as u64).saturating_mul((ss as u64) * (ss as u64));
                let side = ((tdr_steps / per_px.max(1)) as f64).sqrt() as u32;
                let side = side.clamp(16, resolution[0].max(resolution[1]).max(16));
                state.geo = Some((resolution, ss, side));
                state.next = 0;
                state.row = 0;
                bl::emit(vidx, bl::Kind::GridStart, bl::pack_res(resolution[0], resolution[1]), side, 0.0);
                (resolution, ss, side)
            }
        };
        let _ = geo_ss;
        let cols = res[0].div_ceil(side).max(1);
        let rows = res[1].div_ceil(side).max(1);
        let n = cols * rows;
        // Center-out visit order: sort tile indices by their center's distance from the grid center.
        // n ≤ TDR_TILES_CEIL, so sorting per frame is trivial.
        let mut order: Vec<u32> = (0..n).collect();
        let (cx, cy) = ((cols as f64 - 1.0) / 2.0, (rows as f64 - 1.0) / 2.0);
        let dist = |i: u32| {
            let (x, y) = ((i % cols) as f64 - cx, (i / cols) as f64 - cy);
            x * x + y * y
        };
        order.sort_by(|&a, &b| dist(a).partial_cmp(&dist(b)).unwrap_or(std::cmp::Ordering::Equal));
        let done = state.next >= n;
        let idx = order[state.next.min(n - 1) as usize];
        let rect = |i: u32| {
            let x = (i % cols) * side;
            let y = (i / cols) * side;
            [x, y, side.min(res[0] - x), side.min(res[1] - y)]
        };
        if done {
            self.perf.tile_pending[vidx] = false;
            // Repeat the final rect: (key, tile) unchanged → GPU skips. `false` because no pass
            // runs — pricing this as a dispatch feeds the cost controller a frame interval with
            // no work behind it, and the corner rect it repeats is far under budget size, so
            // every such "reading" is discarded and the budget never moves off the bootstrap.
            // The rect LAST SENT, which after strips is the final strip, not the whole tile.
            let last = if state.last[2] > 0 && state.last[3] > 0 { state.last } else { rect(idx) };
            return (last, false);
        }
        // The piece of this tile that fits the admission (B4): the whole tile unless the admission
        // has dropped below the grid's frozen tile size since the grid started.
        let piece = if crate::tunables::cost().admission == 1 {
            let per_row = (rect(idx)[2] as u64)
                .saturating_mul((ss as u64) * (ss as u64))
                .saturating_mul(gpu_iter.max(1) as u64);
            settle_strip(rect(idx), state.row, per_row, tdr_steps)
        } else {
            rect(idx)
        };
        // Hold while the OTHER view is busy: its tile (turn token), its own budget-sized
        // re-iterate (two ~TDR_BUDGET_MS dispatches in one egui submission pair up toward the
        // watchdog), or the user interacting in it (a ~1 s tile per frame would pin the
        // interactive panel at ~1 fps for the grid's whole duration). Draw order means the
        // guard sees the other view's markers one frame late in one direction — a residual,
        // rare single overlap, still inside the watchdog with TDR_BUDGET_MS' ~2.2x margin.
        // …and behind THIS view's own work still in the GPU queue (`settle_tile_waits`). Tiles used
        // to go out one per frame, and on the RX 6800 XT four of them queued behind one another. The
        // present gate keeps serving the snapshot meanwhile, and `tile_pending` keeps the repaints
        // coming that notice the completion.
        if settle_tile_waits(outstanding, last_done, tile_steps(piece, ss, gpu_iter), reg_age) {
            self.perf.tile_pending[vidx] = true;
            return ([0, 0, 0, 0], false);
        }
        let overdue = outstanding > 0
            && reg_age > crate::tunables::SETTLE_COMPLETION_TIMEOUT_US
            && crate::tunables::cost().settle_serialize == 1;
        if overdue && self.perf.view_overdue_logged[vidx] != self.perf.view_reg_seq[vidx] {
            self.perf.view_overdue_logged[vidx] = self.perf.view_reg_seq[vidx];
            crate::diag::log_line(
                "render",
                &format!(
                    "settle tile: view {vidx}'s queued work has no completion after {} ms — tile released anyway",
                    crate::tunables::SETTLE_COMPLETION_TIMEOUT_US / 1000
                ),
            );
        }
        let other = 1 - vidx;
        let f = self.perf.frame_idx;
        if self.perf.tile_turn == f
            || f.saturating_sub(self.perf.fe_iter_frame[other]) <= 1
            || f.saturating_sub(self.perf.interact_frame[other]) <= 1
        {
            self.perf.tile_pending[vidx] = true;
            return ([0, 0, 0, 0], false);
        }
        self.perf.tile_turn = self.perf.frame_idx;
        let full = rect(idx);
        // For the live-render panel: the tile's rows sent once this piece is, of its rows, and this
        // piece's rows (a strip of a tile too dear for the admission is part of it).
        let sent = (piece[1] - full[1]) + piece[3];
        bl::emit(vidx, bl::Kind::TileSent, idx, (sent.min(0xffff) << 16) | full[3].min(0xffff), piece[3] as f32);
        state.row = (piece[1] - full[1]) + piece[3];
        if state.row >= full[3] {
            state.next += 1;
            state.row = 0;
            if state.next == n {
                bl::emit(vidx, bl::Kind::GridDone, 0, 0, 0.0);
                // What the trap phase animation steps on (`trap_phase_step`): a picture finished at
                // the panel's resolution, for this key.
                self.perf.grid_done[vidx] = Some(state.key);
            }
        }
        state.last = piece;
        self.perf.tile_pending[vidx] = state.next < n;
        (piece, true)
    }
}

// ================================================================================================
// impl FractadyneApp - build_params - the live frame request, staged
// ================================================================================================

/// What a normalized render mapped its palette by: the escape-value range, and the distribution
/// Equalize colors used (coloring plan C6), when it took one.
pub(crate) type NormReading = ((f32, f32), Option<fractadyne_core::coloring::Quantiles>);

/// How a normalized render decides the escape-value range the palette maps onto.
#[derive(Clone, Copy)]
pub(crate) enum NormRange {
    /// Measure this frame and use its own range — single exports (byte-identical to the
    /// pre-enum behavior) — and, when the map is equalized, its own distribution.
    OwnFrame,
    /// A tour's canonical keyframe-anchor measurement: as `OwnFrame`, and the frame's distribution
    /// always (coloring plan C6b), for the frames around it to blend whatever they equalize by.
    Anchor,
    /// Measure, then EMA against the previous smoothed range (α = 0.2), and the distribution knot
    /// by knot the same. The legacy tour
    /// behavior, kept ONLY as the fallback when no time-keyed anchor could be measured
    /// (an all-interior tour): it makes the mapping a function of RENDER HISTORY, which is
    /// exactly the order/resume/shard shimmer the anchors exist to remove.
    Ema(Option<NormReading>),
    /// Apply exactly this range, and equalize by exactly this distribution — the tour's time-keyed
    /// anchor interpolation (`norm_anchor_range`, `norm_anchor_eq`), identical for a frame no
    /// matter when, where, or in what order it renders.
    Fixed((f32, f32), Option<fractadyne_core::coloring::Quantiles>),
}

/// Deterministic work budget for one glitch-corrected render — the replacement for the
/// wall-clock deadline that made corrected output NON-DETERMINISTIC under load (two runs
/// of the same binary differed by 3–101 bytes at e4000; the cut landed wherever load put
/// it). Both halves are admission-priced: a reference build or a correction pass that
/// would exceed its half never starts, so the cut point is a function of the REQUEST
/// alone. Wall time now scales with hardware like every other budgeted stage; the export
/// dialog's cancel remains the interactive out.
#[derive(Clone, Copy)]
pub(crate) struct CorrectionBudget {
    /// CPU half: reference builds (front + per-pass orbit + BLA), in steps × bits².
    pub(crate) cpu_bits2: u64,
    /// GPU half: nominal iterate steps (pixels × iterations), base + passes.
    pub(crate) gpu_steps: u64,
}

impl CorrectionBudget {
    /// The standard budget (`GLITCH_CPU_BUDGET` / `GLITCH_GPU_BUDGET`) — the old 120 s
    /// responsiveness intent, restated in deterministic work.
    pub(crate) fn standard() -> Self {
        Self { cpu_bits2: crate::GLITCH_CPU_BUDGET, gpu_steps: crate::GLITCH_GPU_BUDGET }
    }
    /// No bound — the selftest's convergence checks, which assert full correction.
    pub(crate) const UNBOUNDED: Self = Self { cpu_bits2: u64::MAX, gpu_steps: u64::MAX };
}

/// The admission price of ONE correction-pass reference build, in steps × bits²: the
/// orbit walk plus the fresh BLA tree, priced at 2× the orbit's `iter × precision²` ask.
/// Priced by the ASK (deterministic), never by what a build actually consumed — an orbit
/// that escapes early still admitted what it might have cost. Shared by the loop and the
/// selftest determinism check so the two can never drift.
pub(crate) fn glitch_build_price(iter: u32, precision: usize) -> u64 {
    2u64.saturating_mul(iter as u64)
        .saturating_mul((precision as u64).saturating_mul(precision as u64))
}

/// One frame's work-budget decisions — `build_params`'s budget stage output
/// (`bp_frame_budget`): the affordable pixel/iteration shape before tiling and path select.
struct BudgetPlan {
    /// Native-resolution texel count of the ask (before `res_scale`).
    px: u64,
    /// Perturbation-priced frame (df32/floatexp) rather than direct.
    is_pert: bool,
    /// The per-frame step budget the watchdog controller granted.
    budget: u64,
    /// Hard iteration ceiling for the ask (`MAX_ITER_LIMIT` on both branches).
    iter_cap: u32,
    /// This frame's live iteration ask (budget-capped, boost-applied).
    gpu_iter: u32,
}

/// `bp_chunk_tiling`'s output: this frame's chunked-walk dispatch (if the frame is
/// chunk-governed) and whether the budget-climb probe forced a re-measure.
struct ChunkPlan {
    /// The iteration range `[cursor, end)` this frame dispatches; `None` = not chunk-governed.
    chunk_range: Option<[u32; 2]>,
    /// The walk's pass index (dedupe key for the GPU).
    chunk_idx: u32,
    /// The budget-climb probe fired: this frame re-measures under an unchanged key.
    probe_fired: bool,
    /// A real pass was planned here: a chunk pass or the probe. Whether it DISPATCHES is decided
    /// once, after the freeze verdict (`bp_finish_params`, the one `fe_dispatch_frame` stamp).
    pass: bool,
}

/// `bp_present_gate`'s output: the frame's hold/reveal decision plus the settled-cost
/// bootstrap flag and the color-pass AA widening.
struct PresentGate {
    /// Take the hold snapshot THIS frame (first gated frame of a compose).
    hold_copy: bool,
    /// Serve the held snapshot instead of the live texture.
    display_hold: bool,
    /// The hold is a pin-continue/dirty-texture hold, not a compose hold.
    pin_gate: bool,
    /// Color-pass box-filter width when true supersampling wasn't affordable.
    aa_filter: u32,
}

impl FractadyneApp {

    /// `build_params` stage: bound this frame's GPU work (watchdog budget), run the
    /// adaptive live-iteration probe + the escape-range/gradient drains, and derive the
    /// frame's iteration ask. Body moved verbatim from `build_params`; the stage's whole
    /// interface is scalars in, [`BudgetPlan`] out (every `self` effect is on `perf`, except
    /// the appetite re-pick, which clears the view's reference). W5: the climb is the pure
    /// `decide::decide_iter` over a recorded inputs struct; this gathers its inputs, applies the
    /// state it writes, runs the drains between its traces and records it.
    #[allow(clippy::too_many_arguments)]
    fn bp_frame_budget(
        &mut self,
        center: (f64, f64),
        magnification: f64,
        log2mag: f64,
        fractal: FractalKind,
        julia: bool,
        eff_iter: u32,
        interacting: bool,
        resolution: [u32; 2],
        view_id: u32,
    ) -> BudgetPlan {
        // Bound per-frame GPU work so a single render can't trip the OS GPU watchdog
        // (TDR ≈ 2 s → device-lost crash). Work ≈ texels × iterations = px·ss²·iter.
        //
        // The key balance: a huge iteration count at deep zoom on a large window resolves
        // the boundary's sub-pixel "dust" into per-pixel noise once it starves the budget
        // of resolution/anti-aliasing. So cap the live iteration count at what's affordable
        // at *native* resolution — but never below a zoom-appropriate floor, so deep
        // interiors stay resolved (clamping iterations with no floor was the old
        // uniform-screen bug). Only when even that floor can't fit (extreme depth on a very
        // large window) do we fall back to reducing the iteration-texture resolution.
        let px = (resolution[0].max(1) as u64) * (resolution[1].max(1) as u64);
        // Work budget is *interaction-aware*, the iteration count is NOT. While moving we spend a
        // tight budget (settle spends ~6×); the smaller budget shrinks the iteration-texture
        // resolution (blurrier motion, sharp on settle) via `res_scale` below. Crucially the
        // iteration COUNT stays the zoom-appropriate one in both states: a hard motion cap (was
        // 50k) starves deep views of the iterations needed to escape — past ~1e420× everything
        // reads as interior and the moving frame goes solid black. `zoom_iter_cap` already bounds
        // the count so it never over-resolves sub-pixel "dust"; let resolution, not iterations,
        // absorb the motion budget. (Full-iter deep frames are cheap — reduced res keeps them fast.)
        // floatexp (mode 2, >= PERT_FE_THRESHOLD) costs several× more per iteration than df32, and
        // right at the df32→floatexp crossover the BLA table is still being built off-thread, so the
        // first floatexp frames run the *full* iteration count. At native resolution that single frame
        // can exceed the GPU watchdog (TDR) and freeze the whole app mid-dive — exactly the hang seen
        // when a fast live dive crosses ~1e28×. Shrink the interacting budget for mode 2 so resolution
        // (not the watchdog) absorbs the cost. Settle frames keep the full budget: by then the
        // reference + BLA have landed and the frame is cheap even in floatexp.
        // Deep df32 *perturbation* (1e4× … 1e28×) is as GPU-heavy per moving frame as floatexp, so it
        // needs the same relief: without it a continuous zoom (esp. zoom-OUT, which gets neither
        // pan-reprojection nor the floatexp motion-freeze) renders full-budget ~150 ms frames that
        // pile into the vsync swapchain faster than the GPU drains — the event loop blocks on
        // present and the app hangs ("Not Responding"). Shrink the *moving* budget so resolution
        // absorbs the cost; settle frames keep the full `wb*6`, so the final image is unchanged.
        // `is_fe` is deliberately not bound here: it now matters only inside `frame_cost`, and the
        // two places downstream that mention it do so to explain why they are NOT gated on it.
        let FrameCost { is_pert, budget, iter_cap, .. } = frame_cost(
            self.effective_work_budget(),
            self.live_render_mode(fractal, julia, magnification),
            interacting,
        );
        // ADAPTIVE LIVE ITERATION BUDGET (settled frames only): the climb is the pure
        // `decide::decide_iter` (its notes moved with it), so a recording replays it exactly. Gathered
        // here: the MAXITER reading drained this frame, the reference's evidence for the boost seed,
        // whether a reference build is in flight, and the view's climb state.
        let vb = (view_id as usize).min(1);
        // A stepped Home's stop wants only what its depth wants (`home_stop_iter`): the climb's
        // APPETITE, so its budget is the ask the pass runs at and its readings are judged.
        let eff_iter = crate::render::frame_plan::home_stop_iter(eff_iter, log2mag, interacting, self.perf.hold_home_step[vb]);
        let climb_in = {
            use std::sync::atomic::Ordering::SeqCst;
            let rc = &self.ref_cache[vb];
            let p = &self.perf;
            decide::IterInputs {
                interacting,
                auto_iter: self.render_cfg.auto_iter,
                eff_iter,
                log2mag,
                iter_cap,
                reading: Some(p.maxiter_sink[vb].swap(u64::MAX, SeqCst)).filter(|&r| r != u64::MAX),
                ref_len: rc.orbit_len,
                ref_escaped: seed_evidence(
                    is_pert,
                    rc.ref_pt.is_some(),
                    rc.partial,
                    rc.orbit_tail.as_ref().is_some_and(|t| t.escaped),
                ),
                recompute_in_flight: self.recompute_rx[vb].is_some(),
                state: decide::IterState {
                    boost: p.iter_boost[vb],
                    probe: p.iter_probe[vb],
                    plateau: p.iter_plateau[vb],
                    stall: p.iter_stall[vb],
                    stall_base: p.iter_stall_base[vb],
                    exhausted: p.iter_exhausted[vb],
                    repicked: p.iter_repicked[vb],
                    verdict: p.iter_verdict[vb],
                    capped_frac: p.capped_frac[vb],
                    budget_measured: p.budget_measured[vb],
                    budget_maxed: p.budget_maxed[vb],
                },
            }
        };
        let climb = decide::decide_iter(&climb_in);
        // W6 (U54): the climb's verdict on this frame's MAXITER reading, into the record — a reading
        // judged at another budget used to be dropped without a trace. Why it was not judged comes
        // from the reading's provenance (the counter readback that published it, still on the
        // content sink this frame): the shader ran to a count other than the ask (a missing or
        // partial reference caps it, the SA-skip rescue raises it), or the ask has moved since.
        {
            use crate::diag::frame_record::climb_read;
            let prov = self.perf.content_sink[vb].lock().ok().and_then(|g| g.as_ref().map(|r| r.prov));
            let capped = prov.is_some_and(|p| p.shader_iter != p.ask);
            let code = if !climb.reached_ask {
                climb_read::NONE
            } else if !climb.stale {
                climb_read::JUDGED
            } else if capped {
                climb_read::SHADER_CAP
            } else {
                climb_read::OTHER_ASK
            };
            self.perf.rec[vb].climb_read = code;
            // The provenance gate's two climb terms (`ProvTally`).
            let t = &mut self.perf.prov[vb];
            if code == climb_read::JUDGED && capped {
                t.judged_capped += 1;
                crate::diag::log_line(
                    "render",
                    &format!("⚠PROVENANCE: view {vb}: the climb JUDGED a MAXITER reading the shader ran to a cap, not the ask"),
                );
            }
            if climb_in.interacting || code == climb_read::JUDGED {
                t.settled_discards = 0;
            } else if code == climb_read::OTHER_ASK || code == climb_read::SHADER_CAP {
                t.settled_discards += 1;
                if t.settled_discards == CLIMB_STARVE_READS {
                    t.climb_starved += 1;
                    crate::diag::log_line(
                        "render",
                        &format!(
                            "⚠CLIMB STARVED: view {vb}: {CLIMB_STARVE_READS} settled MAXITER readings discarded in a row, none judged (the last: {})",
                            if code == climb_read::SHADER_CAP { "the shader ran to a cap" } else { "measured at another ask" }
                        ),
                    );
                }
            }
        }
        {
            let (p, s) = (&mut self.perf, &climb.state);
            p.iter_boost[vb] = s.boost;
            p.iter_probe[vb] = s.probe;
            p.iter_plateau[vb] = s.plateau;
            p.iter_stall[vb] = s.stall;
            p.iter_stall_base[vb] = s.stall_base;
            p.iter_exhausted[vb] = s.exhausted;
            p.iter_repicked[vb] = s.repicked;
            p.iter_verdict[vb] = s.verdict;
            p.capped_frac[vb] = s.capped_frac;
            p.budget_measured[vb] = s.budget_measured;
            p.budget_maxed[vb] = s.budget_maxed;
            p.iter_planned[vb] = climb.planned;
        }
        if climb.repick {
            self.ref_cache[vb].ref_pt = None; // force a fresh pick (no reuse-extend)
            self.recompute_rx[vb] = None; // drop any in-flight extend of the poor incumbent
        }
        for e in climb.events.iter().filter(|e| e.before_drains()) {
            e.trace();
        }
        {
            use std::sync::atomic::Ordering::SeqCst;
            let (budget_now, reached_ask) = (climb.budget_now, climb.reached_ask);
            // Drain the escape-range reading (live auto-normalization input) and EMA it — the
            // range moves smoothly with the view, and the EMA keeps the derived palette mapping
            // from flickering frame to frame.
            // Local-gradient drain: `(Σ×16) << 32 | (n + 1)`; 0 = never published this frame.
            // Decide-once-and-hold for the live normalization mapping (`norm_feed_decision`):
            // the signature is the view + the iteration ask. Computed here, applied to BOTH
            // drains below, and the lock is taken when the RANGE adopts (the gradient may
            // arrive on its own; it must not lock a mapping whose range is still the old view's).
            let rot = if vb == 1 { self.julia_viewport.rotation } else { self.viewport.rotation };
            let nsig = norm_signature(center.0, center.1, log2mag, budget_now, fractadyne_core::rotation_bits(rot));
            // This frame's signature travels WITH the render it is about to submit and comes back
            // attached to that render's reading — see `MandelbrotParams::norm_sig`. Stashed here
            // because `bp_finish_params` (which builds the params) runs later in this same frame.
            self.perf.norm_sig_submit[vb] = nsig;
            // ⭐The signature that came BACK with the reading now on the sink. A mismatch means it
            // was measured at a different view — see `norm_reading_is_current`.
            let read_sig = self.perf.norm_sig_sink[vb].load(SeqCst);
            // …and whether that reading covered its frame's whole ask (see `norm_reading_bound`).
            let read_complete = self.perf.norm_complete_sink[vb].load(SeqCst);
            let reading_current = norm_reading_is_current(read_sig, nsig, interacting);
            let nfeed =
                norm_feed_decision(nsig, self.perf.norm_sig[vb], self.perf.norm_locked[vb], interacting);
            // Is the window already fed describing THIS view (or, while moving, its neighbor)?
            let same_view = interacting || self.perf.norm_sig[vb] == nsig;
            if self.perf.norm_sig[vb] != nsig {
                self.perf.norm_sig[vb] = nsig;
                self.perf.norm_locked[vb] = false;
            }
            if !reading_current {
                // W6 (U54's family): a discard is counted in the record, not only traced.
                self.perf.rec[vb].norm_discard = true;
                // Drop it rather than feed it: it describes a view that is no longer on screen.
                // Clearing (not peeking) so the next frame sees a genuinely fresh one.
                self.perf.grad_sink[vb].store(0, SeqCst);
                self.perf.norm_sink[vb].store(u64::MAX, SeqCst);
                self.perf.trap_sink[vb].store(u64::MAX, SeqCst);
                self.perf.inside_sink[vb].store(u64::MAX, SeqCst);
                if let Ok(mut h) = self.perf.stat_sink[vb].lock() {
                    *h = None;
                }
                if let Ok(mut h) = self.perf.hist_sink[vb].lock() {
                    *h = None; // same reading, same verdict: it was measured somewhere else
                }
                if let Ok(mut h) = self.perf.norm_hist_sink[vb].lock() {
                    *h = None;
                }
                crate::diag::trace(
                    "req",
                    format!("norm reading discarded: view={vb} measured at a different view (sig {read_sig:016x} != {nsig:016x})"),
                );
            }
            let gr = self.perf.grad_sink[vb].swap(0, SeqCst);
            if gr != 0 && nfeed != NormFeed::Hold {
                let (sum, n) = ((gr >> 32) as u32, (gr as u32).saturating_sub(1));
                if n > 0 {
                    let mean = (sum as f32) / 16.0 / (n as f32);
                    self.perf.norm_grad[vb] = Some(match (nfeed, self.perf.norm_grad[vb]) {
                        // Adoption takes the settled reading outright — decided once.
                        (NormFeed::Adopt, _) | (_, None) => mean,
                        // Motion: same 0.3 EMA as the range, so nothing flickers frame to frame.
                        (NormFeed::Chase, Some(g)) => g + 0.3 * (mean - g),
                        (NormFeed::Hold, Some(g)) => g, // unreachable (gated above)
                    });
                }
            }
            // The step histogram: fed under exactly the rules the mean just followed — adopted
            // outright on a settled decision, EMA'd per bucket while moving, left alone on Hold —
            // so the statistic the guard decides on can never run ahead of, or behind, the range
            // it decides about.
            let hist = self.perf.hist_sink[vb].lock().ok().and_then(|mut h| h.take());
            if let Some(h) = hist.filter(|_| nfeed != NormFeed::Hold) {
                let total: u64 = h.iter().map(|&c| c as u64).sum();
                if total > 0 {
                    let frac: [f32; fractadyne_gpu::GRAD_HIST_BUCKETS] =
                        std::array::from_fn(|i| h[i] as f32 / total as f32);
                    self.perf.norm_hist[vb] = Some(match (nfeed, self.perf.norm_hist[vb]) {
                        (NormFeed::Adopt, _) | (_, None) => frac,
                        (NormFeed::Chase, Some(old)) => {
                            std::array::from_fn(|i| old[i] + 0.3 * (frac[i] - old[i]))
                        }
                        (NormFeed::Hold, Some(old)) => old, // unreachable (filtered above)
                    });
                }
            }
            // Does the SHOWN window jump to the fed one this frame, or glide to it? A settled
            // view deciding its mapping (`Adopt`) and the hold-break recovery are discontinuities
            // the eye expects; a moving view tracking its own drift (`Chase`) is what must be
            // smooth. Set by the feed below, consumed by the glide after it.
            let mut norm_snap = false;
            // The frame's CONTENT reading (escaped pixels, tagged with its render): fed to the
            // view's `ContentTrack`, which the present gate and the pin verdict consult. Its
            // trace is what says whether the frame that reached the screen had a picture.
            if let Some(r) = self.perf.content_sink[vb].lock().ok().and_then(|mut g| g.take()) {
                // A counted pass's running texels bound the rest of ITS walk (`walk_charged_px`).
                self.perf.chunk_running[vb] = walk_running_feed(
                    self.perf.chunk_running[vb],
                    self.perf.chunk_walk_epoch[vb],
                    r.walk,
                    r.cursor,
                    r.running,
                );
                // Into the frame record, ONLY here where a reading arrives, and stamped with the
                // render it describes (`r.tag`). The work counters come from the same readback of
                // the same armed frame (one `CounterRead::pump`, which runs in `prepare`, i.e.
                // never while `update` is running), so they are that render's too.
                // The view's ESCAPE ONSET (`WALK_ONSET`): the lowest escape any reading of it has seen.
                // A walk's passes each report the escapes in their own window, so their minimum is
                // where the picture begins to escape; `bp_chunk_tiling` forgets it with the view.
                // ⚠Only a reading of a dispatch made since then: readings land two or three frames
                // after their pass, and the last moving frames' are of shallower views, whose
                // pixels escape sooner — an onset too low puts cheap territory in the region, and
                // its license is earned there and carried into the dear part again.
                if r.escaped > 0 && r.esc_min_bits != u32::MAX && r.prov.frame >= self.perf.walk_onset_from[vb] {
                    let lo = f32::from_bits(r.esc_min_bits);
                    if lo.is_finite() && lo >= 1.0 {
                        let lo = lo as u32;
                        let o = &mut self.perf.walk_onset[vb];
                        *o = if *o == 0 { lo } else { (*o).min(lo) };
                    }
                }
                {
                    let (rebase, bla_skip) = self.live_work_counters(vb);
                    let rec = &mut self.perf.rec[vb];
                    rec.ctr_new = true;
                    rec.ctr_tag = r.tag;
                    rec.ctr_cursor = r.cursor;
                    rec.ctr_escaped = r.escaped;
                    rec.ctr_px = r.px;
                    rec.ctr_rebase = rebase;
                    rec.ctr_bla_skip = bla_skip;
                    // W6: the dispatch it measured, and the ask against the count the shader ran to.
                    rec.ctr_prov_frame = r.prov.frame;
                    rec.ctr_prov_ask = r.prov.ask;
                    rec.ctr_prov_shader = r.prov.shader_iter;
                }
                // The escape distribution of a COMPLETE walk only (see `Perf::esc_hist`): the
                // cursor reached the ask the view was last planned at, and the histogram is not
                // the all-zero of a single-pass frame (which never runs `fs_resolve`).
                // ⚠`planned_ask`, not the frame record's `gpu_iter`: the record is written later in
                // the frame and reset at its end, so at this drain it read 0 on every first plan of a
                // frame and this histogram was never stored — from beta.123, when it was added, to
                // W4 (no `esc-hist` line in six 2^800 dives with 60-107 completed pins each).
                if r.esc_hist.iter().any(|&c| c > 0)
                    && self.perf.planned_ask[vb] > 0
                    && r.cursor >= self.perf.planned_ask[vb]
                {
                    // How far below the range's top most of the picture escapes: the quantity
                    // `MOTION_NEED_QUANTILE` trades on. Traced when the stored walk changes.
                    if crate::diag::trace_on("gpu") && self.perf.esc_hist[vb] != Some(r.esc_hist) {
                        let q = |p: f64| escape_quantile(&r.esc_hist, p).unwrap_or(0.0);
                        let top = if r.esc_max_bits == u32::MAX { 0.0 } else { f32::from_bits(r.esc_max_bits) as f64 };
                        crate::diag::trace(
                            "gpu",
                            format!(
                                "esc-hist v{vb}: p50 {:.0} p90 {:.0} p99 {:.0} top {top:.0} (cursor {}, {} samples)",
                                q(0.5),
                                q(0.9),
                                q(0.99),
                                r.cursor,
                                r.esc_hist.iter().map(|&c| c as u64).sum::<u64>()
                            ),
                        );
                    }
                    self.perf.esc_hist[vb] = Some(r.esc_hist);
                    self.perf.esc_top[vb] =
                        (r.esc_max_bits != u32::MAX).then(|| f32::from_bits(r.esc_max_bits)).filter(|t| t.is_finite());
                }
                let ct = &mut self.perf.content[vb];
                ct.feed(r);
                if crate::diag::trace_on("gpu") {
                    let detail = content_has_detail(r.escaped, r.px);
                    let range = if r.esc_min_bits == u32::MAX {
                        "none".to_string()
                    } else {
                        format!(
                            "[{:.0},{:.0}]",
                            f32::from_bits(r.esc_min_bits),
                            f32::from_bits(r.esc_max_bits)
                        )
                    };
                    crate::diag::trace(
                        "gpu",
                        format!(
                            "content: view={vb} tag={} cursor={} escaped={}/{} ({:.2}%) range={range} \
                             verdict={} live_tag={} live_ok={} hold_ok={} converged={}",
                            r.tag,
                            r.cursor,
                            r.escaped,
                            r.px,
                            100.0 * r.escaped as f64 / r.px.max(1) as f64,
                            if detail { "detail" } else { "BLANK" },
                            ct.live_tag,
                            ct.live_verified(),
                            ct.hold_verified,
                            ct.converged_for(r.tag),
                        ),
                    );
                }
            }
            let nr = self.perf.norm_sink[vb].swap(u64::MAX, SeqCst);
            // The fine escape histogram measured with that range (published just before it by the
            // same readback, which never runs while this does), taken with it either way.
            let nhist = self.perf.norm_hist_sink[vb].lock().ok().and_then(|mut g| g.take());
            // A reading of the WHOLE WALK at the view on screen, escapes or none: the one the range
            // locks on and the climb decides on. Supersampling waits for it, and a finished walk
            // re-sends its tail until it lands (`walk_read_sig`).
            // ⚠`read_complete` alone does not say so: a moving frame's one-pass preview is
            // "complete" (it IS what is displayed), and at startup the settle's first drain read the
            // [0, 253) preview of the same view — no escapes yet — as this view's reading, so the
            // tail stopped re-sending and the walk's real reading never came (2.3e11×, 2026-10-07).
            if nr != u64::MAX && reached_ask && read_complete && reading_current && !interacting {
                self.perf.walk_read_sig[vb] = nsig;
            }
            // ⚠**The two ways to get no normalization are indistinguishable without this.** A drain
            // that publishes an EMPTY range (the seed `u32::MAX` floor untouched: no escaped pixel
            // was committed) fails the validity test below and falls out silently, which reads in a
            // log exactly like never having been armed. The 2026-09-18 soak at 1e51 counted zero
            // `norm range` AND zero discards, and only this line can say which of the two it was.
            if nr == u64::MAX {
                crate::diag::trace("gpu", format!("norm drain: view={vb} nothing published"));
            }
            if nr != u64::MAX {
                let (min_b, max_b) = ((nr >> 32) as u32, nr as u32);
                if min_b == u32::MAX || max_b < min_b {
                    crate::diag::trace(
                        "gpu",
                        format!(
                            "norm reading EMPTY: view={vb} min_bits={min_b:#010x} max_bits={max_b:#010x} \
                             — a pass ran and committed no escaped pixel"
                        ),
                    );
                }
                if min_b != u32::MAX && max_b >= min_b {
                    let (mn, mx) = (f32::from_bits(min_b), f32::from_bits(max_b));
                    if mn.is_finite() && mx.is_finite() && mx >= mn {
                        // The count base the view asks for next (coloring plan D2): from the
                        // lowest count a reading of the view on screen saw.
                        if reading_current {
                            let next = fractadyne_gpu::live_count_base(self.perf.count_base[vb], Some(f64::from(mn)));
                            if next != self.perf.count_base[vb] {
                                crate::diag::log_line(
                                    "render",
                                    &format!("count base v{vb}: {} -> {next} (the lowest count read {mn})", self.perf.count_base[vb]),
                                );
                                self.perf.count_base[vb] = next;
                            }
                        }
                        // A chunked frame's reading spans ONE PASS's iteration band, not the
                        // frame — see `norm_window_feed` (the noise-vs-flat field report).
                        // ⚠Classified by REGIME (`chunk_governed`), never by the cursor:
                        // readings lag their dispatches by 2-3 frames, so a completed walk's
                        // last band arrives with the cursor already at the ask — by-cursor
                        // classification fed that lone band to the EMA as a whole-frame range
                        // and dragged the palette window onto it ("flashed correct coloring
                        // briefly, then flat"). Under chunk governance readings ONLY accumulate;
                        // the feed fires at the completion EVENT in the chunk block, and
                        // stragglers fold into the next walk's accumulator, where same-view
                        // bands are harmless.
                        // ⭐⭐EVERY READING IS NOW A WHOLE-FRAME RANGE, chunked or not, so it feeds
                        // the EMA directly. `fs_resolve` commits the escape range over the whole
                        // frame each chunked frame (see the note there); the old code had to
                        // ACCUMULATE mid-walk and feed only at a walk-completion event, because a
                        // chunked reading was bounded by that pass's ITERATION WINDOW rather than
                        // by the frame.
                        // ⛔That bookkeeping is what broke this feature in the field: on a user's
                        // 9.83e27 view the completion event never fired, `norm_range` stayed None
                        // for the whole session, "Normalize deep colors" silently did nothing and
                        // the exterior aliased into speckle. Measured before the fix: consecutive
                        // frames read [46422,54614] then [54614,63736] — adjacent windows, never a
                        // frame range. After: [45075,63736] on the first reading.
                        // ⭐TWO WINDOWS, ONE FEED. The escape RANGE keeps the frame's true top: it
                        // sizes a moving frame's walk, says when a refresh has reached its picture
                        // and feeds the autopilot. The PALETTE's window takes its top where most of
                        // the picture has escaped (`norm_palette_top`), so a few pixels escaping
                        // just under the ask beside a minibrot do not set every color on screen.
                        // Both are fed under the same decision, so they lock, hold and re-adopt
                        // together.
                        let top = norm_palette_top(mn, mx, nhist.as_ref(), crate::tunables::cost().norm_top_quantile);
                        // Held — unless the reading proves the hold wrong (see `norm_hold_break`):
                        // then re-adopt instead of freezing a mapping for a picture that is not on
                        // screen.
                        let hold_broken = nfeed == NormFeed::Hold
                            && self.perf.norm_range[vb].is_some_and(|held| norm_hold_break(held, (mn, mx)));
                        if hold_broken {
                            let held = self.perf.norm_range[vb].unwrap_or_default();
                            crate::diag::trace(
                                "gpu",
                                format!(
                                    "norm hold BROKEN: held [{:.0},{:.0}] vs frame [{mn:.0},{mx:.0}] — re-adopting",
                                    held.0, held.1
                                ),
                            );
                            norm_snap = true; // recovery: show the right mapping now
                        }
                        if nfeed == NormFeed::Adopt && read_complete {
                            self.perf.norm_locked[vb] = true;
                            norm_snap = true; // a settled view decides its mapping outright
                        }
                        let fed_before = self.perf.norm_pal[vb];
                        self.perf.norm_range[vb] = norm_feed_window(
                            self.perf.norm_range[vb],
                            (mn, mx),
                            nfeed,
                            read_complete,
                            same_view,
                            hold_broken,
                        );
                        self.perf.norm_pal[vb] = norm_feed_window(
                            self.perf.norm_pal[vb],
                            (mn, top),
                            nfeed,
                            read_complete,
                            same_view,
                            hold_broken,
                        );
                        // Equalize colors (C6): the distribution, under the same decision as the
                        // window. A reading of part of a walk is taken only while nothing is held:
                        // its escapes so far are the lowest, not the picture's.
                        if read_complete || self.perf.eq_fed[vb].is_none() {
                            if let Some(q) = nhist.as_ref().and_then(|h| h.quantiles(mn, mx)) {
                                self.perf.eq_fed[vb] = eq_feed(self.perf.eq_fed[vb].take(), q, nfeed, hold_broken);
                            }
                        }
                        // The next frame's fine histogram is measured from this reading's floor.
                        self.perf.norm_base[vb] = mn.max(0.0);
                        if let Some((lo, hi)) = self.perf.norm_pal[vb].filter(|_| self.perf.norm_pal[vb] != fed_before) {
                            bl::emit(vb, bl::Kind::PaletteFeed, lo.max(0.0) as u32, hi.max(0.0) as u32, 0.0);
                        }
                        crate::diag::trace(
                            "gpu",
                            format!(
                                "norm range: view={vb} frame [{mn:.0},{mx:.0}] top {top:.0} {} complete={read_complete} {nfeed:?} governed={} ema {:?} pal {:?} grad {:?} phase/px {:.3} alias={} engaged={}",
                                norm_hist_summary(nhist.as_ref()),
                                self.perf.chunk_governed[vb],
                                self.perf.norm_range[vb],
                                self.perf.norm_pal[vb],
                                self.perf.norm_grad[vb],
                                // The MEAN phase per pixel, kept for comparison with older logs —
                                // it no longer decides anything. (Printing it with `coloring.cycle`
                                // once showed `phase/px 0.000` on every reading and sent a whole
                                // investigation after a missing reading that was arriving fine.)
                                self.perf.norm_grad[vb].unwrap_or(0.0) * self.color_cycle(),
                                // ⭐What the guard ACTUALLY tests, from the same function it calls,
                                // so the trace can never again print a lookalike statistic.
                                self.norm_alias_fraction(vb)
                                    .map_or("none".to_string(), |f| format!("{f:.3}")),
                                self.live_norm_cycle_offset(vb).is_some()
                            ),
                        );
                    }
                }
            }
            // Advance the SHOWN window toward the fed one, once per frame per view: a reading that
            // lands every few frames then reaches the screen as a drift rather than a snap
            // (`norm_glide_step`). This runs every frame, not only on reading frames, so the step
            // is one frame's worth however sparsely the readings arrive.
            // …and the distribution Equalize colors shows, gliding to the fed one as the window does.
            self.perf.eq_shown[vb] =
                eq_glide(self.perf.eq_shown[vb].take(), self.perf.eq_fed[vb].as_deref(), norm_snap, (self.perf.last_dt_ms / 1000.0) as f32);
            self.perf.norm_shown[vb] = self
                .perf
                .norm_pal[vb]
                .map(|target| norm_glide_step(self.perf.norm_shown[vb], target, norm_snap, self.norm_pace(vb)));
            // The orbit trap's window, every frame likewise: its own feed and glide.
            self.trap_window_drain(vb, !interacting);
            // ...and the inside's (C4).
            self.inside_window_drain(vb, !interacting);
            // ...and the statistics' fit for the layer, the bump and the gloss (`layer_fit`).
            self.stat_fit_drain(vb, !interacting);
        }
        for e in climb.events.iter().filter(|e| !e.before_drains()) {
            e.trace();
        }
        self.record_decision("iter", vb, &climb_in, &climb);
        BudgetPlan { px, is_pert, budget, iter_cap, gpu_iter: climb.gpu_iter }
    }

    /// `build_params` stage: the iteration-range (chunked) walk — price-serialized pass
    /// sizing, the walk cursor/signature bookkeeping, the every-mode cost trace, and the
    /// budget-climb probe. Body moved verbatim from `build_params`; outs are the dispatch
    /// range/index and whether the probe forced a re-measure ([`ChunkPlan`]).
    #[allow(clippy::too_many_arguments)]
    fn bp_chunk_tiling(
        &mut self,
        center: (f64, f64),
        magnification: f64,
        pos_sig: u64,
        interacting: bool,
        resolution: Resolution,
        gpu_iter: u32,
        ss: u32,
        spx: u64,
        tdr_steps: u64,
        tdr_allowed: u64,
        max_tiles: u64,
        chunk_over: bool,
        fe_walk: bool,
        pin_frame: bool,
        key_changed: bool,
        tile: Option<[u32; 4]>,
        will_reproject: bool,
        can_tile: bool,
        tiling: bool,
        fresh_res: Resolution,
        view_key: (u64, u32, u64, [u32; 2], u64),
        offscreen: bool,
        vidx: usize,
        vs: usize,
        // Stage 3: this is a value refresh's frame, and the steps its pass, or the frame that opens
        // one, may carry (0 = no cap; `value_refresh::Limits`).
        value_pin: bool,
        value_cap: u64,
        // What one of the frame's steps costs in plain steps (`priced_px`): `spx` is priced already,
        // and the occupancy knee and the walk's running pixels are priced here to match.
        pw: f64,
    ) -> ChunkPlan {
        // This frame's pass is uncounted and charged for the whole frame until the walk below
        // says otherwise.
        self.perf.chunk_count_walk[vs] = 0;
        self.perf.chunk_charged_px[vs] = 0;
        self.perf.chunk_step_cap_now[vs] = 0;
        // A settled mode-2 walk runs step-bounded passes (`WALK_STEPS`, `decide_walk_dispatch`).
        let step_walk = crate::tunables::cost().walk_steps == 1;
        // ---- iteration-range tiling (direct + df32-perturbation; see `chunk_over` above) ----
        // One bounded resumable pass over [cursor, cursor+step) per frame at FULL resolution; the
        // cursor advances while the view holds still and restarts on any view change or
        // interaction. Escaped pixels appear progressively (a moving frame shows everything that
        // escapes within one step — visually what a capped render would show); a settled view runs
        // the cursor to max_iter and is then EXACT, honoring the explicit count across frames
        // instead of in one watchdog-tripping dispatch.
        let mut chunk_range: Option<[u32; 2]> = None;
        let mut chunk_idx = 0u32;
        // A bounded chunk pass is planned this frame (stamped, if it survives the freeze verdict,
        // in `bp_finish_params`).
        let mut chunk_pass = false;
        // An unchunked pass iterates every pixel to the ask, so its reading covers the whole frame;
        // the chunked block below decides for itself.
        self.perf.norm_complete_submit[vs] = true;
        self.perf.chunk_pending[vs] = false;
        self.perf.chunk_governed[vs] = chunk_over;
        if chunk_over {
            // The iteration axis owns this compose (see the eligibility above): a settle grid
            // must not stay ARMED underneath it — its tiles can never form (emission requires
            // `!chunk_over`), and an armed-forever grid pins the present gate's `composing` true,
            // which is the beta.103 never-reveals shape through a third door. Caught by the
            // "a completed tiled settle REVEALS" selftest the moment the eligibility widened.
            if !interacting {
                self.perf.tile_state[vidx] = None;
                self.perf.tile_pending[vidx] = false;
            }
            // The escape onset belongs to the VIEW (`WALK_ONSET`, `Perf::walk_onset`): a new center,
            // magnification or settings forgets it. A new resolution, ask or supersampling sample
            // does not — the next sample's pixels escape where the last one's did.
            let onset_key = center.0.to_bits()
                ^ center.1.to_bits().rotate_left(17)
                ^ magnification.to_bits().rotate_left(34)
                ^ view_key.4.rotate_left(29);
            if self.perf.walk_onset_key[vs] != onset_key {
                self.perf.walk_onset_key[vs] = onset_key;
                self.perf.walk_onset[vs] = 0;
                self.perf.walk_onset_from[vs] = self.perf.frame_idx;
            }
            // …and while none has been seen, an ESCAPED reference's length stands in: past it every
            // pixel rebases (the pin floor's "rebase storm at the end of an escaped reference"), and
            // at the 2^704 view the cost cliff (~220k) sat just short of the reference's end
            // (247,533). Before this, a view's first walk met that cliff with an octave band's license
            // earned on the cheap front (one ~900 ms pass a fresh view). A partial reference is still
            // growing, and an un-escaped one has no end short of the ask.
            let onset_start = if crate::tunables::cost().walk_onset == 1 {
                let rc = &self.ref_cache[vidx];
                let ref_end = if rc.ref_pt.is_some() && !rc.partial && rc.orbit_len > 0 && rc.orbit_len < gpu_iter {
                    rc.orbit_len
                } else {
                    0
                };
                walk_onset_start(self.perf.walk_onset[vs], ref_end)
            } else {
                0
            };
            // Has the settled pass in flight COMPLETED (`WALK_SERIALIZE`)? Every registration of this
            // view's work confirmed by its callback (the settle tiles' signal, `settle_tile_waits`), or
            // the completion overdue: a callback that late is a lost device or one that is not coming,
            // and the walk must not wedge on it. ⚠Registrations, not `view_reg_pending`: `update` arms
            // the last frame's before this runs, and a harness that drives `build_params` without an
            // event loop arms none — waiting on its pending flag wedged the self-test's walks after one
            // pass ("a STALE budget chunks inside the admission", "a completed tiled settle REVEALS").
            let walk_done = (crate::tunables::cost().walk_serialize == 1).then(|| {
                let outstanding = self.perf.view_outstanding(vs);
                let age = crate::app_micros().saturating_sub(self.perf.view_reg_at[vs]);
                outstanding == 0 || age > crate::tunables::SETTLE_COMPLETION_TIMEOUT_US
            });
            // The pass's PRICING and SIZING: the pure `decide::decide_walk_price` (its notes moved
            // with it), so a recording replays it exactly.
            let price_in = decide::WalkPriceInputs {
                interacting,
                pin_frame,
                auto_iter: self.render_cfg.auto_iter,
                spx,
                ss,
                tdr_steps,
                gpu_iter,
                budget_measured: self.perf.fe_budget[vidx] != 0,
                worst_rate: self.perf.worst_rate_steps_per_ms(vidx),
                motion_rate: self.perf.motion_rate_now(vidx),
                frame_rate: self.perf.frame_rate_now(vidx),
                last_dt_ms: self.perf.last_dt_ms,
                frame_period_ms: self.perf.frame_period_ms,
                present_throttle: self.perf.present_throttle,
                frame: self.perf.frame_idx,
                pin_pass_gpu_ms: self.perf.pin_pass_gpu_ms[vs],
                pin_pass_frame: self.perf.pin_pass_frame[vs],
                pin_inflight: self.perf.pin_inflight[vs],
                pin_done_at: self.perf.pin_done_at[vs].load(std::sync::atomic::Ordering::Relaxed),
                pin_dispatch_at: self.perf.pin_dispatch_at[vs],
                late_readings: self.perf.late_readings[vs].clone(),
                // One pass at a time for a value refresh (`value_refresh` limit 1).
                pin_inflight_max: if value_pin { 1 } else { crate::tunables::pin_inflight_max(self.perf.ts_supported) },
                // A value refresh's passes record their pixels with the licenses they earn.
                value_px: if value_pin { u32::try_from(spx.saturating_mul(u64::from(ss).pow(2))).unwrap_or(u32::MAX) } else { 0 },
                no_timestamps: !self.perf.ts_supported,
                growth_in_work: crate::tunables::cost().growth_in_work == 1,
                pin_growth_lane: crate::tunables::cost().pin_growth_lane == 1,
                knee_px: priced_px(crate::calibration::knee_px(), pw),
                span_priced: crate::tunables::cost().pin_span_priced == 1,
                orbit_len: self.ref_cache[vidx].orbit_len,
                walk_done,
                inflight_lo: self.perf.chunk_inflight_lo[vs],
                inflight_px: self.perf.chunk_inflight_px[vs],
                onset_start,
                ledger: decide::WalkLedger {
                    inflight: self.perf.chunk_inflight[vs],
                    bands: self.perf.chunk_bands[vs],
                    pass_dt: self.perf.chunk_pass_dt[vs],
                    motion_step_last: self.perf.motion_step_last[vs],
                    motion_work_last: self.perf.motion_work_last[vs],
                    late: self.perf.chunk_late[vs],
                    band_ms: self.perf.chunk_band_ms[vs],
                    band_ms_iters: self.perf.chunk_band_ms_iters[vs],
                    band_ms_len: self.perf.chunk_band_ms_len[vs],
                    band_ms_px: self.perf.chunk_band_ms_px[vs],
                    late_px: self.perf.chunk_late_px[vs],
                    late_value_px: self.perf.chunk_late_value_px[vs],
                    onset_work: self.perf.chunk_onset_work[vs],
                    band_px: self.perf.chunk_band_px[vs],
                    step_cap_last: self.perf.chunk_step_cap_last[vs],
                    step_wall_last: self.perf.chunk_step_wall_last[vs],
                },
                tdr_budget_ms: crate::tunables::cost().tdr_budget_ms,
                tdr_explicit_budget_ms: crate::tunables::cost().tdr_explicit_budget_ms,
                tdr_lethal_ms: crate::tunables::cost().tdr_lethal_ms,
                tdr_bootstrap_steps: crate::tunables::cost().tdr_bootstrap_steps,
                admission: crate::tunables::cost().admission,
                pass_fixed_ms: crate::calibration::pass_fixed_ms(),
            };
            let price = decide::decide_walk_price(&price_in);
            self.perf.chunk_inflight[vs] = price.ledger.inflight;
            self.perf.chunk_bands[vs] = price.ledger.bands;
            self.perf.chunk_pass_dt[vs] = price.ledger.pass_dt;
            self.perf.motion_step_last[vs] = price.ledger.motion_step_last;
            self.perf.motion_work_last[vs] = price.ledger.motion_work_last;
            self.perf.chunk_band_ms[vs] = price.ledger.band_ms;
            self.perf.chunk_band_ms_iters[vs] = price.ledger.band_ms_iters;
            self.perf.chunk_band_ms_len[vs] = price.ledger.band_ms_len;
            self.perf.chunk_band_ms_px[vs] = price.ledger.band_ms_px;
            self.perf.chunk_late_px[vs] = price.ledger.late_px;
            self.perf.chunk_late_value_px[vs] = price.ledger.late_value_px;
            self.perf.chunk_onset_work[vs] = price.ledger.onset_work;
            self.perf.chunk_band_px[vs] = price.ledger.band_px;
            self.perf.chunk_step_cap_last[vs] = price.ledger.step_cap_last;
            self.perf.chunk_step_wall_last[vs] = price.ledger.step_wall_last;
            // Readings keep only while their pass is still parked.
            self.perf.chunk_late[vs] = price.ledger.late;
            let parked = price.ledger.late;
            self.perf.late_readings[vs].retain(|r| parked.iter().flatten().any(|l| l.2 == r.0));
            if let Some(outcome) = price.retreat {
                self.perf.retreat_last[vs] = Some(outcome);
                self.perf.retreat_pending[vs] = self.perf.retreat_pending[vs].max(outcome.code());
            }
            for e in &price.events {
                match *e {
                    decide::WalkPriceEvent::LethalShed { size, band, acc, floor, outcome } => {
                        let band = span_band_label(band);
                        crate::diag::log_line(
                            "render",
                            &format!(
                                "⚠IN-FLIGHT PASS IN THE LETHAL BAND: view={vs} size={size} band={band} acc={acc:.0}ms (band ≥{:.0}ms, no drain yet) — chunk-band licenses shed{}",
                                price_in.tdr_lethal_ms,
                                match outcome {
                                    crate::render::RetreatOutcome::Applied { .. } => String::new(),
                                    crate::render::RetreatOutcome::NoActuatorReachable { .. } => format!(
                                        " — ⚠RETREAT REACHED NOTHING: the pass was {size} iterations and the walk's floor is {floor}"
                                    ),
                                }
                            ),
                        );
                    }
                    decide::WalkPriceEvent::PinDeferred { band, size, stand_in } => {
                        if crate::diag::trace_on("tile") {
                            let band = span_band_label(band);
                            crate::diag::trace(
                                "tile",
                                format!(
                                    "pin-defer v={vs} f={} band={band} size={size} {} (priced by its reading)",
                                    self.perf.frame_idx,
                                    if stand_in >= 0.0 {
                                        format!("released, stand_in={stand_in:.1}ms")
                                    } else {
                                        "still in flight".to_string()
                                    },
                                ),
                            );
                        }
                    }
                    decide::WalkPriceEvent::PinUnpriced { band, size } => {
                        if crate::diag::trace_on("tile") {
                            let band = span_band_label(band);
                            crate::diag::trace(
                                "tile",
                                format!("pin-unpriced v={vs} f={} band={band} size={size} (no reading came)", self.perf.frame_idx),
                            );
                        }
                    }
                    decide::WalkPriceEvent::PinPriced { band, size, price: p, acc } => {
                        if crate::diag::trace_on("tile") {
                            // The license of each band the pass ran in, after its price.
                            let (a, z) = span_band_decode(band);
                            let licence = (a..=z)
                                .map(|k| self.perf.chunk_bands[vs][k.min(crate::tunables::CHUNK_BANDS - 1)].to_string())
                                .collect::<Vec<_>>()
                                .join("/");
                            let band = span_band_label(band);
                            crate::diag::trace(
                                "tile",
                                format!(
                                    "pin-price v={vs} f={} band={band} size={size} price={p:.1}ms acc={acc:.1} licence={licence}",
                                    self.perf.frame_idx,
                                ),
                            );
                        }
                    }
                }
            }
            self.record_decision("walk-price", vs, &price_in, &price);
            let (floor, pass_steps, budget_step) = (price.floor, price.pass_steps, price.budget_step);
            // The walk's IDENTITY: the pure `decide::decide_walk_id` (its notes moved with it), so a
            // recording replays the signature's composition and the restart rule exactly.
            let id_in = decide::WalkIdInputs {
                interacting,
                pin_frame,
                fe_walk,
                center: [center.0, center.1],
                magnification,
                pos_sig,
                settings_hash: view_key.4,
                series_seed: series_seed_bits(&self.ref_cache[vidx].sa),
                jitter_bits: self.perf.accum_cmd[vs.min(1)].jitter.map(f32::to_bits),
                gpu_iter,
                resolution,
                ss,
                pass_steps,
                has_ref: self.ref_cache[vidx].ref_pt.is_some(),
                orbit_len: self.ref_cache[vidx].orbit_len,
                sa_skip: self.ref_cache[vidx].sa.skip,
                partial: self.ref_cache[vidx].partial,
                chunk_charge: crate::tunables::cost().chunk_charge,
                step_walk,
                state_gone: self.perf.walk_state_gone[vs],
                state: decide::WalkState {
                    sig: self.perf.chunk_sig[vs],
                    walk_view: self.perf.chunk_walk_view[vs],
                    epoch: self.perf.chunk_walk_epoch[vs],
                    running: self.perf.chunk_running[vs],
                    tail_retries: self.perf.tail_retries[vs],
                    cursor: self.perf.chunk_cursor[vs],
                    idx: self.perf.chunk_idx[vs],
                    last_range: self.perf.chunk_last_range[vs],
                    walk_end: self.perf.chunk_walk_end[vs],
                    restarts: self.perf.walk_restarts[vs],
                    restart_pending: self.perf.walk_restart_pending[vs],
                    count_walk: self.perf.chunk_count_walk[vs],
                    motion_pass_steps_last: self.perf.motion_pass_steps_last[vs],
                    motion_frames: self.perf.chunk_motion_frames[vs],
                },
            };
            let id = decide::decide_walk_id(&id_in);
            // A4's split: the first walk decision after a superseded pin restarts that pin's walk.
            if std::mem::take(&mut self.perf.pin_superseded_pending[vs]) && id.restart_lost.is_some() {
                self.perf.walk_restarts_superseded[vs] = self.perf.walk_restarts_superseded[vs].wrapping_add(1);
            }
            if let Some((lost, of, from)) = id.restart_lost {
                if crate::diag::trace_on("tile") {
                    crate::diag::trace(
                        "tile",
                        format!(
                            "walk-restart v={vs} f={} lost cur={lost} of {of} interacting={interacting} \
                             sig {:016x} -> {:016x}",
                            self.perf.frame_idx,
                            from.word(),
                            id.sig.word(),
                        ),
                    );
                }
            }
            // The same still view calculating again: it keeps to its walk now (`Perf::walk_again`).
            if id.restarted && !interacting && id_in.state_gone && id_in.state.sig == id.sig {
                self.perf.walk_again[vs] = Some(view_key);
            }
            if id.clear_ledger {
                self.perf.chunk_bands[vs] = [0; crate::tunables::CHUNK_BANDS];
                self.perf.chunk_band_ms[vs] = [0.0; crate::tunables::CHUNK_BANDS];
                self.perf.chunk_pass_dt[vs] = 0.0;
                self.perf.chunk_onset_work[vs] = 0;
                self.perf.chunk_band_px[vs] = [0; crate::tunables::CHUNK_BANDS];
                self.perf.chunk_step_cap_last[vs] = 0;
                self.perf.chunk_step_wall_last[vs] = 0.0;
                // A parked price belongs to the ledger it was earned in.
                self.perf.chunk_late[vs] = [None; decide::LATE_MAX];
                self.perf.chunk_late_px[vs] = [0; decide::LATE_MAX];
                self.perf.chunk_late_value_px[vs] = [0; decide::LATE_MAX];
                self.perf.late_readings[vs].clear();
            }
            if id.restarted {
                self.perf.chunk_inflight[vs] = None;
            }
            {
                let (p, s) = (&mut self.perf, &id.state);
                p.chunk_sig[vs] = s.sig;
                p.chunk_walk_view[vs] = s.walk_view;
                p.chunk_walk_epoch[vs] = s.epoch;
                p.chunk_running[vs] = s.running;
                p.tail_retries[vs] = s.tail_retries;
                p.chunk_cursor[vs] = s.cursor;
                p.chunk_idx[vs] = s.idx;
                p.chunk_last_range[vs] = s.last_range;
                p.chunk_walk_end[vs] = s.walk_end;
                p.walk_restarts[vs] = s.restarts;
                p.walk_restart_pending[vs] = s.restart_pending;
                p.chunk_count_walk[vs] = s.count_walk;
                p.motion_pass_steps_last[vs] = s.motion_pass_steps_last;
                p.chunk_motion_frames[vs] = s.motion_frames;
            }
            self.record_decision("walk-id", vs, &id_in, &id);
            let (sig, cur, walk_floor, walk_end) = (id.sig, id.cur, id.walk_floor, id.walk_end);
            if crate::diag::trace_on("tile") {
                crate::diag::trace(
                    "tile",
                    format!(
                        "chunk f={} vs={vs} cur={cur} step={budget_step} gpu_iter={gpu_iter} \
                         walk=[{walk_floor},{walk_end}) \
                         sig=({:x},{},{}x{},{}) interacting={interacting} pin={pin_frame}",
                        self.perf.frame_idx,
                        sig.word(),
                        sig.ask(),
                        sig.res()[0],
                        sig.res()[1],
                        sig.ss()
                    ),
                );
            }
            // The DISPATCH: the pure `decide::decide_walk_dispatch` (its notes moved with it), so a
            // recording replays the serialized hold, the license and the cursor exactly.
            let dispatch_in = decide::WalkDispatchInputs {
                interacting,
                pin_frame,
                fe_walk,
                cur,
                walk_floor,
                walk_end,
                floor,
                pass_steps,
                budget_step,
                gpu_iter,
                spx,
                ss,
                frame: self.perf.frame_idx,
                now_us: crate::app_micros(),
                last_dt_ms: self.perf.last_dt_ms,
                worst_rate: self.perf.worst_rate_steps_per_ms(vidx),
                bands: self.perf.chunk_bands[vs],
                orbit_len: self.ref_cache[vidx].orbit_len,
                epoch: self.perf.chunk_walk_epoch[vs],
                // The GPU's count of running pixels, priced as `spx` is.
                running: self.perf.chunk_running[vs].map(|(w, at, n)| (w, at, priced_u32(n, pw))),
                knee_px: priced_px(crate::calibration::knee_px(), pw),
                accum_active: self.perf.accum_active[vs],
                walk_read_sig: self.perf.walk_read_sig[vs],
                norm_sig_submit: self.perf.norm_sig_submit[vs],
                pin_inflight_max: if value_pin { 1 } else { crate::tunables::pin_inflight_max(self.perf.ts_supported) },
                pin_span_share: crate::tunables::cost().pin_band_span,
                pin_span_priced: crate::tunables::cost().pin_span_priced == 1,
                band_ms: self.perf.chunk_band_ms[vs],
                band_ms_iters: self.perf.chunk_band_ms_iters[vs],
                band_ms_len: self.perf.chunk_band_ms_len[vs],
                band_ms_px: self.perf.chunk_band_ms_px[vs],
                onset_start,
                onset_work: self.perf.chunk_onset_work[vs],
                band_px: if crate::tunables::cost().walk_onset == 1 { self.perf.chunk_band_px[vs] } else { [0; crate::tunables::CHUNK_BANDS] },
                pin_timeout_scaled: crate::tunables::cost().pin_timeout_scaled,
                chunk_charge: crate::tunables::cost().chunk_charge,
                chunk_shuffle: crate::tunables::cost().chunk_shuffle,
                step_walk,
                step_target_ms: crate::tunables::WALK_STEP_TARGET_SHARE
                    * if self.render_cfg.auto_iter {
                        crate::tunables::cost().tdr_budget_ms
                    } else {
                        crate::tunables::cost().tdr_explicit_budget_ms
                    },
                step_cap_last: self.perf.chunk_step_cap_last[vs],
                step_wall_last: self.perf.chunk_step_wall_last[vs],
                card_ms_per_step: fractadyne_gpu::card_step_ms(RenderMode::Floatexp.to_u32()).unwrap_or(0.0),
                no_escape: value_pin,
                value_cap_iters: value_refresh::cap_iters(value_cap, spx.saturating_mul(u64::from(ss).pow(2))),
                state: decide::DispatchState {
                    pin_inflight: self.perf.pin_inflight[vs],
                    pin_reg_pending: self.perf.pin_reg_pending[vs],
                    pin_dispatch_at: self.perf.pin_dispatch_at[vs],
                    pin_escapes: self.perf.pin_escapes[vs],
                    pin_pass_steps: self.perf.pin_pass_steps[vs],
                    pin_pass_frame: self.perf.pin_pass_frame[vs],
                    pin_pass_gpu_ms: self.perf.pin_pass_gpu_ms[vs],
                    last_range: self.perf.chunk_last_range[vs],
                    inflight: self.perf.chunk_inflight[vs],
                    idx: self.perf.chunk_idx[vs],
                    cursor: self.perf.chunk_cursor[vs],
                    pending: self.perf.chunk_pending[vs],
                    charged_px: self.perf.chunk_charged_px[vs],
                    fe_steps_last: self.perf.fe_steps_last[vs],
                    tail_retries: self.perf.tail_retries[vs],
                    probe_nonce: self.perf.probe_nonce[vs],
                    norm_complete_submit: self.perf.norm_complete_submit[vs],
                    inflight_lo: self.perf.chunk_inflight_lo[vs],
                    inflight_px: self.perf.chunk_inflight_px[vs],
                    step_cap: self.perf.walk_step_cap[vs],
                    step_sum: self.perf.walk_step_sum[vs],
                },
            };
            let dispatch = decide::decide_walk_dispatch(&dispatch_in);
            if dispatch.step_cap > 0 && dispatch.pass && crate::diag::trace_on("tile") {
                crate::diag::trace(
                    "tile",
                    format!(
                        "walk-steps v={vs} f={} {:?} cap={} active={} last=({}, {:.1}ms)",
                        self.perf.frame_idx,
                        dispatch.chunk_range,
                        dispatch.step_cap,
                        dispatch.state.charged_px,
                        dispatch_in.step_cap_last,
                        dispatch_in.step_wall_last,
                    ),
                );
            }
            if let (Some((budget, band, onset, charged)), Some([lo, hi])) = (dispatch.bounds, dispatch.chunk_range) {
                if dispatch.pass && crate::diag::trace_on("tile") {
                    crate::diag::trace(
                        "tile",
                        format!(
                            "walk-bounds v={vs} f={} [{lo},{hi}) step={} budget={budget} band={band} onset={onset} (from {}) charged={charged}",
                            self.perf.frame_idx,
                            hi.saturating_sub(lo.max(dispatch_in.walk_floor)),
                            dispatch_in.onset_start,
                        ),
                    );
                }
            }
            {
                let (p, s) = (&mut self.perf, &dispatch.state);
                p.pin_inflight[vs] = s.pin_inflight;
                p.pin_reg_pending[vs] = s.pin_reg_pending;
                p.pin_escapes[vs] = s.pin_escapes;
                p.pin_pass_steps[vs] = s.pin_pass_steps;
                p.pin_pass_frame[vs] = s.pin_pass_frame;
                p.pin_pass_gpu_ms[vs] = s.pin_pass_gpu_ms;
                p.chunk_last_range[vs] = s.last_range;
                p.chunk_inflight[vs] = s.inflight;
                p.chunk_idx[vs] = s.idx;
                p.chunk_cursor[vs] = s.cursor;
                p.chunk_pending[vs] = s.pending;
                p.chunk_charged_px[vs] = s.charged_px;
                p.fe_steps_last[vs] = s.fe_steps_last;
                p.tail_retries[vs] = s.tail_retries;
                p.probe_nonce[vs] = s.probe_nonce;
                p.norm_complete_submit[vs] = s.norm_complete_submit;
                p.chunk_inflight_lo[vs] = s.inflight_lo;
                p.chunk_inflight_px[vs] = s.inflight_px;
                p.walk_step_cap[vs] = s.step_cap;
                p.walk_step_sum[vs] = s.step_sum;
                p.chunk_step_cap_now[vs] = dispatch.step_cap;
            }
            // The live panel's radar follows a still view's walk as it does a pin's: the walk's start
            // (the cursor at 0: the settle's walk, or a supersampling sample's) and each pass.
            if dispatch.pass && !interacting && !pin_frame {
                if let Some([_, hi]) = dispatch.chunk_range {
                    if dispatch_in.cur == 0 {
                        let [w, h] = resolution.get();
                        let ssaa = self.perf.accum_cmd[vs.min(1)].jitter != [0.0, 0.0];
                        bl::emit(vs, bl::Kind::WalkStart, dispatch_in.walk_end, bl::pack_res(w, h), if ssaa { 1.0 } else { 0.0 });
                    }
                    let lo = dispatch_in.cur.max(dispatch_in.walk_floor);
                    bl::emit(vs, bl::Kind::WalkPass, lo, hi, crate::tunables::cost().tdr_budget_ms as f32);
                }
            }
            if dispatch.pin_dispatched {
                self.perf.pin_dispatch_at[vs] = crate::app_micros();
                // …and a value refresh's pass is kept until its time comes (`value_refresh::Limits`).
                if value_pin {
                    let (frame, steps, at) = (self.perf.frame_idx, self.perf.pin_pass_steps[vs], self.perf.pin_dispatch_at[vs]);
                    let px = spx.saturating_mul(u64::from(ss).pow(2));
                    self.perf.value_limits[vs.min(1)].sent(frame, steps, px, at);
                }
                if let (Some([_, to]), Some((size, ..))) = (dispatch.chunk_range, dispatch.state.inflight) {
                    bl::emit(vs, bl::Kind::PinPass, to.saturating_sub(size), to, 0.0);
                }
                if crate::diag::trace_on("tile") {
                    if let (Some([_, to]), Some((size, band, _, _))) = (dispatch.chunk_range, dispatch.state.inflight) {
                        // A priced span's predicted cost (`PIN_SPAN_PRICED`), against the price its
                        // `pin-price` line reports when it comes back.
                        let pred = dispatch
                            .events
                            .iter()
                            .find_map(|e| match *e {
                                decide::DispatchEvent::PricedSpan { pred_ms, .. } => Some(format!(" pred={pred_ms:.1}ms")),
                                _ => None,
                            })
                            .unwrap_or_default();
                        crate::diag::trace(
                            "tile",
                            format!(
                                "pin-pass v={vs} f={} to={to} size={size} band={}{pred}",
                                self.perf.frame_idx,
                                span_band_label(band)
                            ),
                        );
                    }
                }
            }
            for e in &dispatch.events {
                match *e {
                    decide::DispatchEvent::PinEscape { age_us, limit_us, registered, n } => {
                        if n == 1 {
                            crate::diag::log_line(
                                "render",
                                &format!(
                                    "pin gate escaped on the wall clock: view={vs} pass in flight {:.0} ms \
                                     (timeout {:.0} ms), completion callback {} — the next pin pass is \
                                     released onto a queue that may still be running it (U3/U47; \
                                     record `pin_escapes` counts every one)",
                                    age_us as f64 / 1000.0,
                                    limit_us as f64 / 1000.0,
                                    if registered { "registered" } else { "never registered" },
                                ),
                            );
                        } else if crate::diag::trace_on("tile") {
                            crate::diag::trace(
                                "tile",
                                format!(
                                    "pin-escape v={vs} f={} age={:.0}ms registered={registered} n={n}",
                                    self.perf.frame_idx,
                                    age_us as f64 / 1000.0,
                                ),
                            );
                        }
                    }
                    decide::DispatchEvent::Charge { running, charged, all_px, from, to } => {
                        if crate::diag::trace_on("tile") {
                            crate::diag::trace(
                                "tile",
                                format!(
                                    "chunk-charge f={} vs={vs} running={running} charged={charged} of {all_px} step {from} -> {to}",
                                    self.perf.frame_idx,
                                ),
                            );
                        }
                    }
                    // A priced span vouches for its size: the growth limiter remembers it.
                    decide::DispatchEvent::PricedSpan { size, work, .. } => {
                        self.perf.motion_step_last[vs] = self.perf.motion_step_last[vs].max(size);
                        self.perf.motion_work_last[vs] = self.perf.motion_work_last[vs].max(work);
                    }
                }
            }
            self.record_decision("walk-dispatch", vs, &dispatch_in, &dispatch);
            (chunk_range, chunk_idx, chunk_pass) = (dispatch.chunk_range, dispatch.chunk_idx, dispatch.pass);
        }
        // Every mode — this trace is how a frame's cost bound is inspected, and the df32 path is
        // now budgeted and tileable too, so hiding it there would hide the case that crashed.
        if crate::diag::trace_on("tile") {
            let steps = spx
                .saturating_mul((ss as u64).saturating_mul(ss as u64))
                .saturating_mul(gpu_iter.max(1) as u64);
            crate::diag::trace(
                "tile",
                format!(
                    "f={} view={vs} res={}x{} ss={ss} gpu_iter={gpu_iter} steps={:.3e} \
                     budget={:.3e} reproj={will_reproject} iterates={key_changed} tile={:?} pending={} \
                     interacting={interacting} can_tile={can_tile} tiling={tiling} \
                     fresh={}x{} geo={:?} max_tiles={max_tiles} ok={} allowed={:.3e} \
                     key={view_key:?} allow={} offs={offscreen}",
                    self.perf.frame_idx,
                    resolution[0],
                    resolution[1],
                    steps as f64,
                    tdr_steps as f64,
                    tile,
                    self.perf.tile_pending[vs],
                    fresh_res[0],
                    fresh_res[1],
                    self.perf.tile_state[vidx].as_ref().and_then(|g| g.geo),
                    self.perf.fe_budget_ok[vidx],
                    tdr_allowed as f64,
                    self.allow_tiled_settle,
                ),
            );
        }
        // Budget-climb probe: the pure `decide::decide_probe` (its notes moved with it), so a
        // recording replays it exactly.
        let probe_in = decide::ProbeInputs {
            interacting,
            offscreen,
            will_reproject,
            tour_playing: self.tour_playing(),
            key_changed,
            tile: tile.is_some(),
            chunk_range,
            budget_ok: self.perf.fe_budget_ok[vidx],
            frame: self.perf.frame_idx,
            dispatch_frame: self.perf.fe_dispatch_frame[vs],
            spx,
            ss,
            gpu_iter,
            fe_budget: self.perf.fe_budget[vidx],
            bootstrap_steps: self.perf.bootstrap_steps(vidx),
            explicit_dispatch_cap: crate::tunables::cost().explicit_dispatch_cap,
            tdr_min_steps: pricing::tdr_min_steps(),
            tdr_steps_ceil: crate::tunables::cost().tdr_steps_ceil,
        };
        let probe = decide::decide_probe(&probe_in);
        if probe.fired {
            self.perf.probe_nonce[vs] = self.perf.probe_nonce[vs].wrapping_add(1);
            self.perf.fe_steps_last[vs] = probe.steps;
            self.perf.fe_iter_frame[vs] = self.perf.frame_idx;
        }
        self.record_decision("probe", vs, &probe_in, &probe);
        let probe_fired = probe.fired;
        ChunkPlan { chunk_range, chunk_idx, probe_fired, pass: chunk_pass || probe_fired }
    }

    /// `build_params` stage: present-gating ("prefer detail", stage B) — decide whether
    /// this frame's display serves the held snapshot while compose work runs underneath,
    /// arm the settled-cost probe, and choose the color-pass AA widening; outs in
    /// [`PresentGate`]. W5: the decision is the pure `decide::decide_present` (the notes moved
    /// with it); this gathers its inputs, applies the state it writes and records it for replay.
    #[allow(clippy::too_many_arguments)]
    fn bp_present_gate(
        &mut self,
        chunk_mode: RenderMode,
        chunk_over: bool,
        chunk_range: Option<[u32; 2]>,
        probe_fired: bool,
        tile_work: bool,
        res_scale: f64,
        interacting: bool,
        offscreen: bool,
        will_reproject: bool,
        key_changed: bool,
        gpu_iter: u32,
        ss: u32,
        spx: u64,
        vidx: usize,
        vs: usize,
        vsub: usize,
    ) -> PresentGate {
        // W5: every value the gate reads, gathered — the decision is the pure
        // `decide::decide_present` (its notes moved with it), so a recording replays it exactly.
        let inputs = crate::render::decide::PresentInputs {
            direct: chunk_mode.is_direct(),
            chunk_over,
            chunk_range,
            probe_fired,
            tile_work,
            grid_composing: self.perf.tile_state[vidx].as_ref().is_some_and(|g| match g.geo {
                None => true, // armed — the coarse arm frame is about to render
                Some((gres, _, side)) => {
                    let total = gres[0].div_ceil(side).max(1) * gres[1].div_ceil(side).max(1);
                    g.next < total
                }
            }),
            res_scale,
            interacting,
            offscreen,
            will_reproject,
            key_changed,
            gpu_iter,
            ss,
            spx,
            prefer_detail: self.render_cfg.prefer_detail,
            tour_playing: self.tour_playing(),
            aa: self.render_cfg.aa,
            hold_active: self.perf.hold_active[vs],
            pin_active: self.perf.pin[vsub].is_some(),
            chunk_dirty: self.perf.chunk_dirty[vsub],
            live_verified: self.perf.content[vs.min(1)].live_verified(),
            aa_unmeasured: self.perf.aa_measured[vs].is_none() && self.perf.aa_probe[vs].is_none(),
            frame: self.perf.frame_idx,
            // A held jump picture waits for the new view's palette window: only under normalized
            // coloring — the held picture's, or the live view's (a snap wipes the live one until
            // the new view's readings return) — until the view's mapping is adopted, and no longer
            // than `JUMP_MAP_WAIT_S` once the compose is done.
            await_map: {
                let vb = vs.min(1);
                self.perf.jump_win[vb].is_some_and(|(w, _)| w.is_some() || self.live_norm_window(vb).is_some())
                    && !self.perf.norm_locked[vb]
                    && self.perf.jump_map_until[vb].is_none_or(|t| crate::app_micros() < t)
            },
        };
        let d = crate::render::decide::decide_present(&inputs);
        // The state the decision writes.
        let vb = vs.min(1);
        self.perf.jump_map_until[vb] = d.awaiting_map.then(|| {
            self.perf.jump_map_until[vb]
                .unwrap_or_else(|| crate::app_micros() + (crate::tunables::JUMP_MAP_WAIT_S * 1.0e6) as u64)
        });
        if d.awaiting_map && crate::diag::trace_on("tile") {
            crate::diag::trace(
                "tile",
                format!("hold-for-map v={vs} f={}: the held jump picture waits for the new view's palette window", self.perf.frame_idx),
            );
        }
        self.perf.hold_active[vs] = d.hold_active;
        if let Some(v) = d.hold_verified {
            self.perf.content[vs.min(1)].hold_verified = v;
        }
        // ⭐Stage 3 (the user, 2026-12-02): a walk at rest that keeps a value refresh's picture shows its
        // own once that has converged (`value_refresh::walk_converged`), and goes on underneath: the GPU
        // serves the snapshot only while it is verified, and shows the walk live without it. ⛔Only a
        // reading of a pass sent at rest counts: one of a moving pass after the snapshot would reveal a
        // texture the drag left half drawn. So a moving frame moves the mark on (a frame planned as
        // moving at the stop, `Limits::settling`, is one).
        if let Some(since) = self.perf.hold_value_pic[vs] {
            let ct = &mut self.perf.content[vs.min(1)];
            let ready = ct.last.as_ref().is_some_and(|r| {
                crate::render::value_refresh::walk_converged(r.tag, r.cursor, r.escaped, r.px, r.esc_max_bits, since)
            });
            if !d.display_hold {
                self.perf.hold_value_pic[vs] = None;
            } else if interacting {
                self.perf.hold_value_pic[vs] = Some(self.perf.frame_idx);
            } else if ready && ct.hold_verified {
                ct.hold_verified = false;
                self.perf.hold_value_pic[vs] = None;
                if crate::diag::trace_on("tile") {
                    crate::diag::trace(
                        "tile",
                        format!("value-hold-reveal v={vs} f={}: the walk at rest has converged; shown over the value picture", self.perf.frame_idx),
                    );
                }
            }
        }
        if let Some(p) = d.aa_probe {
            self.perf.aa_probe[vs] = Some((p.ss, p.frame, 0.0, p.steps));
        }
        self.record_decision("present", vsub, &inputs, &d);
        PresentGate { hold_copy: d.hold_copy, display_hold: d.display_hold, pin_gate: d.pin_gate, aa_filter: d.aa_filter }
    }

    /// The generated shader module `fractal` renders with: the custom formula's for
    /// `FractalKind::Custom`, none for a built-in.
    /// The coloring hook a frame of `fractal` colors through (coloring plan B10): the session's, for
    /// an escape-time family (a Life universe or an L-system colors its own way).
    pub(crate) fn color_hook_for(&self, fractal: FractalKind) -> Option<std::sync::Arc<fractadyne_gpu::color_hook::ColorHook>> {
        self.coloring.hook.active.clone().filter(|_| fractal.is_escape_time())
    }

    pub(crate) fn custom_shader_for(
        &self,
        fractal: FractalKind,
        julia: bool,
    ) -> Option<std::sync::Arc<fractadyne_gpu::custom::CustomShader>> {
        if fractal != FractalKind::Custom {
            return None;
        }
        let c = self.custom.as_ref()?;
        // Inside ▸ Distance for a formula whose orbits settle: the module carrying the derivative
        // (design/custom-formulas.md §12), which a frame's caches tell apart by its own picture key.
        if c.settles()
            && self.coloring.interior_of(self.coloring.color_method)
                == crate::InteriorMode::Distance
        {
            if let Some(s) = c.settled_shader_for(julia) {
                return Some(s);
            }
        }
        Some(c.shader_for(julia).clone())
    }

    /// The key that tells two renders of `fractal` apart where `formula_id` cannot: every custom
    /// formula is id 1000, so caches keyed on the id alone would serve one formula's frame for
    /// another's, or one parameter value's for another's. 0 for a built-in.
    /// ⛔`CustomShader::picture`, never its `key`: a new value is the same module.
    ///
    /// A view of `c`'s, for a Julia view too: there it tells apart all that differ, and more.
    pub(crate) fn custom_key_for(&self, fractal: FractalKind) -> u64 {
        self.custom_shader_for(fractal, false).map_or(0, |s| s.picture)
    }

    /// [`Self::custom_key_for`] the fractal on screen, with the masses' key (`Masses::key`, 0 without
    /// any that moves an orbit): what a cache of the picture changes with besides the view (the ambient
    /// period readout's view, the overview map; design/masses.md §15).
    pub(crate) fn values_key_now(&self) -> u64 {
        self.custom_key_for(self.fractal) ^ self.masses_now().map_or(0, |m| m.key())
    }

    /// The custom formula a reference orbit for `fractal` is built from: `Some` only for a
    /// `FractalKind::Custom` whose step has a perturbed form (otherwise it renders direct, with
    /// no reference).
    pub(crate) fn custom_reference_formula_for(
        &self,
        fractal: FractalKind,
    ) -> Option<std::sync::Arc<crate::custom_formula::CustomFormula>> {
        (fractal == FractalKind::Custom)
            .then(|| self.custom.clone().filter(|c| c.shader.perturbation.is_ok()))
            .flatten()
    }

    /// What [`RecomputeResult::custom`] must be for a reference to serve the view as it is now, live
    /// or exported: the custom formula's values and the masses ([`Self::masses_now`]), which the live
    /// view's references carry too (design/masses.md §14). A reference built for other masses is
    /// dropped before a frame draws (`drop_refs_of_other_values`).
    pub(crate) fn custom_reference_key(&self) -> u64 {
        reference_step_key(
            self.custom_reference_formula_for(self.fractal)
                .map_or(0, |c| c.shader.picture),
            self.masses_now().as_ref(),
        )
    }

    /// Whether `fractal` renders by perturbation past the direct range: a built-in by its spec, a
    /// custom formula when `ir::perturb` derived its perturbed step.
    pub(crate) fn perturbs(&self, fractal: FractalKind) -> bool {
        if fractal == FractalKind::Custom {
            self.custom_reference_formula_for(fractal).is_some()
        } else {
            fractal.supports_perturbation()
        }
    }

    /// ⭐The arithmetic mode for `fractal` at `mag` — [`RenderMode::select`] with what the family
    /// can do. Every mode decision goes through here, so a custom formula can never be handed a
    /// mode its generated module lacks: one without a perturbed step renders direct at any depth;
    /// one with it has both perturbation paths (df32, and floatexp past `PERT_FE_THRESHOLD`).
    pub(crate) fn render_mode(&self, fractal: FractalKind, julia: bool, mag: f64) -> RenderMode {
        match RenderMode::select(self.perturbs(fractal), julia, mag) {
            // A zoom-video strip in the df32 band (`render_strip` sets the flag).
            RenderMode::Df32Pert if self.strip_floatexp => RenderMode::Floatexp,
            m => m,
        }
    }

    /// ⭐The LIVE VIEW's arithmetic mode: [`Self::render_mode`], except that the df32 perturbation
    /// band (`1e4×` to `PERT_FE_THRESHOLD`) renders as floatexp with BLA wherever the BLA applies
    /// (`BAND_FLOATEXP`, [`Self::band_bla`]). Mode 0 has no BLA, so the band iterates every step:
    /// the user's dive at 2^70 settled in 6.4–7.6 s on the RTX 3070 and 11 s on the RX 6800 XT, against
    /// 2.0–2.2 and 2.9–3.5 s as floatexp with BLA walked by step-bounded passes (`WALK_STEPS`, PLUTO,
    /// 2026-10-30). Exports, export references, thumbnails and zoom-video strips keep
    /// [`Self::render_mode`]: an export is the same picture it was.
    pub(crate) fn live_render_mode(&self, fractal: FractalKind, julia: bool, mag: f64) -> RenderMode {
        match self.render_mode(fractal, julia, mag) {
            RenderMode::Df32Pert if self.band_bla(fractal, julia) => RenderMode::Floatexp,
            m => m,
        }
    }

    /// Does the live view's df32 band render as floatexp with BLA (`BAND_FLOATEXP`)? Only where the BLA
    /// applies and the floatexp walk can serve the frame: floatexp WITHOUT the BLA iterates every step
    /// at several times df32's cost. So: a built-in family with BLA and resumable passes (not a custom
    /// formula, whose floatexp loop has no BLA), not a Julia view (the BLA is Mandelbrot-mode only),
    /// the BLA on, no coloring that accumulates orbit statistics as the orbit runs (neither walk
    /// serves one; decomposition's final angle alone, the resolve writes, B8), and a device
    /// that granted floatexp's fourth state target — without it a floatexp frame cannot be split, and
    /// a df32 one can.
    pub(crate) fn band_bla(&self, fractal: FractalKind, julia: bool) -> bool {
        self.band_bla_if(fractal, julia, self.coloring.accumulates_as_it_runs())
    }

    /// [`Self::band_bla`] for a frame that does or does not accumulate orbit statistics, whatever
    /// the method in use: the method list asks what a method that carries none would get here
    /// (coloring plan B6).
    pub(crate) fn band_bla_if(&self, fractal: FractalKind, julia: bool, accumulates: bool) -> bool {
        let caps = fractal.caps();
        crate::tunables::cost().band_floatexp == 1
            && !julia
            && fractal != FractalKind::Custom
            && caps.bla
            && self.resumable(fractal)
            && self.render_cfg.use_bla
            && !accumulates
            && actuators::can_chunk(self.perf.actuators.as_ref(), RenderMode::Floatexp)
            // Not with masses, though they have their own 2×2 tree (design/masses.md §16): in the
            // band the live view took a boundary view with them 67% longer in floatexp with the tree
            // than in df32 (view B at 1e10x, 6,000 iterations: 35.5 s against 21.3), and an inside
            // one only 19% less (27.0 s against 33.4), so the band stays df32.
            && self.masses_now().is_none()
            // ⛔Nor an inside colored by the period or its distance (coloring plans D3, G1): only the
            // df32 loop walks the cycle, so in floatexp the inside's lanes held what the BLA left
            // there, drawn as the period's hue (one flat color) or, as the distance, nested squares
            // (a period-159 minibrot at 3e6x, 2026-12-12; the export, df32, drew it right).
            && !self.coloring.interior_of(self.coloring.color_method).walks()
    }

    /// ⭐Whether a live walk can carry this frame's statistics (the live half of the trap windows,
    /// 2026-12-08): none accumulated as the orbit runs, as before, or the trap alone in a frame the
    /// trap walk takes (`MandelbrotParams::trap_walks`): only where a trap draws the outline (any other
    /// shape keeps its tiles, which show the picture as they finish), not with the trap's tail, not a custom
    /// formula's, not the inside's own trap with the basins, not an inside colored by the period or
    /// the plane's basins (their walk keeps its one pass), and only on a device with the four state
    /// targets a trap walk takes in every mode. The GPU asks the same of the params it gets and refuses
    /// a walk it cannot carry (`prepare`), so a disagreement costs a clamped pass, never a picture
    /// resolved without its lanes.
    pub(crate) fn walk_carries_stats(
        &self,
        fractal: FractalKind,
        julia: bool,
        band: RenderMode,
    ) -> bool {
        if !self.coloring.accumulates_as_it_runs() {
            return true;
        }
        let trap = self.coloring.trap();
        let basin = self.basin_for(julia);
        fractal != FractalKind::Custom
            && self.coloring.orbit_stats(band).accumulates_trap_alone()
            && self.coloring.trap_draws_outline()
            && trap.tail == 0
            && !(trap.inside.is_some() && basin.is_some())
            && !basin.is_some_and(|b| b.plane)
            && !self
                .coloring
                .interior_of(self.coloring.color_method)
                .walks()
            && actuators::can_chunk(self.perf.actuators.as_ref(), RenderMode::Floatexp)
    }

    /// ⭐What one step of this view's frames costs in plain steps (the live half of the trap windows,
    /// 2026-12-08): 1 without a trap; with one, `ColoringConfig::trap_price_weight` along the view's
    /// sample orbits (`sample_orbits`: centered at `center`, `span` wide and tall, a Julia set's at the
    /// view's c, asking `iters` steps). Every pixel count the live budget prices is this many pixels.
    pub(crate) fn trap_price(
        &self,
        band: RenderMode,
        center: (f64, f64),
        span: (fractadyne_core::FloatExp, fractadyne_core::FloatExp),
        julia: bool,
        iters: u32,
    ) -> f64 {
        // The masses' extra over the band's own step (`fractadyne_gpu::masses_step_weight`), added to a
        // trap's, in every band (design/masses.md §14).
        let masses =
            fractadyne_gpu::masses_step_weight(band.to_u32(), self.masses_now().as_ref()) - 1.0;
        if !self.coloring.orbit_stats(band).has(crate::Stat::Trap) {
            return 1.0 + masses;
        }
        let half = (0.5 * span.0.to_f64(), 0.5 * span.1.to_f64());
        let orbits = sample_orbits(center, half, julia.then_some(self.julia_c), iters);
        // The trap's weight is 1 + its extra over the card's step in the band; the masses' extra joins it.
        let trap = self.coloring.trap_price_weight(band, &orbits);
        trap + masses
    }

    /// Whether `fractal`'s frames may be spread over chunked passes: the family's capability, and
    /// for a custom formula its module's — not one with Fractint's sections, whose init and
    /// persistent variables live only in the single-pass loop. With masses too (design/masses.md §14):
    /// the live walks' chunk passes compile their term in as an export's do (`prepare_masses_chunk_now`,
    /// the trap walk's pairs with it), and only iteration windows bound a frame with them, whose chain
    /// is latency bound (up to ~23 us a step on the RTX 3080, §13 item 7).
    pub(crate) fn resumable(&self, fractal: FractalKind) -> bool {
        fractal.caps().resumable_passes
            && (fractal != FractalKind::Custom || self.custom.as_ref().is_none_or(|c| c.shader.resumable))
    }

    /// `build_params` epilogue: the no-reference placeholder guard on the iteration ask,
    /// the LIVE manifest + per-frame cost stamps + motion-jam accounting, and the final
    /// [`MandelbrotParams`] assembly. Body moved verbatim from `build_params`.
    #[allow(clippy::too_many_arguments)]
    fn bp_finish_params(
        &mut self,
        center_df: [f32; 4],
        julia_c: [f32; 4],
        span_mantissa: fractadyne_core::SpanMantissa,
        delta_exp: i32,
        lut: std::sync::Arc<Vec<[f32; 4]>>,
        lut_smooth: bool,
        sa: fractadyne_core::SeriesSkip,
        bla: std::sync::Arc<Vec<[f32; 4]>>,
        bla_on: u32,
        ref_offset: RefOffset,
        reproject: Option<[f32; 2]>,
        reproject_scale: f32,
        reproject_turn: [f32; 2],
        view_rot: f64,
        mode: RenderMode,
        fractal: FractalKind,
        julia: bool,
        eff_iter: u32,
        gpu_iter: u32,
        interacting: bool,
        will_reproject: bool,
        key_changed: bool,
        resolution: [u32; 2],
        ss: u32,
        spx: u64,
        tdr_steps: u64,
        tile: Option<[u32; 4]>,
        chunk_range: Option<[u32; 2]>,
        chunk_idx: u32,
        aa_filter: u32,
        hold_copy: bool,
        display_hold: bool,
        view_id: u32,
        pos_sig: u64,
        vi: usize,
        vs: usize,
        vidx: usize,
        vsub: usize,
        pin_frame: bool,
        split: [u32; 2],
        // A chunk pass, the climb probe or a settle tile was planned upstream (`ChunkPlan::pass`,
        // `tile_work`); whether it dispatches is decided below, after the freeze verdict.
        planned_pass: bool,
        // What one of the frame's steps costs in plain steps (`priced_px`); `spx` is priced already.
        pw: f64,
    ) -> MandelbrotParams {
        // The shader's count and the skip it applies (`shader_series`: the no-reference placeholder,
        // the partial-reference cap, the inversion rescue).
        let rc = &self.ref_cache[vi];
        let (base_iter, shader_iter, sa_skip_eff) =
            shader_series(mode.is_direct(), rc.ref_pt.is_some(), rc.partial, gpu_iter, rc.orbit_len, sa.skip);
        if shader_iter != base_iter && crate::diag::trace_on("tile") {
            crate::diag::trace(
                "tile",
                format!(
                    "sa-skip inversion averted: budget {base_iter} < sa_skip {} ⇒ raised to \
                     {shader_iter} (post-skip window {} iters)",
                    sa.skip,
                    shader_iter.saturating_sub(sa.skip),
                ),
            );
        }

        // LIVE MANIFEST. A frame that re-iterates is the only thing here that can lose the device,
        // and until now the crash report's `manifest:` line was EMPTY for every live crash — it is
        // set by the EXPORT request builder, so an on-screen death recorded nothing about the frame
        // that caused it. State the dispatch: this is the record that says whether a TDR came from
        // resolution, supersampling, or the iteration budget. Only on re-iterating frames, so a
        // reproject/cached frame costs nothing.
        // `sa_skip` and `bla_on` ride along because a chunk window is NOT priced by its width:
        // `fs_iterate_chunk` seeds `iter = sa_skip`, so every window ending at or below the skip
        // breaks on its first test and costs ~0 ms (`--chunk-sweep` measures exactly that). Without
        // the skip stamped, `chunk=[768,1792)` in a death manifest cannot say whether the ladder
        // that led there was climbing FREE windows — the fast lane doubles the license on each —
        // or real ones, and that is the open question in the field device-loss item. `bla_on=0` is
        // the other silent multiplier: the e100 crash was a pass running an empty tree at 0.04
        // Gsteps/s beside a 174 Gsteps/s pass in the SAME frame.
        // A chunked frame's real dispatch is its RANGE, not the full-frame nominal — the
        // same honesty rule the fe_steps stamp follows. The 985x735 "steps=1.810e11 vs
        // budget=6.000e10" manifest in crash-1787275348-0 read as a frame that ignored its
        // budget; it was a budget-sized chunk pass wearing the whole frame's price tag.
        // The first pass runs start_iter=0 through the SA skip, but the shader seeds at
        // `sa_skip_eff` and iterates only past it — so the real range is [max(s, sa_skip_eff),
        // e). Pricing the free [0, sa_skip) prefix would restore the very over-count this stamp
        // exists to avoid, in a second place (a frame that did 256 iters reading as 256k).
        // Computed once, here, for both the LIVE manifest and the frame record, so the two
        // cannot state different costs for one dispatch.
        let steps = match chunk_range {
            Some([s, e]) => spx
                .saturating_mul((ss as u64).saturating_mul(ss as u64))
                .saturating_mul(u64::from(e.saturating_sub(s.max(sa_skip_eff))).max(1)),
            None => spx
                .saturating_mul((ss as u64).saturating_mul(ss as u64))
                .saturating_mul(shader_iter.max(1) as u64),
        };
        if !will_reproject {
            let chunk_note = match chunk_range {
                Some([s, e]) => format!(" chunk=[{s},{e})"),
                None => String::new(),
            };
            // Per-view, for the LETHAL-BAND line in `update`: that line is ALWAYS logged, so it
            // is what a field report carries when nobody had a trace enabled. Recorded on
            // dispatching frames only — a reprojected frame prices nothing.
            // ⚠Record and report the EFFECTIVE skip — the number actually sent to the shader —
            // not `sa.skip`. The raw value is what the reference happens to carry; the shader may
            // be refusing it (see `usable_sa_skip`). A manifest printing the raw one says
            // `sa_skip=266796` on a frame whose shader was handed 0, which is exactly the question
            // this line exists to answer. Effective first, raw in parentheses.
            self.perf.last_sa_skip_v[vs.min(1)] = sa_skip_eff;
            // The regime the budget's next readings will measure (`series_collapse`): only a frame
            // that really iterates, since a held one prices nothing.
            if reproject.is_none() {
                let rc = &self.ref_cache[vi];
                self.perf.series_share[vs.min(1)] = (!mode.is_direct() && rc.ref_pt.is_some())
                    .then(|| (series_share(shader_iter, rc.orbit_len, sa_skip_eff), sa_skip_eff));
            }
            // The ask this view was planned at, for the complete-walk test at the reading drain.
            self.perf.planned_ask[vs.min(1)] = gpu_iter;
            self.perf.last_res_v[vs.min(1)] = [resolution[0], resolution[1]];
            let manifest = format!(
                "LIVE view={vs} mode={} {}x{} ss={ss} iter={shader_iter} (gpu_iter={gpu_iter}, \
                 eff={eff_iter}, boost={:.2}) steps={steps:.3e}{chunk_note} sa_skip={} (raw {}) \
                 bla_on={bla_on} budget={tdr_steps:.3e} tile={} orbit_len={} partial={} \
                 settled={} since_mode_switch={}",
                mode.to_u32(),
                resolution[0],
                resolution[1],
                self.perf.iter_boost[vs.min(1)],
                sa_skip_eff,
                sa.skip,
                tile.is_some(),
                self.ref_cache[vi].orbit_len,
                self.ref_cache[vi].partial,
                !interacting,
                match self.perf.mode_switch_frame[vidx] {
                    u64::MAX => "never".to_string(),
                    f => format!("{} frames", self.perf.frame_idx.saturating_sub(f)),
                },
            );
            // Also emit it under `req`, the same category the export builder traces its manifest
            // under. A crash report only ever shows the LAST frame; the field question — did the
            // chunk ladder climb windows that sat inside the SA skip — is about the frames BEFORE
            // it, and this is the only way to read them without waiting for another device loss.
            if crate::diag::trace_on("req") {
                crate::diag::trace("req", manifest.clone());
            }
            crate::diag::set_manifest(manifest);
        }

        // Record the nominal cost of a frame that will actually re-iterate, so `update` can price the
        // measurement that comes back for it. Only such frames run the pass, so only they arm a
        // timestamp — but the SINK must be attached on EVERY frame: the readback lands a couple of
        // frames later, by which time the view is usually serving cached/reproject frames, and a
        // sink-less pump would silently discard the reading.
        // Every mode: the controller in `update` SKIPS a view whose `fe_steps_last` is zero, so
        // leaving this floatexp-only would have armed df32 probes above that could never resolve
        // into a budget — measurement in name only.
        //
        // Keyed on `key_changed` ALONE. `&& !will_reproject` looked right — a reprojecting frame
        // re-samples the frozen texture instead of iterating — but it is not what the GPU actually
        // dispatches on, and on a view that reaches its final state during the reproject window it
        // meant the number was NEVER written: measured at the 6.6e18× df32 view as
        // `no reading (bits=true, ms=0.28, steps=0)` — a real timing thrown away for want of the
        // step count to price it against, on every frame, forever. With nothing to price, the
        // budget stays at the bootstrap floor, and once that floor drives the resolution shrink the
        // view is pinned at 205x162 upscaled to a 1431x1134 panel. The timing itself only ever
        // arrives from a dispatch that really ran, so pairing it with the last key change is safe;
        // a stale pairing costs one mis-priced measurement, which the ratio search corrects.
        // ⚠NOT on chunked frames. The chunk block has already paired this frame's dispatch
        // with its RANGE cost, and overwriting that with the full-frame count priced readings
        // against ~250× too many steps — Radeon autodive, 2026-08-20 (crash-1787261212-0): the
        // saved session booted DEEP, reference installs re-keyed a chunked dive frame every
        // ~300 ms, each stamped 1.838e11 against a ~210 ms bounded pass, and the budget rocketed
        // 6.8e9 → 6.0e10 in three seconds on rates the hardware never produced — every margin on
        // the Home glide's shallow side was then sized from that fantasy, and the device died at
        // the re-dive. The stamp still applies to un-chunked frames (R12: key on `key_changed`
        // alone, never `!will_reproject`); a chunked frame's completed-tail re-key goes unstamped
        // on purpose — one stale pairing costs one mis-priced measurement, which the ratio
        // search corrects, exactly as the paragraph above records.
        // ⚠Nor as the whole frame on a settle TILE: the tile block has paired it with its rect, and
        // the first tile of every grid is a key change (`key_change_steps`).
        let key_pass = key_changed && chunk_range.is_none();
        if key_pass {
            // A tile's steps are its rect's, priced here; the whole frame's, through `spx`.
            let steps = key_change_steps(spx, ss, gpu_iter, tile);
            let steps = if tile.is_some_and(|r| r[2] > 0 && r[3] > 0) {
                priced_steps(steps, pw)
            } else {
                steps
            };
            self.perf.fe_steps_last[vs] = steps;
            self.perf.fe_iter_frame[vs] = self.perf.frame_idx;
        }
        // The sink is what carries the GPU timestamp back at all. Attaching it only on floatexp was
        // the root of the whole floatexp-only budget: with no sink there is no measurement, so no
        // budget, so nothing for the shrink or the tiled settle to size a frame against — and those
        // were then gated on `is_fe` to match. Every mode measures now.
        let iterate_ms = Some(self.perf.iterate_ms[vs].clone());
        let iterate_steps = Some(self.perf.iterate_steps[vs].clone());
        let iterate_frame = Some(self.perf.iterate_frame[vs].clone());
        let iterate_armed_us = Some(self.perf.iterate_armed[vs].clone());
        // The GPU self-arms the maxiter-fraction readback on full-frame iterates and computes the
        // fraction itself (count and pixel denominator always from the same frame).
        let maxiter_count = Some(self.perf.maxiter_sink[vs.min(1)].clone());
        let norm_range = Some(self.perf.norm_sink[vs.min(1)].clone());
        let grad_range = Some(self.perf.grad_sink[vs.min(1)].clone());
        let grad_hist = Some(self.perf.hist_sink[vs.min(1)].clone());
        let work_counters = Some(self.perf.work_sink[vs.min(1)].clone());
        // LIVE palette auto-normalization (see `live_norm_cycle_offset`): when the frame's escaped
        // smooth-iter range is huge, a fixed cycle wraps the palette thousands of times between
        // adjacent pixels and a CORRECT dense escape field reads as speckle "noise pools" (the
        // corpus-14/15 aliasing, now surfacing live since the adaptive budget resolves these
        // fields). Smooth method only; range-thresholded so ordinary views keep classic coloring.
        let live_win = self.live_norm_window(vs);
        // ⭐W6 (U43): a HELD snapshot keeps the color map it was seen under. The map follows the
        // escape-range readings, and while a hold is served those readings are the composing walk's
        // — a picture nobody sees yet — so the snapshot was recolored every frame under another
        // picture's window; under the log map every value below the new `norm_lo` collapsed to one
        // color. The snapshot is of the frame the screen last showed live (`hold_copy` fires only
        // with no hold up), so its map is frozen at the copy. The user's own coloring still applies
        // at once: a change to it un-freezes (`norm_user_sig`).
        let user_sig = self.norm_user_sig();
        // ⭐…the window ITS PICTURE wants — the live one at the moment of the copy, which describes
        // the texture just copied — not the window the screen was last drawn under. While the drawn
        // window is still gliding after a change of picture, that is part of the way back to an
        // older picture's, and the next hold froze it again: on the 2026-10-25 path the run's first
        // window (1,210..1,415) came back at 2^88.8 for a picture escaping at 1,580..1,840, every
        // pixel wrapped several palette cycles. Drawn, the change of want glides like any other
        // (`drawn_norm_step`).
        if hold_copy {
            self.perf.hold_norm[vs] = Some((live_win, user_sig));
        }
        // ⭐A held picture that stood across a JUMP gives way to the new view's as a CUT: the drawn
        // window, the dissolve and the carried phase start afresh at the new picture's own window.
        // Each exists to keep ONE picture's colors steady from frame to frame; across a jump the
        // picture itself changes, and the old view's window drew the new picture as one pale color
        // that dissolved into it over 0.4 s (2026-10-31, a 100× click at 2^429). The hold waits for
        // that window first (`decide::PresentInputs::await_map`).
        let shown_held = display_hold || reproject.is_some();
        let vb = vs.min(1);
        if self.perf.jump_win[vb].is_some() && self.perf.shown_held[vb] && !shown_held {
            self.perf.jump_win[vb] = None;
            self.perf.jump_map_until[vb] = None;
            self.perf.norm_drawn[vs] = None;
            self.perf.palette_fade[vs] = PaletteFadeState::default();
            self.perf.palette_phase[vs] = PhaseCarry::default();
            if crate::diag::trace_on("palette") || crate::diag::trace_on("tile") {
                crate::diag::trace(
                    "tile",
                    format!(
                        "jump-reveal v={vs} f={}: the new picture arrives as a cut, window {live_win:?} locked={}",
                        self.perf.frame_idx, self.perf.norm_locked[vb]
                    ),
                );
            }
        }
        self.perf.shown_held[vb] = shown_held;
        // The held picture's own window, while one is served (inside, `None`: classic colors).
        // ⭐A picture held across a jump keeps the window it had when the jump came
        // (`Perf::jump_win`), reprojected or snapshotted alike: a snap to the nearest nucleus wipes
        // the live window (`invalidate_refs`), and the held picture, its escapes near 190,000 at
        // 2^40, was drawn under the classic map — the palette wrapping every few iterations, a field
        // of speckle for the second the snapped view took (2026-10-31).
        let jump_map = self.perf.jump_win[vb].filter(|&(_, u)| shown_held && u == user_sig).map(|(w, _)| w);
        let held_map = jump_map
            .or_else(|| self.perf.hold_norm[vs].filter(|&(_, u)| display_hold && u == user_sig).map(|(w, _)| w));
        // ⭐…REACHED BY GLIDING: a picture of another source wants another window, and drawing it at
        // once snapped the palette (`drawn_norm_step`).
        self.perf.norm_drawn[vs] = drawn_norm_step(
            self.perf.norm_drawn[vs],
            held_map.unwrap_or(live_win),
            held_map.is_some(),
            self.norm_pace(vs),
        );
        let drawn = self.perf.norm_drawn[vs].map(|d| d.win);
        let nm = drawn.map_or(NormMap { cycle: self.color_cycle(), offset: self.coloring.offset, mode: 0, lo: 0.0, eq: None }, |(mn, mx)| {
            self.norm_map_view(vs, mn, mx)
        });
        // ⭐…with its PHASE CARRIED: a window that slides with the zoom keeps every color where it
        // was, and a view at rest gives the carried phase back (`phase_carry_step`).
        let (carry, phase) =
            phase_carry_step(self.perf.palette_phase[vs], nm, drawn, user_sig, !interacting, (self.perf.last_dt_ms / 1000.0) as f32);
        self.perf.palette_phase[vs] = carry;
        let nm = NormMap { offset: nm.offset + phase, ..nm };
        // ⭐C11: a linked Julia pane is drawn under the set's map of this frame (the set's pane draws
        // first, `ui/central.rs`), one iteration on, so the Julia point z = c shows the color of the
        // set's point c. The set's window and phase come with it, and the dissolve below fades to it
        // as to any other map.
        let (nm, drawn) = match self.perf.view_map[0] {
            Some((set_map, set_drawn)) if vs == 1 && self.julia_linked() => (set_map.one_iteration_on(), set_drawn),
            _ => (nm, drawn),
        };
        self.perf.view_map[vs.min(1)] = Some((nm, drawn));
        // ⭐…and a change of map KIND (the normalization on or off, linear or log) DISSOLVES from the
        // last frame's map: no window glides from one kind to the other (`palette_fade_step`).
        let (fade_state, palette_fade) =
            palette_fade_step(self.perf.palette_fade[vs], nm, drawn.is_some(), user_sig, (self.perf.last_dt_ms / 1000.0) as f32, drawn);
        self.perf.palette_fade[vs] = fade_state;
        if !display_hold {
            self.perf.hold_norm[vs] = None;
        }
        // ⭐THE COLOR BOX IS THE SHOWN PICTURE'S, NOT THIS FRAME'S PASS'S. The decision sizes
        // `aa_filter` for the pass this frame renders, before the pin and freeze verdicts, and the
        // color pass applied it to whatever the frame SHOWS: a pin composing under the hold at a
        // quarter or an eighth of the resolution asked for a 4-texel box and blurred the held,
        // full-resolution picture for the pin's whole walk (40 of 735 moving frames of a 16-octave
        // glide with a same-card worker, 2026-10-21), and a frame expected to render that then froze
        // stretched the old picture under the new pass's box. So a picture shown again — held, or
        // re-sampled by a reprojection — is point-sampled while the view moves, as every held and
        // reprojected frame already was by the decision's own rule; on a still view a held picture
        // keeps the box it was seen with (U43's rule for the box), so composing the next tile or
        // sample under it never changes how it looks. A worker frame is a held one (`live_take`).
        if hold_copy {
            self.perf.hold_aa[vs] = self.perf.shown_aa[vs];
        }
        let aa_filter = if !(display_hold || reproject.is_some()) {
            aa_filter
        } else if interacting {
            1
        } else if display_hold {
            self.perf.hold_aa[vs].unwrap_or(1)
        } else {
            self.perf.shown_aa[vs].unwrap_or(1)
        };
        if !display_hold {
            self.perf.shown_aa[vs] = Some(aa_filter);
        }
        // The color map and box this frame is drawn under, for judging how the picture moves frame to frame.
        if crate::diag::trace_on("palette") {
            crate::diag::trace(
                "palette",
                format!(
                    "map v={vs} f={} interacting={interacting} held={} mode={} cycle={:.6e} offset={:.6} lo={:.3} shown={:?} fade={:.3} box={aa_filter} \
                     l2={:.4} drawn={:?} from=[{:.6e} {:.6} {} {:.3}] carry={:.4}",
                    self.perf.frame_idx,
                    u8::from(held_map.is_some()),
                    nm.mode,
                    nm.cycle,
                    nm.offset,
                    nm.lo,
                    self.perf.norm_shown[vs.min(1)],
                    palette_fade.weight,
                    // The depth, and the map a dissolve under way fades from (cycle, offset, mode,
                    // lo), so a reader can color any escape value exactly as this frame drew it.
                    if julia { &self.julia_viewport } else { &self.viewport }.log2_magnification(),
                    drawn,
                    palette_fade.cycle,
                    palette_fade.offset,
                    palette_fade.mode,
                    palette_fade.lo,
                    phase,
                ),
            );
        }
        let (cycle_eff, offset_eff) = (nm.cycle, nm.offset);

        // This dispatch's nominal cost: the TILE's pixels under a settle grid, the whole frame
        // otherwise; a CHUNKED frame's cost is the whole frame over its iteration RANGE, not the
        // full count. Travels with the pass so the timing comes back already paired.
        // A step-bounded pass's (`WALK_STEPS`): its running pixels × its step cap, the most it can
        // execute — its window `[·, walk_end)` says nothing of its cost.
        let step_cap = self.perf.chunk_step_cap_now[vs.min(1)];
        let nominal_steps = match (chunk_range, tile) {
            (Some([cs, ce]), _) => {
                let px = match self.perf.chunk_charged_px[vs.min(1)] {
                    0 => spx.saturating_mul((ss as u64).saturating_mul(ss as u64)),
                    charged => charged,
                };
                let iters = if step_cap > 0 { step_cap } else { ce.saturating_sub(cs).max(1) };
                px.saturating_mul(u64::from(iters))
            }
            (None, Some(r)) => priced_steps(tile_steps(r, ss, gpu_iter), pw),
            (None, None) => full_pass_steps(spx, ss, gpu_iter, split[0]),
        };
        // Display-honesty tripwire (`--motiontest` A3): an interacting frame whose live texture
        // diverges from the frozen bookkeeping must be serving the hold snapshot. If this ever
        // counts, some path displayed under-iterated content — the exact defect the pin exists to
        // prevent. (Pan-reproject frames display the snapshot too; their transform can lag the
        // pan by design — a recorded edge, not a defect.)
        if interacting && self.perf.chunk_dirty[vsub] && !display_hold {
            self.perf.dirty_shown[vsub] = self.perf.dirty_shown[vsub].wrapping_add(1);
        }
        // The render this frame's pixels belong to: a pinned refresh's passes all carry the
        // pin's tag (the frame it started on — the pin-START frame is not yet a pin frame but has
        // just created the pin with this very index), any other frame its own. The content
        // reading comes back with it (`ContentTrack`).
        let content_tag = match self.perf.pin[vsub].as_ref() {
            Some(p) if pin_frame || p.started_frame == self.perf.frame_idx => p.started_frame,
            _ => self.perf.frame_idx,
        };
        // W6: were the live texture's pixels the view the app believes, as this frame began? (For
        // the record; `live_stamp` moves to this frame's own pass further down.)
        let live_pixels_ok = self.perf.content[vsub]
            .live_pixels_ok(self.perf.pixels_stamp[vsub].load(std::sync::atomic::Ordering::SeqCst));
        let mut params = MandelbrotParams {
            iterate_ms,
            iterate_steps,
            iterate_frame,
            iterate_armed_us,
            iterate_prov: Some(self.perf.iterate_prov[vs].clone()),
            live_timing: self.perf.live_pass[vs.min(1)] && chunk_range.is_none() && tile.is_none(),
            timer_slots: crate::tunables::cost().timer_slots as u32,
            extra_ms: Some(self.perf.extra_ms[vs].clone()),
            extra_steps: Some(self.perf.extra_steps[vs].clone()),
            extra_frame: Some(self.perf.extra_frame[vs].clone()),
            live_ms: Some(self.perf.live_ms[vs.min(1)].clone()),
            live_steps: Some(self.perf.live_steps[vs.min(1)].clone()),
            live_frame: Some(self.perf.live_frame[vs.min(1)].clone()),
            live_prov: Some(self.perf.live_prov[vs.min(1)].clone()),
            split,
            now_us: Some(crate::app_micros),
            nominal_steps,
            pass_clock: (crate::tunables::instrument("FRACTADYNE_PASS_CLOCK") > 0)
                .then(|| self.perf.pass_clock_sink[vs.min(1)].clone()),
            pass_frame: self.perf.frame_idx,
            maxiter_count,
            norm_range,
            grad_range,
            grad_hist,
            work_counters,
            step_out: Some(self.perf.step_stats[vs.min(1)].clone()),
            norm_sig_out: Some(self.perf.norm_sig_sink[vs.min(1)].clone()),
            norm_sig: self.perf.norm_sig_submit[vs.min(1)],
            norm_complete: self.perf.norm_complete_submit[vs.min(1)],
            norm_complete_out: Some(self.perf.norm_complete_sink[vs.min(1)].clone()),
            norm_base: self.perf.norm_base[vs.min(1)],
            count_base: self.perf.count_base[vs.min(1)],
            norm_hist_out: Some(self.perf.norm_hist_sink[vs.min(1)].clone()),
            trap_window_out: Some(self.perf.trap_sink[vs.min(1)].clone()),
            trap_dist_out: Some(self.perf.trap_dist_sink[vs.min(1)].clone()),
            inside_window_out: Some(self.perf.inside_sink[vs.min(1)].clone()),
            content_tag,
            content_out: Some(self.perf.content_sink[vs.min(1)].clone()),
            chunk_walk: self.perf.chunk_count_walk[vs.min(1)],
            // The window's settled mode-2 walk under `WALK_STEPS` is step-bounded, as a worker GPU's
            // walks are (`LiveTwin::walk`); every other window pass cuts an iteration window.
            step_cap,
            tile,
            chunk_range,
            chunk_idx,
            probe_nonce: self.perf.probe_nonce[vs],
            orbit: self.ref_cache[vi].orbit.clone(),
            // A Julia view's critical orbit, for its rebases (`render::critical_orbit`).
            crit: self.ref_cache[vi].crit.clone(),
            rn: renorm_uniform(self.ref_cache[vi].rn.as_ref()),
            // The live view takes plain u-steps: its tree upload is keyed on `orbit_id` alone, and
            // a u-space tree is rebuilt with the BLA's `dc_max`, which that key does not see.
            rn_bla: std::sync::Arc::new(Vec::new()),
            orbit_id: self.ref_cache[vi].orbit_id,
            orbit_len: self.ref_cache[vi].orbit_len,
            bla,
            bla_on,
            // The masses' momentum's V samples (design/masses.md §17), which come with the orbit.
            masses_v: self.ref_cache[vi].masses_v.clone(),
            ref_offset,
            delta_exp,
            sa_skip: sa_skip_eff,
            sa_a: sa.a,
            sa_a_exp: sa.a_exp,
            sa_b: sa.b,
            sa_b_exp: sa.b_exp,
            sa_c: sa.c,
            sa_c_exp: sa.c_exp,
            center: center_df,
            julia_c,
            mode: mode.to_u32(),
            formula: fractal.formula_id(),
            custom: self.custom_shader_for(fractal, julia),
            color_hook: self.color_hook_for(fractal),
            hook_params: self.coloring.hook.gpu_params(),
            wrap: self.coloring.wrap.gpu_id(),
            band_texture: self.coloring.band_texturing(),
            stat_layer: self.coloring.stat_layering(),
            stat_bump: self.coloring.stat_bumping(),
            stat_gloss: self.coloring.stat_glossing(),
            // The statistics' fit (`layer_fit`): the range this frame bins them over, where it
            // publishes what they read, and the fit it colors by.
            stat_hist: self.stat_hist_for(vs.min(1)),
            stat_fit_out: Some(self.perf.stat_sink[vs.min(1)].clone()),
            stat_fit: self.stat_fits_shown(vs.min(1)),
            steps: self.coloring.steps as f32,
            edge: self.effects.edge_shade(),
            grid: self.effects.grid_lines(self.coloring.rays),
            angle: self.coloring.angle_coloring(),
            relief: self.effects.relief_light(),
            life: None, // Life frames are built by `build_life_params`, not here
            lsystem: None, // nor L-system frames (`build_lsystem_params`)
            julia: julia as u32,
            span_mantissa,
            max_iter: shader_iter,
            cycle: cycle_eff,
            offset: offset_eff,
            norm_mode: nm.mode,
            norm_lo: nm.lo,
            equalize: nm.eq,
            palette_fade,
            aa_palette: self.palette_aa(),
            lut,
            lut_smooth,
            light: self.effects.light as u32,
            light_angle: self.effects.light_angle.to_radians(),
            light_height: self.effects.light_height,
            de_on: self.effects.de as u32,
            de_strength: self.effects.de_strength,
            de_width: self.effects.de_width,
            de_phase: self.effects.de_phase,
            // The shown method: a method sheet preview recolors the view (`shown_method`).
            color_method: self.shown_method().gpu_id(),
            orbit_stats: self.coloring.orbit_stats(mode),
            stripe_freq: self.coloring.stripe_freq,
            // The lane statistic's tail: the stripe's, or the orbit's shape's (F3).
            stripe_tail: self.coloring.lane_tail(self.shown_method()).0,
            stripe_tail_len: self.coloring.lane_tail(self.shown_method()).1,
            shape_kind: self.coloring.orbit_shape,
            trap_type: self.coloring.trap_type.gpu_id(),
            trap_place: self.coloring.trap().place,
            trap_in: self.coloring.trap().inside,
            outline: self.coloring.outline_gpu_for(self.coloring.trap()),
            trap_tail: self.coloring.trap().tail,
            aa_filter,
            interior_col: self.view_interior_color(),
            // As shown: a method sheet preview shows that method's interior, and the palette
            // browser choosing the inside shows the inside palette it previews.
            interior: self.view_interior_shade(self.shown_method(), vs.min(1)),
            resolution,
            // The panel, which `build_params` knows and sets after this returns.
            display_res: [0, 0],
            ss,
            reproject: reproject.is_some() as u32,
            // A gated frame's DISPLAY samples the hold snapshot with its transform; reproject
            // frames keep their own. When the two co-assert — a freeze or pan while a PINNED
            // refresh (or its dirty residue) gates the display — the hold wins: the snapshot is
            // the last COMPLETE frame, and the live texture it would otherwise reproject is
            // mid-composition. (The settled gate never co-asserts: it requires a settled view.)
            uv_offset: if display_hold {
                [self.perf.hold_uv[vs][0], self.perf.hold_uv[vs][1]]
            } else {
                reproject.unwrap_or([0.0, 0.0])
            },
            uv_scale: if display_hold { self.perf.hold_uv[vs][2] } else { reproject_scale },
            uv_turn: if display_hold { self.perf.hold_turn[vs] } else { reproject_turn },
            hold_copy,
            display_hold,
            // Guided-tour spotlight (main view only), anchored to its fractal coordinate.
            vignette: if view_id == 0 {
                self.playback
                    .as_ref()
                    .map(|pb| crate::scripting::vignette_for(&pb.spotlights, &self.viewport, pb.cur_t))
                    .unwrap_or_default()
            } else {
                Default::default()
            },
            view_id,
            // The pane's own rotation (design/view-rotation.md; the dual view's Julia pane is view 1),
            // or on a pin frame the pin's (`build_params`).
            rotation: view_rot,
            // The cycle a Julia view's inside settles onto, for its basins (D4).
            basin: self.basin_for(julia),
            cycle_stop: self.cycle_stop_for(julia),
            // At any depth (design/masses.md §14): a deep frame's reference carries them too.
            masses: self.masses_now(),
            // Progressive on-settle supersampling command for this view (computed in
            // `drive_accumulation`). All-off on a moving/shallow/harness frame → a classic frame.
            jitter: self.perf.accum_cmd[vsub].jitter,
            aa_sample: self.perf.accum_cmd[vsub].sample,
            accum_present: self.perf.accum_cmd[vsub].present,
            accum_commit: self.perf.accum_cmd[vsub].commit,
            accum_reset: self.perf.accum_cmd[vsub].reset,
            // A still frame's colored picture is kept and blitted rather than colored again
            // (`fractadyne_gpu::ViewResources::color_keep`): the orbit overlay's animation repaints
            // a finished view ~90 times a second, and each repaint recolored every supersample.
            color_keep: crate::tunables::instrument("FRACTADYNE_NO_COLOR_KEEP") == 0,
            accum_external: self.perf.accum_ext_attach[vsub].take(),
            accum_folds: Some(self.perf.accum_gpu_folds[vsub].clone()),
            // The view the GPU stamps this frame's pixels with, and where it reports back which
            // view the texture is WHOLLY drawn at. `pos_sig` is the right identity because it is
            // the view's exact position as the shader sees it — the offset from the reference,
            // the exponent and the span — not the f64 center, which stops telling neighboring
            // deep views apart. See `ViewResources::content_stamp`.
            view_stamp: pos_sig,
            provenance: Default::default(), // completed below, once the frame's kind is classified
            ran_out: Some({
                // This frame draws the view (`Perf::view_drawn`).
                self.perf.view_drawn[vsub] = self.perf.frame_idx;
                self.perf.gpu_ran[vsub].clone()
            }),
            content_stamp_out: Some(self.perf.content_stamp[vsub].clone()),
            adopt: None,
            adopt_hold: false,
            adopt_stamp: 0, // set with `adopt`, below `build_params`' call of this
            // W6 (U42/U59): a snapshot taken this frame copies the pixels as the frame BEGINS, which
            // the app believes are `live_stamp` (set by the last real frame, or by an adoption
            // earlier in this one — it is updated for this frame's own pass only further down);
            // and the display gate serves a snapshot only with the app's verdict on it.
            hold_stamp: self.perf.content[vsub].live_stamp,
            hold_verified: self.perf.content[vsub].hold_verified,
            pixels_stamp_out: Some(self.perf.pixels_stamp[vsub].clone()),
            hold_out: Some(self.perf.gpu_hold[vsub].clone()),
            timer_states_out: Some(self.perf.timer_states[vsub].clone()),
        };
        // Record whether THIS frame really re-iterates (vs reprojecting a held frame) — the
        // motion-res controller adapts only on the interval that FOLLOWS a real frame, since
        // reprojection frames are ~free and carry no signal about the iterate cost (adapting on
        // them was the mixed-signal bug that pushed motion res to native between refreshes).
        self.perf.prev_real[vi.min(1)] = params.reproject == 0;
        // ⭐⭐THE ONE DISPATCH STAMP (W4; design/live-render-robustness.md §5.3). A pass may have been
        // PLANNED earlier in this frame — a chunk pass, the climb probe, a settle tile, an
        // un-chunked key change — but the freeze verdict comes later and can turn the frame into a
        // reprojection that dispatches nothing. Stamping at each planning site and unstamping here
        // (rewinding `fe_dispatch_frame` eight frames) left two lies behind: every reader of "frames
        // since the last dispatch" saw at least 8 after a frozen frame, whatever the truth, and the
        // registration and motion-jam counts below had already counted a dispatch that never ran
        // (they keyed on the early `will_reproject`, which the freeze verdict does not set). So the
        // stamp is taken once, here, from what the frame actually hands the GPU.
        let planned = planned_pass || key_pass;
        let dispatches = planned && params.reproject == 0;
        if dispatches {
            // W6: the first dispatch since a reading last fed the budget — what `budget_confident`
            // ages (the newest stays in `fe_dispatch_frame`). A dispatch on the frame a reading
            // arrived counts as fed, as `budget_confident` has always taken it.
            if self.perf.fe_dispatch_frame[vs] <= self.perf.fed_frame[vs] {
                self.perf.first_unfed_dispatch[vs] = self.perf.frame_idx;
            }
            self.perf.fe_dispatch_frame[vs] = self.perf.frame_idx;
        } else if planned {
            // ⭐Planned, then frozen: nothing ran, so nothing may pair a reading with its steps.
            // Measured in a user's log at 2^600: a frozen native-resolution `[0,28002]` frame's
            // never-run step count, priced by the next quick interval, lifted the motion rate ~50×
            // in one frame, the resolution ladder followed (`1.000 -> 0.125 -> 1.000` within 12 ms,
            // 49 changes in 80 s), and every change restarted a walk.
            self.perf.fe_steps_last[vs] = 0;
        }
        // SETTLE-TILE SERIALIZATION, counting half (`Perf::view_reg_pending`): every real dispatch of
        // this view owes a completion registration, whatever its shape, so a grid's first tile also
        // waits behind the whole frame or arm frame before it. A zero-area hold rect runs nothing.
        if dispatches && !will_reproject && tile.is_none_or(|r| r[2] > 0 && r[3] > 0) {
            self.perf.view_reg_pending[vs] = true;
            self.perf.view_dispatch_at[vs] = crate::app_micros();
            self.perf.view_dispatch_steps[vs] = self.perf.fe_steps_last[vs];
            self.perf.view_dispatch_moving[vs] = interacting;
            self.perf.view_dispatch_pin[vs] = self.perf.pin_pass_frame[vs] == self.perf.frame_idx;
            self.perf.view_dispatch_samples[vs] = resolution[0] as u64 * resolution[1] as u64 * (ss.max(1) as u64).pow(2);
        }
        // MOTION-JAM ACCOUNTING — one site, after the one dispatch stamp above.
        // Whatever shape this frame dispatched (full frame, settle tile, chunk range, climb
        // probe), `dispatches` says it ran and `fe_steps_last` says what it cost; count it
        // toward the unpriced backlog when it is full-size against the learned budget. A consumed
        // full-size reading retires exactly ONE dispatch in `update` — see `Perf::unpriced_full`
        // for why any looser credit (the original clear-on-any-reading) re-arms the gate off
        // stale small readings and lets monsters stack anyway (crash-1787275348-0). A
        // jam-clamped frame stays under the threshold by construction, so a jam never counts
        // itself.
        if dispatches && !will_reproject {
            let learned = budget_base(self.perf.fe_budget[vs], self.perf.bootstrap_steps(vs));
            if motion_jam_counts(self.perf.fe_steps_last[vs], learned) {
                self.perf.full_inflight[vs] = self.perf.full_inflight[vs].saturating_add(1);
                // Retirement is a REAL completion signal, not a reading: `update` registers a
                // `Queue::on_submitted_work_done` callback for this dispatch on the next frame
                // (after eframe has submitted this one) and decrements when it fires. Two
                // reading-based credits were tried and both were unsound — see the field doc on
                // `Perf::full_inflight` for the incidents.
                self.perf.full_reg_pending[vs] = self.perf.full_reg_pending[vs].saturating_add(1);
                let n = self.perf.full_inflight[vs];
                if interacting && n as u64 == crate::tunables::cost().motion_unpriced_max {
                    // Logged, not trace-gated (the lethal-band rule): if the field needed this
                    // gate, the log must already say so. But THROTTLED to one line per 5 s —
                    // episodes recur every few frames while a heavy dive outruns its readings,
                    // and a line per episode buried a session under ~1,300 of them.
                    let due = self
                        .perf
                        .jam_log_at
                        .is_none_or(|at| at.elapsed().as_secs_f64() > 5.0);
                    if due {
                        self.perf.jam_log_at = Some(std::time::Instant::now());
                        crate::diag::log_line(
                            "render",
                            &format!(
                                "motion jam: {n} full-size dispatches unpriced (budget {:.3e}) — motion frames dispatch at bootstrap until a price returns",
                                learned as f64
                            ),
                        );
                    }
                }
            }
        }
        // Remember which view we asked the GPU to stamp, so next frame's reading is compared
        // against the view it actually describes.
        self.perf.content_stamp_asked[vsub] = pos_sig;
        // …and which RENDER the live texture holds from here on, so the content reading that
        // comes back can be matched to it. A frame that is complete for its ask by construction
        // (unchunked, or a walk's completing pass / tail) with a real reference behind it is
        // verified without waiting; a pin's passes and a placeholder fill are not.
        if params.reproject == 0 {
            let pin_started = self.perf.pin[vsub].as_ref().is_some_and(|p| p.started_frame == self.perf.frame_idx);
            let has_ref = mode.is_direct() || self.ref_cache[vi].ref_pt.is_some();
            let ct = &mut self.perf.content[vsub];
            ct.live_tag = content_tag;
            ct.live_stamp = pos_sig;
            ct.live_complete =
                complete_by_construction(pin_frame || pin_started, chunk_range, gpu_iter, shader_iter, has_ref);
        }
        // Whether the GPU holds the state a walk resumes from once it has run this frame
        // (`Perf::walk_state_gone`): a walk's pass stores it and anything else frees it. A frozen
        // frame, or a settle grid's zero-area hold, sends nothing and leaves it as it is.
        if params.reproject == 0 && tile.is_none_or(|r| r[2] > 0 && r[3] > 0) {
            self.perf.walk_state_gone[vs] = chunk_range.is_none();
        }
        if crate::diag::trace_on("tile") {
            let ct = &self.perf.content[vsub];
            crate::diag::trace(
                "tile",
                format!(
                    "present f={} v={vs} shows={} tag={content_tag} live_ok={} hold_ok={} \
                     hold_active={}",
                    self.perf.frame_idx,
                    if display_hold {
                        "hold"
                    } else if params.reproject != 0 {
                        "reproject"
                    } else {
                        "live"
                    },
                    ct.live_verified(),
                    ct.hold_verified,
                    self.perf.hold_active[vs],
                ),
            );
        }
        // W4: what this frame IS, decided once, from what it handed the GPU (`frame_plan::classify`).
        let kind = crate::render::frame_plan::classify(crate::render::frame_plan::FrameFacts {
            reproject: params.reproject != 0,
            has_frozen: self.ref_cache[vi].has_drawn(),
            interacting,
            pin_pass: pin_frame
                || self.perf.pin[vsub].as_ref().is_some_and(|p| p.started_frame == self.perf.frame_idx),
            // This call's pass, or an earlier call's this frame (the one stamp above).
            dispatches: self.perf.fe_dispatch_frame[vs] == self.perf.frame_idx,
            tile: tile.is_some(),
            chunked: chunk_range.is_some(),
            accum: self.perf.accum_cmd[vsub].jitter != [0.0, 0.0],
        });
        // W6: the verdict the display gate is handed this frame, for the provenance gate's check that
        // the GPU never serves a hold the app has not verified (`ProvTally::unverified_served`).
        self.perf.hold_verified_sent[vsub] = (self.perf.frame_idx, params.hold_verified);
        // W6: the dispatch every reading armed this frame carries back (`fractadyne_gpu::Provenance`),
        // from the values just handed the GPU. The GPU completes it with the pass's own frame, nominal
        // steps and shader iteration count when it arms the reading.
        params.provenance = fractadyne_gpu::Provenance {
            view: vsub.min(u8::MAX as usize) as u8,
            res: [resolution[0], resolution[1]],
            ss,
            kind: kind.code(),
            walk_sig: if chunk_range.is_some() { self.perf.chunk_sig[vs].word() } else { 0 },
            view_stamp: pos_sig,
            ask: gpu_iter,
            ..Default::default()
        };
        // THE FRAME RECORD'S PLAN HALF (diag::frame_record), written from the values this
        // function just handed the GPU — never re-derived later. A second call in the same frame
        // (tiled settles can) overwrites the first; `plan_calls` says how many there were.
        {
            use crate::diag::frame_record::present;
            // The values this frame's pass reads (`build_params`' `values_now`).
            let values_now = self.custom_key_for(fractal);
            let offscreen = self.render_cli.run;
            let taken_up = &mut self.perf.value_seq[vsub];
            if taken_up.0 != values_now {
                *taken_up = (values_now, taken_up.1.wrapping_add(1));
            }
            let val_seq = taken_up.1;
            let rc = &self.ref_cache[vi];
            // …of the picture on screen: a held one's while it is shown.
            let shown =
                value_refresh::on_screen(display_hold, self.perf.content[vsub].hold_verified, self.perf.hold_values[vs], rc.shown_values);
            let r = &mut self.perf.rec[vsub];
            r.val_seq = val_seq;
            r.val_bits = value_refresh::seen_bits(
                values_now != 0 && !mode.is_direct() && !offscreen,
                value_refresh::Values {
                    set: if self.perf.value_refresh { self.perf.values_set[vsub] } else { values_now },
                    drawn: values_now,
                    shown,
                },
                self.perf.pin[vsub].as_ref().map(|p| p.values),
            );
            if r.val_bits & value_refresh::seen::TRACKED != 0 {
                let lim = &self.perf.value_limits[vsub];
                r.val_bits |= value_refresh::motion_bits(
                    self.perf.pin[vsub].as_ref().is_some_and(|p| p.value),
                    lim.held_frame > 0 && lim.held_frame == self.perf.frame_idx,
                    lim.cut_out,
                );
            }
            r.plan_calls = r.plan_calls.saturating_add(1);
            r.mode = mode.to_u32().min(u8::MAX as u32) as u8;
            r.res_w = resolution[0];
            r.res_h = resolution[1];
            r.ss = ss.min(u8::MAX as u32) as u8;
            r.iter = shader_iter;
            r.gpu_iter = gpu_iter;
            r.eff_iter = eff_iter;
            r.has_ref = rc.ref_pt.is_some();
            r.orbit_id = rc.orbit_id;
            r.ref_len = rc.orbit_len;
            r.ref_partial = rc.partial;
            r.ref_prec = rc.orbit_prec.min(u32::MAX as usize) as u32;
            r.sa_skip = sa_skip_eff;
            r.sa_skip_raw = sa.skip;
            r.bla_on = bla_on != 0;
            r.tdr_steps = tdr_steps;
            let (admitted, bound, confident) = self.perf.admission[vs.min(1)];
            r.admitted = admitted;
            r.admit_bound = bound.code();
            r.confident = confident;
            r.steps = steps;
            r.nominal_steps = nominal_steps;
            r.chunked = chunk_range.is_some();
            [r.chunk_lo, r.chunk_hi] = chunk_range.unwrap_or([0, 0]);
            r.tiled = tile.is_some();
            [r.tile_w, r.tile_h] = tile.map_or([0, 0], |t| [t[2], t[3]]);
            // The one stamp above, after the freeze verdict: a frozen frame reads as no dispatch.
            r.dispatched = self.perf.fe_dispatch_frame[vs] == self.perf.frame_idx;
            r.key_changed = key_changed;
            r.interacting = interacting;
            r.pin_frame = pin_frame;
            r.hold_copy = hold_copy;
            r.display_hold = display_hold;
            r.present = if display_hold {
                present::HOLD
            } else if params.reproject != 0 {
                present::REPROJECT
            } else {
                present::LIVE
            };
            r.content_tag = content_tag;
            r.live_complete = self.perf.content[vsub].live_complete;
            r.live_pixels_ok = live_pixels_ok;
            r.norm_frozen = held_map.is_some();
            r.reuse_refused = self.perf.reuse_refused[vsub];
            r.norm_complete = self.perf.norm_complete_submit[vsub];
            r.accum_present = self.perf.accum_cmd[vsub].present;
            r.frame_kind = kind.code();
            // The walk this frame's pass belongs to; 0 when the frame is not a walk pass.
            r.walk_sig = if chunk_range.is_some() { self.perf.chunk_sig[vs].word() } else { 0 };
        }
        params
    }

    /// The held frame's display transform on view `v` (`frame_plan::hold_transform`):
    /// `[uv_off.x, uv_off.y, uv_scale]` for `gap_oct` octaves of zoom since it was rendered
    /// (`frozen − now`) and the view's center `off` from the held frame's, in spans of the view now
    /// along the plane's axes (turned here into the held frame's screen axes), the held frame
    /// rendered at `held_rot`; with the turn between the two (`[0, 0]`: none).
    /// ⭐The ONE site the hold transforms (the freeze, a worker frame, the two snapshots, a direct
    /// view's) take it from, so the bound they apply cannot differ — and the bound that applied goes
    /// into the frame record (`hold_floor`, U39: whether a jump clamp put the held frame on screen at
    /// a smaller magnification than the view's). `full`: at full size at most, and centered, as
    /// during a stepped Home.
    fn hold_transform_for(
        &mut self,
        v: usize,
        gap_oct: f64,
        off: (f64, f64),
        held_rot: f64,
        full: bool,
    ) -> ([f32; 3], [f32; 2]) {
        // `off` is along the plane's axes: the held frame's screen axes are turned by its own angle,
        // and the view's against them by the difference (`frame_plan::hold_turn`, the color pass's
        // `uv_turn`).
        let vp = if v == 1 { &self.julia_viewport } else { &self.viewport };
        let off = crate::render::frame_plan::plane_spans_on_screen(off, held_rot, vp.height_px / vp.width_px);
        let turn = crate::render::frame_plan::hold_turn(held_rot, vp.rotation);
        // U39: the jump floor only where a jump stands between the held frame and the view
        // (`frame_plan::hold_jump_next`), never inferred from a zoom velocity only Space writes.
        let jumped = self.perf.hold_jump[v.min(1)];
        let stepping = self.perf.hold_home_step[v.min(1)] || full;
        let (t, code) = crate::render::frame_plan::hold_transform(gap_oct, jumped, stepping, off);
        // The held picture keeps the colors it had when the jump came (`Perf::jump_win`), taken on
        // the jump's first held frame — before anything at the new view could feed the window — and
        // kept through a second click or a snap until the new picture replaces it.
        if jumped && self.perf.jump_win[v.min(1)].is_none() {
            let win = self.live_norm_window(v.min(1));
            self.perf.jump_win[v.min(1)] = Some((win, self.norm_user_sig()));
        }
        let p = &mut self.perf.hold_floor_pending[v.min(1)];
        *p = (*p).max(code);
        (t, turn)
    }

    /// View `v`'s picture drawn at `held` (`RefCache::drawn_view`), placed for the view at `center`
    /// and `2^l2` (its span as a mantissa over `2^delta_exp`): [`Self::hold_transform_for`].
    /// Unmoved when nothing has been drawn: the first picture is this view's. `direct`: the view
    /// now is (`frame_plan::direct_hold_full_size`).
    #[allow(clippy::too_many_arguments)]
    fn place_held(
        &mut self,
        v: usize,
        held: Option<&crate::DrawnView>,
        center: &[fractadyne_core::BigFloat; 2],
        l2: f64,
        delta_exp: i32,
        span: (f64, f64),
        precision: usize,
        direct: bool,
    ) -> ([f32; 3], [f32; 2]) {
        let Some(held) = held else { return ([0.0, 0.0, 1.0], [0.0, 0.0]) };
        let gap = held.l2 - l2;
        let (octaves, part) = crate::render::frame_plan::offset_octaves_past_floor(gap);
        let off = |i: usize, span: f64| {
            let d = fractadyne_core::ref_offset_mantissa(&center[i], &held.center[i], delta_exp + octaves, precision);
            d / span * (-part).exp2()
        };
        let off = (off(0, span.0), off(1, span.1));
        let full = direct && crate::render::frame_plan::direct_hold_full_size(gap);
        self.hold_transform_for(v, gap, off, held.rot, full)
    }

    /// A moving df32 frame of view `lr` did not render live, for `why`: remember it, and under
    /// `FRACTADYNE_TRACE=live` say so once when that reason starts to apply (`detail` is built only
    /// then).
    fn note_live_no(&mut self, lr: usize, why: LiveNo, detail: impl FnOnce() -> String) {
        if self.perf.live_no[lr] == why as u8 {
            return;
        }
        self.perf.live_no[lr] = why as u8;
        if crate::diag::trace_on("live") {
            crate::diag::trace(
                "live",
                format!("live-refresh v={lr} f={} No: {why:?} {}", self.perf.frame_idx, detail()),
            );
        }
    }

    /// [`Self::build_params_drawing`], which see, of the custom formula the view draws. With
    /// `VALUE_REFRESH` on, that can be other than the one set (`value_refresh`): it is `self.custom`
    /// while the frame is built, and at no other time.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build_params(
        &mut self,
        center_bf: [fractadyne_core::BigFloat; 2],
        center: (f64, f64),
        span: (fractadyne_core::FloatExp, fractadyne_core::FloatExp),
        magnification: f64,
        log2mag: f64,
        fractal: FractalKind,
        julia: bool,
        eff_iter: u32,
        interacting: bool,
        aa_target: u32,
        resolution: [u32; 2],
        view_id: u32,
        reproject: Option<[f32; 2]>,
    ) -> MandelbrotParams {
        let v = (view_id as usize).min(1);
        // Stage 3's limits (`value_refresh::Limits`): what has come of this view's value passes. A still
        // view ends the cut-out, one that settles too (below): a value pass there may take long.
        self.value_times(v, interacting);
        if !self.perf.value_refresh {
            return self.build_params_drawing(
                center_bf, center, span, magnification, log2mag, fractal, julia, eff_iter, interacting, aa_target,
                resolution, view_id, reproject,
            );
        }
        self.perf.values_set[v] = self.custom_key_for(fractal);
        let drawing = self.choose_drawn(fractal, julia, magnification, interacting, v);
        let refresh = self.perf.pin[v].as_ref().map(|p| (p.started_frame, p.values));
        let set = std::mem::replace(&mut self.custom, drawing);
        self.drop_refs_of_other_values(v);
        // ⭐Stage 3 at the stop (`Limits::settling`): until a picture of the values the view stopped at
        // is up, its frames are planned as a moving view's (one sample a pixel), so a value refresh
        // draws them small first, and the walk at rest then holds that picture, not the drag's first.
        let settling = self.value_settling(v, fractal, julia, magnification, interacting);
        let (moving, aa) = if settling { (true, 1) } else { (interacting, aa_target) };
        let params = self.build_params_drawing(
            center_bf, center, span, magnification, log2mag, fractal, julia, eff_iter, moving, aa, resolution, view_id,
            reproject,
        );
        let drawn = self.custom_key_for(fractal);
        self.custom = set;
        // A refresh of the values drawn that ended, and not on the screen (`Progress::ended_unshown`).
        // ⛔One of other values, which `must_stop` ended, is not one of these.
        if let Some((started, own)) = refresh.filter(|&(_, own)| own == drawn) {
            let running = self.perf.pin[v].as_ref().is_some_and(|p| p.started_frame == started);
            if !running && self.ref_cache[v].shown_values != Some(own) {
                self.drawn[v].ended_unshown = true;
            }
        }
        params
    }

    /// Build the GPU params for one fractal view, computing the perturbation
    /// reference (deep Mandelbrot) or selecting the direct df32 path. Shared by the
    /// single view and both panels of the dual view. Of `self.custom`, as [`Self::build_params`] has
    /// it, where it is a custom formula's.
    #[allow(clippy::too_many_arguments)]
    fn build_params_drawing(
        &mut self,
        center_bf: [fractadyne_core::BigFloat; 2],
        center: (f64, f64),
        span: (fractadyne_core::FloatExp, fractadyne_core::FloatExp),
        magnification: f64,
        log2mag: f64,
        fractal: FractalKind,
        julia: bool,
        eff_iter: u32,
        interacting: bool,
        // Anti-alias supersampling target for this frame (1 while moving; ramps up on settle via the
        // caller's progressive-settle stages). Clamped to the GPU texture limit below.
        aa_target: u32,
        resolution: [u32; 2],
        view_id: u32,
        // Some(uv_offset) → pan reprojection: reuse the cached orbit + frozen iteration texture
        // and translate it in the color pass (no bignum recompute, no re-iterate). Only honored
        // at deep zoom (mode ≠ 1) once a reference exists for this view.
        reproject: Option<[f32; 2]>,
    ) -> MandelbrotParams {
        // ---- pinned refresh, pre-step (option C, design/mode2-chunking.md §10-§11) ----
        // While a chunked refresh is PINNED, this frame renders the pinned view — the view
        // parameters are shadowed below, so every derivation downstream (offsets, SA/BLA gating,
        // step math) is exactly what it would be if the user sat at the pinned view — while the
        // display keeps serving the hold snapshot under a transform that tracks the LIVE view.
        // The pin's verdict runs FIRST, on the live inputs: `Adopt` must land before `reuse_hold`
        // reads `frozen_l2`, and only `Continue` licenses the shadowing.
        let vsub = (view_id as usize).min(1);
        // The custom formula's values this frame draws, whatever a pin began with (`value_refresh`).
        let values_now = self.custom_key_for(fractal);
        // The pane's rotation (a pin frame's is the pin's: see the shadowing below).
        let view_rot = if view_id == 1 { self.julia_viewport.rotation } else { self.viewport.rotation };
        // The panel-size PARAM, saved before `resolution` is rebound downstream: the pin captures
        // it, and any change abandons (a resize re-scales everything derived from it).
        let panel_res = resolution;
        // ⭐THE ONE PLACE a frame's resolution is made (`frame_plan::Resolution`, B7): from here on it
        // is changed only by `Resolution::scaled`, or replaced by the one a pin or a grid was formed
        // at — and the walk's identity takes nothing else.
        let resolution = Resolution::panel(resolution);
        // Live-view values the display transform needs on pin frames (after the shadowing, the
        // locals describe the pinned view). The delta_exp/mantissa/precision trio is derived from
        // the LIVE span so the hold transform's offsets stay O(1) at any depth.
        let live_l2 = log2mag;
        let (live_de, live_smx, live_smy, live_prec) = {
            let de = if span.0.m == 0.0 { 0 } else { span.0.log2().floor() as i32 };
            let s = -(de as f64);
            (
                de,
                span.0.mul_pow2(s).to_f64(),
                span.1.mul_pow2(s).to_f64(),
                fractadyne_core::precision_for_octaves(log2mag.max(0.0).ceil() as u64),
            )
        };
        // U39: did the view just JUMP in — a sudden step from rest, not a glide at any speed
        // (`frame_plan::is_jump_in`)? Then the held frame stands across a jump until a new one is
        // latched, and only then may its magnification be clamped (`frame_plan::hold_jump_next`).
        // On the LIVE view, before a pin shadows it; once per frame (a tiled settle can build twice,
        // and a repeat call's zero step would make the next glide step look sudden).
        if self.perf.hold_seen_frame[vsub] != self.perf.frame_idx {
            self.perf.hold_seen_frame[vsub] = self.perf.frame_idx;
            let d_l2 = log2mag - self.perf.hold_l2_last[vsub];
            let jumped_in = crate::render::frame_plan::is_jump_in(d_l2, self.perf.hold_step_last[vsub]);
            self.perf.hold_l2_last[vsub] = log2mag;
            self.perf.hold_step_last[vsub] = d_l2.abs();
            self.perf.hold_jump[vsub] =
                crate::render::frame_plan::hold_jump_next(self.perf.hold_jump[vsub], jumped_in, false);
        }
        let mut pin_frame = false;
        if self.perf.pin[vsub].is_some() {
            // A worker frame on screen shows the live view at least as well as this pin's frame
            // could (`motion_worker::frame_quality`; their ranking holds for the rest of a dive):
            // the pin's work can never reach the screen.
            // ⛔Not in the autopilot's STEPPED dive while the worker frame is too far back for it.
            // Between its jumps the view stands still, so the worker renders nothing new (it runs
            // only while the view moves), and the frame the stepped dive waits for — one within an
            // octave of its depth (`autopilot::step_frame_ready`) — can then only come from the pin.
            // A full-resolution worker frame two octaves back still out-ranks a 145-px pin at the
            // new depth, so every pin was stopped and the dive waited forever (2026-11-01, the
            // user's dive at 2^1034 and the replay at 2^1032; worker off, the same replay reached
            // its 1e319x limit). A worker frame the dive can step on still stops the pin.
            let stepping_dive = vsub == 0
                && self.autopilot.active
                && self.autopilot.stepping
                && !crate::autopilot::step_frame_ready(log2mag, self.ref_cache[vsub].frozen_l2);
            let superseded = !stepping_dive && self.perf.pin[vsub].as_ref().is_some_and(|p| {
                let rc = &self.ref_cache[vsub];
                let pin_res = ((p.resolution[0] * p.ss.max(1)) as f64 / p.panel[0].max(1) as f64).log2();
                rc.frozen_by_worker
                    && crate::motion_worker::frame_quality(rc.frozen_res, rc.frozen_l2, log2mag)
                        >= crate::motion_worker::frame_quality(pin_res, p.log2mag, log2mag)
            });
            // ⛔Before everything that could go on with it, show it or run its next set: a pass on other
            // values than its own would mix two pictures (`value_refresh`).
            let other_values = self.perf.pin[vsub]
                .as_ref()
                .is_some_and(|p| value_refresh::must_stop(self.perf.value_refresh, p.values, values_now));
            // ⭐A VALUE REFRESH (stage 3) stops when its pass in flight runs past the pin gate's wait,
            // where the gate would let the next out behind it, and once value refreshes are cut out
            // (`value_refresh` limits 1 and 3). The old picture stays.
            let limited = self.perf.pin[vsub].as_ref().is_some_and(|p| p.value) && {
                let age = crate::app_micros().saturating_sub(self.perf.pin_dispatch_at[vsub]);
                let wait = pin_gate_timeout_us(
                    self.perf.pin_reg_pending[vsub] == 0,
                    self.perf.last_dt_ms,
                    crate::tunables::cost().pin_timeout_scaled == 1,
                );
                let late = value_refresh::is_late(self.perf.pin_inflight[vsub], age, wait);
                let lim = &mut self.perf.value_limits[vsub];
                if late && !lim.late {
                    (lim.late, lim.cut_out) = (true, true);
                    crate::diag::log_line(
                        "render",
                        &format!(
                            "value refresh v{vsub}: its pass is still running after {:.0} ms (the pin gate waits {:.0} ms): \
                             stopped, and none starts until it has finished and the view has been still",
                            age as f64 / 1000.0,
                            wait as f64 / 1000.0,
                        ),
                    );
                }
                lim.late || lim.cut_out
            };
            // Stage 3: a worker frame on screen ends only a pin of the values it shows (`supersedes_values`).
            let shown = self.ref_cache[vsub].shown_values;
            let superseded = superseded
                && self.perf.pin[vsub].as_ref().is_some_and(|p| {
                    crate::motion_worker::supersedes_values(self.perf.value_motion, shown, p.values)
                });
            let verdict = if limited {
                PinVerdict::Stop(PinStop::Limit)
            } else if other_values {
                PinVerdict::Stop(PinStop::Values)
            } else if superseded {
                self.perf.live_stats[vsub].superseded += 1;
                PinVerdict::Stop(PinStop::Superseded)
            } else {
                let pin = self.perf.pin[vsub].as_ref().unwrap();
                // Pan drift in LIVE view-spans. The shared exponent cancels in the ratio, and the
                // live values keep both mantissas O(1), so this is depth-safe.
                let pan_spans = if interacting {
                    let dx = fractadyne_core::ref_offset_mantissa(
                        &center_bf[0], &pin.center_bf[0], live_de, live_prec,
                    ) / live_smx;
                    let dy = fractadyne_core::ref_offset_mantissa(
                        &center_bf[1], &pin.center_bf[1], live_de, live_prec,
                    ) / live_smy;
                    dx.abs().max(dy.abs())
                } else {
                    0.0 // the verdict stops on `interacting` before this can matter
                };
                let rc = &self.ref_cache[vsub];
                // The pin's render is tagged with the frame it started on (every pass carries
                // that tag to the GPU), so the content readings that come back can be matched to
                // it — see `ContentTrack`.
                let ct = &self.perf.content[vsub];
                let tag = pin.started_frame;
                // The autopilot holds its last valid frame rather than adopt a mostly-interior one
                // its cut-off reference made (`clamped_blackout`): such a pin finishes as blank.
                let blackout = vsub == 0
                    && self.autopilot.active
                    && ct.reading_for(tag).is_some_and(|r| clamped_blackout(pin.clamped, r.escaped, r.px));
                let past_range_top = self.perf.norm_range[vsub].is_some_and(|(_, hi)| {
                    hi > 0.0
                        && self.perf.chunk_cursor[vsub] as f64
                            >= hi as f64 * crate::tunables::RANGE_TOP_MARGIN
                });
                pin_verdict(
                    pin,
                    &PinInputs {
                        interacting,
                        caller_reproject: reproject.is_some(),
                        drift_oct: (log2mag - pin.log2mag).abs(),
                        pan_spans,
                        orbit_id: rc.orbit_id,
                        orbit_len: rc.orbit_len,
                        same_point: rc.ref_pt == pin.ref_pt,
                        panel: panel_res,
                        frame_idx: self.perf.frame_idx,
                        cursor: self.perf.chunk_cursor[vsub],
                        // A value refresh at the stop ends once its picture has converged.
                        policy: value_refresh::pin_policy(
                            pin.value,
                            self.perf.value_limits[vsub].settle_from != 0,
                            self.refresh_policy(),
                        ),
                        detail: ct.detail_for(tag).map(|d| d && !blackout),
                        reading_final: ct.reading_final_for(tag, pin.gpu_iter),
                        converged: ct.converged_for(tag),
                        past_range_top,
                        turn_deg: fractadyne_core::wrap_rotation(view_rot - pin.rotation).abs(),
                    },
                )
            };
            let (rc_orbit_id, rc_orbit_len) =
                (self.ref_cache[vsub].orbit_id, self.ref_cache[vsub].orbit_len);
            match verdict {
                PinVerdict::Adopt | PinVerdict::AdoptConverged => {
                    let pin = self.perf.pin[vsub].take().unwrap();
                    let converged = verdict == PinVerdict::AdoptConverged;
                    if converged {
                        self.perf.adopt_converged[vsub] =
                            self.perf.adopt_converged[vsub].wrapping_add(1);
                    }
                    self.perf.content[vsub].note_adopt(crate::app_micros());
                    // Feed the refresh-resolution feedback: how long this pin took at its
                    // resolution is the measurement the next refresh is sized from.
                    self.perf.pin_frames_last[vsub] =
                        self.perf.frame_idx.saturating_sub(pin.started_frame).max(1);
                    self.perf.pin_res_last[vsub] =
                        (pin.resolution[0] as f64 / pin.panel[0].max(1) as f64).clamp(0.05, 1.0);
                    // ADOPT-ON-COMPLETION: the last pass landed, so the live G-buffer holds a
                    // COMPLETE render of the pinned view. Latch it as the frozen frame — the
                    // write every pin frame deferred — and let this frame proceed live: small
                    // drift → `reuse_hold` reprojects the new texture (the reveal, through the
                    // ordinary freeze path — a proven drop, not a new gate); large drift → the
                    // next pin starts this same frame, snapshotting the fresh texture.
                    self.ref_cache[vsub].shown_values = Some(pin.values);
                    self.perf.texture_value_pic[vsub] = pin.value;
                    self.ref_cache[vsub].frozen_center = Some(pin.center_bf.clone());
                    self.ref_cache[vsub].frozen_l2 = pin.log2mag;
                    self.ref_cache[vsub].frozen_rot = pin.rotation;
                    self.ref_cache[vsub].direct_view = None;
                    self.ref_cache[vsub].frozen_upp_l2 = pin.upp_l2;
                    self.ref_cache[vsub].frozen_at = Some(Instant::now());
                    self.ref_cache[vsub].frozen_frame = pin.started_frame;
                    self.ref_cache[vsub].frozen_res =
                        ((pin.resolution[0] * pin.ss.max(1)) as f64 / pin.panel[0].max(1) as f64).log2();
                    self.ref_cache[vsub].frozen_by_worker = false;
                    self.ref_cache[vsub].local_l2 = pin.log2mag;
                    self.ref_cache[vsub].local_at = Some(Instant::now());
                    self.perf.chunk_dirty[vsub] = false;
                    // The pin's walk was USED — a converged adoption stops short of its end on
                    // purpose — so the walk the next frame starts does not count it as lost (A4).
                    self.perf.chunk_walk_end[vsub] = 0;
                    // A new held frame: no jump stands between it and the view it was rendered at.
                    self.perf.hold_jump[vsub] = false;
                    self.perf.adopt_complete[vsub] =
                        self.perf.adopt_complete[vsub].wrapping_add(1);
                    bl::emit(vsub, bl::Kind::PinAdopt, 0, 0, (live_l2 - pin.log2mag).abs() as f32);
                    // A SPLIT's texture is complete by construction — every pixel ran the whole
                    // ask in its set's pass — so it is verified as a single live pass is, and the
                    // next split may snapshot it this same frame.
                    if pin.split > 1 {
                        let ct = &mut self.perf.content[vsub];
                        ct.live_tag = pin.started_frame;
                        ct.live_complete = true;
                        if crate::diag::trace_on("live") {
                            crate::diag::trace(
                                "live",
                                format!(
                                    "split v={vsub} f={} adopt {} passes from f{} lag_oct={:.2}",
                                    self.perf.frame_idx,
                                    pin.split,
                                    pin.started_frame,
                                    (live_l2 - pin.log2mag).abs(),
                                ),
                            );
                        }
                    }
                    if crate::diag::trace_on("tile") {
                        let ct = &self.perf.content[vsub];
                        crate::diag::trace(
                            "tile",
                            format!(
                                "pin-adopt v={vsub} f={} ask={} cur={} lag_oct={:.2} mode={} \
                                 escaped={} period={:.2}s",
                                self.perf.frame_idx,
                                pin.gpu_iter,
                                self.perf.chunk_cursor[vsub],
                                (live_l2 - pin.log2mag).abs(),
                                if converged { "converged" } else { "full" },
                                ct.last.map_or("-".to_string(), |r| format!(
                                    "{}/{}",
                                    r.escaped, r.px
                                )),
                                ct.refresh_period_s,
                            ),
                        );
                    }
                }
                PinVerdict::Stop(reason) => {
                    if reason == PinStop::Superseded {
                        self.perf.pin_superseded_pending[vsub] = true;
                    }
                    if reason == PinStop::Blank {
                        self.perf.content[vsub].blank_walks =
                            self.perf.content[vsub].blank_walks.saturating_add(1);
                        self.perf.blank_walks_total[vsub] =
                            self.perf.blank_walks_total[vsub].wrapping_add(1);
                        // Stage 3 at the stop: a value refresh's blank is its values' picture, and the
                        // walk at rest draws it (`value_refresh::Limits::ended_blank`).
                        let blank_values = self.perf.pin[vsub].as_ref().filter(|p| p.value).map(|p| p.values);
                        if let Some(values) = blank_values {
                            self.perf.value_limits[vsub].ended_blank(values);
                        }
                    }
                    // A pin the view outran (drift / age) is the strongest "too slow at this
                    // resolution" reading there is; other abandons say nothing about cost.
                    if matches!(reason, PinStop::Drift | PinStop::Age) {
                        if let Some(p) = self.perf.pin[vsub].as_ref() {
                            self.perf.pin_frames_last[vsub] =
                                self.perf.frame_idx.saturating_sub(p.started_frame).max(1);
                            self.perf.pin_res_last[vsub] =
                                (p.resolution[0] as f64 / p.panel[0].max(1) as f64).clamp(0.05, 1.0);
                        }
                    }
                    let why = match reason {
                        PinStop::Drift | PinStop::Pan | PinStop::Turn => bl::Abandon::Drift,
                        PinStop::Age => bl::Abandon::Age,
                        PinStop::Superseded => bl::Abandon::Superseded,
                        PinStop::Orbit | PinStop::Panel | PinStop::Values => bl::Abandon::Rekeyed,
                        _ => bl::Abandon::Other,
                    };
                    bl::emit(vsub, bl::Kind::PinAbandon, why as u32, 0, 0.0);
                    self.perf.pin[vsub] = None;
                    // The dirty residue survives most abandons (the texture still diverges from
                    // the frozen bookkeeping, and the display must keep serving the snapshot
                    // until something complete lands) — except at the settle edge, where the
                    // settled path recomposes and its progressive partials are the accepted
                    // settled UX.
                    if reason == PinStop::Settled {
                        self.perf.chunk_dirty[vsub] = false;
                    }
                    if crate::diag::trace_on("tile") {
                        crate::diag::trace(
                            "tile",
                            format!(
                                "pin-abandon v={vsub} f={} reason={reason:?} cur={} ask={}",
                                self.perf.frame_idx,
                                self.perf.chunk_cursor[vsub],
                                self.perf.chunk_sig[vsub].ask()
                            ),
                        );
                    }
                }
                PinVerdict::Continue => {
                    pin_frame = true;
                    // A walk past its ask waits only for its last pass's reading.
                    if let Some(p) = self.perf.pin[vsub].as_ref() {
                        if p.split <= 1 && self.perf.chunk_cursor[vsub] >= p.gpu_iter {
                            bl::emit(vsub, bl::Kind::PinVerify, 0, 0, 0.0);
                        }
                    }
                    // A same-point extension was admitted (see `pin_verdict`): re-key the pin to
                    // the reference now installed, so the next frame compares against it rather
                    // than re-deriving the exemption, and so a LATER change is judged against the
                    // orbit the passes are actually running on.
                    if let Some(p) = self.perf.pin[vsub].as_mut() {
                        if p.orbit_id != rc_orbit_id || p.orbit_len != rc_orbit_len {
                            if crate::diag::trace_on("tile") {
                                crate::diag::trace(
                                    "tile",
                                    format!(
                                        "pin-rekey v={vsub} f={} orbit {}→{} len {}→{} (same point, resumed)",
                                        self.perf.frame_idx, p.orbit_id, rc_orbit_id, p.orbit_len, rc_orbit_len
                                    ),
                                );
                            }
                            p.orbit_id = rc_orbit_id;
                            p.orbit_len = rc_orbit_len;
                        }
                    }
                }
            }
        }
        // A reference build parked behind the pin that just ended lands now, before this frame's
        // freeze verdict and any new pin, so both see the fresh reference.
        self.flush_deferred_install(vsub);
        // The live center survives only on pin frames (the hold transform needs it); everything
        // else the transform needs was derived above.
        let live_center_bf = if pin_frame { Some(center_bf.clone()) } else { None };
        let (center_bf, center, span, magnification, log2mag, eff_iter, aa_target, pin_geom) =
            if pin_frame {
                let p = self.perf.pin[vsub].as_ref().unwrap();
                (
                    p.center_bf.clone(),
                    p.center,
                    p.span,
                    p.magnification,
                    p.log2mag,
                    p.eff_iter,
                    1,
                    Some((p.resolution, p.ss, p.gpu_iter)),
                )
            } else {
                (center_bf, center, span, magnification, log2mag, eff_iter, aa_target, None)
            };
        // …and its angle (design/view-rotation.md R4b): a pin's passes resume at the angle it
        // started at while the view turns on, and the display turns the held frame to the view
        // (`uv_turn`). Before every identity below (`pos_sig`, `settings_hash`), so a turn leaves
        // the walk's signature alone.
        let view_rot = match self.perf.pin[vsub].as_ref() {
            Some(p) if pin_frame => p.rotation,
            _ => view_rot,
        };
        let rot_bits = fractadyne_core::rotation_bits(view_rot);
        // The SCREEN's palette: a palette picker's hover preview shows here, never in an export.
        let (lut, lut_smooth) = self.view_lut();
        let (cx, cy) = center;
        // Extended-range scale → shared base-2 exponent + O(1) span mantissas, so nothing
        // underflows/overflows past ~1e308× (the per-pixel δ stays O(1); the GPU re-applies
        // the exponent). `span.0`/`span.1` are FloatExp, valid at any depth.
        let delta_exp = if span.0.m == 0.0 { 0 } else { span.0.log2().floor() as i32 };
        let sm = -(delta_exp as f64);
        let span_mantissa =
            fractadyne_core::SpanMantissa::new(span.0.mul_pow2(sm).to_f64(), span.1.mul_pow2(sm).to_f64());

        // ⭐What one of this frame's steps costs in plain steps (the live half of the trap windows,
        // 2026-12-08): 1 unless it measures an orbit trap. Every pixel count the budget prices below
        // is this many times the pixels (`priced_px`); the iteration ask and the geometry are not.
        let pw = held_price(
            self.perf.price_w[(view_id as usize).min(1)],
            self.trap_price(
                self.live_render_mode(fractal, julia, magnification),
                center,
                span,
                julia,
                eff_iter,
            ),
        );
        let BudgetPlan { px, is_pert, budget, iter_cap, gpu_iter } = self.bp_frame_budget(
            center,
            magnification,
            log2mag,
            fractal,
            julia,
            eff_iter,
            interacting,
            resolution.get(),
            view_id,
        );
        // A pinned refresh renders the ASK captured at pin time: every pass of one progression
        // must target the same count (the resume contract). The inputs above are all pinned or
        // interaction-stable, so this usually re-derives the same number — forcing it turns that
        // argument into a guarantee.
        let gpu_iter = match pin_geom {
            Some((_, _, iter)) => iter,
            None => gpu_iter,
        };
        // Build the reference orbit a bit longer than the pixels need (`zoom_iter_cap` grows 256
        // iters/octave). The spare length lets one reference serve ~32 more octaves of zoom before
        // its orbit is too short — so a continuous dive doesn't rebuild the (slow, bignum) orbit
        // every single octave. Pixels still only iterate to `gpu_iter`; the tail is pure headroom.
        //
        // SETTLED builds target the full appetite (`eff_iter`), not the boost-paced `gpu_iter`.
        // At a partial-CLAMPED view the two deadlock otherwise: pixels are clamped to the short
        // orbit, so the armed counter never matches the boosted budget, every reading is discarded
        // as stale, the boost freezes, and the reference ask (boost-driven) can never grow past
        // the clamp — the 2.6e72× spar sat at a 167k clamp under a 1M appetite forever. The orbit
        // build stops at escape anyway, so the bigger target only lengthens genuinely
        // long-escaping references (bounded by the device cap and the install freeze guard).
        let ref_build_iter = if interacting { gpu_iter } else { gpu_iter.max(eff_iter) }
            .saturating_add(32 * 256)
            .min(iter_cap);
        // The MOVING frame's scale (W4, design/live-render-robustness.md §5.3): the work budget's
        // bound, the rate-aware refresh cap, the measured AIMD and the visible-frame ladder, in
        // `frame_plan`, which owns every writer of a frame's resolution and scale. `motion_scale` is
        // the scale before the ladder (a live refresh's), `res_scale` after it.
        let crate::render::frame_plan::MovingScale {
            motion_scale,
            res_scale,
        } = self.bp_moving_scale(
            priced_px(px, pw),
            gpu_iter,
            budget,
            interacting,
            pin_frame,
            view_id,
            fractal,
            julia,
            magnification,
            is_pert,
            resolution,
            pw,
        );
        // REUSE-FIRST ZOOM hold decision (used by BOTH the native-res gate here and the freeze
        // trigger below — they must agree). While interacting, hold + reproject the last good frame
        // (scaled to follow the zoom) instead of re-iterating. Once the held frame has been magnified
        // past REFRESH_OCTAVES, take ONE real (res-scaled) frame to refresh detail at the new depth —
        // otherwise a continuous zoom keeps upsampling the frozen texture into ever-larger blocks
        // until it settles. `frozen_l2 − log2mag` = octaves zoomed since the held frame was rendered;
        // a real frame resets it (updates `frozen_l2` below).
        //
        // This now applies to floatexp (mode 2, >~1e28×) as well as df32 (mode 0). It used to hold
        // floatexp THROUGHOUT — a fast dive past ~1e28× went increasingly blocky until you stopped to
        // let it settle — because a floatexp refresh could trigger a multi-second bignum reference
        // rebuild. It no longer can: the reference/BLA build is off-thread (v0.1.57 orbit REUSE cut it
        // ~20×), and the refresh frame itself is only a cheap res-scaled + TDR-bounded GPU iterate. If
        // the reference is still too short for the new depth, the `depth_lag` gate below holds/
        // reprojects instead — so a refresh never renders on a too-short reference (the old ~5 s-spin
        // hazard). Net: floatexp streams real detail every REFRESH_OCTAVES of a continuous dive.
        // Time floor on the hold: the octave gate alone starves a SLOW deep dive of real frames —
        // an ease-out tour decelerating through ~2 oct/s drops below ~4 real updates/s (0.5 oct
        // apart in ZOOM is seconds apart in TIME), which reads as visible stepping ("jerkiness
        // from ~e590", onset tracking the RATE, not the depth). Refresh whenever the held frame is
        // older than this, even if it hasn't drifted an octave yet; a fast dive still refreshes on
        // the octave gate first. Real refresh frames are res-scaled + TDR-bounded, so ~7/s is
        // affordable at any depth the live view reaches.
        // …but the time floor only applies once the view has actually ZOOMED since the held frame.
        // Zoom is measured on units-per-pixel (`zoom_drift`), NOT on `log2mag` — magnification
        // follows the window height, so a WINDOW RESIZE drifts `frozen_drift` without any zoom.
        // Before this gate the floor forced a full deep re-iterate on every resize tick (a resize
        // interacts, and a settled frame is always "old"); those slow presents let the OS
        // compositor stretch the stale frame — the "briefly squashed" resize. With zero zoom the
        // hold's reproject path serves the frame aspect-fit and cheap (the pre-floor behavior);
        // the `frozen_drift < REFRESH_OCTAVES` gate still forces a real frame on a BIG resize.
        // ⭐On THIS DEVICE's refresh clock (`local_l2`, `local_at`): a worker frame on screen
        // (`motion_worker`) does not postpone the window's own next refresh, so the two interleave.
        let upp_l2 = span.0.log2() - (resolution[0].max(1) as f64).log2();
        let vc = &self.ref_cache[view_id as usize];
        let frozen_drift = (vc.local_l2 - log2mag).abs();
        let zoom_drift = (vc.frozen_upp_l2 - upp_l2).abs();
        let frozen_fresh = vc
            .local_at
            .is_none_or(|t| t.elapsed().as_secs_f64() < REFRESH_MAX_SECS);
        // How well a frame from the second GPU on screen shows this view
        // (`motion_worker::frame_quality`); `None` when the frame on screen is this device's, or old.
        let worker_q = (vc.frozen_by_worker && vc.frozen_at.is_some_and(|t| t.elapsed().as_secs_f64() < REFRESH_MAX_SECS))
            .then(|| crate::motion_worker::frame_quality(vc.frozen_res, vc.frozen_l2, log2mag));
        // ⭐⭐LIVE REFRESH (see `live_refresh_verdict`): a moving df32 frame whose whole refresh this
        // view has MEASURED as cheap renders in one pass and is shown live — no reuse hold below,
        // and no forced chunking at `chunk_over` — exactly as a direct-mode frame is. Sized at this
        // frame's own nominal steps (moving frames run at ss 1), at the resolution the motion scale
        // will give it, fitted under the calibrated dispatch ceiling. df32 only: the shallow
        // perturbation mode, and one with a ceiling to keep (floatexp has none — `calibration`).
        let live_mode = self.live_render_mode(fractal, julia, magnification);
        // Not a frame with a trap (`pw` above 1): its moving refreshes walk in passes, sized at the
        // trap's price, rather than going out as one pass the calibration's ceiling prices plain.
        let (live_verdict, live_cap, live_probe_cap) = if interacting
            && live_mode == RenderMode::Df32Pert
            && !pin_frame
            && crate::tunables::cost().live_refresh == 1
            && pw <= 1.0
        {
            let lr = (view_id as usize).min(1);
            let [w, h] = if motion_scale < 1.0 {
                resolution.scaled(motion_scale).get()
            } else {
                resolution.get()
            };
            let px = (w as u64) * (h as u64);
            let nominal = px * gpu_iter.max(1) as u64;
            // The one bound nothing learned may raise, and the explicit-count backstop beside it,
            // exactly as `tdr_steps` applies them below. No ceiling (switched off) = no live frame.
            let cap = crate::calibration::ceiling_for(live_mode, fractal, px).map(|c| {
                if self.render_cfg.auto_iter {
                    c
                } else {
                    c.min(crate::tunables::cost().explicit_steps_ceil)
                }
            });
            match cap.filter(|&c| live_fit(nominal, c, crate::tunables::LIVE_MIN_SCALE).is_some()) {
                None => {
                    self.note_live_no(lr, LiveNo::OverCeiling, || {
                        format!("{nominal} nominal steps against the ceiling {cap:?}")
                    });
                    (LiveRefresh::No, 0, 0)
                }
                Some(cap) => {
                    let frame = self.perf.frame_idx;
                    // An unpriced probe fits a `TDR_BOOTSTRAP_MS` share of the ceiling at the
                    // probe's own size, which the calibration bounds at that many ms even
                    // all-interior — NOT the learned budget, which a mode switch resets to the opening
                    // guess (once the 4e6 floor: a 29×22 probe; `calibration::opening` now sizes that
                    // guess by this same share). Only a CONVERGED budget of this mode can lower it,
                    // on a card slower than its calibration: its share of the same target.
                    let share = crate::tunables::cost().tdr_bootstrap_ms / crate::calibration::TARGET_MS;
                    let boot_px = (cap as f64 * share / gpu_iter.max(1) as f64) as u64;
                    let boot = crate::calibration::ceiling_for(live_mode, fractal, boot_px.max(1))
                        .map_or(0, |c| (c as f64 * share) as u64);
                    let learned = (self.perf.budget_mode[lr] == live_mode.to_u32() && self.perf.fe_budget_ok[lr])
                        .then(|| (self.perf.fe_budget[lr] as f64 * share) as u64)
                        .unwrap_or(u64::MAX);
                    // ⭐…or, larger, the bound this view's own passes already dispatch at (the last
                    // dispatch's `tdr_steps` in this mode): a probe that size risks nothing the walk
                    // does not. The share alone stopped fitting on the RX 6800 XT past ~3.3k
                    // iterations at 1280×735 — below its 524k-px knee a dispatch costs its
                    // iterations over the knee's pixels, so shrinking a probe stops helping — and
                    // df32 starts at ~5k: not one live frame in a whole glide (PLUTO, 0.3.0-beta.3),
                    // and the trace printed nothing.
                    let walk = if self.perf.budget_mode[lr] == live_mode.to_u32() {
                        probe_walk_bound(self.perf.frozen_budget[lr], gpu_iter, crate::calibration::knee_px())
                    } else {
                        0
                    };
                    let probe_cap = boot.min(learned).max(walk).min(cap);
                    // No probe without GPU timestamps to price it (it could never pay off), and
                    // each one that has not priced the view doubles the wait for the next.
                    let probe_after = if self.perf.ts_supported && !self.perf.wall_fallback {
                        self.perf.live_probe_after[lr]
                    } else {
                        u64::MAX
                    };
                    let fitted = nominal.min(cap);
                    let area = fitted as f64 / nominal.max(1) as f64;
                    let ask = LiveAsk {
                        now: crate::PriceView {
                            mode: live_mode as u32,
                            nav: self.perf.nav_epoch,
                            l2: log2mag,
                            // At the size it renders: fitted under the ceiling with the steps.
                            px: (px as f64 * area) as u64,
                        },
                        steps: fitted,
                        frame,
                        probe_after,
                        probe_cap,
                        fit: area.sqrt(),
                        prefer_detail: self.prefer_detail_effective(),
                        can_split: self.ref_cache[view_id as usize].frozen_center.is_some(),
                        knee_px: crate::calibration::knee_px(),
                    };
                    let (verdict, pred, scale) = live_refresh_verdict(self.perf.refresh_price[lr], &ask);
                    // What the shrink below fits a priced frame (or a split) to: the ceiling, or
                    // under it the smoothness scale's share.
                    let cap = (fitted as f64 * scale * scale) as u64;
                    match verdict {
                        LiveRefresh::Probe | LiveRefresh::Reprobe(_) => {
                            // One refresh — its own timer (`MandelbrotParams::live_timing`) is idle
                            // after a stretch with no live frame, so it comes back priced — then
                            // a wait that doubles with each probe since the last priced frame.
                            let misses = self.perf.live_probe_misses[lr].min(5);
                            self.perf.live_probe_misses[lr] += 1;
                            self.perf.live_probe_after[lr] =
                                frame + (crate::tunables::LIVE_PROBE_WAIT_FRAMES << misses);
                        }
                        LiveRefresh::Priced | LiveRefresh::Split(_) => {
                            self.perf.live_probe_misses[lr] = 0;
                        }
                        LiveRefresh::No => {
                            let why = live_no_reason(self.perf.refresh_price[lr], &ask);
                            self.note_live_no(lr, why, || {
                                format!(
                                    "steps={} of {nominal} pred_ms={pred:.2} probe_cap={probe_cap} \
                                     probe_after={}",
                                    ask.steps,
                                    if ask.probe_after == u64::MAX { -1 } else { ask.probe_after as i64 },
                                )
                            });
                        }
                    }
                    if verdict != LiveRefresh::No {
                        self.perf.live_no[lr] = 0;
                    }
                    if crate::diag::trace_on("live") && verdict != LiveRefresh::No {
                        crate::diag::trace(
                            "live",
                            format!(
                                "live-refresh v={lr} f={frame} {verdict:?} steps={} of {nominal} \
                                 pred_ms={pred:.2} scale={scale:.3} price_mode={:?} \
                                 probe_cap={probe_cap}",
                                ask.steps,
                                self.perf.refresh_price[lr].map(|p| p.at.mode),
                            ),
                        );
                    }
                    (verdict, cap, probe_cap)
                }
            }
        } else {
            // Not asked. A pin frame keeps the reason (a walk between two frames that stayed off
            // live is not news); anything else re-arms it for the next glide.
            if !pin_frame {
                self.perf.live_no[(view_id as usize).min(1)] = 0;
            }
            (LiveRefresh::No, 0, 0)
        };
        // A SPLIT refresh's pass this frame, `[passes, this pass]`: the next set of a split pin in
        // progress (its view shadows this frame's, as any pin's does), or the first set of one this
        // verdict starts (the pin itself is created at the commit point below, like a walk's).
        let split_pin = self.perf.pin[vsub].as_ref().filter(|p| p.split > 1);
        let split_pass: Option<[u32; 2]> = match (pin_frame, split_pin) {
            (true, Some(p)) => Some([p.split, p.split_next]),
            _ => Some(live_verdict.passes()).filter(|&k| k > 1).map(|k| [k, 0]),
        };
        let split_frame = pin_frame && split_pass.is_some();
        // Live: one pass, no reuse hold, no chunking. A PRICED frame (and a SPLIT pass, of either
        // kind) is fitted under the dispatch ceiling (`live_cap`, the resolution shrink below) — a
        // measurement says what it costs there, never that it may exceed the bound; a PROBE under
        // `live_probe_cap`, a bound the calibration vouches for with no price at all — and its
        // reading prices the rest.
        let live_refresh = live_verdict.passes() > 0 || split_frame;
        // …and its pass asks for the live-refresh timer (`MandelbrotParams::live_timing`).
        self.perf.live_pass[vsub] = live_refresh;
        let res_scale = crate::render::frame_plan::refresh_scale(live_refresh && !split_frame, motion_scale, res_scale);
        // ⭐STAGE 3 (`VALUE_REFRESH` 2, `value_refresh`): a moving deep view keeps the picture on screen
        // only if it is of the values it draws. Otherwise this frame starts a new one, as a zoom's
        // refresh does, unless a limit keeps the old one (`Limits::may_start`). Not on a pin's frame,
        // nor where a live refresh draws the frame anyway.
        let value_new = value_refresh::wants_picture(
            self.perf.value_motion,
            fractal == FractalKind::Custom && is_pert && !self.render_cli.run,
            interacting && !pin_frame && !live_refresh,
            self.ref_cache[vsub].shown_values,
            values_now,
        );
        let value_go = value_new && self.perf.value_limits[vsub].may_start(self.perf.pin_inflight[vsub]);
        if value_new && !value_go {
            self.perf.value_limits[vsub].held_frame = self.perf.frame_idx;
        }
        // …and a value refresh's own frames are no reuse hold's either. A zoom's refresh is left alone
        // because its own view has drifted from the picture on screen; a value refresh's has not, and
        // the hold took its second frame and dropped it after one pass ("Froze", as `value-false-stop`
        // shows of a refresh that starts while the view moves). The self-test `value-motion` found it.
        let value_pin = pin_frame && self.perf.pin[vsub].as_ref().is_some_and(|p| p.value);
        // …at no more than the size tests give it (`VALUE_REFRESH_SIDE`).
        let res_scale = crate::render::frame_plan::value_side_scale(value_go, res_scale, panel_res, crate::tunables::cost().value_side);
        // …or a frame from the second GPU is on screen that a refresh of this device, at the
        // resolution it would render, could not show better (`motion_worker`): a walk started now
        // would only be abandoned for it.
        let worker_hold = worker_q
            .is_some_and(|q| crate::tunables::cost().worker_yield == 1 || q >= res_scale.min(1.0).log2() - 1.0e-9);
        // ⭐…and never a DIRECT frame's picture: the drift and the age above are the last deep
        // frame's, so a view coming back to one it had left kept Home's picture as its own. Its
        // first frame is a real one, as on a first visit.
        let reuse_wanted = is_pert
            && interacting
            && self.ref_cache[view_id as usize].direct_view.is_none()
            && !live_refresh
            && !value_go
            && !value_pin
            && !self.autopilot.stepping
            && ((frozen_drift < REFRESH_OCTAVES && (frozen_fresh || zoom_drift < REFRESH_MIN_DRIFT)) || worker_hold);
        // ⭐W6 (U20): the reuse-hold reprojects the LIVE texture itself — outside every content check
        // until now — so it holds only a texture that is a verified picture of the view the app
        // believes it is; otherwise the frame is a real one (fail closed). Not while a hold is up or
        // a pin renders: the display serves the snapshot then, not these pixels.
        let reuse_src_ok = self.perf.hold_active[view_id as usize]
            || pin_frame
            || reuse_source_ok(&self.perf.content[vsub], self.perf.pixels_stamp[vsub].load(std::sync::atomic::Ordering::SeqCst));
        let reuse_hold = reuse_wanted && reuse_src_ok;
        self.perf.reuse_refused[vsub] = reuse_wanted && !reuse_src_ok;
        // A reprojection/freeze frame runs NO iterate (it re-samples the frozen texture), so the
        // motion res_scale saves nothing on it — and worse, it shrinks the frame's base below the
        // frozen texture's settle-time resolution, so the color-pass aspect-fit `fit = out_res /
        // frozen_screen_dim` goes < 1 and MAGNIFIES the held frame (a spurious zoom-in) while also
        // amplifying the pan translation by 1/fit (the "drag is exaggerated / double acceleration"
        // at deep zoom). Keep native resolution on a held frame so fit ≈ 1; a mode-0 REFRESH frame
        // (reuse_hold false) re-iterates and is res-scaled like the old behavior, so it stays cheap.
        // ⚠A missing reference forces reprojection ONLY in modes that NEED one. Direct mode
        // renders referenceless, so `ref_pt.is_none()` is its PERMANENT state — with the old
        // unconditional term, a direct view that never crossed a perturbation depth (the
        // dual-view Julia panel is the standing case: Julia builds no reference) was
        // `will_reproject` forever: the view generation bumped every frame, the settle never
        // armed, and after the first settle captured a frozen texture the panel latched onto
        // reprojecting IT — zooming magnified that one stale texture into giant blocks with a
        // bilinear-smeared bullseye at the anchor, and it never re-iterated again (2026-08-13
        // dual-Julia report; reproduced deterministically by `--juliadive`: 375/375 frames
        // `reproj=true`, `iterates=false` from frame 3).
        // ⚠The caller's reprojection counts only where the frame will honor it (`bp` below builds
        // the transform under the same rule): a direct view iterates its pan frames, so it sizes
        // them as frames that iterate (`frame_plan::will_reproject`).
        let will_reproject = crate::render::frame_plan::will_reproject(
            reproject.is_some(),
            reuse_hold,
            is_pert,
            self.ref_cache[view_id as usize].ref_pt.is_some(),
        );
        let resolution = if res_scale < 1.0 && !will_reproject {
            resolution.scaled(res_scale)
        } else {
            resolution
        };
        // Hard GPU-watchdog (TDR) budget, independent of the BLA-trusting work budget. `max_ss`/`budget`
        // size the frame assuming BLA delivers its usual ~200× iteration skip — but on a boundary/
        // filament-heavy deep view (exactly where the user lingers) BLA can barely skip, so the frame's
        // true cost approaches the *no-skip* estimate `spx·ss²·gpu_iter`. At floatexp depth that frame is
        // multiple seconds without BLA and freezes the app (Windows resets the GPU after ~2s).
        //
        // This budget used to be the constant 3e11 "steps ≈ 0.85 s". That was calibrated on a view
        // where BLA skipped ~200×, so the NOMINAL count `spx·ss²·gpu_iter` overstated real work by the
        // same factor. On a deep INTERIOR minibrot BLA cannot skip — every pixel runs the full
        // iteration count — so nominal == actual and the constant was ~15× too generous: a 1e106×
        // minibrot submitted a ~5.5e10-step frame (≈2.2 s at the measured ~2.5e7 steps/ms) as ONE
        // dispatch, Windows reset the GPU, and the app died on LOAD before any measurement existed.
        //
        // So size the frame from MEASUREMENT rather than from an assumed skip factor. `Perf::fe_budget`
        // is a closed loop on wall-clock cost: each resolved probe retargets it to whatever step count
        // would have taken `TDR_BUDGET_MS`. Nothing here is calibrated to one GPU — before any
        // measurement exists the frame uses TDR_BOOTSTRAP_STEPS, tiny on any hardware, and the loop
        // climbs from there. A slower GPU just measures a longer frame and settles at a smaller budget
        // for the same wall-clock target; a faster one climbs to the ceiling and renders native res.
        //
        // The budget bounds the frame's FULL cost `spx·ss²·gpu_iter`, not just the ss=1 part: the
        // resolution shrink below fits `spx·gpu_iter` under it and `max_ss_tdr` then keeps ss² inside
        // the same envelope. Nothing may override that cap — a previous revision let a measured-AA
        // extension push ss past it, which quadrupled the frame to ~3.2 s and, while that stopped short
        // of the watchdog, it blocked the UI thread and hung the window ("Not Responding").
        let vidx = view_id as usize;
        // One-shot offscreen renders (`--render`, `--render-tour`, exports) never resolve a probe —
        // they draw a single frame — so an adaptive budget would strand them on the pessimistic seed
        // and silently shrink their internal resolution. They are not the watchdog case that motivated
        // this (they have always run at the ceiling and never tripped it), so leave them exactly as
        // they were: deep exports and the validation corpus must stay bit-for-bit reproducible.
        //
        // LIVE PLAYBACK IS NOT ONE OF THOSE. It paints the window every frame, so it resolves probes
        // like any other on-screen view and must obey the measured budget — `TDR_STEPS_CEIL` is the
        // pre-measurement constant this very comment block records as ~15× too generous. Including
        // it here also disabled tiled settle (`can_tile` requires `!offscreen`), which is precisely
        // the mechanism that renders a settled deep frame at native resolution WITHOUT one huge
        // dispatch. It survived only because scripted playback never settled: every frame took the
        // shrunk motion path. Once holds began settling (beta.35) the first full-resolution settled
        // frame went straight over the ceiling and LOST THE DEVICE — crash report 2026-08-07
        // 17:01 UTC, `wgpu device lost (Unknown)` inside `queue.submit` at 51.8 s of a live tour.
        let offscreen = self.render_cli.run;
        // A MODE SWITCH is a cost discontinuity, so the budget measured in the old mode must not
        // size a frame in the new one: a nominal step costs several times more in floatexp than in
        // df32, and the dive crosses that boundary at speed. Now that every mode measures, this is
        // reachable in both directions — the dangerous one being floatexp→df32 carrying a budget
        // earned where BLA skips most of the nominal work. Derate exactly as `install_recompute`
        // does for a reference discontinuity and let the controller re-climb; its climb is
        // overshoot-safe by design, so the cost is one or two coarser frames after the crossover.
        if !offscreen {
            // `mode` itself is selected further down; it is a pure function of these two.
            let sel = self.live_render_mode(fractal, julia, magnification);
            let m = sel.to_u32();
            // ⭐THE CALIBRATED OPENING for this frame's mode, size and iteration ask
            // (`calibration::opening_for`; 2026-11-18), stamped BEFORE the switch below so the
            // opening its log line reports is the one its first frame is sized by. `resolution`
            // is a lower bound on the dispatch's pixels, as for the ceiling below, so the knee term
            // errs low.
            self.perf.julia_plane[vidx] = julia;
            self.perf.calibrated_open[vidx] = (
                m,
                crate::calibration::opening_for(
                    sel,
                    fractal,
                    (resolution[0] as u64) * (resolution[1] as u64),
                    gpu_iter,
                )
                .unwrap_or(0),
            );
            if self.perf.budget_mode[vidx] != m {
                let prev = self.perf.budget_mode[vidx];
                self.perf.budget_mode[vidx] = m;
                self.perf.mode_switch_frame[vidx] = self.perf.frame_idx;
                // ⭐THE CROSS-MODE OPENING (`calibration::cross_opening_for`, 2026-11-18): the rate
                // this view measured in the mode it is leaving — on these pixels, at this ask, a frame
                // ago — at the calibrated ratio between the two modes. Its motion rate (the recent
                // one, slow readings adopted at once), else its pessimistic running minimum. Read by
                // `bootstrap_steps` until the new mode's budget measures anything.
                let cross = if prev == u32::MAX {
                    0
                } else {
                    let now = self.perf.meter.motion_rate_now(vidx, prev);
                    let rate = if now > 0.0 {
                        now
                    } else {
                        self.perf.meter.worst_rate_steps_per_ms(vidx, prev).unwrap_or(0.0)
                    };
                    crate::calibration::cross_opening_for(
                        crate::RenderMode::from_u32(prev),
                        sel,
                        fractal,
                        (resolution[0] as u64) * (resolution[1] as u64),
                        rate,
                    )
                    .unwrap_or(0)
                };
                self.perf.cross_open[vidx] = (m, cross);
                // The pacer's growth memory belongs to the mode being left; the new mode
                // re-opens at `MOTION_STEP_OPEN`.
                self.perf.motion_step_last[vidx.min(1)] = 0;
                self.perf.motion_work_last[vidx.min(1)] = 0;
                // So does the refresh-size measurement: a nominal step costs several times more
                // in floatexp than in df32, so the frame that priced the old mode says nothing
                // about this one. The rate model's opening guess sizes the next refresh until a
                // real frame is priced here, and the pin feedback likewise re-measures.
                // …and so do the moving scale's measured state and the visible-frame ladder's
                // rung with the pass budget it was sized against (U51), in `frame_plan`.
                self.reset_moving_scale(vidx.min(1));
                self.perf.pin_frames_last[vidx.min(1)] = 0;
                // ENTERING DIRECT MODE ends any pin and its dirty residue. Only a perturbation
                // mode's latch or a pin's own adoption can clear `chunk_dirty`, and neither exists
                // in direct mode — so a pin a jump abandoned on the way OUT of perturbation left the
                // flag set for the rest of the session, and the present gate served the stale
                // snapshot for every moving frame there, magnified until the screen was solid
                // color (2026-09-27 report, 179× direct; reproduced by `--zoomtest-then-log2`: 100%
                // of a glide held). Between the perturbation modes the latch still runs, so those
                // crossovers keep their pins and their holds unchanged.
                if sel.is_direct() {
                    if self.perf.pin[vsub].take().is_some() {
                        bl::emit(vsub, bl::Kind::PinAbandon, bl::Abandon::Other as u32, 0, 0.0);
                    }
                    self.perf.chunk_dirty[vsub] = false;
                }
                // Arm the BLA-suppression instrument (off unless FRACTADYNE_BLA_DROP_FRAMES is
                // set). See `Perf::bla_suppress`: this is the only way found to reach the
                // `bla_skip=0` post-crossover regime on demand.
                let drop_n = crate::Perf::bla_drop_frames();
                if drop_n > 0 {
                    self.perf.bla_suppress_until[vidx] = self.perf.frame_idx + drop_n as u64;
                    crate::diag::log_line(
                        "render",
                        &format!(
                            "INSTRUMENT: suppressing BLA for {drop_n} frame(s) after the \
                             {prev} → {m} switch (FRACTADYNE_BLA_DROP_FRAMES)"
                        ),
                    );
                }
                if prev != u32::MAX {
                    // RenderMode's numbering (0 df32, 1 direct, 2 floatexp) to the panel's.
                    let arith = |m: u32| match m {
                        1 => bl::Arith::Direct,
                        2 => bl::Arith::Floatexp,
                        _ => bl::Arith::Df32,
                    } as u32;
                    bl::emit(vidx, bl::Kind::ModeSwitch, arith(prev), arith(m), 0.0);
                }
                // Always logged, not trace-gated: this crossover is the suspect in the
                // `orbit_len=626` device-loss class, the class is intermittent, and a trace run
                // has already been observed to suppress it. A one-line breadcrumb per switch
                // costs nothing and is in the log when the next one happens.
                crate::diag::log_line(
                    "render",
                    &format!(
                        "arithmetic mode {} → {m} at frame {} (mag 2^{log2mag:.1})",
                        if prev == u32::MAX { "none".to_string() } else { prev.to_string() },
                        self.perf.frame_idx
                    ),
                );
                // ⭐The budget is now treated as UNMEASURED in the new mode, not as the old mode's
                // measurement scaled down. The ÷8 derate was still TRUSTING a number earned under
                // different arithmetic, and the field evidence says that trust is misplaced:
                //
                //   mode switch 0→2 at +221.551s (frame 11838, mag 2^93 = the 1e28 threshold)
                //   DEVICE LOST  at +226.164s — 4.6 s later, `since_mode_switch=10 frames`
                //
                // Ten frames in 4.6 seconds is **~460 ms per frame**: the instant it crosses into
                // floatexp the app is submitting half-second dispatches, because the derate left
                // the budget at 4.98e9 and the resolution shrink duly sized the frame to fill it.
                // Against a ~2 s driver watchdog that is barely 4× of margin, in the one regime
                // where cost is least predictable — `orbit_len=626`, so BLA skips nothing and the
                // real cost tracks the nominal count instead of being a small fraction of it. Six
                // device losses, each matched 1:1 by an `nvlddmkm` Event 153 at the same instant,
                // and none during a dozen clean runs.
                //
                // Marking it unmeasured is the same invariant the no-`TIMESTAMP_QUERY` fix rests
                // on: a budget that has measured nothing IN THIS MODE may bound the first dispatch
                // and must not do more than that. The first floatexp frames then cost ~40 ms
                // instead of ~460 ms and the controller re-climbs at ×1.5 per reading — a few
                // coarse frames during a dive, where the motion resolution is already reduced.
                //
                // ⭐In direct and df32 on a calibrated card (2026-11-18) the first dispatch is the
                // CALIBRATED OPENING (`Perf::bootstrap_steps`) — 40 ms at the card's worst measured
                // per-step cost, not the 4e8 cap — and the climb goes up to ×4 a reading while
                // readings sit far under the target (`calibrated_climb`). Both are bounded by the
                // per-adapter ceiling; floatexp has none and keeps exactly the rule above. The cap
                // had cost the maintainer's session 6.5 s at 2% of the panel after a df32 entry,
                // where a moving view refreshes (and so prices) only every 0.3–3 s.
                let cur = self.perf.fe_budget[vidx];
                if cur != 0 {
                    self.perf.fe_budget[vidx] = 0;
                    self.perf.fe_budget_ok[vidx] = false; // tiling re-arms once re-converged
                    // ⚠Log the guess ACTUALLY DERIVED for the mode being entered, not the ceiling
                    // constant. This line used to print `tdr_bootstrap_steps` unconditionally,
                    // which was merely redundant when the guess WAS that constant and became a
                    // falsehood the moment it started coming from a measured rate: the RX 6800 XT
                    // run reported "bootstrap 4.00e8" on both arms of an A/B whose whole point was
                    // that the two arms compute different guesses. A diagnostic that cannot
                    // distinguish the thing under test is worse than no diagnostic.
                    let boot = self.perf.bootstrap_steps(vidx);
                    crate::diag::log_line(
                        "render",
                        &format!(
                            "mode switch to {m}: budget {:.2e} → unmeasured (bootstrap {:.2e}, \
                             ceiling {:.2e}), re-converging",
                            cur as f64,
                            boot as f64,
                            crate::tunables::cost().tdr_bootstrap_steps as f64
                        ),
                    );
                }
                // ⭐DIAGNOSTIC INSTRUMENT `FRACTADYNE_SEED_BUDGET=N` (MILLIONS of steps; off by
                // default; W9). The 2026-09-21 budget was LEARNED high (1.515e11) somewhere cheap
                // and carried to the crash view, where every whole-frame render is under 0.7× of it
                // and under the slow mark — so, the hypothesis goes, every reading was discarded and
                // the budget could not come down through 20 slow frames. `TDR_BOOTSTRAP_STEPS` cannot
                // recreate that: it seeds only the UNMEASURED guess, which the first reading replaces
                // (measured, 2026-09-27: 1.52e11 → 4.66e9 at the first priced reading). This
                // installs a budget AS IF LEARNED, once, on the session's first frame.
                let seed = crate::Perf::seed_budget();
                if prev == u32::MAX && seed > 0 {
                    self.perf.fe_budget[vidx] = seed as u64 * 1_000_000;
                    self.perf.fe_budget_ok[vidx] = true;
                    crate::diag::log_line(
                        "instrument",
                        &format!(
                            "SEED_BUDGET={seed}: v{vidx} budget 0 → {:.3e} steps in mode {m}, as if \
                             LEARNED (converged)",
                            self.perf.fe_budget[vidx] as f64
                        ),
                    );
                }
            }
            // ⭐…and so is a change in what a STEP costs within the mode (the live half of the trap
            // windows, 2026-12-08): an orbit trap makes each step several plain steps, an outline's
            // up to a hundred and more (`trap_price_weight`). The weight prices the frame's pixels
            // (`priced_px`) and the budget stays in plain steps, but the weight is an estimate: so, as
            // at a mode switch, the budget is marked unmeasured when it jumps (`price_w_jumped`), and
            // the first frames at the new weight are the opening's size until their own readings
            // price them.
            let pw_was = std::mem::replace(&mut self.perf.price_w[vidx], pw);
            if price_w_jumped(pw_was, pw) {
                self.perf.meter.forget_smoothness(vidx, m);
                self.perf.motion_step_last[vidx.min(1)] = 0;
                self.perf.motion_work_last[vidx.min(1)] = 0;
                self.reset_moving_scale(vidx.min(1));
                self.perf.pin_frames_last[vidx.min(1)] = 0;
                let cur = self.perf.fe_budget[vidx];
                if cur != 0 {
                    self.perf.fe_budget[vidx] = 0;
                    self.perf.fe_budget_ok[vidx] = false;
                }
                crate::diag::log_line(
                    "render",
                    &format!(
                        "v{vidx}: a step now costs {pw:.2} plain steps (was {pw_was:.2}): budget {:.2e} → \
                         unmeasured (bootstrap {:.2e}), re-converging",
                        cur as f64,
                        self.perf.bootstrap_steps(vidx) as f64
                    ),
                );
            }
        }
        // ⭐What this frame is SIZED by, kept for the reprojection decision below
        // (`frame_plan::hold_unreferenced`): a frame planned as a reprojection only because its
        // perturbation view has no reference yet is sized from the FROZEN budget, and its reference
        // can install later in this same frame (the off-thread build lands at the install below).
        let (planned_frozen, planned_had_ref) =
            (self.perf.frozen_budget[vidx], self.ref_cache[vidx].ref_pt.is_some());
        // …and the reference the walk is planned against (`frame_plan::hold_stale_walk`).
        let planned_orbit = self.ref_cache[vidx].orbit_id;
        // A reproject frame re-samples the frozen texture, so it must land on the SAME resolution as
        // the frame that produced it; recomputing from a moving budget would drift `fit` off 1.
        let tdr_steps = if offscreen {
            crate::tunables::cost().tdr_steps_ceil
        } else if will_reproject && self.perf.frozen_budget[vidx] != 0 {
            self.perf.frozen_budget[vidx]
        } else {
            // Zero until the first probe resolves; the loop in `update` maintains it thereafter.
            let learned = budget_base(self.perf.fe_budget[vidx], self.perf.bootstrap_steps(vidx));
            // ⭐THE FIXED CEILING (`calibration`, design/live-render-robustness.md §5.1): the one
            // term here nothing learned can raise. Every other bound in this chain is derived from
            // readings, and a reading can be stale (a budget learned at 1.515e11 carried to a view
            // where it cost 1–2 s a frame hung the RX 6800 XT, 2026-09-27) or wrong (that card's
            // readings match the PREVIOUS dispatch better than their own). The ceiling is sized
            // from the adapter's worst MEASURED per-step cost for this mode and formula, so a
            // ceiling-sized dispatch takes ~400 ms there. `resolution` is a LOWER bound on the
            // dispatch's pixels (ss ≥ 1), so its knee term errs on the safe side.
            let ceiling = crate::calibration::ceiling_for(
                self.live_render_mode(fractal, julia, magnification),
                fractal,
                (resolution[0] as u64) * (resolution[1] as u64),
            );
            let capped = crate::calibration::capped(learned, ceiling);
            let bound = capped < learned;
            if bound != self.perf.ceiling_bound[vidx] {
                self.perf.ceiling_bound[vidx] = bound;
                crate::diag::log_line(
                    "render",
                    &if bound {
                        format!(
                            "dispatch ceiling BINDS on v{vidx}: learned {:.3e} → {:.3e} nominal steps \
                             ({}, {}x{} px)",
                            learned as f64,
                            capped as f64,
                            fractal.name(),
                            resolution[0],
                            resolution[1]
                        )
                    } else {
                        format!("dispatch ceiling released on v{vidx}: budget {:.3e}", learned as f64)
                    },
                );
            }
            capped
        };
        // EXPLICIT-count dispatch bound. Three device losses this release cycle share one shape:
        // with auto-iter OFF and a huge explicit count, the ratio controller converges dispatches
        // toward its 900 ms target, and ~0.9–1.3 s of unpreemptible fragment work per submission
        // intermittently loses the device on this hardware class (`nvlddmkm` Event 153) — as a
        // shrunk single frame (crash-1786499093, Direct), as a rebase-grind frame
        // (crash-1786506241, mode 0), and as budget-sized settle TILES at a deep floatexp view
        // (crash-1786538140, mode 2, ~1.5e11-nominal ≈ 900 ms per tile, one per frame). The
        // explicit regime therefore converges on TDR_EXPLICIT_BUDGET_MS (400 ms real, >2× under
        // the lethal band) inside `budget_step` — every step of growth above the bootstrap is
        // paced by a real measurement at ×1.5 — and this bound is only its worst-case backstop:
        // EXPLICIT_STEPS_CEIL nominal is ~180–600 ms real even with ZERO skip, so a stale budget
        // carried across the auto→explicit toggle (measured toward 900 ms, up to 3e11) can never
        // size a lethal dispatch here. Applied to tiles and chunks alike; it is what sizes the
        // chunked paths' per-frame iteration ranges too. Auto-iter views (sane counts, the normal
        // case) are untouched, so nothing here changes ordinary perf.
        //
        // ⚠This was a flat min(EXPLICIT_DISPATCH_CAP): safe, but priced every dispatch at its
        // zero-skip worst case — a scripted deep dive (2026-08-12 field report) ran 54 ms
        // dispatches it could have quadrupled, rendering 26-px blocks at a 5111×2158 window while
        // the budget froze above the cap discarding every undersized reading ("(settling)"
        // forever). Measured real cost is the currency; nominal is only the worst-case backstop.
        let tdr_steps = if !offscreen && !self.render_cfg.auto_iter {
            tdr_steps.min(crate::tunables::cost().explicit_steps_ceil)
        } else {
            tdr_steps
        };
        // *PRICE-SERIALIZED MOTION — the live path's port of the settled walk's discipline
        // (design/mode2-chunking.md sections 12-13). Readings lag their dispatches by 2-3 frames,
        // so a motion sweep can stack full-budget dispatches faster than their prices return; and
        // the budget is NOMINAL, so one converged in a skip-rich or escape-fast regime prices
        // fantasy in the next even when every reading is honest — the nominal-to-real ratio moves
        // ~5x across a home sweep (the fourth recorded instance of the nominal-vs-real fallacy).
        // Radeon autodive, 2026-08-20 (crash-1787263152-0): the home turn stacked FIVE unpriced
        // 6e10 dispatches, the cliff made each 1.0-1.25 s real, and the emergency retreat's first
        // reading landed behind three more of them. While MOTION_UNPRICED_MAX full-size dispatches
        // are unpriced, a motion frame dispatches at the rate-derived bootstrap instead: the queue
        // drains, prices land, the retreat can act, and no single packet approaches the watchdog.
        // Settled paths need none of this: the chunked walk serializes itself, and tiles arm only
        // on a converged budget.
        let motion_jammed = motion_jammed(
            self.perf.full_inflight[vidx],
            crate::tunables::cost().motion_unpriced_max,
            interacting,
            offscreen,
            will_reproject,
        );
        let tdr_steps = if motion_jammed {
            let clamped = tdr_steps.min(self.perf.bootstrap_steps(vidx));
            crate::diag::trace(
                "gpu",
                format!(
                    "motion jam: {} unpriced full-size dispatches — frame clamped {tdr_steps:.3e} -> {clamped:.3e}",
                    self.perf.full_inflight[vidx]
                ),
            );
            clamped
        } else {
            tdr_steps
        };
        // ⭐B4's ADMISSION (design/live-render-robustness.md §5.1; `ADMISSION`): the most one dispatch
        // of this frame may carry — the size just arrived at, bounded by the wall-clock cap (set
        // only after a slow frame) and, while no reading has fed the learned budget for
        // `CONFIDENT_FRAMES`, by the opening guess. `tdr_steps` stays the PLAN (ss, the tile
        // allowance); `adm` bounds what goes out: the chunk decision and every chunk pass, the
        // settle tiles, the un-tiled frame's shrink and the live refreshes. Recorded every frame and
        // logged when its binding term changes; with `ADMISSION=0` it is only recorded.
        let adm = if !offscreen && !will_reproject {
            let confident = budget_confident(
                self.perf.first_unfed_dispatch[vidx],
                self.perf.fe_dispatch_frame[vidx],
                self.perf.fed_frame[vidx],
                self.perf.frame_idx,
            );
            let (admitted, bound) =
                admit(tdr_steps, self.perf.wall_cap[vidx], self.perf.bootstrap_steps(vidx), confident);
            let prev = self.perf.admission[vidx].1;
            self.perf.admission[vidx] = (admitted, bound, confident);
            let on = crate::tunables::cost().admission == 1;
            if bound != prev {
                if let Some(held) = self.perf.admission_line[vidx].admit(crate::diag::elapsed_ms(), 2_000) {
                    crate::diag::log_line(
                        "render",
                        &format!(
                            "admission{} v{vidx}: bound by {} — size {:.3e}, admitted {:.3e}, \
                             wall cap {:.3e}{}",
                            if on { "" } else { " (recorded only)" },
                            bound.name(),
                            tdr_steps as f64,
                            admitted as f64,
                            self.perf.wall_cap[vidx] as f64,
                            if held > 0 { format!(" (+{held} changes held back)") } else { String::new() },
                        ),
                    );
                }
            }
            let adm = if on { admitted } else { tdr_steps };
            // A reproject frame re-samples this frame's texture and must land on its resolution,
            // which the admission sized (the shrink below); a tiled frame overrides it with MAX.
            self.perf.frozen_budget[vidx] = adm;
            adm
        } else {
            tdr_steps
        };
        // TILED SETTLE. A single dispatch caps a settled deep frame at whatever resolution fits the
        // watchdog budget — at a worst-case interior view that is a fraction of the panel, displayed
        // upscaled and permanently blocky. So once the view is SETTLED, spend up to TDR_MAX_TILES
        // budget-sized dispatches instead: keep (near-)native resolution and render it as a grid of
        // scissored tiles, one per frame, composing into exactly the frame one big dispatch would
        // have produced. Motion is untouched — it keeps the cheap shrunk single-dispatch frames.
        //
        // Any motion invalidates the grid via a view GENERATION (the f64 center cannot key a view at
        // depth — see `TileGrid::key`), and a grid only STARTS after one coarse full frame has
        // rendered under the same key (the ARMED step): that frame is what guarantees the texture the
        // tiles compose over shows this view's content everywhere, and it is also what the seeded
        // resize upscales. Requires a CONVERGED budget (`fe_budget_ok`): grids sized off a
        // still-climbing budget restart at every measurement, and bootstrap-sized tiles would mean
        // hundreds of dispatches.
        if interacting || will_reproject || self.autopilot.active {
            self.perf.view_gen[vidx] = self.perf.frame_idx;
        }
        if interacting {
            self.perf.interact_frame[vidx] = self.perf.frame_idx;
        }
        // NOT gated on `is_fe`. The GPU watchdog does not care which arithmetic mode a dispatch
        // uses, and a df32 frame is just as capable of exceeding it — 2026-08-07 22:17 UTC, a
        // MODE-0 view at 4631×2060 ss=1 × 12,000 iterations submitted 1.145e11 nominal steps in one
        // dispatch against a 4.000e8 budget (286× over) and lost the device. Tiling, the resolution
        // shrink below, and the cost measurement that feeds both were all floatexp-only, so on the
        // df32 path there was nothing between the frame and the watchdog. (Precedent: `max_ss_tdr`
        // was floatexp-only for the same reason and was generalized in beta.36 after the same class
        // of crash; only the ss half got fixed then.)
        //
        // ⭐INVARIANT: an UNMEASURED budget may bound the first dispatch, but it must never bind
        // resolution or quality downward. `&& self.perf.fe_budget[vidx] != 0` violated it — a view
        // that never measures (no `TIMESTAMP_QUERY`, or any of the several bugs that have starved
        // this sink) was denied the one mechanism that reaches native resolution without a big
        // dispatch, so the bootstrap constant became a permanent resolution cap instead of a safe
        // opening move. Tiling is exactly the right answer to "we cannot afford one big dispatch":
        // every tile is independently budget-sized, so allowing it on the bootstrap budget is safe
        // by construction — it just means more, smaller dispatches.
        //
        // ⭐ITERATION BUDGET BEFORE RESOLUTION. Tiled settle and the adaptive iteration boost
        // compete for the same settled frames, and until now nothing arbitrated: the boost adapts
        // on the capped-pixel fraction, which the GPU reports only for a FULL-FRAME iterate, so a
        // tiling view feeds it one coarse arm frame per grid instead of a reading per frame. The
        // competition was masked by a bug — timings mispaired with the wrong tile's step count were
        // discarded, the budget never converged, and `fe_budget_ok` gated tiling off — so fixing
        // the pairing is what surfaced it: on `--livetest` the boost fell to ×1.60 from ×6.40/×16/
        // ×64 and the 1e61 hold went from 42.1% black to 100%.
        //
        // Order them explicitly, because the two are not equally important: too few iterations is a
        // BLACK frame, too few pixels is a SOFT one. So hold the grid off while the boost is still
        // climbing and let it have every settled frame; once it has plateaued, exhausted itself, or
        // reached its ceiling, tiling takes over and sharpens. Bounded either way — the probe is
        // ×1.6 per step up to `ITER_BOOST_MAX`, so "still climbing" resolves within a few dozen
        // frames — and it does not apply when the count is the user's, since then there is no
        // probe running to starve.
        let can_tile = self.allow_tiled_settle && !offscreen && !interacting && !will_reproject;
        // Whether this frame could be spread over a chunked walk at all (the same three tests as
        // `chunk_over` below). A frame that cannot — orbit statistics accumulated as the orbit runs
        // (stripe, triangle inequality, orbit trap; not decomposition's final angle, which the
        // resolve writes), a formula without resumable passes, a device without the state targets —
        // reaches native resolution ONLY through tiles; see the arm below.
        let band = self.live_render_mode(fractal, julia, magnification);
        let walk_possible = actuators::can_chunk(self.perf.actuators.as_ref(), band)
            && self.resumable(fractal)
            && self.walk_carries_stats(fractal, julia, band)
            && !self.coloring.period_iterates_whole(band);
        // Everything the ITERATE's output depends on that isn't covered by orbit_id / gen /
        // resolution, folded to one hash. The GPU re-renders whenever ITS IterKey changes
        // (color method, stripe frequency, trap type, SA/BLA toggles, Julia c, …) — but under a
        // pinned grid that re-render is SCISSORED to the current tile, so any such change the
        // app-side key misses would update one tile rect and leave the rest of the texture holding
        // data computed for the OLD settings, cached indefinitely (e.g. switching Smooth→Stripe
        // would show stripe coloring reading stale zero aux everywhere but one corner). Any field
        // added to the GPU IterKey that changes the iterate's OUTPUT must be reflected here.
        let settings_hash = {
            use std::hash::{Hash, Hasher};
            let mut h = std::hash::DefaultHasher::new();
            // ⚠FORMULA AND JULIA WERE MISSING, and both are `IterKey` fields that change the
            // iterate's output — exactly what the paragraph above says must be reflected here. A
            // formula switch is not an "interaction", so it does not bump `view_gen` either, and
            // on a shallow view there is no reference so `orbit_id` does not move: nothing in the
            // key changed, and a completed grid could keep holding a texture computed for the
            // PREVIOUS formula. (Found while investigating a field report of exactly that shape;
            // it did NOT reproduce in the harness, so this is the rule being restored, not a
            // confirmed fix for that report.)
            fractal.formula_id().hash(&mut h);
            // Every custom formula is id 1000: its picture key, its values included, tells them apart.
            self.custom_key_for(fractal).hash(&mut h);
            julia.hash(&mut h);
            // What the iteration accumulates, and only the parameters of what it accumulates: the
            // GPU `IterKey`'s rule (B2), so Smooth to Distance keeps a completed grid as it keeps
            // the GPU's texture.
            iter_coloring_hash(
                self.coloring.orbit_stats(band),
                self.bla_lane_freq() as f32,
                self.coloring.lane_tail(self.coloring.color_method).0,
                self.coloring.lane_tail(self.coloring.color_method).1,
                self.coloring.trap(),
                &mut h,
            );
            self.render_cfg.series_approx.hash(&mut h);
            self.render_cfg.use_bla.hash(&mut h);
            eff_iter.hash(&mut h);
            if julia {
                self.julia_c.0.to_bits().hash(&mut h);
                self.julia_c.1.to_bits().hash(&mut h);
            }
            // The rotation, an `IterKey` field (design/view-rotation.md); unturned, nothing.
            if rot_bits != 0 {
                rot_bits.hash(&mut h);
            }
            // The basins' cycle (coloring plan D4), an `IterKey` field too, or the parameter plane's
            // (D4 point 4, whose rows differ from "no cycle"); none, nothing.
            if let Some(b) = self.basin_for(julia) {
                (
                    b.point[0].to_bits(),
                    b.point[1].to_bits(),
                    b.period,
                    b.log2_multiplier.to_bits(),
                    b.plane,
                )
                    .hash(&mut h);
            }
            // The period's walk after a repeat (coloring plan D3), an `IterKey` field too.
            if self
                .interior_shading_for(self.coloring.color_method)
                .walks()
            {
                "period-walk".hash(&mut h);
            }
            // The masses (design/masses.md), an `IterKey` field too; none, nothing.
            if let Some(m) = self.masses_now() {
                m.key().hash(&mut h);
            }
            h.finish()
        };
        // `resolution` here is still the raw panel size: the motion res_scale doesn't apply to
        // settled frames, and the budget shrink / geometry pin happen below.
        let view_key = (
            self.ref_cache[vidx].orbit_id,
            gpu_iter,
            self.perf.view_gen[vidx],
            resolution.get(),
            settings_hash,
        );
        let tiling = can_tile
            && match &self.perf.tile_state[vidx] {
                Some(g) if g.key == view_key => true,
                // Arm regardless of whether the budget has CONVERGED. Waiting for convergence
                // deadlocks the climb: a frame too costly for one dispatch is shrunk, at a high
                // explicit iteration count all the way to the shrink's own 16×16 floor, and once
                // there the resolution stops changing — so the iterate key stops changing, no pass
                // is dispatched, no timing comes back, and the budget that needed those timings to
                // grow is frozen at the value that caused the collapse. Measured at an explicit
                // 10,000,000 iterations: two readings, then silence, 16×16 forever.
                //
                // The original concern — "a grid sized off a still-climbing budget restarts at
                // every measurement" — is handled where it belongs, by the geometry PIN below: a
                // running grid never reshapes, and only a COMPLETED one steps aside for a
                // materially better ss or resolution. So a climbing budget now produces a sequence
                // of progressively sharper completed grids, which is what progressive settle is
                // supposed to look like, and every tile it draws is another measurement.
                //
                // ⚠The relaxation is confined to the two cases that need it. Arming
                // unconditionally regressed the AUTO path badly: tiled settle and the adaptive
                // iteration boost compete for the same settled frames, because the boost adapts on
                // a capped-pixel fraction the GPU reports only for a FULL-FRAME iterate. Tile
                // every settled frame and the boost sees one coarse arm frame per grid instead of
                // a reading per frame. Measured on `--livetest` over the grand tour: the boost fell
                // to ×1.60 everywhere (from ×6.40/×16/×64) and the 1e61 hold went from 42.1% black
                // to 100%. So an auto-budgeted view keeps waiting for convergence exactly as it
                // shipped; only a never-measurable budget and a user-typed iteration count take
                // the new path.
                // An EXPLICIT count arms whenever the view is settled, converged or not. The
                // explicit regime now CONVERGES (`budget_step` targets 400 ms real, and a
                // ceiling-pinned budget reads as `ok`), so the plain `fe_budget_ok` arm above
                // fires on its own once the climb finishes — but the gap before it does is not
                // free, because a frame with NO grid armed also has nothing composing, so the
                // present gate drops and the budget-shrunk frame is what the user SEES. Measured
                // on the field repro: a reference install derates the budget ÷8, the grid's key
                // goes stale, the re-arm was refused, and a native 1920×1102 view displayed a
                // 53×30 frame upscaled for 2.2 seconds until the budget re-climbed. Arming instead
                // costs the same coarse frame — it is the ARM frame either way — but keeps the
                // last complete image on screen while the grid re-forms underneath it. The
                // allowance stays at `TDR_MAX_TILES` throughout the climb, so a still-cheap budget
                // buys a short grid, not hundreds of frames. (Auto-iter views keep waiting for
                // convergence: there the settle competes with the adaptive iteration boost, which
                // reads a capped-pixel fraction the GPU reports only for a FULL-FRAME iterate —
                // arming unconditionally dropped the boost to ×1.60 and took the 1e61 hold from
                // 42.1% black to 100%. An explicit count runs no probe, so there is nothing to
                // starve.)
                // ⛔⭐⭐…and a frame that CANNOT WALK arms whenever settled, auto or not. For it the
                // tiles are the only way to native resolution, so waiting for convergence is the
                // deadlock above again: a user's Multibrot 7 orbit-trap view (2026-11-06, auto
                // iterations, 51,045) had its budget cut to the bootstrap by the wall-clock
                // dead-man while it was still climbing (the window's frames took ~1 s at the wall),
                // shrank to 16×16, counted itself complete there, and sat at 16×16 with nothing
                // dispatched — not converged, never armed — until the user gave up. Reproduced with
                // a GPU hog and `FRACTADYNE_DEAD_MAN_AT=2`: the panel settled at a budget-shrunk
                // resolution (10,460 colors against 318,995 resolved). Arming feeds the climb as the
                // explicit case does — every tile is a measurement. The adaptive boost's starvation
                // (the reason above for auto views to wait) is what such a view already lives with
                // once its budget converges; it is no reason to leave it pixelated meanwhile.
                _ if settle_grid_arms(
                    self.perf.fe_budget_ok[vidx],
                    self.perf.fe_budget[vidx],
                    self.render_cfg.auto_iter,
                    walk_possible,
                ) =>
                {
                    // ARM: this frame renders the coarse single-dispatch full frame; the grid may
                    // start next frame, seeded from it. Once armed/running, an `ok` flap must NOT
                    // tear the grid down — that threw away completed near-native frames whenever a
                    // stray measurement nudged the budget.
                    self.perf.tile_state[vidx] =
                        Some(TileGrid { key: view_key, geo: None, next: 0, row: 0, last: [0; 4] });
                    false
                }
                _ => false,
            };
        if !can_tile && !will_reproject {
            // Leaving settle: drop the grid so the next settle re-arms from a fresh coarse frame.
            // (Held/reproject frames keep it — they don't change what the texture shows.)
            self.perf.tile_state[vidx] = None;
            self.perf.tile_pending[vidx] = false;
        }
        // A tiled frame may spend several dispatch budgets in total; everything else gets one.
        // `resolution` here is the frame the settle has to cover: the raw panel for a settled GUI
        // view (`res_scale` is 1.0 there), the motion-scaled size during a tour. Either way it is
        // what the shrink below is about to be measured against, and NOT yet shrunk itself.
        let max_tiles = self.settle_max_tiles(
            vidx,
            priced_px((resolution[0] as u64) * (resolution[1] as u64), pw),
            gpu_iter,
            tdr_steps,
        );
        let tdr_allowed = if tiling {
            tdr_steps.saturating_mul(max_tiles)
        } else {
            tdr_steps
        };
        // ⭐The PRICED pixel count (`priced_px`; the pixels themselves for a frame without a trap):
        // from here on every use of `spx` prices a dispatch. What sizes memory reads the resolution.
        let spx = priced_px((resolution[0] as u64) * (resolution[1] as u64), pw);
        // Iteration-range tiling eligibility: a frame whose cost exceeds the budget even at ss=1
        // and whose mode cannot skip — DIRECT (no reference at all) or DF32-PERTURBATION (no BLA
        // in mode 0; every pixel walks the orbit step by step) — cannot be bounded by any spatial
        // split: its cost axis is per-pixel iteration DEPTH, and both the resolution shrink below
        // (floors 16×16) and the settle tiles (side floors 16) leave `16·16·iter` unbounded. That
        // was the zoom-out-from-deep crash (Direct, crash-1786499093) and the 197k× spar's capped
        // pixelation (mode 0, 99-sample reference at an explicit 4M). Such frames render through
        // the resumable CHUNKED path instead (the block after the tile decision): full resolution,
        // one bounded pass over an iteration RANGE per frame — so skip the shrink (it would defeat
        // the full-res payoff) and the settle tiling (wrong axis). Gated to the chunk shaders'
        // scope: the holomorphic formulas (`resumable_passes`), aux coloring off (a chunk pass carries no orbit
        // statistics), and the perturbation modes additionally glitch-free (live never runs glitch
        // detection).
        //
        // ⭐**MODE 2 (floatexp) IS INCLUDED SINCE beta.106, and it is why this gate now reads the
        // way it does.** The 2026-08-18 field device loss (RTX 3080, crash-1787014795-0) was a
        // home-from-deep sweep at mode 2: a 250,000-iteration ask against a 119,563-long reference
        // went out as ONE dispatch whose cost is dependent-CHAIN dominated, and this controller's
        // only actuator is RESOLUTION. The emergency retreat cut steps 2.5× (417×571 → 264×361) and
        // the frame time went 1004 → 1003 ms. Removing pixels cannot bound a chain, so the
        // iteration axis had to become splittable. Mode 2 needs FOUR state targets rather than
        // three (`ChunkCap::mode2`), because floatexp state is 13 floats against 12 — see
        // `fs_iterate_chunk_fe` and design/mode2-chunking.md.
        //
        // ⚠With mode 2 the iteration axis and the COST axis come apart: a BLA skip advances `iter`
        // by 2^l for one iteration's work, so the `step` below (derived from `tdr_allowed / px`) is
        // conservative rather than exact. The error is in the safe direction — a pixel that skips
        // past the requested `end` idles in later passes until the cursor catches up, costing some
        // wasted passes, never an over-budget dispatch.
        let chunk_mode = self.live_render_mode(fractal, julia, magnification);
        let chunk_over = actuators::can_chunk(self.perf.actuators.as_ref(), chunk_mode)
            && self.resumable(fractal)
            && self.walk_carries_stats(fractal, julia, chunk_mode)
            && !self.coloring.period_iterates_whole(chunk_mode)
            && !offscreen
            // ⚠ONE budget — `tdr_steps`, NOT the multi-tile allowance. This gate used the
            // allowance, which handed the settled compose to TILES whenever the converged
            // allowance covered the whole need — and a TILE prices itself nominally while its
            // real cost is its FULL iteration chain: at a wrap-storm ask every 122×122 tile ran
            // all 4,000,000 iterations through the storm, ~1 s each, one per frame, back to back
            // (crash-1787183518/-587 and the serialized repro's session-1 death: the fatal
            // manifests all say tile=true, and the ok=true flip to max_tiles=121 is in the
            // trace). The eligibility comment above has said it from the start: this cost axis
            // is per-pixel iteration DEPTH, and no spatial split bounds it. So the ITERATION
            // axis wins wherever the chunk path can serve; tiles remain for what it cannot
            // (aux coloring, formulas > 3, missing device capability).
            //
            // ⭐A MOVING frame is chunked whenever it exceeds ONE SMOOTHNESS PASS, not only when it
            // exceeds the TDR budget (design/live-zoom-smoothing.md P-A). The budget is the
            // 400 ms safety bound; a refresh that fits under it (measured 350–395 ms at the
            // floatexp entry after a jump, 1e28.4, both rates) went out as ONE dispatch and never
            // met the pacer, which only sizes chunk passes. Settled frames keep the TDR criterion
            // (their compose has tiles and the serialized walk).
            // A pin OWNS its progression: its eligibility was decided when it started, and a
            // rate estimate that later says "this would fit in one pass" (a fast-escape sliver
            // read as ~0.2 ms) must not hand a 90 %-complete pin off as un-chunked. (A SPLIT pin's
            // passes are single passes by construction — `split_frame` — and never chunk.)
            && ((pin_frame && !split_frame)
                // …and EVERY moving refresh past the opening step is chunked, whatever the
                // nominal rate says: an over-estimated rate (a deduped 0.2 ms reading, or a
                // pass memory earned in a cheap band) turned refreshes into single 350 ms
                // dispatches that bypassed the band license entirely. A pinned walk pays the
                // license's floor in each band; a single dispatch of ≤ 512 iterations is the
                // only refresh cheap enough to skip it.
                // …unless the WHOLE refresh has been measured cheap, or is the single pass that
                // measures it (`live_refresh`): that price is the full frame's own timestamp, not
                // a nominal rate. Neither is chunked for the budget: both meet their bound through
                // the resolution shrink below — a priced frame the dispatch ceiling (`live_cap`), a
                // probe `live_probe_cap`.
                || (interacting && !live_refresh && gpu_iter > crate::tunables::MOTION_STEP_OPEN)
                // …and so is a still view whose walk had to start again (`Perf::walk_again`).
                || (!interacting && self.perf.walk_again[vidx] == Some(view_key))
                || (!live_refresh
                    && spx.saturating_mul(gpu_iter.max(1) as u64)
                        > if interacting && !live_refresh {
                            adm.min(motion_pass_steps(
                                self.perf.motion_rate_now(vidx),
                                crate::tunables::MOTION_PASS_MS,
                                adm,
                                crate::tunables::cost().tdr_bootstrap_steps,
                            ))
                        } else {
                            adm
                        }));
        // A pin outliving `chunk_over` (the budget grew past the ask mid-progression) hands off:
        // this frame still renders the PINNED view — un-chunked and COMPLETE, affordable by the
        // gate's own arithmetic — and the ordinary latch below re-synchronizes the frozen
        // bookkeeping with the texture, clearing the dirty residue. Next frame is live again.
        if pin_frame && !chunk_over && !split_frame {
            // The pinned view renders complete in this one pass: the walk's picture lands now.
            if self.perf.pin[vsub].take().is_some() {
                bl::emit(vsub, bl::Kind::PinAdopt, 0, 0, 0.0);
            }
            if crate::diag::trace_on("tile") {
                crate::diag::trace(
                    "tile",
                    format!(
                        "pin-abandon v={vsub} f={} reason=Unchunked cur={}",
                        self.perf.frame_idx, self.perf.chunk_cursor[vsub]
                    ),
                );
            }
        }
        // First line of defense is lowering ss (`max_ss_tdr` below), but that floors at 1. If even ss=1
        // would blow the budget — `spx·gpu_iter` alone > the budget, i.e. a large floatexp panel at
        // a high fixed iteration count — the ss cap can't help, so shrink the render RESOLUTION too.
        // Applied to reproject frames AS WELL: the frozen texture they re-sample was rendered by a
        // settled frame that took this same shrink, so a reproject frame must take it too for the color
        // pass aspect-fit `fit = out_res / frozen_screen_dim` to stay 1. This used to hold because the
        // shrink was deterministic (same panel, same iter count, constant budget); now that the budget
        // adapts, the reproject frame reuses the producing frame's stored `frozen_budget` to land on the
        // identical resolution. Skipping the shrink here (as v0.1.46 briefly did) leaves the reproject
        // frame at native res over a shrunk frozen texture → fit > 1 → the held image displays SHRUNK
        // (average-color borders) and the pan translation runs slow by the same factor — the inverse of
        // the v0.1.44 magnify. (The MOTION res_scale above stays gated on `!will_reproject`: unlike this
        // shrink it differs between moving and settled frames, which is what caused the v0.1.44 bug.)
        let (resolution, spx) = {
            let iter_cost = spx.saturating_mul(gpu_iter.max(1) as u64);
            // Every mode, not just floatexp — see `can_tile`. `tdr_allowed` is now measured on all
            // of them, so this is the same bound applied to the same kind of frame.
            // A priced live frame fits the dispatch CEILING instead of the learned budget: its own
            // measurement prices it past what the budget has learned so far, but never past the
            // bound nothing learned may raise (`live_fit` already declined any deep shrink). A
            // probe fits its own bound (`live_probe_cap`, never above the ceiling).
            // The admission bounds each of them; a tiled frame's allowance is spent as tiles, each
            // of which is admitted on its own.
            let cap = match live_verdict {
                LiveRefresh::Priced | LiveRefresh::Split(_) | LiveRefresh::Reprobe(_) => live_cap.min(adm),
                LiveRefresh::Probe => live_probe_cap.min(adm),
                LiveRefresh::No if tiling => tdr_allowed,
                LiveRefresh::No => tdr_allowed.min(adm),
            };
            if iter_cost > cap && !chunk_over {
                let f = (cap as f64 / iter_cost as f64).sqrt();
                let r = resolution.scaled(f);
                (r, priced_px(r.px(), pw))
            } else {
                (resolution, spx)
            }
        };
        let max_ss = ((budget / spx.saturating_mul(gpu_iter.max(1) as u64).max(1)) as f64)
            .sqrt()
            .max(1.0) as u32;
        // The GPU watchdog does not care which arithmetic mode a dispatch uses. This cap was
        // generalized to every mode in beta.36 (a settle ramp reaching ss=8 at a shallow view is
        // over a trillion nominal steps), but the non-floatexp branch had to fall back on the
        // absolute `TDR_STEPS_CEIL` because no budget was MEASURED there. It is now, so every mode
        // uses its own measured envelope — which matters because the ceiling is ~15× too generous
        // and, being an ss cap, this floors at ss=1 and could never bound the ss=1 frame that lost
        // the device anyway. The resolution shrink above is what bounds that case.
        let max_ss_tdr = ((tdr_allowed / spx.saturating_mul(gpu_iter.max(1) as u64).max(1)) as f64)
            .sqrt()
            .max(1.0) as u32;
        // `max_ss_tdr` used to be extendable past its own value by a measured-AA allowance, on the
        // grounds that it assumed BLA skips NOTHING and so over-throttled views where BLA is effective.
        // That reasoning is now folded into `tdr_steps` itself, which is DERIVED from measurement — a
        // BLA-effective view simply measures a high rate and gets a big budget. Letting AA override the
        // cap on top of that double-counts, and it is exactly what hung the app: ss=2 quadrupled a
        // budget-sized frame to ~3.2 s, which stopped short of the watchdog but blocked the UI thread.
        // The cap is therefore hard — the frame's full `spx·ss²·gpu_iter` stays inside the budget.
        let vs = view_id as usize;
        if interacting {
            self.perf.aa_measured[vs] = None;
            self.perf.aa_probe[vs] = None;
        }
        // …and what the card's memory holds (`live_ss_cap`): the G-buffer is `spx·ss²` texels of
        // 32 bytes, which nothing else bounds short of the largest texture side.
        let max_ss_mem = live_ss_cap(
            self.sysinfo.vram_mb,
            resolution.px(),
            if self.dual { 2 } else { 1 },
        );
        if aa_target > max_ss_mem && self.perf.mem_ss_cap[vs] != max_ss_mem {
            self.perf.mem_ss_cap[vs] = max_ss_mem;
            crate::diag::log_line(
                "render",
                &format!(
                    "view {vs}: supersampling held to {max_ss_mem}x (asked {aa_target}x) so the live view's \
                     G-buffer ({}x{} px) stays in its share of the card's memory ({})",
                    resolution[0],
                    resolution[1],
                    if self.sysinfo.vram_mb > 0 { format!("{} MB", self.sysinfo.vram_mb) } else { "unknown, taken as 4 GB".into() },
                ),
            );
        }
        // `aa_target` is 1 while moving and ramps up over settled frames (progressive settle); clamp
        // to what the per-frame budget affords (`max_ss`) and what the watchdog / UI thread allow.
        let ss = aa_target.min(max_ss).min(max_ss_tdr).min(max_ss_mem).max(1);
        // A supersampling run that holds samples keeps sample 0's ss, or no later sample could fold
        // (`accum_run_ss`), within the same bounds.
        let run_ss = (self.perf.accum_active[vs] && self.perf.accum_count[vs] > 0).then_some(self.perf.accum_ss[vs]);
        let ss = crate::accum_run_ss(ss, run_ss, max_ss_tdr.min(max_ss_mem));
        // PIN the frame geometry to an existing grid's. Resolution and ss above are derived from the
        // LIVE budget, which jitters a few percent per measurement — recomputing them each frame
        // restarts the grid every few tiles (observed: every ~4) and it never finishes; worse, after
        // completion the same jitter would resize the texture and throw the sharp frame away. So
        // while the grid's key holds, its stored geometry wins. The one deliberate exception: a
        // COMPLETED grid steps aside when the freshly computed ss came out strictly higher — that is
        // the AA ramp's next stage becoming genuinely affordable (a new grid, seeded from the
        // completed one). A merely jittered resolution can't unpin anything.
        let fresh_res = resolution; // pre-pin: what the budget affords NOW, for the trace
        let (resolution, ss) = if tiling {
            match &self.perf.tile_state[vidx] {
                Some(st) if st.geo.is_some() => {
                    let (gres, gss, side) = st.geo.unwrap();
                    let cols = gres[0].div_ceil(side).max(1);
                    let rows = gres[1].div_ceil(side).max(1);
                    // …and the same for RESOLUTION, which the ss-only test left stranded. A grid
                    // formed while the budget was still climbing pins whatever resolution that
                    // budget afforded, and since a settled view never changes its key, nothing
                    // ever re-evaluated it: at an explicit 10,000,000 iterations the first grid
                    // armed on the 4.0e8 bootstrap and locked the frame at 161×126 for good, even
                    // though the budget went on to climb an order of magnitude. Re-forming on a
                    // materially larger affordable resolution turns that into what the tiled
                    // settle is supposed to be — progressively sharper passes, each seeded from
                    // the last. The 5/4 margin is what keeps the documented few-percent budget
                    // jitter from restarting a grid; only a real gain gets through.
                    //
                    // ⚠The margin has to sit BELOW one budget step's worth of gain, or the ratchet
                    // stalls one notch short of every threshold. `TDR_GROW_MAX` is 1.5× and cost
                    // goes as resolution², so a successful measurement buys exactly √1.5 = 1.2247×
                    // — a 5/4 margin (1.25) is fractionally above that and the climb froze at
                    // 78×61 with the budget still two orders of magnitude below what the view
                    // could afford. 9/8 clears the documented few-percent jitter and admits a
                    // genuine step.
                    let sharper = resolution[0] > gres[0].saturating_mul(9) / 8;
                    let upgrade = st.next >= cols * rows && (ss > gss || sharper);
                    if upgrade { (resolution, ss) } else { (gres, gss) }
                }
                _ => (resolution, ss),
            }
        } else {
            (resolution, ss)
        };
        // Pinned refresh: every pass renders the exact geometry captured at pin time — the state
        // ping-pong resumes only against identical texture dimensions, and the progression sig
        // below must stay constant for the pin's whole life. (`chunk_over` above was computed
        // from the pre-force resolution; the pin's is never larger, so that gate only errs toward
        // chunking — the safe direction.)
        let (resolution, ss) = match pin_geom {
            Some((res, pss, _)) => (res, pss),
            None => (resolution, ss),
        };
        // Priced, as above: every use below prices a dispatch.
        let spx = priced_px((resolution[0] as u64) * (resolution[1] as u64), pw);
        // Arm a probe only on a frame that actually RE-ITERATES (a cached frame's interval is
        // ~vsync and would wildly over-authorize): the iterate re-runs when its key inputs change
        // (ss stage, resolution, reference), and on the first settled frame after an interaction
        // (the view moved, so that frame re-iterates even with an unchanged key — this bootstraps
        // the ladder on views whose static cap is 1, which otherwise never see an ss change).
        let key = (ss, resolution.get(), self.ref_cache[vs].orbit_id);
        let key_changed = key != self.perf.aa_last_key[vs];
        self.perf.aa_last_key[vs] = key;
        // Emit this frame's settle tile, if the (now-final) resolution and ss still exceed one
        // dispatch. `tile` travels into `MandelbrotParams` below; a real (non-hold) rect also
        // reprices the timing sink, since the timestamped dispatch is the tile, not a full frame.
        let mut tile: Option<[u32; 4]> = None;
        // Did THIS frame dispatch a real tile? Not the same as `tile.is_some()`: a completed grid
        // keeps emitting its final rect (the GPU dedupes it, so a finished view costs nothing), and
        // a view waiting for the other panel's turn emits a zero-area hold. Present-gating needs
        // the distinction — see the `composing` block below.
        let mut tile_work = false;
        if tiling && !chunk_over {
            let total = spx
                .saturating_mul((ss as u64).saturating_mul(ss as u64))
                .saturating_mul(gpu_iter.max(1) as u64);
            if total > adm {
                // A tile is sized by its rect's own steps, so against the admission's worth of them.
                let (rect, advanced) =
                    self.next_settle_tile(vidx, resolution, ss, gpu_iter, unpriced_steps(adm, pw));
                if advanced && rect[2] > 0 && rect[3] > 0 {
                    self.perf.fe_steps_last[vs] = priced_steps(tile_steps(rect, ss, gpu_iter), pw);
                    // This frame plans a real pass, even though the iterate KEY is unchanged (the
                    // one `fe_dispatch_frame` stamp is in `bp_finish_params`).
                    tile_work = true;
                }
                tile = Some(rect);
                // The texture a later reproject frame re-samples is (near-)native here, NOT shrunk
                // to one dispatch — a reproject frame must reproduce that, or fit drifts off 1.
                self.perf.frozen_budget[vidx] = u64::MAX;
            } else {
                // The budget grew enough that the whole frame fits one dispatch after all.
                self.perf.tile_state[vidx] = None;
                self.perf.tile_pending[vidx] = false;
            }
        }
        // ⭐THE SERIES RADIUS (`drop_series_past_radius`), before the walk below is planned on the
        // series' skip: a first pass priced from the skip on and then run unseeded would iterate
        // every pixel through the skipped range on a price that never counted it.
        self.drop_series_past_radius(
            vidx,
            &center_bf,
            delta_exp,
            fractadyne_core::precision_for_octaves(log2mag.max(0.0).ceil() as u64),
            span_mantissa,
        );
        // The view's EXACT position for the chunk walk's signature: its offset from the reference
        // point as the render sees it (a 2^-delta_exp mantissa, exact to f64 at any depth), the
        // span's exponent and mantissa. The f64 center alone cannot tell nearby views apart once
        // the zoom is deep — at 2^49 its ulp is 1/190 of the view width, at 2^800 the whole
        // neighborhood shares one value — and a walk that resumes its per-pixel state against a
        // moved view continues the OLD view's escapes under the new one: a translucent copy of
        // another location. Direct mode (no reference) renders from the f64 center, so that IS
        // its exact position.
        let pos_sig = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            match self.ref_cache[vidx].ref_pt.as_ref() {
                Some(r) if is_pert => {
                    let prec = fractadyne_core::precision_for_octaves(log2mag.max(0.0).ceil() as u64);
                    let dx = fractadyne_core::ref_offset_mantissa(&center_bf[0], &r[0], delta_exp, prec);
                    let dy = fractadyne_core::ref_offset_mantissa(&center_bf[1], &r[1], delta_exp, prec);
                    dx.to_bits().hash(&mut h);
                    dy.to_bits().hash(&mut h);
                }
                _ => {
                    center.0.to_bits().hash(&mut h);
                    center.1.to_bits().hash(&mut h);
                }
            }
            delta_exp.hash(&mut h);
            span_mantissa.x.to_bits().hash(&mut h);
            span_mantissa.y.to_bits().hash(&mut h);
            // A turned view is another position (design/view-rotation.md); unturned, the hash it was.
            if rot_bits != 0 {
                rot_bits.hash(&mut h);
            }
            h.finish()
        };
        // Stage 3's caps (`value_refresh` limits 2 and 4): a value refresh's pass no larger than its cap,
        // nor than the start-up budget where the mode has no calibration, and the frame that opens one no
        // larger than the start-up budget.
        let value_cap = if value_pin {
            value_refresh::pass_cap(
                self.perf.value_limits[vsub].cap,
                self.perf.calibrated_mode(vsub),
                self.perf.bootstrap_steps(vsub),
            )
        } else if value_go {
            self.perf.bootstrap_steps(vsub)
        } else {
            0
        };
        let ChunkPlan { chunk_range, chunk_idx, probe_fired, pass: chunk_pass } = self.bp_chunk_tiling(
            center,
            magnification,
            pos_sig,
            interacting,
            resolution,
            gpu_iter,
            ss,
            spx,
            adm, // every pass is admitted (`tdr_steps` is the plan)
            tdr_allowed,
            max_tiles,
            chunk_over,
            chunk_mode == RenderMode::Floatexp,
            pin_frame,
            key_changed,
            tile,
            will_reproject,
            can_tile,
            tiling,
            fresh_res,
            view_key,
            offscreen,
            vidx,
            vs,
            value_pin,
            value_cap,
            pw,
        );
        // A whole frame at the panel's own resolution in one dispatch, no grid and no walk: a finished
        // picture, as a completed grid is. What the trap phase animation steps on
        // (`Perf::grid_done`): at one sample a pixel a cheap view never needs a grid, and waiting
        // for one stalled the animation to its timeout (2026-11-25).
        if !interacting && !will_reproject && !offscreen && tile.is_none() && chunk_range.is_none() && resolution.get() == view_key.3 {
            self.perf.grid_done[vidx] = Some(view_key);
        }
        let PresentGate { mut hold_copy, mut display_hold, mut pin_gate, aa_filter } =
            self.bp_present_gate(
                chunk_mode,
                chunk_over,
                chunk_range,
                probe_fired,
                tile_work,
                res_scale,
                interacting,
                offscreen,
                will_reproject,
                key_changed,
                gpu_iter,
                ss,
                spx,
                vidx,
                vs,
                vsub,
            );

        // Render path: 1 = direct df32 (shallow / unsupported formulas), 0 = df32
        // perturbation (fast, common deep range), 2 = floatexp perturbation (past df32's
        // ~1e30× exponent limit → extreme depth, ~1.7× costlier so only when needed).
        let mode = self.live_render_mode(fractal, julia, magnification);
        let precision = fractadyne_core::precision_for_octaves(log2mag.max(0.0).ceil() as u64);
        let vi = view_id as usize;

        // Honor a pan reprojection only at deep zoom (the shallow direct path is cheap + already
        // detailed) and only once a reference orbit exists to have produced the frozen texture.
        // Mutable: also set below to freeze the last good frame while an off-thread recompute is in
        // flight and the cached reference has drifted fully out of view (extreme depth), so the
        // view holds instead of flashing blank.
        // The same rule `will_reproject` sized this frame by (`frame_plan::honors_caller_reprojection`).
        let mut reproject = reproject.filter(|_| {
            crate::render::frame_plan::honors_caller_reprojection(!mode.is_direct(), self.ref_cache[vi].ref_pt.is_some())
        });
        // A pan drag's frame computes no reference offset: its params describe no real frame.
        let caller_pan = reproject.is_some();
        // Reprojection scale about the view center: 1.0 for a pan (drag) reprojection; set <1.0 by
        // the freeze below to zoom the held frame as the view keeps diving (zoom-reprojection).
        let mut reproject_scale = 1.0_f32;
        // …and the turn between the held frame and the view (`frame_plan::hold_turn`; none for a pan).
        let mut reproject_turn = [0.0_f32; 2];
        // A worker frame adopted on this frame (`motion_worker`), and whether into the hold.
        let mut worker_adopt: Option<(std::sync::Arc<fractadyne_gpu::AdoptFrame>, bool, u64)> = None;

        let mut ref_offset = RefOffset::ZERO;
        let mut sa = fractadyne_core::SeriesSkip::NONE;
        let mut bla = std::sync::Arc::new(Vec::new());
        let mut bla_on = 0u32;
        if mode.is_direct() {
            self.ref_cache[vi].growth_deferred = false; // no reference to clamp anything
        }
        if !mode.is_direct() && reproject.is_none() {
            // Install a finished off-thread recompute (if any) before deciding whether another is
            // needed, so the staleness/quality checks below see the fresh reference.
            // Install every stage the worker sends — a progressive cold start delivers a coarse
            // reference first, then the full one — draining all that arrived this frame and keeping
            // the channel open (Empty) until the worker finishes and drops the sender (Disconnected).
            // `take()` moves the receiver to a local so the `install_recompute(&mut self)` calls in
            // the loop don't conflict with a borrow of `self.recompute_rx`.
            if let Some(rx) = self.recompute_rx[vi].take() {
                loop {
                    match rx.try_recv() {
                        // Built for parameter values that have changed since (a formula slider): the
                        // orbit of another picture. Not dropped when they changed, so that a drag
                        // never runs more than one build for a view at a time: the next one, for the
                        // values as they are then, starts once this one is in.
                        Ok(res) if res.custom != self.custom_reference_key() => {
                            self.perf.other_values_refs[vi.min(1)] += 1;
                            refwaste_log("install", "OTHER-VALUES", res.ref_ms + res.series_ms + res.bla_ms);
                            bl::emit(vi, bl::Kind::RefDropped, res.blinken.0, res.blinken.1, 0.0);
                        }
                        Ok(res) => {
                            // Overtaken while it ran (`reactive_build_overtaken`): the installed
                            // reference fits this view better, so installing it would undo that.
                            let vc = &self.ref_cache[vi];
                            let view_dc = Self::bla_dc_max(span_mantissa, delta_exp).log2();
                            let (installed_lag, arriving_lag) =
                                (vc.bla_dc_max_log2 - view_dc, res.bla_dc_max_log2 - view_dc);
                            let overtaken = crate::tunables::cost().ref_overtaken_drop == 1
                                && reactive_build_overtaken(
                                    res.spawn_orbit_id < vc.orbit_id,
                                    vc.ref_pt.as_ref() == Some(&res.rp)
                                        && same_aux_lanes(
                                            self.coloring.orbit_stats(mode),
                                            (vc.bla_stripe_freq, vc.bla_stripe_tail),
                                            vc.bla_trap,
                                            (res.bla_stripe_freq, res.bla_stripe_tail),
                                            res.bla_trap,
                                        ),
                                    res.orbit_len > vc.orbit_len
                                        || res.prec > vc.orbit_prec
                                        || (vc.partial && !res.partial),
                                    installed_lag,
                                    arriving_lag,
                                );
                            if overtaken {
                                if crate::diag::trace_on("ref") {
                                    crate::diag::trace(
                                        "ref",
                                        format!(
                                            "overtaken install DROPPED v{vi}: len={} lag {arriving_lag:.2} (spawned at \
                                             orbit_id {}) vs installed lag {installed_lag:.2} (orbit_id {})",
                                            res.orbit_len, res.spawn_orbit_id, vc.orbit_id,
                                        ),
                                    );
                                }
                                self.perf.overtaken_installs[vi.min(1)] += 1;
                                refwaste_log("install", "OVERTAKEN", res.ref_ms + res.series_ms + res.bla_ms);
                                bl::emit(vi, bl::Kind::RefDropped, res.blinken.0, res.blinken.1, 0.0);
                            } else {
                                self.install_recompute(vi, res);
                            }
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                            self.recompute_rx[vi] = Some(rx); // still running → keep polling
                            break;
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => break, // done → leaves None
                    }
                }
            }
            // Drift = |center − reference| / span, both as 2^-delta_exp mantissas so the
            // ratio is exact at any depth (raw f64 differences underflow past ~1e308×).
            let drift = self.ref_cache[vi].ref_pt.as_ref().map(|r| {
                let dx = fractadyne_core::ref_offset_mantissa(&center_bf[0], &r[0], delta_exp, precision)
                    / span_mantissa.x;
                let dy = fractadyne_core::ref_offset_mantissa(&center_bf[1], &r[1], delta_exp, precision)
                    / span_mantissa.y;
                (dx.abs(), dy.abs())
            });
            // Recomputing the reference orbit is a slow bignum job. `best_reference`
            // legitimately sits up to ~0.4 span off-center, so we must NOT treat that
            // as stale (doing so caused a per-frame recompute loop). When settled we
            // recompute whenever the reference left the view or precision/iters grew.
            //
            // During motion we used to defer entirely (until "gone"), which left a
            // stale/out-of-view/low-precision reference → soft "impressionist" frames
            // while zooming. Now we ALSO refresh during motion when the reference is
            // out of view or under-precise, but **throttled** (≤ ~1 recompute / 90 ms)
            // so the bignum cost doesn't stall every frame — keeping deep zoom sharp
            // without tanking the frame-rate. (Affordable since the release build made
            // bignum ~8× faster.)
            // Refresh when the reference drifts past ~0.7 span off-center. best_reference sits at
            // ≤ ~0.4, and the perturbation stays clean out to ~1 span, so 0.7 leaves margin while
            // recomputing far less often than the old 0.5 — a tiny margin there meant a refresh
            // after almost any motion, which at shallow depth (recompute ≈ instant) churned the
            // reference every few frames and made crisp palettes (Binary) visibly stutter.
            let out_of_view = drift.is_none_or(|(dx, dy)| dx > 0.7 || dy > 0.7);
            // Once the reference is well outside the view (≫ the ~0.9 span best_reference normally
            // sits at), the perturbation δc is large enough to render wrong/glitchy. On a fast/deep
            // dive the async recompute can lag this far — freeze the last clean frame rather than
            // paint the bad one (see the reprojection freeze below). Kept conservative so normal
            // deep motion (reference merely drifting, still usable) isn't needlessly held.
            let mut too_stale = drift.is_some_and(|(dx, dy)| dx > 1.5 || dy > 1.5);
            // Octaves the view has zoomed *in* since the cached reference/BLA were built (BLA dc_max
            // scales with the view span, so its log2 drop = octaves of zoom-in). In floatexp (mode 2)
            // the iterate shader spins ~5 s/frame on a reference this depth-stale — measured spin
            // onset ≈ 3 octaves of lag (18 ms at lag 3.1, then 5167 ms the next frame). Since a
            // *centered* dive keeps `drift ≈ 0`, the positional `too_stale` above never fires, so this
            // is the signal that catches a fast zoom-in.
            let bla_active = mode.is_floatexp()
                && !self.ref_cache[vi].bla.is_empty()
                && self.ref_cache[vi].bla_dc_max_log2.is_finite();
            let depth_lag = if bla_active {
                self.ref_cache[vi].bla_dc_max_log2
                    - Self::bla_dc_max(span_mantissa, delta_exp).log2()
            } else {
                0.0
            };
            // Published for the playback pacer: script playback dilates the tour clock when this
            // lag says the async reference pipeline is falling behind the dive (see
            // `advance_playback`), so the screen keeps a fresh reference instead of a stale blur.
            self.ref_cache[vi].last_depth_lag = depth_lag;
            // While moving, tolerate the reference lagging in precision (it has 64 guard bits, good
            // for ~40 more octaves) so we don't rebuild the slow bignum orbit every octave — that
            // was the "zoom, pause, zoom" stepping on a deep dive. On settle we rebuild at the first
            // bit of lag so the still frame is at full precision. The orbit's iteration headroom
            // (`ref_build_iter`) covers the matching depth range, so iters rarely force a rebuild.
            let prec_headroom = if interacting { 32 } else { 0 };
            // Grow a TRUNCATED reference so it serves deeper pixels. A COMPLETE (escaped)
            // reference is already final — pixels past its escape rebase — so a rebuild would just
            // re-pick the same-length escaped orbit; gating on `partial` stops it firing EVERY
            // frame (which, at a location whose reference always escapes, re-picked a fresh
            // reference each frame → the deep-zoom "jumping").
            //
            // The comparison is against the stored LENGTH (what the orbit can actually serve), not
            // `orbit_iter` (the budget the build was FOR): a build truncated by the motion-time
            // `live_orbit_cap` records the full budget in `orbit_iter`, which made the truncation
            // invisible here — the cold-start reference at the e21000 tip built at 256k during the
            // brief boot "interacting" window and then never extended, clamping settled pixels
            // forever. Bounding by the CURRENT cap keeps it loop-free: while interacting at such a
            // view, `min(gpu_iter, cap) == orbit_len` and the gate stays quiet; on settle the cap
            // lifts, the gate fires once, and the extended build re-quiets it.
            let cap_now = live_orbit_cap(
                interacting && !holding_for_reference(vi, self.autopilot.active, self.autopilot.ref_wait.is_some()),
                ref_build_iter,
                self.ref_cache[vi].orbit_len,
            );
            // The device cap bounds what any build can store: without it in the comparison, a
            // budget above the hardware limit (e.g. 2M at extreme depth vs the ~928k binding cap)
            // re-fires forever against an orbit that can never get longer. The extension ask uses
            // `ref_build_iter` (the settled build target, appetite-based), not `gpu_iter`: at a
            // clamped view the budget is pinned by the clamp itself, and an ask that waits for the
            // budget can never grow (see `ref_build_iter`).
            let needs_quality = precision > self.ref_cache[vi].orbit_prec + prec_headroom
                || (self.ref_cache[vi].partial
                    && ref_build_iter.min(cap_now).min(orbit_len_cap())
                        > self.ref_cache[vi].orbit_len);
            // Published for the autopilot: the same growth test WITHOUT the motion cap. True while
            // this view's pixels are clamped short of what it asks for, by a truncated reference
            // whose growth waits for the view to settle - which a dive never does on its own.
            self.ref_cache[vi].growth_deferred = self.ref_cache[vi].partial
                && ref_build_iter.min(orbit_len_cap()) > self.ref_cache[vi].orbit_len;
            // Refresh whenever the reference has left the view or the depth/iters outgrew it. The
            // old motion throttle is gone: the recompute is now off-thread and gated to one job per
            // view (`recompute_rx`), so spawns are naturally paced by the compute itself — no need
            // to space them artificially (which only made deep references refresh more slowly).
            // In mode 2, refresh the reference/BLA as soon as it lags (off-thread, cheap) so fresh
            // references keep coming; freeze (below) just above that while each refresh lands. A
            // fresh install sits at depth_lag ≈ 1 (the BLA is built with 1 octave of dc_max headroom),
            // valid across a narrow window around it:
            //   depth_lag > 1.1  → zoomed IN past the headroom (the mode-2 shader starts to spin).
            //   depth_lag < 0.85 → zoomed OUT so the view span now EXCEEDS the BLA's dc_max at the
            //     edges: the perturbation applies BLA nodes outside their validity and renders block/
            //     "tile" artifacts. This was the e260 zoom-out tiling — a settled view sat at
            //     depth_lag 0.69 with an escaped reference and never rebuilt, because only the zoom-IN
            //     edge had a trigger. Rebuild whenever the BLA leaves the window in EITHER direction;
            //     the off-thread orbit-reuse rebuild is cheap and resets depth_lag to ≈ 1. (Lower
            //     bound 0.85: below the ≈1.0 fresh-install point with margin so it can't thrash, well
            //     above the measured 0.69 tiling onset so it rebuilds before artifacts show. Zoom-IN
            //     never drops below 1.0, so this leaves the dive path untouched.)
            let bla_out_of_range = bla_active && !(0.85..=1.1).contains(&depth_lag);
            // ⚠beta.97 SUPPRESSED this trigger whenever the orbit "could not grow" (partial +
            // ask ≤ cap), calling the rebuild futile. REVERTED here, measured: a rebuild that
            // cannot lengthen the orbit is NOT a no-op — it rebuilds the BLA at the CURRENT span,
            // which is the only thing that resets `depth_lag`, and (when the reuse is refused on
            // precision) it re-anchors the orbit at the depth's precision, renewing the
            // `REF_PREC_HEADROOM` band mid-glide. Suppressing it left the whole deep glide running
            // on a 30+-octave-stale BLA (`depth_lag 34`, every frame frozen and reprojected), and
            // pushed the expensive precision re-anchor into the HOLD, where it does not fit.
            // A/B on `validation/e72-handoff.toml` with `FRACTADYNE_NO_PREFETCH=1` (2026-08-14),
            // everything else equal — suppression ON: hold-e82 warn, orbit 1,208,193 against a
            // 2,000,000 ask, 42.7 s stale, 247 s of wall clock. Suppression OFF: hold-e82 ok,
            // orbit 2,008,193, 0 ms stale, 197 s — 50 SECONDS FASTER, because the ~900 ms BLA
            // rebuilds it "saves" are cheaper than the from-scratch build they defer.
            // The 91-cycle burn that motivated the suppression was the TRUNCATION loop above
            // (a motion rebuild capped below the installed orbit), fixed in `live_orbit_cap`.
            let recompute = out_of_view || needs_quality || bla_out_of_range;
            // Whether the series approximation applies to this view (bundled into the recompute).
            // BLA subsumes SA (see `export_reference_inputs`): when this view builds a BLA tree,
            // skip the SA coefficient pass — it's the dominant deep build cost (~9.4 s at 1e1105×)
            // for a skip BLA already provides (gpu-it 22→27 ms). SA stays on where BLA can't go
            // (mode 0, Multibrot, BLA off/aux-gated), where it remains the only iteration skip.
            let bla_will_build = self.bla_eligible(mode, julia);
            let do_sa = (!mode.is_direct())
                && !julia
                && fractal.caps().series_approximation
                && !self.coloring.orbit_stats(mode).blocks_iter_skip()
                && self.render_cfg.series_approx
                && !bla_will_build;
            if recompute {
                // The recompute (reference orbit + SA + BLA, all bignum) is the deep-zoom stall.
                // Run it OFF the render thread: keep drawing with the cached reference and install
                // the result when it lands (polled above). Only the very first reference (nothing
                // cached to draw with) is computed synchronously. Build to `ref_build_iter` (a bit
                // past what the pixels need) so the orbit serves a range of depths without rebuild.
                // Deep-dive reuse: on a deeper-zoom refresh at a still-in-view reference (NOT an
                // out-of-view re-anchor), hand the worker the cached orbit so it can EXTEND it rather
                // than recompute every bignum step. The worker re-validates drift/precision and falls
                // back to a fresh build otherwise. A truncated orbit is EXTENDED; a complete (escaped)
                // orbit is reused AS-IS (keeps the same reference, avoiding a re-pick jump) — both
                // qualify. Only a cold reference (no orbit/tail) has none.
                let reuse = if out_of_view {
                    None
                } else {
                    let vc = &self.ref_cache[vi];
                    match (vc.ref_pt.clone(), vc.orbit_tail.clone()) {
                        (Some(point), Some(tail)) if !vc.orbit.is_empty() => {
                            Some(ReuseRef { point, prefix: vc.orbit.clone(), tail, prec: vc.orbit_prec })
                        }
                        _ => None,
                    }
                };
                let bid = bl::next_build_id();
                let inputs = RecomputeInputs {
                    origin: "live",
                    blinken: (bl::RefRole::Live as u32, bid),
                    center_bf: center_bf.clone(),
                    span,
                    span_mantissa,
                    delta_exp,
                    gpu_iter: ref_build_iter,
                    // Motion: the short `LIVE_REF_CAP` reference (cheap refresh builds keep the
                    // dive responsive). Settled: follow the budget, so a non-escaping reference
                    // can serve the boosted iteration count instead of clamping pixels to a short
                    // orbit (the spar "blobs") — see `live_orbit_cap` and the gate above.
                    orbit_len_cap: cap_now,
                    precision,
                    julia,
                    formula: self.fractal.formula_id(),
                    custom: self.custom_reference_formula_for(self.fractal),
                    // The live view's references carry the masses at any depth (design/masses.md §14).
                    masses: self.masses_now(),
                    julia_c: self.julia_c,
                    do_sa,
                    bla_dc_max: bla_will_build
                        .then(|| Self::bla_dc_max(span_mantissa, delta_exp).mul_pow2(1.0)),
                    stripe_freq: self.bla_lane_freq(),
                    stripe_tail_alpha: self.bla_tail_alpha(),
                    trap: self.coloring.trap(),
                outline: self.coloring.outline_for(self.coloring.trap()),
                    reuse,
                    stop_at: None,
                    spawn_orbit_id: self.ref_cache[vi].orbit_id,
                    nucleus: nucleus_pick_live_enabled(),
                };
                // Anti-churn backstop: never respawn more than ~60×/s (spaced ≥ 16 ms). The wider
                // `out_of_view` above already keeps refreshes infrequent; this just guards against a
                // pathological every-frame respawn storm (which backs up GPU orbit uploads and can
                // freeze the UI) without throttling legitimate refreshes enough to be visible.
                let spawn_ok = self.ref_cache[vi]
                    .last_recompute
                    .is_none_or(|t| t.elapsed().as_millis() >= 16);
                // A cold start (no reference yet) bypasses the anti-churn throttle so it spawns at
                // once — otherwise a jump landing within 16 ms of the last recompute could leave the
                // view with no reference AND no in-flight job, and if nothing requests a repaint it
                // would sit stuck. (The `recompute_rx.is_none()` guard still prevents a spawn storm.)
                let cold = self.ref_cache[vi].ref_pt.is_none();
                // A build parked behind a pin is as good as in flight: the trigger that asked
                // for it is still true and would otherwise respawn it every 16 ms.
                if self.recompute_rx[vi].is_none()
                    && self.pending_install[vi.min(1)].is_none()
                    && (spawn_ok || cold)
                {
                    // Off-thread even for the COLD START (ref_pt is None). It used to run INLINE here,
                    // which froze the UI ("Not Responding") for the full bignum build on every discrete
                    // jump — goto, bookmark load, undo/redo, formula switch, and every deep dual-Julia
                    // hover frame. Now the frame below freezes the last good frame (or blanks a truly
                    // fresh view) via reprojection until the job lands, and the event loop keeps
                    // repainting while `recompute_rx[vi]` is in flight — so the window stays responsive.
                    let (tx, rx) = std::sync::mpsc::channel();
                    // Fire-and-forget worker. `let _ = tx.send` deliberately discards the send:
                    // if the receiver was dropped (view/formula change → `drop_ref_caches`) the
                    // worker is orphaned and its result is stale. This is NOT a leak — the thread
                    // runs the bignum orbit to completion then exits; the only cost is bounded,
                    // self-terminating CPU on a superseded reference (a cooperative-cancel
                    // AtomicBool is deferred until profiling shows it matters). Spawn is guarded by
                    // `recompute_rx[vi].is_none()`, so receivers never accumulate.
                    // Progressive (coarse-then-full) only for a genuine cold start, and NOT for the
                    // live unpinned dual-Julia hover (view 1) which re-invalidates on every cursor
                    // move — staging there would keep burning full builds on an already-stale c — nor
                    // during tours (which re-invalidate per keyframe). Shallow views auto-skip inside
                    // the worker (COARSE_ITER exceeds their gpu_iter).
                    let progressive = cold
                        && !(self.dual && vi == 1 && self.julia_pin.is_none())
                        && !self.tour_playing();
                    // ⭐WHY this reactive build was spawned, and under which cap. The e72 deadlock
                    // (TODO.md) turns on one bit: a settled deep hold that still reports
                    // `interacting` runs the MOTION cap, so the extension targets BELOW the orbit
                    // it already has. The result lines downstream show the cap but not the state
                    // that chose it, nor which of the three triggers fired.
                    if crate::diag::trace_on("ref") {
                        crate::diag::trace(
                            "ref",
                            format!(
                                "spawn [live] v{vi}: interacting={interacting} cap_now={cap_now} \
                                 ref_build_iter={ref_build_iter} orbit_len={} partial={} \
                                 | out_of_view={out_of_view} needs_quality={needs_quality} \
                                 bla_out_of_range={bla_out_of_range} (depth_lag {depth_lag:.2})",
                                self.ref_cache[vi].orbit_len,
                                self.ref_cache[vi].partial,
                            ),
                        );
                    }
                    bl::emit(vi, bl::Kind::RefLaunch, bl::RefRole::Live as u32, bid, log2mag as f32);
                    spawn_named("fd-ref-live", move || {
                        fractadyne_core::worker_priority::enter_background();
                        let _busy = crate::blinken::registry::busy(crate::blinken::registry::Role::Reference);
                        recompute_worker_staged(inputs, tx, progressive);
                    });
                    self.perf.build_count += 1;
                    self.recompute_rx[vi] = Some(rx);
                }
                // else: a recompute is already in flight (or throttled) — use the cached reference.
            }
            // Freeze (reproject, which skips the expensive floatexp iterate) rather than paint with a
            // depth-stale reference. Three triggers combine into `too_stale`:
            //  • `drift > 1.5` (above): the reference drifted out of view → δc too large → glitchy.
            //  • `reuse_hold` (decided above): the REUSE-FIRST hold — scale/pan the last good frame to
            //    follow the zoom rather than re-iterate, until it has drifted REFRESH_OCTAVES, then take
            //    one real frame. Applies to both df32 and (since v0.1.58) floatexp. `!stepping` there
            //    lets the autopilot's stepped dive render real frames between jumps.
            //  • `depth_lag > DEEP_LAG_HOLD`: octaves the view has zoomed past the cached BLA's build
            //    depth (its dc_max shrinks with the span). The reference stays USABLE far past a fresh
            //    install (~1 octave of headroom): the mode-2 shader only starts spinning near ~3 octaves
            //    of lag, and even that is now TDR-bounded to ~0.85 s (not the old ~5 s "Not Responding"
            //    hang). This used to hold at 1.2 — barely past the 1.1 the recompute SPAWNS at — so on a
            //    fast dive past ~1e58× the ~15–30 ms rebuild couldn't land in that 0.1-octave window and
            //    the view held (blocky) until you paused for it to catch up. Holding at 1.8 keeps the
            //    frame rendering real (if progressively-less-skipped) detail while the off-thread rebuild
            //    catches up, so a continuous dive stays sharp far deeper; beyond it, a depth-matched
            //    reference lands and the view snaps to full sharpness. (`is_direct`, mode 1 <1e4×,
            //    re-renders every frame — cheap, sharp, no frozen texture to reproject.)
            too_stale = too_stale || reuse_hold || depth_lag > DEEP_LAG_HOLD;
            // ⭐SERIES COLLAPSE (`series_collapse`, crash-1792627197): the series this frame applies
            // leaves its pixels far more of the reference to iterate than the last real frame's did
            // — a cost the NOMINAL budget cannot see. Treated as an arithmetic-mode switch is: the
            // budget is unmeasured again (the next frame opens at the bootstrap and re-climbs on
            // readings of THIS regime), and this frame, whose dispatch was sized above on the old
            // regime's budget, holds the last good frame instead of iterating. Decided here, after
            // this frame's reference install, so a reference that brings no series is caught too —
            // and one that brings a series walked for a view this one has outgrown (`drop_series_past_radius`:
            // a reference built during a fast zoom-out lands with the series of the view it was
            // spawned at).
            self.drop_series_past_radius(vi, &center_bf, delta_exp, precision, span_mantissa);
            let series = self.live_series(vi, mode, julia, do_sa);
            if !offscreen && self.ref_cache[vi].ref_pt.is_some() {
                let rc = &self.ref_cache[vi];
                let (_, shader_iter, skip) = shader_series(false, true, rc.partial, gpu_iter, rc.orbit_len, series.skip);
                let share = series_share(shader_iter, rc.orbit_len, skip);
                if series_collapse(self.perf.series_share[vi.min(1)], share) {
                    self.series_collapse_reset(vi, share, skip);
                    too_stale = true;
                }
            }
            // ⭐A FRAME SIZED AS A REPROJECTION HOLDS (2026-11-18; `frame_plan::hold_unreferenced`).
            // Planned as a reprojection because the view had no reference, this frame's size is the
            // frozen budget — the OLD mode's, at a mode switch. If the reference installed above,
            // nothing here was stale and the frame used to ITERATE at that size, past the new mode's
            // ceiling: the maintainer's session (b6907, 2941×1988 panel) entered df32 at 2^13.5 and
            // dispatched 5.15e10 steps sized by direct's 7.48e10 (df32's ceiling: 1.449e10) — a 400.6 ms
            // pass, a 416 ms freeze, and the reading, priced against the 9.19e8 opening, marked the
            // budget CONVERGED at it, so it sat at 1.7% of the panel for 6 s. The same in b6890
            // (5.07e10). Hold it as the series collapse does; the next frame is sized by this mode.
            if !offscreen
                && crate::render::frame_plan::hold_unreferenced(
                    will_reproject,
                    planned_frozen,
                    is_pert,
                    planned_had_ref,
                    self.ref_cache[vi].ref_pt.is_some(),
                )
            {
                too_stale = true;
            }
            // ⭐…and so does one whose walk RESUMES against a reference that installed after it was
            // planned (2026-12-09; `frame_plan::hold_stale_walk`): the 2.37e4000x `--shot`'s
            // `⚠WALK STATE GONE` and its black frame. The next frame plans a walk for this reference.
            if !offscreen
                && crate::render::frame_plan::hold_stale_walk(
                    will_reproject,
                    chunk_range,
                    planned_orbit,
                    self.ref_cache[vi].orbit_id,
                )
            {
                too_stale = true;
            }
            // ⚠"Prefer detail" does NOT add a freeze here. Its first cut did — every interacting
            // frame froze — which disabled the reuse-hold's REFRESH_OCTAVES cadence entirely, so a
            // continuous dive just magnified the frozen frame into ever-larger blocks (field
            // report: giant pixels at 3.5e12× despite the toggle). The existing reuse-hold already
            // holds + reprojects between refreshes; prefer-detail instead pins the REFRESH frames
            // to native resolution (see `res_scale`), so the streamed detail is full-res and the
            // hold never magnifies more than REFRESH_OCTAVES (×1.4) past a sharp frame.
            // At extreme depth the recompute can take long enough that a fast/continuous dive
            // drifts the cached reference too far off-center before a fresh one lands — rendering
            // with it is dark/glitchy (the "screen goes black" while zooming). Instead freeze the
            // last clean frame (via the reprojection path: prepare skips the re-iterate and holds
            // the frozen texture) until a fresh reference installs and the view snaps to it. NOT
            // gated on a job being in flight — the recompute throttle can leave gaps where nothing
            // is pending yet the reference is already too stale to paint. Only when a prior
            // reference exists (the cold start renders synchronously instead).
            //
            // Zoom-reprojection: rather than holding the frozen frame static, scale + pan it to
            // follow the zoom/motion since it was rendered, so the held detail keeps zooming
            // smoothly until the fresh reference lands and the view snaps to it. The transform maps
            // the current view back into the frozen texture (see the color shader):
            //   uv_scale = span_now/span_frozen = 2^(l2_frozen − l2_now)   (≤ 1 as we dive in)
            //   uv_off   = −pan_current · uv_scale,  pan_current = (center_now − center_frozen)/span
            // (y flips: complex-y is up, screen-uv-y is down.)
            // Freeze (reproject the last good frame) when the cached reference is too stale to paint,
            // OR when there is NO reference yet (cold start now runs off-thread — hold instead of
            // iterating with no orbit). A fresh view with nothing rendered falls to the static hold /
            // blank below.
            if too_stale || self.ref_cache[vi].ref_pt.is_none() {
                // Placed by the view that drew the texture, a DIRECT frame's included (the first deep
                // frames after Home): by the last deep frame's, Home's picture went wherever that
                // view's would have, for a place elsewhere off the screen, a flat field.
                let (held, span) = (self.ref_cache[vi].drawn_view(), (span_mantissa.x, span_mantissa.y));
                match held.map(|h| self.place_held(vi, Some(&h), &center_bf, log2mag, delta_exp, span, precision, false)) {
                    Some(([ox, oy, scale], turn)) => {
                        // uv_scale = span_now/span_frozen = 2^(l2_frozen − l2_now); ≤ 1 as we dive in.
                        // The lower bound must stay tiny: `uv_off` below is `px · scale`, so if `scale`
                        // is clamped ABOVE its true value (while the view keeps diving) the held frame
                        // translates by too much and visibly SLIDES/jitters. The old 1e-4 floor (≈13
                        // octaves of frozen-drift) was hit whenever the off-thread rebuild fell behind on
                        // a fast dive past ~1e100×, producing exactly that. f32 represents down to ~2^-126,
                        // so floor at 2^-40 (~40 octaves — unreachable in a real dive) → the reprojection
                        // stays correctly positioned; a very stale frozen frame just magnifies (blocky)
                        // in place instead of sliding.
                        // scale = 2^(l2_frozen − l2_now): ≤ 1 zooming IN (frozen frame magnifies),
                        // > 1 zooming OUT (frozen frame shrinks toward center, the average fills the
                        // revealed border). The old upper clamp of 1.0 pinned zoom-out reprojection at
                        // 1:1 — the held frame stayed full-size instead of shrinking, so a zoom-out
                        // held its stale (too-magnified) detail until the refresh snapped it smaller.
                        // Allow > 1; the shader maps out-of-[0,1] samples to the frame average, so a
                        // very stale zoom-out just shows a shrinking patch on the average field. Bounds
                        // stay finite for f32 (2^±40, ~40 octaves — unreachable in a real drift).
                        // ⭐**The floor depends on HOW the view got here.** A 100× click-to-zoom
                        // moves 6.64 octaves in one frame, and magnifying the held frame by that
                        // leaves an 11-pixel patch covering the panel — flat, and black if the
                        // patch was dark (the 2026-09-17 "sometimes goes black" report, caught in
                        // the act at 2^174 on 2026-09-18). A dive, by contrast, must keep its true
                        // scale or the held frame slides. `hold_scale_floor` owns that split, and
                        // `frame_plan::hold_transform` keeps the offset at the true scale either way.
                        reproject_scale = scale;
                        reproject_turn = turn;
                        reproject = Some([ox, oy]);
                    }
                    None => reproject = Some([0.0, 0.0]), // nothing rendered yet → static hold
                }
            }
            // ---- what did this frame actually PRESENT? (2026-09-17: "goes black on space") ----
            //
            // ⛔**There is more than one way for this view to go black, and they need different
            // fixes**, so the report has to name which one happened rather than be argued about:
            //   • `held=static` — a hold with NO frozen content behind it. That IS a black frame:
            //     the display serves a texture nothing has written.
            //   • `held=reproject` with a large `gap` — the last good frame stretched so far it
            //     reads as mush rather than black.
            //   • `real` frames while `drift` is large — painted with an out-of-view reference,
            //     which `too_stale`'s own comment describes as "dark/glitchy".
            // The triggers are printed alongside so the cause arrives with the symptom.
            if interacting && self.perf.glide_probe_left[vi] > 0 {
                self.perf.glide_probe_left[vi] -= 1;
                let held = match (reproject.is_some(), self.ref_cache[vi].has_drawn()) {
                    (false, _) => "real",
                    (true, true) => "reproject",
                    (true, false) => "static(BLACK)",
                };
                crate::diag::log_line(
                    "glide",
                    &format!(
                        "v{vi} f{} present={held} at 2^{log2mag:.4} — too_stale={too_stale} \
                         drift={} reuse_hold={reuse_hold} depth_lag={depth_lag:.2} mode={} \
                         gap={:.2} oct shown_mag={:.1}x ref={}",
                        self.perf.frame_idx,
                        drift.map_or("none".to_string(), |(x, y)| format!("{:.2},{:.2}", x, y)),
                        mode as u32,
                        self.ref_cache[vi].drawn_view().map_or(0.0, |d| log2mag - d.l2),
                        // What the held frame is ACTUALLY magnified by after `hold_scale_floor`.
                        // `gap` is the raw discrepancy; this is the transform that reached the
                        // screen, so the two together say whether the clamp bound this frame.
                        if reproject.is_some() { 1.0 / reproject_scale.max(1.0e-30) } else { 1.0 },
                        if self.ref_cache[vi].ref_pt.is_some() { "yes" } else { "NONE" },
                    ),
                );
            } else if !interacting {
                self.perf.glide_probe_left[vi] = crate::GLIDE_PROBE_FRAMES;
            }
            // ---- pinned refresh, commit point (option C, design/mode2-chunking.md §11) ----
            // Runs AFTER the freeze verdict, because a pin may only START on a frame that really
            // renders: `reuse_hold` is decided early, the chunk step late, and the freeze later
            // still — starting (or advancing) a pin on a frame that then reprojects would move
            // the cursor with no pass behind it.
            if pin_frame && reproject.is_some() {
                // Belt: the pre-step abandons on every input that could freeze a pin frame, so
                // this is unreachable by analysis — but if it ever fires, the cursor advanced
                // with no dispatch and the resume state is untrustworthy. Discard it.
                if self.perf.pin[vsub].take().is_some() {
                    bl::emit(vsub, bl::Kind::PinAbandon, bl::Abandon::Other as u32, 0, 0.0);
                }
                self.perf.chunk_cursor[vs] = 0;
                self.perf.chunk_walk_epoch[vs] = self.perf.chunk_walk_epoch[vs].wrapping_add(1).max(1);
                self.perf.chunk_running[vs] = None;
                self.perf.chunk_idx[vs] = 0;
                self.perf.chunk_pending[vs] = false;
                pin_frame = false;
                if crate::diag::trace_on("tile") {
                    crate::diag::trace(
                        "tile",
                        format!("pin-abandon v={vsub} f={} reason=Froze", self.perf.frame_idx),
                    );
                }
            }
            let pin_started = self.perf.pin[vsub].is_none()
                && !pin_frame
                && interacting
                && chunk_over
                && is_pert
                && reproject.is_none()
                && self.ref_cache[vi].frozen_center.is_some()
                && chunk_range.is_some_and(|[s, e]| s == 0 && e < gpu_iter);
            if pin_started {
                // PIN-START: this frame is a real chunked refresh that cannot complete in one
                // pass (`e < gpu_iter`; a single-pass refresh stays exactly as it always was).
                // Capture the view — this frame's locals ARE the pinned view — commit the first
                // pass's cursor bookkeeping (the interacting chunk block deliberately skipped
                // it), and gate the display on the snapshot `hold_copy` takes this same frame,
                // which still holds the last COMPLETE frame because held frames do not iterate.
                // The frozen latch below is deferred until adoption.
                //
                // Its escape-range reading is therefore NOT the picture on screen: the chunk block
                // counted this frame as a displayed motion preview, which it stops being here.
                self.perf.norm_complete_submit[vs] = false;
                let end = chunk_range.unwrap()[1];
                self.perf.pin[vsub] = Some(PinnedRefresh {
                    center_bf: center_bf.clone(),
                    center,
                    span,
                    magnification,
                    log2mag,
                    rotation: view_rot,
                    values: values_now,
                    upp_l2,
                    eff_iter,
                    gpu_iter,
                    resolution,
                    panel: panel_res,
                    ss,
                    orbit_id: self.ref_cache[vi].orbit_id,
                    orbit_len: self.ref_cache[vi].orbit_len,
                    ref_pt: self.ref_cache[vi].ref_pt.clone(),
                    clamped: ref_clamps(self.ref_cache[vi].partial, self.ref_cache[vi].orbit_len, gpu_iter),
                    started_frame: self.perf.frame_idx,
                    split: 0,
                    split_next: 0,
                    value: value_go,
                });
                bl::emit(vsub, bl::Kind::PinStart, gpu_iter, bl::pack_res(resolution[0], resolution[1]), 0.0);
                bl::emit(vsub, bl::Kind::PinPass, 0, end, 0.0);
                self.perf.chunk_cursor[vs] = end;
                self.perf.chunk_walk_epoch[vs] = self.perf.chunk_walk_epoch[vs].wrapping_add(1).max(1);
                self.perf.chunk_running[vs] = None;
                self.perf.chunk_idx[vs] = 1;
                self.perf.chunk_pending[vs] = true;
                self.perf.chunk_dirty[vsub] = true;
                // The opening pass is in the queue like any pin pass: price it by completion
                // and hold the second pass until it lands (see `Perf::pin_inflight`).
                self.perf.chunk_inflight[vs] = Some((end, chunk_band_of(0) as u8, 0.0, false));
                self.perf.pin_inflight[vs] = self.perf.pin_inflight[vs].saturating_add(1);
                self.perf.pin_reg_pending[vs] = self.perf.pin_reg_pending[vs].saturating_add(1);
                self.perf.pin_dispatch_at[vs] = crate::app_micros();
                self.perf.pin_pass_steps[vs] = self.perf.fe_steps_last[vs];
                self.perf.pin_pass_frame[vs] = self.perf.frame_idx;
                self.perf.pin_pass_gpu_ms[vs] = -1.0;
                // A value refresh's cap starts at its first pass (`value_refresh::Limits::begin`).
                if value_go {
                    let (frame, steps, at) = (self.perf.frame_idx, self.perf.pin_pass_steps[vs], self.perf.pin_dispatch_at[vs]);
                    let px = spx.saturating_mul(u64::from(ss).pow(2));
                    self.perf.value_limits[vsub].begin(frame, steps, px, at);
                }
                // The display gate engages NOW — the early decision could not see a start.
                // `hold_active` was cleared there this frame, so the snapshot is fresh by
                // construction (it must be: this pass is about to compose over the texture).
                // ⭐…and only of a texture KNOWN to hold a picture. The texture here is the last
                // adopted frame (verified by its own reading) or a complete unchunked one; an
                // abandoned walk's residue keeps `hold_active` up and the older snapshot with it.
                // With nothing verified and no snapshot, the display shows this walk live — the
                // cold-start fallback, and the one case a blank can still reach the screen.
                let live_ok = self.perf.content[vs.min(1)].live_verified();
                hold_copy = !self.perf.hold_active[vs] && live_ok;
                if hold_copy {
                    self.perf.content[vs.min(1)].hold_verified = true;
                }
                self.perf.hold_active[vs] = true;
                display_hold = true;
                pin_gate = true;
                if crate::diag::trace_on("tile") {
                    crate::diag::trace(
                        "tile",
                        format!(
                            "pin-start v={vsub} f={} ask={gpu_iter} step0={end} res={}x{} ss={ss} \
                             snapshot={} live_ok={live_ok} hold_ok={}",
                            self.perf.frame_idx,
                            resolution[0],
                            resolution[1],
                            if hold_copy { "fresh" } else { "kept" },
                            self.perf.content[vs.min(1)].hold_verified,
                        ),
                    );
                }
            }
            // ---- SPLIT refresh, commit point (`PinnedRefresh::split`) ----
            // A split pass that really renders (the freeze verdict kept it) advances its pin, or
            // starts one: the first set renders this frame at the live view, which becomes the
            // pin's; the display serves the hold snapshot — taken this same frame, before the pass
            // lands — until every set has run, and the frozen latch below waits for adoption.
            let mut split_started = false;
            if let Some([k, j]) = split_pass.filter(|_| reproject.is_none()) {
                if split_frame {
                    if let Some(p) = self.perf.pin[vsub].as_mut() {
                        p.split_next = j + 1;
                    }
                } else if self.perf.pin[vsub].is_none() {
                    split_started = true;
                    self.perf.norm_complete_submit[vs] = false;
                    self.perf.pin[vsub] = Some(PinnedRefresh {
                        center_bf: center_bf.clone(),
                        center,
                        span,
                        magnification,
                        log2mag,
                        rotation: view_rot,
                        values: values_now,
                        upp_l2,
                        eff_iter,
                        gpu_iter,
                        resolution,
                        panel: panel_res,
                        ss,
                        orbit_id: self.ref_cache[vi].orbit_id,
                        orbit_len: self.ref_cache[vi].orbit_len,
                        ref_pt: self.ref_cache[vi].ref_pt.clone(),
                        clamped: ref_clamps(self.ref_cache[vi].partial, self.ref_cache[vi].orbit_len, gpu_iter),
                        started_frame: self.perf.frame_idx,
                        split: k,
                        split_next: 1,
                        value: false,
                    });
                    self.perf.chunk_dirty[vsub] = true;
                    // The display gate, exactly as a walk's pin-start takes it: a snapshot only of
                    // a texture known to hold a picture (the last live frame, or an adopted split).
                    let live_ok = self.perf.content[vsub].live_verified();
                    hold_copy = !self.perf.hold_active[vs] && live_ok;
                    if hold_copy {
                        self.perf.content[vsub].hold_verified = true;
                    }
                    self.perf.hold_active[vs] = true;
                    display_hold = true;
                    pin_gate = true;
                    bl::emit(vsub, bl::Kind::PinStart, gpu_iter, bl::pack_res(resolution[0], resolution[1]), 0.0);
                }
                bl::emit(vsub, bl::Kind::SplitPass, j, k, 0.0);
                if crate::diag::trace_on("live") {
                    crate::diag::trace(
                        "live",
                        format!(
                            "split v={vsub} f={} pass {j}/{k}{} res={}x{}",
                            self.perf.frame_idx,
                            if split_started { " start" } else { "" },
                            resolution[0],
                            resolution[1],
                        ),
                    );
                }
            }
            // ---- a motion refresh from the second GPU (`motion_worker`, design/multi-gpu-live.md L3) ----
            // Decided here, where this frame's kind is known, and before the snapshot transforms
            // below, which read the frozen bookkeeping it moves. Into the live texture, the frame
            // it shows (or snapshots, at a pin start) becomes the worker's; into the hold, the pin
            // composing underneath carries on. Either way the display reprojects it from its own
            // view, and this device's refresh clock (`local_l2`) does not move.
            let real_frame = reproject.is_none() && !pin_frame && !pin_started && !split_started;
            // On a pin frame the locals describe the pinned view; the live one was saved.
            let l2_now = if pin_frame { live_l2 } else { log2mag };
            if let Some((d, into_hold)) = self.live_take(
                vi,
                interacting,
                l2_now,
                real_frame,
                display_hold,
                hold_copy,
                values_now,
            ) {
                let t = &d.ticket;
                // With stage 3 on it is a picture of the values this frame draws (`takes_values`); off,
                // its values are not followed, as before.
                self.ref_cache[vi].shown_values = self.perf.value_motion.then_some(t.values);
                self.perf.texture_value_pic[vi] = false;
                self.ref_cache[vi].frozen_center = Some(t.center_bf.clone());
                self.ref_cache[vi].frozen_l2 = t.log2mag;
                self.ref_cache[vi].frozen_rot = t.rotation;
                self.ref_cache[vi].direct_view = None;
                self.ref_cache[vi].frozen_at = Some(Instant::now());
                self.ref_cache[vi].frozen_frame = t.frame;
                self.ref_cache[vi].frozen_res = t.res_log2;
                self.ref_cache[vi].frozen_by_worker = true;
                self.perf.hold_jump[vi.min(1)] = false;
                self.perf.content[vsub].note_adopt(crate::app_micros());
                bl::emit(vi, bl::Kind::WorkerFrame, into_hold as u32, 0, 0.0);
                self.uitest_note_worker_frame(vi, t.res);
                if into_hold {
                    self.perf.content[vsub].hold_verified = true;
                    self.perf.hold_view[vs] = self.ref_cache[vi].drawn_view();
                    self.perf.hold_values[vs] = self.perf.value_motion.then_some(t.values);
                    self.perf.hold_value_pic[vs] = None;
                } else {
                    // Complete by construction, and checked to hold a picture on the worker.
                    let ct = &mut self.perf.content[vsub];
                    ct.live_tag = crate::motion_worker::LIVE_TAG_BIT | t.gen;
                    ct.live_complete = true;
                    // Its pixels are wholly the worker's view, which no `pos_sig` of this device
                    // names: name them with the render's own tag (`MandelbrotParams::adopt_stamp`).
                    ct.live_stamp = ct.live_tag;
                    // The GPU ends any walk of its own as it takes the frame in.
                    self.perf.walk_state_gone[vs] = true;
                    if !display_hold {
                        // Nothing gates the display: the texture it reprojects is now whole, and
                        // this frame's transform is taken from the worker frame's view.
                        self.perf.chunk_dirty[vsub] = false;
                        let px = fractadyne_core::ref_offset_mantissa(&center_bf[0], &t.center_bf[0], delta_exp, precision)
                            / span_mantissa.x;
                        let py = fractadyne_core::ref_offset_mantissa(&center_bf[1], &t.center_bf[1], delta_exp, precision)
                            / span_mantissa.y;
                        let ([ox, oy, scale], turn) =
                            self.hold_transform_for(vi, t.log2mag - log2mag, (px, py), t.rotation, false);
                        reproject_scale = scale;
                        reproject_turn = turn;
                        reproject = Some([ox, oy]);
                    }
                }
                if crate::diag::trace_on("live") {
                    crate::diag::trace(
                        "live",
                        format!(
                            "worker v={vi} f={} adopt frame of f{} into the {} ({:.0} ms old, lag {:.2} oct, {}x{})",
                            self.perf.frame_idx,
                            t.frame,
                            if into_hold { "hold" } else { "live texture" },
                            t.at.elapsed().as_secs_f64() * 1000.0,
                            log2mag - t.log2mag,
                            t.res[0],
                            t.res[1],
                        ),
                    );
                }
                // ⭐ITS PALETTE RANGE. The window's normalization learns the escape range from its OWN
                // passes; while the worker supplies the frames on screen the window's refreshes are
                // superseded before they complete, and the range stayed where the zoom began — on a
                // user's dive it read 63..552 for 87 s while the picture's escapes rose past 1778
                // (2026-10-18), every pixel above the window's top: flat, low contrast. So the
                // frame's own range is a reading — complete, and of the view (`norm_sig_submit`) — and
                // a frame going into the hold is seen under its own map: the hold's map stays frozen
                // against the walk composing underneath (U43), but this IS the picture shown.
                if let Some((mn, mx)) = d.esc_range {
                    use std::sync::atomic::Ordering::SeqCst;
                    let vb = vi.min(1);
                    // ⭐…WITH ITS HISTOGRAM, so the palette's top is taken from where this frame's
                    // picture escapes, as for the window's own frames (`norm_palette_top`). Without
                    // it every worker reading fell back to the frame's maximum, which the worker's
                    // full walks put at the ask beside a minibrot: 106 of 253 readings on the
                    // 2026-10-25 path, every one past 2^93.
                    if let Ok(mut h) = self.perf.norm_hist_sink[vb].lock() {
                        *h = d.esc_hist.clone();
                    }
                    self.perf.norm_sink[vb].store((u64::from(mn.to_bits()) << 32) | u64::from(mx.to_bits()), SeqCst);
                    self.perf.norm_complete_sink[vb].store(true, SeqCst);
                    self.perf.norm_sig_sink[vb].store(self.perf.norm_sig_submit[vb], SeqCst);
                    let top = norm_palette_top(mn, mx, d.esc_hist.as_ref(), crate::tunables::cost().norm_top_quantile);
                    if into_hold && top > mn && self.live_norm_window(vi).is_some() {
                        self.perf.hold_norm[vb] = Some((Some((mn, top)), self.norm_user_sig()));
                    }
                    if into_hold {
                        self.perf.hold_aa[vb] = Some(1);
                    }
                }
                let stamp = if into_hold { 0 } else { self.perf.content[vsub].live_stamp };
                worker_adopt = Some((d.frame, into_hold, stamp));
            }
            // Present-gate snapshot transform: captured ONCE from the same math as the freeze —
            // the snapshot holds the frame `drawn_view` still describes at this instant, and
            // the very next block overwrites that bookkeeping with the current view. The view is
            // static while gated (interaction breaks the gate), so the stored transform stays
            // valid for the whole composition.
            if hold_copy {
                let (held, span) = (self.ref_cache[vi].drawn_view(), (span_mantissa.x, span_mantissa.y));
                (self.perf.hold_uv[vs], self.perf.hold_turn[vs]) =
                    self.place_held(vi, held.as_ref(), &center_bf, log2mag, delta_exp, span, precision, false);
                self.perf.hold_view[vs] = held;
                // …and whose values it is, before the latch below names the texture's new ones.
                self.perf.hold_values[vs] = self.ref_cache[vi].shown_values;
                self.perf.hold_value_pic[vs] = self.perf.texture_value_pic[vi].then_some(self.perf.frame_idx);
            }
            // While a PIN (or its dirty residue) gates the display, the snapshot transform is
            // recomputed EVERY frame against the LIVE view — the frozen bookkeeping still
            // describes the snapshot's content precisely because the pin defers the latch below.
            // (The settled gate must capture once for the opposite reason: its compose iterate
            // overwrites `frozen_center` on its very first frame.) On pin frames the frame locals
            // describe the PINNED view, so the live values saved in the pre-step are used.
            if pin_gate && !hold_copy {
                let l2 = if pin_frame { live_l2 } else { log2mag };
                let cbf = live_center_bf.as_ref().unwrap_or(&center_bf);
                let (de, span, prec) = if pin_frame {
                    (live_de, (live_smx, live_smy), live_prec)
                } else {
                    (delta_exp, (span_mantissa.x, span_mantissa.y), precision)
                };
                let held = self.ref_cache[vi].drawn_view();
                (self.perf.hold_uv[vs], self.perf.hold_turn[vs]) =
                    self.place_held(vi, held.as_ref(), cbf, l2, de, span, prec, false);
            }
            // When this frame will actually re-iterate (not a freeze/pan reprojection), remember the
            // view it renders — the next freeze reprojects the resulting texture relative to it —
            // and WHEN, so the reuse-hold's time floor can age it (see `REFRESH_MAX_SECS`).
            // ⚠NOT on pin frames: the pin's passes compose a texture that is not yet complete —
            // the latch is DEFERRED to adoption (the §10 requirement: a partial refresh can never
            // become the held frame).
            if reproject.is_none() && !pin_frame && !pin_started && !split_started {
                // Gate observability (design/mode2-chunking.md §11, asserted by `--motiontest`):
                // DURING INTERACTION at a chunked view, count whether the texture this latch
                // adopts is COMPLETE. A chunked motion frame that latches with its range short of
                // the ask is the §9/§10 regression in one number — the partial frame becomes the
                // frozen texture and is reprojected as if it were real detail ("the interior
                // regions look mostly like noise"). Scoped to frames that had frozen content to
                // replace: a cold view latching its first (partial) frame is showing the best it
                // has, not discarding better. Settled progressions latch per pass by design (the
                // §11 recorded residual), so settled frames are deliberately not counted.
                if interacting && chunk_over && self.ref_cache[vi].frozen_center.is_some() {
                    let partial = chunk_range.is_some_and(|[_, e]| e < gpu_iter);
                    let ctr = if partial {
                        &mut self.perf.adopt_partial[vi]
                    } else {
                        &mut self.perf.adopt_complete[vi]
                    };
                    *ctr = ctr.wrapping_add(1);
                    if crate::diag::trace_on("tile") {
                        crate::diag::trace(
                            "tile",
                            format!(
                                "adopt v={vi} f={} partial={partial} range={chunk_range:?} \
                                 ask={gpu_iter}",
                                self.perf.frame_idx
                            ),
                        );
                    }
                }
                self.ref_cache[vi].shown_values = Some(values_now);
                self.perf.texture_value_pic[vi] = false;
                self.ref_cache[vi].frozen_center = Some(center_bf.clone());
                self.ref_cache[vi].frozen_l2 = log2mag;
                self.ref_cache[vi].frozen_rot = view_rot;
                self.ref_cache[vi].direct_view = None;
                self.ref_cache[vi].frozen_upp_l2 = upp_l2;
                self.ref_cache[vi].frozen_at = Some(Instant::now());
                self.ref_cache[vi].frozen_frame = self.perf.frame_idx;
                self.ref_cache[vi].frozen_res =
                    ((resolution[0] * ss.max(1)) as f64 / panel_res[0].max(1) as f64).log2();
                self.ref_cache[vi].frozen_by_worker = false;
                self.ref_cache[vi].local_l2 = log2mag;
                self.ref_cache[vi].local_at = Some(Instant::now());
                self.perf.hold_jump[vi.min(1)] = false;
                // A real latch re-synchronizes the frozen bookkeeping with the texture this frame
                // renders — any pin residue is settled (e.g. the un-chunked handoff's complete
                // render, or a cold view's honest first frame).
                self.perf.chunk_dirty[vsub] = false;
            }
            // δ = center − reference, carried as a mantissa scaled by 2^-delta_exp (O(1) in df32 at
            // any depth; the GPU re-applies the exponent). Skipped during a cold-start hold — no
            // reference yet, so this frame is a reprojection freeze and ref_offset stays ZERO/unused.
            if let Some(rp) = self.ref_cache[vi].ref_pt.as_ref() {
                let dx = fractadyne_core::ref_offset_mantissa(&center_bf[0], &rp[0], delta_exp, precision);
                let dy = fractadyne_core::ref_offset_mantissa(&center_bf[1], &rp[1], delta_exp, precision);
                ref_offset = RefOffset::from_df32(dx, dy);
            }
            // Series approximation travels with the reference (computed off-thread); read it back —
            // the one decided above for the series-collapse check (`live_series`).
            sa = series;
            // BLA tree, cached per reference: reused across frames (and pans — the conservative
            // `dc_max` is offset-independent) and rebuilt only when the orbit changes or the view
            // zooms out enough to need a larger `dc_max`. Removes the ~20 ms/frame rebuild while
            // never reusing a tree whose validity radii are too optimistic for the current view.
            if self.bla_eligible(mode, julia) {
                let oid = self.ref_cache[vi].orbit_id;
                let dc_max = Self::bla_dc_max(span_mantissa, delta_exp);
                let need_log2 = dc_max.log2();
                // Stripe and orbit-trap bake a live coloring param into their
                // aggregate lane — the stripe frequency, and the trap type — so a change to that
                // slider stales the tree (unlike TIA, whose aggregate is reference-intrinsic). Rebuild
                // when an accumulated statistic's param drifts; cheap (~20 ms, off the deep-zoom hot
                // path).
                let aux_stale = aux_lanes_stale(
                    self.coloring.orbit_stats(mode),
                    self.bla_lane_freq() as f32,
                    self.bla_tail_alpha(),
                    self.coloring.trap(),
                    &self.ref_cache[vi],
                );
                let vc = &self.ref_cache[vi];
                // Rebuild the GEOMETRY if the orbit changed or the current view needs a bigger dc_max
                // than the cached tree was built for (tiny epsilon guards float noise). A pure aux
                // change (only a coloring param moved) is handled by the cheap patch below instead.
                let geometry_stale = vc.bla_id != oid || need_log2 > vc.bla_dc_max_log2 + 1.0e-6;
                if geometry_stale {
                    let orbit = self.ref_cache[vi].orbit.clone();
                    // Build with 2× headroom (dc_max·2 ⇒ +1 in log2) so continuous zoom-out doesn't
                    // rebuild every frame; still valid (a larger dc_max only shrinks skip radii).
                    let build_dc = dc_max.mul_pow2(1.0);
                    let built = self.build_bla(&orbit, build_dc);
                    let (tail, lane) = (self.bla_tail_alpha(), self.bla_lane_freq());
                    let vc = &mut self.ref_cache[vi];
                    vc.bla = built.unwrap_or_else(|| std::sync::Arc::new(Vec::new()));
                    vc.bla_id = oid;
                    vc.bla_dc_max_log2 = build_dc.log2();
                    vc.bla_stripe_freq = lane;
                    vc.bla_stripe_tail = tail;
                    vc.bla_trap = Some(self.coloring.trap());
                } else if aux_stale && !self.ref_cache[vi].bla.is_empty() {
                    // ⭐Only a coloring param (stripe frequency / trap type) moved and the cached
                    // geometry is still valid: patch just the aggregate lanes in place rather than
                    // rebuilding the whole tree. The aggregates fold independently of the geometry
                    // and `dc_max` (see `bla_merge`), so this is BYTE-IDENTICAL to a full rebuild
                    // with the new params — while skipping every per-node FloatExp geometry op, the
                    // part that dominates a deep build (bla ms 163 → a handful at 1e148).
                    let orbit = self.ref_cache[vi].orbit.clone();
                    let aux = aux_agg_from_orbit(
                        &orbit,
                        self.bla_lane_freq(),
                        self.bla_tail_alpha(),
                        self.coloring.trap(),
                        self.coloring.outline_for(self.coloring.trap()),
                        fractadyne_core::formula::power(self.fractal.formula_id()),
                    );
                    let vc = &mut self.ref_cache[vi];
                    let mut buf = (*vc.bla).clone();
                    fractadyne_core::apply_bla_aux(&mut buf, &orbit, aux.clone());
                    vc.bla = std::sync::Arc::new(buf);
                    vc.bla_stripe_freq = aux.stripe_freq;
                    vc.bla_stripe_tail = aux.stripe_tail_alpha;
                    vc.bla_trap = Some(self.coloring.trap());
                }
                let vc = &self.ref_cache[vi];
                // INSTRUMENT: withhold the tree for the armed number of frames after a mode
                // switch, so the dispatch runs at full nominal cost exactly as it does when a
                // reference is replaced across the crossover. The tree itself is left intact and
                // cached — this suppresses its USE, so nothing has to be rebuilt afterwards and the
                // frames either side are otherwise unchanged.
                let suppressed = self.perf.frame_idx < self.perf.bla_suppress_until[vidx];
                if !vc.bla.is_empty() && !suppressed {
                    bla = vc.bla.clone();
                    bla_on = 1;
                }
            }
        }
        // ---- a DIRECT view's half of the same records ----
        // A direct view holds its last picture while it walks (`decide::decide_present`), and none of
        // the section above runs for it: its snapshot was displayed by the last DEEP hold's
        // transform, so after a jump between two deep views Home was drawn 8 times too large
        // until each of its walks ended (2026-11-29; PLUTO's RTX 3070, and any card whose Home takes
        // several passes). In the section's own order: the snapshot's place first, from the view
        // that drew it, then this frame's view, since its pass draws over that.
        // ⭐A snapshot KEPT while the view moved is placed again, from its own view, and stands across
        // a jump: a still view moves by nothing else, and the frames drawn under the hold since the
        // last jump had ended that one. Undone to Home part-way through another view, Home's own
        // picture stayed where it had been for that view.
        if mode.is_direct() {
            let drawn = self.ref_cache[vi].drawn_view();
            let here = Some(crate::DrawnView { center: center_bf.clone(), l2: log2mag, rot: view_rot });
            let moved = display_hold && !hold_copy && drawn != here;
            if hold_copy {
                self.perf.hold_view[vs] = drawn;
                self.perf.hold_values[vs] = self.ref_cache[vi].shown_values;
                self.perf.hold_value_pic[vs] = self.perf.texture_value_pic[vi].then_some(self.perf.frame_idx);
            } else if moved {
                self.perf.hold_jump[vi.min(1)] = true;
            }
            if hold_copy || moved {
                let (held, span) = (self.perf.hold_view[vs].clone(), (span_mantissa.x, span_mantissa.y));
                (self.perf.hold_uv[vs], self.perf.hold_turn[vs]) =
                    self.place_held(vi, held.as_ref(), &center_bf, log2mag, delta_exp, span, precision, true);
            }
            // (A settle grid's zero-area hold draws nothing.)
            if tile.is_none_or(|r| r[2] > 0 && r[3] > 0) {
                self.ref_cache[vi].direct_view = here;
                self.ref_cache[vi].shown_values = Some(values_now);
                self.perf.texture_value_pic[vi] = false;
                self.perf.hold_jump[vi.min(1)] = false;
            }
        }

        let cxh = cx as f32;
        let cyh = cy as f32;
        let center_df = [cxh, cyh, (cx - cxh as f64) as f32, (cy - cyh as f64) as f32];
        let (jcx, jcy) = self.julia_c;
        let jcxh = jcx as f32;
        let jcyh = jcy as f32;
        let julia_c = [jcxh, jcyh, (jcx - jcxh as f64) as f32, (jcy - jcyh as f64) as f32];

        if view_id == 0 {
            self.perf.last_mode = mode.to_u32();
            self.perf.last_eff_iter = gpu_iter; // iterations actually rendered this frame
            self.perf.last_precision = precision;
            self.perf.last_orbit_len = self.ref_cache[vi].orbit_len;
            self.perf.last_sa_skip = sa.skip;
        }

        // A COMPLETE single-pass refresh that really dispatches (a changed key; an unchanged one is
        // deduped and times nothing): its reading, matched on this frame and this step count —
        // the same count `bp_finish_params` sends with the pass — prices the live-refresh gate
        // (`Perf::note_refresh_reading`). Settled frames count too: the view a glide starts from
        // has usually just rendered one. So does a chunk walk that completes in its FIRST pass,
        // whose pass carries the same count. ⚠`key_changed` is (ss, resolution, reference) only: a
        // glide at a fixed size re-iterates a new VIEW every frame with it false, so a live frame —
        // a moving view by construction — counts on its own (priced frames went unpriced for want
        // of it, and the price expired under them).
        // A SPLIT pass counts too: one set's share of the steps, at the whole frame's density (its
        // tiles are spread over the frame), so it prices the frame per step exactly as a single
        // pass does.
        let one_pass = chunk_range.is_none_or(|[s, e]| s == 0 && e >= gpu_iter);
        if one_pass && tile.is_none() && !will_reproject && (key_changed || live_refresh) {
            let steps = match chunk_range {
                Some([s, e]) => full_pass_steps(spx, ss, e.saturating_sub(s), 1),
                None => full_pass_steps(spx, ss, gpu_iter, split_pass.map_or(1, |[k, _]| k)),
            };
            let at = crate::PriceView {
                mode: mode as u32,
                nav: self.perf.nav_epoch,
                l2: log2mag,
                px: spx.saturating_mul((ss as u64).saturating_mul(ss as u64)),
            };
            self.perf.record_full_pass(vs.min(1), self.perf.frame_idx, steps, at);
        }

        let mut params = self.bp_finish_params(
            center_df,
            julia_c,
            span_mantissa,
            delta_exp,
            lut,
            lut_smooth,
            sa,
            bla,
            bla_on,
            ref_offset,
            reproject,
            reproject_scale,
            reproject_turn,
            view_rot,
            mode,
            fractal,
            julia,
            eff_iter,
            gpu_iter,
            interacting,
            will_reproject,
            key_changed,
            resolution.get(),
            ss,
            spx,
            tdr_steps,
            tile,
            chunk_range,
            chunk_idx,
            aa_filter,
            hold_copy,
            display_hold,
            view_id,
            pos_sig,
            vi,
            vs,
            vidx,
            vsub,
            pin_frame,
            split_pass.filter(|_| chunk_range.is_none() && tile.is_none()).unwrap_or([0, 0]),
            chunk_pass || tile_work,
            pw,
        );
        // The panel the color pass fills, not this frame's (possibly motion-shrunk) iteration
        // size: the stored distance estimate is per texel, and the color pass reads it per PANEL
        // pixel from this, so Distance colors and the glow do not move with the motion
        // resolution or the anti-aliasing level.
        params.display_res = panel_res;
        // The worker's frame for this frame, and its next motion refresh (`motion_worker`).
        if let Some((g, hold, stamp)) = worker_adopt {
            params.adopt = Some(g);
            params.adopt_hold = hold;
            params.adopt_stamp = stamp;
            // Taken into the live texture, it is drawn as a worker frame in the hold is, point-sampled:
            // the box this frame's decision sized was for the window's own pass, not this picture.
            if !hold {
                params.aa_filter = 1;
                self.perf.shown_aa[vs] = Some(1);
            }
        }
        if vi == 0 {
            let real = !caller_pan
                && !mode.is_direct()
                && self.ref_cache[vi].ref_pt.is_some()
                && !self.ref_cache[vi].partial;
            // A pin frame renders the pinned view: the worker is aimed at the live one.
            let aim = live_center_bf.as_ref().filter(|_| pin_frame).map(|c| crate::motion_worker::LiveAim {
                center_bf: c.clone(),
                log2mag: live_l2,
                delta_exp: live_de,
                span: fractadyne_core::SpanMantissa::new(live_smx, live_smy),
                precision: live_prec,
            });
            self.live_offer(
                &params,
                interacting,
                real,
                &center_bf,
                log2mag,
                aim,
                panel_res,
                values_now,
            );
        }
        // A frame that draws a trap shape above the base needs the iterate pipelines of its tier: have
        // them ready here, timed, rather than built in the paint callback, whose stall guards read a
        // cold compile's seconds as a GPU pass (a shot on the RTX 3080, 2026-11-24: 8.4 s, the dead-man
        // and the budget-blind tripwire). A custom formula's own pair is built with it there.
        let tier = params.trap_tier();
        // A view with an outline (F4 part 4) has its tier's pipelines built on a worker before a frame
        // draws it; after the first call this reads a flag.
        if self.coloring.trap_outline.is_some() {
            if let Some(rs) = self.render_state.as_ref() {
                fractadyne_gpu::warm_trap_outline(rs);
            }
        }
        // ...and so does one whose inside is colored by the period, those with its walk (D3).
        // ...and so does one colored by the orbit's shape, those with it (F3), and one with masses,
        // those with their term.
        let walk = params.period_walk();
        let shape = params.shape_pipelines();
        let masses = params.mass_term();
        if (tier != fractadyne_gpu::TrapTier::Base || walk || shape || masses.on())
            && fractal != FractalKind::Custom
        {
            if let Some(rs) = self.render_state.as_ref() {
                let t = std::time::Instant::now();
                if fractadyne_gpu::prepare_trap_shapes_now(rs, tier, walk, shape, masses) {
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    self.perf.ui_compile_ms += ms;
                    crate::diag::log_line(
                        "trap",
                        &format!("the trap shapes' or the period's pipelines ready on the UI thread after {ms:.0} ms (not priced as GPU work)"),
                    );
                }
                // A shallow frame with mirrors or lenses builds with their hop alone; their deep step's
                // pipelines, long to build, are built meanwhile on a worker (design/optics.md §15).
                if masses.hop() {
                    fractadyne_gpu::warm_optics(rs, tier, walk, shape);
                }
            }
        }
        // ...and so does a trap frame's walk, its passes' own pipelines (the live half of the trap
        // windows, 2026-12-08), built by the start-up's worker unless this frame is sooner.
        if params.chunk_range.is_some() && params.trap_walks() {
            if let Some(rs) = self.render_state.as_ref() {
                let t = std::time::Instant::now();
                if fractadyne_gpu::prepare_trap_walk_now(rs, tier, params.mode == 2, masses) {
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    self.perf.ui_compile_ms += ms;
                    crate::diag::log_line(
                        "trap",
                        &format!("the trap walk's pipelines ready on the UI thread after {ms:.0} ms (not priced as GPU work)"),
                    );
                }
            }
        } else if params.chunk_range.is_some() && masses.on() {
            // ...and a walk with masses but no trap, their term's own chunk pass (design/masses.md
            // §14), built the first time one walks.
            if let Some(rs) = self.render_state.as_ref() {
                let t = std::time::Instant::now();
                if fractadyne_gpu::prepare_masses_chunk_now(rs, params.mode == 2, masses) {
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    self.perf.ui_compile_ms += ms;
                    crate::diag::log_line(
                        "trap",
                        &format!("the masses' chunk pipeline ready on the UI thread after {ms:.0} ms (not priced as GPU work)"),
                    );
                }
            }
        }
        params
    }
}

// ================================================================================================
// Pure frame-controller functions + their property tests (extracted so they can be
// tested without an app; each test module sits beside its subject)
// ================================================================================================

/// The LIVE pixel iteration count for a frame — THE single source of truth for both the dispatch
/// (`gpu_iter`) and the boost probe's staleness gate (`budget_now`). These used to be two copies
/// of the same formula in one function, and the A1 comment warned that changing one without the
/// other silently discards every maxiter-counter reading as stale (the armed value no longer
/// matches) and freezes the adaptive boost. Now they cannot drift.
///
/// `explicit` (auto-iter OFF) is an instruction, not a request: the user's Iterations box and a
/// tour keyframe's `max_iter` both mean THIS count — no depth cap, no boost multiplier. This was
/// A1's remaining half ("an explicit iteration count is silently overridden": 10,000,000 in the
/// UI rendered as `iter 82,741`). It could not ship before v0.2.40-beta.49/50 because an honored
/// count raises the reference ask past `LIVE_REF_CAP`, where the old freeze guard refused the
/// build and pixels stayed clamped short (the measured 1e61 42.1% → 100% black regression);
/// freeze guard v2 installs long partials, so an explicit ask can actually be served. In auto
/// mode nothing changes: the zoom-appropriate cap × the adaptive boost, exactly as before.
pub(crate) fn live_iter_budget(eff_iter: u32, log2mag: f64, boost: f64, explicit: bool) -> u32 {
    let capped = eff_iter.min(crate::MAX_ITER_LIMIT);
    if explicit {
        return capped;
    }
    capped.min(((zoom_iter_cap(log2mag).max(256) as f64) * boost) as u32)
}

/// Is the view's cached reference evidence for the iteration climb's seed
/// (`decide::IterInputs::ref_escaped`)? Only an INSTALLED reference (`ref_pt`), on a PERTURBATION
/// view, whose orbit ended on its own. `invalidate_refs` drops `ref_pt` when the view is replaced but
/// leaves the orbit's length and tail in the cache, and a direct view renders without a reference at
/// all, so either way the cache describes somewhere else. Measured 2026-10-26: a Home reached from
/// 2^1663 ran at 116,901 iterations (that reference's length) instead of 2,000, and the user's Home,
/// reached from an unusable view at 2^1214, at 6,330 — which the next 100× click carried as ×3.2.
pub(crate) fn seed_evidence(perturbation: bool, installed: bool, partial: bool, escaped: bool) -> bool {
    perturbation && installed && !partial && escaped
}

/// The adaptive-boost value that makes `zoom_iter_cap × boost` reach the reference-orbit length —
/// the per-location budget SEED (see the "seed the boost from the reference" block in
/// `build_params`). `zoom_iter_cap` is a straight line in depth and badly under-budgets hard fields
/// (a minibrot at any depth needs far more than 256/octave, which is the very reason tour keyframes
/// carry explicit budgets); the reference orbit we already built for a settled view is instead a
/// direct estimate of the iterations pixels here need, because no pixel can outrun the orbit.
///
/// Clamped to `[1.0, ITER_BOOST_MAX]`: it is a floor, never lowering the boost the climb has
/// reached, and never past the ceiling the climb itself respects. `ref_len` is in SAMPLES
/// (`iters + 1`); the off-by-one is immaterial to a boost seed. A non-positive or non-finite
/// `zoom_cap` (never produced by `zoom_iter_cap`, which floors at 256) yields no seed.
///
/// ⛔⛔**ONLY AN ESCAPED ORBIT'S LENGTH IS EVIDENCE.** "No pixel can outrun the orbit" holds only
/// when the orbit ENDED ON ITS OWN. A reference whose center never escapes stops at the length we
/// ASKED for — `ref_build_iter = gpu_iter.max(eff_iter) + 32·256` — so its length measures the
/// budget, not the location, and seeding from it is a loop: a big budget builds a long reference,
/// which seeds a big budget. Verified 2026-09-17 on `--uitest` step 30, the canonical Seahorse
/// landmark (a near-Misiurewicz point, so the orbit does NOT escape) at **1e6×**: the budget
/// settled at **1,004,384** against a reference of **1,012,577** — the two agreeing to 1% IS the
/// bug — where **5,000** iterations renders a pixel-identical picture. The live view paid ~140×
/// the work and showed a flat frame while it ground through it (the offline render of that frame
/// takes 139 s at 640×400; at 5,000 it takes 0.2 s).
///
/// ⭐The motivating case is untouched because it escapes: the 6.3e63× spar's reference **escapes at
/// 256,753**, which genuinely is "what pixels here need", and still seeds. A non-escaping deep
/// view simply climbs the ordinary ×2.5 probe instead — two steps from a 48k cap to 256k — under
/// the measured capped-fraction loop that owns termination.
pub(crate) fn boost_seed_from_reference(ref_len: u32, zoom_cap: f64, escaped: bool) -> f64 {
    if !escaped || !(zoom_cap > 0.0) {
        return 1.0;
    }
    (ref_len as f64 / zoom_cap).clamp(1.0, crate::ITER_BOOST_MAX)
}

/// A PINNED REFRESH (option C, design/mode2-chunking.md §10-§11): one refresh of a chunked view,
/// spread across frames at the view captured when the refresh came due, while the display keeps
/// reprojecting the previous COMPLETE frozen texture. Everything a resumed pass depends on is
/// captured here, because the resume contract is absolute: pass k+1 may only ever run against the
/// exact view, ask, geometry and reference that pass k stored its state under.
///
/// The progression's cursor deliberately lives where it always did (`Perf::chunk_cursor` /
/// `chunk_idx`) — the pin only stops the interacting reset from firing, which is the entire
/// mechanical fix for the §9 motion regression.
#[derive(Clone)]
pub(crate) struct PinnedRefresh {
    pub(crate) center_bf: [fractadyne_core::BigFloat; 2],
    pub(crate) center: (f64, f64),
    pub(crate) span: (fractadyne_core::FloatExp, fractadyne_core::FloatExp),
    pub(crate) magnification: f64,
    pub(crate) log2mag: f64,
    /// The view's rotation its passes render at (design/view-rotation.md): a turn stops it
    /// ([`PinStop::Turn`]), and an adopted pin's frame is held at this angle (`RefCache::frozen_rot`).
    pub(crate) rotation: f64,
    /// The custom formula's values its first pass drew. ⛔The walk's identity has the values, but a
    /// pin skips its test, so a pass on others would go on from this one's state
    /// (`value_refresh`). Only recorded so far.
    pub(crate) values: u64,
    /// A VALUE REFRESH (stage 3): started because the picture on screen was not of the values the
    /// view draws (`value_refresh::wants_picture`). Only these are held to stage 3's limits.
    pub(crate) value: bool,
    pub(crate) upp_l2: f64,
    /// The caller's iteration appetite at pin time (substituted as the frame's `eff_iter`).
    pub(crate) eff_iter: u32,
    /// The derived ask every pass targets — completion is `chunk_cursor >= gpu_iter`.
    pub(crate) gpu_iter: u32,
    /// FINAL iterate geometry (post motion-scale), not the panel size — the one every pass of the
    /// pin's walk renders, so its identity does not move (`frame_plan::Resolution`).
    pub(crate) resolution: Resolution,
    /// The panel-size PARAM at pin time: a resize re-scales everything downstream, so it abandons.
    pub(crate) panel: [u32; 2],
    pub(crate) ss: u32,
    /// Reference identity at pin time. Any change (install, extension) abandons: a pass must
    /// never resume `ref_n` against a different orbit than the one that stored it (the §8 hazard).
    pub(crate) orbit_id: u64,
    pub(crate) orbit_len: u32,
    /// The reference POINT at pin time. An install that keeps the point and only EXTENDS the orbit
    /// (or re-installs it with fresh tables) leaves every stored `ref_n` valid — bignum iteration
    /// is deterministic, so the new orbit's prefix IS the old orbit — and such a pin continues
    /// instead of abandoning (`pin_verdict`, `same_point`). A different point is another orbit
    /// and still abandons.
    pub(crate) ref_pt: Option<[fractadyne_core::BigFloat; 2]>,
    /// Its reference was truncated short of its ask when it started (`ref_clamps`): its pixels
    /// stop at the reference's end, so an interior pixel may be the cut-off rather than the set.
    pub(crate) clamped: bool,
    pub(crate) started_frame: u64,
    /// ⭐A SPLIT live refresh (`LiveRefresh::Split`, 0.3.0-beta.3) when > 1: this many checkerboard
    /// passes of the WHOLE ask, one per frame (`MandelbrotParams::split`), each an even share of the
    /// frame's cost; 0 = a chunked walk, as before. Its progress is `split_next` passes dispatched —
    /// not the chunk cursor — and it is complete by construction when every set has run: each pixel
    /// ran the full ask in its pass, exactly as in a single live pass.
    pub(crate) split: u32,
    pub(crate) split_next: u32,
}

/// Is `res` the reference already installed in `vc` — same point, same length and completeness,
/// same tables, and no more precise than what is there? Installing it would change nothing the
/// shader reads and would still bump `orbit_id` (abandoning any pinned refresh) and re-upload the
/// orbit. `bla_dc_max_log2` compares `-inf` to `-inf` as equal (no tree on either side); a NaN
/// never compares equal, which errs toward installing.
/// ⭐A REACTIVE BUILD OVERTAKEN WHILE IT RAN (2026-10-17): the stale-clobber guard's same-length
/// case (`install_recompute_now` drops an older result only when it is also SHORTER). In a deep
/// 4× glide the reactive build is spawned as the BLA's lag passes 1.1, sized for the view at that
/// moment, and runs ~0.3 s at 2^280 while the view moves ~0.75 octaves; meanwhile the lookahead
/// installs a slot at lag ~0.9. The reactive result then landed on top of it at lag ~1.86, past
/// `DEEP_LAG_HOLD`: every frame froze, the running pin was abandoned (`Froze`), and the lag spawned
/// the next such build — measured on the (49,3) spiral at 2^277–2^280, 16–18 frozen frames after
/// each install, the picture on screen up to 1.9 octaves behind the view.
///
/// Dropped when it is OLDER than the installed reference (`older`: spawned before it was installed),
/// of the same point and tables, carries nothing the installed one lacks (`carries_more`: a longer
/// or more precise orbit, or a complete one where the installed is partial), and the installed BLA
/// fits the view NOW better: a fresh BLA sits at lag 1 (built with one octave of headroom), so the
/// one nearer 1 serves the view. Measured against the view, not "deeper is better", so a zoom-out's
/// shallower build still lands.
pub(crate) fn reactive_build_overtaken(
    older: bool,
    same_point: bool,
    carries_more: bool,
    installed_lag: f64,
    arriving_lag: f64,
) -> bool {
    older
        && same_point
        && !carries_more
        && installed_lag.is_finite()
        && arriving_lag.is_finite()
        && (installed_lag - 1.0).abs() < (arriving_lag - 1.0).abs()
}

#[cfg(test)]
#[path = "../tests/unit/render/overtaken_tests.rs"]
mod overtaken_tests;

fn same_reference(vc: &crate::RefCache, res: &RecomputeResult, orbit_stats: crate::StatSet) -> bool {
    vc.ref_pt.as_ref() == Some(&res.rp)
        // ⛔A custom formula's values are another orbit, though they leave the point and often the
        // length as they were. Until `VALUE_REFRESH` a change of them always dropped the reference
        // first.
        && vc.ref_values == res.custom
        && vc.orbit_len == res.orbit_len
        && vc.partial == res.partial
        && vc.orbit_prec >= res.prec
        && vc.bla_dc_max_log2 == res.bla_dc_max_log2
        && same_aux_lanes(
            orbit_stats,
            (vc.bla_stripe_freq, vc.bla_stripe_tail),
            vc.bla_trap,
            (res.bla_stripe_freq, res.bla_stripe_tail),
            res.bla_trap,
        )
}

/// Whether two BLA trees' aggregate lanes agree for a frame that accumulates `orbit_stats`: the
/// stripe frequency each was built with while the stripe is accumulated, the trap shape while the
/// trap is. A lane nothing reads cannot make two trees differ (B2; the triangle-inequality lane is the
/// reference's own and never differs).
pub(crate) fn same_aux_lanes(
    orbit_stats: crate::StatSet,
    a_stripe: (f64, f64),
    a_trap: Option<crate::Trap>,
    b_stripe: (f64, f64),
    b_trap: crate::Trap,
) -> bool {
    // The stripe's lanes carry the orbit's shape's sums when it is accumulated (F3).
    let lane = orbit_stats.has(crate::Stat::Stripe) || orbit_stats.has(crate::Stat::Shape);
    (!lane || a_stripe == b_stripe)
        && (!orbit_stats.has(crate::Stat::Trap) || a_trap == Some(b_trap))
}

/// The coloring's part of what an iteration's output depends on (`settings_hash`): the set it
/// accumulates and the parameters of the statistics in it, as the GPU `IterKey` keys them. Not the
/// method on screen, which only the color pass reads.
pub(crate) fn iter_coloring_hash(
    orbit_stats: crate::StatSet,
    stripe_freq: f32,
    stripe_tail: bool,
    stripe_tail_len: u32,
    trap: crate::Trap,
    h: &mut impl std::hash::Hasher,
) {
    use std::hash::Hash;
    orbit_stats.hash(h);
    // The stripe's parameters, or the orbit's shape's on the same lane (F3: its kind as the lane
    // parameter, `bla_lane_freq`, and its tail).
    if orbit_stats.has(crate::Stat::Stripe) || orbit_stats.has(crate::Stat::Shape) {
        stripe_freq.to_bits().hash(h);
        stripe_tail.hash(h);
        stripe_tail_len.hash(h);
    }
    if orbit_stats.has(crate::Stat::Trap) {
        trap.key_bits().hash(h);
    }
}

/// Whether view cache `vc`'s BLA tree was built for other parameters than the live ones of a
/// statistic the frame accumulates (the stripe frequency, the trap shape): then its aggregate lanes
/// must be patched or the tree withheld.
pub(crate) fn aux_lanes_stale(
    orbit_stats: crate::StatSet,
    stripe_freq: f32,
    stripe_tail_alpha: f64,
    trap: crate::Trap,
    vc: &crate::RefCache,
) -> bool {
    ((orbit_stats.has(crate::Stat::Stripe) || orbit_stats.has(crate::Stat::Shape))
        && ((stripe_freq as f64 - vc.bla_stripe_freq).abs() > 1.0e-9 || stripe_tail_alpha != vc.bla_stripe_tail))
        || (orbit_stats.has(crate::Stat::Trap) && Some(trap) != vc.bla_trap)
}

/// The per-frame inputs `pin_verdict` decides on — plain copyable data so the decision table is a
/// pure function with its own tests (`mod pin_policy`), not an untested inline comparison.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PinInputs {
    pub(crate) interacting: bool,
    /// The caller passed a pan-reprojection this frame — the frame will not iterate.
    pub(crate) caller_reproject: bool,
    /// |live log2mag − pin log2mag|, octaves.
    pub(crate) drift_oct: f64,
    /// |live center − pin center| in live view-spans (max over the two axes).
    pub(crate) pan_spans: f64,
    pub(crate) orbit_id: u64,
    pub(crate) orbit_len: u32,
    /// The installed reference is at the pin's reference POINT (see `PinnedRefresh::ref_pt`).
    pub(crate) same_point: bool,
    pub(crate) panel: [u32; 2],
    pub(crate) frame_idx: u64,
    /// The view's chunk cursor (the pin's progress lives in the ordinary cursor slot).
    pub(crate) cursor: u32,
    /// When the picture may replace the screen (see `RefreshPolicy`).
    pub(crate) policy: RefreshPolicy,
    /// Does a reading of THIS pin's render show detail? `None` = none has arrived yet.
    pub(crate) detail: Option<bool>,
    /// The latest reading of this pin covers its completing pass (cursor ≥ ask).
    pub(crate) reading_final: bool,
    /// The escaped count stopped growing between the last two readings of this pin.
    pub(crate) converged: bool,
    /// The walk passed the view's last known escape-range top, with margin.
    pub(crate) past_range_top: bool,
    /// How far the live view has turned from the pin's angle, degrees, `[0, 180]`: its passes run
    /// at the pin's own angle, and past `PIN_ABANDON_DEGREES` the turned frame leaves too much of
    /// the screen uncovered.
    pub(crate) turn_deg: f64,
}

/// Why a pinned refresh stopped without adopting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PinStop {
    /// Interaction ended with the progression incomplete — the settled path recomposes from
    /// scratch, and its progressive partials are the accepted settled UX.
    Settled,
    /// The reference changed (install or extension) — resume state is for another orbit.
    Orbit,
    /// The custom formula's values are no longer the pin's (`VALUE_REFRESH`,
    /// `value_refresh::must_stop`). Not one of [`pin_verdict`]'s: decided before it is asked.
    Values,
    /// A VALUE REFRESH's pass ran past the pin gate's wait, or value refreshes are cut out (stage 3,
    /// `value_refresh` limits 1 and 3). Not one of [`pin_verdict`]'s either.
    Limit,
    /// The live view zoomed past `PIN_ABANDON_OCTAVES` — re-pin at the live view instead.
    Drift,
    /// The live view panned the pinned content out of the picture.
    Pan,
    /// The panel resized.
    Panel,
    /// `PIN_MAX_FRAMES` without completing — measurements stopped resolving; re-pin.
    Age,
    /// The caller supplied a pan-reprojection: this frame will not dispatch a pass.
    CallerReproject,
    /// The walk completed and its own reading says NOT ONE pixel escaped: the picture at this
    /// ask is a flat interior color. The hold stays; adopting it would put that color on screen.
    Blank,
    /// A frame from the second GPU on screen shows the live view at least as well as the pin's
    /// could (`motion_worker::frame_quality`): the pin's work could never reach the screen.
    Superseded,
    /// The view turned past `PIN_ABANDON_DEGREES` from the pin's angle (design/view-rotation.md
    /// R4b): the pin's passes run at its own angle and the display turns its frame, but so far
    /// turned it leaves much of the screen uncovered. A finished walk still adopts, held turned.
    Turn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PinVerdict {
    /// The progression completed: latch the PIN's view as the frozen frame and drop the gate —
    /// the reveal is the ordinary reproject of the now-complete texture. Checked before every
    /// abandon reason on purpose: a finished progression adopts even at the settle edge or past
    /// the drift threshold (the work is done; discarding it buys nothing).
    Adopt,
    /// The walk is short of its ask but the PICTURE is done (`RefreshPolicy::Converged`): its
    /// escaped count stopped growing between two readings, or it passed the view's known escape
    /// range — and a reading proves it has detail. Latched exactly like `Adopt`; counted apart.
    AdoptConverged,
    Continue,
    Stop(PinStop),
}

/// When a pinned refresh may replace the picture on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RefreshPolicy {
    /// Only a walk that reached its full ask — every pixel decided (the autopilot's Quality
    /// priority, and every manual glide).
    Full,
    /// As soon as the walk's picture has stopped changing (the autopilot's Speed priority). At a
    /// user's 2^584 dive the view's escapes all lie below ~4,400 iterations and the ask is 155k:
    /// the last 150k only confirm interior pixels, at 35× the cost of the picture.
    Converged,
}

/// Does a frame's escaped-pixel reading amount to a picture? The blank frame this guards
/// against has ZERO escaped pixels (a walk that never reached the view's first escape resolves
/// every pixel to the interior color); the threshold above zero is noise margin for a
/// subsampled/clipped frame, low enough that a single thin filament in an otherwise interior
/// view still counts as detail.
///
/// ⚠`escaped` arrives SAMPLED on a 4×4 grid and scaled back up by
/// `fractadyne_gpu::ESC_COUNT_SUBSAMPLE`, so its resolution is 16 pixels, not one. Both questions
/// asked here survive that: an empty frame has nothing on the grid either, and the 0.1% floor on
/// a 1676×1295 ss=2 frame is 8,680 pixels, of which ~542 land on the grid. A frame carrying fewer
/// than 16 escaped pixels in total now reads as blank, which is the correct answer for a picture.
pub(crate) fn content_has_detail(escaped: u32, px: u32) -> bool {
    px > 0 && escaped as f64 >= (px as f64 * CONTENT_MIN_ESCAPED).max(1.0)
}

/// Does a render against this reference stop short of its ask? A `partial` reference ends at
/// `orbit_len - 1` iterations (`live_ref_fields` clamps the count there), and a pixel still running
/// at its end is drawn as interior.
pub(crate) fn ref_clamps(partial: bool, orbit_len: u32, ask: u32) -> bool {
    partial && orbit_len.saturating_sub(1) < ask
}

/// The least share of a frame's pixels that must escape for a frame its cut-off reference clamped
/// to count as a picture while the autopilot dives (`clamped_blackout`). Under a cut-off reference
/// an interior pixel may be real or the cut-off, and nothing tells which: at 0.5 a frame about half
/// black passed, and the stepped dive's next jump magnified its black center for 0.6 s (a
/// Misiurewicz dive at 2^1512, 2026-11-01). Holding it back costs a short hold for the reference.
pub(crate) const CLAMPED_MIN_ESCAPED_SHARE: f64 = 0.9;

/// A frame rendered against a reference cut off short of its ask (`clamped`, `ref_clamps`) in which
/// most pixels did not escape: its black is as likely the cut-off as the set. The autopilot holds
/// its last valid frame instead (the user, 2026-11-01: "hold on the last valid frame before
/// drawing a mostly black frame"). The case: a 145-px refresh at 2^1034, 39% escaped, adopted, and
/// the stepped dive's next jump magnified its interior center into a black screen for ~0.3 s. A
/// mostly interior frame whose reference reaches its ask is a real view (a minibrot) and shows.
pub(crate) fn clamped_blackout(clamped: bool, escaped: u32, px: u32) -> bool {
    clamped && px > 0 && (escaped as f64) < px as f64 * CLAMPED_MIN_ESCAPED_SHARE
}

/// Is a render COMPLETE by construction — verified as a picture before its reading lands? Not a
/// pin's pass or its start (`pinned`), not a walk short of its ask, not a placeholder without a
/// reference (`has_ref`; direct mode needs none) — and, W6 (U19), not a render the shader ran to a
/// CAP short of the ask (`shader_iter < gpu_iter`: a partial reference stops at `orbit_len - 1`).
/// "Complete" used to mean complete for whatever count the shader ran, so a capped, all-interior
/// frame was a verified picture. A render complete at its true ask that shows nothing escaped is
/// an honest picture of an interior view, and stays verified: refusing it would refuse the
/// reuse-hold at every interior view, the costliest frames there are, and widen
/// `CONTENT_MIN_ESCAPED`'s reach (U57) for no picture gained.
pub(crate) fn complete_by_construction(
    pinned: bool,
    chunk_range: Option<[u32; 2]>,
    gpu_iter: u32,
    shader_iter: u32,
    has_ref: bool,
) -> bool {
    !pinned && chunk_range.is_none_or(|[s, e]| s == e || e >= gpu_iter) && has_ref && shader_iter >= gpu_iter
}

/// May the reuse-hold reproject the live texture (W6, U20)? Only a verified picture
/// ([`ContentTrack::live_verified`]) of the view the app believes it is
/// ([`ContentTrack::live_pixels_ok`] against the GPU's `reported` stamp).
pub(crate) fn reuse_source_ok(ct: &ContentTrack, reported: u64) -> bool {
    ct.live_verified() && ct.live_pixels_ok(reported)
}

/// W6 (design/live-render-robustness.md §7.6, gate 1): what the provenance gate counts, per view.
/// Every count but `checked` and `settled_discards` is held to zero — by `--motiontest` A7 over the
/// session, and by logcheck, since each is also an always-on log line.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ProvTally {
    /// GPU budget readings applied, and those whose provenance named a frame at which the GPU ran
    /// no pass for this view (`fractadyne_gpu::MandelbrotParams::ran_out`): a reading attributed to
    /// work that never ran (U14).
    pub(crate) checked: u64,
    pub(crate) unran: u64,
    /// Holds the GPU's display gate served although the app had not verified them (U59; impossible
    /// while the gate requires `hold_verified` — this is the check that it still does).
    pub(crate) unverified_served: u64,
    /// MAXITER readings the climb JUDGED although the shader ran to a count other than the ask (U54).
    pub(crate) judged_capped: u64,
    /// Settled MAXITER readings discarded in a row, now; and the times such a run reached
    /// [`CLIMB_STARVE_READS`] — a probe whose every reading another rule discards never terminates
    /// (P13), and a gate counting only the readings it applied would be green exactly then.
    pub(crate) settled_discards: u32,
    pub(crate) climb_starved: u64,
}

/// Settled MAXITER readings discarded in a row that count as a starved climb ([`ProvTally`]). A
/// settled hold discards ONE after each raise (the reading of the old ask, already in flight; RTX
/// 3080, the 9.3e78 minibrot zoomtest, W6); a glide discards dozens, but motion resets the climb and
/// the run with it.
pub(crate) const CLIMB_STARVE_READS: u32 = 8;

/// Has a chunked walk's picture stopped changing between two readings of the SAME render? The
/// later reading must come from a pass well past the earlier one (`CONVERGE_CURSOR_GROWTH`, and
/// at least a floor pass further — one more pass at a tiny license proves nothing) and add no
/// more than `CONVERGE_TOLERANCE` of the escaped pixels seen so far (plus a per-frame allowance
/// for the odd straggler). Escapes are monotonic through a walk, so this is a one-sided test.
pub(crate) fn content_converged(prev: &ContentReading, last: &ContentReading) -> bool {
    if prev.tag != last.tag || last.cursor <= prev.cursor {
        return false;
    }
    let far_enough = last.cursor as f64
        >= (prev.cursor as f64 * CONVERGE_CURSOR_GROWTH).max(prev.cursor as f64 + 256.0);
    let grew = last.escaped as f64 - prev.escaped as f64;
    let allowed = prev.escaped as f64 * CONVERGE_TOLERANCE + last.px as f64 * CONVERGE_TOLERANCE_PX;
    far_enough && grew <= allowed
}

/// What the app knows about the CONTENT of one view's textures — the live iteration G-buffer and
/// the hold snapshot — from the escaped-pixel readings the GPU sends back.
///
/// ⭐⭐**A frame is shown, or snapshotted, only when it is known to carry a picture.** Nothing in
/// the pipeline used to check: the display served whatever the last dispatch resolved, and the
/// hold copied whatever the texture held at the moment a pin started. Lined up against a user's
/// recording (2026-09-20, an autopilot dive from 2^584 at 4×): 35% of the frames were one flat
/// color — black where a walk had not reached the view's first escape, a palette color where
/// the previous frame's center had been magnified 30–80× — and the "flashing" was the
/// alternation between those and the occasional crisp frame. The readings land 2–3 frames after
/// their render, like every readback, so the verdict is attached to the RENDER (`ContentReading::tag`)
/// and compared with what the texture holds NOW (`live_tag`), never assumed for the frame in
/// flight.
#[derive(Clone, Debug, Default)]
pub(crate) struct ContentTrack {
    /// Tag of the render whose pixels the LIVE texture holds (stamped at every dispatch).
    pub(crate) live_tag: u64,
    /// That render was COMPLETE for its ask by construction (an unchunked frame, or a walk's
    /// completing pass) with a real reference behind it — verified without waiting for a reading.
    /// ⭐Complete at the ASK, not at a cap ([`complete_by_construction`], U19).
    pub(crate) live_complete: bool,
    /// W6: the view the live texture's pixels are, as the app believes: the `pos_sig` of the render
    /// that set `live_tag`, or the stamp an adopted worker frame was named with. Held against the
    /// GPU's own account (`MandelbrotParams::pixels_stamp_out`) by [`Self::live_pixels_ok`].
    pub(crate) live_stamp: u64,
    /// The latest reading, whatever render it describes.
    pub(crate) last: Option<ContentReading>,
    /// The reading before `last`, if it described the same render (the convergence pair).
    pub(crate) prev_same: Option<ContentReading>,
    /// The hold snapshot was taken from a verified live texture.
    pub(crate) hold_verified: bool,
    /// Pinned walks that completed blank, in a row (the autopilot's dead-end signal).
    pub(crate) blank_walks: u32,
    /// `app_micros()` of the last adoption, and the EMA of the seconds between adoptions — what
    /// the autopilot's Quality priority paces the zoom against.
    pub(crate) adopt_at_us: u64,
    pub(crate) refresh_period_s: f64,
}

impl ContentTrack {
    pub(crate) fn feed(&mut self, r: ContentReading) {
        self.prev_same = self.last.filter(|l| l.tag == r.tag);
        self.last = Some(r);
    }

    /// Are the live texture's pixels the view the app believes they are? `reported` is the GPU's
    /// account after the last frame (`u64::MAX` = blank, or mixed views). The other half of every
    /// presenter's question ([`Self::live_verified`] is the content half): a snapshot or reprojection
    /// of pixels that are another view, or none, is displayed under a transform that is not theirs.
    pub(crate) fn live_pixels_ok(&self, reported: u64) -> bool {
        self.live_stamp != 0 && reported != u64::MAX && reported == self.live_stamp
    }

    /// Does the live texture hold a picture — by construction, or by a reading of the very
    /// render it holds?
    pub(crate) fn live_verified(&self) -> bool {
        self.live_complete
            || self
                .last
                .is_some_and(|r| r.tag == self.live_tag && content_has_detail(r.escaped, r.px))
    }

    /// The latest reading of the render tagged `tag`, if one has arrived.
    pub(crate) fn reading_for(&self, tag: u64) -> Option<ContentReading> {
        self.last.filter(|r| r.tag == tag)
    }

    /// The reading verdict for the render tagged `tag`: `None` = no reading of it has arrived.
    /// Escapes only accumulate through a walk, so the latest reading is the most complete one.
    pub(crate) fn detail_for(&self, tag: u64) -> Option<bool> {
        self.last.filter(|r| r.tag == tag).map(|r| content_has_detail(r.escaped, r.px))
    }

    /// The latest reading of `tag` covers a pass that reached `ask`.
    pub(crate) fn reading_final_for(&self, tag: u64, ask: u32) -> bool {
        self.last.is_some_and(|r| r.tag == tag && r.cursor >= ask)
    }

    pub(crate) fn converged_for(&self, tag: u64) -> bool {
        match (self.prev_same, self.last) {
            (Some(p), Some(l)) if l.tag == tag => content_converged(&p, &l),
            _ => false,
        }
    }

    /// Record an adoption for the refresh-period estimate (`now_us` = `app_micros()`).
    pub(crate) fn note_adopt(&mut self, now_us: u64) {
        if self.adopt_at_us > 0 && now_us > self.adopt_at_us {
            let s = (now_us - self.adopt_at_us) as f64 / 1.0e6;
            self.refresh_period_s = if self.refresh_period_s > 0.0 {
                self.refresh_period_s + 0.3 * (s - self.refresh_period_s)
            } else {
                s
            };
        }
        self.adopt_at_us = now_us;
        self.blank_walks = 0;
    }

    /// Seconds a refresh is currently taking: the EMA, or the time since the last adoption when
    /// that is already longer (a governor that only remembers past periods cannot see a stall).
    pub(crate) fn refresh_period_now(&self, now_us: u64) -> f64 {
        let since = if self.adopt_at_us > 0 && now_us > self.adopt_at_us {
            (now_us - self.adopt_at_us) as f64 / 1.0e6
        } else {
            0.0
        };
        self.refresh_period_s.max(since)
    }
}

/// The pin's per-frame decision. Runs at the TOP of `build_params`, before anything reads the
/// view: `Adopt` must land before `reuse_hold` reads `frozen_l2`, and `Continue` is what licenses
/// shadowing the view parameters for the rest of the frame.
pub(crate) fn pin_verdict(pin: &PinnedRefresh, i: &PinInputs) -> PinVerdict {
    if pin.split > 1 {
        return split_verdict(pin, i);
    }
    if i.cursor >= pin.gpu_iter {
        // ⭐⭐The walk is done, and the ANSWER is in its reading, not in the cursor. A reading
        // with detail adopts (escapes only accumulate, so any reading of this render that shows
        // a picture describes the finished texture too); the completing pass's reading with none
        // is the blank frame this whole mechanism exists to keep off the screen. Until the
        // reading lands the pin waits — the tail keeps arming readbacks — and nothing short of
        // the settle edge or the age backstop may take a finished walk away from it: an install
        // arriving in that window used to discard a second of work three frames from its reveal.
        match i.detail {
            Some(true) => return PinVerdict::Adopt,
            Some(false) if i.reading_final => return PinVerdict::Stop(PinStop::Blank),
            _ => {}
        }
        if !i.interacting {
            return PinVerdict::Stop(PinStop::Settled);
        }
        if i.frame_idx.saturating_sub(pin.started_frame) > crate::tunables::PIN_MAX_FRAMES {
            return PinVerdict::Stop(PinStop::Age);
        }
        return PinVerdict::Continue;
    }
    if i.policy == RefreshPolicy::Converged
        && i.detail == Some(true)
        && (i.converged || i.past_range_top)
    {
        return PinVerdict::AdoptConverged;
    }
    if !i.interacting {
        return PinVerdict::Stop(PinStop::Settled);
    }
    if i.turn_deg > crate::tunables::PIN_ABANDON_DEGREES {
        return PinVerdict::Stop(PinStop::Turn);
    }
    if i.orbit_id != pin.orbit_id || i.orbit_len != pin.orbit_len {
        // A same-point orbit that is at least as long is the pinned orbit with more (or fresher)
        // samples: the stored per-pixel state resumes against an identical prefix, so the pin
        // survives the install (design/live-zoom-smoothing.md P-B.2 — at 4.0× the lookahead
        // installs every ~0.2 s and abandoned 8 of 14 pins at the floatexp hand-over). A shorter
        // same-point orbit (a collapse / re-pick) or any other point is a different orbit.
        if !(i.same_point && i.orbit_len >= pin.orbit_len) {
            return PinVerdict::Stop(PinStop::Orbit);
        }
    }
    if i.panel != pin.panel {
        return PinVerdict::Stop(PinStop::Panel);
    }
    if i.caller_reproject {
        return PinVerdict::Stop(PinStop::CallerReproject);
    }
    if i.drift_oct > crate::tunables::PIN_ABANDON_OCTAVES && !drift_finishes_sooner(i.cursor as u64, pin.gpu_iter as u64) {
        return PinVerdict::Stop(PinStop::Drift);
    }
    if i.pan_spans > crate::tunables::PIN_ABANDON_SPANS {
        return PinVerdict::Stop(PinStop::Pan);
    }
    if i.frame_idx.saturating_sub(pin.started_frame) > crate::tunables::PIN_MAX_FRAMES {
        return PinVerdict::Stop(PinStop::Age);
    }
    PinVerdict::Continue
}

/// May a pin the live view has zoomed past (`PIN_ABANDON_OCTAVES`) FINISH, rather than be abandoned
/// for one at the live view? Yes once it has done at least half its work (`done` of `total`).
///
/// ⭐Abandoning buys freshness only if the new pin lands first, and past halfway it never does: the
/// rest of this one is less work than all of the next. Meanwhile the screen holds the older snapshot
/// either way — an abandoned pin's successor does not retake it — so a drift abandon past halfway
/// only makes the held picture older. Found by W8's zoomtest gate (2026-10-14): a 4x glide toward
/// the e4000 Misiurewicz point, in the escaped-reference regime, abandoned 40 of 44 pins for drift
/// at 62–88% done; each new one opened smaller, and the screen held one picture for ~30 s while
/// the view went 80 octaves deeper. The age backstop (`PIN_MAX_FRAMES`) still ends a pin that stalls.
pub(crate) fn drift_finishes_sooner(done: u64, total: u64) -> bool {
    total > 0 && done.saturating_mul(2) >= total
}

/// A SPLIT pin's decision (`PinnedRefresh::split`). Complete once every set has run — and then
/// it adopts, outranking every abandon as a finished walk does, but with no reading to wait for:
/// each pixel ran the whole ask in its own pass, exactly as in a single live pass, whose frames are
/// verified by construction too. Until then a walk's abandons apply, except the orbit one: a pass
/// keeps no state for the next, so a reference installed between passes only changes which (valid)
/// orbit the later sets are computed against.
fn split_verdict(pin: &PinnedRefresh, i: &PinInputs) -> PinVerdict {
    if pin.split_next >= pin.split {
        return PinVerdict::Adopt;
    }
    if !i.interacting {
        return PinVerdict::Stop(PinStop::Settled);
    }
    if i.turn_deg > crate::tunables::PIN_ABANDON_DEGREES {
        return PinVerdict::Stop(PinStop::Turn);
    }
    if i.panel != pin.panel {
        return PinVerdict::Stop(PinStop::Panel);
    }
    if i.caller_reproject {
        return PinVerdict::Stop(PinStop::CallerReproject);
    }
    if i.drift_oct > crate::tunables::PIN_ABANDON_OCTAVES
        && !drift_finishes_sooner(pin.split_next as u64, pin.split as u64)
    {
        return PinVerdict::Stop(PinStop::Drift);
    }
    if i.pan_spans > crate::tunables::PIN_ABANDON_SPANS {
        return PinVerdict::Stop(PinStop::Pan);
    }
    if i.frame_idx.saturating_sub(pin.started_frame) > crate::tunables::PIN_MAX_FRAMES {
        return PinVerdict::Stop(PinStop::Age);
    }
    PinVerdict::Continue
}

#[cfg(test)]
#[path = "../tests/unit/render/pin_policy.rs"]
mod pin_policy;
#[cfg(test)]
#[path = "../tests/unit/render/content_policy.rs"]
mod content_policy;

/// Wall-clock step factor for a settled chunk pass — the fraction of one dispatch budget the
/// NEXT pass may spend, derived from what the LAST pass actually cost in wall time.
///
/// WHY WALL TIME (crash-1787183917/-930, the settled-minibrot kill): the iterate timestamps only
/// arm when nothing is in flight, so a saturated walk starves them — and the readings that do
/// land come from the CHEAP slices of the ask, growing a scalar budget that the hot slices then
/// blow as single ~1 s submissions (the Event-153 band). The cost of `[cur, cur+step)` varies
/// enormously within ONE progression (interior-heavy ranges skip nothing; escaped-early ranges
/// are nearly free), so no single converged number can size every pass. The frame interval after
/// a dispatch IS that pass's wall price — available every frame, unstarveable — and pricing the
/// next pass from it makes the walk self-regulate around the target the way the AIMD motion
/// controller does (`motion_res_step`, same philosophy, same signal).
///
/// Clamped to [1/16, 1]: never grows the pass past the budget's own sizing (growth is the
/// budget's job, on its own evidence), never shrinks below a sixteenth (the 256-iteration step
/// floor is the real lower bound; a pass 16× too hot has the retreat and the pacer behind this).
/// `pass_dt_ms <= 0` (no dispatch measured yet — fresh progression) is 1.0: the opening pass
/// runs at the budget's size, and the first interval reprices from there.
pub(crate) fn chunk_step_factor(pass_dt_ms: f64, target_ms: f64) -> f64 {
    if pass_dt_ms <= 0.0 || !pass_dt_ms.is_finite() || target_ms <= 0.0 {
        return 1.0;
    }
    (target_ms / pass_dt_ms).clamp(1.0 / 16.0, 1.0)
}

#[cfg(test)]
#[path = "../tests/unit/render/chunk_pace.rs"]
mod chunk_pace;

/// Nominal steps ONE motion / pinned-refresh chunk pass may spend so its GPU time lands near
/// `target_ms` (`MOTION_PASS_MS`), from the mode's measured `rate_steps_per_ms`
/// (`Perf::motion_rate`). With no measurement yet the opening guess `fallback_steps` (the
/// rate-derived `bootstrap_steps`, ≤ 4e8) applies — never the full budget: a fresh progression's
/// opening pass used to run "at the budget's size", which after a jump or a mode switch is the
/// 400 ms TDR target itself. `tdr_steps` stays the ceiling, so nothing here can size a dispatch
/// the safety controller would not have allowed.
pub(crate) fn motion_pass_steps(
    rate_steps_per_ms: f64,
    target_ms: f64,
    tdr_steps: u64,
    fallback_steps: u64,
) -> u64 {
    motion_pass_steps_fixed(
        rate_steps_per_ms,
        target_ms,
        crate::calibration::pass_fixed_ms(),
        tdr_steps,
        fallback_steps,
    )
}

/// [`motion_pass_steps`] with the per-pass fixed cost explicit (`PASS_FIXED_MS`): the rate is of
/// the VARIABLE part of a pass (`variable_pass_ms`), so only `target_ms` less the fixed part is
/// there to spend on steps. `fixed_ms` 0 is exactly the proportional sizing. Bounded as the rate is:
/// at most three quarters of the target is ever set aside, so a fixed term set too high cannot
/// shrink the pass to nothing, and cannot grow it past the 4× the rate clamp allows.
pub(crate) fn motion_pass_steps_fixed(
    rate_steps_per_ms: f64,
    target_ms: f64,
    fixed_ms: f64,
    tdr_steps: u64,
    fallback_steps: u64,
) -> u64 {
    let steps = if rate_steps_per_ms.is_finite() && rate_steps_per_ms > 0.0 && target_ms > 0.0 {
        (rate_steps_per_ms * variable_pass_ms(target_ms, fixed_ms)).clamp(1.0, u64::MAX as f64) as u64
    } else {
        fallback_steps
    };
    steps.min(tdr_steps).max(1)
}

/// The smooth-iteration count by which fraction `q` of a view's escaped pixels had escaped, from
/// its log₂ escape histogram (`fractadyne_gpu::CTR_ESC_HIST`: bucket `b` = `[2^b, 2^(b+1))`),
/// interpolated log-linearly inside the bucket it falls in. `None` for an empty histogram or a `q`
/// outside `(0, 1]`.
pub(crate) fn escape_quantile(hist: &[u32], q: f64) -> Option<f64> {
    if !(q > 0.0 && q <= 1.0) {
        return None;
    }
    let total: u64 = hist.iter().map(|&c| c as u64).sum();
    if total == 0 {
        return None;
    }
    let want = q * total as f64;
    let mut cum = 0.0;
    for (b, &c) in hist.iter().enumerate() {
        let next = cum + c as f64;
        if c > 0 && next >= want {
            let frac = ((want - cum) / c as f64).clamp(0.0, 1.0);
            return Some((b as f64 + frac).exp2());
        }
        cum = next;
    }
    Some((hist.len() as f64).exp2())
}

/// How far a moving frame's one-pass walk must reach: `hi`, the top of the view's escape range —
/// or, with `q` (`MOTION_NEED_QUANTILE`) below 1 and a histogram in hand, the iteration by which
/// that fraction of the view's last complete walk had escaped, never above `hi`. `q` >= 1, no
/// histogram, or no range: `hi`, exactly the shipped sizing.
pub(crate) fn motion_need(hi: f64, hist: Option<&[u32]>, q: f64) -> f64 {
    if !(q < 1.0) || !(hi > 0.0) {
        return hi;
    }
    match hist.and_then(|h| escape_quantile(h, q)) {
        Some(x) => x.min(hi),
        None => hi,
    }
}

/// The part of a pass's `ms` that scales with its steps: `ms` less the per-pass fixed cost, never
/// less than a quarter of `ms` (§5.2's clamp: a fixed term can at most quadruple a rate). A
/// non-positive or non-finite `fixed_ms` is no fixed term.
pub(crate) fn variable_pass_ms(ms: f64, fixed_ms: f64) -> f64 {
    if !(fixed_ms > 0.0) || !fixed_ms.is_finite() {
        return ms;
    }
    (ms - fixed_ms).max(ms * 0.25)
}

/// How many `MOTION_PASS_MS` passes a refresh may take: the held frame must not magnify past
/// `held_max_oct` at the observed `oct_per_s`, and the refresh must land within `refresh_max_s`
/// regardless (a slow zoom would otherwise be allowed multi-second pins). This is the zoom-rate
/// awareness of the refresh sizing: 4.0× (2.67 oct/s) gets 11 passes at 60 Hz, 1.0× and below
/// get the 15 the time cap allows. Bounded by `PIN_MAX_FRAMES` like every pin.
pub(crate) fn refresh_passes_allowed(
    oct_per_s: f64,
    held_max_oct: f64,
    refresh_max_s: f64,
    frame_s: f64,
) -> u32 {
    let frame_s = if frame_s.is_finite() && frame_s > 0.0 { frame_s } else { 1.0 / 60.0 };
    let secs = if oct_per_s.is_finite() && oct_per_s > 1e-6 {
        (held_max_oct / oct_per_s).min(refresh_max_s)
    } else {
        refresh_max_s
    };
    ((secs / frame_s).floor() as u32).clamp(1, crate::tunables::PIN_MAX_FRAMES as u32)
}

/// Linear resolution scale at which a refresh of `ask` iterations over `panel_px` pixels fits in
/// `passes` passes of `pass_steps` nominal steps — 1.0 when it already fits, else the square root
/// of the shortfall (cost ∝ res²), never below the user's `floor` (`min_motion_res`). Resolution
/// is the actuator a fast zoom spends: the ask is untouched (the device-loss lesson — capping the
/// iteration count starves deep views), the pass length is fixed by `MOTION_PASS_MS`, and the
/// pass COUNT is fixed by the zoom rate, so pixels are what is left.
pub(crate) fn refresh_res_cap(
    pass_steps: u64,
    passes: u32,
    ask: u32,
    panel_px: u64,
    floor: f64,
) -> f64 {
    // No pass budget or no pass count is "no opinion", not "no pixels": the caller's other
    // controllers keep their scale.
    if pass_steps == 0 || passes == 0 {
        return 1.0;
    }
    let have = pass_steps as f64 * passes as f64;
    let want = panel_px.max(1) as f64 * ask.max(1) as f64;
    let floor = if floor.is_finite() { floor.clamp(0.0, 1.0) } else { 0.0 };
    if have >= want {
        1.0
    } else {
        (have / want).sqrt().max(floor).min(1.0)
    }
}

/// Smallest linear scale [`visible_res_step`] will fall to. Below this the preview is too coarse to
/// steer by, and a frame that still cannot reach its first escape here is one the hold must cover.
pub(crate) const VISIBLE_RES_MIN: f64 = 0.10;

/// Largest linear resolution at which a MOVING frame can still walk far enough for this view's
/// first pixel to escape: `sqrt(pass_steps / (panel_px · first_escape))`, since a pass covers
/// `pass_steps / pixels` iterations and cost is proportional to pixels. `1.0` = no opinion.
///
/// ⭐⭐**FED BY ITERATIONS, NEVER BY FRAME TIME.** Every other resolution control in this file is
/// timed, and none can tell a frame that finished from one that committed no pixel — because the
/// blank one is the FASTER of the two, so they read it as headroom and sharpen, and the next frame
/// is even less able to finish. See `Perf::visible_res` for the dive this was measured on.
///
/// ⚠**Computed ABSOLUTELY, never as a feedback step.** The first version multiplied the scale in
/// force by `sqrt(walked / first_escape)` every pass. That is a control loop whose actuator has an
/// unmodelled slew limit — `budget_step` may only double per pass — so the cap ran down faster than
/// the step could answer and wound up on its floor: measured at 2^800, 146×110 for 1760 consecutive
/// frames while the step sat at 833. An absolute target cannot wind up. It simply holds the same
/// value while the step climbs to meet it, which takes about three passes from a standing start.
/// The scales [`visible_res_hold`] is allowed to pick, each halving the PIXELS of the one above.
/// A short ladder on purpose — see that function for why the count matters more than the fit.
/// ⚠These eight-digit rungs are the values themselves, not an approximation of 1/√2 and its halves
/// to be replaced by the exact constants: every recorded session in `validation/replays` pins them
/// (`res_scale: 0.35355339`, which `decide`'s replay test compares exactly), and the exact values
/// move each by one part in a billion, which is enough to differ there.
#[allow(clippy::approx_constant)]
const VISIBLE_RES_LADDER: [f64; 7] =
    [1.0, 0.707_106_78, 0.5, 0.353_553_39, 0.25, 0.176_776_70, 0.125];

/// The scale actually used, given the raw `target` and the one currently `held`: the coarsest rung
/// of [`VISIBLE_RES_LADDER`] that still meets the target, dropped to immediately and given up only
/// when the target has cleared the rung above by half again.
///
/// ⭐⭐**THE RESOLUTION IS PART OF THE WALK'S SIGNATURE, SO CHANGING IT THROWS THE WALK AWAY.** This
/// is what defeated the two previous attempts, and it is not visible in any per-pass measurement:
/// both of them made motion walks reach *further* (1% → 26% of walks reaching an escape) while
/// making the SCREEN worse (8% → 36% of captured frames blank), because a continuously-varying
/// target re-signed the walk 128–216 times per dive against the baseline's **one**, and every
/// re-sign restarts the iteration cursor at zero. A frame that restarts is blank no matter how far
/// it could have walked. So the ladder is coarse and sticky: few rungs, immediate on the way down
/// (a blank frame is urgent), reluctant on the way up (hysteresis, so a target hovering near a rung
/// boundary cannot oscillate). What matters here is the NUMBER OF CHANGES, not the fit.
pub(crate) fn visible_res_hold(held: f64, target: f64, reaches: bool) -> f64 {
    let held = if held.is_finite() { held.clamp(VISIBLE_RES_MIN, 1.0) } else { 1.0 };
    let target = if target.is_finite() { target.clamp(VISIBLE_RES_MIN, 1.0) } else { 1.0 };
    // The coarsest rung that still meets the target (the ladder descends).
    let rung = VISIBLE_RES_LADDER
        .iter()
        .copied()
        .find(|&r| r <= target)
        .unwrap_or(VISIBLE_RES_MIN)
        .max(VISIBLE_RES_MIN);
    // ⚠Two different questions, deliberately. `target` carries `VISIBLE_HEADROOM`, so it is
    // more cautious than the bare "does the frame at the held scale still reach the band?" —
    // and dropping on the cautious one is what made the rung follow every wobble of the budget.
    // The frame is abandoned only when it genuinely cannot show anything; the margin is spent
    // when CHOOSING a rung, not when deciding whether to leave one.
    if !reaches && rung < held {
        rung // the frame cannot show anything: drop now
    } else if target >= (held * 1.5).min(1.0) {
        rung // comfortably clear of where we are: let it sharpen
    } else {
        held // inside the band: hold, and keep the walk's signature stable
    }
}

/// Can a moving frame at linear scale `scale` walk to `need_iters` on `pass_steps`? The bare
/// question, without headroom — the one that decides whether a held rung is ABANDONED.
pub(crate) fn visible_frame_reaches(pass_steps: u64, panel_px: u64, scale: f64, need_iters: f64) -> bool {
    if pass_steps == 0 || panel_px == 0 || !(need_iters > 0.0) || !need_iters.is_finite() {
        return true; // nothing measured: nothing to abandon it for
    }
    let scale = if scale.is_finite() { scale.clamp(VISIBLE_RES_MIN, 1.0) } else { 1.0 };
    pass_steps as f64 >= panel_px as f64 * scale * scale * need_iters
}

/// Fraction of a motion pass's budget the visible frame is sized to spend.
///
/// ⭐⭐**A FRAME SIZED TO EXACTLY ITS BUDGET IS SIZED TO THE EDGE OF A CLIFF.** The pass budget is
/// the rate model's estimate of what fits `MOTION_PASS_MS`; a frame that costs all of it lands ON
/// the time target, so ordinary noise puts it over, the rate estimator cuts the budget (measured
/// 2.45× at worst: 1.35e9 → 5.5e8), and the next frame — sized against the budget before the cut —
/// walks half as far and is blank. Then the cheap blank frame lifts the budget back and the cycle
/// repeats: 62 rung changes and 11% blank frames in an 18 s capture at 2^800. Spending 40% instead
/// means a frame still reaches the band through a 2.45× cut, and — because it runs well inside the
/// pass time — it never provokes the cut at all, so the budget holds still and so does the rung.
const VISIBLE_HEADROOM: f64 = 0.4;

pub(crate) fn visible_res_target(pass_steps: u64, panel_px: u64, need_iters: f64) -> f64 {
    // No measured pass budget, no pixels, or no measured escape range for this view yet: no
    // opinion. In particular a view whose range has not been read must never shrink on a guess.
    if pass_steps == 0 || panel_px == 0 || !(need_iters > 0.0) || !need_iters.is_finite() {
        return 1.0;
    }
    let have = pass_steps as f64 * VISIBLE_HEADROOM;
    let want = panel_px as f64 * need_iters;
    if have >= want {
        return 1.0;
    }
    (have / want).sqrt().clamp(VISIBLE_RES_MIN, 1.0)
}

/// The band ledger's growth factor for a PINNED pass priced at `price_ms` against `target_ms`:
/// proportional to how far under the target the pass came in, bounded to ×4..×16. The ×4 lane
/// alone re-climbs a cold band in four prices, and with a price landing ~4 frames after its
/// dispatch (the GPU timestamp readback) that is 16 frames per band — measured on
/// `--motiontest` (a 1M explicit ask at 1e31×, 3.6 oct/s): passes priced at 0.1–1 ms against a
/// 20 ms target crawled 256 → 1024 → 4096 per band and no pin of 58 reached the ask inside the
/// 2-octave drift window. The grown pass is predicted at no more than HALF the target
/// (`size × 0.5·target/price`), so the bound is the model's own, and the cliff rules in
/// `chunk_band_update_with_lane` still quarter a surprise. An unmeasurably cheap pass (≤ 0)
/// takes the full ×16.
pub(crate) fn pin_fast_lane(price_ms: f64, target_ms: f64) -> u32 {
    const LANE_MIN: u32 = 4;
    const LANE_MAX: u32 = 16;
    if !(price_ms > 0.0) || !(target_ms > 0.0) {
        return LANE_MAX;
    }
    let ratio = (target_ms * 0.5 / price_ms).floor();
    if !ratio.is_finite() {
        return LANE_MAX;
    }
    (ratio.max(LANE_MIN as f64).min(LANE_MAX as f64)) as u32
}

/// A PINNED pass's license for the band at `real_lo`: the band's own earned license when it has
/// one; otherwise — and this is the one place a cold band does NOT open at the floor — HALF the
/// predecessor band's license, but only once the pass starts past `2 × orbit_len`, i.e. beyond
/// the rebase storm of the reference's first wrap. That storm (every pixel rebasing at
/// cur ≈ orbit_len, 10–70× the cold per-iteration cost) is the "band turned hot mid-way" that
/// `chunk_band_license`'s floor rule exists for, and it sits at a KNOWN cursor. Past it the
/// pixels still alive have thinned and the cost along the orbit is the predecessor's kind, so an
/// inherited half-license is a pass predicted at half the predecessor's price. Bands up to the
/// storm keep the floor rule unchanged. Measured need: the settled walk has 400 ms per pass and
/// re-climbs at leisure; a pin has ~36 frames at 3.6 oct/s, and six cold bands between a 16k
/// cursor and a 1M ask cost it 64+ frames of floor openings.
pub(crate) fn pin_band_license(
    bands: &[u32; crate::tunables::CHUNK_BANDS],
    band: usize,
    floor: u32,
    real_lo: u32,
    orbit_len: u32,
) -> u32 {
    let b = band.min(crate::tunables::CHUNK_BANDS - 1);
    if bands[b] > 0 {
        return bands[b].max(floor);
    }
    let past_storm = orbit_len > 0 && real_lo >= orbit_len.saturating_mul(2);
    if past_storm && b > 0 && bands[b - 1] > 0 {
        return (bands[b - 1] / 2).max(floor);
    }
    floor
}

/// Where a PIN pass that covers its whole start band may stop instead of at that band's end: on
/// through the following bands while each has a price of its own (`bands[b] > 0`) and the pass's
/// shares of their licenses sum to no more than `share_max` of a pass (`PIN_BAND_SPAN`; each band's
/// license is the size its prices say fits the pin's target), within `step_cap` iterations in all. Whole bands only, or the walk's
/// end. Returns the end and the pass's band byte (`span_band_code`).
///
/// ⭐Why: a pin pass stopped at the end of the band it started in, and the bands are octaves, so a
/// pin walked one band per frame however cheap the bands were. On the (49,3) spiral at 4× the cheap
/// bands priced at 0.2 ms a pass against a 20 ms target, and a pin took a median of 10 frames for
/// 9 passes while the held picture aged. The clip's protection holds: a band with no price of its
/// own still stops the pass at its edge, so first contact with any band is still that band's floor
/// (the storm the clip was traced on, `decide_walk_dispatch`).
///
/// The span starts only at a band's lower edge, so the pass's iterations per band follow from its
/// size and the two bands it names (`span_band_lengths`); a pin's first pass that starts inside a
/// band (past the series skip) stops at that band's end as before.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pin_span_end(
    bands: &[u32; crate::tunables::CHUNK_BANDS],
    real_lo: u32,
    end: u32,
    licence: u32,
    floor: u32,
    walk_end: u32,
    step_cap: u32,
    orbit_len: u32,
    share_max: f64,
) -> (u32, u8) {
    let first = chunk_band_of(real_lo);
    if real_lo != chunk_band_start(first) || end != chunk_band_end(real_lo) || end >= walk_end || licence == 0 {
        return (end, first as u8);
    }
    let mut share = f64::from(end - real_lo) / f64::from(licence);
    let (mut end, mut last) = (end, first);
    while end < walk_end {
        let b = chunk_band_of(end);
        if b <= last || bands[b] == 0 {
            break;
        }
        let next = chunk_band_end(end).min(walk_end);
        let lic = pin_band_license(bands, b, floor, end, orbit_len).max(1);
        let s = share + f64::from(next - end) / f64::from(lic);
        if s > share_max || next - real_lo > step_cap {
            break;
        }
        (share, end, last) = (s, next, b);
    }
    (end, span_band_code(first, last))
}

/// The band-cost memory a priced span reads (`WalkLedger::band_ms`, `band_ms_iters`, `band_ms_len`,
/// `band_ms_px`), the pixels of the pass it sizes and the adapter's occupancy knee.
pub(crate) struct BandCosts<'a> {
    pub(crate) ms: &'a [f32; crate::tunables::CHUNK_BANDS],
    pub(crate) iters: &'a [u32; crate::tunables::CHUNK_BANDS],
    pub(crate) len: &'a [u32; crate::tunables::CHUNK_BANDS],
    pub(crate) px: &'a [u32; crate::tunables::CHUNK_BANDS],
    pub(crate) px_now: u64,
    pub(crate) knee: u64,
}

impl BandCosts<'_> {
    /// What `len` iterations in band `b` are predicted to cost, ms: the band's measured cost, scaled
    /// up for iterations past those it covered and for pixels past those it ran at, both charged at
    /// no fewer than the occupancy knee (below it a pass costs its iteration window); never scaled
    /// down (at depth a band's cost hardly depends on its length). `None` = no measured cost, or one
    /// with no pixel count.
    pub(crate) fn predict(&self, b: usize, len: u32) -> Option<f64> {
        let b = b.min(crate::tunables::CHUNK_BANDS - 1);
        if !(self.ms[b] > 0.0 && self.iters[b] > 0 && self.px[b] > 0) {
            return None;
        }
        let iters = (f64::from(len) / f64::from(self.iters[b])).max(1.0);
        let at = |p: u64| p.max(self.knee).max(1) as f64;
        let pixels = (at(self.px_now) / at(u64::from(self.px[b]))).max(1.0);
        Some(f64::from(self.ms[b]) * iters * pixels)
    }
}

/// [`pin_span_end`] bounded by what the bands COST (`PIN_SPAN_PRICED`): a PIN pass that covers its
/// whole start band runs on through the following bands while each has a GPU-timed cost of its own
/// and a license (`BandCosts::predict`) and the costs of all the bands it covers sum to no more than
/// `budget_ms`, within `step_cap` iterations. The start band's cost is its own when it has one, else
/// its license's share of the pin target. A band holding the reference's first wrap (cur ≈
/// `orbit_len`, the rebase storm, 10–70× the cold cost) is entered only if its cost was measured
/// against this same length. Returns the end, the band byte (`span_band_code`) and the cost predicted.
///
/// ⭐Why: `pin_span_end` sums its bands' LICENSES, and a license is a price extrapolated ×4–×16; where
/// cost jumps between bands its spans ran 2–3× over their price (design/live-zoom-smoothing.md §7.3).
/// A cost is what the band took, the last time it was walked. At 2^260 on the (49,3) spiral every
/// band's pass cost 1.1–1.7 ms whatever its length, and one band a pass made each pin nine passes and
/// twelve frames (held ~1.1 octaves at 4×).
#[allow(clippy::too_many_arguments)]
pub(crate) fn pin_span_end_priced(
    costs: &BandCosts<'_>,
    bands: &[u32; crate::tunables::CHUNK_BANDS],
    real_lo: u32,
    end: u32,
    licence: u32,
    walk_end: u32,
    step_cap: u32,
    orbit_len: u32,
    budget_ms: f64,
) -> ((u32, u8), f64) {
    let first = chunk_band_of(real_lo);
    if real_lo != chunk_band_start(first) || end != chunk_band_end(real_lo) || end >= walk_end || licence == 0 {
        return ((end, first as u8), 0.0);
    }
    let target = crate::tunables::MOTION_PIN_TARGET_MS;
    let mut cost = costs
        .predict(first, end - real_lo)
        .unwrap_or(target * f64::from(end - real_lo) / f64::from(licence));
    let storm = (orbit_len > 0).then(|| chunk_band_of(orbit_len));
    let (mut end, mut last) = (end, first);
    while end < walk_end {
        let b = chunk_band_of(end);
        if b <= last || bands[b] == 0 || (storm == Some(b) && costs.len[b] != orbit_len) {
            break;
        }
        let next = chunk_band_end(end).min(walk_end);
        let Some(c) = costs.predict(b, next - end) else { break };
        if cost + c > budget_ms || next - real_lo > step_cap {
            break;
        }
        (cost, end, last) = (cost + c, next, b);
    }
    ((end, span_band_code(first, last)), cost)
}

const _: () = assert!(crate::tunables::CHUNK_BANDS <= 16, "a band index must fit in four bits");

/// A pin pass's band byte (`WalkLedger::inflight`, `late`): the band index for a pass in one band;
/// for a pass across several (`pin_span_end`) the first band in the low four bits and the last in
/// the high four. A one-band pass keeps the high bits zero, so a ledger recorded before spans reads
/// the same.
pub(crate) fn span_band_code(first: usize, last: usize) -> u8 {
    let (first, last) = (first.min(15) as u8, last.min(15) as u8);
    if last > first { first | (last << 4) } else { first }
}

/// The first and last bands a band byte names (`span_band_code`).
pub(crate) fn span_band_decode(code: u8) -> (usize, usize) {
    let (first, last) = ((code & 0x0f) as usize, (code >> 4) as usize);
    (first, last.max(first))
}

/// Each band a pass of `size` iterations ran in, with its iterations there: the whole of every band
/// but the last, the rest in the last (`pin_span_end` starts a span at a band's edge).
pub(crate) fn span_band_lengths(code: u8, size: u32) -> impl Iterator<Item = (usize, u32)> {
    let (first, last) = span_band_decode(code);
    let mut left = size;
    (first..=last).map(move |b| {
        let width = chunk_band_end(chunk_band_start(b)).saturating_sub(chunk_band_start(b));
        let len = if b == last { left } else { width.min(left) };
        left -= len;
        (b, len)
    })
}

/// A band byte for a log line: `6`, or `1..5` for a pass across bands.
pub(crate) fn span_band_label(code: u8) -> String {
    match span_band_decode(code) {
        (a, b) if a == b => a.to_string(),
        (a, b) => format!("{a}..{b}"),
    }
}

#[cfg(test)]
#[path = "../tests/unit/render/pin_span_tests.rs"]
mod pin_span_tests;

#[cfg(test)]
#[path = "../tests/unit/render/motion_pace.rs"]
mod motion_pace;

/// What a moving perturbation frame may do under the live-refresh rule (see
/// [`live_refresh_verdict`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LiveRefresh {
    /// This view's measured whole-refresh price says the frame fits: render it in one pass, live.
    Priced,
    /// Priced dearer than one displayed frame's share: render it in this many SPLIT passes, one
    /// per frame (a split pin, `PinnedRefresh::split`), each an even share — the hold serving the
    /// last complete frame until the last pass lands.
    Split(u32),
    /// No usable price: render ONE single pass to measure it, shrunk to `probe_cap` (the caller
    /// spaces probes out).
    Probe,
    /// Only an upper bound (a price from a much smaller frame, or a stale one) that is not far
    /// off: the frame at full size in this many split passes, spaced like a probe, whose readings
    /// price the frame itself.
    Reprobe(u32),
    /// Too dear, or nothing safe to go on: the reuse hold and the pinned walk, as before.
    No,
}

impl LiveRefresh {
    /// Passes this verdict renders the frame in (0 = it does not render one).
    pub(crate) fn passes(self) -> u32 {
        match self {
            LiveRefresh::Priced | LiveRefresh::Probe => 1,
            LiveRefresh::Split(k) | LiveRefresh::Reprobe(k) => k,
            LiveRefresh::No => 0,
        }
    }
}

/// Split passes that bring a refresh predicted at `pred_ms` to one displayed frame's share
/// (`LIVE_REFRESH_MS`) each: at least 1. Pure.
pub(crate) fn split_passes(pred_ms: f64) -> u32 {
    let k = (pred_ms / crate::tunables::LIVE_REFRESH_MS).ceil();
    if k.is_finite() && k >= 1.0 { k.min(u32::MAX as f64) as u32 } else { 1 }
}

/// Everything [`live_refresh_verdict`] reads about the frame being built.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LiveAsk {
    /// The view the frame renders — what a price must be about.
    pub(crate) now: crate::PriceView,
    /// Its nominal steps at the size it would render (already fitted under the dispatch ceiling).
    pub(crate) steps: u64,
    pub(crate) frame: u64,
    /// No probe before this frame (`u64::MAX`: none at all — no GPU timestamps to price it with).
    pub(crate) probe_after: u64,
    /// The nominal steps a probe is shrunk to fit — it has no price, so a bound the calibration
    /// vouches for instead. A probe that would shrink past `LIVE_PROBE_MIN_SCALE` measures nothing
    /// useful, so none runs.
    pub(crate) probe_cap: u64,
    /// The linear scale the ceiling fit already applied to `steps` (1.0 = none): any further
    /// shrink for smoothness must keep the product at or above `LIVE_MIN_SCALE`.
    pub(crate) fit: f64,
    /// "Prefer detail while zooming": a refresh dearer than one displayed frame's share renders at
    /// FULL size in split passes, the hold reprojecting the last complete frame meanwhile (the
    /// setting's own contract). Off, it renders every frame, shrunk to the share while that stays
    /// above `LIVE_MIN_SCALE` — a new picture every frame, a little softer.
    pub(crate) prefer_detail: bool,
    /// There is a complete frame to hold while split passes compose (a frozen frame of this view).
    pub(crate) can_split: bool,
    /// The adapter's occupancy knee, px (`calibration::knee_px`, 0 = none known): no split set and
    /// no shrunk frame goes below it (`finest_split`).
    pub(crate) knee_px: u64,
}

/// ⭐⭐LIVE REFRESH (0.3.0-beta.2). A moving df32 frame used to hold and reproject the last complete
/// frame for up to `REFRESH_OCTAVES` / `REFRESH_MAX_SECS`, then rebuild it as a pinned chunk walk
/// cut at every power-of-two iteration band, each pass waiting for its own timestamp — ~16 frames
/// for a 15k-iteration refresh however cheap. A user's frame record at a shallow df32 zoom
/// (1e10–1e70×, 120 Hz): 0 fresh frames a second while the GPU dispatched 30–60, the screen showing
/// frames stretched 1.6–1.9× on average, where direct mode just shallower rendered all 120.
///
/// The rule: render live when this view's last WHOLE refresh — a complete pass — predicts this
/// frame (its GPU ns per nominal step × this frame's nominal steps) at most `LIVE_REFRESH_MS`, one
/// displayed frame's share. A price is the whole frame's cost, the rebase-storm band included,
/// never a chunk sliver's, which is what once turned "fits in one pass" into 350 ms dispatches
/// (see the forced-chunking note at `chunk_over`). A dearer refresh renders in SPLIT passes of at
/// most the share each, up to `LIVE_SPLIT_MAX` of them (`split_passes`) — or, without "prefer
/// detail", every frame shrunk to the share while that stays above `LIVE_MIN_SCALE`. Both count the
/// adapter's occupancy knee (0.3.0-beta.5), under which a pass costs what one at the knee does: a
/// set is priced with it and must stay within `LIVE_SPLIT_SET_MAX_MS` (`split_sets`), and a shrunk
/// frame may not go below it. (0.3.0-beta.2
/// rendered it as ONE pass every `k`th frame instead; a pass longer than a display refresh holds up
/// the frames behind it, which doubled the frames over 20 ms.) Returns the prediction (0 with no
/// price, for the trace) and the linear scale to render a priced frame at (1.0 = as asked). It
/// never licenses a frame past the dispatch CEILING, whatever it predicts: the caller fits `steps`
/// under it first.
///
/// A FRESH price is about THIS view: from the same render mode and navigation epoch (a click-zoom,
/// go-to or bookmark bumps it and could land anywhere, an all-interior view included), within
/// `LIVE_PRICE_MAX_OCT` of this depth and `LIVE_PRICE_FRESH_FRAMES` of this frame. Between glide
/// frames the view magnifies by ~3 %, so interior cannot appear faster than the price can follow.
/// A STALE one (same mode and epoch, within `LIVE_PRICE_STALE_OCT`), or one measured on a frame
/// under `LIVE_PRICE_SIZE_MIN` of this one's pixels, is only an upper bound: it licenses a frame at
/// the share (which re-prices), a full-size REPROBE in split passes when it predicts at most
/// `LIVE_REPROBE_MS`, past that a probe, and past `LIVE_HOPE_X` × `live_max_ms` nothing — both
/// scaled by how dear a frame this adapter can render live at this size (0.3.0-beta.7), and a price
/// that dear still stands after it lapses (`hopeless_price`, the back-off, 0.3.0-beta.8).
/// With NO price for this mode and epoch (a mode switch,
/// a jump), a PROBE measures it: shrunk to `probe_cap`, spaced by `probe_after` — unless that
/// shrink leaves it too small to measure anything (a 29×22 probe read 0.044 ns a step against the
/// full frame's 0.0002). Pure.
pub(crate) fn live_refresh_verdict(price: Option<crate::RefreshPrice>, a: &LiveAsk) -> (LiveRefresh, f64, f64) {
    use crate::tunables::{LIVE_MIN_SCALE, LIVE_REFRESH_MS};
    let turn = a.frame >= a.probe_after;
    // ⭐No ROOM to split (a frame under twice the occupancy knee, `split_room`): no piece of it can
    // cost less than the whole, so nothing here pays for a measurement — no probe, reprobe or split.
    // A price it already has for free (a settled frame's own pass) still licenses a frame at the
    // share, or shrunk to it. On the RX 6800 XT at 1280×800, with only two probes a glide and no
    // live frame, the walk's passes still ran slower after each probe (p90 frame 22 ms, against
    // 19.6 with live refresh off — which matched 0.3.0-beta.3 exactly); 0.3.0-beta.9.
    let room = split_room(a.now.px, a.knee_px);
    let probe = if room && turn && live_fit(a.steps, a.probe_cap, crate::tunables::LIVE_PROBE_MIN_SCALE).is_some() {
        LiveRefresh::Probe
    } else {
        LiveRefresh::No
    };
    if let Some(p) = usable_price(price, a) {
        let pred = p.ns * a.steps as f64 / 1.0e6;
        // ⭐The adapter's occupancy KNEE: below it a pass costs its iterations over the knee's
        // pixels, whatever its own, so a smaller set or a smaller frame is no cheaper. On the RX
        // 6800 XT (knee 524k px) an eighth of a 1262×724 frame took 6–27 ms against 15–27 for the
        // whole; on the RTX 3080 (262k) at 1457×1102 a set costs its share down to sixths (a
        // quarter: 0.250 of the frame), and sevenths and eighths ~0.19.
        let finest = finest_split(a.now.px, a.knee_px);
        // The smoothness shrink: the scale that brings this frame to one displayed frame's share,
        // if the ceiling fit leaves room for it above the floor — and it stays at or over the knee.
        let shrink = (LIVE_REFRESH_MS / pred).sqrt();
        let shrink_ok = !a.prefer_detail
            && shrink * a.fit >= LIVE_MIN_SCALE
            && a.now.px as f64 * shrink * shrink >= a.knee_px as f64;
        let passes = split_passes(pred);
        let v = if price_is_bound(&p, a) {
            // Only a bound. A frame it prices at one displayed frame's share renders, and its
            // reading re-prices; one it prices not far past that is measured at full size, in
            // split passes. Past that, only a probe — the view's cost moves with its REFERENCE as
            // well as its depth (the first df32 frames of a glide ran an escaped reference's
            // rebase storm at ~5× the per-step cost of the ones a second later), so a dear price
            // must not outlive the reference it measured by octaves.
            // Both re-measurements scale with the dearest frame this adapter could render live at
            // this size (`live_max_ms`): on the RX 6800 XT at 1280×800 that is ~12 ms, and bounds
            // of 35–51 ms re-probed every few dozen frames for nothing — each a 20–35 ms frame.
            let k = passes.min(finest);
            let live_max = live_max_ms(a.now.px, a.knee_px);
            let reach = live_max / (crate::tunables::LIVE_SPLIT_MAX as f64 * LIVE_REFRESH_MS);
            let reprobe_ms = crate::tunables::LIVE_REPROBE_MS * reach;
            if pred <= LIVE_REFRESH_MS {
                LiveRefresh::Priced
            } else if room && pred <= reprobe_ms && turn && a.can_split {
                LiveRefresh::Reprobe(k)
            } else if pred <= crate::tunables::LIVE_HOPE_X * live_max {
                probe
            } else {
                LiveRefresh::No // far too dear to hope for: the walk (`hopeless_price`)
            }
        } else if pred <= LIVE_REFRESH_MS {
            LiveRefresh::Priced
        } else if shrink_ok {
            return (LiveRefresh::Priced, pred, shrink);
        } else if let (Some(k), true) = (split_sets(pred, a.now.px, a.knee_px), a.can_split && room) {
            LiveRefresh::Split(k)
        } else {
            LiveRefresh::No // measured dear, and fresh: the hold/pin path is right here
        };
        return (v, pred, 1.0);
    }
    // No usable price — but one that proved this view hopeless still stands (the BACK-OFF).
    if let Some(pred) = hopeless_price(price, a) {
        return (LiveRefresh::No, pred, 1.0);
    }
    (probe, 0.0, 1.0)
}

/// The prediction of the view's last price, however far the zoom has gone since, when it proves
/// the view cannot render live on this adapter at this size: same render mode and navigation epoch,
/// and over `LIVE_HOPE_X` × `live_max_ms`. Such a view earns no probe until one of those changes or
/// the prediction falls under that. Pure.
pub(crate) fn hopeless_price(price: Option<crate::RefreshPrice>, a: &LiveAsk) -> Option<f64> {
    let p = price.filter(|p| p.ns > 0.0 && p.ns.is_finite() && p.at.mode == a.now.mode && p.at.nav == a.now.nav)?;
    let pred = p.ns * a.steps as f64 / 1.0e6;
    (pred > crate::tunables::LIVE_HOPE_X * live_max_ms(a.now.px, a.knee_px)).then_some(pred)
}

/// Room to split a `px`-pixel frame: at least two sets at or over the adapter's occupancy knee
/// (`knee_px`; none known = always). Without it every piece costs about what the whole frame does.
/// The RX 6800 XT (knee 524,288) at 1280×800 has none; the RTX 3080 (262,144) there has 3.6
/// knees' worth. Pure.
pub(crate) fn split_room(px: u64, knee_px: u64) -> bool {
    knee_px == 0 || px >= knee_px.saturating_mul(2)
}

/// The most split passes that still make each set of a `px`-pixel frame cheaper: `LIVE_SPLIT_MAX`,
/// and no more than bring a set down to the occupancy knee (`knee_px`, 0 = none known) — a finer set
/// costs what one at the knee does. At least 1. Pure.
pub(crate) fn finest_split(px: u64, knee_px: u64) -> u32 {
    let cap = crate::tunables::LIVE_SPLIT_MAX;
    match px.checked_add(knee_px.saturating_sub(1)).and_then(|n| n.checked_div(knee_px)) {
        None => cap,
        Some(k) => k.clamp(1, cap as u64) as u32,
    }
}

/// The dearest refresh (ms) a `px`-pixel frame can still render live at, split or whole, on an
/// adapter with occupancy knee `knee_px`: `LIVE_SPLIT_MAX` × `LIVE_REFRESH_MS` (36 ms) with no knee
/// in the way, down to the share itself when not even halves help — exactly the largest price
/// `split_sets` accepts. RTX 3080 at 1457×1102: 36 ms; RX 6800 XT at 1262×724: ~11.8. Pure.
pub(crate) fn live_max_ms(px: u64, knee_px: u64) -> f64 {
    use crate::tunables::{LIVE_REFRESH_MS, LIVE_SPLIT_MAX, LIVE_SPLIT_SET_MAX_MS};
    let finest = finest_split(px, knee_px);
    if finest < 2 {
        return LIVE_REFRESH_MS;
    }
    let floor = if px == 0 { 1.0 } else { (knee_px as f64 / px as f64).min(1.0) };
    (LIVE_SPLIT_MAX as f64 * LIVE_REFRESH_MS).min(LIVE_SPLIT_SET_MAX_MS / (1.0 / finest as f64).max(floor))
}

/// The split a fresh price of `pred_ms` for a `px`-pixel frame renders in, if any: `k` =
/// ⌈pred / `LIVE_REFRESH_MS`⌉ sets (at most `LIVE_SPLIT_MAX`), no finer than `finest_split`, each
/// predicted at pred × max(1/k, knee/px) — the knee's floor — and at most `LIVE_SPLIT_SET_MAX_MS`.
/// `None` for a frame that needs no split, cannot split usefully, or is too dear. Pure.
pub(crate) fn split_sets(pred_ms: f64, px: u64, knee_px: u64) -> Option<u32> {
    let passes = split_passes(pred_ms);
    if passes < 2 || passes > crate::tunables::LIVE_SPLIT_MAX {
        return None;
    }
    let k = passes.min(finest_split(px, knee_px));
    let floor = if px == 0 { 1.0 } else { (knee_px as f64 / px as f64).min(1.0) };
    let set_ms = pred_ms * (1.0 / k as f64).max(floor);
    (k >= 2 && set_ms <= crate::tunables::LIVE_SPLIT_SET_MAX_MS).then_some(k)
}

/// The price a reading of `read_ns` per nominal step sets for a pass at `at`, against the view's
/// current price `old`: at most `LIVE_PRICE_DROP_MAX` cheaper than an `old` about the same view
/// (same mode and navigation epoch, within `LIVE_PRICE_STALE_OCT`), any amount dearer, and as read
/// for any other view. Pure.
pub(crate) fn bounded_price_drop(old: Option<crate::RefreshPrice>, read_ns: f64, at: crate::PriceView) -> f64 {
    match old {
        Some(p)
            if p.ns > 0.0
                && p.ns.is_finite()
                && p.at.mode == at.mode
                && p.at.nav == at.nav
                && (p.at.l2 - at.l2).abs() <= crate::tunables::LIVE_PRICE_STALE_OCT =>
        {
            read_ns.max(p.ns / crate::tunables::LIVE_PRICE_DROP_MAX)
        }
        _ => read_ns,
    }
}

/// The price, if it is about this view at all: same render mode and navigation epoch, within
/// `LIVE_PRICE_STALE_OCT` of this depth (see [`live_refresh_verdict`]). Pure.
fn usable_price(price: Option<crate::RefreshPrice>, a: &LiveAsk) -> Option<crate::RefreshPrice> {
    price.filter(|p| {
        p.ns > 0.0
            && p.ns.is_finite()
            && p.at.mode == a.now.mode
            && p.at.nav == a.now.nav
            && (p.at.l2 - a.now.l2).abs() <= crate::tunables::LIVE_PRICE_STALE_OCT
    })
}

/// A usable price that only BOUNDS this frame: stale (past `LIVE_PRICE_MAX_OCT` or
/// `LIVE_PRICE_FRESH_FRAMES`), or measured on a much smaller frame, which is dearer per step than
/// this one will be (a 0.4-scale probe priced a glide's frames at 33 ms that ran at 7 ms full size).
/// Pure.
fn price_is_bound(p: &crate::RefreshPrice, a: &LiveAsk) -> bool {
    let fresh = (p.at.l2 - a.now.l2).abs() <= crate::tunables::LIVE_PRICE_MAX_OCT
        && a.frame.saturating_sub(p.frame) <= crate::tunables::LIVE_PRICE_FRESH_FRAMES;
    let small = (p.at.px as f64) < a.now.px as f64 * crate::tunables::LIVE_PRICE_SIZE_MIN;
    !fresh || small
}

/// Why a moving df32 frame did not render live — `FRACTADYNE_TRACE=live` prints each once when it
/// starts to apply (`Perf::live_no`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum LiveNo {
    /// The frame does not fit the dispatch ceiling above `LIVE_MIN_SCALE`.
    OverCeiling = 1,
    /// No price, and no GPU timestamps to price a probe with.
    NoTiming,
    /// No price; the next probe waits for its frame (`probe_after`).
    ProbeWaits,
    /// No price, and a probe under its bound (`probe_cap`) would shrink past `LIVE_PROBE_MIN_SCALE`.
    ProbeTooSmall,
    /// Only a bound, predicting too much for a frame, and a reprobe not due or past `LIVE_REPROBE_MS`.
    BoundTooDear,
    /// Measured, fresh, and dearer than `LIVE_SPLIT_MAX` passes (or no complete frame to hold).
    MeasuredDear,
    /// Measured and fresh, within `LIVE_SPLIT_MAX` passes, but the occupancy knee keeps its sets
    /// dearer than `LIVE_SPLIT_SET_MAX_MS` (`split_sets`).
    UnderKnee,
    /// No usable price, but a lapsed one proved the view hopeless (`hopeless_price`): no probe.
    BackedOff,
    /// The frame is under twice the occupancy knee (`split_room`): no probe, reprobe or split —
    /// only a price it already has may license a frame at the share.
    NoSplitRoom,
}

/// Why [`live_refresh_verdict`] said `No` to `a`. Pure.
pub(crate) fn live_no_reason(price: Option<crate::RefreshPrice>, a: &LiveAsk) -> LiveNo {
    if !split_room(a.now.px, a.knee_px) {
        return LiveNo::NoSplitRoom;
    }
    match usable_price(price, a) {
        Some(p) if price_is_bound(&p, a) => LiveNo::BoundTooDear,
        Some(p) => {
            let pred = p.ns * a.steps as f64 / 1.0e6;
            if split_passes(pred) <= crate::tunables::LIVE_SPLIT_MAX
                && split_sets(pred, a.now.px, a.knee_px).is_none()
            {
                LiveNo::UnderKnee
            } else {
                LiveNo::MeasuredDear
            }
        }
        None if hopeless_price(price, a).is_some() => LiveNo::BackedOff,
        None if a.probe_after == u64::MAX => LiveNo::NoTiming,
        None if a.frame < a.probe_after => LiveNo::ProbeWaits,
        None => LiveNo::ProbeTooSmall,
    }
}

/// The nominal steps a live PROBE may carry under `bound`, the per-dispatch bound this view's own
/// passes already run at: all of it when a probe that size stays at or over the occupancy knee
/// (`knee_px`, 0 = none), else nothing. Below the knee a dispatch costs its iterations over the
/// knee's pixels, whatever its own (`calibration`), so a probe of `iter` iterations carries at least
/// `knee_px × iter` steps' worth of worst case, and shrinking it further buys nothing. Pure.
pub(crate) fn probe_walk_bound(bound: u64, iter: u32, knee_px: u64) -> u64 {
    if bound >= knee_px.saturating_mul(iter.max(1) as u64) {
        bound
    } else {
        0
    }
}

/// Nominal steps of one pass over the whole ask: every one of `spx`·ss² texels, or one of `split`
/// checkerboard sets of them (`split` ≤ 1 = all). The ONE formula for both the count a pass carries
/// to the GPU (and gets back with its timing) and the one the price ring records it under — they
/// must agree exactly for a reading to price anything. Pure.
pub(crate) fn full_pass_steps(spx: u64, ss: u32, iter: u32, split: u32) -> u64 {
    spx.saturating_mul((ss as u64).saturating_mul(ss as u64)).saturating_mul(iter.max(1) as u64)
        / split.max(1) as u64
}

/// Fit a live frame's nominal `steps` under `cap`: the linear scale to render at (1.0 when it
/// fits), or `None` when fitting would shrink it past `floor` (`LIVE_MIN_SCALE` for a priced frame
/// — a stretched fresh frame no sharper than the held one; `LIVE_PROBE_MIN_SCALE` for a probe).
/// Pure.
pub(crate) fn live_fit(steps: u64, cap: u64, floor: f64) -> Option<f64> {
    if steps <= cap {
        return Some(1.0);
    }
    let s = (cap as f64 / steps as f64).sqrt();
    (s >= floor).then_some(s)
}

#[cfg(test)]
#[path = "../tests/unit/render/live_refresh_tests.rs"]
mod live_refresh_tests;

/// Fold one drained escape-range reading into the auto-normalization state. Chunked frames
/// report the escape range OF ONE PASS's iteration band, not of the whole frame — feeding those
/// straight into the EMA made the palette window follow the LAST few bands of a settled walk:
/// when the tail bands contained escapes the window collapsed onto the top of the range and the
/// whole exterior rendered FLAT; when they did not, an earlier wider window survived and the
/// same view rendered its true noise. (Field report: "near this minibrot it sometimes resolves
/// to noise or a flat coloring" — same neighborhood, nondeterministic by escape distribution.)
/// So: readings ACCUMULATE (min-min/max-max) while a progression is mid-flight, and the EMA is
/// fed once, with the whole-ask range, when it completes — which is also exactly one feed per
/// settled frame in the un-chunked case, the pre-walk behavior.
/// What a live-normalization reading may do to the mapping, given where the view stands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NormFeed {
    /// Motion: chase the reading with the EMA, exactly the pre-hold behavior — a dive's
    /// mapping glides instead of snapping per frame.
    Chase,
    /// First settled reading of this view signature: adopt the whole-frame reading OUTRIGHT
    /// and lock. One α=0.3 feed would leave the mapping 70% at the previous view's range;
    /// the first settled full-res reading is exactly what the offline anchors measure.
    Adopt,
    /// Same signature, already decided: the mapping is HELD — the reading is discarded, so
    /// ss-ramp stages, settle tiles and chunked-walk refreshes stop re-mapping the picture
    /// under the user ("re-mapped, not sharpened" — the user report this closes).
    Hold,
}

/// The live half of "the palette mapping moves while the image resolves": decide the
/// mapping ONCE per view and hold it while that view refines. The signature is the set of
/// inputs whose change makes it a genuinely different picture (view center, depth, and the
/// iteration ask — a budget raise extends real escapes, so re-deciding there is honest);
/// everything else that produces a fresh reading — supersampling stages, tiles, walk
/// refreshes — shares the signature and is held. Pure, so the state machine is testable
/// without a GPU. Rhymes with the offline sequence fix: decide from the VIEW, never from
/// render history.
/// The live-normalization view signature: center, depth, the iteration ask and the rotation's
/// bits (`fractadyne_core::rotation_bits`: 0 unturned, which leaves the signature as it was).
///
/// ⭐**ONE definition, used by BOTH the frame that submits a reading and the frame that drains it.**
/// Two hand-rolled copies of this expression is how a producer and a consumer come to disagree
/// about what "the same view" means, and the disagreement is invisible until a stale reading adopts.
///
/// ⚠Never returns 0, because `0` is the "nothing echoed back yet" sentinel on the readback sink.
/// The cost is that one signature value in 2^64 collides with another; the benefit is that a real
/// signature can never be mistaken for "no reading".
pub(crate) fn norm_signature(cx: f64, cy: f64, log2mag: f64, budget: u32, rot_bits: u64) -> u64 {
    let sig = cx.to_bits()
        ^ cy.to_bits().rotate_left(17)
        ^ log2mag.to_bits().rotate_left(34)
        ^ (budget as u64).rotate_left(51)
        ^ rot_bits.rotate_left(7);
    if sig == 0 { 1 } else { sig }
}

/// Does this reading describe the view that is on screen NOW?
///
/// ⭐⭐**Attribution, not recovery.** The escape-range and gradient readings land 2-3 frames after
/// the render that produced them. Their signature used to be computed from the viewport AT DRAIN
/// TIME, so after a jump the OLD view's in-flight reading was attributed to the NEW view — and the
/// decide-once-and-hold mapping could lock onto a range measured somewhere else entirely. The field
/// case (2026-09-04, an e10000 Misiurewicz jump): a shallow `[6, 191]` adopted and LOCKED for a
/// view whose real escapes sit at `[181573, 182297]`, which under the log mapping is one flat
/// color. `norm_hold_break` heals that within one reading; this stops it happening.
///
/// ⭐**The race is not rare.** Measured over a real `--autodive 24`: 1,569 fresh readings, and
/// **63% carried a signature different from the view on screen**. Nearly all of those are motion,
/// where they are accepted by design — but it is the same in-flight lag that bites when settled.
///
/// ⚠**While INTERACTING, every reading counts.** The view changes each frame, so no reading would
/// ever match and the normalization would starve exactly when it is chasing. Motion already uses
/// an EMA (`NormFeed::Chase`) precisely because its readings are approximate.
/// ⚠**`read_sig == 0` means nothing was echoed yet.** Both readings and their signature are
/// published by the same block of `CounterRead::pump`, so a fresh reading without one can only be a
/// frame armed before the first signature was ever computed. Accepting is the safe fallback for
/// that one startup case, and is what shipped before the signature existed.
pub(crate) fn norm_reading_is_current(read_sig: u64, live_sig: u64, interacting: bool) -> bool {
    interacting || read_sig == 0 || read_sig == live_sig
}

pub(crate) fn norm_feed_decision(sig: u64, prev_sig: u64, locked: bool, interacting: bool) -> NormFeed {
    if interacting {
        return NormFeed::Chase;
    }
    if sig == prev_sig && locked {
        return NormFeed::Hold;
    }
    NormFeed::Adopt
}

/// A held mapping is DEFEASIBLE. Refinement readings (supersampling stages, settle tiles,
/// chunk refreshes) always share the held frame's escape range — that is what makes holding
/// sound. A whole-frame reading DISJOINT from the held window, beyond a generous slack, is
/// therefore not refinement: it is evidence the hold is mapping a DIFFERENT PICTURE than the
/// one on screen, and holding on would freeze a wrong palette until the next signature
/// change. The field case (2026-09-04, an e10000 Misiurewicz jump): a stale in-flight
/// reading can be drained under the NEW view's signature — `nsig` is computed at drain time,
/// the reading belongs to a render submitted frames earlier — so a shallow range like
/// [6, 191] gets adopted and LOCKED for a view whose real escapes sit at [181573, 182297].
/// Under the log mapping that is ln(v−6) over a 0.4% band — ONE FLAT COLOR (linear merely
/// aliases, which is why "without log it works" was the report). The break re-adopts within
/// one reading, healing every variant of the wrong-adopt race; the structural fix (tagging
/// readings with the SUBMITTING frame's signature) is filed in TODO.md.
pub(crate) fn norm_hold_break(held: (f32, f32), reading: (f32, f32)) -> bool {
    let (hlo, hhi) = held;
    let slack = (hhi - hlo).max(1.0) * 4.0;
    reading.1 < hlo - slack || reading.0 > hhi + slack
}

#[cfg(test)]
#[path = "../tests/unit/render/norm_hold.rs"]
mod norm_hold;
#[cfg(test)]
#[path = "../tests/unit/render/norm_attribution.rs"]
mod norm_attribution;

/// Is `target` another PICTURE rather than this one drifting? Then the glide takes it outright.
///
/// ⛔Two distance-based rules were tried first and both fired on ordinary zoom drift, making the
/// worst frame WORSE than no glide at all (449% of the window for `norm_hold_break`'s four widths,
/// 103% for a factor-of-eight ratio): at shallow depth a window 150 iterations wide legitimately
/// changes by a factor of ten across a few octaves. So only a midpoint moved by `JUMP_RATIO`, far
/// beyond any drift measured, counts — a backstop for a discontinuity the feed did not classify.
pub(crate) fn norm_glide_is_reacquire(shown: (f32, f32), target: (f32, f32)) -> bool {
    /// How many times the midpoint must move before this is another picture rather than this one
    /// drifting. Measured drift over an 8-octave glide at 4.0×: a factor of ten.
    const JUMP_RATIO: f32 = 20.0;
    let mid_s = ((shown.0 + shown.1) * 0.5).max(1.0);
    let mid_t = ((target.0 + target.1) * 0.5).max(1.0);
    (mid_t / mid_s).max(mid_s / mid_t) > JUMP_RATIO
}

/// One frame's step of the SHOWN palette window toward the fed target.
///
/// The target moves in steps — one per escape-range reading, every few frames — and each step
/// recolors the whole picture. Gliding turns a step into a drift. ⭐**How fast colors may drift is
/// a question about the EYE, so it is paced in TIME and measured in PALETTE CYCLES**
/// ([`window_change`]): the window closes on its target with a time constant of [`GLIDE_TAU_S`],
/// and no color anywhere in it moves faster than [`PALETTE_MAX_SPEED`] cycles a second.
///
/// ⛔**The glide this replaces was paced per FRAME in window WIDTHS** (15% of the gap, at most 6%
/// of the width, per frame). Six percent of the width is ~0.2 palette cycles at the window's ends
/// at the user's cycle, every frame: on the 2026-10-25 zoom, when the top leapt from 4,650 to
/// 77,527 in 0.8 s, the glide swept the picture through palette cycles at that rate — 6 cycles in
/// the worst second, the strobe in the user's video — and at 120 fps it ran twice as fast as at 60.
///
/// ⭐**A gap of more than [`GLIDE_CUT`] cycles is not glided at all**: sweeping it would pass the
/// picture through every color of the palette. It is taken outright, and the drawn map's change is
/// DISSOLVED (`palette_fade_step`), which passes through blends of two colors instead. Not while a
/// dissolve is still running (`pace.can_cut`), which a cut would cut short: then the glide crawls
/// at the speed limit until it ends.
///
/// ⚠**What snaps is decided by the FEED, not by how far the numbers moved.** The feed classifies
/// its own readings (`norm_feed_decision`): `Adopt` is a settled view deciding its mapping and a
/// hold-break is recovery from a mapping measured somewhere else (`snap`); `Chase` is a moving view
/// tracking its own drift. A snap arrives outright, and is dissolved downstream like a cut.
pub(crate) fn norm_glide_step(shown: Option<(f32, f32)>, target: (f32, f32), snap: bool, pace: NormPace) -> (f32, f32) {
    let Some((slo, shi)) = shown else { return target };
    if snap || !slo.is_finite() || !shi.is_finite() {
        return target;
    }
    if norm_glide_is_reacquire((slo, shi), target) {
        return target; // another picture, not this one drifting
    }
    let shown = (slo, shi);
    if pace.can_cut && window_change(shown, target, pace.shape) > GLIDE_CUT {
        return target; // swept, this would pass through the palette: cut, and dissolve the map
    }
    /// W6 (U58): the residual, as a fraction of the window's width, under which the glide lands
    /// exactly. Geometric alone only approaches, an f32 ulp at a time, and the SSAA average —
    /// whose color signature includes this window — could not begin until it stopped.
    const ARRIVE: f32 = 0.005;
    // A slow frame advances the glide no more than a tenth of a second.
    let dt = pace.dt_s.clamp(0.0, 0.1);
    let a = 1.0 - (-dt / GLIDE_TAU_S).exp();
    let mut next = (slo + (target.0 - slo) * a, shi + (target.1 - shi) * a);
    // The speed limit, in the map's own terms: scale the step down until no color in the window
    // moves faster (the change is nearly linear in a small step; three passes make it so).
    let budget = PALETTE_MAX_SPEED * dt;
    for _ in 0..3 {
        let moved = window_change(shown, next, pace.shape);
        if moved <= budget || moved <= 0.0 {
            break;
        }
        let k = budget / moved * 0.999;
        next = (slo + (next.0 - slo) * k, shi + (next.1 - shi) * k);
    }
    let width = (shi - slo).max(1.0);
    if (target.0 - next.0).abs() <= width * ARRIVE && (target.1 - next.1).abs() <= width * ARRIVE {
        return target;
    }
    next
}

/// One reading's distribution fed to Equalize colors' held one (coloring plan C6), under the window's
/// decision ([`NormFeed`]): adopted outright at rest or when a hold is broken, eased in knot by knot
/// while moving (the window's 0.3), left alone on a hold.
pub(crate) fn eq_feed(
    held: Option<Box<fractadyne_core::coloring::Quantiles>>,
    reading: fractadyne_core::coloring::Quantiles,
    nfeed: NormFeed,
    hold_broken: bool,
) -> Option<Box<fractadyne_core::coloring::Quantiles>> {
    match (nfeed, held) {
        (NormFeed::Hold, Some(h)) if !hold_broken => Some(h),
        (NormFeed::Chase, Some(mut h)) => {
            for (a, b) in h.iter_mut().zip(reading.iter()) {
                *a += 0.3 * (*b - *a);
            }
            Some(h)
        }
        _ => Some(Box::new(reading)),
    }
}

/// One frame of the distribution Equalize colors SHOWS (coloring plan C6), toward the fed one: each
/// knot closes on its target with the window's time constant ([`GLIDE_TAU_S`]), so a reading's step
/// reaches the screen as a drift; taken outright on a snap (the window's own), when nothing was
/// shown, and once within half a percent of the distribution's width, so it lands. `None` with
/// nothing fed, as the window is.
pub(crate) fn eq_glide(
    shown: Option<Box<fractadyne_core::coloring::Quantiles>>,
    fed: Option<&fractadyne_core::coloring::Quantiles>,
    snap: bool,
    dt_s: f32,
) -> Option<Box<fractadyne_core::coloring::Quantiles>> {
    let fed = fed?;
    let Some(mut q) = shown.filter(|_| !snap) else { return Some(Box::new(*fed)) };
    let width = (fed[fed.len() - 1] - fed[0]).abs().max(1.0);
    let a = 1.0 - (-dt_s.clamp(0.0, 0.1) / GLIDE_TAU_S).exp();
    let mut far = 0.0f32;
    for (s, t) in q.iter_mut().zip(fed.iter()) {
        *s += (*t - *s) * a;
        far = far.max((*t - *s).abs());
    }
    if far <= width * 0.005 {
        return Some(Box::new(*fed));
    }
    // Never decreasing, whatever rounding did.
    for i in 1..q.len() {
        q[i] = q[i].max(q[i - 1]);
    }
    Some(q)
}

#[cfg(test)]
#[path = "../tests/unit/render/eq_feed_tests.rs"]
mod eq_feed_tests;

/// Time constant of the palette window's glide, seconds: a reading's step is two-thirds closed in
/// this long. Short enough to track a zoom's own drift within a few percent of the window (the
/// user's 2026-10-25 dive grew its window ~8% a second), long enough that a step reads as a drift.
pub(crate) const GLIDE_TAU_S: f32 = 0.2;
/// The fastest the glide may move any color in the window, palette cycles per second. The user's
/// strobe moved them six times faster; a zoom's own drift moved them well under one.
pub(crate) const PALETTE_MAX_SPEED: f32 = 1.5;
/// A gap between the shown window and its target, in palette cycles, past which the glide cuts
/// (and the drawn map dissolves) rather than sweeping the picture through the palette.
pub(crate) const GLIDE_CUT: f32 = 1.0;

/// What a palette window's colors depend on besides the window: how many palette sweeps span it
/// (`0.5 + cycle·6`, as [`FractadyneApp::norm_map_for`]) and whether the log form is asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NormShape {
    pub(crate) sweeps: f32,
    /// The user's curve (C2); a linear one takes the log form past `NORM_LOG_AUTO_RATIO`.
    pub(crate) transfer: fractadyne_core::coloring::Transfer,
}

/// How one frame may move a palette window: its time step, the coloring, and whether it may cut
/// (no dissolve under way).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NormPace {
    pub(crate) dt_s: f32,
    pub(crate) shape: NormShape,
    pub(crate) can_cut: bool,
}

/// The palette coordinate (cycles, without the user's offset) of escape value `v` under window `w`
/// — the map [`FractadyneApp::norm_map_for`] builds, linear or log.
pub(crate) fn window_phase(w: (f32, f32), v: f32, s: NormShape) -> f32 {
    let (mn, mx) = (w.0 as f64, w.1 as f64);
    let v = v as f64;
    let p = if let t @ (fractadyne_core::coloring::Transfer::Sqrt | fractadyne_core::coloring::Transfer::Cbrt | fractadyne_core::coloring::Transfer::Root4 | fractadyne_core::coloring::Transfer::Log | fractadyne_core::coloring::Transfer::LogLog | fractadyne_core::coloring::Transfer::Square) =
        norm_map_transfer(w.0, w.1, s.transfer)
    {
        let span = t.apply(mx - mn).max(1.0e-6);
        s.sweeps as f64 / span * t.apply(v - mn)
    } else {
        s.sweeps as f64 * (v - mn) / (mx - mn).max(1.0e-6)
    };
    p as f32
}

/// How far, in palette cycles, changing window `a` to `b` moves the color of the escape values
/// both describe, as the screen shows it: the phase is carried (`phase_carry_step`), so the change
/// at `b`'s middle value is not seen, and a window that only SLIDES moves no color at all. The
/// largest change relative to the middle's, over both windows' ends and points between, spaced
/// finely near the floor, where a log map is steepest.
pub(crate) fn window_change(a: (f32, f32), b: (f32, f32), s: NormShape) -> f32 {
    if a == b {
        return 0.0;
    }
    let (lo, hi) = (a.0.min(b.0), a.1.max(b.1));
    let mid = (b.0 + b.1) * 0.5;
    let at_mid = window_phase(b, mid, s) - window_phase(a, mid, s);
    const AT: [f32; 9] = [0.001, 0.003, 0.01, 0.03, 0.1, 0.25, 0.5, 0.75, 0.9];
    [a.0, a.1, b.0, b.1]
        .into_iter()
        .chain(AT.iter().map(|x| lo + (hi - lo) * x))
        .map(|v| (window_phase(b, v, s) - window_phase(a, v, s) - at_mid).abs())
        .fold(0.0, f32::max)
}

#[cfg(test)]
#[path = "../tests/unit/render/norm_glide.rs"]
mod norm_glide;

/// The palette window a view was last drawn with (`Perf::norm_drawn`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DrawnNorm {
    /// The window drawn, (lo, hi).
    pub(crate) win: (f32, f32),
    /// The window wanted when it was drawn, and whether a held picture wanted it.
    want: (f32, f32),
    held: bool,
    /// The drawn window reached the wanted one and follows it exactly from then on.
    tracking: bool,
}

impl DrawnNorm {
    /// The drawn window has reached the window its picture wants.
    pub(crate) fn arrived(&self) -> bool {
        self.tracking
    }
}

/// ⭐One frame of the drawn palette window. Each picture on screen wants a window: the live one
/// (`norm_shown`, which glides by itself), or a held picture's own frozen one (U43), which a worker
/// frame going into the hold brings with it. When the picture on screen changes source the wanted
/// window jumps, and drawing it at once snapped the palette: on a 16-octave glide at 2^103 with a
/// same-card worker, 12 frame-to-frame phase steps of more than 0.05 of a palette cycle (to 0.11),
/// each a worker frame entering the hold; without the worker, one of 0.25 where a held picture gave
/// way to a live one (2026-10-21, the `palette` trace). So a change of source glides at the live
/// window's own pace (`norm_glide_step`, `pace`) until it arrives — or, more than a palette cycle
/// away, is cut, and the drawn map dissolves (`palette_fade_step`) — and only then tracks the wanted
/// window exactly: a live view gains no lag. `None` wanted (classic coloring) draws no window.
pub(crate) fn drawn_norm_step(prev: Option<DrawnNorm>, want: Option<(f32, f32)>, held: bool, pace: NormPace) -> Option<DrawnNorm> {
    let want = want?;
    let Some(p) = prev else { return Some(DrawnNorm { win: want, want, held, tracking: true }) };
    // Another source: held for live or the other way, or a new held picture (a held one's window
    // never moves while it is served).
    let switched = p.held != held || (held && p.want != want);
    if p.tracking && !switched {
        return Some(DrawnNorm { win: want, want, held, tracking: true });
    }
    let win = norm_glide_step(Some(p.win), want, false, pace);
    Some(DrawnNorm { win, want, held, tracking: win == want })
}

#[cfg(test)]
#[path = "../tests/unit/render/drawn_norm.rs"]
mod drawn_norm;

/// How long a dissolve between two kinds of palette map takes, seconds.
pub(crate) const PALETTE_FADE_S: f32 = 0.4;

/// A view's palette maps for dissolving between them (`Perf::palette_fade`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PaletteFadeState {
    /// The map the last frame was drawn under, whether it was a normalized one, and the user's
    /// coloring then (`norm_user_sig`).
    last: Option<(NormMap, bool, u64)>,
    /// The dissolve under way: the map it fades from, and that map's remaining weight.
    fade: Option<(NormMap, f32)>,
}

/// ⭐One frame of the palette dissolve. The drawn window (`drawn_norm_step`) glides within one kind
/// of map, but the KIND can change too: "Normalize deep colors" switches the normalized map on or
/// off as the field starts or stops aliasing, and a normalized map turns from linear to log as its
/// range grows heavy-tailed. No window joins two kinds, and interpolating their parameters would
/// sweep the colors through many palette cycles; drawn at once it is a cut, measured as one phase
/// step of 0.22–0.33 of a palette cycle near the end of a 16-octave glide (2026-10-21). So a change of
/// kind starts a dissolve from the last frame's map, which the color pass blends in with a weight
/// falling from 1 to 0 over [`PALETTE_FADE_S`]. The user's own coloring changing snaps instead, as
/// every color control does. Returns the new state and the fade this frame draws.
///
/// ⭐**So does a JUMP within one kind.** A normalized map whose window is cut (`norm_glide_step`
/// past [`GLIDE_CUT`], a settled view adopting its mapping, a hold broken, a held picture far from
/// the live one) recolors the picture by up to several palette cycles in one frame — the cut the
/// glide exists to avoid. Any frame whose map moves a color of the drawn window `win` by more than
/// [`PALETTE_JUMP`] cycles ([`map_change`]) dissolves from the last frame's map, unless a dissolve
/// more than half done is still running: restarting it then would drop most of ITS old map at once.
pub(crate) fn palette_fade_step(
    st: PaletteFadeState,
    map: NormMap,
    normalized: bool,
    user_sig: u64,
    dt_s: f32,
    win: Option<(f32, f32)>,
) -> (PaletteFadeState, fractadyne_gpu::PaletteFade) {
    // A slow frame advances the dissolve no more than a tenth of a second.
    let dt = dt_s.clamp(0.0, 0.1);
    let mut fade = st.fade.and_then(|(m, w)| {
        let w = w - dt / PALETTE_FADE_S;
        (w > 0.0).then_some((m, w))
    });
    if let Some((prev, was_normalized, sig)) = st.last {
        if sig != user_sig {
            fade = None;
        } else if was_normalized != normalized || prev.mode != map.mode || prev.eq.is_some() != map.eq.is_some() {
            fade = Some((prev, 1.0));
        } else if normalized
            && fade.is_none_or(|(_, w)| w < 0.5)
            && win.is_some_and(|w| map_change(&prev, &map, w) > PALETTE_JUMP)
        {
            fade = Some((prev, 1.0));
        }
    }
    let out = fade.map_or(fractadyne_gpu::PaletteFade::default(), |(m, w)| fractadyne_gpu::PaletteFade {
        weight: w,
        cycle: m.cycle,
        offset: m.offset,
        mode: m.mode,
        lo: m.lo,
        equalize: m.eq,
    });
    (PaletteFadeState { last: Some((map, normalized, user_sig)), fade }, out)
}

impl PaletteFadeState {
    /// The weight left to the dissolve under way, 0 with none.
    pub(crate) fn weight(&self) -> f32 {
        self.fade.map_or(0.0, |(_, w)| w)
    }
}

/// A frame-to-frame change of map, in palette cycles, past which the change is dissolved rather
/// than drawn: well above what the glide moves in a frame ([`PALETTE_MAX_SPEED`] × 1/60 s ≈ 0.025;
/// at 10 fps, 0.15), well below the cuts it exists for (the 2026-10-25 settle snapped 0.67).
pub(crate) const PALETTE_JUMP: f32 = 0.2;

/// A view's palette PHASE carried from frame to frame (`Perf::palette_phase`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PhaseCarry {
    /// The last frame's map before the carry, its window, and the user's coloring then.
    last: Option<(NormMap, (f32, f32), u64)>,
    /// Palette cycles added to the map's offset, within half a cycle either way.
    debt: f32,
}

impl PhaseCarry {
    /// The phase this view carries now, cycles.
    pub(crate) fn debt(&self) -> f32 {
        self.debt
    }
}

/// How fast a view at rest gives back the phase it carried while moving, palette cycles a second:
/// at most half a cycle, so a stop settles within a second.
pub(crate) const PHASE_SETTLE_SPEED: f32 = 0.6;

/// ⭐One frame of the carried palette PHASE. A normalized map pins the palette to its window's floor
/// (`norm_map_for`: the floor is palette position 0), so while a zoom slides the window up, every
/// color in the picture rotates through the palette even when nothing else about the picture
/// changes: on the 2026-10-25 path, two palette cycles a second of the drift were the window
/// SLIDING, a tenth of one its WIDENING. Only the window's width matters to what normalization is
/// for — the palette's DENSITY, cycles per iteration — and the palette repeats, so its phase is
/// free. So the phase is carried: each frame adds to the map's offset whatever keeps the color of
/// the window's middle value where the last frame drew it. A slide then recolors nothing (each
/// escape value keeps its color as its feature moves across the screen, as under a fixed palette);
/// a widening recolors values in proportion to their distance from the middle.
///
/// The carry is kept within half a cycle (a whole cycle is invisible), and a view at rest gives it
/// back at [`PHASE_SETTLE_SPEED`], so a still picture is colored by its view alone, the same
/// however it was reached — a uniform rotation of at most half a cycle after a stop. Classic
/// coloring, a change of map kind (dissolved by `palette_fade_step`) and the user's own coloring
/// changing carry nothing. Returns the new state and the phase to add to this frame's offset.
pub(crate) fn phase_carry_step(
    st: PhaseCarry,
    map: NormMap,
    win: Option<(f32, f32)>,
    user_sig: u64,
    at_rest: bool,
    dt_s: f32,
) -> (PhaseCarry, f32) {
    let Some(w) = win else { return (PhaseCarry::default(), 0.0) };
    // ⚠The map as the shader colors it, curve and all (`NormMap::coord`): read as linear, a
    // square-root map's middle value moved 0.08 of a cycle in one frame of a widening deep window
    // (2026-11-23, C2's curves).
    let coord = |m: &NormMap, v: f64| m.coord(v);
    let mut debt = match st.last {
        Some((prev, _, sig)) if sig == user_sig && prev.mode == map.mode && prev.eq.is_some() == map.eq.is_some() => {
            let mid = (w.0 as f64 + w.1 as f64) * 0.5;
            let d = coord(&prev, mid) + st.debt as f64 - coord(&map, mid);
            (d - d.round()) as f32
        }
        _ => 0.0,
    };
    if at_rest {
        let step = PHASE_SETTLE_SPEED * dt_s.clamp(0.0, 0.1);
        debt = if debt.abs() <= step { 0.0 } else { debt - step.copysign(debt) };
    }
    (PhaseCarry { last: Some((map, w, user_sig)), debt }, debt)
}

#[cfg(test)]
#[path = "../tests/unit/render/phase_carry.rs"]
mod phase_carry;

/// How far, in palette cycles, changing map `a` to `b` moves the color of the escape values in
/// window `w`: the largest change over its ends and points between, spaced finely near the floor.
/// Whole cycles are no change — the palette repeats, and the carried phase (`phase_carry_step`)
/// wraps by exactly one — so the change at the window's middle counts only to its nearest whole
/// cycle's distance.
pub(crate) fn map_change(a: &NormMap, b: &NormMap, w: (f32, f32)) -> f32 {
    // As the shader colors it (`NormMap::coord`): read as linear, a square-root map cut to another
    // floor changed by nothing and was drawn as a snap (2026-11-23).
    let coord = |m: &NormMap, v: f64| m.coord(v);
    let (lo, hi) = (w.0 as f64, w.1 as f64);
    let mid = (lo + hi) * 0.5;
    let whole = (coord(b, mid) - coord(a, mid)).round();
    const AT: [f64; 11] = [0.0, 0.001, 0.003, 0.01, 0.03, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0];
    AT.iter()
        .map(|x| lo + (hi - lo) * x)
        .map(|v| (coord(b, v) - coord(a, v) - whole).abs())
        .fold(0.0, f64::max) as f32
}

#[cfg(test)]
#[path = "../tests/unit/render/palette_fade.rs"]
mod palette_fade;

/// Lower bound for the held-frame reprojection scale — how far the last good frame may be MAGNIFIED
/// while a fresh reference builds. `jumped` means a jump stands between the held frame and the view
/// (`frame_plan::hold_jump_next`); see [`crate::tunables::HELD_JUMP_MAX_OCT`] for why the two cases
/// differ.
///
/// ⚠**One definition, one caller.** The freeze path, a worker frame's transform and the two
/// `hold_uv` snapshots (the settled hold gate and the pinned-refresh display gate) all describe the
/// SAME transform; if their floors disagreed the display would contradict its own bookkeeping, so
/// the policy lives here and all four take it through `frame_plan::hold_transform`
/// (`FractadyneApp::hold_transform_for`), which also says which bound applied. ⚠It bounds the
/// SCALE only: the offset stays at the true scale, or the bounded frame lands off the screen.
pub(crate) fn hold_scale_floor(jumped: bool) -> f32 {
    if jumped {
        (-crate::tunables::HELD_JUMP_MAX_OCT as f32).exp2()
    } else {
        9.094_947e-13 // 2^-40 — f32 has room to spare, and a dive must keep its true scale
    }
}

#[cfg(test)]
#[path = "../tests/unit/render/hold_scale_floor_tests.rs"]
mod hold_scale_floor_tests;

/// ⭐**0.5 is Nyquist.** A palette step of more than half a period between neighboring pixels
/// cannot be resolved on screen — past that the banding IS noise. This is the per-PAIR limit; how
/// much of the frame must pass it before the guard engages is `tunables::ALIAS_FRACTION_LIMIT`.
pub(crate) const ALIAS_PHASE_LIMIT: f32 = 0.5;

/// The share of a frame's sampled pixel pairs whose palette step passes Nyquist — the statistic the
/// live-normalization guard decides on.
///
/// `hist` is the frame's step histogram as FRACTIONS of all sampled pairs (bucket 0 = steps under
/// one iteration, bucket `b ≥ 1` = `[2^(b-1), 2^b)`, the last open-ended; see
/// `fractadyne_gpu::CTR_GRAD_HIST`). A pair aliases when its step times `cycle` (palette periods per
/// iteration) exceeds `phase_limit` periods, i.e. when the step exceeds `phase_limit / cycle`. The
/// bucket that threshold falls in is split LOG-uniformly, which is what a log₂ bucket assumes.
///
/// ⭐⭐**Why a fraction and not a mean.** The mean step was diluted by any smooth region in the same
/// frame: a 1.08e66 Julia panel, half cream exterior and half dense body, measured a mean phase of
/// 0.494 against a 0.5 limit and was declined while visibly speckling (2026-09-19). A fraction does
/// not care what the rest of the frame is doing — a body that aliases is counted as aliasing.
pub(crate) fn alias_fraction(
    hist: &[f32; fractadyne_gpu::GRAD_HIST_BUCKETS],
    cycle: f32,
    phase_limit: f32,
) -> f32 {
    let n = fractadyne_gpu::GRAD_HIST_BUCKETS;
    if !(cycle > 0.0) || !(phase_limit > 0.0) {
        return 0.0; // no palette advance ⇒ no step can alias (and guards the division)
    }
    let step = phase_limit / cycle; // the Nyquist step, in iterations per pixel
    if !step.is_finite() {
        return 0.0;
    }
    // Which bucket the threshold falls in, and how much of that bucket lies above it.
    let (b, above_in_b) = if step < 1.0 {
        // Bucket 0 is [0, 1): linear, since a log split has no bottom to anchor to.
        (0usize, (1.0 - step).clamp(0.0, 1.0))
    } else {
        let lg = step.log2();
        let b = (1 + lg.floor() as usize).min(n - 1);
        // Upper edge of bucket b is 2^b; the open last bucket is treated as one more octave wide.
        let above = (b as f32 - lg).clamp(0.0, 1.0);
        (b, above)
    };
    hist[b] * above_in_b + hist[b + 1..].iter().sum::<f32>()
}

#[cfg(test)]
#[path = "../tests/unit/render/alias_fraction_tests.rs"]
mod alias_fraction_tests;

pub(crate) fn norm_window_feed(
    acc: Option<(f32, f32)>,
    reading: (f32, f32),
    mid_walk: bool,
    ema: Option<(f32, f32)>,
) -> (Option<(f32, f32)>, Option<(f32, f32)>) {
    let widened = match acc {
        Some((amn, amx)) => (amn.min(reading.0), amx.max(reading.1)),
        None => reading,
    };
    if mid_walk {
        (Some(widened), ema)
    } else {
        let fed = match ema {
            Some((emn, emx)) => (emn + 0.3 * (widened.0 - emn), emx + 0.3 * (widened.1 - emx)),
            None => widened,
        };
        (None, Some(fed))
    }
}

#[cfg(test)]
#[path = "../tests/unit/render/norm_window.rs"]
mod norm_window;

/// The escaped values' quantile function in an iteration buffer (channel 0 = smooth count, < 0 the
/// inside; coloring plan C6), from every pixel up to 2M of them and an even stride past that.
pub(crate) fn buffer_quantiles(pixels: &[f32]) -> Option<fractadyne_core::coloring::Quantiles> {
    const MAX_SAMPLES: usize = 2_000_000;
    let n = pixels.len() / 4;
    let stride = n.div_ceil(MAX_SAMPLES).max(1);
    let mut v: Vec<f32> = pixels.chunks_exact(4).step_by(stride).map(|p| p[0]).filter(|x| *x >= 0.0 && x.is_finite()).collect();
    v.sort_unstable_by(f32::total_cmp);
    fractadyne_core::coloring::quantiles_of_sorted(&v)
}

/// The escape range a reading may feed to the palette window.
///
/// A reading that describes the whole picture on screen (`complete` — see
/// `MandelbrotParams::norm_complete`) is taken as it is. A mid-walk one is not a smaller copy of
/// the frame's range: its FLOOR is exact (the lowest escapes finish in the first pass that escapes
/// anything) but its TOP is only as high as the walk has reached. Against `fed`, a window measured
/// at the same picture, it may therefore raise the top and never lower it. With nothing fed for
/// this picture there is nothing better, and it is taken as it is.
///
/// ⭐⭐This is what the "breathing" palette was (2026-09-19, a 2e13 autopilot dive, normalize on):
/// a moving view's chunked walk restarts at every refresh, so fed as whole-frame ranges its
/// readings made the window's top a sawtooth — 1,758 → 3,150 → 6,582 → 10,238, then back to
/// 1,758, about 2.5 times a second — and the EMA and the glide turned the sawtooth into a steady
/// swell and shrink of every color on screen.
pub(crate) fn norm_reading_bound(
    reading: (f32, f32),
    complete: bool,
    fed: Option<(f32, f32)>,
) -> (f32, f32) {
    match fed {
        Some((_, top)) if !complete => (reading.0, reading.1.max(top)),
        _ => reading,
    }
}

#[cfg(test)]
#[path = "../tests/unit/render/norm_partial.rs"]
mod norm_partial;

/// One escape-range reading fed to a window under the feed's decision ([`NormFeed`]): the rules
/// the escape range has always followed, shared by the palette's window (`Perf::norm_pal`) so the
/// two lock, hold and re-adopt together.
/// - `Hold`: unchanged, unless the reading broke the hold (`hold_broken`, judged on the escape
///   range by [`norm_hold_break`]): then the reading, outright.
/// - `Adopt` of a reading covering the whole picture: the reading, outright.
/// - `Adopt` mid-walk: the view's range so far, widened against the window in force when that
///   window describes this picture ([`norm_reading_bound`]) — the same view, or one a zoom just
///   came to rest on — and taken as it is after a jump to somewhere else.
/// - `Chase`: the 0.3 EMA ([`norm_window_feed`]) of the reading, a mid-walk one only raising the top.
pub(crate) fn norm_feed_window(
    win: Option<(f32, f32)>,
    reading: (f32, f32),
    nfeed: NormFeed,
    complete: bool,
    same_view: bool,
    hold_broken: bool,
) -> Option<(f32, f32)> {
    match nfeed {
        NormFeed::Hold if hold_broken => Some(reading),
        NormFeed::Hold => win,
        NormFeed::Adopt if complete => Some(reading),
        NormFeed::Adopt => {
            let fed = win.filter(|&f| same_view || !norm_glide_is_reacquire(f, reading));
            Some(norm_reading_bound(reading, false, fed))
        }
        NormFeed::Chase => {
            let reading = norm_reading_bound(reading, complete, win);
            norm_window_feed(None, reading, false, win).1.or(win)
        }
    }
}

/// The palette window's TOP for a reading `[mn, mx]`: the escape value by which fraction `q`
/// (`NORM_TOP_QUANTILE`) of the frame's sampled pixels had escaped, from its fine histogram
/// (`fractadyne_gpu::CTR_NORM_HIST`), kept inside the reading. `q` = 1, no histogram, or too few
/// samples to be a statistic: `mx`, the top of the range.
///
/// ⭐⭐**The top was the slowest pixel, and with any interior in view the slowest pixels escape
/// just under the iteration ask.** A user's zoom to 2^127 (2026-10-25): from 2^93, where a minibrot
/// entered the view, the window's top sat at 91-100% of the ask while 99% of the picture escaped
/// within ~2,500 iterations of its bottom — 77,000 wide, so the picture sat in the first 12% of the
/// palette (black to dark red) and every rise of the ask re-spread it; the jump from 4,650 to 77,527
/// in 0.8 s is the strobe the user saw. The pixels above the quantile keep cycling through the
/// palette at the same density, as every value above a window always has.
pub(crate) fn norm_palette_top(mn: f32, mx: f32, hist: Option<&fractadyne_gpu::NormHist>, q: f64) -> f32 {
    /// Fewer samples than this and a quantile is not a statistic.
    const MIN_SAMPLES: u64 = 64;
    if !(q < 1.0) {
        return mx;
    }
    match hist.filter(|h| h.total() >= MIN_SAMPLES).and_then(|h| h.quantile(q)) {
        Some(t) if t.is_finite() => (t as f32).clamp(mn, mx),
        _ => mx,
    }
}

/// The fine escape histogram's quantiles for the `norm range` trace: where the picture escapes,
/// which the palette window's top is taken from.
pub(crate) fn norm_hist_summary(hist: Option<&fractadyne_gpu::NormHist>) -> String {
    match hist.filter(|h| h.total() > 0) {
        Some(h) => {
            let q = |p: f64| h.quantile(p).unwrap_or(0.0);
            format!(
                "q50 {:.0} q90 {:.0} q98 {:.0} q99 {:.0} q995 {:.0} n {} base {:.0}",
                q(0.5),
                q(0.9),
                q(0.98),
                q(0.99),
                q(0.995),
                h.total(),
                h.base
            )
        }
        None => "q none".to_string(),
    }
}

#[cfg(test)]
#[path = "../tests/unit/render/norm_palette_top.rs"]
mod norm_palette_top;

/// The regional license: how many iterations one settled pass may cover in this cursor BAND.
/// A priced band licenses ×1.25 growth on its best accepted size; an unpriced band inherits HALF
/// its predecessor's license — a cliff can only halve into new territory, never jump — and the
/// very first band starts at the floor. (See `chunk_band_update` for how prices become licenses,
/// and the CHUNK_BANDS tunable for why the ledger is regional at all.)
/// The series-approximation skip this frame can actually USE, given its iteration budget.
///
/// ⭐⭐**SA IS ALL-OR-NOTHING.** It hands the shader the orbit state AT iteration `skip`, so the
/// shader seeds `iter = sa_skip` and then runs `loop { if (iter >= max_iter) { break; } … }`.
/// A skip at or past `max_iter` therefore breaks the loop on entry: every pixel exits with
/// `iter >= max_iter`, is classified as max-iter-exhausted, and colors as INTERIOR. **The whole
/// frame renders BLACK.**
///
/// ⛔That is a real field report (2026-08-25, dual view at 6.2e39×): toggling "Auto-scale
/// iterations with zoom" dropped the budget to **224,000** while the cached reference still
/// carried **`sa_skip = 266,796`**, and the Mandelbrot pane went solid black. The skip is computed
/// against the REFERENCE's orbit length (`series_skip(.., orbit_iter, ..)`), not against this
/// frame's budget, so any change that lowers the budget without rebuilding the reference can
/// invert the two.
///
/// ⭐**Refusing the skip is CORRECT, not a degradation**: without it the frame simply iterates
/// from 0 to `max_iter` the ordinary way and produces the right image, just more slowly. Clamping
/// the skip instead would be WRONG — the coefficients describe the orbit at `skip`, so a truncated
/// skip would seed the wrong state.
/// Does the auto-normalized palette map take the LOG form for this escape range?
///
/// The user's "Log color scale" forces it; a HEAVY-TAILED range takes it regardless. See the note
/// at the call site: linear is right for a narrow high band (the deep field the feature exists
/// for) and badly wrong for a skewed one, where it buries the whole visible exterior in a fraction
/// of a percent of the palette.
///
/// ⭐**Ratio, not span.** `[45075, 63736]` is wide in absolute terms and must stay LINEAR;
/// `[1, 7925]` is narrower in absolute terms and must not. Only the ratio separates them.
/// Whether a settled view with no tile grid for its current picture arms one now (`build_params`):
/// once its budget has converged, before it has any budget at all, whenever the iteration count is
/// the user's, and whenever the frame cannot walk (`walk_possible`: orbit statistics, a
/// non-resumable formula, a device without the state targets), for which tiles are the only way to
/// native resolution. An auto-iteration view that can walk waits for convergence, so its tiles do
/// not starve the adaptive boost of whole-frame readings. The reasons for each are at the call.
pub(crate) fn settle_grid_arms(budget_ok: bool, budget: u64, auto_iter: bool, walk_possible: bool) -> bool {
    budget_ok || budget == 0 || !auto_iter || !walk_possible
}

#[cfg(test)]
#[path = "../tests/unit/render/settle_grid_arms_tests.rs"]
mod settle_grid_arms_tests;

/// The orbit trap's palette window after a reading `new` (`fractadyne_gpu::trap_window`): taken
/// when there is none yet, or when either end moved by more than [`TRAP_WINDOW_HOLD`] of the
/// window; otherwise the window held is kept.
///
/// ⭐**Why it holds.** A view at rest refines by supersampling, which moves every sample a little
/// each frame, so the quantiles wobble by a bucket or two from frame to frame. Followed, each wobble
/// would be a new palette map, and the supersampled average restarts on any change of map
/// (`accum_color_sig`): it would never finish. A real change of view moves the ends far more.
///
/// ⭐⭐**At rest on the view it was taken for (`held`), only [`TRAP_WINDOW_BREAK`] moves it.** The
/// 0.5% and 99.5% quantiles sit in the histogram's thin tails, where the next value can be a long
/// way off: a Multibrot 8 view at 2^79 and 250,000 iterations read its top as 14.58 or 14.89 from
/// one supersample to the next, 6.5% of its 4.6-wide window, past the 5% hold every time. Each
/// flip glided the drawn window for a second, every frame of the glide restarted the average, and
/// the next flip came before it finished: the spinner never stopped (2026-11-07). A view at rest
/// is one picture, so its window is decided once and held, as the escape window is
/// (`norm_feed_decision`); a reading that moves an end by a quarter of the window is a different
/// picture (a window taken before the reference arrived) and replaces it.
pub(crate) fn trap_window_feed(old: Option<(f32, f32)>, new: (f32, f32), held: bool) -> (f32, f32) {
    match old {
        Some((lo, hi)) => {
            let share = if held { TRAP_WINDOW_BREAK } else { TRAP_WINDOW_HOLD };
            let tol = share * (hi - lo).max(1.0 / 16.0);
            if (new.0 - lo).abs() > tol || (new.1 - hi).abs() > tol {
                new
            } else {
                (lo, hi)
            }
        }
        None => new,
    }
}

/// The orbit trap's distribution Equalize colors holds after a reading (coloring plan C6c), under
/// its window's decision ([`trap_window_feed`]): the reading's when the window was taken with it
/// (`window_taken`) or none is held yet; else the one held (a held window's picture is decided, and
/// so is its spread of colors). A reading without a distribution changes nothing.
pub(crate) fn trap_dist_feed(
    held: Option<Box<fractadyne_core::coloring::Quantiles>>,
    reading: Option<fractadyne_core::coloring::Quantiles>,
    window_taken: bool,
) -> Option<Box<fractadyne_core::coloring::Quantiles>> {
    match (reading, held) {
        (Some(q), None) => Some(Box::new(q)),
        (Some(q), Some(_)) if window_taken => Some(Box::new(q)),
        (_, held) => held,
    }
}

/// How far either end of the orbit trap's window must move, as a share of the window, before a
/// reading replaces it ([`trap_window_feed`]).
pub(crate) const TRAP_WINDOW_HOLD: f32 = 0.05;

/// The palette sweeps the inside's fitted window spans (C4): the research prototype's 1.5, which
/// drew the point trap's concentric shading with its bright nuclei.
pub(crate) const INSIDE_FIT_CYCLES: f32 = 1.5;

/// The inside's palette map for its window `(lo, hi)` of trap values (C4): `(cycle, offset)` so
/// that `lo` lands at the palette's offset and `hi` [`INSIDE_FIT_CYCLES`] sweeps later. A window
/// narrower than one histogram bucket is taken as one bucket wide.
pub(crate) fn inside_fit_map(lo: f32, hi: f32, offset: f32) -> (f32, f32) {
    let cycle = INSIDE_FIT_CYCLES / (hi - lo).max(1.0 / fractadyne_gpu::TRAP_HIST_PER_UNIT);
    (cycle, offset - lo * cycle)
}

/// The same, for a view at rest on the view its window was taken for ([`trap_window_feed`]'s
/// `held`): a quarter of the window.
pub(crate) const TRAP_WINDOW_BREAK: f32 = 0.25;

#[cfg(test)]
#[path = "../tests/unit/render/trap_window_feed_tests.rs"]
mod trap_window_feed_tests;

/// Whether method `m` colors by values its frame's own histogram fits (`CTR_TRAP_HIST`, read in
/// `trap_window_drain`): the orbit trap's distances, and the orbit's shape, which shares the
/// histogram (coloring plan F3). The fit is on for it when [`FractadyneApp::own_fit_on`].
pub(crate) fn fits_own_values(m: crate::ColorMethod) -> bool {
    matches!(
        m,
        crate::ColorMethod::OrbitTrap | crate::ColorMethod::OrbitShape
    )
}

/// The palette windows, fed and shown, that COLOR a frame, and so the ones its supersampled average
/// restarts for (`FractadyneApp::accum_windows`): the escape windows, except under the orbit trap,
/// which colors by its own values — its window with "Always fit range" (`fit`), none without
/// (`FractadyneApp::live_norm_window`).
///
/// ⭐The escape window goes on being measured under the orbit trap and moves as the samples do;
/// counted, it restarted the average of a picture it did not color, and so did the trap's own
/// window with the box unticked (2026-11-07).
pub(crate) fn coloring_windows(
    orbit_trap: bool,
    fit: bool,
    escape: [Option<(f32, f32)>; 2],
    trap: [Option<(f32, f32)>; 2],
) -> [Option<(f32, f32)>; 2] {
    if !orbit_trap {
        escape
    } else if fit {
        trap
    } else {
        [None, None]
    }
}

#[cfg(test)]
#[path = "../tests/unit/render/coloring_windows_tests.rs"]
mod coloring_windows_tests;

/// The curve a normalized map of `[mn, mx]` takes under the user's `t`: theirs, but for Linear
/// over a heavy-tailed range (past [`NORM_LOG_AUTO_RATIO`]), which takes the log form (it always
/// has: a linear map there spends the palette on a thin shell).
pub(crate) fn norm_map_transfer(mn: f32, mx: f32, t: fractadyne_core::coloring::Transfer) -> fractadyne_core::coloring::Transfer {
    if t == fractadyne_core::coloring::Transfer::Linear && mx > mn.max(1.0) * NORM_LOG_AUTO_RATIO {
        fractadyne_core::coloring::Transfer::Log
    } else {
        t
    }
}

/// The span of a normalized window `range` wide through the curve `t`, as its map divides the
/// sweeps by: log's as it always was (in f32), the others through `Transfer::apply`.
pub(crate) fn curve_span(range: f32, t: fractadyne_core::coloring::Transfer) -> f32 {
    match t {
        fractadyne_core::coloring::Transfer::Log => (range + 1.0).ln().max(1.0e-6),
        t => (t.apply(range as f64) as f32).max(1.0e-6),
    }
}

/// The window ratio (`mx / max(mn, 1)`) past which the normalized map takes the LOG form
/// ([`norm_map_is_log`]); zoom-video assembly dissolves between the two forms around it.
pub(crate) const NORM_LOG_AUTO_RATIO: f32 = 1000.0;

#[cfg(test)]
#[path = "../tests/unit/render/norm_map_choice.rs"]
mod norm_map_choice;

/// `std::thread::spawn` with a NAME. Every `[crumb]` line and every crash report names the thread
/// that wrote it, and the reference-build workers were unnamed — so the watchdog's last-activity
/// line read `reference built [live]: … [?]`, and a breadcrumb could not be told from one written
/// on another thread. Same failure behavior as `thread::spawn` (it panics if the OS refuses).
pub(crate) fn spawn_named<F: FnOnce() + Send + 'static>(name: &str, f: F) {
    std::thread::Builder::new()
        .name(name.to_string())
        .spawn(f)
        .expect("failed to spawn thread");
}

/// Lower the calling thread's priority one step: the live view's reference work, so it cannot
/// starve the UI thread and the driver's present work on a machine with few cores
/// (`fractadyne_core::worker_priority`, installed at startup). Failure is ignored: the thread then
/// runs at normal priority, as it did before.
pub(crate) fn lower_this_thread_priority() {
    #[cfg(windows)]
    {
        const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;
        unsafe extern "system" {
            fn GetCurrentThread() -> *mut std::ffi::c_void;
            fn SetThreadPriority(thread: *mut std::ffi::c_void, priority: i32) -> i32;
        }
        // SAFETY: GetCurrentThread returns a pseudo-handle for the calling thread that needs no
        // closing; SetThreadPriority only reads it.
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
    }
    #[cfg(target_os = "linux")]
    {
        // Linux keeps a nice value per thread, addressed by its thread id. Raising it needs no
        // privilege; five steps is about a third of the CPU share against a thread at 0.
        // SAFETY: plain syscalls on the calling thread's own id.
        unsafe {
            let tid = libc::gettid() as libc::id_t;
            let nice = libc::getpriority(libc::PRIO_PROCESS, tid);
            libc::setpriority(libc::PRIO_PROCESS, tid, (nice + 5).min(19));
        }
    }
}

pub(crate) fn usable_sa_skip(skip: u32, max_iter: u32) -> u32 {
    if skip >= max_iter { 0 } else { skip }
}

/// A SHORT ESCAPER: a reference that escaped (`!partial`, checked by the callers) well short of the
/// iteration ask it was built for — under half of it. A BLA view runs the series for one anyway
/// (see `sa_short_escaper`).
pub(crate) fn short_escaper_ask(orbit_len: u32, ask: u32) -> bool {
    (orbit_len as u64).saturating_mul(2) < ask.max(1) as u64
}

/// The iteration count a render may run against its reference: the ask, or for a PARTIAL reference
/// (it neither escaped nor repeats: stopped by its build's length cap, the graphics card's orbit
/// limit or `--set ORBIT_LEN_CAP`, or a progressive cold start's first stage) its last sample,
/// `orbit_len - 1`. One rule for the live dispatch (`shader_series`), the borrowed live reference
/// (`live_ref_fields`) and every export (`build_export_request`).
///
/// ⛔Never iterate past a partial reference's end. The shader rebases there, and a pixel that
/// tracked the reference all the way then carries its own O(1) value as δ: its offset from the
/// reference is lost to rounding, and it can escape where it should not. Exports had no cap
/// until 2026-11-03: the deeper Cerebral Spin (bench scene 63, 6.7e152x) at 7.5M iterations on the
/// RTX 3080 (orbit limit 7,452,444) drew an ESCAPED ellipse of 1,828 px inside its central
/// minibrot; with the orbit cut to 1M at a 2M ask, the false escapes came at iteration 1,000,087.
/// An escaped reference's end is sound to rebase at, and a periodic one wraps exactly.
pub(crate) fn partial_ref_cap(partial: bool, ask: u32, orbit_len: u32) -> u32 {
    if partial {
        ask.min(orbit_len.saturating_sub(1))
    } else {
        ask
    }
}

/// The iteration a frame's shader runs to and the series skip it applies, from the view's reference
/// state: `(base, shader_iter, skip)`, `base` being the count before the inversion rescue. One rule
/// for the dispatch (`bp_finish_params`) and the series-collapse check that has to predict it
/// (`build_params`), so the two cannot disagree.
pub(crate) fn shader_series(direct: bool, has_ref: bool, partial: bool, gpu_iter: u32, orbit_len: u32, sa_skip: u32) -> (u32, u32, u32) {
    // Never submit a full-length perturbation iterate without a reference. During the async
    // cold-start (`ref_pt` None) a FRESH view can't reproject the placeholder — there is no
    // frozen frame to reproject — so the shader falls through to a real iterate, but with an
    // empty orbit every pixel runs to `max_iter` against a null reference. At deep zoom with a
    // large `max_iter` (e.g. 500k) that single GPU frame overruns the Windows GPU-watchdog (TDR)
    // timeout → the device is lost → wgpu treats it as fatal and the process aborts. Cap the
    // placeholder to a trivially cheap iterate (a flat interior fill) until the reference lands.
    // Direct mode has no reference by design, so it keeps its full iteration count.
    const PLACEHOLDER_ITER_CAP: u32 = 256;
    let base = if direct {
        gpu_iter
    } else if !has_ref {
        gpu_iter.min(PLACEHOLDER_ITER_CAP) // no reference yet → cheap flat placeholder (TDR-safe)
    } else if partial {
        // Coarse (truncated) reference from a progressive cold start: cap at orbit_len-1 so the
        // shader never rebases past the short reference into df32-inaccurate territory (which
        // speckles at extreme depth) — a clean partial image (fast escapers correct, the rest
        // interior) until the full reference lands and refines it. (Do NOT cap escaped-short
        // references: those pixels ESCAPE, they don't rebase-glitch — the deep-exterior "tiles"
        // were the BLA/SA issue, fixed in `finish_reference`. Capping an escaped-short reference
        // instead collapses every late-escaping BOUNDARY pixel to interior → a hard black border
        // with no filament detail around a deep minibrot.)
        partial_ref_cap(true, gpu_iter, orbit_len)
    } else {
        gpu_iter
    };
    // ⭐Rescue the SA-skip INVERSION (device loss crash-1789092955, 2026-09-11): if the throttle
    // sized this dispatch's budget below the reference's SA skip, `usable_sa_skip` would refuse it
    // and the shader would grind from iteration ZERO — the lethal frame. `sa_skip_rescue` raises
    // the budget above the skip so it stays applied, but only when that is the cheaper path (an
    // ordinary small-skip frame is untouched). Self-correcting: the cheap frame lets the throttle
    // grow the budget past the skip, after which normal skip-applied rendering resumes.
    let shader_iter = if !direct && has_ref { sa_skip_rescue(base, sa_skip, orbit_len) } else { base };
    (base, shader_iter, usable_sa_skip(sa_skip, shader_iter))
}

/// The share of a frame's nominal iterations its pixels can really run past the series skip: the
/// span from the skip to the end of the reference (or of the shader's count, if that is sooner),
/// over the shader's count. Near 1 without a skip; tiny when the skip lands just short of an
/// escaped reference's end, where every pixel escapes within a few iterations of it.
pub(crate) fn series_share(shader_iter: u32, orbit_len: u32, skip: u32) -> f32 {
    let reach = shader_iter.min(orbit_len.max(1));
    reach.saturating_sub(skip) as f32 / shader_iter.max(1) as f32
}

/// Octaves past the radius its build validated a series for that a view may still apply it
/// ([`series_fits`]): the BLA tree's own zoom-out headroom (it is built at twice the `dc_max` the
/// view needs). The build keeps a skip while |C|·|δc|² < 2^`SA_EPS_LOG2` (−16) · |A|, so one octave
/// out costs two of those sixteen bits.
pub(crate) const SERIES_RADIUS_SLACK_LOG2: f64 = 1.0;

/// Whether a series validated out to |δc| = 2^`built_log2_dc` may seed the pixels of a view that
/// asks 2^`view_log2_dc` of it ([`series_log2_dc`]). A series is valid inside its radius, so any
/// zoom in or nearby pan keeps it; a view wider by more than [`SERIES_RADIUS_SLACK_LOG2`] — or
/// either side not a number, or no radius recorded (`NEG_INFINITY`) — is refused it.
pub(crate) fn series_fits(built_log2_dc: f64, view_log2_dc: f64) -> bool {
    view_log2_dc <= built_log2_dc + SERIES_RADIUS_SLACK_LOG2
}

/// Added to twice the last share before a rise counts as a [`series_collapse`] (a share, 0..1).
pub(crate) const SERIES_COLLAPSE_SLACK: f32 = 0.02;

/// A SERIES COLLAPSE: this frame's [`series_share`] is more than twice the last real frame's (plus
/// [`SERIES_COLLAPSE_SLACK`]), so its pixels iterate many times more of the reference than the
/// frames the budget was measured on — a cost the budget cannot see, being NOMINAL (pixels × the
/// iteration range, the skip's region included). crash-1792627197 (2026-10-21): a Home glide from
/// 2^248 rendered with a 298,404-iteration skip on a 298,416-sample escaped reference (share
/// 2e-5): every pixel escaped ~70 iterations later, readings said 0.2 ms for 2e11 steps, and the
/// budget sat at its 3e11 ceiling. The skip then went (share 0.61) and one 1.5e11-step pass sized
/// on that budget lost the device. `prev` is the last real frame's share and the skip it applied
/// (`None`: none to compare).
///
/// ⭐**NO SKIP ON THE MEASURED FRAMES, NO COLLAPSE.** Without a skip the share is only the escaped
/// reference's length over the ask (`min(ask, len) / ask`), and a pixel runs to its own escape
/// whatever the length, rebasing past the end, so a longer short reference costs no more per
/// nominal step. The shallow references of a zoom or of the dual view's Julia panel change length
/// from frame to frame (200 → 483 at a 5,000 ask: 4% → 11%), and each such "collapse" reset a
/// converged budget to the bootstrap and held a frame: 14 of the 55 in the user's log were "skip
/// 0 → 0" (2026-11-18).
pub(crate) fn series_collapse(prev: Option<(f32, u32)>, now: f32) -> bool {
    prev.is_some_and(|(p, skip)| skip > 0 && now > 2.0 * p + SERIES_COLLAPSE_SLACK)
}

#[cfg(test)]
#[path = "../tests/unit/render/series_collapse_tests.rs"]
mod series_collapse_tests;

#[cfg(test)]
#[path = "../tests/unit/render/series_radius_tests.rs"]
mod series_radius_tests;

/// Rescue a dispatch from the SA-skip INVERSION that lost the device on 2026-09-11
/// (`crash-1789092955-0`, a beta.96 parabolic bulb-root exact point). A non-escaping view pins its
/// reference at the cap, so SA computes a skip covering nearly the whole orbit; when the frame-cost
/// throttle then sizes a dispatch's budget BELOW that skip, [`usable_sa_skip`] refuses it and the
/// shader grinds from iteration ZERO across the whole budget — the 1.86e10-step, 33-second frame that
/// tripped the watchdog.
///
/// ⭐The escape: when the skip is that large, APPLYING it and rendering only the window between the
/// skip and the reference's usable end (`orbit_len − 1`) is far cheaper than the from-zero grind, so
/// raise the budget just above the skip to keep it applied. Returns the (possibly raised)
/// `shader_iter`.
///
/// ⚠**Fires ONLY when applying the skip is genuinely the cheaper path** (`post-skip window <
/// from-zero grind`), so an ordinary small-skip deep frame — where the throttle's window bound IS the
/// right actuator — is returned untouched. Also a no-op when the skip reaches the reference's end
/// (no window past it) or was not going to be refused at all. Pinned by `render::sa_skip_budget`.
pub(crate) fn sa_skip_rescue(shader_iter: u32, sa_skip: u32, orbit_len: u32) -> u32 {
    let post_skip_cap = orbit_len.saturating_sub(1);
    // ⚠`>=`: `usable_sa_skip` refuses a skip that REACHES the count, not only one past it. With `>`
    // a moving ask that fell exactly onto the skip (298,406 = 298,406 at the 2026-10-21 Home glide
    // repro's first frame) was refused unrescued and iterated from zero.
    let inverted = sa_skip >= shader_iter // the budget is at or below the skip ⇒ refusal
        && post_skip_cap > sa_skip // there is a window past the skip inside the reference
        && post_skip_cap - sa_skip < shader_iter; // and applying the skip is the cheaper path
    if inverted { post_skip_cap } else { shader_iter }
}

#[cfg(test)]
#[path = "../tests/unit/render/sa_skip_budget.rs"]
mod sa_skip_budget;

#[cfg(test)]
#[path = "../tests/unit/render/chunk_band_end_tests.rs"]
mod chunk_band_end_tests;

/// The series approximation a walk's first pass seeds from, as bits for the walk's identity: the
/// skip and every coefficient (FNV-1a over their bit patterns). Two seeds that differ in any bit
/// seed different pixels, so they are different walks.
pub(crate) fn series_seed_bits(sa: &fractadyne_core::SeriesSkip) -> u64 {
    let words = std::iter::once(sa.skip)
        .chain(sa.a.iter().map(|v| v.to_bits()))
        .chain([sa.a_exp as u32])
        .chain(sa.b.iter().map(|v| v.to_bits()))
        .chain([sa.b_exp as u32])
        .chain(sa.c.iter().map(|v| v.to_bits()))
        .chain([sa.c_exp as u32]);
    words.fold(0xcbf2_9ce4_8422_2325u64, |h, w| (h ^ u64::from(w)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Texels a settled mode-2 walk pass starting at `start` is CHARGED for: `max(running, knee)`
/// from this walk's own count, never more than the frame's `all_px`. The whole frame when the bound
/// does not apply: no reading of walk `walk` yet (`bound` is another walk's, or none), a pass that
/// starts BEFORE the reading's cursor (only later passes are bounded — a pixel never restarts
/// within a walk, so the count can only fall), or no occupancy knee for this adapter.
///
/// ⚠Charging the KNEE below it is what keeps the worst case where it was: a dispatch narrower
/// than the knee does not get cheaper per step, it gets latency-bound (the calibration ceiling's
/// own `min(1, px / knee)` term). So `max(running, knee) × window ≤ budget` bounds a pass exactly
/// as `all_px × window ≤ budget` did, for the frames where `running` is honest — which the walk
/// number and the cursor make it.
pub(crate) fn walk_charged_px(
    all_px: u64,
    knee: u64,
    walk: u64,
    start: u32,
    bound: Option<(u64, u32, u32)>,
) -> u64 {
    match bound {
        Some((w, at, running)) if knee > 0 && walk != 0 && w == walk && start >= at => {
            (running as u64).max(knee).min(all_px)
        }
        _ => all_px,
    }
}

/// The cost a step-bounded walk's opening pass is sized at, ns per pixel-step: the export's
/// unobserved prior (`STEP_PRIOR_NS`), above the worst the RTX 3080 has shown. ⛔Never a cost learned
/// from an earlier opening pass: its wall over every pixel × its cap UNDERSTATES a step wherever
/// pixels finish inside the cap. Learned so at the 2^704 view (most pixels escape early) it read
/// 0.011 ns, ~20× under, and the next walk opened at 32,768 steps over 3.1M pixels: 2.2 s
/// (2026-10-30).
pub(crate) const STEP_WALK_PRIOR_NS: f64 = 1.5;
/// A step-bounded pass never asks fewer steps of a pixel: a bounded pass count. (On a card measured
/// too slow for it, fewer: [`walk_min_cap`].)
pub(crate) const STEP_WALK_MIN_CAP: u32 = 16;
/// The most a least-cap pass may cost on a card the speed check measured ([`walk_min_cap`]), ms.
pub(crate) const STEP_WALK_FLOOR_MS: f64 = 200.0;

/// ⭐A step-bounded pass's least cap: [`STEP_WALK_MIN_CAP`], unless the card's measured floatexp cost
/// (`card_ms_per_step`, ms a step; 0 = unmeasured) says that many steps over the `charged_px` pixels
/// would take more than [`STEP_WALK_FLOOR_MS`] — then what takes that long, at least 1 (2026-11-10).
/// On Venus (GeForce GT 650M, OpenGL, 1.17e-4 ms a floatexp step) 16 steps over the knee's 524,288
/// pixels charged were 8.4e6 steps against a 4e6 budget, ~1.2 s a pass, and an opening pass over the
/// whole 1971x1470 frame 4.6e7, up to 1,993 ms: the floor, not the budget, sized them. Every other
/// card measured keeps 16 (Eris's floatexp, 1.18e-5, affords 32 over the knee).
pub(crate) fn walk_min_cap(card_ms_per_step: f64, charged_px: u64) -> u32 {
    if !(card_ms_per_step.is_finite() && card_ms_per_step > 0.0) {
        return STEP_WALK_MIN_CAP;
    }
    let affordable = STEP_WALK_FLOOR_MS / (card_ms_per_step * charged_px.max(1) as f64);
    (affordable as u32).clamp(1, STEP_WALK_MIN_CAP)
}
/// …nor more than this: a thin tail is one chain of dependent steps at 2–7 µs a step whatever its
/// pixel count (the export's `STEP_MAX_FOLLOW_CAP`; ~230 ms at the slowest chain measured).
pub(crate) const STEP_WALK_MAX_CAP: u32 = 32_768;
/// A step-bounded walk still running after this many passes is counting wrong (every pass moves a
/// running pixel at least `walk_min_cap` steps, and caps double): it is ended, not left spinning.
pub(crate) const STEP_WALK_MAX_PASSES: u32 = 4_096;

/// The step cap of a step-bounded settled walk's next pass (`WALK_STEPS`). The opening pass
/// (`fresh`) runs every one of `all_px` pixels, sized for `target_ms` at [`STEP_WALK_PRIOR_NS`].
/// Every later pass FOLLOWS the last one priced (`last`: its cap and wall, ms): `cap × target /
/// wall`, at most doubling. The pixels still running ran that whole cap, so following it does at
/// most twice their work, whatever the BLA does (`LiveTwin::walk_steps`, the export's
/// `StepPricer::cap_for`). A wall of 0 is the cheapest pass there is (it completed before a frame's
/// interval was added to it: only a harness that drives frames with no time between them prices
/// one so), so it doubles.
pub(crate) fn walk_step_cap(fresh: bool, all_px: u64, last: (u32, f64), target_ms: f64) -> u32 {
    let (lo, hi) = (f64::from(STEP_WALK_MIN_CAP), f64::from(STEP_WALK_MAX_CAP));
    let target = if target_ms.is_finite() && target_ms > 0.0 { target_ms } else { 1.0 };
    let (cap, wall) = last;
    if !fresh && cap > 0 && wall.is_finite() && wall >= 0.0 {
        let grow = if wall > 0.0 { (target / wall).min(2.0) } else { 2.0 };
        return (f64::from(cap) * grow).clamp(lo, hi) as u32;
    }
    (target * 1.0e6 / STEP_WALK_PRIOR_NS / all_px.max(1) as f64).clamp(lo, hi) as u32
}

/// Fold one counter reading into the walk's running bound (`Perf::chunk_running`). Only a reading
/// of the CURRENT walk (`reading_walk == walk`, nonzero: the pass counted) moves it; within a walk
/// the bound keeps the smallest count at the furthest cursor, whatever order readings land in.
pub(crate) fn walk_running_feed(
    cur: Option<(u64, u32, u32)>,
    walk: u64,
    reading_walk: u64,
    reading_cursor: u32,
    reading_running: u32,
) -> Option<(u64, u32, u32)> {
    if reading_walk == 0 || reading_walk != walk {
        // Not counted, or another walk's: keep the bound only if it is this walk's.
        return cur.filter(|&(w, _, _)| w == walk);
    }
    Some(match cur {
        Some((w, at, n)) if w == walk => (w, at.max(reading_cursor), n.min(reading_running)),
        _ => (walk, reading_cursor, reading_running),
    })
}

/// Re-sends a finished settled walk may spend on its complete reading (`tail_read_retry`). The
/// counter readback arms only when idle, so about every other pass goes out unarmed; one empty tail a
/// frame lands the reading within a few frames. Past this the reading is not coming, and
/// supersampling's own wait gives up too (`ACCUM_DECIDE_WAIT_FRAMES`).
pub(crate) const TAIL_READ_RETRIES: u32 = 30;

/// Does a finished settled walk re-send its EMPTY tail pass this frame (under a fresh probe nonce,
/// as a finished pin does)? Only while its complete reading has not landed — `read_sig` (the last
/// complete reading's signature) is not this frame's `submit_sig` — and not once a supersampling run
/// is under way: its samples are walks of the same view and need no reading of their own.
pub(crate) fn tail_read_retry(
    interacting: bool,
    accumulating: bool,
    read_sig: u64,
    submit_sig: u64,
    retries: u32,
) -> bool {
    !interacting && !accumulating && read_sig != submit_sig && retries < TAIL_READ_RETRIES
}

/// Does restarting the chunk walk CLEAR the band ledger? `prev_*` are the walk being replaced:
/// its `chunk_sig` and its jitter-free `chunk_walk_view`.
///
/// Only a settled restart into ANOTHER VIEW clears it ("its prices describe another walk").
/// - Not during interaction: pinned refreshes of a glide are the same orbit (see the call site).
/// - ⭐Not when only the supersampling JITTER moved: a new sample is the same view at a sub-pixel
///   offset, so the bands are the same orbit's bands. Clearing there made every one of a settle's
///   24 samples re-climb every band from the floor (~90 of ~158 frames a sample at 9.3e78×,
///   2026-10-07).
/// - A walk that never ran (`prev_sig` zeroed — fresh state, or a harness forcing a restart)
///   clears as before: a zero sig says nothing about the view.
pub(crate) fn chunk_restart_clears_ledger(
    prev_sig: WalkSig,
    prev_view: WalkSig,
    sig: WalkSig,
    view: WalkSig,
    interacting: bool,
) -> bool {
    let jitter_only = prev_view == view && prev_sig != WalkSig::NONE;
    prev_sig != sig && !interacting && !jitter_only
}

#[cfg(test)]
#[path = "../tests/unit/render/chunk_bands.rs"]
mod chunk_bands;
#[cfg(test)]
#[path = "../tests/unit/render/wall_shed.rs"]
mod wall_shed;

/// Reference-length COLLAPSE: the new orbit is short-and-COMPLETE (`!partial` — the rebase
/// machinery is live and pixels run their full budget through it) at under 1/1.5 of the old
/// length. Such an install invalidates the measured cost model wholesale — per-step cost explodes
/// when a 90-sample escaped orbit serves a millions-deep pixel ask (crash-1786506241) — so
/// `install_recompute` derates the budget to at most the bootstrap. Smooth zoom-out re-picks
/// shrink ~×0.85 per install and stay under the margin; a shrinking PARTIAL lowers the pixel
/// clamp (cost scales down with it) and is exempt. Pure so the unit checks below can pin it —
/// the interactive wheel-jump that trips it has no scripted repro.
pub(crate) fn install_collapse(old_len: u32, new_len: u32, new_partial: bool) -> bool {
    old_len > 0 && !new_partial && (new_len as u64) * 3 < (old_len as u64) * 2
}

#[cfg(test)]
#[path = "../tests/unit/render/install_derate_tests.rs"]
mod install_derate_tests;

/// Which discontinuity a reference install is (`install_recompute`'s three triggers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DerateTrigger {
    /// A partial orbit replaced by a longer COMPLETE one: the pixel clamp lifts.
    ClampLifted,
    /// A ×1.5 length jump that is not pure partial growth.
    LengthJump,
    /// [`install_collapse`].
    LengthCollapse,
}

impl DerateTrigger {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ClampLifted => "clamp lifted",
            Self::LengthJump => "length jump",
            Self::LengthCollapse => "length collapse",
        }
    }
}

/// What a reference install does to the view's frame budget `cur`: `Some(budget)` to derate it to,
/// `None` to leave it. `old_skipped` = the outgoing reference gave its pixels skipped iterations (a
/// series skip, a BLA tree, a renormalized step); `bootstrap_cap` is `TDR_BOOTSTRAP_STEPS`, `floor`
/// the budget floor.
///
/// ⛔⭐**AN UNMEASURED BUDGET (0) IS LEFT UNMEASURED.** Zero is "nothing measured in this mode yet",
/// and the next dispatch is sized by the opening guess (`pricing::bootstrap_steps`, never above
/// `bootstrap_cap`), which is already as far as a collapse caps a measured budget. The guard was
/// `cur == 0 || derated < cur`, and since beta.48 lowered the derate's floor from the bootstrap to
/// `TDR_MIN_STEPS` it turned 0 into `(0 / 8).max(floor)` = the FLOOR, 100× under the opening guess.
/// A mode switch leaves the budget at 0 and the new mode's first reference installs a frame later,
/// so every direct ↔ perturbation crossing whose new orbit differed in length by ×1.5 dropped the
/// view to 32×22 px of a 2941×1988 panel for seconds (user's log 2026-11-18 +51.1 s: "dispatch
/// ceiling released on v0: budget 4.000e6", five seconds to climb back).
///
/// ⭐**A JUMP OR A COLLAPSE PRICES A LOST SKIP, SO ONE FROM A REFERENCE THAT SKIPPED NOTHING DERATES
/// NOTHING.** The two length triggers exist because a budget measured while the reference let pixels
/// skip most of their iterations misprices the next frame when the new reference cannot
/// (crash-1786506241: millions → 90 samples, BLA coverage lost, a 3e11 budget at rebase-grind
/// cost). Where the outgoing reference skipped nothing, every pixel already ran each iteration it
/// counted, a different orbit cannot make a nominal step dearer beyond the cost of a rebase, and the
/// ceiling (`calibration`) still bounds the dispatch. Shallow references are short escaped orbits
/// whose length jitters by more than ×1.5 from one center to the next (134 → 222 → 153), and the
/// dual view's Julia panel re-picks one every frame while the cursor drives c: in the user's log
/// that took its budget from 7.4e10 to 5e7 in half a second (+38.7 s), and the panel to 98×115 px.
/// The clamp lift keeps its derate regardless (the 2.6e72× spar crash).
pub(crate) fn install_derate(
    cur: u64,
    trigger: DerateTrigger,
    old_skipped: bool,
    bootstrap_cap: u64,
    floor: u64,
) -> Option<u64> {
    if cur == 0 || (trigger != DerateTrigger::ClampLifted && !old_skipped) {
        return None;
    }
    let derated = match trigger {
        DerateTrigger::LengthCollapse => (cur / 8).min(bootstrap_cap).max(floor),
        DerateTrigger::ClampLifted | DerateTrigger::LengthJump => (cur / 8).max(floor),
    };
    (derated < cur).then_some(derated)
}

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

/// One AIMD step of the deep-motion resolution scale, from a REAL re-iterate frame's interval.
///
/// Pure so the thresholds can be pinned by test — extracted from `build_params` after an external
/// review pointed out there was no coverage of it at all, and that its two hard-coded bounds encode
/// a 60 Hz assumption. `dt_ms` must already have the deliberate `fps_cap` sleep discounted (see
/// `Perf::cap_sleep_ms`); passing the raw interval is what made a 30 fps cap ratchet this to the
/// floor every session.
///
/// Above 24 ms: cut proportionally toward a ~20 ms interval. Cost goes as res², so scale by
/// `sqrt(target/dt)` — one step, not a hunt. Below 17 ms the frame fit a vsync, so grow gently.
/// Between them, hold: a deadband is what lets it settle instead of oscillating.
///
/// ⚠**Two limits of this signal, both measured on 2026-09-17 and both open** (they bound how
/// well any controller reading the frame INTERVAL can do — see `design/live-zoom-smoothing.md`):
///
/// - The interval is QUANTIZED by vsync: a frame either fits (~17 ms) or misses (~33 ms), so the
///   17..24 ms deadband meant to let this settle is often unreachable and the loop can only find
///   the edge by growing into a miss. A remembered "last miss" ceiling was tried to damp that
///   sawtooth and REJECTED: it cost more sharpness than the late frames were worth, in both the
///   pixel-bound case (0.88 → 0.70 of native) and the case below, where it bought nothing at all.
/// - The interval is not attributable. At a high zoom rate the per-frame cost that is NOT pixels
///   dominates: the same shallow view renders at 17.9 ms at full resolution at 1.0× and costs
///   22–23 ms at a THIRD of the pixels at 4.0× — four times the cost per pixel, with the
///   reference lookahead ruled out by an A/B. Cutting resolution against that cost loses detail
///   and buys nothing, and frames parked in the deadband cannot climb back out.
///
/// The fix for both is the GPU iterate TIMESTAMP, which is unquantized and attributable to
/// pixels; it is the next lever, not a late change to a controller that measures well elsewhere.
pub(crate) fn motion_res_step(cur: f64, dt_ms: f64, floor: f64) -> f64 {
    if dt_ms > 24.0 {
        (cur * (20.0 / dt_ms).sqrt()).max(floor)
    } else if dt_ms < 17.0 {
        (cur + 0.02).min(1.0)
    } else {
        cur
    }
}

#[cfg(test)]
#[path = "../tests/unit/render/present_throttle_tests.rs"]
mod present_throttle_tests;

/// The settled repaint beat while the view is not quiescent. Ordinarily 4× the frame EMA held to
/// 250–1000 ms, so a settling view is not redrawn at full rate (the color pass is uncached).
///
/// ⭐⭐**But while a chunk pass is IN FLIGHT the beat must stay UNDER `CHUNK_DRAIN_DT_MS`.** The pass
/// is released only by a QUICK PRESENT (`last_dt_ms < CHUNK_DRAIN_DT_MS` — the proof the queue
/// drained), and a deliberate idle longer than that makes the drain unsatisfiable: every following
/// interval is accumulated as the pass's cost, the ledger sheds at the lethal band on the second
/// frame, and the wall-aware floor — a running MINIMUM — collapses the window and never recovers.
/// 2026-09-11, at a parabolic exact point with beta.97's rescue keeping the GPU idle: `size=2`
/// passes each "costing" ~1 s of pure idle, 243 sheds over ~700 s, the walk crawling at two
/// iterations per release toward a 7.45M-iteration skip. The walk's own comment ("keep repaints
/// coming so the drain frames actually happen") was defeated by this beat three screens later.
/// Under the threshold an idle GPU drains on the next present, while a busy one still blocks the
/// present — so `acc` measures GPU time again, which is the only thing it was ever meant to.
pub(crate) fn walk_repaint_ms(pass_in_flight: bool, frame_ms: f64) -> f64 {
    if pass_in_flight { WALK_REPAINT_MS } else { (frame_ms * 4.0).clamp(250.0, 1000.0) }
}

/// The beat while a pass is in flight: one vsync. Must be below `CHUNK_DRAIN_DT_MS` — pinned by
/// `walk_repaint`, so raising this or lowering the threshold goes red rather than quietly
/// re-creating the crawl.
pub(crate) const WALK_REPAINT_MS: f64 = 16.0;

#[cfg(test)]
#[path = "../tests/unit/render/walk_repaint.rs"]
mod walk_repaint;

/// A window's DPI state for one frame: the scale factor and the LOGICAL size egui reports.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct DpiState {
    pub ppp: f32,
    pub logical: [f32; 2],
}

impl DpiState {
    /// Physical pixels — what the swapchain is actually sized to, and the number that grows in
    /// the field report.
    pub fn physical(&self) -> [f32; 2] {
        [self.logical[0] * self.ppp, self.logical[1] * self.ppp]
    }
}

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
#[path = "../tests/unit/render/render_quiescent_tests.rs"]
mod render_quiescent_tests;

#[cfg(test)]
#[path = "../tests/unit/render/controller_props.rs"]
mod controller_props;

#[cfg(test)]
#[path = "../tests/unit/render/reuse_tests.rs"]
mod reuse_tests;

#[cfg(test)]
#[path = "../tests/unit/render/coarse_preview_gate_tests.rs"]
mod coarse_preview_gate_tests;
