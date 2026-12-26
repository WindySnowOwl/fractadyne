//! The render path's shared types: the frame cost and its classification, the tile grid and its key, the corrected iteration, the recompute's inputs and result, the reuse reference, the trajectory and glide, and what a normalized render mapped by.

use super::*;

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
pub(crate) struct BudgetPlan {
    /// Native-resolution texel count of the ask (before `res_scale`).
    pub(crate) px: u64,
    /// Perturbation-priced frame (df32/floatexp) rather than direct.
    pub(crate) is_pert: bool,
    /// The per-frame step budget the watchdog controller granted.
    pub(crate) budget: u64,
    /// Hard iteration ceiling for the ask (`MAX_ITER_LIMIT` on both branches).
    pub(crate) iter_cap: u32,
    /// This frame's live iteration ask (budget-capped, boost-applied).
    pub(crate) gpu_iter: u32,
    /// The ask the frame's normalization signature was made from (`view_norm_sig`), for the frame
    /// that installs a reference after it to make it again.
    pub(crate) sig_ask: u32,
}

/// `bp_chunk_tiling`'s output: this frame's chunked-walk dispatch (if the frame is
/// chunk-governed) and whether the budget-climb probe forced a re-measure.
pub(crate) struct ChunkPlan {
    /// The iteration range `[cursor, end)` this frame dispatches; `None` = not chunk-governed.
    pub(crate) chunk_range: Option<[u32; 2]>,
    /// The walk's pass index (dedupe key for the GPU).
    pub(crate) chunk_idx: u32,
    /// The budget-climb probe fired: this frame re-measures under an unchanged key.
    pub(crate) probe_fired: bool,
    /// A real pass was planned here: a chunk pass or the probe. Whether it DISPATCHES is decided
    /// once, after the freeze verdict (`bp_finish_params`, the one `fe_dispatch_frame` stamp).
    pub(crate) pass: bool,
}

/// `bp_present_gate`'s output: the frame's hold/reveal decision plus the settled-cost
/// bootstrap flag and the color-pass AA widening.
pub(crate) struct PresentGate {
    /// Take the hold snapshot THIS frame (first gated frame of a compose).
    pub(crate) hold_copy: bool,
    /// Serve the held snapshot instead of the live texture.
    pub(crate) display_hold: bool,
    /// The hold is a pin-continue/dirty-texture hold, not a compose hold.
    pub(crate) pin_gate: bool,
    /// Color-pass box-filter width when true supersampling wasn't affordable.
    pub(crate) aa_filter: u32,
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
pub(crate) enum RefSource {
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
pub(crate) struct RefFields {
    pub(crate) ref_offset: RefOffset,
    pub(crate) orbit: std::sync::Arc<Vec<[f32; 4]>>,
    pub(crate) orbit_len: u32,
    pub(crate) crit: std::sync::Arc<Vec<[f32; 4]>>,
    pub(crate) sa: fractadyne_core::SeriesSkip,
    pub(crate) rn: Option<fractadyne_core::RenormStep>,
    pub(crate) rn_bla: std::sync::Arc<Vec<[f32; 4]>>,
    pub(crate) bla: std::sync::Arc<Vec<[f32; 4]>>,
    pub(crate) bla_on: u32,
    /// The masses' momentum's V samples (`RecomputeResult::masses_v`); empty without momentum.
    pub(crate) masses_v: std::sync::Arc<Vec<[f32; 4]>>,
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
pub(crate) fn renorm_uniform(step: Option<&fractadyne_core::RenormStep>) -> fractadyne_gpu::Renorm {
    step.map(fractadyne_gpu::Renorm::from_step).unwrap_or_default()
}

/// Turn a completed reference recompute into the GPU request's reference fields: the δ-offset of the
/// view center from the reference, the orbit, the series-approximation skip, and the BLA table.
pub(crate) fn assemble_ref_fields(vp: &Viewport, precision: usize, delta_exp: i32, res: RecomputeResult) -> RefFields {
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
#[path = "../../tests/unit/render/types/frame_cost_tests.rs"]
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
    /// Width in base px of the picture the grid draws over, set with `geo`.
    pub seed_w: u32,
    /// The grid's number (`Perf::grid_seq`), set with `geo`, and how many pieces it has sent: its
    /// tiles' places in one reading of the picture they draw (`render::grid_colors`).
    pub id: u64,
    pub sent: u32,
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
