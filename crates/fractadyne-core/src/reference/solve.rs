//! The period, minibrot-nucleus and Misiurewicz solvers: period detection and reduction, `find_nucleus*`, nucleus size and refinement, `detect_misiurewicz*`, `find_misiurewicz*` and their solve controls.

use super::*;

// ---------------- period / minibrot-nucleus finder --------------------------------
// "Zoom to center": from a view center, snap to the exact center (nucleus) of the
// nearby minibrot and report its period. Mandelbrot/Multibrot only (holomorphic, so
// Newton on the critical-orbit map applies).

/// The exact center + period of a minibrot found near a view center.
pub struct Nucleus {
    pub period: u32,
    pub cx: BigFloat,
    pub cy: BigFloat,
}

/// The integer power `k` of the `z^k + c` families; `None` for the non-holomorphic
/// formulas (Tricorn, Burning Ship, …) where this method doesn't apply.
pub(crate) fn formula_power(formula: u32) -> Option<u32> {
    match formula {
        formula::MANDELBROT => Some(2),
        formula::MULTIBROT3 => Some(3),
        formula::MULTIBROT4 => Some(4),
        formula::MULTIBROT5 => Some(5),
        formula::MULTIBROT6 | formula::MULTIBROT7 | formula::MULTIBROT8 => Some(formula::power(formula)),
        _ => None,
    }
}

/// `-a` in arbitrary precision.
fn neg_bf(a: &BigFloat, p: usize) -> BigFloat {
    bf(0.0, p).sub(a, p, RM)
}

/// `z^e` by repeated multiplication (small exponents only); `z^0 = 1`.
pub(crate) fn cpow_bf(zx: &BigFloat, zy: &BigFloat, e: u32, p: usize) -> (BigFloat, BigFloat) {
    if e == 0 {
        return (bf(1.0, p), bf(0.0, p));
    }
    let mut rx = zx.clone();
    let mut ry = zy.clone();
    for _ in 1..e {
        let (nx, ny) = cmul_bf(&rx, &ry, zx, zy, p);
        rx = nx;
        ry = ny;
    }
    (rx, ry)
}

fn mag2_bf(zx: &BigFloat, zy: &BigFloat) -> f64 {
    let (mx, my) = (to_f64(zx), to_f64(zy));
    mx * mx + my * my
}

/// Iteration `n` where the critical orbit `Z_0 = 0, Z_{n+1} = Z_n^k + c` makes its
/// closest approach to the critical point (global argmin of `|Z_n|`, n in 1..=`max`,
/// stopping on escape) — the period of the smallest atom domain enclosing `c`. This may
/// be an integer multiple of the true period for strongly-interior points, which is
/// harmless for Newton (`Z_p = 0 ⟹ Z_{2p} = 0`); the true period is recovered after
/// convergence via [`reduce_period`].
fn detect_period(cx: &BigFloat, cy: &BigFloat, formula: u32, max: u32, p: usize) -> Option<u32> {
    formula_power(formula)?;
    let mut zx = bf(0.0, p);
    let mut zy = bf(0.0, p);
    let mut best_p = 0u32;
    let mut best_l2 = f64::INFINITY;
    for n in 1..=max.max(1) {
        let (nx, ny) = step_bf(&zx, &zy, cx, cy, formula, p);
        zx = nx;
        zy = ny;
        // The argmin is tracked in log2 so a deep seed's closest approach (|Z| far below
        // f64's floor) still orders correctly. While the f64 image is non-zero the f64 log
        // is used - bit-for-bit the old ordering - and only an underflowed approach falls
        // back to the octave-granular exponent read, where the surviving candidates are
        // thousands of octaves apart and one octave of slop is nothing.
        let m = mag2_bf(&zx, &zy);
        let l2 = if m > 0.0 { 0.5 * m.log2() } else { log2_abs_c(&zx, &zy) };
        if l2 < best_l2 {
            best_l2 = l2;
            best_p = n;
        }
        if m > 1.0e12 {
            break; // escaped
        }
    }
    (best_p > 0).then_some(best_p)
}

/// One step of the (Z, D) recurrence the period and Misiurewicz solvers share, in their own
/// operation order: `D' = k·Z^(k-1)·D + 1` from the pre-step Z, then `Z' = Z^k + c` (`step_bf`).
/// Returns `((Z'x, Z'y), (D'x, D'y))`. Three loops carried these lines (hygiene stage 4a, CORE-03).
fn zd_step(
    zx: &BigFloat,
    zy: &BigFloat,
    dx: &BigFloat,
    dy: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    k: u32,
    kf: &BigFloat,
    one: &BigFloat,
    formula: u32,
    p: usize,
) -> ((BigFloat, BigFloat), (BigFloat, BigFloat)) {
    let (zk1x, zk1y) = if k == 2 { (zx.clone(), zy.clone()) } else { cpow_bf(zx, zy, k - 1, p) };
    let (mzx, mzy) = cmul_bf(&zk1x, &zk1y, dx, dy, p);
    let ndx = mzx.mul(kf, p, RM).add(one, p, RM);
    let ndy = mzy.mul(kf, p, RM);
    let (nzx, nzy) = step_bf(zx, zy, cx, cy, formula, p);
    ((nzx, nzy), (ndx, ndy))
}

/// True (smallest) period at a converged nucleus `c`: the first `n` for which the critical
/// orbit returns to 0 — measured as the **c-plane distance to the period-`n` nucleus**,
/// `|Z_n| / |dZ_n/dc|` (one Newton step), which must fall below `tol_log2`. `None` if no
/// `n ≤ p_est` does — i.e. `c` is not actually a nucleus (Newton didn't converge).
///
/// ⚠⚠**Why the derivative, not `|Z_n|` alone.** The test used to be `log2|Z_n| < tol_log2`
/// with `tol` a c-plane length (10⁻³ of the view span). But `Z_n` is not a c-plane length:
/// at a deep nucleus it is `|dZ_n/dc|` times more sensitive than `c` itself, and the
/// working precision bounds how small a COMPUTED `|Z_n|` can get to `≈ 2^(−prec + log2|D_n|)`.
/// Field case 2026-09-12 (`validation/minibrot-m-key-1.8e122.fdn`): a period-1411 minibrot
/// at 1.8e122× has `|D_1411| ≈ 2^204`, so at the finder's 471 bits `|Z_1411|` bottomed out
/// at `2^-268` against a tolerance of `2^-414` — Newton had converged in two steps to the
/// nucleus 19 px from the view center, and the verification then declared "no minibrot".
/// Raising precision only moves the wall (that view needs ~620 bits; deeper ones more).
/// `|Z_n / D_n|` IS a c-plane length, so the tolerance compares like with like, and at the
/// true period it sits at the precision floor (`2^-472` there) regardless of `|D_n|`.
///
/// ⚠The tolerance is a LOG: the old linear `tol2` underflowed to `0.0` past ~1e305×, so
/// past the ceiling this returned `None` for every genuine nucleus — the silent half of the
/// finder's f64 wall. (A perfect nucleus's exact-zero return is safe: `log2_abs_c` reads
/// zero as −∞.) A zero derivative (which no critical orbit produces past `n = 1`) is
/// skipped rather than read as a hit.
fn reduce_period(
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    p_est: u32,
    tol_log2: f64,
    p: usize,
) -> Option<u32> {
    let k = formula_power(formula)?;
    #[cfg(feature = "rug")]
    if finder_in_mpfr(formula) {
        return crate::backend_rug::period_scan(cx, cy, p_est, tol_log2, p);
    }
    let one = bf(1.0, p);
    let kf = bf(k as f64, p);
    let mut zx = bf(0.0, p);
    let mut zy = bf(0.0, p);
    let mut dx = bf(0.0, p);
    let mut dy = bf(0.0, p);
    for n in 1..=p_est {
        // Same recurrence as the Newton loop: D_{n+1} = k·Z_n^{k-1}·D_n + 1, Z_{n+1} = Z_n^k + c.
        let ((nx, ny), (ndx, ndy)) = zd_step(&zx, &zy, &dx, &dy, cx, cy, k, &kf, &one, formula, p);
        zx = nx;
        zy = ny;
        dx = ndx;
        dy = ndy;
        // ⛔⭐⭐**ONLY A DIVISOR OF `p_est` CAN BE THE TRUE PERIOD.** The reduction exists because
        // `detect_period` may return an integer MULTIPLE of the true period, and the reason that is
        // harmless is exactly `Z_m = 0 ⟹ Z_{jm} = 0` — which runs one way only. Scanning every `n`
        // instead asked a different question ("is any lower-period nucleus within tolerance of this
        // point"), and near a deep atom the answer is yes: the seahorse seed at 1e6× detected 998
        // correctly, Newton converged on the 998 nucleus, and this loop then returned **973** — a
        // real neighboring minibrot, but not this one. `find_nucleus` handed back one atom's
        // PERIOD with another atom's CENTER, so the jump landed ~500,000 atom-widths off target and
        // `--selftest`'s NR-zoom check went red. Shallower views were worse (39 at 1e1.8×, 468, 858)
        // because the tolerance is a thousandth of the VIEW span and so loosens as the view widens.
        // Restricting to divisors makes the test answer the question the reduction is actually for,
        // and it cannot loosen with the view.
        if !p_est.is_multiple_of(n) {
            continue;
        }
        let d_l2 = log2_abs_c(&dx, &dy);
        if !d_l2.is_finite() {
            continue;
        }
        if log2_abs_c(&zx, &zy) - d_l2 < tol_log2 {
            return Some(n);
        }
    }
    None
}

