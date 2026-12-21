//! The series-approximation skip: `SeriesSkip`, its coefficients, the SA trace and its cache, the shape-series cap and `series_skip*`.

use super::*;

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
