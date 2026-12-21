//! The BLA (bilinear approximation) tables: the nodes, the aux aggregates, level 0, the merges, the builders, the GPU packing, and `bla_iterate*`.

use super::*;

// ---------------- BLA (bilinear approximation) -----------------------------------
// Skips iterations *throughout* the orbit (series approximation only skips the start). While
// |δz| is small the Mandelbrot step δz' = 2Zδz + δz² + δc is ≈ linear: δz' ≈ Aδz + Bδc with
// A = 2Z, B = 1, dropping δz². Consecutive linear steps compose, so a binary tree of merged
// steps lets a pixel skip 2^l iterations at once whenever |δz| ≤ the merged validity radius.
// (Zhuoran's BLA, as used in Kalles Fraktaler 2+ / Fraktaler-3.)

/// One BLA node: the linear map `δz' = A·δz + B·δc`, valid while `|δz| ≤ r`, covering `span`
/// consecutive reference iterations starting at this node's (aligned) index.
///
/// The `agg_*` fields are the per-node **aux coloring aggregates** over the node's landing iterates
/// `Z_{start+1..=start+span}` (a pure function of the reference orbit, since `z_k ≈ Z_k` while the
/// skip is valid): the min trap distance, the Σ triangle-inequality terms, and the Σ stripe terms.
/// A pixel folds these into its running aux stat in O(1) on a skip (aux⇄BLA coexistence) instead of
/// dropping the skipped iterations. They compose associatively in [`bla_merge`] (min / sum).
#[derive(Clone, Copy)]
pub struct BlaNode {
    pub a: CFloatExp,
    pub b: CFloatExp,
    pub r: FloatExp,
    pub span: u32,
    pub agg_trap: f64,
    pub agg_tia: f64,
    pub agg_stripe: f64,
    /// The stripe TAIL's window-weighted sum over the same range ([`merge_stripe`] with
    /// `AuxAggParams::stripe_tail_alpha`; the plain sum when that is 0): what a BLA skip folds
    /// exactly with the tail on. GPU: the node's fifth vec4, `.x`.
    pub agg_window: f64,
    /// The inside's own trap's min distance over the same range (`AuxAggParams::trap_in`), or the
    /// trap's (`agg_trap`) when the inside has none. GPU: the node's fifth vec4, `.y`.
    pub agg_trap_in: f64,
    /// The trap's nearest approach over the same range with every hit aged by the trap's tail
    /// (`AuxAggParams::trap_tail`, F4 part 5): min over the range of each distance grown by
    /// 2^(iterations from it to the range's end / tail) ([`crate::coloring::trap_tail_age`],
    /// [`crate::coloring::merge_trap_aged`]); the plain minimum with the tail off. GPU: the node's fifth vec4, `.z`; the inside's own, `.w`.
    pub agg_trap_aged: f64,
    pub agg_trap_in_aged: f64,
}

/// Coloring parameters the per-node aux aggregates depend on. Only the `agg_*` lanes depend on
/// these (not the A/B/r geometry), so they can be recomputed cheaply when coloring changes while
/// the tree geometry stays cached. `Default` yields inert values for callers that don't fold aux.
#[derive(Clone)]
pub struct AuxAggParams {
    pub trap_type: crate::coloring::TrapType,
    /// Where the trap sits, turned and sized (F4), as the shape uses it
    /// ([`TrapPlace::for_shape`](crate::coloring::TrapPlace::for_shape)): what the frame's
    /// `trap_dist` measures from, so the aggregates measure from the same trap.
    pub trap_place: crate::coloring::TrapPlace,
    /// The inside's own trap, when it has one (`Trap::inside`): the fifth vec4's `.y` lane
    /// measures from it; else that lane repeats the trap's.
    pub trap_in: Option<(crate::coloring::TrapType, crate::coloring::TrapPlace)>,
    /// The view's outline, which a [`TrapType::Outline`](crate::coloring::TrapType::Outline) trap
    /// measures from (coloring plan F4, part 4).
    pub outline: Option<std::sync::Arc<crate::outline::Outline>>,
    pub stripe_freq: f64,
    pub cmag: f64, // |c| of the reference (triangle-inequality)
    pub power: f64, // formula degree (triangle-inequality)
    /// The stripe TAIL's α (1 / its length), or 0 with the tail off: the stripe lane is then the
    /// window-weighted sum (see [`merge_stripe`]) instead of the plain one.
    pub stripe_tail_alpha: f64,
    /// The trap's tail in iterations (`Trap::tail`, F4 part 5), or 0 with it off: the aged lanes
    /// (`agg_trap_aged`) then repeat the plain minimum.
    pub trap_tail: u32,
    /// The orbit's shape, when the frame accumulates it (coloring plan F3): the stripe's two lanes
    /// then carry its sums instead, the stripe sum lane `Σ w·term` and the window lane `Σ w`
    /// ([`shape_lanes`]). A frame never holds both (`StatSet::lanes_resolved`).
    pub shape: Option<crate::coloring::ShapeKind>,
}
impl Default for AuxAggParams {
    fn default() -> Self {
        AuxAggParams {
            trap_type: crate::coloring::TrapType::Point,
            trap_place: crate::coloring::TrapPlace::DEFAULT,
            trap_in: None,
            outline: None,
            stripe_freq: 1.0,
            cmag: 0.0,
            power: 2.0,
            stripe_tail_alpha: 0.0,
            trap_tail: 0,
            shape: None,
        }
    }
}