/// Find the minibrot nucleus near `center` at magnification `2^log2_mag`, for the
/// holomorphic families. Detects the period (atom domain), then Newton-refines `c` so
/// the critical orbit closes exactly: solve `Z_period(c) = 0` via
/// `c ← c − Z_period / (dZ_period/dc)` in arbitrary precision. Returns `None` if the
/// formula is unsupported, no period is found, or Newton diverges away from the view.
///
/// ⚠`log2_mag`, not a linear magnification: the linear form saturates to `+∞` past
/// ~1e308× (the beta.125 saturation class), and the internal span/tolerance/distance
/// tests all underflowed with it — the finder simply declined past ~1e305× while the
/// Misiurewicz half reached e60000. Every comparison is in log2 now (`log2_abs_c` reads
/// exponents, so nothing underflows) — the same conversion `find_misiurewicz` got.
///
/// The seed must be VIEW-accurate — within ~8 view-widths of the nucleus, which a user
/// looking at one always is; the runaway rejection enforces it. To deepen an
/// already-known nucleus use [`refine_nucleus`] (exact seed + target precision): a solve
/// has TWO magnifications, and this function's one parameter is the view's.
pub fn find_nucleus(
    center: &[BigFloat; 2],
    log2_mag: f64,
    formula: u32,
    max_period: u32,
) -> Option<Nucleus> {
    find_nucleus_by(center, log2_mag, formula, max_period, PeriodSearch::ClosestApproach)
}

/// How [`find_nucleus_by`] chooses the period it Newton-solves for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodSearch {
    /// The iteration at which the critical orbit from the view CENTER comes closest to 0: the
    /// atom domain that encloses the center. What the in-app finder uses, since a user looking
    /// at a minibrot is inside its domain.
    ClosestApproach,
    /// The first iteration at which a disc of the view's radius, carried forward with ball
    /// arithmetic, can contain 0: the lowest period with a nucleus at or near the view.
    /// ⭐On a deep zoom path the center stays inside a shallow minibrot's atom domain long after
    /// that nucleus has left the view, so the closest approach keeps naming it and the runaway
    /// check rightly rejects it (measured: a path to 1e60206× named the same period-953
    /// minibrot from 1e2× to 1e30× and nothing from 1e40×). The ball asks about the view
    /// itself. ⚠"Near", not "in": ball arithmetic over-approximates, so the disc's image can
    /// reach 0 for a nucleus a few view widths OUTSIDE it (measured on that path: 3.6 widths at
    /// 1e50×, 12 widths at 1e10× — the latter past the runaway check, so `None`). Quadratic
    /// Mandelbrot only.
    Ball,
}

/// First `n ≤ max` at which the image of the disc `|c − center| ≤ 2^log2_radius` under the
/// `n`-th iterate can contain 0 (the ball method): the lowest period that can have a nucleus in
/// the disc. Ball arithmetic for `z² + c`: a disc of radius `R` about `Z` maps into one of
/// radius `(2|Z| + R)·R + r` about `Z² + c`, which bounds `|2Zδ + δ² + ε|` for `|δ| ≤ R`,
/// `|ε| ≤ r`. Radii are carried as log2, so a deep view's (2^-200,000) does not underflow, and
/// `|Z|` is read with [`crate::bignum::log2_abs`], exact to f64 resolution at any depth: the test
/// `|Z| ≤ R` decides the answer, and an octave of slop there would decide it wrongly. `None`
/// once the whole disc has escaped, or at `max`.
fn detect_period_ball(cx: &BigFloat, cy: &BigFloat, max: u32, log2_radius: f64, p: usize) -> Option<u32> {
    #[cfg(feature = "rug")]
    if finder_in_mpfr(formula::MANDELBROT) {
        return crate::backend_rug::ball_period(cx, cy, max, log2_radius, p);
    }
    // log2(2^a + 2^b), with -∞ as the log of 0.
    fn log2_add(a: f64, b: f64) -> f64 {
        let (hi, lo) = if a >= b { (a, b) } else { (b, a) };
        if lo == f64::NEG_INFINITY {
            return hi;
        }
        hi + (1.0 + (lo - hi).exp2()).log2()
    }
    fn log2_mag(x: &BigFloat, y: &BigFloat) -> f64 {
        let (lx, ly) = (crate::bignum::log2_abs(x), crate::bignum::log2_abs(y));
        0.5 * log2_add(2.0 * lx, 2.0 * ly)
    }
    let mut zx = bf(0.0, p);
    let mut zy = bf(0.0, p);
    let mut lz = f64::NEG_INFINITY; // log2|Z_0|
    let mut lr = f64::NEG_INFINITY; // log2 R_0: the disc starts as the point 0
    for n in 1..=max.max(1) {
        lr = log2_add(log2_add(1.0 + lz, lr) + lr, log2_radius);
        let (nx, ny) = step_bf(&zx, &zy, cx, cy, formula::MANDELBROT, p);
        zx = nx;
        zy = ny;
        lz = log2_mag(&zx, &zy);
        if lz <= lr {
            return Some(n);
        }
        // Here R < |Z|; once |Z| − R > 2 every point of the disc has escaped.
        if lz > 1.0 && lz.exp2() - lr.exp2() > 2.0 {
            return None;
        }
    }
    None
}

/// Whether the finder's passes run in MPFR: the Mandelbrot family under the MPFR backend. Its
/// twins in `backend_rug.rs` mirror these astro-float loops op for op.
#[cfg(feature = "rug")]
fn finder_in_mpfr(formula: u32) -> bool {
    formula == formula::MANDELBROT && crate::backend::selected() == crate::BackendChoice::Rug
}

