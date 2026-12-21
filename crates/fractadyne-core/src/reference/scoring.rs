//! Scoring a candidate reference by its orbit's length: the bignum, probed, periodic and generic orbit lengths, the perturbed lengths and the scan scores.

use super::*;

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
pub(crate) fn orbit_length_bf(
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
pub(crate) fn orbit_length_periodic(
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
pub(crate) fn orbit_length_bf_recorded(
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
pub(crate) fn binom(k: usize, j: usize) -> f64 {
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
pub(crate) fn perturb_orbit_length(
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
pub(crate) fn par_perturb_lengths(samples: &[CFloatExp], dcs: &[CFloatExp], power: u32, max_iter: u32) -> Vec<(Option<u32>, u32)> {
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
pub(crate) struct ScanScores {
    pub(crate) scores: Vec<u32>,
    /// Scored by [`perturb_scan`] (else every candidate was walked in bignum).
    pub(crate) perturb: bool,
    /// Candidates [`perturb_scan`] walked in bignum after all (near the threshold, or untrusted).
    pub(crate) rewalked: u32,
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
pub(crate) fn perturb_scan(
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
pub(crate) fn perturb_scoring_supported(formula: u32, julia: bool) -> bool {
    !julia && formula_power(formula).is_some()
}