/// The stripe lane of node `x` then node `y` (`y` covering `y_span` steps).
///
/// With the tail off (`alpha` 0) it is the plain sum of the terms. With the tail window on, whose
/// step is `s ← (1−α)·s + α·t`, it is the window-weighted sum `W = Σ (1−α)^(span−1−i)·tᵢ`: a skip
/// then folds EXACTLY, `s ← (1−α)^span·s + α·W` (the shader's `aux_fold_run`), and two runs merge
/// as `W_xy = (1−α)^span_y·W_x + W_y`. The fold it replaces took the run's plain mean, which weighs
/// every term alike where the window weighs the last ones most: 0.23 off every-iteration through
/// BLA at the seahorse at 1e30× (tail 16), and every deep stripe-tail cell of the coloring matrix
/// differing from its plain render (2026-11-15).
/// [`AuxAggParams::stripe_tail_alpha`] for the stripe tail `on` with length `len`: the shader's
/// `stripe_tail_alpha()` (1 / the length `aux_on_word` packs, clamped to 1..=2^20), or 0 when off.
pub fn stripe_tail_alpha(on: bool, len: u32) -> f64 {
    if on { 1.0 / f64::from(len.clamp(1, 1 << 20)) } else { 0.0 }
}

/// The stripe SUM lane of node `x` then node `y`: the plain sum for the stripe (its series prefix
/// takes the run's plain mean from it), or with the orbit's shape in the lane (`shape`, coloring plan
/// F3) its `Σ w·term`, window-weighted as its `Σ w` in the window lane is: the shader decays both
/// sums alike, so with a tail on a merged node's must be windowed alike or every fold over it
/// weighed the run's terms against the wrong total (62% of a 1e40x view's spread off, 2026-12-07).
pub(crate) fn merge_stripe_sum(x: f64, y: f64, y_span: u32, alpha: f64, shape: bool) -> f64 {
    if shape {
        merge_stripe(x, y, y_span, alpha)
    } else {
        x + y
    }
}

pub fn merge_stripe(x: f64, y: f64, y_span: u32, alpha: f64) -> f64 {
    if alpha > 0.0 {
        (1.0 - alpha).powi(y_span.min(i32::MAX as u32) as i32) * x + y
    } else {
        x + y
    }
}

// Per-iterate aux stat contributions, mirroring the GPU `aux_step` (used to seed the BLA
// aggregates; the shader folds the same quantities on a skip).
pub(crate) fn aux_trap_dist(zx: f64, zy: f64, aux: &AuxAggParams) -> f64 {
    aux.trap_place
        .dist_with(aux.trap_type, aux.outline.as_deref(), zx, zy)
}

/// The inside's own trap's distance (`AuxAggParams::trap_in`), or `trap` when it has none.
pub(crate) fn aux_trap_in_dist(zx: f64, zy: f64, aux: &AuxAggParams, trap: f64) -> f64 {
    aux.trap_in.map_or(trap, |(s, p)| {
        p.dist_with(s, aux.outline.as_deref(), zx, zy)
    })
}
pub(crate) fn aux_stripe_term(zx: f64, zy: f64, freq: f64) -> f64 {
    0.5 + 0.5 * (freq * zy.atan2(zx)).sin()
}