/// The finder's Newton pass: `Z_n` and `D_n = dZ_n/dc` after `n` steps from `Z_0 = D_0 = 0`,
/// `D_{n+1} = k·Z_n^{k-1}·D_n + 1`, `Z_{n+1} = Z_n^k + c` — in MPFR for Mandelbrot under that
/// backend (a 1e30000 solve spends hours here), else in astro-float.
fn zd_pass(cx: &BigFloat, cy: &BigFloat, n: u32, formula: u32, k: u32, p: usize) -> [BigFloat; 4] {
    #[cfg(feature = "rug")]
    if finder_in_mpfr(formula) {
        return crate::backend_rug::zd_pass(cx, cy, n, p);
    }
    let one = bf(1.0, p);
    let kf = bf(k as f64, p);
    let mut zx = bf(0.0, p);
    let mut zy = bf(0.0, p);
    let mut dx = bf(0.0, p);
    let mut dy = bf(0.0, p);
    for _ in 0..n {
        let ((nzx, nzy), (ndx, ndy)) = zd_step(&zx, &zy, &dx, &dy, cx, cy, k, &kf, &one, formula, p);
        zx = nzx;
        zy = nzy;
        dx = ndx;
        dy = ndy;
    }
    [zx, zy, dx, dy]
}

/// [`find_nucleus`], choosing how the period is found: see [`PeriodSearch`].
pub fn find_nucleus_by(
    center: &[BigFloat; 2],
    log2_mag: f64,
    formula: u32,
    max_period: u32,
    search: PeriodSearch,
) -> Option<Nucleus> {
    let p = precision_for_octaves(log2_mag.max(0.0).ceil() as u64);
    let k = formula_power(formula)?;

    // Approx view width in complex units, as a log2 (`span = 3 / mag`).
    let log2_span = 3.0f64.log2() - log2_mag.max(0.0);
    let p_est = match search {
        PeriodSearch::ClosestApproach => detect_period(&center[0], &center[1], formula, max_period, p)?,
        PeriodSearch::Ball if formula == formula::MANDELBROT => {
            // The disc that covers the view: half the span.
            detect_period_ball(&center[0], &center[1], max_period, log2_span - 1.0, p)?
        }
        PeriodSearch::Ball => return None,
    };
    let tol_log2 = log2_span + 1.0e-9f64.log2();

    let mut cx = center[0].clone();
    let mut cy = center[1].clone();
    let period = p_est;
    for _ in 0..64 {
        // Z_period and its derivative D = dZ/dc, from Z_0 = 0, D_0 = 0 (see `zd_pass`).
        let [zx, zy, dx, dy] = zd_pass(&cx, &cy, period, formula, k, p);
        // Newton step: c -= Z / D = Z · conj(D) / |D|²
        let denom = dx.mul(&dx, p, RM).add(&dy.mul(&dy, p, RM), p, RM);
        if denom.is_zero() || denom.is_nan() || denom.is_inf() {
            return None;
        }
        let (numx, numy) = cmul_bf(&zx, &zy, &dx, &neg_bf(&dy, p), p);
        let stepx = numx.div(&denom, p, RM);
        let stepy = numy.div(&denom, p, RM);
        cx = cx.sub(&stepx, p, RM);
        cy = cy.sub(&stepy, p, RM);
        if log2_abs_c(&stepx, &stepy) < tol_log2 {
            break;
        }
    }

    // Reject runaway Newton: the nucleus should sit within a few view-widths of where
    // we started (otherwise it converged to some unrelated far component). In log2 —
    // the old linear test underflowed BOTH sides to 0.0 at depth, which silently
    // DISABLED the rejection rather than tightening it.
    let ddx = cx.sub(&center[0], p, RM);
    let ddy = cy.sub(&center[1], p, RM);
    if log2_abs_c(&ddx, &ddy) > log2_span + 3.0 {
        return None;
    }
    // Verify Newton landed on a real nucleus and recover the true (smallest) period.
    let period = reduce_period(&cx, &cy, formula, period, log2_span + 1.0e-3f64.log2(), p)?;
    Some(Nucleus { period, cx, cy })
}

/// The linear scale and orientation of the minibrot ("atom") at a nucleus.
pub struct AtomSize {
    /// `log₂` of the atom's linear size — approximately the WIDTH of the embedded copy in the
    /// complex plane. Held as a log because a deep minibrot's size (`~2^-3322` at 1e1000×, and
    /// far smaller past that) has no `f64` representation at all.
    pub log2_size: f64,
    /// Orientation of the embedded copy in radians: the argument of the complex size estimate.
    /// `0` means the copy sits the same way up as the whole set; `±π` means inverted.
    pub orientation: f64,
}

/// Complex reciprocal `1/(x+iy)`; `None` on a zero (or non-finite) argument.
fn cinv_bf(x: &BigFloat, y: &BigFloat, p: usize) -> Option<(BigFloat, BigFloat)> {
    let d = x.mul(x, p, RM).add(&y.mul(y, p, RM), p, RM);
    if d.is_zero() || d.is_nan() || d.is_inf() {
        return None;
    }
    Some((x.div(&d, p, RM), neg_bf(y, p).div(&d, p, RM)))
}

/// Size and orientation of the minibrot whose nucleus is `c` and whose period is `period`
/// (Munafo's size estimate).
///
/// Iterating the critical orbit and accumulating `Λ = ∏ 2·z_i` and `B = 1 + Σ 1/Λ_i` gives
/// `size = 1/(B·Λ²)` — a complex quantity whose magnitude is the copy's linear scale and whose
/// argument is its orientation. Two exact anchors fix the convention: the whole set (period 1)
/// returns 1, matching the main cardioid's width from −0.75 to 0.25; and the period-2 disk
/// returns 0.5, matching its span from −1.25 to −0.75.
///
/// **Quadratic only.** The estimate is derived from `z² + c`; the Multibrot families need a
/// different derivative recurrence, so they return `None` rather than a plausible wrong number.
/// Cost is one `period`-step arbitrary-precision pass — the same order as the Newton solve that
/// produced the nucleus.
pub fn nucleus_size(
    cx: &BigFloat,
    cy: &BigFloat,
    period: u32,
    formula: u32,
    p: usize,
) -> Option<AtomSize> {
    if formula != formula::MANDELBROT || period == 0 {
        return None;
    }
    let (mut zx, mut zy) = (bf(0.0, p), bf(0.0, p));
    let (mut lx, mut ly) = (bf(1.0, p), bf(0.0, p)); // Λ — running derivative product
    let (mut bx, mut by) = (bf(1.0, p), bf(0.0, p)); // B — running 1 + Σ 1/Λ
    #[cfg(feature = "rug")]
    let period = if finder_in_mpfr(formula) {
        let [mlx, mly, mbx, mby] = crate::backend_rug::atom_size_pass(cx, cy, period, p)?;
        (lx, ly, bx, by) = (mlx, mly, mbx, mby);
        1 // the pass is done: the loop below runs no steps
    } else {
        period
    };
    for _ in 1..period {
        let (nx, ny) = step_bf(&zx, &zy, cx, cy, formula, p);
        zx = nx;
        zy = ny;
        let (mx, my) = cmul_bf(&zx, &zy, &lx, &ly, p);
        lx = mx.add(&mx, p, RM); // Λ ← 2·z·Λ
        ly = my.add(&my, p, RM);
        let (ix, iy) = cinv_bf(&lx, &ly, p)?;
        bx = bx.add(&ix, p, RM);
        by = by.add(&iy, p, RM);
    }
    // size = 1/(B·Λ²) — taken as a log so the deep case can't underflow.
    let (l2x, l2y) = cmul_bf(&lx, &ly, &lx, &ly, p);
    let (dx, dy) = cmul_bf(&bx, &by, &l2x, &l2y, p);
    let denom2 = dx.mul(&dx, p, RM).add(&dy.mul(&dy, p, RM), p, RM);
    if denom2.is_zero() || denom2.is_nan() || denom2.is_inf() {
        return None;
    }
    let log2_size = -0.5 * log2_abs(&denom2);
    if !log2_size.is_finite() {
        return None;
    }
    Some(AtomSize { log2_size, orientation: -arg_bf(&dx, &dy, p) })
}

