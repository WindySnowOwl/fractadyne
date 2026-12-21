//! Perturbation deep-zoom numerics: the bignum reference orbit (`step_bf` / `reference_orbit`),
//! series approximation, the BLA tree, nucleus / period finding, and multi-reference glitch
//! correction. The heart of the deep-zoom engine; keyed on the `u32` formula ids in
//! [`crate::formula`].

use crate::backend::RefBackend;
use crate::bignum::*;
use crate::floatexp::*;
use crate::formula;
use astro_float::BigFloat;

/// The independent bignum dwell oracles the harnesses judge a render by. Harness code, filed under
/// `src/harness/`, attached here for this module's private arithmetic and re-exported, so every
/// caller names it as before.
#[path = "harness/reference/oracle.rs"]
mod oracle;
pub use oracle::*;

/// The reference-grade dwell (`--truth`): full-step perturbation in double-double with no
/// approximation, checked against the oracle. Harness code, attached and re-exported likewise.
#[path = "harness/reference/truth.rs"]
mod truth;
pub use truth::*;

/// Bignum reference steps this process has taken: every reference-orbit build and every
/// candidate-length walk adds [`REFERENCE_STEP_BATCH`] per that many steps. A deep build is one
/// blocking call that finishes no tile for minutes, so this is its only sign of life: a headless
/// render's progress pump reads it to tell a reference that is still advancing from a wedge (a
/// 6-minute build at 1e10000 logged 12 `possible hang` lines, and the log check failed the run).
pub static REFERENCE_STEPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many steps a reference loop takes between additions to [`REFERENCE_STEPS`].
pub const REFERENCE_STEP_BATCH: u32 = 1024;

/// [`REFERENCE_STEPS`]' current value.
pub fn reference_steps() -> u64 {
    REFERENCE_STEPS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Count one reference step `n` (1-based) toward [`REFERENCE_STEPS`], a batch at a time.
#[inline]
pub(crate) fn count_reference_step(n: u32) {
    if n.is_multiple_of(REFERENCE_STEP_BATCH) {
        REFERENCE_STEPS.fetch_add(u64::from(REFERENCE_STEP_BATCH), std::sync::atomic::Ordering::Relaxed);
    }
}

/// Where a Mandelbrot reference orbit closes on itself: `Z_period ≈ 0 = Z_0`, so
/// `Z_{period+k} = Z_k` and the orbit to `period` IS the whole orbit. A pixel that reaches its end
/// continues from `Z_0` with its δ unchanged — the shader's end-of-orbit rebase
/// (`δz ← Z_n + δz − Z_0`) is then exact — so a minibrot-centered reference costs one period
/// instead of the whole iteration cap (1e10000×: 137,396 steps instead of 4.12 million).
///
/// Whether the wrap is exact ENOUGH depends on the view ([`OrbitPeriod::valid_for`]): the error
/// each wrap injects is `Z_period`, and it must stay far below the smallest pixel δ it lands on.
/// Both magnitudes are kept as log₂ — a deep nucleus's `|Z|` is `~2^-33000`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrbitPeriod {
    pub period: u32,
    /// log₂|Z_period|: the error each wrap injects.
    pub log2_z: f64,
    /// log₂|dZ_period/dc|: how far a pixel's δ has grown by then, per unit of δc.
    pub log2_d: f64,
}

/// The whole view must still be linear at the period: `|D|·span ≤ 2^-8`. Without this, nuclei
/// of every large period lie within a pixel of ANY point (they are dense), so a small Newton
/// distance `|Z_n/D_n|` alone would "find" a period at almost every late step.
pub const PERIOD_LINEAR_OCTAVES: f64 = 8.0;

/// The wrap error `|Z_period|` must be this many octaves below `|D|·span`, the δ of a pixel a
/// whole view away: 2^-38 of the view is 2^-26 of a pixel at 4096 px, so even ~30 wraps leave
/// the accumulated error far below a pixel.
pub const PERIOD_TOL_OCTAVES: f64 = 38.0;

impl OrbitPeriod {
    /// Whether wrapping at this period is exact enough for a view `2^log2_span` across.
    pub fn valid_for(&self, log2_span: f64) -> bool {
        let lin = self.log2_d + log2_span;
        lin <= -PERIOD_LINEAR_OCTAVES && self.log2_z < lin - PERIOD_TOL_OCTAVES
    }
}