/// The stripe's two lanes for the level-0 node `n`, which lands on `Z_{n+1}`: the stripe term in
/// both (its sum, and its tail's window before any merge), or, with the orbit's shape accumulated
/// (coloring plan F3), the shape's weighted term and its weight there, from `Z_{n−1}`, `Z_n` and
/// `Z_{n+1}` as the shader's `shape_step` takes them from the pixel's own points (inside a skip
/// the pixel's orbit follows the reference). Node 0 lands on the orbit's first point, where the
/// pixel has no step before (its turning term weighs 0).
pub(crate) fn shape_lanes(n: usize, orbit: &[[f32; 4]], aux: &AuxAggParams) -> (f64, f64) {
    let (z1r, z1i) = sample_xy(&orbit[n + 1]);
    let Some(kind) = aux.shape else {
        let s = aux_stripe_term(z1r, z1i, aux.stripe_freq);
        return (s, s);
    };
    use crate::coloring::{shape_rel2, shape_term, shape_window};
    let (zr, zi) = sample_xy(&orbit[n]);
    let (p, z) = ([zr, zi], [z1r, z1i]);
    let (pd, pd_rel2, w_pp) = if n == 0 {
        ([0.0, 0.0], -1.0, 1.0)
    } else {
        let (qr, qi) = sample_xy(&orbit[n - 1]);
        let pd = [zr - qr, zi - qi];
        (pd, shape_rel2(pd, p), shape_window(qr * qr + qi * qi))
    };
    let (term, w) = shape_term(
        kind,
        p,
        z,
        pd,
        pd_rel2,
        shape_window(zr * zr + zi * zi),
        w_pp,
    );
    (w * term, w)
}
pub(crate) fn aux_tia_term(prev_abs: f64, cur_abs: f64, cmag: f64, power: f64) -> f64 {
    let m = prev_abs.max(1e-12).powf(power);
    let lower = (m - cmag).abs();
    let upper = m + cmag;
    ((cur_abs - lower) / (upper - lower).max(1e-9)).clamp(0.0, 1.0)
}

/// Merge two consecutive BLA nodes (`x` then `y`). Composition `A=A_y·A_x`, `B=A_y·B_x+B_y`;
/// validity `|δz|≤r_x` **and** `|A_x δz + B_x δc|≤r_y` ⇒ `r = min(r_x, (r_y − |B_x|·δc_max)/|A_x|)`.
fn bla_merge(
    x: BlaNode,
    y: BlaNode,
    dc_max: FloatExp,
    tail_alpha: f64,
    trap_tail: u32,
    shape: bool,
) -> BlaNode {
    let a = y.a * x.a;
    let b = y.a * x.b + y.b;
    let a1 = x.a.abs();
    let b1 = x.b.abs();
    let t = y.r - b1 * dc_max;
    let t = if t.m < 0.0 { FloatExp::ZERO } else { t };
    let r2 = if a1.m == 0.0 { FloatExp::ZERO } else { t * a1.recip() };
    let r = if x.r.lt(r2) { x.r } else { r2 };
    BlaNode {
        a,
        b,
        r,
        span: x.span + y.span,
        // Aux aggregates compose associatively: trap is a running min, TIA/stripe running sums.
        // `x` covers the earlier range, so its TIA carries the correct entry `prev` (|Z| at the
        // merged node's start); simple addition preserves the whole chain across the join.
        agg_trap: x.agg_trap.min(y.agg_trap),
        agg_tia: x.agg_tia + y.agg_tia,
        agg_stripe: merge_stripe_sum(x.agg_stripe, y.agg_stripe, y.span, tail_alpha, shape),
        agg_window: merge_stripe(x.agg_window, y.agg_window, y.span, tail_alpha),
        agg_trap_in: x.agg_trap_in.min(y.agg_trap_in),
        agg_trap_aged: crate::coloring::merge_trap_aged(x.agg_trap_aged, y.agg_trap_aged, y.span, trap_tail),
        agg_trap_in_aged: crate::coloring::merge_trap_aged(x.agg_trap_in_aged, y.agg_trap_in_aged, y.span, trap_tail),
    }
}

/// Build the BLA binary tree for a **Mandelbrot** reference `orbit` (df32 `[x_hi,y_hi,x_lo,
/// y_lo]`). `dc_max` is the worst-case `|δc|` over the view; `eps` the per-step linear
/// tolerance (smaller ⇒ more accurate but fewer skips). `levels[l][j]` covers the steps
/// starting at `j·2^l`; level 0 has one node per step `n` (using `Zₙ`), higher levels merge
/// pairs (an odd tail carries up with its smaller span).
/// Below this element count a level is built serially: the per-node work (a handful of `FloatExp`
/// ops) is small enough that thread-spawn overhead would dominate. Above it, the level is filled by
/// scoped worker threads. Level 0 is `nstep` long and the merge levels halve each step, so the
/// deep-and-expensive levels parallelize while the tiny top levels stay serial — with no effect on
/// the output either way. 8192 is where the per-level work (~1 µs/node) clears scoped-thread spawn
/// overhead on this class of machine; a mid-deep orbit's first couple of levels clear it, a shallow
/// build stays entirely serial.
pub(crate) const BLA_PAR_THRESHOLD: usize = 8_192;