/// Re-solve a **known** nucleus to `p` bits, Newton-iterating from an already-close seed.
///
/// [`find_nucleus`] stops once the Newton step falls below a tolerance derived from the *current
/// view span*, so its answer is only as accurate as the view that asked for it — about 1e-12 at
/// a 1e3× view. That is useless for a zoom onto the minibrot itself, whose own span may be 1e-45
/// or 1e-1000: the center would be wrong by many view widths. This continues the same Newton
/// solve at the working precision the destination needs, which costs only a handful of steps
/// because Newton doubles the correct digits each time.
///
/// Convergence is measured with [`log2_abs`], not `to_f64`, so the step magnitude stays
/// meaningful once it drops below `f64`'s smallest normal.
pub fn refine_nucleus(
    cx: &BigFloat,
    cy: &BigFloat,
    period: u32,
    formula: u32,
    p: usize,
) -> Option<(BigFloat, BigFloat)> {
    formula_power(formula)?; // reject the non-holomorphic families up front
    if period == 0 {
        return None;
    }
    let mut cx = cx.clone();
    let mut cy = cy.clone();
    let mut prev_l2 = f64::INFINITY;
    for _ in 0..32 {
        let (stepx, stepy) = nucleus_newton_step(&cx, &cy, period, formula, p)?;
        cx = cx.sub(&stepx, p, RM);
        cy = cy.sub(&stepy, p, RM);
        // |step| as a log — the whole point of this routine is steps far below f64's range.
        let step_l2 =
            0.5 * log2_abs(&stepx.mul(&stepx, p, RM).add(&stepy.mul(&stepy, p, RM), p, RM));
        if step_l2 < -(p as f64) + 8.0 {
            break; // converged to the working precision
        }
        if step_l2 >= prev_l2 {
            break; // stalled (or diverging) — take what we have rather than churn
        }
        prev_l2 = step_l2;
    }
    Some((cx, cy))
}

/// One Newton step of the nucleus equation `Z_period(c) = 0`: returns `Z_period / (dZ_period/dc)`,
/// the correction to subtract from `c`.
fn nucleus_newton_step(
    cx: &BigFloat,
    cy: &BigFloat,
    period: u32,
    formula: u32,
    p: usize,
) -> Option<(BigFloat, BigFloat)> {
    let k = formula_power(formula)?;
    let [zx, zy, dx, dy] = zd_pass(cx, cy, period, formula, k, p);
    let denom = dx.mul(&dx, p, RM).add(&dy.mul(&dy, p, RM), p, RM);
    if denom.is_zero() || denom.is_nan() || denom.is_inf() {
        return None;
    }
    let (numx, numy) = cmul_bf(&zx, &zy, &dx, &neg_bf(&dy, p), p);
    Some((numx.div(&denom, p, RM), numy.div(&denom, p, RM)))
}

/// `log₂` of how far a claimed nucleus sits from the true one: the magnitude of the residual
/// Newton step `Z_period / (dZ_period/dc)`, which to first order *is* the center error.
///
/// This is the check a Newton-Raphson zoom rests on. The destination view spans roughly the
/// atom's own size, so the center must be accurate to far better than that or the jump lands on
/// empty space. Comparing this against [`AtomSize::log2_size`] is a self-validating test — it
/// needs no reference coordinate, just the defining property of a nucleus. `-∞` = exact.
pub fn nucleus_residual_log2(
    cx: &BigFloat,
    cy: &BigFloat,
    period: u32,
    formula: u32,
    p: usize,
) -> Option<f64> {
    let (sx, sy) = nucleus_newton_step(cx, cy, period, formula, p)?;
    Some(0.5 * log2_abs(&sx.mul(&sx, p, RM).add(&sy.mul(&sy, p, RM), p, RM)))
}

/// The exact center of a Misiurewicz (pre-periodic) point found near a view center.
#[derive(Debug, PartialEq)]
pub struct Misiurewicz {
    pub preperiod: u32,
    pub period: u32,
    pub cx: BigFloat,
    pub cy: BigFloat,
}

/// The multiplier `λ = (f^p)′` of the repelling cycle a Misiurewicz point lands on.
pub struct Multiplier {
    /// `log₂|λ|` — the **zoom period**: the view self-repeats every `log₂|λ|` octaves of zoom, so
    /// a dive centered here is periodic at that scale. A log because at high period `|λ|` is
    /// astronomically large.
    pub log2_abs: f64,
    /// `arg λ` in radians — the **spiral twist**: how far the structure rotates over one zoom
    /// period. Zero means the repetition is straight (self-similar without spiraling).
    pub arg: f64,
}

/// Multiplier of the repelling cycle at the Misiurewicz point `c` with pre-period `k` and period
/// `p`: iterate the critical orbit `k` steps to reach the cycle, then accumulate the derivative
/// `∏ k·z^(k−1)` around the `p` cycle points.
///
/// Two exact cases pin it. At `c = −2` (the antenna tip, k=2 p=1) the orbit reaches the fixed
/// point 2 and `λ = 4` exactly and real — which is why the tip repeats without spiraling. At
/// `c = i` (k=2 p=2) the cycle is `{−1+i, −i}` and `λ = 4(1+i)`, so `|λ| = 4√2` and the structure
/// twists 45° per zoom period.
pub fn misiurewicz_multiplier(
    cx: &BigFloat,
    cy: &BigFloat,
    preperiod: u32,
    period: u32,
    formula: u32,
    p: usize,
) -> Option<Multiplier> {
    let k = formula_power(formula)?;
    if preperiod == 0 || period == 0 {
        return None;
    }
    let kf = bf(k as f64, p);
    // Run the critical orbit up to the entry point of the cycle.
    let (mut zx, mut zy) = (bf(0.0, p), bf(0.0, p));
    for _ in 0..preperiod {
        let (nx, ny) = step_bf(&zx, &zy, cx, cy, formula, p);
        zx = nx;
        zy = ny;
    }
    // λ = ∏ over the cycle of d/dz (z^k + c) = k·z^(k−1).
    let (mut lx, mut ly) = (bf(1.0, p), bf(0.0, p));
    for _ in 0..period {
        let (dx, dy) =
            if k == 2 { (zx.clone(), zy.clone()) } else { cpow_bf(&zx, &zy, k - 1, p) };
        let (tx, ty) = cmul_bf(&lx, &ly, &dx, &dy, p);
        lx = tx.mul(&kf, p, RM);
        ly = ty.mul(&kf, p, RM);
        let (nx, ny) = step_bf(&zx, &zy, cx, cy, formula, p);
        zx = nx;
        zy = ny;
    }
    let m2 = lx.mul(&lx, p, RM).add(&ly.mul(&ly, p, RM), p, RM);
    if m2.is_zero() || m2.is_nan() || m2.is_inf() {
        return None;
    }
    let log2_abs = 0.5 * log2_abs(&m2);
    log2_abs.is_finite().then(|| Multiplier { log2_abs, arg: arg_bf(&lx, &ly, p) })
}