/// A nucleus a walk passed near ([`PeriodProbe`]): at step `period` the view was linear
/// (`|D|·span ≤ 2^-8`, as for [`OrbitPeriod`]) and Newton's first step towards that period's
/// nucleus, `step = Z/D`, was no longer than the view's span. `c - step` is the nucleus to first
/// order. Unlike [`OrbitPeriod`] the walk does not stop: a hint is a CANDIDATE reference, which a
/// pick refines, checks is inside the view and checks closes ([`nucleus_in_view`]).
///
/// Why (2026-11-03): the deeper Cerebral Spin (bench scene 63, 6.7e152×) has its center in the
/// edge halo of a period-104,572 minibrot 52 px away at 4K. The center's orbit escapes at
/// 1,442,500 of a 2M cap, so the pick scored 100 other points and built a non-periodic 2M orbit:
/// 4.3 s of a 6.8 s render. The walk saw the nucleus at step 104,572 (|Z| = 2^-256,
/// |D| = 2^255, so 2^-511 away in a 2^-505 view) and had no way to say so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NucleusHint {
    pub period: u32,
    pub step: CFloatExp,
}

/// How many [`NucleusHint`]s a walk keeps: the earliest, so the lowest periods.
const NUCLEUS_HINT_MAX: usize = 16;

/// A hint needs `|Z| ≤ |D|·span ≤ 2^-8`, so the probe's `f64` fast path rules out anything larger.
const NUCLEUS_HINT_Z_MAX: f64 = 1.0 / 256.0;

/// Watches a Mandelbrot reference orbit (from `Z_0 = 0`) for the step that closes it, carrying
/// `D_n = dZ_n/dc` in floatexp beside the bignum walk. Fed each new `Z_n` as the loop's own `f64`
/// view; it asks for the exact extended-range value only when that view is too small to trust
/// (a near-nucleus dip, which is exactly where the decision is made).
pub(crate) struct PeriodProbe<'a> {
    log2_span: f64,
    z: CFloatExp,
    d: CFloatExp,
    n: u32,
    /// A cap that can be LOWERED while the build runs (see [`reference_orbit_periodic_until`]).
    stop_at: Option<&'a std::sync::atomic::AtomicU32>,
    pub(crate) found: Option<OrbitPeriod>,
    /// Nuclei the walk passed near ([`NucleusHint`]), earliest first. Recording them changes
    /// nothing about the walk or [`Self::found`].
    pub(crate) hints: Vec<NucleusHint>,
}

impl<'a> PeriodProbe<'a> {
    pub(crate) fn new(log2_span: f64) -> Self {
        PeriodProbe { log2_span, z: CFloatExp::ZERO, d: CFloatExp::ZERO, n: 0, stop_at: None, found: None, hints: Vec::new() }
    }

    /// Record a [`NucleusHint`] at this step if the view is linear here and the nucleus Newton
    /// points at is within a span of the walk's point.
    fn hint(&mut self) {
        if self.hints.len() >= NUCLEUS_HINT_MAX {
            return;
        }
        let d2 = self.d.re * self.d.re + self.d.im * self.d.im;
        let log2_d = 0.5 * d2.log2();
        if log2_d + self.log2_span > -PERIOD_LINEAR_OCTAVES || self.z.abs().log2() - log2_d > self.log2_span {
            return;
        }
        // Z / D = Z · conj(D) / |D|²
        let num = self.z * CFloatExp { re: self.d.re, im: self.d.im.mul_f64(-1.0) };
        let inv = d2.recip();
        self.hints.push(NucleusHint { period: self.n, step: CFloatExp { re: num.re * inv, im: num.im * inv } });
    }

