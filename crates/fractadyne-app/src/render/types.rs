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