/// Newton-solve the Misiurewicz point of pre-period `preperiod` (k) and period `period` (p) nearest
/// the `center` seed: the `c` whose critical orbit is pre-periodic with `Z_{k+p}(c) = Z_k(c)`.
/// Mirrors [`find_nucleus`] but on the pre-periodicity equation `F(c) = Z_{k+p} − Z_k`, with
/// `F'(c) = D_{k+p} − D_k` (`D = dZ/dc`). Seeded from where you're looking, so it snaps onto the
/// branch/spiral center you're near. `None` if it doesn't converge to a nearby point that is
/// genuinely pre-periodic (a `(k,p)` mismatch or runaway).
/// Detect a Misiurewicz point's `(preperiod, period)` from the critical orbit at `(cx, cy)`.
///
/// A Misiurewicz point is strictly PRE-periodic: the critical orbit runs for `k` steps and then
/// lands exactly on a repelling `p`-cycle. So the pair to find is the `(m, n-m)` minimizing
/// `|z_n - z_m|` — at the true point that separation is zero, and at a view centered near one it is
/// about the width of the view.
///
/// This is the pre-periodic counterpart of [`detect_period`], and it is what lets the Misiurewicz
/// solver work the way the minibrot one already does: without it a caller has to KNOW the two
/// numbers, which in practice means nobody uses it and dives to a spiral center by hand.
///
/// ⚠**The scan cannot be done in `f64`.** The orbit values are order 1, so an `f64` copy resolves
/// differences no finer than ~1e-16, while the separation that identifies the pair is the width of
/// the view — 6.6e-39 at the 1.6e39x location this was written for. Every candidate would read as
/// exactly zero. `f64` is therefore used only as a cheap PRE-FILTER (a true near-return collapses
/// to zero there, so it always survives), and the ranking is done in full precision on the handful
/// that pass.
///
/// Returns `None` if the orbit escapes (not pre-periodic) or nothing repeats within the bounds.
pub fn detect_misiurewicz(
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    max_period: u32,
    p: usize,
) -> Option<(u32, u32)> {
    detect_misiurewicz_at_scale(cx, cy, formula, max_iter, max_period, p, None)
}

/// [`detect_misiurewicz`], but preferring the pair whose feature is the size of the VIEW.
///
/// ⭐⭐**The closest near-return is not the most useful one.** Ranking purely by separation picks
/// whichever pair the orbit happens to match best, and at depth that is routinely a feature far
/// COARSER than what is on screen: measured at a 2.77e89× dendrite, the winner was (437,3), whose
/// point sits 4.0e-77 away — 3.7e12 view-widths, twelve decades out. The solve then finds it
/// perfectly and the caller has to reject it for being nowhere near the view.
///
/// `target_span_log2` (log2 of the view's complex width) selects instead by SCALE. The
/// neighborhood of a pre-period-`k` point is about `1/|D_k|` across, where `D = dz/dc` is carried
/// alongside the orbit, so the pair that governs the visible structure is the one with
/// `|D_k| ≈ 1/span`.
///
/// ⚠**A LOG, not the width itself.** The linear span underflows `f64` to zero past ~1e308×, which
/// is well inside this app's range — passing it directly would silently disable the scale test at
/// exactly the depths that need it most.
///
/// ⚠`|D|` is tracked as `log2` in `f64`, accumulated as `Σ log2|2·z_i|` — the product that
/// dominates `D_{n+1} = 2·z_n·D_n + 1`. The `+1` is dropped, which is wrong while `|D|` is O(1)
/// and irrelevant once it is astronomically large, and only the ORDER OF MAGNITUDE is used here.
/// Tracking `D` itself would overflow `f64` before 1e309× and cost a bignum multiply per step.
/// Cost ceiling for the Misiurewicz DETECTOR's critical-orbit walk, in **steps × bits²** — the
/// walk's cost unit (each step is one full-precision `z^k + c`, ~O(bits²)). Modeled on
/// [`SA_COST_BUDGET`], but its OWN constant: the organizing point at a 2.37e4001× view is only
/// identified by its scale-matched near-return at index ~438,732 (its canonical pre-period is
/// ~3,990 — the reduction below walks back to it), which `SA_COST_BUDGET` (~84k steps at 13k
/// bits) cannot reach, while an
/// unbounded walk would spend hours on a pathological 1e1000000× request. The orbit's own escape
/// usually stops the walk far short of this. Budget in steps, never wall-clock (determinism).
const DETECT_STEP_BUDGET: u64 = 100_000_000_000_000; // 1e14 ⇒ ~560k steps at p≈13,356 bits

/// The detector walk length [`DETECT_STEP_BUDGET`] buys at working precision `p`.
fn detect_step_budget(p: usize) -> usize {
    let bits2 = (p as u64).saturating_mul(p as u64).max(1);
    (DETECT_STEP_BUDGET / bits2).min(u32::MAX as u64) as usize
}

/// How often (in orbit iterations) a long Misiurewicz detect or solve checks [`SolveControl`].
pub const SOLVE_CHECK_EVERY: u32 = 4_096;

/// What a long Misiurewicz detect or solve reports, and whether it should stop
/// ([`detect_misiurewicz_at_scale_with`], [`find_misiurewicz_with`]). A deep solve walks hundreds
/// of thousands of iterations per Newton step at thousands of bits: minutes, with nothing to show
/// for it until it returns (the user, 2026-11-01: 144 s into one, "is it making progress?").
#[derive(Clone, Copy, Default)]
pub struct SolveControl<'a> {
    /// Set to stop: the detector returns `None` and the solver [`MisiurewiczMiss::Cancelled`] at
    /// the next check.
    pub cancel: Option<&'a std::sync::atomic::AtomicBool>,
    /// Called every [`SOLVE_CHECK_EVERY`] iterations, and as each Newton step ends.
    pub progress: Option<&'a (dyn Fn(SolveProgress) + Sync)>,
}

impl SolveControl<'_> {
    /// No reports, no stopping: the plain functions.
    pub const NONE: SolveControl<'static> = SolveControl { cancel: None, progress: None };

    fn cancelled(&self) -> bool {
        self.cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed))
    }

    fn report(&self, p: SolveProgress) {
        if let Some(f) = self.progress {
            f(p);
        }
    }
}

/// Where a long Misiurewicz detect or solve has got to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SolveProgress {
    /// The detector's walk of the critical orbit: `done` of at most `of` iterations.
    Detect { done: u64, of: u64 },
    /// Newton step `step` (from 1): `done` of `of` iterations of the orbit. `last_l2` is log2 of
    /// the previous step's correction (`None` before one has been made); the solve has converged
    /// when it falls below `tol_l2`.
    Newton { step: u32, done: u64, of: u64, last_l2: Option<f64>, tol_l2: f64 },
    /// The final check that the orbit really is pre-periodic: `done` of `of` iterations.
    Verify { done: u64, of: u64 },
}

/// Bignum separation `|z_i − z_j|²` between two ring slots (the detector's lazy tie-break).
fn ring_sep2(rzx: &[BigFloat], rzy: &[BigFloat], i: usize, j: usize, p: usize) -> BigFloat {
    let dx = rzx[i].sub(&rzx[j], p, RM);
    let dy = rzy[i].sub(&rzy[j], p, RM);
    dx.mul(&dx, p, RM).add(&dy.mul(&dy, p, RM), p, RM)
}

pub fn detect_misiurewicz_at_scale(
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    max_period: u32,
    p: usize,
    target_span_log2: Option<f64>,
) -> Option<(u32, u32)> {
    detect_misiurewicz_at_scale_with(cx, cy, formula, max_iter, max_period, p, target_span_log2, &SolveControl::NONE)
}