    /// One step: `Z_{n+1}` was just computed; `(xv, yv)` is its truncated `f64` view and `exact()`
    /// gives it in extended range. Returns `true` when it closes the orbit (see [`OrbitPeriod`]).
    #[inline]
    pub(crate) fn step(&mut self, xv: f64, yv: f64, exact: impl FnOnce() -> CFloatExp) -> bool {
        // D_{n+1} = 2·Z_n·D_n + 1, with Z_n the PREVIOUS value.
        let one = CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO };
        self.d = (self.z * self.d).mul_f64(2.0) + one;
        self.n += 1;
        // Told to stop here: exactly where a build with this cap would have stopped (no period).
        if self.stop_at.is_some_and(|s| self.n >= s.load(std::sync::atomic::Ordering::Relaxed)) {
            return true;
        }
        let big = xv.abs().max(yv.abs());
        // A closing step needs |Z| < 2^-46 (linear ≤ -8, then 38 more octaves): anything larger
        // is ruled out from the f64 view alone, which keeps the common step to the D update.
        if big > 1e-14 || !big.is_finite() {
            self.z = CFloatExp { re: FloatExp::from_f64(xv), im: FloatExp::from_f64(yv) };
            if big <= NUCLEUS_HINT_Z_MAX {
                self.hint();
            }
            return false;
        }
        // Small: below ~1e-150 the f64 view is denormal or zero, so read the exact value.
        self.z = if big > 1e-150 {
            CFloatExp { re: FloatExp::from_f64(xv), im: FloatExp::from_f64(yv) }
        } else {
            exact()
        };
        let log2_d = self.d.abs().log2();
        let lin = log2_d + self.log2_span;
        if lin > -PERIOD_LINEAR_OCTAVES {
            return false;
        }
        let log2_z = self.z.abs().log2();
        if log2_z < lin - PERIOD_TOL_OCTAVES {
            self.found = Some(OrbitPeriod { period: self.n, log2_z, log2_d });
            return true;
        }
        self.hint();
        false
    }
}

/// What a walk's probe found: the period that closed the orbit, and the nuclei it passed near.
fn probe_outcome(probe: Option<&mut PeriodProbe<'_>>) -> (Option<OrbitPeriod>, Vec<NucleusHint>) {
    probe.map_or((None, Vec::new()), |pr| (pr.found, std::mem::take(&mut pr.hints)))
}

/// Split an `f64` into a `(hi, lo)` `f32` pair (df64, ~14 digits).
pub(crate) fn split_df64(v: f64) -> (f32, f32) {
    let hi = v as f32;
    let lo = (v - hi as f64) as f32;
    (hi, lo)
}

/// Below this magnitude a sample's plain-df32 storage degrades (f32 min normal is ~1.2e-38, and
/// GPU arithmetic flushes subnormals to zero), so it is stored in the extended form instead.
const EXT_SAMPLE_THRESHOLD: f64 = 1.0e-36;

/// Pack one orbit sample for the GPU.
///
/// Normal samples are the classic df32 pair-of-pairs `[re_hi, im_hi, re_lo, im_lo]`. A sample whose
/// magnitude is below [`EXT_SAMPLE_THRESHOLD`] would flush toward zero in that form — and a
/// deep-minibrot-family reference passes through such near-nucleus dips PERIODICALLY (validation
/// corpus 11–15: |Z| ~ 1e-71 every 4383 iterations). Zeroing a dip drops the `2Z·δz` term of the
/// perturbation recurrence at exactly those iterations; once the view is deeper than
/// ~(dip magnitude ÷ per-period orbit growth), the dropped term dominates the true `δz'` and every
/// pixel's accumulated divergence is annihilated each period — the whole frame renders as interior
/// (corpus 14/15 went uniform past ~1e142× while 13 at 1e141× still matched Fraktaler-3). Such
/// samples are stored EXTENDED-RANGE instead: `[NaN marker, exponent, m_re, m_im]` with mantissas
/// scaled by 2^-exponent (the leading one normalized to [1,2)); the shader decodes via `orbit_fe`.
/// NaN can never occur in a normal sample (the bignum pipeline yields finite values), so the marker
/// is unambiguous.
/// The reference orbit ends at its first sample past this `|Z|²` (that sample kept). 1e12 for every
/// family but the powers from 7 (design/power-families.md §4.4): their next sample, up to
/// `(1e6)^d`, would overflow the f32 lanes the GPU reads it in ([`pack_sample`]); at 1e9 it is at
/// most `(10^4.5)^8 = 1e36`. Every walk that measures a reference's length asks this, so they agree.
pub(crate) fn ref_escape2(formula: u32) -> f64 {
    ref_escape2_of_degree(f64::from(formula::power(formula)))
}