/// The BLA tree above its level 0: each level merges disjoint adjacent pairs of the one below
/// (`next[k]` from `prev[2k]` and `prev[2k+1]`; an odd tail carries up unchanged, a smaller span
/// still aligned), so a level is independent per output index and filled in parallel past
/// `par_threshold` (byte-identical to the serial loop, as `par_fill` is), levels sequential with a
/// barrier between them. One loop for the Mandelbrot, aux-lane and fold trees (hygiene stage 4a,
/// CORE-02); the evaluation order per node is the loops' own.
pub(crate) fn merge_levels<T: Copy + Send + Sync>(lvl0: Vec<T>, par_threshold: usize, merge: impl Fn(T, T) -> T + Sync) -> Vec<Vec<T>> {
    let mut levels = vec![lvl0];
    while levels.last().unwrap().len() > 1 {
        let prev = levels.last().unwrap();
        let mut next = vec![prev[0]; prev.len().div_ceil(2)];
        par_fill(&mut next, par_threshold, |k| {
            let j = 2 * k;
            if j + 1 < prev.len() {
                merge(prev[j], prev[j + 1])
            } else {
                prev[j]
            }
        });
        levels.push(next);
    }
    levels
}

/// Fill `out[i] = f(i)` for every `i`, in parallel over scoped threads when `out` is large enough.
///
/// ⭐**Byte-identity is by construction.** Each slot is written by exactly ONE thread from a fixed
/// index via the same deterministic `f`; there is no reduction and no reassociation, so the result
/// is bit-for-bit what the serial `for i { out[i] = f(i) }` produces. The corpus + IterChunk/BLA
/// goldens gate that. Mirrors [`par_orbit_scores`]'s scoped-thread chunking.
pub(crate) fn par_fill<T: Send>(out: &mut [T], par_threshold: usize, f: impl Fn(usize) -> T + Sync) {
    let n = out.len();
    let threads = std::thread::available_parallelism().map_or(1, |x| x.get()).min(n.max(1));
    if threads <= 1 || n < par_threshold {
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = f(i);
        }
        return;
    }
    let chunk = n.div_ceil(threads);
    let f = &f;
    let standing = crate::worker_priority::current();
    std::thread::scope(|s| {
        for (ci, part) in out.chunks_mut(chunk).enumerate() {
            let base = ci * chunk;
            s.spawn(move || {
                standing.adopt();
                for (k, slot) in part.iter_mut().enumerate() {
                    *slot = f(base + k);
                }
            });
        }
    });
}