/// [`detect_misiurewicz_at_scale`], reporting its walk and stopping (with `None`) when asked
/// ([`SolveControl`]). The same answer when it runs to the end.
#[allow(clippy::too_many_arguments)]
pub fn detect_misiurewicz_at_scale_with(
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    max_period: u32,
    p: usize,
    target_span_log2: Option<f64>,
    ctl: &SolveControl<'_>,
) -> Option<(u32, u32)> {
    formula_power(formula)?;
    let max_period = max_period.clamp(1, 4_096) as usize;
    // Walk length: bounded by the caller's ask AND a steps×bits² budget (see
    // [`detect_step_budget`]), so a deep detection reaches a large preperiod while a pathological
    // request still terminates. The orbit's own escape usually stops the walk first.
    let walk = (max_iter as usize).clamp(8, detect_step_budget(p));

    // ⭐⭐STREAMING rank. The historical body stored the whole orbit
    // (`Vec<(BigFloat, BigFloat)>`, ~1.5 GB at 450k × 13k bits) and collected every near-return
    // pair (17.5M at 2.37e4001×) before ranking — both unbounded in depth, so the detector could
    // not reach a deep organizing point. Because the ranking is a single pass over the candidates
    // in (n outer, m inner) order, the pre-filter and that same running-best update are run INLINE
    // during the walk, keeping only a ring of the last `max_period` samples (f64 shadow + `l2d` +
    // bignum `z`, for the pre-filter and a lazy bignum tie-break) and a snapshot of the current
    // winner's `[bm..=bn]` segment (for the harmonics reduction). The selection is BYTE-IDENTICAL
    // to the old batch at every depth (same candidates, order, comparison, harmonics); only the
    // memory and cost are bounded. The bignum separation is computed only for scale-competitive
    // candidates — outside the 0.5-octave tie window the comparison never reads it — so the 17.5M
    // flood costs f64 comparisons, not bignum multiplies.
    let cap = max_period + 1;
    let mut rsh: Vec<(f64, f64)> = vec![(0.0, 0.0); cap];
    let mut rl2d: Vec<f64> = vec![0.0; cap];
    let mut rzx: Vec<BigFloat> = vec![bf(0.0, p); cap];
    let mut rzy: Vec<BigFloat> = vec![bf(0.0, p); cap];

    /// How many view-widths from the seed a root may be and still be worth ranking.
    const NEAR_SPANS_LOG2: f64 = 3.0;
    /// Fallback when there is no view to measure against: the historical absolute cut.
    const COARSE_FLOOR: f64 = 1.0e-6;
    let near_l2 = target_span_log2.filter(|s| s.is_finite()).map(|s| s + NEAR_SPANS_LOG2);
    let want_l2d = target_span_log2.filter(|s| s.is_finite()).map(|s| -s);

    // Winner state (mirrors the old `best` / `best_scale`) + the `[bm..=bn]` bignum snapshot,
    // updated only when the winner changes.
    let mut best: Option<(BigFloat, usize, usize)> = None; // (sep², m, n)
    let mut best_scale = f64::INFINITY;
    let mut best_seg: Vec<(BigFloat, BigFloat)> = Vec::new();
    // The winner's log2|D_m| — the local feature scale the pre-period reduction below judges
    // against. Tracked alongside `best`; never consulted by the selection itself.
    let mut best_l2d = 0.0f64;

    let mut acc = 0.0f64;
    let mut zx = bf(0.0, p);
    let mut zy = bf(0.0, p);
    let mut count = 0usize; // samples produced so far; `n` is the CURRENT sample's index
    for step in 0..walk {
        if step % SOLVE_CHECK_EVERY as usize == 0 {
            if ctl.cancelled() {
                return None;
            }
            ctl.report(SolveProgress::Detect { done: step as u64, of: walk as u64 });
        }
        // The growth factor uses the PRE-step z, matching D_{n+1} = k·z_n^{k-1}·D_n + 1.
        let za = (crate::to_f64(&zx).powi(2) + crate::to_f64(&zy).powi(2)).sqrt();
        if za > 0.0 {
            acc += (2.0 * za).log2();
        }
        let (nx, ny) = step_bf(&zx, &zy, cx, cy, formula, p);
        zx = nx;
        zy = ny;
        if mag2_bf(&zx, &zy) > 16.0 {
            break; // escaped: the orbit is not pre-periodic
        }
        let n = count;
        let sn = (crate::to_f64(&zx), crate::to_f64(&zy));
        let ln = acc.max(0.0);
        let ns = n % cap;
        rsh[ns] = sn;
        rl2d[ns] = ln;
        rzx[ns] = zx.clone();
        rzy[ns] = zy.clone();
        count += 1;
        if n < 1 {
            continue;
        }
        let lo = n.saturating_sub(max_period);
        for m in lo..n {
            let ms = m % cap;
            let (mx, my) = rsh[ms];
            let (dx, dy) = (sn.0 - mx, sn.1 - my);
            let keep = match near_l2 {
                // log2(sep) − log2|D_n| < log2(span) + 3, all in logs so nothing underflows.
                Some(t) => 0.5 * (dx * dx + dy * dy).max(f64::MIN_POSITIVE).log2() - ln < t,
                None => dx * dx + dy * dy < COARSE_FLOOR * COARSE_FLOOR,
            };
            if !keep {
                continue;
            }
            let lm = rl2d[ms];
            // Reproduce the old ranking exactly, computing the bignum separation only when the
            // comparison actually consults it (the tie window, or a clear improvement to store).
            let (better, dopt) = match want_l2d {
                Some(want) => {
                    let err = (lm - want).abs();
                    if err > best_scale + 0.5 {
                        (false, None) // clearly coarser than the winner — no bignum needed
                    } else if (err - best_scale).abs() < 0.5 {
                        let d = ring_sep2(&rzx, &rzy, ns, ms, p);
                        let b = best
                            .as_ref()
                            .is_none_or(|(bd, _, _)| d.cmp(bd).is_some_and(|o| o < 0));
                        (b, Some(d))
                    } else {
                        (true, Some(ring_sep2(&rzx, &rzy, ns, ms, p))) // err < best_scale − 0.5
                    }
                }
                None => {
                    let d = ring_sep2(&rzx, &rzy, ns, ms, p);
                    let b = best
                        .as_ref()
                        .is_none_or(|(bd, _, _)| d.cmp(bd).is_some_and(|o| o < 0));
                    (b, Some(d))
                }
            };
            if better {
                let d = dopt.unwrap_or_else(|| ring_sep2(&rzx, &rzy, ns, ms, p));
                if let Some(want) = want_l2d {
                    best_scale = (lm - want).abs();
                }
                best_l2d = lm;
                // Snapshot z[m..=n] for harmonics — the whole segment is in the ring right now.
                best_seg.clear();
                for j in m..=n {
                    let js = j % cap;
                    best_seg.push((rzx[js].clone(), rzy[js].clone()));
                }
                best = Some((d, m, n));
            }
        }
    }
    if count < 4 {
        return None;
    }
    let (bd, bm, bn) = best?;

    // Harmonics: if (k, p) fits, so does (k, 2p), (k, 3p)… and they can score almost as well.
    // Prefer the SMALLEST period whose separation is within a factor of the winner, so the answer
    // is the fundamental cycle rather than a multiple of it. `best_seg[j]` is z[bm + j].
    let period = bn - bm;
    let slack = bd.mul(&bf(64.0, p), p, RM);
    let mut fundamental = period;
    for q in 1..period {
        if period % q != 0 {
            continue;
        }
        let (z0x, z0y) = (&best_seg[0].0, &best_seg[0].1);
        let (zqx, zqy) = (&best_seg[q].0, &best_seg[q].1);
        let dx = zqx.sub(z0x, p, RM);
        let dy = zqy.sub(z0y, p, RM);
        let d = dx.mul(&dx, p, RM).add(&dy.mul(&dy, p, RM), p, RM);
        if d.cmp(&slack).is_some_and(|o| o < 0) {
            fundamental = q;
            break;
        }
    }
    // ⭐Pre-period reduction — the symmetric twin of the harmonics reduction above, and it was
    // missing for a release: once an orbit is pre-periodic at k it is pre-periodic at every
    // k′ > k, so `z_{k′+p} ≈ z_{k′}` holds for all of them and every pair Newton-solves to the
    // SAME point. Which k the ranking hands back is an accident of how many candidates the
    // pre-filter admits — measured at a 283,353× spiral: (95, 1) reported for a point whose
    // canonical pre-period is 16, the reported k rising 33 → 95 → 159 as the threshold was
    // loosened 4× → 16× → 64×. The harm was the NUMBER shown to the user (the dialog fills in
    // what was detected); navigation was unaffected.
    //
    // ⚠NOT "take the smallest k among the candidates": at depth the closest-separation pair is
    // routinely a different, coarser point — the reason the scale-aware ranking exists. The
    // period is held FIXED and k walks down only while the near-return stays within the winner's
    // own slack, exactly as the period reduction does — so this can only find an earlier entry
    // into the winner's cycle, never a different point.
    //
    // ⚠The acceptance is scale-RELATIVE, not the harmonics' absolute slack. Under the
    // scale-aware ranking the winner's separation is small relative to its OWN derivative
    // |D_bm| — not small absolutely — so an absolute slack admits garbage at early k′ where
    // |D| is tiny (measured: it reduced one deep view's winner to (1, 1), which does not even
    // Newton-converge). The feature-relative separation `log2(sep) − log2|D_k|` is the very
    // quantity the pre-filter ranks by, and along a genuinely pre-periodic tail it is
    // k-invariant (separation and derivative grow by the same cycle multiplier per lap), so
    // the true entry scores like the winner while everything before it scores far worse.
    // Accept the FIRST k′ within +3 (×8 on separation) of the winner's score.
    //
    // The ring only holds the last `max_period` samples, so the early orbit is gone: re-walk
    // it with a lag-`fundamental` window. Cost: ≤ bm + p extra steps — bounded by the walk
    // already run — and it terminates at bm at the latest (the winner's own return, judged
    // against its own score, always passes).
    let entry = {
        let lag = fundamental.max(1);
        let winner_rel = 0.5 * log2_abs_bf(&bd) - best_l2d;
        let mut ring: Vec<(BigFloat, BigFloat)> = Vec::with_capacity(lag);
        let mut zx = bf(0.0, p);
        let mut zy = bf(0.0, p);
        let mut racc = 0.0f64;
        let mut rl2: Vec<f64> = vec![0.0; lag];
        let mut found = bm;
        for n in 0..bm + lag {
            if n % SOLVE_CHECK_EVERY as usize == 0 && ctl.cancelled() {
                return None;
            }
            let za = (crate::to_f64(&zx).powi(2) + crate::to_f64(&zy).powi(2)).sqrt();
            if za > 0.0 {
                racc += (2.0 * za).log2();
            }
            let (nx, ny) = step_bf(&zx, &zy, cx, cy, formula, p);
            zx = nx;
            zy = ny;
            if n >= lag {
                let (ox, oy) = &ring[n % lag];
                let dx = zx.sub(ox, p, RM);
                let dy = zy.sub(oy, p, RM);
                if log2_abs_c(&dx, &dy) - rl2[n % lag] < winner_rel + 3.0 {
                    found = n - lag;
                    break;
                }
            }
            let slot = n % lag;
            if ring.len() < lag {
                ring.push((zx.clone(), zy.clone()));
            } else {
                ring[slot] = (zx.clone(), zy.clone());
            }
            rl2[slot] = racc.max(0.0);
        }
        found
    };
    // `entry` indexes the orbit AFTER one step, so the preperiod is one-based.
    Some((entry as u32 + 1, fundamental as u32))
}