/// [`ref_escape2`] by the escape degree `d` (a custom formula's comes from its program).
pub(crate) fn ref_escape2_of_degree(d: f64) -> f64 {
    if d >= 7.0 {
        1.0e9
    } else {
        1.0e12
    }
}

pub(crate) fn pack_sample(xv: f64, yv: f64) -> [f32; 4] {
    let mag = xv.abs().max(yv.abs());
    if mag != 0.0 && mag < EXT_SAMPLE_THRESHOLD {
        // Marker layout [0.0, k, m_re + 4.0, m_im]: PROVABLY unambiguous against a legit df32
        // sample, whose invariant is `hi == 0.0 ⇒ lo == 0.0` (lo = f32(v − hi) = f32(v) = hi),
        // while here lane 2 is ≥ 2.0. Deliberately NOT a NaN marker: WGSL gives no NaN
        // guarantees — shader compilers may assume finite floats and fold `x != x` to false,
        // which silently disabled the first version of this encoding on the GPU.
        let k = mag.log2().floor() as i32;
        let s = (2.0f64).powi(-k);
        return [0.0, k as f32, (xv * s) as f32 + 4.0, (yv * s) as f32];
    }
    let (xh, xl) = split_df64(xv);
    let (yh, yl) = split_df64(yv);
    [xh, yh, xl, yl]
}

/// [`pack_sample`] for a sample whose `f64` view `(xv, yv)` may have left `f64`'s normal range,
/// with `exact()` giving it in extended range. Every orbit builder packs through this.
///
/// ⭐A dip below 2^-1022 has no faithful `f64`: the truncated view reads it as a subnormal or as 0,
/// and [`pack_sample`] stored a 0 as a plain zero sample and a subnormal as ∞ (its `2^-k` overflows
/// past 2^1023). Either one is the dropped `2Z·δz` term its note describes. Found 2026-11-03 at
/// 1e999× (the minibrot-offset set, `p14416-small-x0.6`, plain pick): a reference passing a
/// period-14,416 minibrot dips to 2^-1656 … 2^-1040 at every period, the shader read those dips as
/// 0 and ∞, and the export came out every pixel stuck to the reference — black with BLA, banded
/// without. The extended form's exponent lane holds any `i32` such a dip needs. Above 2^-1022 the
/// sample is [`pack_sample`]'s, bit for bit.
pub(crate) fn pack_sample_or(xv: f64, yv: f64, exact: impl FnOnce() -> (FloatExp, FloatExp)) -> [f32; 4] {
    if xv.abs().max(yv.abs()) >= f64::MIN_POSITIVE {
        return pack_sample(xv, yv);
    }
    let (x, y) = exact();
    // `FloatExp` keeps |m| in [1, 2), so `floor(log2 |v|)` is its exponent, and the larger part's is
    // the sample's `k`. A zero part has no exponent to offer.
    let k = match (x.m != 0.0, y.m != 0.0) {
        (false, false) => return pack_sample(0.0, 0.0),
        (true, false) => x.e,
        (false, true) => y.e,
        (true, true) => x.e.max(y.e),
    };
    let part = |v: FloatExp| if v.m == 0.0 { 0.0 } else { FloatExp { m: v.m, e: v.e - k }.to_f64() };
    [0.0, k as f32, part(x) as f32 + 4.0, part(y) as f32]
}

/// Decode either sample form back to `(re, im)` as `f64` (whose range covers the extended form).
/// CPU-side consumers (BLA build, aux aggregates, tests) must use this rather than summing the
/// lanes, or an extended sample's NaN marker poisons the arithmetic.
pub fn sample_xy(s: &[f32; 4]) -> (f64, f64) {
    if s[0] == 0.0 && s[2].abs() >= 2.0 {
        let sc = (2.0f64).powi(s[1] as i32);
        return ((s[2] as f64 - 4.0) * sc, s[3] as f64 * sc);
    }
    (s[0] as f64 + s[2] as f64, s[1] as f64 + s[3] as f64)
}

