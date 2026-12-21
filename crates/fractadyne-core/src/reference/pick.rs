//! Picking the reference: the deep score, `RefPickDiag`, `best_reference*` and their passes, the nucleus-in-view pick, the dual-view pick and the parallel orbit scores.

use super::*;

/// Auto-engage floor for [`RefDeepScore::Perturb`]: both view spans must be below `2^-44`
/// (≈5.7e-14) — past f64 pixel resolution, where every candidate is a small δ off the center
/// and the perturbation regime is unambiguous. Shallower views keep the bignum walk: it is
/// cheap there (low precision), and shallow candidates diverge fast enough that the two
/// arithmetics' rounding could plausibly order near-ties differently. A deterministic input
/// gate (the span), never a cost or wall-clock gate.
pub(crate) const REF_PICK_PERTURB_SPAN_LOG2: f64 = -44.0;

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
pub(crate) fn nucleus_in_view(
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
pub(crate) fn par_orbit_scores(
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