/// `log2|v|`, read off the exponent — to within one octave, and immune to the `f64` underflow
/// that makes every linear tolerance meaningless past ~1e308×.
///
/// ⭐This is the whole trick behind solving deeper than `f64` can express. A Newton step of 1e-58000
/// is a perfectly ordinary number in bignum and is exactly `0.0` once it touches `f64` — so a
/// tolerance test written as `to_f64(&step) < tol` reads `0.0 < 0.0`, is false, and reports a
/// converged solve as "not converged". Comparing exponents has no such floor.
fn log2_abs_bf(v: &BigFloat) -> f64 {
    // ⚠**ZERO IS `Some(0)`, NOT `None`** — measured, not assumed: astro-float stores a value as
    // `0.m × 2^e`, and `exponent()` returns `None` only for NaN/Inf. Reading `None` as "zero" made
    // an exactly-zero distance report as 2^0 = one unit, which at a 2.77e89× view is 2^295
    // view-widths — a perfect solve rejected as TooFar.
    if v.is_zero() {
        return f64::NEG_INFINITY;
    }
    match v.exponent() {
        // `0.m × 2^e` with the mantissa in [0.5, 1), so log2|v| lands in (e-1, e].
        Some(e) => e as f64,
        // NaN or Inf. Infinity, so a convergence test fails and a distance test rejects: either
        // is preferable to a NaN quietly making every comparison false.
        None => f64::INFINITY,
    }
}

/// `log2` of a complex bignum's magnitude, to within an octave (the larger component dominates).
fn log2_abs_c(x: &BigFloat, y: &BigFloat) -> f64 {
    log2_abs_bf(x).max(log2_abs_bf(y))
}

/// The two magnifications a feature solve needs. ⭐**They are not the same number** as soon as
/// the user asks to be taken deeper than they currently are, and conflating them makes the
/// headline case — *"I am on this point, now take me to 1e58000×"* — fail as `TooFar`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolveScale {
    /// log2 of the magnification the ANSWER must be accurate for. Sets the working precision and
    /// the convergence tolerance: ask for more depth and you get more digits.
    pub log2_target: f64,
    /// log2 of the magnification of the view the SEED came from. Sets only how far a converged
    /// point may be from the seed before it is reported as [`MisiurewiczMiss::TooFar`] — a
    /// judgment about the view the user is LOOKING AT, which is why it cannot use the target.
    pub log2_seed: f64,
}

impl SolveScale {
    /// Solve at the depth you are already at: seed and target are the same view.
    pub fn here(log2_mag: f64) -> Self {
        Self { log2_target: log2_mag, log2_seed: log2_mag }
    }
}

/// Why a Misiurewicz solve did not produce a usable point.
///
/// ⭐These are NOT interchangeable, and collapsing them into `None` cost a user an afternoon: a
/// solve that converges onto a real point far outside the view was reported as "no point
/// converged near the view — navigate closer", when the honest advice was the opposite. The
/// caller needs to tell "there is nothing here" from "there is something, and it is over there".
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MisiurewiczMiss {
    /// `preperiod` or `period` was zero, or the formula has no Misiurewicz points.
    BadRequest,
    /// Newton stalled — the derivative vanished, or 80 iterations did not reach tolerance.
    NotConverged,
    /// Newton found a point, but it is `log2_view_widths` octaves' worth of view-widths from the
    /// seed. A large value means the requested (k, p) describes a feature far COARSER than the
    /// current view, and the way to reach it is to zoom OUT, not in.
    ///
    /// ⚠A LOG, because the linear ratio overflows `f64` in the other direction just as readily as
    /// the tolerances underflow: a point 1e400 view-widths out is not an unusual answer here.
    TooFar { log2_view_widths: f64 },
    /// A root was found but its orbit is not actually pre-periodic with this (k, p) — the pair
    /// does not fit. `residual` is |Z_{k+p} − Z_k|.
    NotPreperiodic { residual: f64 },
    /// The caller stopped it ([`SolveControl::cancel`]).
    Cancelled,
}

/// Newton-solve for the Misiurewicz point of pre-period `k` and period `p` nearest `center`.
///
/// [`SolveScale`] carries the depth to solve FOR and the depth the seed came FROM, both as
/// **log2 — not the magnification itself**, so the solve reaches the depths this app renders at.
/// An `f64` magnification capped it at 2^1020 ≈ 1e307: a request for 1e58000× came back with a
/// center good to ~307 digits, and navigating there rendered a single flat color, because the
/// coordinate was wrong by tens of thousands of digits (field report 2026-08-30).
///
/// Returns why it failed rather than a bare `None`; see [`MisiurewiczMiss`].
pub fn find_misiurewicz(
    center: &[BigFloat; 2],
    preperiod: u32,
    period: u32,
    scale: SolveScale,
    formula: u32,
) -> Result<Misiurewicz, MisiurewiczMiss> {
    find_misiurewicz_with(center, preperiod, period, scale, formula, &SolveControl::NONE)
}