/// One level-0 BLA node — the single-step linear approximation at orbit sample `n`, plus its aux
/// coloring aggregates. Pure function of `orbit[n]`, `orbit[n+1]`, and `aux`; split out of
/// [`build_bla_mandel`] so [`par_fill`] can build every node independently. Byte-identical to the
/// former inline loop body.
#[inline]
pub(crate) fn bla_level0_node(
    n: usize,
    orbit: &[[f32; 4]],
    eps: f64,
    aux: &AuxAggParams,
    one: CFloatExp,
    d: u32,
) -> BlaNode {
    // `sample_xy`, not lane sums: an extended-range dip sample carries a NaN marker.
    let (zr, zi) = sample_xy(&orbit[n]);
    let (a, r) = if d == 2 {
        let a = CFloatExp { re: FloatExp::from_f64(2.0 * zr), im: FloatExp::from_f64(2.0 * zi) };
        (a, a.abs().mul_f64(eps)) // |2Z|·eps : drops δz² with rel error ≤ eps
    } else {
        // z^d + c (design/power-families.md §4.5): A = d·Z^(d−1); the first dropped term is
        // C(d,2)·Z^(d−2)·δz², under eps·|A·δz| while |δz| ≤ eps·2|Z|/(d−1) — |2Z|·eps at d = 2.
        // The rest, C(d,k)·Z^(d−k)·δz^k, shrink by a further (2·eps/(d−1))^(k−2) each.
        // In floatexp: a dip |Z| ~ 1e-71 to the 7th is past f64.
        let z = CFloatExp { re: FloatExp::from_f64(zr), im: FloatExp::from_f64(zi) };
        let mut w = z;
        for _ in 2..d {
            w = w * z;
        }
        let a = CFloatExp { re: w.re.mul_f64(f64::from(d)), im: w.im.mul_f64(f64::from(d)) };
        (a, z.abs().mul_f64(2.0 * eps / f64::from(d - 1)))
    };
    // Aux aggregate for this node's single landing iterate Z_{n+1} (the shader accumulates the
    // POST-step value). TIA's `prev` is |Z_n|; node 0 lands on the global first iterate z_1,
    // whose TIA is skipped by the `n>=1` guard, so its TIA seed is 0.
    // ⛔`sample_xy`, never the lane sums: a dip is stored in extended range (see `bla_level0_aux`).
    let (z1r, z1i) = sample_xy(&orbit[n + 1]);
    let agg_trap = aux_trap_dist(z1r, z1i, aux);
    // The stripe's two lanes, or the orbit's shape's (F3).
    let (agg_stripe, agg_window) = shape_lanes(n, orbit, aux);
    let agg_tia = if n == 0 {
        0.0
    } else {
        aux_tia_term(
            (zr * zr + zi * zi).sqrt(),
            (z1r * z1r + z1i * z1i).sqrt(),
            aux.cmag,
            aux.power,
        )
    };
    let agg_trap_in = aux_trap_in_dist(z1r, z1i, aux, agg_trap);
    BlaNode {
        a,
        b: one,
        r,
        span: 1,
        agg_trap,
        agg_tia,
        agg_stripe,
        agg_window,
        agg_trap_in,
        // One iterate, at the node's end: not aged.
        agg_trap_aged: agg_trap,
        agg_trap_in_aged: agg_trap_in,
    }
}

pub fn build_bla_mandel(
    orbit: &[[f32; 4]],
    dc_max: FloatExp,
    eps: f64,
    aux: AuxAggParams,
) -> Vec<Vec<BlaNode>> {
    build_bla_mandel_impl(orbit, dc_max, eps, &aux, BLA_PAR_THRESHOLD, 2)
}

/// [`build_bla_mandel`] for the `z^d + c` family of degree `d` (2..=8: Mandelbrot, Multibrot 3–8).
/// Only level 0 knows the degree (its A and radius); merging is the same composition for every d.
pub fn build_bla(orbit: &[[f32; 4]], dc_max: FloatExp, eps: f64, aux: AuxAggParams, d: u32) -> Vec<Vec<BlaNode>> {
    build_bla_mandel_impl(orbit, dc_max, eps, &aux, BLA_PAR_THRESHOLD, d)
}

/// The body of [`build_bla_mandel`], with the parallel-fill threshold exposed so a test can force
/// the serial (`usize::MAX`) and parallel (`0`) paths on the same orbit and assert byte-identity.
pub(crate) fn build_bla_mandel_impl(
    orbit: &[[f32; 4]],
    dc_max: FloatExp,
    eps: f64,
    aux: &AuxAggParams,
    par_threshold: usize,
    d: u32,
) -> Vec<Vec<BlaNode>> {
    let nstep = orbit.len().saturating_sub(1);
    if nstep == 0 {
        return Vec::new();
    }
    let one = CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO };
    // Overwritten placeholder (every slot is filled below); never read.
    let placeholder = BlaNode {
        a: CFloatExp { re: FloatExp::ZERO, im: FloatExp::ZERO },
        b: one,
        r: FloatExp::ZERO,
        span: 0,
        agg_trap: 0.0,
        agg_tia: 0.0,
        agg_stripe: 0.0,
        agg_window: 0.0,
        agg_trap_in: 0.0,
        agg_trap_aged: 0.0,
        agg_trap_in_aged: 0.0,
    };
    // Level 0 — every node is an independent pure function of the orbit + aux, so build them in
    // parallel over scoped threads (byte-identical to the serial loop; see `par_fill`).
    let mut lvl0 = vec![placeholder; nstep];
    par_fill(&mut lvl0, par_threshold, |n| bla_level0_node(n, orbit, eps, aux, one, d));
    merge_levels(lvl0, par_threshold, |a, b| {
        bla_merge(a, b, dc_max, aux.stripe_tail_alpha, aux.trap_tail, aux.shape.is_some())
    })
}

