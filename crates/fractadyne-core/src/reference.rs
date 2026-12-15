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
    if n % REFERENCE_STEP_BATCH == 0 {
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
/// reproduces the former hand-written arms bit-for-bit (guarded by the exact SA cross-check tests
/// + goldens). Phoenix / Newton never reach here (they use [`phoenix_step_gen`] / the direct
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

/// Bits the schedule keeps above the need: the injected error stays 2^-112 under a pixel's own δz,
/// i.e. 64 bits under the finest sample a walk stores (the pick's 64-bit floatexp; the build's df32
/// is 48), so a stored sample has a ~2^-48 chance of a different last bit, never a different value.
pub const ORBIT_SCHED_MARGIN: f64 = 112.0;

static ORBIT_SCHEDULE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

thread_local! {
    static ORBIT_SCHEDULE_HERE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Turn the precision schedule on or off for every orbit built after (the app's `ORBIT_SCHEDULE`
/// tunable). An extension keeps the schedule its tail was built with.
pub fn set_orbit_schedule(on: bool) {
    ORBIT_SCHEDULE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Run `f` with the schedule forced on or off for builds on THIS thread: a test or an A/B in one
/// process, where flipping the process-wide switch would race every other thread.
pub fn with_orbit_schedule<R>(on: bool, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<bool>);
    impl Drop for Restore {
        fn drop(&mut self) {
            ORBIT_SCHEDULE_HERE.with(|c| c.set(self.0));
        }
    }
    let _restore = Restore(ORBIT_SCHEDULE_HERE.with(|c| c.replace(Some(on))));
    f()
}

fn orbit_schedule_on() -> bool {
    ORBIT_SCHEDULE_HERE
        .with(|c| c.get())
        .unwrap_or_else(|| ORBIT_SCHEDULE.load(std::sync::atomic::Ordering::Relaxed))
}

/// The schedule's state for the NEXT step: `dZ/dc` of the value about to be computed and the bits
/// it is computed at. Carried in [`OrbitTail`] so an extension is the fresh build's continuation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SchedState {
    pub d: CFloatExp,
    pub cur: u32,
    /// A Julia view's walk (design/precision-schedule.md P2): its pixels vary `Z_0`, so `d` is
    /// `dZ/dZ_0` and its recurrence has no `+ 1`.
    pub julia: bool,
    /// A fold family's walk (P3): the real 2×2 Jacobian `[[∂x/∂a, ∂x/∂b], [∂y/∂a, ∂y/∂b]]` (row-
    /// major) in place of the complex `d`, which is then unused (1).
    pub j: Option<[FloatExp; 4]>,
}

impl SchedState {
    /// The state before `Z_1` of a build at `p` bits (`dZ_1/dc = 1`, full precision), or `None`
    /// when the schedule is off or does not apply (not a `z^d + c` family from `Z_0 = 0`).
    pub(crate) fn fresh(p: usize, formula: u32, from_zero: bool) -> Option<SchedState> {
        let schedulable = formula_power(formula).is_some() || fold_kind(formula).is_some();
        (schedulable && from_zero && orbit_schedule_on()).then(|| SchedState {
            d: CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO },
            cur: (p.div_ceil(64) * 64) as u32,
            julia: false,
            // A fold's `Z_1 = fold(0) + c`: `dZ_1/dc` is the identity.
            j: fold_kind(formula).map(|_| MAT_ID),
        })
    }

    /// A Julia view's state before `Z_1`: the derivative is with respect to `Z_0` (`1` there), so
    /// `Z_1`'s is `d·Z_0^{d−1}`; full precision. `None` when the schedule is off or the family is
    /// not `z^d + c`.
    pub(crate) fn fresh_julia(p: usize, formula: u32, z0: CFloatExp) -> Option<SchedState> {
        if let Some((shape, d)) = fold_kind(formula) {
            return orbit_schedule_on().then(|| SchedState {
                d: CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO },
                cur: (p.div_ceil(64) * 64) as u32,
                julia: true,
                j: Some(fold_step_jacobian(shape, d, z0)),
            });
        }
        let d = formula_power(formula)?;
        orbit_schedule_on().then(|| {
            let mut zk = CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO };
            for _ in 1..d {
                zk = zk * z0;
            }
            SchedState { d: zk.mul_f64(f64::from(d)), cur: (p.div_ceil(64) * 64) as u32, julia: true, j: None }
        })
    }
}

/// The 2×2 identity, row-major.
const MAT_ID: [FloatExp; 4] = [FloatExp { m: 1.0, e: 0 }, FloatExp::ZERO, FloatExp::ZERO, FloatExp { m: 1.0, e: 0 }];

/// A fold family's shape and power (design/precision-schedule.md P3): the power-2 originals and the
/// power families' fold shapes. `None` for the `z^d + c` families and everything else.
fn fold_kind(formula: u32) -> Option<(formula::Shape, u32)> {
    use formula::Shape;
    match formula {
        formula::TRICORN => Some((Shape::Tricorn, 2)),
        formula::BURNING_SHIP => Some((Shape::BurningShip, 2)),
        formula::CELTIC => Some((Shape::Celtic, 2)),
        formula::BUFFALO => Some((Shape::Buffalo, 2)),
        f => formula::family(f).filter(|(s, _)| *s != Shape::Multibrot),
    }
}

/// One fold step's Jacobian at `Z` (row-major, with respect to `(Re Z, Im Z)`): `F·P(u)·G`, where
/// `G` is the fold before the power (Burning Ship: `diag(sgn x, sgn y)`, so `u = |x| + i|y|`), `P`
/// the 2×2 of multiplying by `d·u^{d−1}`, and `F` the fold after (Tricorn `diag(1, −1)`, Celtic
/// `diag(sgn Re z^d, 1)`, Buffalo `diag(sgn Re z^d, sgn Im z^d)`). The power-2 Burning Ship folds
/// `Im(z²)` after the square instead — the same matrix, since `sgn(Im z²) = sgn x · sgn y`. Every
/// factor is a similarity or a reflection, so the product is a similarity of scale `|d·u^{d−1}|`.
/// The signs come from the floatexp `Z`: exact for `x`, `y`; for `z^d` they can only differ from the
/// bignum step's where that coordinate is within 2^-53 of zero, which the margin covers.
fn fold_step_jacobian(shape: formula::Shape, d: u32, z: CFloatExp) -> [FloatExp; 4] {
    use formula::Shape;
    let one = CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO };
    let sgn = |v: FloatExp| if v.m < 0.0 { -1.0 } else { 1.0 };
    let (gx, gy) = if shape == Shape::BurningShip { (sgn(z.re), sgn(z.im)) } else { (1.0, 1.0) };
    let u = CFloatExp { re: z.re.mul_f64(gx), im: z.im.mul_f64(gy) };
    let mut uk = one;
    for _ in 1..d {
        uk = uk * u;
    }
    let p = uk.mul_f64(f64::from(d)); // d·u^{d−1} = a + ib
    let (fx, fy) = match shape {
        Shape::Tricorn => (1.0, -1.0),
        Shape::Celtic | Shape::Buffalo => {
            let mut w = one;
            for _ in 0..d {
                w = w * z;
            }
            (sgn(w.re), if shape == Shape::Buffalo { sgn(w.im) } else { 1.0 })
        }
        Shape::BurningShip | Shape::Multibrot => (1.0, 1.0),
    };
    // F·[[a, −b], [b, a]]·G
    [p.re.mul_f64(fx * gx), p.im.mul_f64(-fx * gy), p.im.mul_f64(fy * gx), p.re.mul_f64(fy * gy)]
}

/// `a·b` for row-major 2×2 floatexp matrices.
fn mat_mul(a: [FloatExp; 4], b: [FloatExp; 4]) -> [FloatExp; 4] {
    [a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3], a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3]]
}

/// A lower bound on `log2 σ_min(J)`, the least a rounding error is shrunk on its way back to the
/// parameter: `σ_min = |det J| / σ_max ≥ |det J| / ‖J‖_F`. A determinant that cancels (under 2^-40
/// of its two products) is not trusted: −∞, so the step runs at full precision.
fn log2_sigma_min(j: [FloatExp; 4]) -> f64 {
    let (p, q) = (j[0] * j[3], j[1] * j[2]);
    let det = (p - q).abs();
    let fro2 = j[0] * j[0] + j[1] * j[1] + j[2] * j[2] + j[3] * j[3];
    if det.m == 0.0 || det.lt((p.abs() + q.abs()).mul_f64(1.0e-12)) {
        return f64::NEG_INFINITY;
    }
    det.log2() - 0.5 * fro2.log2()
}

/// The schedule a fresh walk from `(z0x, z0y)` starts with: a Julia view's when `julia` (its
/// derivative with respect to `Z_0`), else a c-plane walk's from `Z_0 = 0` ([`SchedState::fresh`]).
pub(crate) fn start_sched(p: usize, formula: u32, z0x: &BigFloat, z0y: &BigFloat, julia: bool) -> Option<SchedState> {
    if julia {
        SchedState::fresh_julia(p, formula, CFloatExp { re: bf_to_floatexp(z0x), im: bf_to_floatexp(z0y) })
    } else {
        SchedState::fresh(p, formula, z0x.is_zero() && z0y.is_zero())
    }
}

/// One walk's schedule: [`SchedState`] plus what it is reckoned against. Inactive (`bits` = the
/// full precision, `advance` a no-op) without a state.
pub(crate) struct Schedule {
    st: Option<SchedState>,
    /// The family's power `d` (`z^d + c`; 2 for Mandelbrot; a fold family's own), which the
    /// derivative and the error term follow.
    power: u32,
    /// A fold family's shape (P3), whose 2×2 Jacobian the state then carries.
    fold: Option<formula::Shape>,
    full: u32,
    q: u32,
    cxf: f64,
    cyf: f64,
    /// Steps computed below full precision (diagnostics).
    pub(crate) reduced: u64,
    /// `FRACTADYNE_SCHED_TRACE=<dir>` only: every change of the step's bits, written to a CSV in
    /// `<dir>` when the walk ends (see [`SchedTrace`]).
    trace: Option<Box<SchedTrace>>,
}

/// Where a scheduled walk spends its time: one row per change of the step's bits (step index, new
/// bits, `log2|Z_n|`, `log2|dZ/dc|`, nanoseconds since the walk began), so the time at each
/// precision is the gap to the next row. Diagnostics only, and only when the variable is set: the
/// untraced walk pays one `Option` test per step.
struct SchedTrace {
    dir: std::path::PathBuf,
    t0: std::time::Instant,
    n: u64,
    rows: Vec<(u64, u32, f32, f32, u64)>,
}

fn sched_trace_dir() -> Option<&'static std::path::Path> {
    static DIR: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| std::env::var_os("FRACTADYNE_SCHED_TRACE").map(std::path::PathBuf::from))
        .as_deref()
}

impl Drop for Schedule {
    fn drop(&mut self) {
        let Some(t) = self.trace.take() else { return };
        // The pick scores ~100 short candidate walks; only a real build is worth a file.
        if t.n < 10_000 {
            return;
        }
        static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = t.dir.join(format!("sched-{}-{}-{seq}.csv", self.full, std::process::id()));
        let mut s = String::from("step,bits,log2_z,log2_d,ns\n");
        for (n, b, z, d, ns) in &t.rows {
            s.push_str(&format!("{n},{b},{z},{d},{ns}\n"));
        }
        s.push_str(&format!("{},{},,,{}\n", t.n, self.st.map_or(self.full, |st| st.cur), t.t0.elapsed().as_nanos()));
        let _ = std::fs::write(path, s);
    }
}

impl Schedule {
    /// For a walk of `formula` at `p` bits of the point `c` (its `f64` view, `crate::to_f64` of
    /// the carrier).
    pub(crate) fn new(p: usize, formula: u32, cxf: f64, cyf: f64, st: Option<SchedState>) -> Schedule {
        let full = (p.div_ceil(64) * 64) as u32;
        let trace = st.and_then(|st| {
            sched_trace_dir().map(|dir| {
                Box::new(SchedTrace {
                    dir: dir.to_path_buf(),
                    t0: std::time::Instant::now(),
                    n: 0,
                    rows: vec![(0, st.cur, f32::NAN, 0.0, 0)],
                })
            })
        });
        let fold = fold_kind(formula);
        let power = formula_power(formula).or(fold.map(|(_, d)| d)).unwrap_or(2);
        Schedule { st, power, fold: fold.map(|(s, _)| s), full, q: (full / 64 / 64 * 64).max(64), cxf, cyf, reduced: 0, trace }
    }

    pub(crate) fn active(&self) -> bool {
        self.st.is_some()
    }

    /// The bits the next value is computed at.
    pub(crate) fn bits(&self) -> u32 {
        self.st.map_or(self.full, |s| s.cur)
    }

    pub(crate) fn state(&self) -> Option<SchedState> {
        self.st
    }

    /// `Z_n` was just computed (its exact top bits `z` and `f64` view `xv, yv`): reckon `Z_{n+1}`.
    pub(crate) fn advance(&mut self, z: CFloatExp, xv: f64, yv: f64) {
        let Some(st) = self.st.as_mut() else { return };
        let one = CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO };
        let r2 = xv * xv + yv * yv;
        // `dZ_{n+1}/dc = d·Z_n^{d−1}·dZ_n/dc + 1`, and the step's operands are `|Z_n|^d` (every
        // partial product of the power is rounded, but each one's error reaches the result scaled
        // to `|Z_n|^d`; their count, under `log2 d` bits, is inside the margin) against `|c|`.
        // Mandelbrot keeps its arithmetic exactly, so its schedule — and so its samples and
        // orbit blobs — are unchanged.
        // A Julia walk's derivative is `dZ/dZ_0`: the same product without the `+ 1`.
        let operands = if let (Some(j), Some(shape)) = (st.j, self.fold) {
            // A fold family (P3): the 2×2 Jacobian, `J' = J_step·J (+ I in the c plane)`.
            let mut a = mat_mul(fold_step_jacobian(shape, self.power, z), j);
            if !st.julia {
                a[0] = a[0] + FloatExp::from_f64(1.0);
                a[3] = a[3] + FloatExp::from_f64(1.0);
            }
            st.j = Some(a);
            r2.powf(f64::from(self.power) / 2.0)
        } else if self.power == 2 {
            st.d = if st.julia { (z * st.d).mul_f64(2.0) } else { (z * st.d).mul_f64(2.0) + one };
            r2
        } else {
            let mut zk = z; // Z^{d−1}
            for _ in 2..self.power {
                zk = zk * z;
            }
            let dz = (zk * st.d).mul_f64(f64::from(self.power));
            st.d = if st.julia { dz } else { dz + one };
            r2.powf(f64::from(self.power) / 2.0)
        };
        // ⛔The step's error is its OPERANDS' scale, not its result's: x², y² and their difference
        // are each rounded to the step's bits before `c` is added, so a near-return (Z_n² ≈ −c,
        // the result ~1e-71) still carries 2^-p·|c| of absolute error. Reckoned from |Z_{n+1}| the
        // first version gave such a step 64 bits — its f64 estimate canceled to 0 — and at the
        // 1.2e148 corpus center the orbit lost its dip at step 4,383 and escaped at 6,780 where it
        // survives 363,791.
        let scale = operands.max(self.cxf.hypot(self.cyf));
        let full = self.full as f64;
        // How much a rounding error shrinks on its way back to the parameter: `|dZ/dc|` (conformal),
        // or a fold Jacobian's least singular value.
        let contraction = match st.j {
            Some(j) => log2_sigma_min(j),
            None => st.d.abs().log2(),
        };
        let need = full + scale.log2() - contraction + ORBIT_SCHED_MARGIN;
        let target = if need.is_nan() || need >= full {
            self.full
        } else {
            ((need.max(64.0) / self.q as f64).ceil() as u32 * self.q).clamp(64, self.full)
        };
        if target > st.cur || target + self.q <= st.cur {
            if let Some(t) = self.trace.as_mut() {
                let ns = t.t0.elapsed().as_nanos() as u64;
                t.rows.push((t.n + 1, target, z.abs().log2() as f32, st.d.abs().log2() as f32, ns));
            }
            st.cur = target;
        }
        if let Some(t) = self.trace.as_mut() {
            t.n += 1;
        }
        self.reduced += u64::from(st.cur < self.full);
    }
}

/// Append `Z_{n+1..max_iter}` (df64 samples) to `out`, which already holds `Z_0..Z_n`, iterating from
/// the running state `(zx, zy)` with previous iterate `(zpx, zpy)`. Returns the final [`OrbitTail`].
/// Shared by the fresh build and the extend path so both emit **byte-identical** samples. `fe`,
/// when present, also records each new iterate extended-range, as the pick's scoring walk does
/// (see [`CentreWalk`]).
#[allow(clippy::too_many_arguments)]
fn run_orbit(
    out: &mut Vec<[f32; 4]>,
    bit: u32,
    zx: BigFloat,
    zy: BigFloat,
    zpx: BigFloat,
    zpy: BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    n: u32,
    max_iter: u32,
    p: usize,
    probe: Option<&mut PeriodProbe<'_>>,
    fe: Option<&mut Vec<CFloatExp>>,
    julia: bool,
    masses: Option<&crate::masses::Masses>,
    v_out: Option<&mut Vec<[f32; 4]>>,
    trace: Option<&mut crate::optics::OpticsTrace>,
) -> OrbitTail {
    // No schedule with masses: it reckons the derivative of the fractal's own step, which the
    // masses' pull changes (design/masses.md §11).
    let sched = if n == 0 && masses.is_none() {
        start_sched(p, formula, &zx, &zy, julia)
    } else {
        None
    };
    dispatch_orbit(
        bit, out, zx, zy, zpx, zpy, cx, cy, formula, n, max_iter, p, probe, sched, fe, masses,
        v_out, trace,
    )
    .expect("a BackendChoice variant only exists when its backend is compiled in")
}

/// Run the orbit in the backend identified by `bit`. The ONE place the backend is chosen.
///
/// An unrecognized `bit` cannot arise from a fresh build (it comes from the selection, which is a
/// typed enum); it can only reach here from an [`OrbitTail`] tagged by a backend this binary does
/// not have. That is not reachable today — a tail never leaves the process — and if it ever
/// becomes reachable, falling back to a *different* backend would silently break the extend
/// contract, so it refuses instead (see the caller).
#[allow(clippy::too_many_arguments)]
fn dispatch_orbit(
    bit: u32,
    out: &mut Vec<[f32; 4]>,
    zx: BigFloat,
    zy: BigFloat,
    zpx: BigFloat,
    zpy: BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    n: u32,
    max_iter: u32,
    p: usize,
    probe: Option<&mut PeriodProbe<'_>>,
    sched: Option<SchedState>,
    fe: Option<&mut Vec<CFloatExp>>,
    masses: Option<&crate::masses::Masses>,
    v_out: Option<&mut Vec<[f32; 4]>>,
    trace: Option<&mut crate::optics::OpticsTrace>,
) -> Option<OrbitTail> {
    match bit {
        0 => Some(run_orbit_carrier::<BigFloat>(
            out, zx, zy, zpx, zpy, cx, cy, formula, n, max_iter, p, probe, sched, fe, masses,
            v_out, trace,
        )),
        // The masses' pull is computed in the carrier (`Masses::force_bf`): the generic loop, never
        // the backend's in-place one, which has no term for it.
        #[cfg(feature = "rug")]
        1 if masses.is_some() => Some(run_orbit_carrier::<rug::Float>(
            out, zx, zy, zpx, zpy, cx, cy, formula, n, max_iter, p, probe, sched, fe, masses,
            v_out, trace,
        )),
        #[cfg(feature = "rug")]
        1 => {
            // Prefer the backend's allocation-free loop where it has one; fall back to the generic
            // path otherwise, which is still MPFR — just allocating per operation. The two are held
            // byte-identical by the cross-backend matrix, which covers every formula id.
            let mut probe = probe;
            let mut fe = fe;
            let fast = crate::backend_rug::try_run_orbit_inplace(
                out, &zx, &zy, cx, cy, formula, n, max_iter, p, probe.as_deref_mut(), sched, fe.as_deref_mut(),
            );
            match fast {
                Some((tzx, tzy, escaped, sched)) => {
                    // The fast path bypasses `run_orbit_carrier`, which is where the observation
                    // is normally recorded -- so record it here, after the work, or the backend
                    // stamp silently under-reports whenever the fast path is the one that ran.
                    crate::backend::note_observed::<rug::Float>();
                    let (period, hints) = probe_outcome(probe);
                    Some(OrbitTail {
                        zx: tzx,
                        zy: tzy,
                        zpx,
                        zpy,
                        escaped,
                        period,
                        hints,
                        backend: <rug::Float as RefBackend>::BIT,
                        sched,
                        masses: None,
                    })
                }
                None => Some(run_orbit_carrier::<rug::Float>(
                    out, zx, zy, zpx, zpy, cx, cy, formula, n, max_iter, p, probe, sched, fe, None,
                    None, None,
                )),
            }
        }
        _ => None,
    }
}