/// [`find_misiurewicz`], reporting each Newton step's walk and stopping
/// ([`MisiurewiczMiss::Cancelled`]) when asked ([`SolveControl`]). The same answer when it runs to
/// the end.
pub fn find_misiurewicz_with(
    center: &[BigFloat; 2],
    preperiod: u32,
    period: u32,
    scale: SolveScale,
    formula: u32,
    ctl: &SolveControl<'_>,
) -> Result<Misiurewicz, MisiurewiczMiss> {
    if preperiod == 0 || period == 0 {
        return Err(MisiurewiczMiss::BadRequest);
    }
    if !scale.log2_target.is_finite() || !scale.log2_seed.is_finite() {
        return Err(MisiurewiczMiss::BadRequest);
    }
    let log2_mag = scale.log2_target;
    let p = precision_for_octaves(log2_mag.max(0.0).ceil() as u64);
    let Some(k) = formula_power(formula) else {
        return Err(MisiurewiczMiss::BadRequest);
    };
    let one = bf(1.0, p);
    let kf = bf(k as f64, p);
    // The view width, and the convergence tolerance, as log2. (3/mag, and a billionth of it.)
    const LOG2_3: f64 = 1.584_962_500_721_156_2;
    const LOG2_1E9: f64 = 29.897_352_853_986_263;
    let span_l2 = LOG2_3 - log2_mag.max(0.0);
    let tol_l2 = span_l2 - LOG2_1E9;
    // The view the SEED came from, which is the one the "is this the feature you are looking at?"
    // test has to be about. Solving for a deeper target legitimately leaves the answer thousands
    // of (tiny) target view-widths from the seed — that is what asking to be taken deeper means.
    let seed_span_l2 = LOG2_3 - scale.log2_seed.max(0.0);
    let total = preperiod + period;

    let mut cx = center[0].clone();
    let mut cy = center[1].clone();
    let mut converged = false;
    let mut last_l2: Option<f64> = None;
    for step in 1..=80u32 {
        // Iterate to k+p, capturing (Z_k, D_k) at the pre-period and (Z_{k+p}, D_{k+p}) at the end.
        let mut zx = bf(0.0, p);
        let mut zy = bf(0.0, p);
        let mut dx = bf(0.0, p);
        let mut dy = bf(0.0, p);
        let (mut zkx, mut zky, mut dkx, mut dky) = (bf(0.0, p), bf(0.0, p), bf(0.0, p), bf(0.0, p));
        for i in 0..total {
            if i % SOLVE_CHECK_EVERY == 0 {
                if ctl.cancelled() {
                    return Err(MisiurewiczMiss::Cancelled);
                }
                ctl.report(SolveProgress::Newton { step, done: i as u64, of: total as u64, last_l2, tol_l2 });
            }
            // D_{n+1} = k·Z_n^{k-1}·D_n + 1 ; Z_{n+1} = Z_n^k + c  (Z_n^{k-1} uses the pre-step Z_n).
            let ((nzx, nzy), (ndx, ndy)) = zd_step(&zx, &zy, &dx, &dy, &cx, &cy, k, &kf, &one, formula, p);
            zx = nzx;
            zy = nzy;
            dx = ndx;
            dy = ndy;
            if i + 1 == preperiod {
                zkx = zx.clone();
                zky = zy.clone();
                dkx = dx.clone();
                dky = dy.clone();
            }
        }
        // Newton: c -= F / F' = F · conj(F') / |F'|².
        let fx = zx.sub(&zkx, p, RM);
        let fy = zy.sub(&zky, p, RM);
        let dfx = dx.sub(&dkx, p, RM);
        let dfy = dy.sub(&dky, p, RM);
        let denom = dfx.mul(&dfx, p, RM).add(&dfy.mul(&dfy, p, RM), p, RM);
        // EXACTLY zero. `to_f64(&denom) == 0.0` also fired for a denom that is merely tiny —
        // routine at these depths, where |F'| is far below f64's floor — and turned a converged
        // solve into "not converged".
        if denom.is_zero() {
            return Err(MisiurewiczMiss::NotConverged);
        }
        let (numx, numy) = cmul_bf(&fx, &fy, &dfx, &neg_bf(&dfy, p), p);
        let stepx = numx.div(&denom, p, RM);
        let stepy = numy.div(&denom, p, RM);
        cx = cx.sub(&stepx, p, RM);
        cy = cy.sub(&stepy, p, RM);
        let step_l2 = log2_abs_c(&stepx, &stepy);
        last_l2 = Some(step_l2);
        ctl.report(SolveProgress::Newton { step, done: total as u64, of: total as u64, last_l2, tol_l2 });
        if step_l2 < tol_l2 {
            converged = true;
            break;
        }
    }
    if !converged {
        return Err(MisiurewiczMiss::NotConverged);
    }
    // ⭐VERIFIED BEFORE THE DISTANCE CHECK, and the order is load-bearing. Newton will happily
    // converge onto SOMETHING for a (k, p) that does not fit the orbit — a hand-typed (5,332) at
    // a 2.77e89x dendrite lands 1.9e56 view-widths out — and reporting that as "a point, far
    // away" would send the user zooming out after something that is not there. Rejecting the
    // mis-fit first is what lets `TooFar` mean "a REAL point, elsewhere".
    // Verify genuine pre-periodicity: recompute the residual |Z_{k+p} − Z_k| (bounded orbit ⇒ O(1)
    // values, so an absolute floor cleanly separates a real solution (≈0) from a (k,p) mismatch).
    let (mut zx, mut zy) = (bf(0.0, p), bf(0.0, p));
    let (mut zkx, mut zky) = (bf(0.0, p), bf(0.0, p));
    for i in 0..total {
        if i % SOLVE_CHECK_EVERY == 0 {
            if ctl.cancelled() {
                return Err(MisiurewiczMiss::Cancelled);
            }
            ctl.report(SolveProgress::Verify { done: i as u64, of: total as u64 });
        }
        let (nzx, nzy) = step_bf(&zx, &zy, &cx, &cy, formula, p);
        zx = nzx;
        zy = nzy;
        if i + 1 == preperiod {
            zkx = zx.clone();
            zky = zy.clone();
        }
    }
    let res =
        (to_f64(&zx.sub(&zkx, p, RM)).powi(2) + to_f64(&zy.sub(&zky, p, RM)).powi(2)).sqrt();
    if res > 1.0e-6 {
        return Err(MisiurewiczMiss::NotPreperiodic { residual: res });
    }
    // The point should sit within a few view-widths of the seed, or it is not the feature the
    // user is looking at. ⭐Reported with its DISTANCE rather than swallowed: a converged solve
    // this far out is a real point at a coarser scale, and saying how far turns a dead end into a
    // direction. (Measured at a 2.77e89× dendrite: Newton converged in two steps onto a genuine
    // (437,3) point 4.04e-77 away — 4.7e11 view-widths — and the old `None` told the user to
    // navigate CLOSER, the exact opposite of what would have found it.)
    let ddx = cx.sub(&center[0], p, RM);
    let ddy = cy.sub(&center[1], p, RM);
    let dist_l2 = log2_abs_c(&ddx, &ddy);
    if dist_l2 > seed_span_l2 + 3.0 {
        return Err(MisiurewiczMiss::TooFar { log2_view_widths: dist_l2 - seed_span_l2 });
    }
    Ok(Misiurewicz { preperiod, period, cx, cy })
}