/// Flatten a BLA tree to the GPU buffer layout: 4 `vec4<f32>` per node, levels concatenated
/// (level 0 first). Per node: `[A mantissa]`, `[B mantissa]`, `[a_exp, b_exp, r_exp, r_mant]`,
/// `[span, 0, 0, 0]` (exponents/span as exact f32; small enough). The shader reconstructs the
/// per-level offsets from `orbit_len` (level 0 has `orbit_len−1` nodes, each level halves).
/// vec4s a BLA node takes in the GPU buffer: A, B, the exponents and radius, `[span, trap, TIA,
/// stripe]`, and `[window, 0, 0, 0]` (the shader's `BLA_NODE`).
pub const BLA_NODE_VEC4S: usize = 5;

pub fn bla_to_gpu(levels: &[Vec<BlaNode>]) -> Vec<[f32; 4]> {
    let total: usize = levels.iter().map(|l| l.len()).sum();
    let mut out = Vec::with_capacity(total * BLA_NODE_VEC4S);
    for level in levels {
        for node in level {
            let (am, ae) = node.a.to_mantissa_exp();
            let (bm, be) = node.b.to_mantissa_exp();
            let (rm, re) = node.r.to_f32_exp();
            out.push(am);
            out.push(bm);
            out.push([ae as f32, be as f32, re as f32, rm]);
            // 4th vec4: span + the aux coloring aggregates (was 3 unused lanes) — folded on a skip
            // so stripe/TIA/trap can coexist with BLA iteration-skipping (agg over Z_{start+1..span}).
            out.push([
                node.span as f32,
                node.agg_trap as f32,
                node.agg_tia as f32,
                node.agg_stripe as f32,
            ]);
            // 5th vec4: the stripe tail's window-weighted sum (`agg_window`) and the inside's own
            // trap (`agg_trap_in`); two lanes spare.
            out.push([
                node.agg_window as f32,
                node.agg_trap_in as f32,
                node.agg_trap_aged as f32,
                node.agg_trap_in_aged as f32,
            ]);
        }
    }
    out
}

/// The aux aggregates `[trap, tia, stripe, window, trap_in]` for one level-0 node — the coloring
/// half of [`bla_level0_node`], with no geometry. Kept in lockstep with it so the two produce
/// identical `agg_*`.
#[inline]
pub(crate) fn bla_level0_aux(n: usize, orbit: &[[f32; 4]], aux: &AuxAggParams) -> [f64; 5] {
    let (zr, zi) = sample_xy(&orbit[n]);
    // ⛔`sample_xy`, never the lane sums `z[0] + z[2]`: where the orbit dips under f32's range the
    // sample is stored extended ([0, k, m_re + 4, m_im], `pack_sample`), and its lane sums read as
    // a point near (4, k) with k about -260, hundreds from the origin. Those dips are exactly a
    // minibrot's nearest approaches: at the 9.3e78 minibrot every BLA node over one dropped it, and
    // the point and cross traps read ~1e-10 where the orbit comes within ~1e-40 (2026-11-15).
    let (z1r, z1i) = sample_xy(&orbit[n + 1]);
    let agg_trap = aux_trap_dist(z1r, z1i, aux);
    let (agg_stripe, agg_window) = shape_lanes(n, orbit, aux);
    let agg_tia = if n == 0 {
        0.0
    } else {
        aux_tia_term(
            (zr * zr + zi * zi).sqrt(),
            (z1r * z1r + z1i * z1i).sqrt(),
            aux.cmag,
            aux.power,
        )
    };
    [
        agg_trap,
        agg_tia,
        agg_stripe,
        agg_window,
        aux_trap_in_dist(z1r, z1i, aux, agg_trap),
    ]
}

/// The aux-only counterpart of [`bla_merge`]: trap is a running min, TIA a running sum, stripe
/// [`merge_stripe`], the aged traps [`crate::coloring::merge_trap_aged`] — exactly what `bla_merge`
/// does to `agg_*`, and (unlike the geometry) independent of `dc_max`. `y_span` is the steps `y`
/// covers.
#[inline]
fn merge_aux(
    x: [f64; 7],
    y: [f64; 7],
    y_span: u32,
    tail_alpha: f64,
    trap_tail: u32,
    shape: bool,
) -> [f64; 7] {
    use crate::coloring::merge_trap_aged as aged;
    [
        x[0].min(y[0]),
        x[1] + y[1],
        merge_stripe_sum(x[2], y[2], y_span, tail_alpha, shape),
        merge_stripe(x[3], y[3], y_span, tail_alpha),
        x[4].min(y[4]),
        aged(x[5], y[5], y_span, trap_tail),
        aged(x[6], y[6], y_span, trap_tail),
    ]
}