/// Convert the carrier state into backend `B`, run the loop, convert the tail back.
///
/// **This is the only place a backend swap touches.** Dispatch is once per orbit build, and the
/// conversions are O(p) against `max_iter` bignum steps inside — free at any depth we render. For
/// `B = BigFloat` every conversion is a `clone`, so the result is the former hand-written loop's
/// output verbatim; [`OrbitTail`] therefore stays in the carrier type and an `extend` can resume
/// from a tail regardless of which backend produced it.
#[allow(clippy::too_many_arguments)]
fn run_orbit_carrier<B: RefBackend>(
    out: &mut Vec<[f32; 4]>,
    zx: BigFloat,
    zy: BigFloat,
    zpx: BigFloat,
    zpy: BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    n: u32,
    max_iter: u32,
    p: usize,
    mut probe: Option<&mut PeriodProbe<'_>>,
    sched: Option<SchedState>,
    fe: Option<&mut Vec<CFloatExp>>,
    masses: Option<&crate::masses::Masses>,
    v_out: Option<&mut Vec<[f32; 4]>>,
    trace: Option<&mut crate::optics::OpticsTrace>,
) -> OrbitTail {
    let ctx = B::ctx_for(p);
    let (bzx, bzy) = (B::from_carrier(&zx, ctx), B::from_carrier(&zy, ctx));
    let (bzpx, bzpy) = (B::from_carrier(&zpx, ctx), B::from_carrier(&zpy, ctx));
    let (bcx, bcy) = (B::from_carrier(cx, ctx), B::from_carrier(cy, ctx));
    let mut sched = Schedule::new(p, formula, to_f64(cx), to_f64(cy), sched);
    let pull = masses.map(|m| (m, p));
    let (zx, zy, zpx, zpy, escaped) = run_orbit_gen::<B>(
        out,
        bzx,
        bzy,
        bzpx,
        bzpy,
        &bcx,
        &bcy,
        formula,
        n,
        max_iter,
        ctx,
        probe.as_deref_mut(),
        &mut sched,
        fe,
        pull,
        v_out,
        trace,
    );
    // Stamp AFTER the work, not before: `crate::backend::status_line` is quoted by the startup
    // log, crash reports and every gate, and must report what ran rather than what was asked for.
    crate::backend::note_observed::<B>();
    let (period, hints) = probe_outcome(probe);
    OrbitTail {
        zx: zx.to_carrier(ctx),
        zy: zy.to_carrier(ctx),
        zpx: zpx.to_carrier(ctx),
        zpy: zpy.to_carrier(ctx),
        escaped,
        period,
        hints,
        backend: B::BIT,
        sched: sched.state(),
        masses: masses.cloned(),
    }
}

/// [`run_orbit`], generic over the arithmetic [`RefBackend`] — the loop that is `max_iter × step`
/// in bignum and dominates a deep frame (the blessed bench-matrix baseline puts it at 66% of
/// `deep-interior-1e148`). Returns the running state plus whether the orbit escaped.
///
/// The emitted samples come from [`RefBackend::to_f64_trunc`], **not** a library's own `to_f64`:
/// `crate::to_f64` truncates, and a round-to-nearest conversion would shift samples by ~1 ulp even
/// with a bit-identical bignum state. See `backend.rs` for the full contract.
#[allow(clippy::too_many_arguments)]
fn run_orbit_gen<B: RefBackend>(
    out: &mut Vec<[f32; 4]>,
    mut zx: B,
    mut zy: B,
    mut zpx: B,
    mut zpy: B,
    cx: &B,
    cy: &B,
    formula: u32,
    mut n: u32,
    max_iter: u32,
    ctx: B::Ctx,
    mut probe: Option<&mut PeriodProbe<'_>>,
    sched: &mut Schedule,
    mut fe: Option<&mut Vec<CFloatExp>>,
    masses: Option<(&crate::masses::Masses, usize)>,
    mut v_out: Option<&mut Vec<[f32; 4]>>,
    mut trace: Option<&mut crate::optics::OpticsTrace>,
) -> (B, B, B, B, bool) {
    let mut escaped = false;
    // THE MIRRORS AND LENSES (design/optics.md step 4): the hop from Z_n to the step's end, after the
    // masses' pull, at the build's precision; `trace` takes each step's meetings (t and s exact, which
    // element and root) for the GPU's difference step, which works out everything else again.
    let optics = masses
        .filter(|(m, _)| m.optics().active())
        .map(|(m, p)| (m.optics(), p));
    if let (Some(tr), Some(_)) = (trace.as_deref_mut(), optics) {
        if tr.start.is_empty() {
            tr.start.push(0);
        }
    }
    let escape2 = ref_escape2(formula);
    // THE MASSES' MOMENTUM (design/masses.md §17): v ← μ·v + Σ F(Z_n), Z_{n+1} = f(Z_n, c) + v, from
    // v₀ = 0. The velocity rides in Phoenix's previous-iterate slot (`zpx`, `zpy`, no formula with
    // masses has one), so the tail carries it to an extension; `v_out` takes V_{n+1} beside each
    // Z_{n+1}. At μ = 0 the step below is the masses' own, bit for bit.
    let momentum = match masses {
        Some((m, p)) if m.momentum() != 0.0 => Some(B::from_carrier(
            &BigFloat::from_f64(m.momentum(), p.max(64)),
            ctx,
        )),
        _ => None,
    };
    while n < max_iter {
        // The precision schedule's bits for this step (only the `z^d + c` families from 0 schedule).
        let ctx = if sched.active() { B::ctx_for(sched.bits() as usize) } else { ctx };
        let (mut nzx, mut nzy) = if formula == formula::PHOENIX {
            phoenix_step_gen(&zx, &zy, &zpx, &zpy, cx, cy, ctx)
        } else {
            step_gen(&zx, &zy, cx, cy, formula, ctx)
        };
        // The masses' pull at Z_n, added after the step (design/masses.md §2 point 2), at the
        // build's precision `p` and carried over exactly (`from_carrier` never rounds).
        if let Some((m, p)) = masses {
            let (fx, fy) = m.force_bf(&zx.to_carrier(ctx), &zy.to_carrier(ctx), p);
            let (fx, fy) = (B::from_carrier(&fx, ctx), B::from_carrier(&fy, ctx));
            match momentum.as_ref() {
                Some(mu) => {
                    let vx = zpx.fmul(mu, ctx).fadd(&fx, ctx);
                    let vy = zpy.fmul(mu, ctx).fadd(&fy, ctx);
                    nzx = nzx.fadd(&vx, ctx);
                    nzy = nzy.fadd(&vy, ctx);
                    if let Some(v) = v_out.as_deref_mut() {
                        let (xh, xl) = split_df64(vx.to_f64_trunc());
                        let (yh, yl) = split_df64(vy.to_f64_trunc());
                        v.push([xh, yh, xl, yl]);
                    }
                    zpx = vx;
                    zpy = vy;
                }
                None => {
                    nzx = nzx.fadd(&fx, ctx);
                    nzy = nzy.fadd(&fy, ctx);
                }
            }
        }
        if let Some((o, p)) = optics {
            let ((wx, wy), stages) = o.hop_hp(
                &zx.to_carrier(ctx),
                &zy.to_carrier(ctx),
                &nzx.to_carrier(ctx),
                &nzy.to_carrier(ctx),
                p,
            );
            nzx = B::from_carrier(&wx, ctx);
            nzy = B::from_carrier(&wy, ctx);
            if let Some(tr) = trace.as_deref_mut() {
                tr.push_step(&stages);
            }
        }
        if formula == formula::PHOENIX {
            // Shift z_prev ← z (before z ← z'); std::mem::replace avoids a bignum clone.
            zpx = std::mem::replace(&mut zx, nzx);
            zpy = std::mem::replace(&mut zy, nzy);
        } else {
            zx = nzx;
            zy = nzy;
        }
        let xv = zx.to_f64_trunc();
        let yv = zy.to_f64_trunc();
        out.push(pack_sample_or(xv, yv, || (zx.to_floatexp(), zy.to_floatexp())));
        if let Some(s) = fe.as_deref_mut() {
            s.push(CFloatExp { re: zx.to_floatexp(), im: zy.to_floatexp() });
        }
        n += 1;
        count_reference_step(n);
        if xv * xv + yv * yv > escape2 {
            escaped = true;
            break;
        }
        // Before the probe: a tail the probe stops at must still be ready for the next step.
        if sched.active() {
            sched.advance(CFloatExp { re: zx.to_floatexp(), im: zy.to_floatexp() }, xv, yv);
        }
        if let Some(pr) = probe.as_deref_mut() {
            if pr.step(xv, yv, || CFloatExp { re: zx.to_floatexp(), im: zy.to_floatexp() }) {
                break;
            }
        }
    }
    (zx, zy, zpx, zpy, escaped)
}

/// As [`reference_orbit`], but also returns the full-precision [`OrbitTail`] so the orbit can be
/// resumed/extended later (see [`extend_reference_orbit`]).
pub fn reference_orbit_t(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    reference_orbit_t_in(crate::backend::selected(), z0x, z0y, cx, cy, formula, max_iter, p)
}

/// As [`reference_orbit_t`], but in an **explicitly named** backend rather than the session's
/// selection.
///
/// The selection is a process-wide one-shot — right for an application, useless for the two things
/// that most need to compare backends: a bit-identity test and a cost A/B, both of which must run
/// both arithmetics in ONE process to be free of build and machine confounds. Those are exactly
/// the measurements a second backend has to justify itself with, so the capability is part of the
/// API rather than a test-only back door.
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_t_in(
    backend: crate::BackendChoice,
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    reference_orbit_t_rec(
        backend, z0x, z0y, cx, cy, formula, max_iter, p, None, false, None, None, None,
    )
}

/// [`reference_orbit_t`] for a JULIA view: `Z_0` is the reference point, `c` the Julia constant,
/// and the precision schedule follows `dZ/dZ_0` (the view's pixels vary the start). The c-plane
/// entry cannot tell a Julia view from `Z_0 ≠ 0`, so the caller names the plane.
pub fn reference_orbit_julia_t(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    reference_orbit_julia_t_in(crate::backend::selected(), z0x, z0y, cx, cy, formula, max_iter, p)
}

/// [`reference_orbit_julia_t`] in an explicitly named backend, for the cross-backend identity
/// suite (see [`reference_orbit_t_in`]). Not part of the app-facing API.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_julia_t_in(
    backend: crate::BackendChoice,
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    reference_orbit_t_rec(
        backend, z0x, z0y, cx, cy, formula, max_iter, p, None, true, None, None, None,
    )
}

/// [`reference_orbit_t`] (or [`reference_orbit_julia_t`] with `julia`) with the masses' pull added
/// to every step (design/masses.md step 4): `Z_{n+1} = f(Z_n, c) + Σ F(Z_n)`, the pull in arbitrary
/// precision at `p` bits ([`crate::masses::Masses::force_bf`]). Every step at full precision (no
/// schedule: it reckons the fractal's own derivative), and the tail keeps the masses, so
/// [`extend_reference_orbit`] continues the same map. Masses that move no orbit build the plain
/// orbit, bit for bit.
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_masses_t(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    masses: &crate::masses::Masses,
    max_iter: u32,
    p: usize,
    julia: bool,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    let (orbit, len, tail, _) =
        reference_orbit_masses_vt(z0x, z0y, cx, cy, formula, masses, max_iter, p, julia);
    (orbit, len, tail)
}

/// [`reference_orbit_masses_t`] and, with the masses' momentum (design/masses.md §17), the velocity
/// beside each sample: `V_0 = 0, V_1..`, one for each `Z_n`, df32 as Z's are (`[re hi, im hi, re
/// lo, im lo]`). Empty without momentum.
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_masses_vt(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    masses: &crate::masses::Masses,
    max_iter: u32,
    p: usize,
    julia: bool,
) -> (Vec<[f32; 4]>, u32, OrbitTail, Vec<[f32; 4]>) {
    let (orbit, len, tail, v, _) =
        reference_orbit_masses_ovt(z0x, z0y, cx, cy, formula, masses, max_iter, p, julia);
    (orbit, len, tail, v)
}

/// [`reference_orbit_masses_vt`] and, with mirrors or lenses (design/optics.md step 4), what each step's
/// hop met ([`crate::optics::OpticsTrace`]: `start` one longer than the steps); empty without.
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_masses_ovt(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    masses: &crate::masses::Masses,
    max_iter: u32,
    p: usize,
    julia: bool,
) -> (
    Vec<[f32; 4]>,
    u32,
    OrbitTail,
    Vec<[f32; 4]>,
    crate::optics::OpticsTrace,
) {
    let masses = Some(masses).filter(|m| m.active());
    let mut v = Vec::new();
    let sink = masses.filter(|m| m.momentum() != 0.0).map(|_| {
        v.reserve(max_iter as usize + 1);
        v.push([0.0; 4]); // V_0
        &mut v
    });
    let mut trace = crate::optics::OpticsTrace::default();
    let trace_sink = masses.filter(|m| m.optics().active()).map(|_| &mut trace);
    let (orbit, len, tail) = reference_orbit_t_rec(
        crate::backend::selected(),
        z0x,
        z0y,
        cx,
        cy,
        formula,
        max_iter,
        p,
        None,
        julia,
        masses,
        sink,
        trace_sink,
    );
    (orbit, len, tail, v, trace)
}

/// [`reference_orbit_t_in`] that can also record the orbit extended-range into `fe`
/// (`Z_0..=Z_len−1`, as [`orbit_length_in`]'s sink does), and add the masses' pull to every step,
/// recording the momentum's velocity into `v_out` (which holds `V_0`).
#[allow(clippy::too_many_arguments)]
fn reference_orbit_t_rec(
    backend: crate::BackendChoice,
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    mut fe: Option<&mut Vec<CFloatExp>>,
    julia: bool,
    masses: Option<&crate::masses::Masses>,
    v_out: Option<&mut Vec<[f32; 4]>>,
    trace: Option<&mut crate::optics::OpticsTrace>,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    let bit = backend.bit();
    let mut out = Vec::with_capacity(max_iter as usize + 1);
    let zx = z0x.clone();
    let zy = z0y.clone();
    // Previous iterate, for Phoenix's two-term recurrence (unused by other formulas). Starts at 0.
    let zpx = BigFloat::from_f64(0.0, p);
    let zpy = BigFloat::from_f64(0.0, p);
    let (xh, xl) = split_df64(to_f64(&zx));
    let (yh, yl) = split_df64(to_f64(&zy));
    out.push([xh, yh, xl, yl]); // Z_0
    if let Some(s) = fe.as_deref_mut() {
        s.push(CFloatExp { re: bf_to_floatexp(&zx), im: bf_to_floatexp(&zy) });
    }
    let tail = run_orbit(
        &mut out, bit, zx, zy, zpx, zpy, cx, cy, formula, 0, max_iter, p, None, fe, julia, masses,
        v_out, trace,
    );
    let len = out.len() as u32;
    (out, len, tail)
}

/// [`reference_orbit_t`] that stops where the orbit closes on itself ([`OrbitPeriod`]), for a
/// view `2^log2_span` across: the returned samples are then `Z_0..=Z_period` and the tail
/// carries the period. Mandelbrot from `Z_0 = 0` only (the derivative the probe carries is
/// `d/dc` of `z² + c`); anything else is the plain build.
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_periodic(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    log2_span: f64,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    reference_orbit_periodic_in(crate::backend::selected(), z0x, z0y, cx, cy, formula, max_iter, p, log2_span)
}

/// [`reference_orbit_periodic`] in an explicitly named backend (see [`reference_orbit_t_in`]).
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_periodic_in(
    backend: crate::BackendChoice,
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    log2_span: f64,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    reference_orbit_periodic_until_in(backend, z0x, z0y, cx, cy, formula, max_iter, p, log2_span, None, None)
}

/// [`reference_orbit_periodic`] whose cap can be lowered WHILE it runs: the build stops after
/// `stop_at` steps if that comes first, exactly where a build capped there stops. A `--render`
/// starts its reference before the GPU exists and so before it knows the device's orbit cap; when
/// that cap turns out smaller, the running build is told it rather than discarded and built again
/// (a 1e30000 minibrot built its 220 s reference twice, in parallel). Mandelbrot from `Z_0 = 0`
/// only — the probe is what watches the cap; other builds ignore it.
///
/// `fe`, when present, also records the orbit extended-range — exactly the samples the pick's
/// phase 2 records walking the same point at the same precision (see [`CentreWalk`]), so the
/// pick can take the center's walk from this build instead of walking it again.
#[allow(clippy::too_many_arguments)]
pub fn reference_orbit_periodic_until(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    log2_span: f64,
    stop_at: Option<&std::sync::atomic::AtomicU32>,
    fe: Option<&mut Vec<CFloatExp>>,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    let backend = crate::backend::selected();
    reference_orbit_periodic_until_in(backend, z0x, z0y, cx, cy, formula, max_iter, p, log2_span, stop_at, fe)
}

#[allow(clippy::too_many_arguments)]
fn reference_orbit_periodic_until_in(
    backend: crate::BackendChoice,
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    log2_span: f64,
    stop_at: Option<&std::sync::atomic::AtomicU32>,
    mut fe: Option<&mut Vec<CFloatExp>>,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    if formula != formula::MANDELBROT || !z0x.is_zero() || !z0y.is_zero() {
        return reference_orbit_t_rec(
            backend, z0x, z0y, cx, cy, formula, max_iter, p, fe, false, None, None, None,
        );
    }
    let mut probe = PeriodProbe::new(log2_span);
    probe.stop_at = stop_at;
    let mut out = Vec::new();
    out.push([0.0f32; 4]); // Z_0 = 0
    if let Some(s) = fe.as_deref_mut() {
        s.push(CFloatExp { re: FloatExp::ZERO, im: FloatExp::ZERO });
    }
    let zero = BigFloat::from_f64(0.0, p);
    let tail = run_orbit(
        &mut out,
        backend.bit(),
        zero.clone(),
        zero.clone(),
        zero.clone(),
        zero,
        cx,
        cy,
        formula,
        0,
        max_iter,
        p,
        Some(&mut probe),
        fe,
        false,
        None,
        None,
        None,
    );
    let len = out.len() as u32;
    (out, len, tail)
}

/// Extend a previously-built (truncated) orbit to a larger `max_iter` **without recomputing the
/// shared prefix**. `prefix` = the cached `Z_0..Z_k` samples; `tail` = the full-precision running
/// state at `Z_k` from [`reference_orbit_t`]. **Requires the identical `(cx, cy, formula, p)`** the
/// prefix was built with — then the result is byte-identical to a fresh `reference_orbit` to
/// `max_iter`. If the cached orbit already escaped (a complete reference) or is already long enough,
/// it is returned unchanged. An orbit built with masses continues with the tail's masses (and the
/// momentum's velocity, which the tail carries); it records no V samples (design/masses.md §17: the
/// app builds a reference with masses afresh, never by extension).
pub fn extend_reference_orbit(
    prefix: &[[f32; 4]],
    tail: &OrbitTail,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
) -> (Vec<[f32; 4]>, u32, OrbitTail) {
    let n = prefix.len().saturating_sub(1) as u32; // last cached sample is Z_n
    // A periodic orbit is the whole orbit. A caller whose view the period is NOT valid for
    // clears `tail.period` first, and then this continues the true orbit like any other.
    if tail.escaped || tail.period.is_some() || prefix.is_empty() || n >= max_iter {
        return (prefix.to_vec(), prefix.len() as u32, tail.clone());
    }
    let mut out = Vec::with_capacity(max_iter as usize + 1);
    out.extend_from_slice(prefix);
    // ⚠`tail.backend`, NOT the current selection. This function promises a result byte-identical
    // to a fresh build, and the only way to keep that across a mid-session backend switch is to
    // finish the orbit in the arithmetic that started it.
    let extended = dispatch_orbit(
        tail.backend,
        &mut out,
        tail.zx.clone(),
        tail.zy.clone(),
        tail.zpx.clone(),
        tail.zpy.clone(),
        cx,
        cy,
        formula,
        n,
        max_iter,
        p,
        None,
        tail.sched,
        None,
        tail.masses.as_ref(),
        None,
        None,
    );
    let Some(new_tail) = extended else {
        // The prefix was built by a backend this binary does not have. Finishing it in a different
        // arithmetic would break the byte-identity contract silently, so decline instead: the
        // caller sees a short orbit, which is an outcome it already handles (escaped / long
        // enough), and can rebuild from scratch.
        return (prefix.to_vec(), prefix.len() as u32, tail.clone());
    };
    let len = out.len() as u32;
    (out, len, new_tail)
}