/// Complex multiply in arbitrary precision: `(ax+i·ay)·(bx+i·by)`.
pub(crate) fn cmul_bf(
    ax: &BigFloat,
    ay: &BigFloat,
    bx: &BigFloat,
    by: &BigFloat,
    p: usize,
) -> (BigFloat, BigFloat) {
    let rx = ax.mul(bx, p, RM).sub(&ay.mul(by, p, RM), p, RM);
    let ry = ax.mul(by, p, RM).add(&ay.mul(bx, p, RM), p, RM);
    (rx, ry)
}

/// One reference iteration `Z → f(Z) + c` in arbitrary precision, per formula id
/// (must match the GPU shader). Only the analytic families that support perturbation
/// are handled; others fall back to z²+c (they use the direct path instead).
pub(crate) fn step_bf(
    zx: &BigFloat,
    zy: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    p: usize,
) -> (BigFloat, BigFloat) {
    step_gen::<BigFloat>(zx, zy, cx, cy, formula, <BigFloat as RefBackend>::ctx_for(p))
}

/// [`step_bf`], generic over the arithmetic [`RefBackend`].
///
/// Every perturbation-capable family shares one `Field`-generic step (`crate::fractal`), which
/// reproduces the former hand-written arms bit-for-bit (guarded by the exact SA cross-check tests and
/// goldens). Phoenix / Newton never reach here (they use [`phoenix_step_gen`] / the direct
/// path). An unknown id defensively falls back to the Mandelbrot step — the former `_` default.
pub(crate) fn step_gen<B: RefBackend>(
    zx: &B,
    zy: &B,
    cx: &B,
    cy: &B,
    formula: u32,
    ctx: B::Ctx,
) -> (B, B) {
    crate::fractal::trait_step(formula, zx, zy, cx, cy, ctx)
        .unwrap_or_else(|| crate::fractal::trait_step(formula::MANDELBROT, zx, zy, cx, cy, ctx).unwrap())
}

/// One arbitrary-precision Phoenix step (`z' = z² + c − 0.5·z_prev`), generic over the
/// arithmetic [`RefBackend`] — it needs the previous iterate `z_prev`, which the loops thread.
/// The operation order is the
/// former hand-written `BigFloat` body verbatim — `fdouble` is `double_bf` (an exponent bump), and
/// `fmul`/`fadd`/`fsub` are the same rounded ops in the same sequence — so this is bit-identical,
/// not merely equivalent.
#[allow(clippy::too_many_arguments)]
fn phoenix_step_gen<B: RefBackend>(
    zx: &B,
    zy: &B,
    zpx: &B,
    zpy: &B,
    cx: &B,
    cy: &B,
    ctx: B::Ctx,
) -> (B, B) {
    let x2 = zx.fmul(zx, ctx);
    let y2 = zy.fmul(zy, ctx);
    let sx = x2.fsub(&y2, ctx);
    let sy = zx.fmul(zy, ctx).fdouble();
    let half = B::from_f64(0.5, ctx);
    let hpx = zpx.fmul(&half, ctx);
    let hpy = zpy.fmul(&half, ctx);
    (sx.fadd(cx, ctx).fsub(&hpx, ctx), sy.fadd(cy, ctx).fsub(&hpy, ctx))
}