/// Recompute ONLY the BLA aux aggregate lanes for `orbit` under coloring params `aux`, in the
/// flattened node order [`bla_to_gpu`] emits — one `[trap, tia, stripe]` (as f32, matching the
/// buffer) per node.
///
/// ⭐The aggregates fold associatively and depend on NEITHER the geometry (`a`,`b`,`r`) nor
/// `dc_max` (see [`bla_merge`]), and the tree SHAPE depends only on the orbit length. So when only
/// a coloring parameter changed (stripe frequency / trap type) this reproduces bit-for-bit the
/// `agg_*` a full `build_bla_mandel` would produce — at a fraction of the cost, since it skips
/// every per-node `FloatExp` geometry op. Same level shape and `par_fill` as `build_bla_mandel`.
pub fn bla_aux_lanes(orbit: &[[f32; 4]], aux: AuxAggParams) -> Vec<[f32; 7]> {
    let nstep = orbit.len().saturating_sub(1);
    if nstep == 0 {
        return Vec::new();
    }
    // Each entry carries its span: the stripe lane's window merge needs the later run's length.
    let mut lvl0 = vec![([0.0f64; 7], 1u32); nstep];
    par_fill(&mut lvl0, BLA_PAR_THRESHOLD, |n| {
        let [t, x, s, w, tin] = bla_level0_aux(n, orbit, &aux);
        ([t, x, s, w, tin, t, tin], 1)
    });
    let levels = merge_levels(lvl0, BLA_PAR_THRESHOLD, |(x, xs), (y, ys)| {
        (merge_aux(x, y, ys, aux.stripe_tail_alpha, aux.trap_tail, aux.shape.is_some()), xs + ys)
    });
    let total: usize = levels.iter().map(|l| l.len()).sum();
    let mut out = Vec::with_capacity(total);
    for level in &levels {
        for (a, _) in level {
            out.push([a[0] as f32, a[1] as f32, a[2] as f32, a[3] as f32, a[4] as f32, a[5] as f32, a[6] as f32]);
        }
    }
    out
}

/// Patch a flattened BLA GPU buffer's aggregate lanes in place — the fast path for a coloring
/// change that leaves the reference orbit and `dc_max` untouched: recompute only the aux lanes
/// (see [`bla_aux_lanes`]) and overwrite each node's `[_, trap, tia, stripe]` vec4, keeping the
/// cached geometry. The result is identical to rebuilding the whole tree with the new `aux`.
pub fn apply_bla_aux(gpu: &mut [[f32; 4]], orbit: &[[f32; 4]], aux: AuxAggParams) {
    let lanes = bla_aux_lanes(orbit, aux);
    // The caller only reaches here with a buffer built for THIS orbit (same node count), but a GPU
    // buffer patch fails safe: on any mismatch, leave the buffer untouched rather than risk an
    // out-of-bounds write. The debug assert makes a broken caller loud in tests.
    debug_assert_eq!(
        gpu.len(),
        lanes.len() * BLA_NODE_VEC4S,
        "BLA buffer node count {} does not match aux node count {}",
        gpu.len() / BLA_NODE_VEC4S,
        lanes.len()
    );
    if gpu.len() != lanes.len() * BLA_NODE_VEC4S {
        return;
    }
    for (i, l) in lanes.iter().enumerate() {
        let v = &mut gpu[BLA_NODE_VEC4S * i + 3];
        v[1] = l[0];
        v[2] = l[1];
        v[3] = l[2];
        gpu[BLA_NODE_VEC4S * i + 4][0] = l[3];
        gpu[BLA_NODE_VEC4S * i + 4][1] = l[4];
        gpu[BLA_NODE_VEC4S * i + 4][2] = l[5];
        gpu[BLA_NODE_VEC4S * i + 4][3] = l[6];
    }
}

/// Full value `z = Zₘ + δz` (f64) for a df32 reference orbit — for bailout / escape tests.
pub(crate) fn bla_full_z(orbit: &[[f32; 4]], m: u32, dz: &CFloatExp) -> (f64, f64) {
    let (zr, zi) = sample_xy(&orbit[m as usize]);
    (zr + dz.re.to_f64(), zi + dz.im.to_f64())
}