/// Series-approximation skip: how many initial perturbation iterations can be replaced by a
/// polynomial, plus the order-3 coefficients at that point (as floatexp components for the
/// GPU). `δz_n ≈ A_n·δc + B_n·δc² + C_n·δc³`; the GPU seeds δz from this and starts iterating
/// at `skip`. `skip == 0` ⇒ not worth it / not applicable.
#[derive(Clone, Copy)]
pub struct SeriesSkip {
    pub skip: u32,
    /// Each coefficient as a complex df32 mantissa `[re_hi, re_lo, im_hi, im_lo]` × `2^exp`.
    pub a: [f32; 4],
    pub a_exp: i32,
    pub b: [f32; 4],
    pub b_exp: i32,
    pub c: [f32; 4],
    pub c_exp: i32,
}

impl SeriesSkip {
    pub const NONE: SeriesSkip = SeriesSkip {
        skip: 0,
        a: [0.0; 4],
        a_exp: 0,
        b: [0.0; 4],
        b_exp: 0,
        c: [0.0; 4],
        c_exp: 0,
    };
}

/// A complex bignum coefficient → shared-exponent floatexp `([re_hi,re_lo,im_hi,im_lo], exp)`.
fn coeff_to_fe(re: &BigFloat, im: &BigFloat) -> ([f32; 4], i32) {
    let e = match (re.exponent(), im.exponent()) {
        (None, None) => return ([0.0; 4], 0),
        (a, b) => a.unwrap_or(i32::MIN).max(b.unwrap_or(i32::MIN)),
    };
    let scaled = |v: &BigFloat| -> (f32, f32) {
        match v.exponent() {
            Some(ev) => {
                let mut s = v.clone();
                s.set_exponent(ev - e); // multiply by 2^-e → mantissa in [-2, 2)
                split_df64(to_f64(&s))
            }
            None => (0.0, 0.0),
        }
    };
    let (rh, rl) = scaled(re);
    let (ih, il) = scaled(im);
    ([rh, rl, ih, il], e)
}

/// `log2` of a complex bignum's magnitude (≈ max component exponent; `−∞` for zero).
fn log2_cmag(re: &BigFloat, im: &BigFloat) -> f64 {
    match (re.exponent(), im.exponent()) {
        (None, None) => f64::NEG_INFINITY,
        (a, b) => a.unwrap_or(i32::MIN).max(b.unwrap_or(i32::MIN)) as f64,
    }
}

/// Cubic term ≤ 2⁻¹⁶ of linear ⇒ ample accuracy. Shared by the astro walk and the MPFR twin
/// (`backend_rug::try_series_skip_walk`) so the validity rule can never drift between them.
pub(crate) const SA_EPS_LOG2: f64 = -16.0;
/// Below this skip the bookkeeping isn't worth it (shared likewise).
pub(crate) const SA_MIN_SKIP: u32 = 8;

/// The terms the order-3 series drops, for `z^d + c` with `d ≥ 4`: whether each of
/// `C(d,k)·Z^(d−k)·(A·δc)^k`, `k = 4..d` (the step's `δ^k` terms, δ ≈ A·δc), stays under
/// `2^SA_EPS_LOG2` of the linear term `A'·δc`, the margin divided among the `d − 3` of them. `lz`
/// = log2|Z| and `la_prev` = log2|A| of the step's inputs, `la` = log2|A'| of its output.
///
/// ⭐The cubic test alone (`lc + 2·log2|δc| < la + ε`) never sees these. Where the reference passes
/// through zero, as it does every period at a minibrot's nucleus, `Z = 0` resets the recurrences
/// to `A' = 1, B' = C' = 0` for `d ≥ 4` (every term feeding B and C carries a factor of Z), so the
/// cubic test passes again, while the true step there is `δ^d + δc`, of order d. For `d = 2` and
/// 3 the same pass puts `A²` into B or `A³` into C and the cubic test stops the walk. Multibrot 4
/// at a period-914 nucleus (1.1e21×, 200,000 iterations) skipped 199,999 steps and every pixel
/// read as interior; Multibrot 6 the same from 2^76.6× at a period-1242 one (found 2026-11-16).
/// Away from such a pass the cubic test binds first (it holds |A·δc| near 2^-8, where these
/// terms are far smaller), so the skips there are as before. `d < 4`: always true.
pub(crate) fn sa_tail_valid(deg: u32, lz: f64, la_prev: f64, la: f64, log2_max_dc: f64) -> bool {
    if deg < 4 {
        return true;
    }
    let bound = la + log2_max_dc + SA_EPS_LOG2 - f64::from(deg - 3).log2();
    let mut binom = 1.0f64; // C(d, k), built up to k = 4 and on
    (1..=deg).all(|k| {
        binom = binom * f64::from(deg - k + 1) / f64::from(k);
        if k < 4 {
            return true;
        }
        // Z^0 = 1 for k = d: no `0·log2|Z|` term (−∞ when Z = 0, which would make it NaN).
        let z = if deg > k { f64::from(deg - k) * lz } else { 0.0 };
        // NaN compares false, so an unreadable step counts as invalid.
        binom.log2() + z + f64::from(k) * (la_prev + log2_max_dc) < bound
    })
}

/// The largest |Z_n|² a series seed may start from, for `z^d + c`: 2^(120/d). The walk stops at
/// the REFERENCE's escape (|Z|² > 1e12, or 1e9), far outside a pixel's 256, so a skip can land
/// where every pixel has already escaped; the GPU tests a seeded pixel only after its next step,
/// where |z|² ≈ |Z_n|^(2d) must stay inside f32 (2^128; 2^8 spared for δz and c). For z² and z³
/// that late test is harmless — the smooth count is the same a step on, and (1e6)^(2d) ≤ 1e36 —
/// and the bound never binds below the reference's own stop (2^60, 2^40 ≈ 1.1e12). From z⁴ the
/// step overflows: |z|² = ∞, the smooth value −∞, and the pixel reads as interior — Multibrot 5
/// at 1e40× (a skip of 4,466 on a reference of 4,468) rendered every pixel so (found 2026-10-01,
/// design/power-families.md phase 2). A seed past the bound is treated as an invalid step.
pub(crate) fn sa_seed_max2(d: u32) -> f64 {
    2f64.powf(120.0 / f64::from(d))
}
/// Width (bits) the walk carries the series COEFFICIENTS at; the reference `Z` stays at the
/// working precision `p` (shared likewise). `Z` needs `p`: it IS the orbit, and an error in it is
/// a different `c`. The coefficients do not. They leave the walk only through `coeff_to_fe` (the
/// top 53 bits of each) and `log2_cmag` (the exponent), and each recurrence is linear in the
/// previous coefficient with `Z` as an input, so a walk carried at 128 bits drifts ~n·2⁻¹²⁸
/// relative from one carried at `p` — 2⁻¹¹¹ at n = 2¹⁷, far below that 53-bit read. The
/// `Z·coefficient` products take a copy of `Z` truncated to these bits once per step (beta.144;
/// until then `Z` at full width, which astro-float and MPFR both multiply exactly before
/// truncating the result — worth ~0.1 s of the 2.1 s walk at 4.6e1105). Before this the
/// coefficients ran at `p`: 9.5 s of a 15.8 s 4K export at 4.6e1105× (p = 3738, 119,153 steps),
/// ~7× the orbit build itself. `sa_coefficient_width_is_output_neutral` holds the emitted skip
/// byte-equal to a full-width walk.
pub(crate) const SA_COEFF_BITS: usize = 128;

/// [`series_skip`] with an explicit backend — the cross-backend identity suite drives both
/// arms directly (no global selection flips; the same pattern as `reference_orbit_t_in`).
/// The MPFR twin covers Mandelbrot (`d = 2`, the only family with deep-zoom SA traffic);
/// any other family under `Rug` falls through to the astro walk, which is correct
/// arithmetic for every family — the fallback costs speed, never bits, because the twin is
/// held byte-equal to the astro walk by `the_sa_walk_is_backend_identical`.
#[allow(clippy::too_many_arguments)]
pub fn series_skip_in(
    backend: crate::BackendChoice,
    cx: &BigFloat,
    cy: &BigFloat,
    log2_max_dc: f64,
    max_iter: u32,
    orbit_len: u32,
    formula: u32,
    p: usize,
) -> SeriesSkip {
    series_skip_in_cancellable(backend, cx, cy, log2_max_dc, max_iter, orbit_len, formula, p, None)
}

/// [`series_skip_in`] that stops at the next step once `cancel` is set, returning
/// [`SeriesSkip::NONE`] — for a walk started speculatively beside the orbit build, which the app
/// cancels when the build shows the skip will not be used. A canceled result means nothing; the
/// caller discards it.
#[allow(clippy::too_many_arguments)]
pub fn series_skip_in_cancellable(
    backend: crate::BackendChoice,
    cx: &BigFloat,
    cy: &BigFloat,
    log2_max_dc: f64,
    max_iter: u32,
    orbit_len: u32,
    formula: u32,
    p: usize,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> SeriesSkip {
    if !log2_max_dc.is_finite() {
        return SeriesSkip::NONE;
    }
    if SA_TRACES_ON.load(std::sync::atomic::Ordering::Relaxed) {
        return SA_TRACES.series_skip(backend, cx, cy, log2_max_dc, max_iter, orbit_len, formula, p, cancel);
    }
    series_skip_walk(backend, cx, cy, log2_max_dc, max_iter, orbit_len, formula, p, cancel, None)
}

/// The walk itself, in `backend`, optionally RECORDING every step into `rec` (see [`SaStep`]).
#[allow(clippy::too_many_arguments)]
pub(crate) fn series_skip_walk(
    backend: crate::BackendChoice,
    cx: &BigFloat,
    cy: &BigFloat,
    log2_max_dc: f64,
    max_iter: u32,
    orbit_len: u32,
    formula: u32,
    p: usize,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    #[cfg_attr(not(feature = "rug"), allow(unused_mut))] mut rec: Option<&mut Vec<SaStep>>,
) -> SeriesSkip {
    match backend {
        crate::BackendChoice::Astro => {}
        #[cfg(feature = "rug")]
        crate::BackendChoice::Rug => {
            let limit = max_iter.min(orbit_len.saturating_sub(2)).min(sa_step_budget(p));
            if let Some(best) = crate::backend_rug::try_series_skip_walk(
                cx, cy, log2_max_dc, limit, formula, p, cancel, rec.as_deref_mut(),
            ) {
                crate::backend::note_observed::<rug::Float>();
                return series_best_to_skip(best);
            }
        }
    }
    series_skip_astro_piped(
        cx, cy, log2_max_dc, max_iter, orbit_len, formula, p, p.min(SA_COEFF_BITS), cancel, None, rec,
    )
}

// ---- The series walk, once per reference: SA traces ------------------------------------------------
//
// A tour renders frame after frame against ONE reference, and every frame walked the series again:
// at 1.8e5001x, ~9 s of CPU a 4K frame while the GPU idled. Nothing in the walk depends on the
// frame but WHERE it stops. The coefficients A, B, C at step n are a function of the reference
// point, the formula, the working precision and the coefficient width alone; the frame's view
// size enters only the per-step validity test (`lc + 2·log2|δc| < la + eps`), and `max_iter` /
// the orbit length / the cost budget only the step limit. So one walk that never stops for
// validity (a view size of 2^-1e300: every finite step valid), recording every step's `la`,
// `lc`, flags and coefficients, answers every later frame by REPLAYING the loop's own stop rules
// over the record — the same decisions on the same values, so the same skip and coefficients,
// byte for byte (`the_sa_trace_replays_the_walk`).
//
// The key holds the precision in 64-bit WORDS: both arithmetics round a working precision up to
// whole words (MPFR through `ctx_for`, astro-float internally), so every `p` in one word walks the
// same — a deep dive's precision moves one bit per octave, and a word serves ~64 of them
// (`sa_walks_agree_within_a_precision_word`).

/// One step of a recorded series walk: what the stop rules read, and the coefficients a stop
/// there emits.
#[derive(Clone, Copy)]
pub struct SaStep {
    la: f64,
    lc: f64,
    /// log2|Z| and log2|A| of the step's inputs, for [`sa_tail_valid`].
    lz: f64,
    la_prev: f64,
    seedable: bool,
    escaped: bool,
    skip: SeriesSkip,
}

/// The recording walk's view size: every step with finite coefficients is valid.
const SA_TRACE_LOG2_DC: f64 = -1.0e300;

/// The six coefficients at step `n` → the [`SeriesSkip`] a walk stopping there emits.
pub(crate) fn skip_from_coeffs(n: u32, k: [&BigFloat; 6]) -> SeriesSkip {
    let (a, a_exp) = coeff_to_fe(k[0], k[1]);
    let (b, b_exp) = coeff_to_fe(k[2], k[3]);
    let (c, c_exp) = coeff_to_fe(k[4], k[5]);
    SeriesSkip { skip: n, a, a_exp, b, b_exp, c, c_exp }
}

impl SaStep {
    pub(crate) fn new(la: f64, lc: f64, lz: f64, la_prev: f64, seedable: bool, escaped: bool, skip: SeriesSkip) -> SaStep {
        SaStep { la, lc, lz, la_prev, seedable, escaped, skip }
    }

    /// The walk's validity test for this step under view size `log2_max_dc`, for `z^deg + c`.
    fn valid(&self, log2_max_dc: f64, deg: u32) -> bool {
        self.lc + 2.0 * log2_max_dc < self.la + SA_EPS_LOG2
            && sa_tail_valid(deg, self.lz, self.la_prev, self.la, log2_max_dc)
    }

    /// Whether the walk stops at this step under view size `log2_max_dc` (`n` = its index).
    fn stops(&self, n: u32, log2_max_dc: f64, deg: u32) -> bool {
        if !self.la.is_finite() {
            return false; // `continue`: no test, no escape check
        }
        (n >= SA_MIN_SKIP && !(self.valid(log2_max_dc, deg) && self.seedable)) || self.escaped
    }
}

/// The walk's stop rules over a record: the loop of `series_skip_astro_piped`, step for step.
pub(crate) fn sa_replay(steps: &[SaStep], log2_max_dc: f64, limit: u32, deg: u32) -> SeriesSkip {
    let mut best: Option<usize> = None;
    for (i, st) in steps.iter().take(limit as usize).enumerate() {
        let n = i as u32 + 1;
        if !st.la.is_finite() {
            continue;
        }
        let valid = st.valid(log2_max_dc, deg);
        if n >= SA_MIN_SKIP {
            if valid && st.seedable {
                best = Some(i);
            } else {
                break;
            }
        }
        if st.escaped {
            break;
        }
    }
    best.map_or(SeriesSkip::NONE, |i| steps[i].skip)
}

/// One recorded walk and what it can answer.
pub(crate) struct SaTrace {
    cx: BigFloat,
    cy: BigFloat,
    formula: u32,
    words: usize,
    pc: usize,
    steps: Vec<SaStep>,
    /// The walk ended by its own stop rules (not at its step limit): it answers any limit.
    ended: bool,
}

impl SaTrace {
    fn is_for(&self, cx: &BigFloat, cy: &BigFloat, formula: u32, p: usize) -> bool {
        let eq = |a: &BigFloat, b: &BigFloat| a.cmp(b).is_some_and(|o| o == 0);
        self.formula == formula
            && self.words == p.div_ceil(64)
            && self.pc == p.min(SA_COEFF_BITS)
            && eq(&self.cx, cx)
            && eq(&self.cy, cy)
    }

    fn covers(&self, limit: u32) -> bool {
        self.ended || limit as usize <= self.steps.len()
    }
}

/// Recorded walks, the latest few (a tour holds one reference for hundreds of frames).
pub(crate) struct SaTraces {
    pub(crate) traces: std::sync::Mutex<Vec<SaTrace>>,
    /// The longest walk this cache records (steps); a longer one is walked plainly
    /// ([`set_sa_trace_cache_limited`] sets the session's).
    pub(crate) max_steps: std::sync::atomic::AtomicU32,
}

const SA_TRACES_KEPT: usize = 2;

impl SaTraces {
    pub(crate) const fn new() -> SaTraces {
        SaTraces { traces: std::sync::Mutex::new(Vec::new()), max_steps: std::sync::atomic::AtomicU32::new(u32::MAX) }
    }

    /// [`series_skip_in`], from a recorded walk when one covers it, else recording one.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn series_skip(
        &self,
        backend: crate::BackendChoice,
        cx: &BigFloat,
        cy: &BigFloat,
        log2_max_dc: f64,
        max_iter: u32,
        orbit_len: u32,
        formula: u32,
        p: usize,
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> SeriesSkip {
        let limit = max_iter.min(orbit_len.saturating_sub(2)).min(sa_step_budget(p));
        let deg = formula_power(formula).unwrap_or(2); // as the walk reads it
        {
            let traces = self.traces.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(t) = traces.iter().find(|t| t.is_for(cx, cy, formula, p) && t.covers(limit)) {
                return sa_replay(&t.steps, log2_max_dc, limit, deg);
            }
        }
        // A record longer than the session allows (`set_sa_trace_cache_limited`) is not made: the
        // frame walks as it would with the cache off.
        let record_len = sa_record_len(orbit_len, p);
        if record_len > self.max_steps.load(std::sync::atomic::Ordering::Relaxed) {
            return series_skip_walk(backend, cx, cy, log2_max_dc, max_iter, orbit_len, formula, p, cancel, None);
        }
        // Record to the limit the orbit and the budget allow, not the frame's `max_iter`: the
        // steps do not depend on the limit, so a longer record serves the deeper frames too — and at
        // the least precision of `p`'s word ([`sa_record_precision`]): the same steps, as far as any
        // frame of this key may ask. A speculative walk (`cancel`, beside the pick) records too;
        // canceled, its record is partial and goes, and the answer is NONE, as the plain walk's is.
        let mut steps = Vec::new();
        let pw = sa_record_precision(p);
        series_skip_walk(backend, cx, cy, SA_TRACE_LOG2_DC, u32::MAX, orbit_len, formula, pw, cancel, Some(&mut steps));
        if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
            return SeriesSkip::NONE;
        }
        let walked = record_len as usize;
        let ended = steps.len() < walked
            || steps.last().is_some_and(|st| st.stops(steps.len() as u32, SA_TRACE_LOG2_DC, deg));
        let trace = SaTrace {
            cx: cx.clone(),
            cy: cy.clone(),
            formula,
            words: p.div_ceil(64),
            pc: p.min(SA_COEFF_BITS),
            steps,
            ended,
        };
        let out = sa_replay(&trace.steps, log2_max_dc, limit, deg);
        let mut traces = self.traces.lock().unwrap_or_else(|e| e.into_inner());
        traces.retain(|t| !t.is_for(cx, cy, formula, p));
        traces.push(trace);
        if traces.len() > SA_TRACES_KEPT {
            traces.remove(0);
        }
        out
    }
}