/// Compute the **orbit** of a point in `f64`, for the interactive orbit overlay.
/// Mirrors the shader's direct iteration per `formula` (ids match `formula_id`).
/// Returns the successive iterates `z₀, z₁, …` (including the start) until the
/// orbit escapes (`|z|² > bailout2`), Newton converges, or `max_points` is hit.
/// For escape-time families `z₀ = 0, c = point`; for Julia/Newton `z₀ = point`.
pub fn orbit_points(
    z0: (f64, f64),
    c: (f64, f64),
    formula: u32,
    max_points: usize,
    bailout2: f64,
) -> Vec<(f64, f64)> {
    let mut pts = Vec::with_capacity(max_points.min(1024));
    let (mut zx, mut zy) = z0;
    let (mut px, mut py) = (0.0_f64, 0.0_f64); // previous iterate (Phoenix)
    pts.push((zx, zy));
    for _ in 0..max_points {
        if formula == formula::NEWTON {
            // Newton: z ← z − (z³−1)/(3z²); converges to a cube root of unity.
            let (z2x, z2y) = (zx * zx - zy * zy, 2.0 * zx * zy);
            let (z3x, z3y) = (z2x * zx - z2y * zy, z2x * zy + z2y * zx);
            let (fx, fy) = (z3x - 1.0, z3y);
            let (dx, dy) = (3.0 * z2x, 3.0 * z2y);
            let dd = dx * dx + dy * dy;
            if dd == 0.0 {
                break;
            }
            zx -= (fx * dx + fy * dy) / dd;
            zy -= (fy * dx - fx * dy) / dd;
            pts.push((zx, zy));
            if fx * fx + fy * fy < 1.0e-12 {
                break;
            }
            continue;
        }
        // Migrated families ({Mandelbrot, Multibrot3/4/5, Burning Ship}) go through the one
        // `Field`-generic step shared with `step_bf` (bit-identical in f64); the rest stay inline.
        let (nx, ny) = if let Some(r) = crate::fractal::trait_step(formula, &zx, &zy, &c.0, &c.1, ()) {
            r
        } else {
            // Only Phoenix (two-term, needs the previous iterate) remains inline; everything else
            // is migrated to the shared step above, so a non-Phoenix id here is the defensive
            // Mandelbrot default.
            let (sx, sy) = (zx * zx - zy * zy, 2.0 * zx * zy); // z²
            match formula {
                formula::PHOENIX => (sx + c.0 - 0.5 * px, sy + c.1 - 0.5 * py), // Phoenix (p=−0.5)
                _ => (sx + c.0, sy + c.1),                                      // (Mandelbrot default)
            }
        };
        px = zx;
        py = zy;
        zx = nx;
        zy = ny;
        pts.push((zx, zy));
        if zx * zx + zy * zy > bailout2 {
            break;
        }
    }
    pts
}

/// Compute a **reference orbit** starting at `Z₀ = (z0x, z0y)` with constant
/// `c = (cx, cy)`, iterated in arbitrary precision per `formula`, returned as df64
/// `[re.hi, im.hi, re.lo, im.lo]` pairs for the GPU. For the Mandelbrot-set view
/// `Z₀ = 0` and `c` is the reference point; for a Julia view `Z₀` is the reference
/// point and `c` is the Julia constant.
pub fn reference_orbit(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
) -> (Vec<[f32; 4]>, u32) {
    let (o, l, _) = reference_orbit_t(z0x, z0y, cx, cy, formula, max_iter, p);
    (o, l)
}

/// As [`reference_orbit`], in an explicitly named backend. See [`reference_orbit_t_in`].
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_in(
    backend: crate::BackendChoice,
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
) -> (Vec<[f32; 4]>, u32) {
    let (o, l, _) = reference_orbit_t_in(backend, z0x, z0y, cx, cy, formula, max_iter, p);
    (o, l)
}

/// The full-precision running state at the end of a reference orbit, so a later call can **extend**
/// it (via [`extend_reference_orbit`]) to a larger `max_iter` without recomputing the shared prefix
/// — the deep-zoom win, since the orbit build (`max_iter × step` in bignum) dominates a deep frame.
/// `escaped` marks a *complete* orbit (bailed the escape radius): nothing more to extend.
#[derive(Clone)]
pub struct OrbitTail {
    pub zx: BigFloat,
    pub zy: BigFloat,
    /// Previous iterate `Z_{n-1}` (Phoenix's two-term recurrence; zero/unused for other formulas).
    pub zpx: BigFloat,
    pub zpy: BigFloat,
    pub escaped: bool,
    /// Where the orbit closed on itself, when the build watched for it
    /// ([`reference_orbit_periodic`]): the samples then end at `Z_period ≈ 0` and ARE the whole
    /// orbit for any view [`OrbitPeriod::valid_for`] accepts. The tail is still the true state at
    /// that step, so a view the period is not valid for extends it like any other.
    pub period: Option<OrbitPeriod>,
    /// Nuclei the build's walk passed near ([`NucleusHint`]), earliest first; empty when the build
    /// did not watch for a period. A pick of this center may take one as its reference.
    pub hints: Vec<NucleusHint>,
    /// Which [`crate::BackendChoice`] built this tail (its `RefBackend::BIT`).
    ///
    /// `extend_reference_orbit` resumes in THIS backend rather than the currently selected one.
    /// The extend contract is byte-identity with a fresh build, and the only way to keep that
    /// promise across a mid-session backend switch is to finish the orbit the way it started.
    pub backend: u32,
    /// THE PRECISION SCHEDULE's state for the next step ([`SchedState`]), so an extension resumes
    /// it where a fresh build would be; `None` = every step at full precision.
    pub sched: Option<SchedState>,
    /// The masses the orbit's every step added (design/masses.md step 4, [`reference_orbit_masses_t`]),
    /// so an extension continues the same map; `None` for the fractal's own step.
    pub masses: Option<crate::masses::Masses>,
}