/// **Reference** BLA render of one pixel (the exact algorithm the GPU shader will mirror):
/// iterate the perturbation `δz` from 0, skipping with the highest valid BLA level, reverting
/// to a lower level (ultimately a full perturbation step) when a skip would overshoot the
/// escape, and taking a full step whenever `|δz|` exceeds even the level-0 radius. Returns the
/// smooth escape iteration, or `None` if bounded to `max_iter`. (Single reference — no
/// rebasing; used to validate the BLA algorithm on views one reference covers.)
pub fn bla_iterate(
    orbit: &[[f32; 4]],
    levels: &[Vec<BlaNode>],
    dc: (f64, f64),
    bailout2: f64,
    max_iter: u32,
) -> Option<f64> {
    bla_iterate_power(orbit, levels, dc, bailout2, max_iter, 2)
}

/// [`bla_iterate`] for `z^d + c`: the same traversal; the full step is the binomial
/// `Σₖ C(d,k)·Z^(d−k)·δz^k + δc` (d = 2: [`bla_iterate`]'s `2Zδz + δz² + δc`, unchanged), and the
/// smooth count's log base is d.
pub fn bla_iterate_power(
    orbit: &[[f32; 4]],
    levels: &[Vec<BlaNode>],
    dc: (f64, f64),
    bailout2: f64,
    max_iter: u32,
    d: u32,
) -> Option<f64> {
    let dc_c = CFloatExp { re: FloatExp::from_f64(dc.0), im: FloatExp::from_f64(dc.1) };
    let mut dz = CFloatExp { re: FloatExp::ZERO, im: FloatExp::ZERO };
    let mut m: u32 = 0;
    let nstep = orbit.len().saturating_sub(1) as u32;
    loop {
        if m >= max_iter || m >= nstep {
            return None; // bounded (ran to the iteration cap / end of the reference)
        }
        // Skip with the highest valid BLA level that neither runs past the reference nor
        // overshoots the escape; revert (try a lower level) on overshoot.
        let dzmag = dz.abs();
        let mut applied = false;
        for l in (0..levels.len()).rev() {
            let step = 1u32 << l;
            if (m & (step - 1)) != 0 {
                continue; // m not aligned to 2^l
            }
            let Some(&node) = levels[l].get((m >> l) as usize) else { continue };
            if m + node.span > nstep || !dzmag.lt(node.r) {
                continue;
            }
            let ndz = node.a * dz + node.b * dc_c; // δz = A·δz + B·δc
            let nm = m + node.span;
            let (zx, zy) = bla_full_z(orbit, nm, &ndz);
            if zx * zx + zy * zy > bailout2 {
                continue; // overshoot — escaped within the span; drop to a lower level
            }
            dz = ndz;
            m = nm;
            applied = true;
            break;
        }
        if applied {
            continue;
        }
        // Full perturbation step at Zₘ: δz' = 2Zδz + δz² + δc (exact — used near the escape).
        let (zr, zi) = sample_xy(&orbit[m as usize]);
        if d == 2 {
            let two_z = CFloatExp {
                re: FloatExp::from_f64(2.0 * zr),
                im: FloatExp::from_f64(2.0 * zi),
            };
            dz = two_z * dz + dz * dz + dc_c;
        } else {
            // Σₖ C(d,k)·Z^(d−k)·δz^k, k = 1..d, by Horner in δz: ((C(d,d)·δz + C(d,d−1)·Z)·δz + …)
            let zc = CFloatExp {
                re: FloatExp::from_f64(zr),
                im: FloatExp::from_f64(zi),
            };
            let mut zpow = vec![CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO }];
            for _ in 1..d {
                let next = *zpow.last().unwrap() * zc;
                zpow.push(next);
            }
            let mut acc = CFloatExp { re: FloatExp::ZERO, im: FloatExp::ZERO };
            for k in (1..=d).rev() {
                let c = binom(d as usize, k as usize);
                let t = zpow[(d - k) as usize];
                acc = acc * dz + CFloatExp { re: t.re.mul_f64(c), im: t.im.mul_f64(c) };
            }
            dz = acc * dz + dc_c;
        }
        m += 1;
        let (zx, zy) = bla_full_z(orbit, m, &dz);
        let mag2 = zx * zx + zy * zy;
        if mag2 > bailout2 {
            // Smooth escape count, matching the shader's formula (log base d).
            let ln_d = if d == 2 { std::f64::consts::LN_2 } else { f64::from(d).ln() };
            let nu = (mag2.ln() * 0.5 / std::f64::consts::LN_2).ln() / ln_d;
            return Some(m as f64 + 1.0 - nu);
        }
    }
}