static SA_TRACES: SaTraces = SaTraces::new();
static SA_TRACES_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Record each reference's series walk once and answer later frames from it (a tour: many frames,
/// one reference). Off by default: a single render walks once anyway, and the record walks the
/// whole budget where the frame's own walk may stop early.
pub fn set_sa_trace_cache(on: bool) {
    SA_TRACES.max_steps.store(u32::MAX, std::sync::atomic::Ordering::Relaxed);
    SA_TRACES_ON.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// [`set_sa_trace_cache`] for a live session: record a walk only when it is at most `max_steps`
/// long (0 = the cache off). A live dive rebuilds one reference point's orbit and BLA every fraction
/// of an octave, and where the orbit escapes early the series walk is forced on for it (the app's
/// `sa_short_escaper`): measured at 2^250 on a 4× dive, 151–163 ms of each ~180 ms build, the same
/// walk every time. A record is ~90 bytes a step and walks to the orbit's end, so a long orbit (a
/// deep hold's millions of samples) is walked plainly instead of recorded.
pub fn set_sa_trace_cache_limited(max_steps: u32) {
    SA_TRACES.max_steps.store(max_steps, std::sync::atomic::Ordering::Relaxed);
    SA_TRACES_ON.store(max_steps > 0, std::sync::atomic::Ordering::Relaxed);
}

/// Whether a skip walked with `orbit_len` = an UPPER BOUND on the reference length is also the
/// skip [`series_skip`] returns for the actual length `len`, all else equal. Both walks take the
/// same steps up to the smaller limit and keep the last valid index before the first invalid one,
/// so a skip within the tighter limit (`len − 2`) is where the tighter walk stops too, with the
/// same coefficients; a skip past it has to be walked again. This lets the app start the walk
/// before the orbit build has told it `len` (`the_sa_bound_rule_is_exact`).
pub fn series_skip_holds_for(s: &SeriesSkip, len: u32) -> bool {
    s.skip <= len.saturating_sub(2)
}

/// How far a series may skip for a frame that accumulates the orbit's shape (coloring plan F3), for
/// pixels up to 2^`log2_max_dc` from the reference of `z^d + c`: the shader folds the skipped
/// prefix's shape terms from the reference's own points (z ≈ Z, as a BLA skip folds), which holds
/// while every pixel stays as close to the reference as a BLA step asks of it — its level-0 radius,
/// |δz| ≤ eps·2|Z|/(d−1) (`bla_level0_node`), with |δz_n| ≤ |A_n|·|δc| for A_n = ∂z_n/∂c
/// (A_{n+1} = d·Z_n^(d−1)·A_n + 1). The largest skip whose folded points z_1..z_skip all hold, or the
/// whole orbit.
///
/// The series' own validity is another matter: it bounds the truncation of δz's polynomial in δc,
/// and holds far past where δz stops being small against Z. At the star e98 target at 1e40x a
/// short-escaping reference's series of 642 had pixels 3.2e-3 of |Z| from it in the prefix (the
/// radius: 2e-6), and put spike 4% and area 18% of the frame's spread off at the median against each
/// pixel's own orbit; BLA alone, which keeps to the radius step by step, 0.00%.
pub fn shape_series_cap(orbit: &[[f32; 4]], log2_max_dc: f64, eps: f64, d: u32) -> u32 {
    match shape_fold_first_miss(orbit, log2_max_dc, eps, d, orbit.len()) {
        Some(n) => (n - 1) as u32,
        None => orbit.len() as u32,
    }
}

/// Whether a series skipping `skip` iterations keeps to [`shape_series_cap`], reading no further
/// into the orbit than it must.
pub fn shape_series_holds(
    orbit: &[[f32; 4]],
    skip: u32,
    log2_max_dc: f64,
    eps: f64,
    d: u32,
) -> bool {
    skip == 0 || shape_fold_first_miss(orbit, log2_max_dc, eps, d, skip as usize + 1).is_none()
}

/// The first of `orbit`'s first `upto` points (past z_0) a pixel 2^`log2_max_dc` away may stray past
/// the level-0 radius at ([`shape_series_cap`]). A_n is carried whole, `m·2^e` with |m| in [1, 2)
/// (|A_n| passes f64 past ~1e300x, and d·Z^(d−1) a deep dip's): its magnitude alone, bounding each
/// step by d·|Z|^(d−1)·|A| + 1, missed the early steps' cancellation and capped 4x short.
fn shape_fold_first_miss(
    orbit: &[[f32; 4]],
    log2_max_dc: f64,
    eps: f64,
    d: u32,
    upto: usize,
) -> Option<usize> {
    let d = d.max(2);
    let log2_radius = (2.0 * eps / f64::from(d - 1)).log2();
    let (log2_d, power) = (f64::from(d).log2(), f64::from(d - 1));
    // A_0 = 0.
    let (mut ar, mut ai, mut ae) = (0.0f64, 0.0f64, 0i64);
    for (n, s) in orbit.iter().enumerate().take(upto) {
        let (x, y) = sample_xy(s);
        let lz = x.hypot(y).log2();
        let la = ar.hypot(ai).log2() + ae as f64;
        // A NaN (a point the f64 sample cannot hold) holds nothing: a miss.
        let inside = la + log2_max_dc <= log2_radius + lz;
        if n > 0 && !inside {
            return Some(n);
        }
        // A_{n+1} = d·Z_n^(d−1)·A_n + 1, the product in polar form (|d·Z^(d−1)| = 2^lw).
        let lw = log2_d + power * lz;
        if !lw.is_finite() || ar == 0.0 && ai == 0.0 {
            (ar, ai, ae) = (1.0, 0.0, 0);
            continue;
        }
        let turn = power * y.atan2(x);
        let whole = lw.floor();
        let f = (lw - whole).exp2();
        let (c, s) = (f * turn.cos(), f * turn.sin());
        let (mut nr, ni) = (c * ar - s * ai, c * ai + s * ar);
        let ne = ae + whole as i64;
        // The 1, at A's scale: nothing past 2^1074, and A itself nothing against it below 2^-1000.
        if ne < -1000 {
            (ar, ai, ae) = (1.0, 0.0, 0);
            continue;
        }
        if ne < 1100 {
            nr += (-(ne as f64)).exp2();
        }
        let k = nr.hypot(ni).log2().floor();
        if k.is_finite() {
            let to = (-k).exp2();
            (ar, ai, ae) = (nr * to, ni * to, ne + k as i64);
        } else {
            (ar, ai, ae) = (1.0, 0.0, 0);
        }
    }
    None
}

/// The walk's `best` → the emitted [`SeriesSkip`]. One conversion path for both backends:
/// the MPFR twin carries its final coefficients back exactly (`to_carrier`), so `coeff_to_fe`
/// is the only place a coefficient becomes a GPU value.
fn series_best_to_skip(best: Option<(u32, [BigFloat; 6])>) -> SeriesSkip {
    match best {
        None => SeriesSkip::NONE,
        Some((skip, k)) => skip_from_coeffs(skip, [&k[0], &k[1], &k[2], &k[3], &k[4], &k[5]]),
    }
}

/// Compute the [`SeriesSkip`] for a reference at `c = (cx, cy)` of the polynomial family
/// `formula` (Mandelbrot `z²+c` = 0, Multibrot `z³/z⁴/z⁵+c` = 1/2/3, `z⁶/z⁷/z⁸+c` = 10/11/12).
/// Iterates the reference
/// together with the order-3 series coefficients in arbitrary precision, and skips while the
/// cubic term stays below `2^EPS_LOG2` of the linear term at the worst-case corner `|δc|`
/// (given as `log2_max_dc`) — which guarantees validity, and that no pixel escapes, before
/// `skip`. `orbit_len` bounds the skip below the reference length. Only the holomorphic
/// polynomial families have this expansion; callers must not pass others.
pub fn series_skip(
    cx: &BigFloat,
    cy: &BigFloat,
    log2_max_dc: f64,
    max_iter: u32,
    orbit_len: u32,
    formula: u32,
    p: usize,
) -> SeriesSkip {
    series_skip_in(crate::backend::selected(), cx, cy, log2_max_dc, max_iter, orbit_len, formula, p)
}

/// The astro-float coefficient walk — the historical `series_skip` body (every blessed render's
/// skip came from these operations; the corpus pins it), with the coefficients carried at
/// `pc` bits instead of `p` ([`SA_COEFF_BITS`]; `pc = p` is the historical walk exactly). The
/// MPFR twin mirrors this loop op-for-op; change one only with the other, and with
/// `the_sa_walk_is_backend_identical` green. `cancel`: see [`series_skip_in_cancellable`].
/// `pipe` FORCES the pipeline on or off (`None` = the production rule), so a test can hold the
/// two orders to the same bytes; production reaches the walk through `series_skip_walk`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn series_skip_astro_piped(
    cx: &BigFloat,
    cy: &BigFloat,
    log2_max_dc: f64,
    max_iter: u32,
    orbit_len: u32,
    formula: u32,
    p: usize,
    pc: usize,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    pipe: Option<bool>,
    mut rec: Option<&mut Vec<SaStep>>,
) -> SeriesSkip {
    if !log2_max_dc.is_finite() {
        return SeriesSkip::NONE;
    }
    // Cost-bounded: see SA_COST_BUDGET. At blessed depths the budget exceeds the natural walk and
    // this line is a no-op; at extreme depth it is the difference between a 258 s and a ~30 s
    // build for the same frame.
    let limit = max_iter.min(orbit_len.saturating_sub(2)).min(sa_step_budget(p));
    // Degree d of z^d + c, and the binomial weights that appear in the order-3 recurrence.
    // (`formula_power`, 2 for an id outside the `z^d + c` families, as before.)
    let deg: u32 = formula_power(formula).unwrap_or(2);
    let one = bf(1.0, pc);
    // Recurrence factors — all small exact integers, applied via `mul_u32_bf` (shift-and-add).
    let d_u = deg;
    let c2_u = deg * (deg - 1) / 2; // C(d,2)
    let two_c2_u = deg * (deg - 1); // 2·C(d,2)
    let c3_u = deg * (deg - 1) * (deg - 2) / 6; // C(d,3) (0 for d=2)
    // The walk is TWO CHAINS: the reference Z at `p` (the dear one at depth) and the coefficient
    // recurrence at `pc`, which reads nothing of Z but a `pc`-bit copy of each iterate. One step
    // of the Z chain yields that copy of Z_{n-1}, then advances to Z_n and says whether Z_n
    // escaped. The coefficients also take Z at `pc`, a copy truncated once per step, so every
    // Z·coefficient product is pc×pc (beta.144); `pc = p` keeps the historical walk exactly.
    let narrow = pc < p;
    let cut = |v: &BigFloat| {
        let mut t = v.clone();
        if narrow {
            t.set_precision(pc, RM).expect("pc is a valid precision");
        }
        t
    };
    // Z_n's |Z|² past which no seed may start (`sa_seed_max2`).
    let seed_max2 = sa_seed_max2(deg);
    let z_step = |zx: &mut BigFloat, zy: &mut BigFloat| -> (BigFloat, BigFloat, bool, bool) {
        let (zcx, zcy) = (cut(zx), cut(zy));
        let (nzx, nzy) = step_bf(zx, zy, cx, cy, formula, p);
        *zx = nzx;
        *zy = nzy;
        let m2 = to_f64(zx) * to_f64(zx) + to_f64(zy) * to_f64(zy);
        (zcx, zcy, m2 > ref_escape2(formula), m2 <= seed_max2)
    };
    // The coefficient chain, fed one Z-chain step per iteration. `Err` = canceled. `rec` gets
    // every step it computes (an `SaStep`), before the stop rules read it.
    type Walked = Result<Option<(u32, [BigFloat; 6])>, ()>;
    let mut walk = |next: &mut dyn FnMut() -> Option<(BigFloat, BigFloat, bool, bool)>| -> Walked {
        let (mut ax, mut ay) = (bf(0.0, pc), bf(0.0, pc));
        let (mut bx, mut by) = (bf(0.0, pc), bf(0.0, pc));
        let (mut cxx, mut cyy) = (bf(0.0, pc), bf(0.0, pc));
        let mut best: Option<(u32, [BigFloat; 6])> = None;
        for n in 1..=limit {
            if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
                return Err(());
            }
            // (The pipelined Z chain ends at the escape; the walk below breaks there first — a
            // `continue` past it needs a non-finite A, and a non-finite A stays so, `best` frozen.)
            let Some((zcx, zcy, z_escaped, z_seedable)) = next() else { break };
            let (zcx, zcy) = (&zcx, &zcy);
            // The step's inputs, for the dropped-term test (`sa_tail_valid`).
            let (lz, la_prev) = (log2_cmag(zcx, zcy), log2_cmag(&ax, &ay));
            // Advance the order-3 coefficients for z^d + c, using Z_{n-1} (current z):
            //   A' = d·Z^{d-1}·A + 1
            //   B' = d·Z^{d-1}·B + C(d,2)·Z^{d-2}·A²
            //   C' = d·Z^{d-1}·C + 2·C(d,2)·Z^{d-2}·A·B + C(d,3)·Z^{d-3}·A³
            // Everything here is coefficient arithmetic, carried at `pc`.
            let (p1x, p1y) = cpow_bf(zcx, zcy, deg - 1, pc); // Z^{d-1} (Z itself for d = 2)
            let (a2x, a2y) = cmul_bf(&ax, &ay, &ax, &ay, pc); // A²
            let (abx, aby) = cmul_bf(&ax, &ay, &bx, &by, pc); // A·B
            // Z^{d-2} is the identity (= 1) for d = 2 → `None` skips that whole complex multiply.
            let p2 = (deg >= 3).then(|| cpow_bf(zcx, zcy, deg - 2, pc));
            let zp2 = |wx: &BigFloat, wy: &BigFloat| match &p2 {
                Some((p2x, p2y)) => cmul_bf(p2x, p2y, wx, wy, pc),
                None => (wx.clone(), wy.clone()),
            };
            // A' = d·Z^{d-1}·A + 1
            let (t, u) = cmul_bf(&p1x, &p1y, &ax, &ay, pc);
            let na_x = mul_u32_bf(&t, d_u, pc).add(&one, pc, RM);
            let na_y = mul_u32_bf(&u, d_u, pc);
            // B' = d·Z^{d-1}·B + C(d,2)·Z^{d-2}·A²
            let (t, u) = cmul_bf(&p1x, &p1y, &bx, &by, pc);
            let (v, w) = zp2(&a2x, &a2y);
            let nb_x = mul_u32_bf(&t, d_u, pc).add(&mul_u32_bf(&v, c2_u, pc), pc, RM);
            let nb_y = mul_u32_bf(&u, d_u, pc).add(&mul_u32_bf(&w, c2_u, pc), pc, RM);
            // C' = d·Z^{d-1}·C + 2·C(d,2)·Z^{d-2}·A·B + C(d,3)·Z^{d-3}·A³
            let (t, u) = cmul_bf(&p1x, &p1y, &cxx, &cyy, pc);
            let (v, w) = zp2(&abx, &aby);
            let mut nc_x = mul_u32_bf(&t, d_u, pc).add(&mul_u32_bf(&v, two_c2_u, pc), pc, RM);
            let mut nc_y = mul_u32_bf(&u, d_u, pc).add(&mul_u32_bf(&w, two_c2_u, pc), pc, RM);
            if deg >= 3 {
                let (a3x, a3y) = cmul_bf(&a2x, &a2y, &ax, &ay, pc); // A³
                // Z^{d-3} is the identity for d = 3.
                let (x3, y3) = if deg >= 4 {
                    let (p3x, p3y) = cpow_bf(zcx, zcy, deg - 3, pc);
                    cmul_bf(&p3x, &p3y, &a3x, &a3y, pc)
                } else {
                    (a3x, a3y)
                };
                nc_x = nc_x.add(&mul_u32_bf(&x3, c3_u, pc), pc, RM);
                nc_y = nc_y.add(&mul_u32_bf(&y3, c3_u, pc), pc, RM);
            }
            // (The reference advanced to Z_n in the Z chain, at the working precision.)
            ax = na_x;
            ay = na_y;
            bx = nb_x;
            by = nb_y;
            cxx = nc_x;
            cyy = nc_y;
            // Validity (in log space → no overflow): cubic·|δc|³ ≤ 2^EPS · linear·|δc|.
            let la = log2_cmag(&ax, &ay);
            let lc = log2_cmag(&cxx, &cyy);
            if let Some(r) = rec.as_deref_mut() {
                let k = skip_from_coeffs(n, [&ax, &ay, &bx, &by, &cxx, &cyy]);
                r.push(SaStep::new(la, lc, lz, la_prev, z_seedable, z_escaped, k));
            }
            if !la.is_finite() {
                continue;
            }
            let valid = lc + 2.0 * log2_max_dc < la + SA_EPS_LOG2 && sa_tail_valid(deg, lz, la_prev, la, log2_max_dc);
            if n >= SA_MIN_SKIP {
                if valid && z_seedable {
                    best = Some((n, [ax.clone(), ay.clone(), bx.clone(), by.clone(), cxx.clone(), cyy.clone()]));
                } else {
                    // The first invalid step ends the walk; a reference past the seed bound is past
                    // the bailout, so it escapes from there on. (The coefficients do NOT only grow:
                    // for d ≥ 4 a pass of Z through zero resets them, and the cubic test passes again
                    // where the series is wrong — `sa_tail_valid`. So never resume after a stop.)
                    break;
                }
            }
            // Stop if the reference itself escaped.
            if z_escaped {
                break;
            }
        }
        Ok(best)
    };
    let (mut zx, mut zy) = (bf(0.0, p), bf(0.0, p));
    let best = if pipe.unwrap_or(narrow && limit >= SA_PIPELINE_MIN_STEPS) {
        // PIPELINED: the Z chain runs on its own thread, at most SA_PIPELINE_DEPTH steps ahead;
        // the coefficient chain consumes its copies here. The same values meet the same
        // operations in the same order, so the result is the sequential walk's, byte for byte
        // (`the_pipelined_sa_walk_is_the_sequential_one`); the wall-clock is the dearer chain,
        // not their sum. Dropping the receiver stops the Z chain at its next send.
        let standing = crate::worker_priority::current();
        std::thread::scope(|s| {
            let (tx, rx) = std::sync::mpsc::sync_channel(SA_PIPELINE_DEPTH);
            s.spawn(move || {
                standing.adopt();
                for _ in 0..limit {
                    let step = z_step(&mut zx, &mut zy);
                    let escaped = step.2;
                    if tx.send(step).is_err() || escaped {
                        break;
                    }
                }
            });
            let best = walk(&mut || rx.recv().ok());
            drop(rx);
            best
        })
    } else {
        walk(&mut || Some(z_step(&mut zx, &mut zy)))
    };
    match best {
        Ok(best) => series_best_to_skip(best),
        Err(()) => SeriesSkip::NONE,
    }
}

/// Walks at least this long run their Z chain on a thread of its own ([`series_skip_astro_piped`] and
/// its MPFR twin); shorter ones are not worth a thread.
pub(crate) const SA_PIPELINE_MIN_STEPS: u32 = 1024;
/// How far the pipelined Z chain may run ahead of the coefficients: bounds the work thrown away
/// when the walk stops (a validity break, a cancel) to this many reference steps.
pub(crate) const SA_PIPELINE_DEPTH: usize = 256;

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
const BLA_PAR_THRESHOLD: usize = 8_192;