// ---- THE PRECISION SCHEDULE --------------------------------------------------------------------
//
// ⭐⭐A deep orbit does not need its full precision at every step. A step rounded to `p` bits
// injects an error of `2^-p` times its operands' scale (`max(|Z_n|², |c|)`: the products are
// rounded before `c` is added, so a near-return's tiny result does not make it smaller), and the
// perturbation formula carries it into every pixel's orbit exactly (`z_{n+1} = z_n² + c + e`): it
// moves each pixel as moving its `c` by `e / |dZ_{n+1}/dc|`. The build's precision `p0` was chosen for the pixel spacing at the start, where
// `dZ/dc = 1`; as the derivative grows the same pixel-relative accuracy needs fewer bits:
//
//   p_{n+1} = p0 + log2 max(|Z_n|², |c|) − log2|dZ_{n+1}/dc| + ORBIT_SCHED_MARGIN
//
// in whole 64-bit words (MPFR and astro-float then round alike), moving in steps of p0/64 and
// rising at once when a near-return resets the derivative. The derivative is carried in floatexp
// from each value's exact top bits (`to_floatexp`, byte-identical across backends), so both
// backends schedule identically. At the ladder's 1e30000 path (99,722 bits, 821,554 steps) the
// derivative grows steadily to the view's scale and the average step needs half the bits: the
// orbit and the pick's walk of it both took 66 s against 138, and not one of the 821,554 stored
// samples changed (see the margin). The `z^d + c` families from `Z_0 = 0` only (Multibrot 3–8
// since 2026-10-11, design/precision-schedule.md P1); an extension resumes the
// schedule from its tail.

mod orbit_schedule;
pub use orbit_schedule::*;

mod orbit;
pub use orbit::*;

mod sa;
pub use sa::*;

mod bla;
pub use bla::*;

mod scoring;
pub use scoring::*;

mod pick;
pub use pick::*;

mod solve;
pub use solve::*;

mod multiref_f64;
pub use multiref_f64::*;

// ---------------- aux⇄BLA coexistence: Phase-0 de-risk oracle -----------------------------------
// Measures the per-pixel error of folding a per-BLA-node reference-orbit aggregate on each skip
// (vs exact per-iteration accumulation), so we know BEFORE any GPU work whether the aux coloring
// stats can safely ride BLA/SA iteration-skipping. Trap is the canary: a min over ~the same values,
// so its error must be tiny; a large trap error means the ORACLE is buggy, not the method.
// The fold families' 2×2 BLA (design/power-families.md, phase 4).
mod bla_fold;
pub use bla_fold::*;

mod renorm;
pub use renorm::*;

#[cfg(test)]
#[path = "../tests/unit/reference/pick_deep_scoring.rs"]
mod pick_deep_scoring;

#[cfg(test)]
#[path = "../tests/unit/reference/nucleus_pick.rs"]
mod nucleus_pick;

#[cfg(test)]
#[path = "../tests/unit/reference/deep_dip_samples.rs"]
mod deep_dip_samples;

#[cfg(test)]
#[path = "../tests/unit/reference/misiurewicz_detection.rs"]
mod misiurewicz_detection;

#[cfg(test)]
#[path = "../tests/unit/reference/aux_bla_oracle.rs"]
mod aux_bla_oracle;

#[cfg(test)]
#[path = "../tests/unit/reference/sched_tests.rs"]
mod sched_tests;

#[cfg(test)]
#[path = "../tests/unit/reference/sa_budget_tests.rs"]
mod sa_budget_tests;

#[cfg(test)]
#[path = "../tests/unit/reference/precision_tail.rs"]
mod precision_tail;