/// Fill `out[i] = f(i)` for every `i`, in parallel over scoped threads when `out` is large enough.
///
/// ⭐**Byte-identity is by construction.** Each slot is written by exactly ONE thread from a fixed
/// index via the same deterministic `f`; there is no reduction and no reassociation, so the result
/// is bit-for-bit what the serial `for i { out[i] = f(i) }` produces. The corpus + IterChunk/BLA
/// goldens gate that. Mirrors [`par_orbit_scores`]'s scoped-thread chunking.
fn par_fill<T: Send>(out: &mut [T], par_threshold: usize, f: impl Fn(usize) -> T + Sync) {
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
fn bla_level0_node(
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
fn build_bla_mandel_impl(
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
    let mut levels = vec![lvl0];
    // Each higher level merges disjoint adjacent pairs of the level below — `next[k]` depends only
    // on `prev[2k]` and `prev[2k+1]`, so a level is also independent per output index. Levels stay
    // sequential (each reads the one below), a barrier between them.
    while levels.last().unwrap().len() > 1 {
        let prev = levels.last().unwrap();
        let out_len = prev.len().div_ceil(2);
        let mut next = vec![placeholder; out_len];
        par_fill(&mut next, par_threshold, |k| {
            let j = 2 * k;
            if j + 1 < prev.len() {
                bla_merge(
                    prev[j],
                    prev[j + 1],
                    dc_max,
                    aux.stripe_tail_alpha,
                    aux.trap_tail,
                    aux.shape.is_some(),
                )
            } else {
                prev[j] // odd tail carries up (smaller span, still aligned)
            }
        });
        levels.push(next);
    }
    levels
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
fn bla_level0_aux(n: usize, orbit: &[[f32; 4]], aux: &AuxAggParams) -> [f64; 5] {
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
    let mut levels = vec![lvl0];
    while levels.last().unwrap().len() > 1 {
        let prev = levels.last().unwrap();
        let out_len = prev.len().div_ceil(2);
        let mut next = vec![([0.0f64; 7], 0u32); out_len];
        par_fill(&mut next, BLA_PAR_THRESHOLD, |k| {
            let j = 2 * k;
            if j + 1 < prev.len() {
                let ((x, xs), (y, ys)) = (prev[j], prev[j + 1]);
                (
                    merge_aux(
                        x,
                        y,
                        ys,
                        aux.stripe_tail_alpha,
                        aux.trap_tail,
                        aux.shape.is_some(),
                    ),
                    xs + ys,
                )
            } else {
                prev[j]
            }
        });
        levels.push(next);
    }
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
fn bla_full_z(orbit: &[[f32; 4]], m: u32, dz: &CFloatExp) -> (f64, f64) {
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

/// Iterations before escape (or `max_iter`) in **arbitrary precision** — ranks
/// candidate references at deep zoom, where `orbit_length`'s `f64` coordinates would
/// all collapse to the same value and make the ranking meaningless.
///
/// Runs in the session's selected bignum backend (`--bignum`, like the reference-orbit build
/// itself): the backends are byte-identical by contract, so the choice changes wall-clock,
/// never a score — pinned by `the_pick_scoring_walk_is_backend_identical` in the cross-backend
/// identity suite. (Historically this was hardcoded astro-float, which is why the accelerated
/// build's end-to-end win once measured 1.07×: the pick's walks diluted the orbit build's
/// 2.5–6.4×.)
#[allow(clippy::too_many_arguments)]
fn orbit_length_bf(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    julia: bool,
) -> u32 {
    orbit_length_probed(crate::backend::selected(), z0x, z0y, cx, cy, formula, max_iter, p, None, None, julia)
}

/// The center rescue's score ([`best_reference_diag_rescued`]) from a finished BUILD of the same
/// point at the same precision `p` (`reference_orbit_t` → `len` samples and `tail`; `(cx, cy)` =
/// the `c` both walks iterate with). The two walks take the same step at the same precision and
/// stop on the same `f64` escape test, and the build's `len − 1` samples past `Z₀` are exactly
/// the scoring walk's step count. A build that stopped at its cap short of `max_iter` without
/// escaping is continued from its tail, length-only: the rest of the same walk. `None` for
/// Phoenix in that case (the continuation would restart its two-term state), and for an empty
/// build; the pick then walks as before.
pub fn scoring_len_from_build(
    len: u32,
    tail: &OrbitTail,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
) -> Option<u32> {
    let steps = len.checked_sub(1)?;
    // A periodic center never escapes: it is interior to its own minibrot (the period is only
    // accepted within 2^-38 of a view of the nucleus), which is what the walk would report too.
    if tail.period.is_some() {
        return Some(max_iter);
    }
    if tail.escaped || steps >= max_iter {
        return Some(steps.min(max_iter));
    }
    if formula == formula::PHOENIX {
        return None;
    }
    Some(steps + orbit_length_bf(&tail.zx, &tail.zy, cx, cy, formula, max_iter - steps, p, false))
}

/// The CENTER's deep walk in the pick ([`best_reference_diag_from_build`]): its score — the
/// scoring walk's count, `max_iter` for a center whose orbit closes on itself — and, when phase 2
/// asks for them, its extended-range samples `R[0..=len]` for the perturbation scorer.
pub struct CentreWalk {
    pub len: u32,
    pub samples: Option<Vec<CFloatExp>>,
    /// Nuclei the center's walk passed near ([`NucleusHint`]): the build's
    /// ([`OrbitTail::hints`]), or the pick's own walk's.
    pub hints: Vec<NucleusHint>,
}

/// The center's deep walk from a finished BUILD of the center at the walk's precision `p`
/// (`p_pick + REF_RESCUE_EXTRA_BITS`): `len` samples, `tail`, and `fe` — the build's
/// extended-range recording ([`reference_orbit_periodic_until`]'s sink), if it made one.
/// Without `want_samples` this is [`scoring_len_from_build`] (a build cut short by its cap is
/// continued from its tail). With them, the build must have walked the whole of the center's walk
/// — escaped, closed on itself, or reached `max_iter` — and recorded it; anything less is `None`,
/// and the pick walks the center itself.
#[allow(clippy::too_many_arguments)]
pub fn centre_walk_from_build(
    len: u32,
    tail: &OrbitTail,
    fe: Option<Vec<CFloatExp>>,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    want_samples: bool,
) -> Option<CentreWalk> {
    if !want_samples {
        return scoring_len_from_build(len, tail, cx, cy, formula, max_iter, p)
            .map(|len| CentreWalk { len, samples: None, hints: tail.hints.clone() });
    }
    let steps = len.checked_sub(1)?;
    let whole = tail.escaped || tail.period.is_some() || steps >= max_iter;
    let samples = fe.filter(|s| whole && s.len() == len as usize)?;
    let len = if tail.period.is_some() { max_iter } else { steps.min(max_iter) };
    Some(CentreWalk { len, samples: Some(samples), hints: tail.hints.clone() })
}

/// Where the pick may take its walks of the center from ([`best_reference_diag_from_build`]).
#[derive(Clone, Copy)]
pub struct CentreSource<'a> {
    /// `walk(want_samples)`: the center's walk, from the build — or `None`, and the pick walks
    /// the center itself. May block until the build is done.
    pub walk: &'a dyn Fn(bool) -> Option<CentreWalk>,
    /// The build's cap is at least the pick's `max_iter`, so it holds the whole of phase 2's walk
    /// whatever the orbit does: phase 2 waits for it. Otherwise (the live view caps its builds
    /// short) phase 2 walks the center itself, beside phase 1 as without a build — waiting first
    /// for a build that may stop short would serialize the walk behind phase 1 — and the source
    /// answers only the rescue.
    pub whole: bool,
}

/// Whether a pick of this view would want the center's walk RECORDED (its phase 2 scores the
/// other survivors by perturbation against it): what a build of the center should record for
/// [`centre_walk_from_build`].
pub fn pick_records_centre(formula: u32, julia: bool, span: [FloatExp; 2]) -> bool {
    perturb_scoring_supported(formula, julia)
        && span[0].log2() < REF_PICK_PERTURB_SPAN_LOG2
        && span[1].log2() < REF_PICK_PERTURB_SPAN_LOG2
}

/// [`orbit_length_bf`] in an **explicitly named** backend, with an optional extended-range
/// sample sink (the recording the perturbation scorer consumes). Public for the same reason
/// [`reference_orbit_t_in`] is: a bit-identity test must run both arithmetics in ONE process to
/// be free of build and machine confounds. Not part of the app-facing API.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn orbit_length_in(
    backend: crate::BackendChoice,
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    samples: Option<&mut Vec<CFloatExp>>,
) -> u32 {
    orbit_length_probed(backend, z0x, z0y, cx, cy, formula, max_iter, p, samples, None, false)
}

/// [`orbit_length_in`] with an optional [`PeriodProbe`]: a walk that finds the orbit closing on
/// itself stops there and reports `max_iter` — a periodic point never escapes.
#[allow(clippy::too_many_arguments)]
fn orbit_length_probed(
    backend: crate::BackendChoice,
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    samples: Option<&mut Vec<CFloatExp>>,
    probe: Option<&mut PeriodProbe<'_>>,
    julia: bool,
) -> u32 {
    let sched = start_sched(p, formula, z0x, z0y, julia);
    match backend {
        crate::BackendChoice::Astro => {
            orbit_length_gen::<BigFloat>(z0x, z0y, cx, cy, formula, max_iter, p, samples, probe, sched)
        }
        #[cfg(feature = "rug")]
        crate::BackendChoice::Rug => {
            let mut samples = samples;
            let mut probe = probe;
            match crate::backend_rug::try_orbit_length_inplace(
                z0x,
                z0y,
                cx,
                cy,
                formula,
                max_iter,
                p,
                samples.as_deref_mut(),
                probe.as_deref_mut(),
                sched,
            ) {
                Some(n) => n,
                // Non-Mandelbrot: the generic loop — allocating per op, but still MPFR.
                None => {
                    orbit_length_gen::<rug::Float>(z0x, z0y, cx, cy, formula, max_iter, p, samples, probe, sched)
                }
            }
        }
    }
}

/// The center's deep scoring walk, watching for the orbit to close on itself ([`OrbitPeriod`])
/// for a view `2^log2_span` across — a minibrot-centered view then stops at one period instead of
/// walking the whole budget (the pick's walk was 365 s of a 1e10000× render). Mandelbrot from
/// `Z_0 = 0` only; otherwise the plain walk. Returns the length and whether a period was found.
#[allow(clippy::too_many_arguments)]
fn orbit_length_periodic(
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    log2_span: f64,
    samples: Option<&mut Vec<CFloatExp>>,
) -> (u32, Option<OrbitPeriod>, Vec<NucleusHint>) {
    let zero = bf(0.0, p);
    if formula != formula::MANDELBROT {
        let n = orbit_length_probed(crate::backend::selected(), &zero, &zero, cx, cy, formula, max_iter, p, samples, None, false);
        return (n, None, Vec::new());
    }
    let mut probe = PeriodProbe::new(log2_span);
    let n = orbit_length_probed(
        crate::backend::selected(),
        &zero,
        &zero,
        cx,
        cy,
        formula,
        max_iter,
        p,
        samples,
        Some(&mut probe),
        false,
    );
    (n, probe.found, probe.hints)
}

/// The one scoring-walk loop, generic over the arithmetic backend. The body is the historical
/// `BigFloat` scorer verbatim — the same step (`step_gen` / `phoenix_step_gen`), the same
/// truncating `f64` escape view (`to_f64_trunc` ≡ [`to_f64`] for `BigFloat`), the same count
/// (the escaping step is included) — so the astro instantiation is bit-identical to what every
/// blessed pick was made with, and any other backend is held to it by the identity suite.
/// `samples`, when present, records `R[0..=len]` as extended-range values (an `f64` sample
/// would flush the near-nucleus dips the perturbation scorer's rebase test needs).
#[allow(clippy::too_many_arguments)]
fn orbit_length_gen<B: RefBackend>(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
    mut samples: Option<&mut Vec<CFloatExp>>,
    mut probe: Option<&mut PeriodProbe<'_>>,
    sched: Option<SchedState>,
) -> u32 {
    let ctx = B::ctx_for(p);
    let mut sched = Schedule::new(p, formula, to_f64(cx), to_f64(cy), sched);
    let mut zx = B::from_carrier(z0x, ctx);
    let mut zy = B::from_carrier(z0y, ctx);
    let mut zpx = B::from_f64(0.0, ctx); // previous iterate (Phoenix)
    let mut zpy = B::from_f64(0.0, ctx);
    let cx = B::from_carrier(cx, ctx);
    let cy = B::from_carrier(cy, ctx);
    if let Some(s) = samples.as_deref_mut() {
        s.push(CFloatExp { re: zx.to_floatexp(), im: zy.to_floatexp() });
    }
    let mut n = 0u32;
    while n < max_iter {
        let ctx = if sched.active() { B::ctx_for(sched.bits() as usize) } else { ctx };
        let (nzx, nzy) = if formula == formula::PHOENIX {
            phoenix_step_gen(&zx, &zy, &zpx, &zpy, &cx, &cy, ctx)
        } else {
            step_gen(&zx, &zy, &cx, &cy, formula, ctx)
        };
        if formula == formula::PHOENIX {
            zpx = std::mem::replace(&mut zx, nzx);
            zpy = std::mem::replace(&mut zy, nzy);
        } else {
            zx = nzx;
            zy = nzy;
        }
        n += 1;
        count_reference_step(n);
        if let Some(s) = samples.as_deref_mut() {
            s.push(CFloatExp { re: zx.to_floatexp(), im: zy.to_floatexp() });
        }
        let (xv, yv) = (zx.to_f64_trunc(), zy.to_f64_trunc());
        if xv * xv + yv * yv > ref_escape2(formula) {
            break;
        }
        if sched.active() {
            sched.advance(CFloatExp { re: zx.to_floatexp(), im: zy.to_floatexp() }, xv, yv);
        }
        if let Some(pr) = probe.as_deref_mut() {
            if pr.step(xv, yv, || CFloatExp { re: zx.to_floatexp(), im: zy.to_floatexp() }) {
                return max_iter;
            }
        }
    }
    n
}

/// [`orbit_length_bf`] that also RECORDS the orbit as extended-range `CFloatExp` samples
/// (`R[0] = z₀`, one sample per step, `R[n]` = the iterate the escape test saw at step `n`).
/// The walk is the same dispatched loop — same step, same `f64` escape view, same count — so
/// the returned length is byte-identical to `orbit_length_bf`'s; only the recording is added.
/// Samples are extended-range on purpose: a deep-minibrot reference passes through near-nucleus
/// dips (|Z| ~ 1e-71 in corpus 11–15, arbitrarily small deeper), and an `f64` sample would flush
/// exactly the values the perturbation scorer's rebase test needs. Polynomial families only
/// (no Phoenix two-term state — the callers gate on [`formula_power`]).
fn orbit_length_bf_recorded(
    z0x: &BigFloat,
    z0y: &BigFloat,
    cx: &BigFloat,
    cy: &BigFloat,
    formula: u32,
    max_iter: u32,
    p: usize,
) -> (u32, Vec<CFloatExp>) {
    debug_assert!(formula_power(formula).is_some(), "recording walk is polynomial-family only");
    let mut samples = Vec::new();
    let n = orbit_length_in(
        crate::backend::selected(),
        z0x,
        z0y,
        cx,
        cy,
        formula,
        max_iter,
        p,
        Some(&mut samples),
    );
    (n, samples)
}

/// The highest power the δ-step scorer takes (the Multibrot powers run to 8).
const SCORE_POWER_MAX: usize = 8;

/// `C(k, j)` for the `z^k + c` δ-step, `k ≤` [`SCORE_POWER_MAX`]: small integers, exact in `f64`.
fn binom(k: usize, j: usize) -> f64 {
    (0..j).fold(1.0, |acc, i| acc * (k - i) as f64 / (i + 1) as f64)
}

/// How many steps past its FIRST REBASE a perturbation-scored candidate may keep walking
/// before its score is DISTRUSTED and the candidate falls back to a full bignum walk. In
/// steps, never wall-clock (determinism).
///
/// ⭐Why the first rebase is the trust variable (measured 2026-09-01, the scorer-vs-oracle
/// unit probes): a rebase to index 0 sets `δz ← z − Z₀ = z`, so from that moment the walk is
/// effectively plain ~53-bit-mantissa iteration of the full value, and chaotic amplification
/// of that rounding can move the escape length off the bignum walk's — the probes caught a
/// multibrot-3 `max_iter` SURVIVOR mis-scored as escaping at 0.6× its length with ~16k
/// post-rebase steps, WITHIN the reference's own span (so "overshot the reference" is not the
/// right trigger), while power-2 runs matched exactly over ~15k post-rebase steps only by the
/// grace of a gentle orbit. Before any rebase the recurrence is linear-dominated in δ and the
/// error grows polynomially, not chaotically — rebase-free scores are trusted to any length.
///
/// In the regime the redesign targets the window never binds: at 2.37e4000× all 101
/// candidates escape within ±55 iterations of each other, and δ reaches O(1) — the first
/// rebase — only near the escape itself, so the post-rebase stretch is tiny. 256 covers that
/// with ~5× margin while sitting far below every observed failure's post-rebase run length;
/// a candidate that outlives it gets the walk engine's own arithmetic instead, so a fallback
/// score is byte-identical to the old selection's by construction.
const PERTURB_POST_REBASE_TRUST: u32 = 256;

/// Escape length of ONE candidate scored by floatexp CPU perturbation against a recorded
/// reference orbit — the cheap replacement for a full bignum deep walk in phase 2 of the pick
/// (design/pick-redesign.md). At depth every candidate sits within 0.5 view-spans of the first
/// survivor, so their orbits are the reference's orbit plus a δ that floatexp carries exactly
/// where `f64` would underflow (|δc| ~ 1e-4000): a δ-step costs ~ns against ~µs–ms for a bignum
/// step at 13k bits.
///
/// Semantics matched to [`orbit_length_bf`]: the count includes the escaping step, the escape
/// test is `x²+y² > 1e12` on the `f64` view of the full value `Zₘ + δz`, and the cap is
/// `max_iter`. Rebasing is the GPU shader's policy (`fs_iterate`'s full-step path): after each
/// step, rebase to index 0 when `|Zₘ+δz| < |δz|` (Zhuoran) or when the next step would run past
/// the reference's escape. Unlike the shader's f32 squares, these magnitudes are extended-range,
/// so the near-zero flush degeneracy (`0 < 0`) cannot occur here.
///
/// Returns `Some(len)` — an escape (or the full `max_iter` survival) reached with no rebase,
/// or within [`PERTURB_POST_REBASE_TRUST`] steps of the first rebase: exactly what the walk
/// engine would report. Returns `None` as soon as the walk runs more than that past its first
/// rebase without escaping: the score would be drift-prone, and the caller must walk the
/// candidate in bignum instead.
///
/// `dc` must be the EXACT bignum difference `c_cand − c_ref` rounded once to floatexp: the
/// candidates agree in all leading bits, so `sub` at working precision is exact and the only
/// loss is the single 53-bit rounding. Deterministic: a pure sequential loop, budgeted in steps.
fn perturb_orbit_length(
    orbit: &[CFloatExp],
    dc: CFloatExp,
    power: u32,
    max_iter: u32,
    rebases: &mut u32,
) -> Option<u32> {
    let k = power as usize;
    debug_assert!((2..=SCORE_POWER_MAX).contains(&k), "δ-step covers z^2..z^8");
    let escape2 = ref_escape2_of_degree(f64::from(power));
    let last = orbit.len() - 1; // index of the reference's final (escaping or capped) sample
    debug_assert!(last >= 1, "a phase-1 survivor's orbit has at least one step");
    let one = CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO };
    let mut dz = CFloatExp::ZERO;
    let mut m: usize = 0;
    let mut n: u32 = 0;
    let mut first_rebase: Option<u32> = None;
    while n < max_iter {
        if let Some(r) = first_rebase {
            if n - r > PERTURB_POST_REBASE_TRUST {
                return None; // 53-bit regime outlived its trust — walk this one in bignum
            }
        }
        // δ-step at Zₘ: (Z+δ)^k − Z^k + δc = Σ_{j=1..k} C(k,j)·Z^{k−j}·δ^j + δc.
        let z = orbit[m];
        let mut zp = [one; SCORE_POWER_MAX]; // Z^0 .. Z^{k−1}
        for j in 1..k {
            zp[j] = zp[j - 1] * z;
        }
        let mut acc = CFloatExp::ZERO;
        let mut dpow = dz; // δ^j
        for j in 1..=k {
            acc = acc + (zp[k - j] * dpow).mul_f64(binom(k, j));
            if j < k {
                dpow = dpow * dz;
            }
        }
        dz = acc + dc;
        m += 1;
        n += 1;
        count_reference_step(n);
        let zf = orbit[m] + dz;
        let (xf, yf) = (zf.re.to_f64(), zf.im.to_f64());
        if xf * xf + yf * yf > escape2 {
            return Some(n);
        }
        let z2 = zf.re * zf.re + zf.im * zf.im;
        let d2 = dz.re * dz.re + dz.im * dz.im;
        if z2.lt(d2) || m + 1 > last {
            dz = zf - orbit[0];
            m = 0;
            *rebases += 1;
            first_rebase.get_or_insert(n);
        }
    }
    // A full `max_iter` survival that never left the trusted regime (the abort above would
    // have fired otherwise) — the walk engine's own answer for a survivor.
    Some(n)
}

/// [`perturb_orbit_length`] for every `dcs` entry against one recorded orbit, across the machine's
/// cores like [`par_orbit_scores`]: each candidate's walk is an independent sequential loop and the
/// results land in `dcs` order, so a selection over them — and a rebase total, a sum of
/// per-candidate counts — is byte-identical to a sequential scan; threading changes wall-clock only.
/// (At ~1,700 bits the sequential version measured SLOWER than the old engine's parallel bignum
/// batch — the δ-walk win must not be given back to the wall.) Returns `(score, rebases)` each.
fn par_perturb_lengths(samples: &[CFloatExp], dcs: &[CFloatExp], power: u32, max_iter: u32) -> Vec<(Option<u32>, u32)> {
    let mut per: Vec<(Option<u32>, u32)> = vec![(None, 0); dcs.len()];
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(dcs.len().max(1));
    let chunk = dcs.len().div_ceil(threads).max(1);
    let standing = crate::worker_priority::current();
    std::thread::scope(|sc| {
        for (dc_chunk, out_chunk) in dcs.chunks(chunk).zip(per.chunks_mut(chunk)) {
            sc.spawn(move || {
                standing.adopt();
                for (dc, out) in dc_chunk.iter().zip(out_chunk.iter_mut()) {
                    let mut rb = 0u32;
                    let len = perturb_orbit_length(samples, *dc, power, max_iter, &mut rb);
                    *out = (len, rb);
                }
            });
        }
    });
    per
}

/// Phase 1's scores ([`pick_pass`]): every candidate's orbit length, capped at `quick`.
struct ScanScores {
    scores: Vec<u32>,
    /// Scored by [`perturb_scan`] (else every candidate was walked in bignum).
    perturb: bool,
    /// Candidates [`perturb_scan`] walked in bignum after all (near the threshold, or untrusted).
    rewalked: u32,
}

/// How far either side of phase 1's threshold a perturbed score must land before it decides the
/// candidate on its own; anything closer is walked in bignum (see [`perturb_scan`]). Phase 2's
/// perturbed scores have measured within ±2 of the bignum walk's (design/pick-redesign.md).
const SCAN_BAND: u32 = 64;

/// PHASE 1 BY PERTURBATION (2026-10-11, design/precision-schedule.md P0). Phase 1 only decides which
/// candidates survive `quick` steps, and at depth every candidate is a small δ off the center: the
/// old scan walked all 101 in bignum, 4,096 steps each at full precision (at 1e30000× ~414,000
/// full-precision steps, half the length of the whole orbit, on every core beside the center's
/// build — which ran its opening 7× slower per step for it). Here the center alone is walked in
/// bignum, recorded, to `quick + SCAN_BAND`; the others are δ-walked against it in floatexp to the
/// same cap. A candidate whose δ walk escapes `SCAN_BAND` steps or more before `quick`, or survives
/// the whole cap, is decided by it; one that lands nearer the threshold, or whose score the trust
/// rule rejects, is walked in bignum exactly as before. So the survivor set — the only thing phase 2
/// reads from phase 1 — is the bignum scan's unless a trusted δ score is off by more than
/// `SCAN_BAND` steps. (Escapers' scores matter only when nothing survives, and then the caller
/// re-scans in bignum.) `None` when the center's walk is too short to perturb against.
fn perturb_scan(
    cands: &[[BigFloat; 2]],
    quick: u32,
    julia: bool,
    jcx: &BigFloat,
    jcy: &BigFloat,
    formula: u32,
    p: usize,
) -> Option<ScanScores> {
    let power = formula_power(formula)?;
    let zero = bf(0.0, p);
    let cap = quick.saturating_add(SCAN_BAND);
    let (len0, samples) = orbit_length_bf_recorded(&zero, &zero, &cands[0][0], &cands[0][1], formula, cap, p);
    if samples.len() < 2 {
        return None;
    }
    // Exact bignum differences rounded once to floatexp, as phase 2 does.
    let dcs: Vec<CFloatExp> = cands[1..]
        .iter()
        .map(|c| CFloatExp {
            re: bf_to_floatexp(&c[0].sub(&cands[0][0], p, RM)),
            im: bf_to_floatexp(&c[1].sub(&cands[0][1], p, RM)),
        })
        .collect();
    let per = par_perturb_lengths(&samples, &dcs, power, cap);
    // The center's own score is its bignum walk's, capped as the scan caps it.
    let mut scores = vec![len0.min(quick)];
    let mut rewalk = Vec::new();
    for (k, &(len, _)) in per.iter().enumerate() {
        match len {
            Some(l) if l >= cap => scores.push(quick),
            Some(l) if l.saturating_add(SCAN_BAND) <= quick => scores.push(l),
            _ => {
                scores.push(0);
                rewalk.push(k + 1);
            }
        }
    }
    for (&i, l) in rewalk.iter().zip(par_orbit_scores(cands, &rewalk, quick, julia, jcx, jcy, formula, p)) {
        scores[i] = l;
    }
    Some(ScanScores { scores, perturb: true, rewalked: rewalk.len() as u32 })
}

/// Whether the perturbation deep-scoring engine can express this request at all: the δ-step
/// table covers the polynomial `z^k + c` families, and candidates must vary `c` with `z₀`
/// fixed at the critical point (a Julia view varies `z₀` instead — unvalidated there, so it
/// keeps the walk). Everything else scores exactly as before.
fn perturb_scoring_supported(formula: u32, julia: bool) -> bool {
    !julia && formula_power(formula).is_some()
}

/// Auto-engage floor for [`RefDeepScore::Perturb`]: both view spans must be below `2^-44`
/// (≈5.7e-14) — past f64 pixel resolution, where every candidate is a small δ off the center
/// and the perturbation regime is unambiguous. Shallower views keep the bignum walk: it is
/// cheap there (low precision), and shallow candidates diverge fast enough that the two
/// arithmetics' rounding could plausibly order near-ties differently. A deterministic input
/// gate (the span), never a cost or wall-clock gate.
const REF_PICK_PERTURB_SPAN_LOG2: f64 = -44.0;

/// Which engine scores phase 2 (deep-ranking the phase-1 survivors) of the reference pick.
///
/// `Walk` is the original engine: every scanned survivor is a full bignum orbit to `max_iter`.
/// `Perturb` is the 2026-09 redesign (design/pick-redesign.md): ONE bignum walk — the first
/// survivor's, recorded — and every other survivor scored by floatexp perturbation against it.
/// The selection semantics (candidate order, strict-improvement tie-break, early break) are
/// shared code; only the score source differs. Production resolves the engine from the inputs
/// (see [`perturb_scoring_supported`] / [`REF_PICK_PERTURB_SPAN_LOG2`]); forcing one exists for
/// the `--pickcheck` dual-run acceptance harness, which asserts both engines elect the same
/// point across the depth ladder.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RefDeepScore {
    Walk,
    Perturb,
}

/// Quick iteration cap for the FIRST-pass reference-candidate ranking (a point surviving this long
/// is a candidate worth a deeper look; keeps the 5×5 bignum grid scan cheap). The survivors are then
/// deep-ranked to the full render length — see [`best_reference`].
const REF_SCORE_SCAN: u32 = 4096;

/// Cost ceiling for the series-approximation coefficient walk, in **steps × bits²** — the walk's
/// actual cost unit, since each SA step is ~20 full-precision bignum multiplies and a bignum
/// multiply scales with precision².
///
/// ⭐⭐**WHY A BUDGET EXISTS (measured at 2.37e4000×, 13,353 bits, 2026-09-01)**: the SA walk ran
/// 439,915 steps and cost **258.2 s of a 405 s reference build — 64% of the whole build** (orbit
/// 32.8 s, candidate scoring 113.7 s, BLA 0.4 s), to compute a per-pixel iteration skip whose
/// entire GPU saving is a fraction of a **0.58 s** iterate pass. SA's cost grows ~linearly in
/// depth on top of precision², while its value is capped by the frame it feeds; past some depth
/// it is a pure loss, and this is the deterministic bound that stops it.
///
/// ⭐**THE CONSTANT IS PLACED ABOVE EVERY BLESSED FIXTURE'S NATURAL WALK, so blessed outputs are
/// bit-identical BY CONSTRUCTION** — where the budget does not bite, the walk is the walk it
/// always was. The corpus's worst-case bound (walk ≤ its iteration count) is 6.99e12 (row 20,
/// 600,008 iterations at 3,413 bits); `sa_budget_clears_every_blessed_fixture` pins every deep
/// row against this constant, so shrinking it below a blessed fixture's need is a red test, not
/// a silent re-bless. ⚠Where it DOES bite (past ~e1300 at corpus-scale iteration counts), the
/// capped walk still emits a VALID skip — validity is proven per-step in the loop, so stopping
/// early only shortens the skip, never corrupts it — but pixels drift in low bits against an
/// uncapped render, which is why the line sits above the fixtures rather than at the knee.
const SA_COST_BUDGET: u64 = 15_000_000_000_000;

/// The precision a series walk for `p` is RECORDED at ([`SaTraces`]): the least precision of `p`'s
/// 64-bit word with `p`'s coefficient precision — so the very key [`SaTrace::is_for`] matches it by,
/// and the same walk, step for step (both arithmetics round to whole words,
/// `sa_walks_agree_within_a_precision_word`) — whose step budget is the longest any precision of
/// that key has ([`sa_step_budget`] falls as `p` rises). One record then covers every frame its key
/// matches, in any order. ⭐Before (2026-10-29), a record made at `p` was walked to `p`'s own budget,
/// and the next frame of a dive rendered DEEPEST FIRST — a few bits less precise, so a few steps more
/// budget — found it short and walked again: ~7 s a frame at 1e4000, where sequential order replayed.
pub(crate) fn sa_record_precision(p: usize) -> usize {
    let floor = (p.div_ceil(64).max(1) - 1) * 64 + 1;
    if floor.min(SA_COEFF_BITS) == p.min(SA_COEFF_BITS) {
        floor
    } else {
        p
    }
}

/// The steps a record for precision `p` and an orbit of `orbit_len` is walked to: as far as the
/// orbit allows and [`sa_record_precision`]'s budget buys.
pub(crate) fn sa_record_len(orbit_len: u32, p: usize) -> u32 {
    orbit_len.saturating_sub(2).min(sa_step_budget(sa_record_precision(p)))
}

/// The SA walk length [`SA_COST_BUDGET`] buys at working precision `p`.
pub(crate) fn sa_step_budget(p: usize) -> u32 {
    let bits2 = (p as u64).saturating_mul(p as u64).max(1);
    (SA_COST_BUDGET / bits2).min(u32::MAX as u64) as u32
}

/// Deep-scan at most this many survivors in phase 2 (bounds a pathological build; the survivors are
/// in candidate order, so these are the most central — the likeliest good references).
const REF_DEEP_MAX: usize = 16;

/// Extra scoring precision for the CLIFF RESCUE passes in [`best_reference_diag`]. Matches the
/// app's `REF_PREC_HEADROOM` (the orbit is built 128 bits above the request), so a rescued score
/// describes exactly the orbit that will be built — scoring BELOW the build precision is the
/// blindness this exists to cure. Public so the app can hold its headroom equal to it: the
/// center rescue may take its score from the app's build ([`best_reference_diag_rescued`]),
/// which is only the same walk while the two precisions agree.
pub const REF_RESCUE_EXTRA_BITS: usize = 128;

/// Why/how a pick was made — the observability half of the reference-lifecycle redesign
/// (`design/reference-lifecycle.md` L0/L1). Everything here is deterministic.
#[derive(Clone, Copy, Debug)]
pub struct RefPickDiag {
    /// Precision the WINNING selection was scored at (`p`, or `p + 128` after a rescue rescan).
    pub scoring_prec: usize,
    /// Phase-1 survivor count of the winning pass.
    pub survivors: usize,
    /// The winner's deep score at `scoring_prec` (≥ `max_iter` means it survives the render) —
    /// except the CENTER's, which phase 2 scores at `scoring_prec + REF_RESCUE_EXTRA_BITS`, the
    /// precision the app builds it at (see [`best_reference_diag_from_build`]).
    pub winner_len: u32,
    /// `Some("rescan")` — no phase-1 survivor at `p`, whole selection redone at `p + 128`;
    /// `Some("centre")` — the `p`-winner escaped early and the center, rescored at `p + 128`,
    /// survives the full render. `None` — the plain pick stood.
    pub rescued: Option<&'static str>,
    /// The winning pass had no survivor either: the pick is the longest ESCAPER (deep exterior).
    pub fallback_escaper: bool,
    /// Phase 2 of the winning pass scored the non-first survivors by floatexp perturbation
    /// against the first survivor's recorded orbit ([`RefDeepScore::Perturb`]) rather than by
    /// full bignum walks. `false` when the walk engine ran — or when nothing beyond the first
    /// survivor needed scoring at all (`deep_scored == 0`).
    pub deep_perturb: bool,
    /// Survivors deep-scored beyond the first, by either engine. `0` when the first survivor
    /// took the early win (it survives the whole render) or phase 2 never ran.
    pub deep_scored: u32,
    /// Total perturbation rebases across the scored candidates (`0` on the walk engine).
    pub perturb_rebases: u32,
    /// Candidates whose perturbed score was DISTRUSTED (ran past the first rebase's
    /// [`PERTURB_POST_REBASE_TRUST`]) and were re-walked in bignum (`0` on the walk engine).
    pub perturb_fallbacks: u32,
    /// Phase 2 took the center's deep walk from the app's build of the center instead of walking
    /// it again ([`best_reference_diag_from_build`]).
    pub centre_from_build: bool,
    /// Phase 1 of the winning pass scored by perturbation against the center ([`perturb_scan`]).
    pub scan_perturb: bool,
    /// Candidates [`perturb_scan`] walked in bignum after all (near the threshold, or untrusted).
    pub scan_rewalked: u32,
    /// The pick is the nucleus of this period, found from the center's walk
    /// ([`best_reference_diag_nucleus`]); `None` for every other pick.
    pub nucleus: Option<u32>,
}

/// One selection pass at a fixed precision: phase 1 (cheap rank to `quick`) + phase 2 (deep-rank
/// survivors). Factored out of [`best_reference`] so the cliff rescue can rerun it at higher
/// precision; the selection semantics inside are byte-identical to the original.
enum PickPass {
    /// A phase-1 survivor won; `deep_len` is its phase-2 score (early-break semantics preserved).
    /// `deep_perturb`/`deep_scored`/`rebases` describe how the non-first survivors were scored —
    /// see the same-named [`RefPickDiag`] fields.
    Winner {
        point: [BigFloat; 2],
        deep_len: u32,
        survivors: usize,
        deep_perturb: bool,
        deep_scored: u32,
        rebases: u32,
        fallbacks: u32,
        centre_from_build: bool,
        scan_perturb: bool,
        scan_rewalked: u32,
        /// The winner is the nucleus of this period ([`nucleus_in_view`]).
        nucleus: Option<u32>,
    },
    /// Every candidate escaped within `quick` — the longest escaper and its length.
    NoSurvivor { point: [BigFloat; 2], esc_len: u32 },
}

/// Pick a reference within the view with the longest orbit (prefers an interior point). For a Julia
/// view, candidates are `Z₀` values with the fixed `julia_c`; otherwise they are `c` values with
/// `Z₀ = 0`. Returns the chosen bignum point.
///
/// ⭐**Cliff rescue** (2026-08-09, `design/reference-lifecycle.md` L1): orbit arithmetic at `p`
/// bits is only true for a precision-dependent number of iterations before rounding error, amplified
/// by a repelling orbit, makes it spuriously escape — measured at the three-spar Misiurewicz center
/// as ESCAPE CLIFFS: 128 bits → 570, 160 → 84,941, 207 → 570,711, 286+ → survives (test
/// `escape_length_vs_precision`). Below the cliff this function used to go BLIND: every candidate
/// "escaped" inside the quick scan, phase 1 had no survivor, and the longest-escaper fallback
/// institutionalised a short-escaper pick (the grand tour's 626-sample reference — `bla_skip=0`,
/// ~90× frame cost, the 2:58 device loss). Two rescues, both deterministic and both scoped to the
/// already-suspicious outcomes so healthy picks are byte-identical to the old selection:
/// - no phase-1 survivor at `p` → redo the whole selection at `p + 128` (the orbit-build
///   precision, so the rescued score describes the orbit that will actually be built);
/// - the winner escapes before `max_iter` → rescore the CENTER alone at `p + 128`; take the
///   center only if it then survives the full render (the unambiguous case).
#[allow(clippy::too_many_arguments)]
pub fn best_reference(
    center: &[BigFloat; 2],
    span: [FloatExp; 2],
    formula: u32,
    julia: bool,
    julia_c: [f64; 2],
    max_iter: u32,
    p: usize,
) -> [BigFloat; 2] {
    best_reference_diag(center, span, formula, julia, julia_c, max_iter, p).0
}

/// [`best_reference`] plus the pick diagnostics — see [`RefPickDiag`].
#[allow(clippy::too_many_arguments)]
pub fn best_reference_diag(
    center: &[BigFloat; 2],
    span: [FloatExp; 2],
    formula: u32,
    julia: bool,
    julia_c: [f64; 2],
    max_iter: u32,
    p: usize,
) -> ([BigFloat; 2], RefPickDiag) {
    best_reference_diag_forced(center, span, formula, julia, julia_c, max_iter, p, None, None, false)
}

/// [`best_reference_diag`] that takes the CENTER's walks from `centre` instead of walking the
/// center itself. The pick walks the center twice over, both times at `p + REF_RESCUE_EXTRA_BITS`
/// to `max_iter`: phase 2's deep walk (the center is candidate 0, so whenever it survives phase 1
/// it is the first survivor) and the center rescue. That is the orbit, at the precision, the app
/// builds whenever the center is the pick, so the app builds it once, on its own thread, while
/// phase 1 runs here, and answers both from that build ([`centre_walk_from_build`]). At 1e30000×
/// the pick's own walk of the center had run beside the app's build of it, step for step: two
/// 100,000-bit walks of one orbit.
///
/// ⛔Contract: `centre.walk(want_samples)` returns EXACTLY what the walk here would — the center's
/// length (c-plane: the period-watching walk, `max_iter` for an orbit that closes; Julia: `z₀` =
/// center, `c` = `julia_c`) and, with `want_samples`, its extended-range samples — or `None`, and
/// the walk then runs here. The pick is then byte-identical to [`best_reference_diag`]'s
/// (`the_rescue_can_come_from_a_build`, `the_centre_walk_can_come_from_a_build`).
#[allow(clippy::too_many_arguments)]
pub fn best_reference_diag_from_build(
    center: &[BigFloat; 2],
    span: [FloatExp; 2],
    formula: u32,
    julia: bool,
    julia_c: [f64; 2],
    max_iter: u32,
    p: usize,
    centre: CentreSource<'_>,
) -> ([BigFloat; 2], RefPickDiag) {
    best_reference_diag_forced(center, span, formula, julia, julia_c, max_iter, p, None, Some(centre), false)
}

/// [`best_reference_diag_from_build`] (or [`best_reference_diag`] without a `centre`) that may
/// elect a NUCLEUS: when the center does not survive the render and its walk passed a nucleus
/// inside the view ([`NucleusHint`]), the refined nucleus is the reference, its orbit closing at
/// one period, instead of the longest-surviving candidate. [`RefPickDiag::nucleus`] says so.
/// Otherwise the pick is byte-identical to the plain one. Exports only for now (2026-11-03).
#[allow(clippy::too_many_arguments)]
pub fn best_reference_diag_nucleus(
    center: &[BigFloat; 2],
    span: [FloatExp; 2],
    formula: u32,
    julia: bool,
    julia_c: [f64; 2],
    max_iter: u32,
    p: usize,
    centre: Option<CentreSource<'_>>,
) -> ([BigFloat; 2], RefPickDiag) {
    best_reference_diag_forced(center, span, formula, julia, julia_c, max_iter, p, None, centre, true)
}

/// [`best_reference_diag`] with the phase-2 engine FORCED (`None` = resolve from the inputs —
/// the production path). The force threads through the rescue rescans too, so a forced run is
/// one engine end-to-end; it can override the span auto-gate but never engine eligibility
/// ([`perturb_scoring_supported`] — forcing `Perturb` on a Julia/Phoenix request still walks).
/// Exists for [`best_reference_dual`], the acceptance harness's entry point. `centre`: see
/// [`best_reference_diag_from_build`].
#[allow(clippy::too_many_arguments)]
fn best_reference_diag_forced(
    center: &[BigFloat; 2],
    span: [FloatExp; 2],
    formula: u32,
    julia: bool,
    julia_c: [f64; 2],
    max_iter: u32,
    p: usize,
    force: Option<RefDeepScore>,
    centre: Option<CentreSource<'_>>,
    nucleus_ok: bool,
) -> ([BigFloat; 2], RefPickDiag) {
    match pick_pass(center, span, formula, julia, julia_c, max_iter, p, force, centre, nucleus_ok) {
        PickPass::Winner { point, deep_len, survivors, deep_perturb, deep_scored, rebases, fallbacks, centre_from_build, scan_perturb, scan_rewalked, nucleus }
            if deep_len >= max_iter =>
        (
            point,
            RefPickDiag {
                scoring_prec: p,
                survivors,
                winner_len: deep_len,
                rescued: None,
                fallback_escaper: false,
                deep_perturb,
                deep_scored,
                perturb_rebases: rebases,
                perturb_fallbacks: fallbacks,
                centre_from_build,
                scan_perturb,
                scan_rewalked,
                nucleus,
            },
        ),
        PickPass::Winner { point, deep_len, survivors, deep_perturb, deep_scored, rebases, fallbacks, centre_from_build, scan_perturb, scan_rewalked, nucleus: _ } => {
            // The winner escapes before the render budget — either a genuine boundary/exterior
            // view (every point escapes) or a precision cliff between `quick` and `max_iter`.
            // Rescoring the center at the BUILD precision separates them: only a cliff un-blinds.
            let p2 = p + REF_RESCUE_EXTRA_BITS;
            let centre_len = centre.and_then(|c| (c.walk)(false)).map(|w| w.len).unwrap_or_else(|| {
                let jcx = bf(julia_c[0], p2);
                let jcy = bf(julia_c[1], p2);
                let zero = bf(0.0, p2);
                if julia {
                    orbit_length_bf(&center[0], &center[1], &jcx, &jcy, formula, max_iter, p2, true)
                } else {
                    orbit_length_bf(&zero, &zero, &center[0], &center[1], formula, max_iter, p2, false)
                }
            });
            if centre_len >= max_iter {
                (
                    [center[0].clone(), center[1].clone()],
                    RefPickDiag {
                        scoring_prec: p2,
                        survivors,
                        winner_len: centre_len,
                        rescued: Some("centre"),
                        fallback_escaper: false,
                        // The winning score is the center's plain rescue walk, not phase 2.
                        deep_perturb: false,
                        deep_scored: 0,
                        perturb_rebases: 0,
                        perturb_fallbacks: 0,
                        centre_from_build,
                        scan_perturb,
                        scan_rewalked,
                        nucleus: None,
                    },
                )
            } else {
                (
                    point,
                    RefPickDiag {
                        scoring_prec: p,
                        survivors,
                        winner_len: deep_len,
                        rescued: None,
                        fallback_escaper: false,
                        deep_perturb,
                        deep_scored,
                        perturb_rebases: rebases,
                        perturb_fallbacks: fallbacks,
                        centre_from_build,
                        scan_perturb,
                        scan_rewalked,
                        nucleus: None,
                    },
                )
            }
        }
        PickPass::NoSurvivor { .. } => {
            // Not one candidate outlived the quick scan at `p`. A genuinely deep-exterior view
            // looks like this — but so does the cliff, and below the cliff every score is
            // fiction. Redo the WHOLE selection at the build precision; a still-empty pass is
            // then a real exterior view and the longest escaper (at truthful scores) stands.
            let p2 = p + REF_RESCUE_EXTRA_BITS;
            // The rescan's center walk is at `p2 + REF_RESCUE_EXTRA_BITS`, not the build's precision,
            // so `centre` cannot answer it: the pass walks the center itself.
            match pick_pass(center, span, formula, julia, julia_c, max_iter, p2, force, None, nucleus_ok) {
                PickPass::Winner { point, deep_len, survivors, deep_perturb, deep_scored, rebases, fallbacks, centre_from_build, scan_perturb, scan_rewalked, nucleus } => (
                    point,
                    RefPickDiag {
                        scoring_prec: p2,
                        survivors,
                        winner_len: deep_len,
                        rescued: Some("rescan"),
                        fallback_escaper: false,
                        deep_perturb,
                        deep_scored,
                        perturb_rebases: rebases,
                        perturb_fallbacks: fallbacks,
                        centre_from_build,
                        scan_perturb,
                        scan_rewalked,
                        nucleus,
                    },
                ),
                PickPass::NoSurvivor { point, esc_len } => (
                    point,
                    RefPickDiag {
                        scoring_prec: p2,
                        survivors: 0,
                        winner_len: esc_len,
                        rescued: Some("rescan"),
                        fallback_escaper: true,
                        deep_perturb: false,
                        deep_scored: 0,
                        perturb_rebases: 0,
                        perturb_fallbacks: 0,
                        centre_from_build: false,
                        scan_perturb: false,
                        scan_rewalked: 0,
                        nucleus: None,
                    },
                ),
            }
        }
    }
}

/// The original selection body, at one precision. See [`best_reference`] for the semantics and
/// [`RefDeepScore`] for `force` (`None` = resolve the phase-2 engine from the inputs).
#[allow(clippy::too_many_arguments)]
fn pick_pass(
    center: &[BigFloat; 2],
    span: [FloatExp; 2],
    formula: u32,
    julia: bool,
    julia_c: [f64; 2],
    max_iter: u32,
    p: usize,
    force: Option<RefDeepScore>,
    centre_src: Option<CentreSource<'_>>,
    nucleus: bool,
) -> PickPass {
    // Score candidates by orbit length in **bignum** (f64 coords collapse to the same value at deep
    // zoom, which broke reference selection on cold jumps). TWO PHASES: rank cheaply to `quick`, then
    // DEEP-rank the survivors to the full render length and take the longest-surviving. A reference
    // that survives the whole render needs NO rebasing, which is what keeps a continuous deep zoom
    // smooth; ranking only to `quick` couldn't tell a filament point (survives to `max_iter`) from a
    // near-exterior point that escapes just past `quick`, so at near-filament spots it picked an
    // escaping reference → heavy rebasing → the deep-zoom "jump on zoom". Deep-ranking only survivors
    // (center first, early-break once one survives the full render) keeps the common boundary case
    // cheap; a genuine deep-exterior dive (no survivor) falls back to the longest-escaping point.
    let quick = max_iter.min(REF_SCORE_SCAN);
    let jcx = bf(julia_c[0], p);
    let jcy = bf(julia_c[1], p);
    let zero = bf(0.0, p);
    let score = |zx: &BigFloat, zy: &BigFloat, cap: u32| -> u32 {
        if julia {
            orbit_length_bf(zx, zy, &jcx, &jcy, formula, cap, p, true)
        } else {
            orbit_length_bf(&zero, &zero, zx, zy, formula, cap, p, false)
        }
    };
    // Candidate points: the center first, then a 5×5 grid at several span fractions (fine→coarse), so
    // the search reliably samples the central detail even when the boundary is a thin filament (a
    // single coarse ±0.5-span grid falls into the gaps between filaments at deep zoom).
    const N: usize = 5;
    const SCALES: [f64; 4] = [0.04, 0.12, 0.28, 0.5];
    let mut cands: Vec<[BigFloat; 2]> = Vec::with_capacity(1 + SCALES.len() * N * N);
    cands.push([center[0].clone(), center[1].clone()]);
    for &sc in &SCALES {
        for j in 0..N {
            for i in 0..N {
                let fx = (i as f64 / (N as f64 - 1.0) - 0.5) * 2.0 * sc;
                let fy = (j as f64 / (N as f64 - 1.0) - 0.5) * 2.0 * sc;
                // Offsets via the extended-range span so the grid doesn't collapse to the center
                // past ~1e308× (where an f64 span would underflow to 0).
                let px = center[0].add(&span[0].mul_f64(fx).to_bf(p), p, RM);
                let py = center[1].add(&span[1].mul_f64(fy).to_bf(p), p, RM);
                cands.push([px, py]);
            }
        }
    }
    // Phase 1 — cheap rank to `quick`, scored across ALL CORES (each candidate's bignum orbit is
    // independent; the selection below reads the in-candidate-order score array, so the chosen
    // reference is IDENTICAL to the old sequential scan — threading changes wall-clock only). This
    // scan is the dominant cold-recompute cost at depth (~0.8 s at 1e400×, ~7.6 s at 1e1216×
    // sequential — the live-dive "monocolor" stall), and it parallelizes near-linearly.
    // Phase 2's engine (see below) depends only on the inputs, so it is decided up front.
    let use_perturb = perturb_scoring_supported(formula, julia)
        && match force {
            Some(RefDeepScore::Walk) => false,
            Some(RefDeepScore::Perturb) => true,
            None => {
                span[0].log2() < REF_PICK_PERTURB_SPAN_LOG2
                    && span[1].log2() < REF_PICK_PERTURB_SPAN_LOG2
            }
        };
    let idxs: Vec<usize> = (0..cands.len()).collect();
    // ⭐The CENTER's deep walk. The center is candidate 0, so whenever it survives phase 1 it is
    // the first survivor, and phase 2 walks it to `max_iter`. It walks at `p +
    // REF_RESCUE_EXTRA_BITS`, the precision the app builds a reference at: when the center is the
    // pick, its build is then this very walk, so the app can build it once, beside phase 1, and
    // answer from that build (`centre_src`, see [`best_reference_diag_from_build`]). Without a
    // build that holds the whole walk it runs here, BESIDE phase 1, which takes phase 1 off the
    // pick's critical path (at 4.6e1105×, ~0.3 s of phase 1 ahead of a ~1.2 s deep walk); a center
    // that does NOT survive phase 1 escaped inside `quick` steps, so that walk was short.
    //
    // ⭐A center whose orbit closes on itself ([`OrbitPeriod`], a minibrot-centered view) stops
    // there and scores `max_iter`: a periodic point never escapes, so it wins outright, and the
    // walk costs one period instead of the whole budget.
    let log2_span = span[0].log2().max(span[1].log2());
    let pd = p + REF_RESCUE_EXTRA_BITS;
    let centre_walk_here = |want_samples: bool| -> (u32, Option<Vec<CFloatExp>>, Vec<NucleusHint>) {
        if julia {
            let (jx, jy) = (bf(julia_c[0], pd), bf(julia_c[1], pd));
            (orbit_length_bf(&cands[0][0], &cands[0][1], &jx, &jy, formula, max_iter, pd, true), None, Vec::new())
        } else if want_samples {
            let mut samples = Vec::new();
            let (len, _, hints) =
                orbit_length_periodic(&cands[0][0], &cands[0][1], formula, max_iter, pd, log2_span, Some(&mut samples));
            (len, Some(samples), hints)
        } else {
            let (len, _, hints) = orbit_length_periodic(&cands[0][0], &cands[0][1], formula, max_iter, pd, log2_span, None);
            (len, None, hints)
        }
    };
    // Phase 1's scores: by perturbation against the center where phase 2 would use it (see
    // [`perturb_scan`]), else the bignum walks of every candidate.
    let standing = crate::worker_priority::current();
    let (mut scan, centre_beside) = std::thread::scope(|s| {
        let beside = !centre_src.is_some_and(|c| c.whole);
        let centre = beside.then(|| {
            s.spawn(|| {
                standing.adopt();
                centre_walk_here(use_perturb)
            })
        });
        let scan = use_perturb
            .then(|| perturb_scan(&cands, quick, julia, &jcx, &jcy, formula, p))
            .flatten()
            .unwrap_or_else(|| ScanScores {
                scores: par_orbit_scores(&cands, &idxs, quick, julia, &jcx, &jcy, formula, p),
                perturb: false,
                rewalked: 0,
            });
        (scan, centre.map(|h| h.join().expect("the center's deep walk panicked")))
    });
    let rank = |scores: &[u32]| {
        let mut survivors: Vec<usize> = Vec::new();
        let (mut esc_i, mut esc_len) = (0usize, 0u32);
        for (idx, &len) in scores.iter().enumerate() {
            if len >= quick {
                survivors.push(idx);
            } else if len > esc_len {
                esc_len = len;
                esc_i = idx;
            }
        }
        (survivors, esc_i, esc_len)
    };
    let (mut survivors, mut esc_i, mut esc_len) = rank(&scan.scores);
    if survivors.is_empty() && scan.perturb {
        // "No survivor" is what the cliff rescue keys on: never let the perturbed scan decide it.
        // Score every candidate in bignum, exactly the old phase 1.
        scan = ScanScores {
            scores: par_orbit_scores(&cands, &idxs, quick, julia, &jcx, &jcy, formula, p),
            perturb: false,
            rewalked: 0,
        };
        (survivors, esc_i, esc_len) = rank(&scan.scores);
    }
    // ⭐THE NUCLEUS (`nucleus`; exports only for now). When the center's own walk does not
    // survive the render, everything after this point walks some other candidate's whole orbit,
    // and the app then builds that orbit again at full length. If the center's walk passed a
    // nucleus inside the view ([`NucleusHint`]), that nucleus is the better reference: its orbit
    // closes, so its build stops at one period and the renormalized step can run. Taken only
    // when its period fits [`NUCLEUS_MIN_REPEATS`] times into the center's walk, it refines, lies
    // inside the view and closes for it ([`nucleus_in_view`]); otherwise the pick goes on exactly
    // as before. A center that survives keeps its own walk (already built beside the pick) and is
    // untouched.
    let mut centre_from_build = false;
    if nucleus && !julia {
        let centre = match &centre_beside {
            Some((len, _, hints)) => Some((*len, hints.clone())),
            None => centre_src.and_then(|c| (c.walk)(false)).map(|w| {
                centre_from_build = true;
                (w.len, w.hints)
            }),
        };
        if let Some((len, hints)) = centre.filter(|(len, _)| *len < max_iter) {
            let period_max = len / NUCLEUS_MIN_REPEATS;
            if let Some((point, period)) = nucleus_in_view(&hints, center, span, formula, period_max, pd, log2_span) {
                return PickPass::Winner {
                    point,
                    deep_len: max_iter,
                    survivors: survivors.len(),
                    deep_perturb: false,
                    deep_scored: 0,
                    rebases: 0,
                    fallbacks: 0,
                    centre_from_build,
                    scan_perturb: scan.perturb,
                    scan_rewalked: scan.rewalked,
                    nucleus: Some(period),
                };
            }
        }
    }
    if survivors.is_empty() {
        // Deep exterior — or a precision cliff; the caller's rescue pass tells them apart.
        return PickPass::NoSurvivor { point: cands[esc_i].clone(), esc_len };
    }
    // Phase 2 — deep-rank survivors to the full render length; take the longest-surviving. The center
    // (cands[0], usually best on the boundary) is scanned first — alone, so the common boundary case
    // stays a single deep orbit — and only if it does NOT survive the whole render do the remaining
    // survivors get a deep scan. The selection loop then replicates the old sequential early-break
    // semantics over the in-order results, so the pick is identical.
    // `dl >= max_iter` ⇒ a reference that survives the whole render (no rebasing at all).
    //
    // TWO SCORE ENGINES for the non-first survivors (design/pick-redesign.md). At depth every
    // candidate sits within 0.5 view-spans of the first survivor (|Δc| ~ 1e-4000 at e4000), so
    // their bignum orbits are near-pure duplication — 16 full-precision walks to escape lengths
    // differing by ±0.01%. The perturbation engine walks the FIRST survivor once (recorded) and
    // scores the rest by floatexp δ-iteration against it; the walk engine (the original, and the
    // fallback for Julia / non-polynomial formulas / shallow views) walks each in bignum. Both
    // feed the same selection loop; `--pickcheck` asserts they elect the same point.
    let first = survivors[0];
    let rest: Vec<usize> = survivors.iter().skip(1).take(REF_DEEP_MAX - 1).copied().collect();
    let (dl0, ref_orbit) = if first == 0 {
        // The center's deep walk: run beside phase 1, else from the app's build, else walked now
        // (a build cut short of the whole walk). The recorded and plain walks return the same
        // length, so only the recording's use follows the rule below.
        let want = use_perturb && !rest.is_empty();
        let (len, samples, _) = match centre_beside {
            Some(walk) => walk,
            None => match centre_src.and_then(|c| (c.walk)(want)).filter(|w| !want || w.samples.is_some()) {
                Some(w) => {
                    centre_from_build = true;
                    (w.len, w.samples, w.hints)
                }
                None => centre_walk_here(want),
            },
        };
        (len, samples.filter(|_| want))
    } else if use_perturb && !rest.is_empty() {
        debug_assert!(!julia, "perturb engine is gated to c-plane candidates");
        let (len, samples) = orbit_length_bf_recorded(
            &zero,
            &zero,
            &cands[first][0],
            &cands[first][1],
            formula,
            max_iter,
            p,
        );
        (len, Some(samples))
    } else {
        (score(&cands[first][0], &cands[first][1], max_iter), None)
    };
    if dl0 >= max_iter {
        return PickPass::Winner {
            point: cands[first].clone(),
            deep_len: dl0,
            survivors: survivors.len(),
            deep_perturb: false,
            deep_scored: 0,
            rebases: 0,
            fallbacks: 0,
            centre_from_build,
            scan_perturb: scan.perturb,
            scan_rewalked: scan.rewalked,
            nucleus: None,
        };
    }
    let mut rebases = 0u32;
    let mut fallbacks = 0u32;
    let deep: Vec<u32> = match &ref_orbit {
        Some(samples) => {
            let power = formula_power(formula).unwrap_or(2);
            // Exact bignum difference (the candidates agree in every leading bit, so the
            // p-bit sub is exact), rounded ONCE to floatexp. Never a re-derived offset:
            // the δ must describe the stored candidate the walk engine would score.
            let dcs: Vec<CFloatExp> = rest
                .iter()
                .map(|&i| CFloatExp {
                    re: bf_to_floatexp(&cands[i][0].sub(&cands[first][0], p, RM)),
                    im: bf_to_floatexp(&cands[i][1].sub(&cands[first][1], p, RM)),
                })
                .collect();
            let per = par_perturb_lengths(samples, &dcs, power, max_iter);
            let scored: Vec<Option<u32>> = per
                .iter()
                .map(|&(len, rb)| {
                    rebases += rb;
                    len
                })
                .collect();
            // Distrusted scores (outlived the reference past the trust window) fall back to
            // the walk engine's own arithmetic, batched in parallel — byte-identical to the
            // old selection for exactly the drift-prone class.
            let untrusted: Vec<usize> = rest
                .iter()
                .zip(scored.iter())
                .filter(|(_, s)| s.is_none())
                .map(|(&i, _)| i)
                .collect();
            fallbacks = untrusted.len() as u32;
            let mut walked =
                par_orbit_scores(&cands, &untrusted, max_iter, julia, &jcx, &jcy, formula, p)
                    .into_iter();
            scored
                .into_iter()
                .map(|s| s.unwrap_or_else(|| walked.next().expect("one walk per fallback")))
                .collect()
        }
        None => par_orbit_scores(&cands, &rest, max_iter, julia, &jcx, &jcy, formula, p),
    };
    let (mut best_i, mut best_len) = (first, dl0);
    for (&idx, &dl) in rest.iter().zip(deep.iter()) {
        if dl > best_len {
            best_len = dl;
            best_i = idx;
            if dl >= max_iter {
                break;
            }
        }
    }
    PickPass::Winner {
        point: cands[best_i].clone(),
        deep_len: best_len,
        survivors: survivors.len(),
        deep_perturb: ref_orbit.is_some(),
        deep_scored: rest.len() as u32,
        rebases,
        fallbacks,
        centre_from_build,
        scan_perturb: scan.perturb,
        scan_rewalked: scan.rewalked,
        nucleus: None,
    }
}

/// A nucleus is taken only if its orbit repeats at least this often within the center's own walk.
/// A reference that closes pays off by being SHORT (its build stops at one period) and by letting
/// the renormalized step skip whole periods, and both need the pixels to run through several
/// periods. Measured on the minibrot-offset set (2026-11-03): the view's own minibrot repeated 6 to
/// 11 times within the center's walk and its views ran 1.2 to 2.6x faster; a minibrot of period
/// 72,080 to 731,742 found near the edge repeated 1 to 3 times, and its views ran up to 64x slower
/// to pick and up to 1.7x slower on the GPU.
const NUCLEUS_MIN_REPEATS: u32 = 4;

/// How many in-view hints a pick tries (lowest period first), and how many Newton walks each gets.
/// Each walk is one period long, so a failed hint costs at most three periods.
const NUCLEUS_TRIES: usize = 2;
const NUCLEUS_NEWTON_WALKS: usize = 3;

/// The first of `hints` (lowest period first) whose nucleus lies inside the view and whose orbit
/// closes for it: `(nucleus, period)`. Only hints of period at most `period_max` count, and only
/// [`NUCLEUS_TRIES`] of them are tried. Each starts at its first-order position, `centre - Z/D`
/// (one outside the view's rectangle is skipped before any work), and is refined by Newton WALKS:
/// the candidate is walked exactly one period with the period probe, which either finds the orbit
/// closing for a view `2^log2_span` across (the candidate is the nucleus to the view's tolerance,
/// and that walk was its proof) or records a hint at the period, whose `Z/D` is the next Newton
/// step. `D` is the probe's floatexp derivative, so a walk costs what the orbit costs.
///
/// INSIDE THE VIEW, not merely near it: the reference may sit anywhere the pick's own candidates
/// do (the grid reaches the view's edges), and the BLA tree's radius is sized for that. A nucleus
/// past the edge is left alone, and so are the views where it is.
fn nucleus_in_view(
    hints: &[NucleusHint],
    center: &[BigFloat; 2],
    span: [FloatExp; 2],
    formula: u32,
    period_max: u32,
    p: usize,
    log2_span: f64,
) -> Option<([BigFloat; 2], u32)> {
    if formula != formula::MANDELBROT {
        return None;
    }
    let inside = |dx: FloatExp, dy: FloatExp| dx.log2() <= span[0].log2() - 1.0 && dy.log2() <= span[1].log2() - 1.0;
    let candidates = hints.iter().filter(|h| h.period <= period_max && inside(h.step.re, h.step.im));
    for h in candidates.take(NUCLEUS_TRIES) {
        let mut c = [center[0].sub(&h.step.re.to_bf(p), p, RM), center[1].sub(&h.step.im.to_bf(p), p, RM)];
        for _ in 0..NUCLEUS_NEWTON_WALKS {
            let (_, closed, next) = orbit_length_periodic(&c[0], &c[1], formula, h.period, p, log2_span, None);
            if let Some(per) = closed {
                let off = (bf_to_floatexp(&c[0].sub(&center[0], p, RM)), bf_to_floatexp(&c[1].sub(&center[1], p, RM)));
                if inside(off.0, off.1) {
                    return Some((c, per.period));
                }
                break;
            }
            let Some(g) = next.iter().rev().find(|g| g.period == h.period) else {
                break;
            };
            c = [c[0].sub(&g.step.re.to_bf(p), p, RM), c[1].sub(&g.step.im.to_bf(p), p, RM)];
        }
    }
    None
}

/// How long the two [`RefDeepScore`] engines took and what each elected — the dual-run
/// acceptance check behind `--pickcheck` (design/pick-redesign.md). `identical` compares the
/// elected POINTS (value identity per coordinate), not scores: legitimate score differences of
/// ±1 near the escape threshold are expected between the arithmetics; a different winner is not.
pub struct RefPickDual {
    pub walk: [BigFloat; 2],
    pub walk_diag: RefPickDiag,
    pub walk_secs: f64,
    pub perturb: [BigFloat; 2],
    pub perturb_diag: RefPickDiag,
    pub perturb_secs: f64,
    pub identical: bool,
}

/// Run BOTH phase-2 engines on identical inputs and compare the elected points. `Err` when the
/// perturbation engine cannot express the request (Julia / non-polynomial formula) — callers
/// report that as SKIPPED, never as a pass. Timings are reporting-only; no decision reads them.
#[allow(clippy::too_many_arguments)]
pub fn best_reference_dual(
    center: &[BigFloat; 2],
    span: [FloatExp; 2],
    formula: u32,
    julia: bool,
    julia_c: [f64; 2],
    max_iter: u32,
    p: usize,
) -> Result<RefPickDual, &'static str> {
    if !perturb_scoring_supported(formula, julia) {
        return Err(if julia {
            "julia views keep the bignum walk"
        } else {
            "non-polynomial formula keeps the bignum walk"
        });
    }
    let eq = |a: &BigFloat, b: &BigFloat| a.cmp(b).is_some_and(|o| o == 0);
    let t = std::time::Instant::now();
    let (walk, walk_diag) = best_reference_diag_forced(
        center, span, formula, julia, julia_c, max_iter, p, Some(RefDeepScore::Walk), None, false,
    );
    let walk_secs = t.elapsed().as_secs_f64();
    let t = std::time::Instant::now();
    let (perturb, perturb_diag) = best_reference_diag_forced(
        center, span, formula, julia, julia_c, max_iter, p, Some(RefDeepScore::Perturb), None, false,
    );
    let perturb_secs = t.elapsed().as_secs_f64();
    let identical = eq(&walk[0], &perturb[0]) && eq(&walk[1], &perturb[1]);
    Ok(RefPickDual { walk, walk_diag, walk_secs, perturb, perturb_diag, perturb_secs, identical })
}

/// Score `idxs`-selected candidates' orbit lengths (up to `cap`) in parallel across the machine's
/// cores, returning the scores in `idxs` order. Each candidate is an independent bignum orbit, and
/// bignum arithmetic is deterministic, so the scores — and any selection made from them — are
/// byte-identical to a sequential scan; only the wall-clock changes. Threads get their own clones
/// of the shared scoring constants, so this needs `BigFloat: Send` only.
#[allow(clippy::too_many_arguments)]
fn par_orbit_scores(
    cands: &[[BigFloat; 2]],
    idxs: &[usize],
    cap: u32,
    julia: bool,
    jcx: &BigFloat,
    jcy: &BigFloat,
    formula: u32,
    p: usize,
) -> Vec<u32> {
    let score_one = |c: &[BigFloat; 2], jcx: &BigFloat, jcy: &BigFloat, zero: &BigFloat| -> u32 {
        if julia {
            orbit_length_bf(&c[0], &c[1], jcx, jcy, formula, cap, p, true)
        } else {
            orbit_length_bf(zero, zero, &c[0], &c[1], formula, cap, p, false)
        }
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(idxs.len());
    if threads <= 1 {
        let zero = bf(0.0, p);
        return idxs.iter().map(|&i| score_one(&cands[i], jcx, jcy, &zero)).collect();
    }
    let mut out = vec![0u32; idxs.len()];
    let chunk = idxs.len().div_ceil(threads);
    let standing = crate::worker_priority::current();
    std::thread::scope(|s| {
        for (idx_chunk, out_chunk) in idxs.chunks(chunk).zip(out.chunks_mut(chunk)) {
            s.spawn(|| {
                standing.adopt();
                let (jcx, jcy, zero) = (jcx.clone(), jcy.clone(), bf(0.0, p));
                // The pool fills the machine: each walk keeps its products on its own thread.
                crate::backend::with_sequential_products(|| {
                    for (&i, o) in idx_chunk.iter().zip(out_chunk.iter_mut()) {
                        *o = score_one(&cands[i], &jcx, &jcy, &zero);
                    }
                });
            });
        }
    });
    out
}

/// Real difference `a - b` as `f64` (used for the small reference offset).
pub fn sub_f64(a: &BigFloat, b: &BigFloat, p: usize) -> f64 {
    to_f64(&a.sub(b, p, RM))
}

/// `a + b` (with `b` an `f64`), arbitrary precision — add a small pixel offset to a
/// full-precision center without losing the center's digits.
pub fn add_f64(a: &BigFloat, b: f64, p: usize) -> BigFloat {
    a.add(&BigFloat::from_f64(b, p), p, RM)
}

/// `a + b` with `b` an extended-range [`FloatExp`] — [`add_f64`] for offsets past `f64`'s range
/// (a pixel offset at 1e1105× is ~1e-1108, which an `f64` flushes to zero).
pub fn add_floatexp(a: &BigFloat, b: crate::FloatExp, p: usize) -> BigFloat {
    a.add(&b.to_bf(p), p, RM)
}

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
fn formula_power(formula: u32) -> Option<u32> {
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
fn cpow_bf(zx: &BigFloat, zy: &BigFloat, e: u32, p: usize) -> (BigFloat, BigFloat) {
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
        let (zk1x, zk1y) = if k == 2 { (zx.clone(), zy.clone()) } else { cpow_bf(&zx, &zy, k - 1, p) };
        let (mzx, mzy) = cmul_bf(&zk1x, &zk1y, &dx, &dy, p);
        let ndx = mzx.mul(&kf, p, RM).add(&one, p, RM);
        let ndy = mzy.mul(&kf, p, RM);
        let (nx, ny) = step_bf(&zx, &zy, cx, cy, formula, p);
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
        if p_est % n != 0 {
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
        let (zk1x, zk1y) = if k == 2 { (zx.clone(), zy.clone()) } else { cpow_bf(&zx, &zy, k - 1, p) };
        let (mzx, mzy) = cmul_bf(&zk1x, &zk1y, &dx, &dy, p); // Z^{k-1}·D
        let ndx = mzx.mul(&kf, p, RM).add(&one, p, RM);
        let ndy = mzy.mul(&kf, p, RM);
        let (nzx, nzy) = step_bf(&zx, &zy, cx, cy, formula, p);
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
            let (zk1x, zk1y) = if k == 2 { (zx.clone(), zy.clone()) } else { cpow_bf(&zx, &zy, k - 1, p) };
            let (mzx, mzy) = cmul_bf(&zk1x, &zk1y, &dx, &dy, p);
            let ndx = mzx.mul(&kf, p, RM).add(&one, p, RM);
            let ndy = mzy.mul(&kf, p, RM);
            let (nzx, nzy) = step_bf(&zx, &zy, &cx, &cy, formula, p);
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

// ============================================================================
// Multi-reference glitch correction (phase 1: CPU reference algorithm, Mandelbrot).
//
// Single-reference perturbation loses precision where a pixel's orbit dips far below the
// reference orbit (|z_n| ≪ |Z_n|) — the classic *Pauldelbrot glitch*: δz = z − Z suffers
// catastrophic cancellation, so the low-order deviation carries no real information and every
// later iterate is garbage (speckle / wrong bands). Zhuoran rebasing mitigates it but a single
// reference still can't serve pixels that live in a genuinely different part of the orbit space.
//
// Multi-reference correction detects glitched pixels (Pauldelbrot criterion) and recomputes just
// those against additional references placed *inside* each glitched region, repeating until every
// pixel is served by a reference for which it is not glitched. This is the exact CPU algorithm the
// GPU/app path will mirror — validated here first, as BLA was.
// ============================================================================

/// Result of perturbing one pixel against one reference.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Perturb {
    /// Escaped, with this smooth (fractional) iteration count.
    Escaped(f64),
    /// Never escaped within `max_iter` (in-set / interior).
    Interior,
    /// The reference is unreliable here (Pauldelbrot criterion) — needs another reference.
    Glitch,
}

/// Mandelbrot reference orbit as f64 `Z_n` (iterated in bignum, narrowed to f64). Stops at escape
/// (`|Z|² > 1e12`) like [`reference_orbit`], so `len ≤ max_iter + 1`. `Z_0 = 0`.
pub fn reference_orbit_f64(cx: &BigFloat, cy: &BigFloat, max_iter: u32, p: usize) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(max_iter as usize + 1);
    let (mut zx, mut zy) = (bf(0.0, p), bf(0.0, p));
    out.push((0.0, 0.0));
    let mut n = 0;
    while n < max_iter {
        let (nx, ny) = step_bf(&zx, &zy, cx, cy, 0, p);
        zx = nx;
        zy = ny;
        let (xv, yv) = (to_f64(&zx), to_f64(&zy));
        out.push((xv, yv));
        n += 1;
        if xv * xv + yv * yv > 1.0e12 {
            break;
        }
    }
    out
}

/// Single-reference Mandelbrot perturbation for one pixel, with Zhuoran rebasing and Pauldelbrot
/// glitch detection. `orbit` = reference `Z_n` (high precision, f64); `dc` = pixel_c − reference_c.
///
/// Crucially the deviation `δz`/`δc` is carried in **f32** — mirroring the GPU (df64 reference,
/// df32 delta). That precision gap is what makes glitches real *and fixable*: where a pixel's
/// orbit dips far below the reference (`|z_n|² < glitch_tol²·|Z_n|²`, Pauldelbrot), the f32 δz
/// can't represent the cancellation in `z = Z + δz`, so the pixel is wrong — but a reference
/// placed closer keeps `|δz|` small enough for f32 to hold, fixing it. Mirrors the shader loop:
/// `δz' = 2Z·δz + δz² + δc`, `z = Z_{n+1} + δz`, rebase when `|z|² < |δz|²` or the reference ends.
pub fn perturb_pixel_mandel(
    orbit: &[(f64, f64)],
    dc: (f64, f64),
    max_iter: u32,
    glitch_tol: f64,
) -> Perturb {
    let bail2 = 256.0 * 256.0;
    let tol2 = glitch_tol * glitch_tol;
    let n_ref = orbit.len();
    if n_ref == 0 {
        return Perturb::Interior;
    }
    let (dcx, dcy) = (dc.0 as f32, dc.1 as f32);
    let (mut dzx, mut dzy) = (0.0f32, 0.0f32);
    let mut ref_n = 0usize;
    let mut iter = 0u32;
    loop {
        if iter >= max_iter {
            return Perturb::Interior;
        }
        let (zrx, zry) = orbit[ref_n]; // reference kept in full f64 precision
        // δz' = 2·Z_n·δz + δz² + δc, evaluated with the reference in f64 but δz stored back as f32.
        let dxf = dzx as f64;
        let dyf = dzy as f64;
        let two_zdz = (2.0 * (zrx * dxf - zry * dyf), 2.0 * (zrx * dyf + zry * dxf));
        let dz2 = (dxf * dxf - dyf * dyf, 2.0 * dxf * dyf);
        dzx = (two_zdz.0 + dz2.0) as f32 + dcx;
        dzy = (two_zdz.1 + dz2.1) as f32 + dcy;
        ref_n += 1;
        iter += 1;
        // Full value z = Z_{n+1} + δz (the f32 δz limits how small a cancellation survives here).
        let (zrnx, zrny) = orbit[ref_n.min(n_ref - 1)];
        let zx = zrnx + dzx as f64;
        let zy = zrny + dzy as f64;
        let z2 = zx * zx + zy * zy;
        // Pauldelbrot glitch: the pixel value is anomalously small vs the reference here.
        let zr2 = zrnx * zrnx + zrny * zrny;
        if z2 < tol2 * zr2 {
            return Perturb::Glitch;
        }
        if z2 > bail2 {
            let nu = (z2.ln() * 0.5 / std::f64::consts::LN_2).ln() / std::f64::consts::LN_2;
            return Perturb::Escaped(iter as f64 + 1.0 - nu);
        }
        // Rebase (Zhuoran): reference exhausted, or the perturbation now dominates the reference.
        let dzmag2 = (dzx as f64) * (dzx as f64) + (dzy as f64) * (dzy as f64);
        if z2 < dzmag2 || ref_n + 1 >= n_ref {
            dzx = zx as f32;
            dzy = zy as f32;
            ref_n = 0;
        }
    }
}

/// Per-pixel smooth-iteration grid (NaN = interior) plus diagnostics, from a multi-reference render.
pub struct MultiRefResult {
    /// `w*h` row-major smooth iteration counts; `NaN` marks interior (non-escaping) pixels.
    pub smooth: Vec<f64>,
    /// Number of references the correction ended up using.
    pub refs_used: usize,
    /// Pixels the *first* reference flagged as glitched (before any correction) — how much work
    /// multi-reference actually did.
    pub glitched_pass0: usize,
    /// Pixels still glitched after `max_refs` (0 = fully converged).
    pub unresolved: usize,
}

/// Render a `w×h` Mandelbrot grid with multi-reference glitch correction. `upp` is the f64
/// units-per-pixel (this phase targets depths where the per-pixel `δc` fits f64). The first
/// reference sits at pixel `seed`; each remaining glitched region then gets its own reference
/// (placed at the glitched pixel nearest that region's centroid), up to `max_refs`.
#[allow(clippy::too_many_arguments)]
pub fn render_multiref_mandel(
    center_x: &BigFloat,
    center_y: &BigFloat,
    upp: f64,
    w: usize,
    h: usize,
    max_iter: u32,
    glitch_tol: f64,
    seed: (usize, usize),
    max_refs: usize,
    p: usize,
) -> MultiRefResult {
    let (cx0, cy0) = (to_f64(center_x), to_f64(center_y));
    // Complex coordinate (f64) of a pixel center; +y is up (screen y grows downward).
    let pix_c = |px: usize, py: usize| -> (f64, f64) {
        (
            cx0 + (px as f64 - w as f64 * 0.5) * upp,
            cy0 - (py as f64 - h as f64 * 0.5) * upp,
        )
    };
    // Bignum coordinate of a pixel (the reference orbit needs the precision).
    let pix_c_bf = |px: usize, py: usize| -> (BigFloat, BigFloat) {
        let ox = bf((px as f64 - w as f64 * 0.5) * upp, p);
        let oy = bf((py as f64 - h as f64 * 0.5) * upp, p);
        (center_x.add(&ox, p, RM), center_y.sub(&oy, p, RM))
    };

    let mut smooth = vec![f64::NAN; w * h];
    let mut done = vec![false; w * h];
    let mut ref_px = seed;
    let mut refs_used = 0usize;
    let mut glitched_pass0 = 0usize;
    let mut unresolved = 0usize;

    for pass in 0..max_refs {
        let (rcx, rcy) = pix_c_bf(ref_px.0, ref_px.1);
        let orbit = reference_orbit_f64(&rcx, &rcy, max_iter, p);
        let rc = pix_c(ref_px.0, ref_px.1);
        refs_used += 1;
        let mut glitch_pixels: Vec<(usize, usize)> = Vec::new();
        for py in 0..h {
            for px in 0..w {
                let idx = py * w + px;
                if done[idx] {
                    continue;
                }
                let pc = pix_c(px, py);
                let dc = (pc.0 - rc.0, pc.1 - rc.1);
                match perturb_pixel_mandel(&orbit, dc, max_iter, glitch_tol) {
                    Perturb::Escaped(s) => {
                        smooth[idx] = s;
                        done[idx] = true;
                    }
                    Perturb::Interior => {
                        smooth[idx] = f64::NAN;
                        done[idx] = true;
                    }
                    Perturb::Glitch => glitch_pixels.push((px, py)),
                }
            }
        }
        if pass == 0 {
            glitched_pass0 = glitch_pixels.len();
        }
        unresolved = glitch_pixels.len(); // 0 once the region is fully served
        if glitch_pixels.is_empty() {
            break;
        }
        // Next reference: the glitched pixel nearest the centroid of the remaining glitch region
        // (a coarse "largest blob" heuristic — good enough, and the region shrinks each pass).
        let (mut sx, mut sy) = (0.0, 0.0);
        for &(gx, gy) in &glitch_pixels {
            sx += gx as f64;
            sy += gy as f64;
        }
        let n = glitch_pixels.len() as f64;
        let (cxp, cyp) = (sx / n, sy / n);
        ref_px = *glitch_pixels
            .iter()
            .min_by(|a, b| {
                let da = (a.0 as f64 - cxp).powi(2) + (a.1 as f64 - cyp).powi(2);
                let db = (b.0 as f64 - cxp).powi(2) + (b.1 as f64 - cyp).powi(2);
                da.partial_cmp(&db).unwrap()
            })
            .unwrap();
    }
    MultiRefResult { smooth, refs_used, glitched_pass0, unresolved }
}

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
