use super::*;

/// EXPERIMENT (run: `cargo test -p fractadyne-core escape_length_vs_precision -- --ignored
/// --nocapture`): at a Misiurewicz center, how long does the computed reference orbit stay
/// true as a function of ARITHMETIC precision? The point is parsed at full precision (116
/// digits ≈ 385 bits); only the orbit arithmetic varies. A Misiurewicz orbit is repelling, so
/// per-iteration rounding error is amplified until the computed orbit spuriously escapes —
/// the hypothesis is that the grand-tour crossover's `len=626` reference (built at 207 bits),
/// e63's "natural escape at 256,753" and e72's 602,516 are ALL this one mechanism at
/// different precisions, and that the picker itself goes blind at low precision (no candidate
/// survives phase 1, so `best_reference` falls back to "longest escaper").
/// COMPANION EXPERIMENT (run: `cargo test -p fractadyne-core --release --lib
/// escape_length_of_rounded_centre -- --ignored --nocapture`): the ROUNDED-POINT axis of the
/// cliff. `Playback::sample` used to route a pinned-center glide through
/// `lerp_bf(a, a, ease, p)` with `p` = the CURRENT interpolated depth's precision — which is
/// not the identity: it ROUNDS the center to `p` bits, i.e. hands the reference machinery a
/// genuinely different point. This measures the true escape length (high-precision
/// arithmetic) of `lerp_bf(centre, centre, 0.5, k)` for the glide precisions the grand tour
/// actually produces. However good the picker, it cannot beat a wrong input point.
#[test]
#[ignore]
fn escape_length_of_rounded_centre() {
    let cxs = "-1.0109636384562213181006238475735192993836101418531854095957676926471683503366629508912671364125546238220995191834757e-1";
    let cys = "9.5628651080914147131604703998237075557983304380930462483482733212267499793490593467836270525491219946548323699651521e-1";
    let cx = crate::parse_bf(cxs).unwrap();
    let cy = crate::parse_bf(cys).unwrap();
    let max_iter = 700_000u32;
    let arith = 480usize; // far above every cliff measured on the arithmetic axis
    let zero = BigFloat::from_f64(0.0, arith);
    for k in [64usize, 78, 96, 128, 157, 206, 300] {
        let rx = crate::lerp_bf(&cx, &cx, 0.5, k);
        let ry = crate::lerp_bf(&cy, &cy, 0.5, k);
        let n = orbit_length_bf(&zero, &zero, &rx, &ry, 0, max_iter, arith, false);
        println!(
            "lerp'd at {k:4} bits -> true escape {n}{}",
            if n >= max_iter { "  (SURVIVED)" } else { "" }
        );
    }
}

#[test]
#[ignore]
fn escape_length_vs_precision() {
    let cxs = "-1.0109636384562213181006238475735192993836101418531854095957676926471683503366629508912671364125546238220995191834757e-1";
    let cys = "9.5628651080914147131604703998237075557983304380930462483482733212267499793490593467836270525491219946548323699651521e-1";
    let cx = crate::parse_bf(cxs).unwrap();
    let cy = crate::parse_bf(cys).unwrap();
    let max_iter = 700_000u32;
    for p in [128usize, 160, 180, 207, 240, 286, 340, 400, 480] {
        let zero = BigFloat::from_f64(0.0, p);
        let n = orbit_length_bf(&zero, &zero, &cx, &cy, 0, max_iter, p, false);
        println!("prec {p:4} bits -> escape length {n}{}", if n >= max_iter { "  (SURVIVED)" } else { "" });
    }
}

// Extending a cached (truncated) orbit must be byte-identical to a from-scratch build to the same
// length — this is what lets a deep dive reuse the prior orbit instead of recomputing every step.
#[test]
fn extend_orbit_is_byte_identical_to_fresh() {
    let p = 220usize;
    let zero = BigFloat::from_f64(0.0, p);
    let cases: [(&str, &str, u32, u32); 3] = [
        // Seahorse boundary point: survives thousands of iters → the extend path actually runs.
        ("-0.7436438870371587047521915061147707", "0.131825904205311970493132056385139", 1500, 6000),
        ("-0.7436438870371587047521915061147707", "0.131825904205311970493132056385139", 64, 5000),
        // Fast-escaping exterior point: coarse already escaped → extend is a no-op, still matches.
        ("1.0", "0.5", 64, 5000),
    ];
    for (cxs, cys, coarse, full) in cases {
        let cx = crate::parse_bf(cxs).unwrap();
        let cy = crate::parse_bf(cys).unwrap();
        let (fresh, fresh_len) = reference_orbit(&zero, &zero, &cx, &cy, 0, full, p);
        let (pre, _pl, tail) = reference_orbit_t(&zero, &zero, &cx, &cy, 0, coarse, p);
        let (ext, ext_len, _t) = extend_reference_orbit(&pre, &tail, &cx, &cy, 0, full, p);
        assert_eq!(ext_len, fresh_len, "len mismatch @({cxs},{cys}) coarse {coarse} full {full}");
        assert_eq!(ext, fresh, "extended != fresh @({cxs},{cys}) coarse {coarse} full {full}");
    }
}

const FREQ: f64 = 6.0; // stripe angular frequency
const POWER: f64 = 2.0; // Mandelbrot TIA power

#[inline]
fn mag(x: f64, y: f64) -> f64 {
    (x * x + y * y).sqrt()
}
#[inline]
fn stripe_term(x: f64, y: f64) -> f64 {
    0.5 + 0.5 * (FREQ * y.atan2(x)).sin()
}
#[inline]
fn tia_term(prev: f64, cur: f64, cmag: f64) -> f64 {
    let m = prev.max(1e-12).powf(POWER);
    let lower = (m - cmag).abs();
    let upper = m + cmag;
    ((cur - lower) / (upper - lower).max(1e-9)).clamp(0.0, 1.0)
}
#[inline]
fn zval(orbit: &[[f32; 4]], k: u32) -> (f64, f64) {
    let z = orbit[k as usize];
    (z[0] as f64 + z[2] as f64, z[1] as f64 + z[3] as f64)
}

/// Brute-force a node's aggregate over its landing range Z_{start+1..=start+span} — the ground
/// truth the precomputed `BlaNode.agg_*` (seeded + merged in `build_bla_mandel`) must match. The
/// `k >= 2` guard mirrors the global TIA `n>=1` skip of the very first landing iterate z_1.
fn brute_node_agg(orbit: &[[f32; 4]], start: u32, span: u32, cmag: f64) -> (f64, f64, f64) {
    let (mut trap, mut ss, mut ts) = (1e30f64, 0.0f64, 0.0f64);
    for k in (start + 1)..=(start + span) {
        let (zx, zy) = zval(orbit, k);
        trap = trap.min(mag(zx, zy)); // point trap
        ss += stripe_term(zx, zy);
        if k >= 2 {
            let (px, py) = zval(orbit, k - 1);
            ts += tia_term(mag(px, py), mag(zx, zy), cmag);
        }
    }
    (trap, ts, ss)
}

/// Running aux state mirroring the shader's `aux_step` (point trap, stripe, power-2 TIA).
#[derive(Clone, Copy)]
struct Aux {
    trap: f64,
    ssum: f64,
    tsum: f64,
    n: f64,
    prev_abs: f64,
}
impl Aux {
    fn init(z0: (f64, f64)) -> Self {
        Aux { trap: 1e30, ssum: 0.0, tsum: 0.0, n: 0.0, prev_abs: mag(z0.0, z0.1) }
    }
    /// One *actual* post-step iterate z (exact path, and BLA full steps).
    fn push_exact(&mut self, z: (f64, f64), cmag: f64) {
        let cur = mag(z.0, z.1);
        self.trap = self.trap.min(cur);
        self.ssum += stripe_term(z.0, z.1);
        if self.n >= 1.0 {
            self.tsum += tia_term(self.prev_abs, cur, cmag);
        }
        self.prev_abs = cur;
        self.n += 1.0;
    }
    /// Fold a precomputed per-node aggregate on a skip (m → nm) — the actual GPU behavior: add
    /// the node's Σ/min, advance the count by its span, and restore the exit `prev_abs` to the
    /// *actual* landing |z_nm| (exact seam, since the shader carries δz there). The TIA entry
    /// seam (reference |Z_m| as the first `prev`) is already baked into `node.agg_tia`.
    fn fold_node(&mut self, node: &BlaNode, landing_abs: f64) {
        self.trap = self.trap.min(node.agg_trap);
        self.ssum += node.agg_stripe;
        self.tsum += node.agg_tia;
        self.n += node.span as f64;
        self.prev_abs = landing_abs;
    }
    fn stripe_avg(&self) -> f64 {
        self.ssum / self.n.max(1.0)
    }
    fn tia_avg(&self) -> f64 {
        self.tsum / (self.n - 1.0).max(1.0)
    }
}

/// Exact perturbation iteration (no skips), accumulating aux at every step.
fn run_exact(
    orbit: &[[f32; 4]],
    dc: (f64, f64),
    bailout2: f64,
    max_iter: u32,
    cmag: f64,
) -> (Option<f64>, Aux) {
    let dc_c = CFloatExp { re: FloatExp::from_f64(dc.0), im: FloatExp::from_f64(dc.1) };
    let mut dz = CFloatExp { re: FloatExp::ZERO, im: FloatExp::ZERO };
    let mut m: u32 = 0;
    let nstep = orbit.len().saturating_sub(1) as u32;
    let mut aux = Aux::init(bla_full_z(orbit, 0, &dz));
    loop {
        if m >= max_iter || m >= nstep {
            return (None, aux);
        }
        let (zrx, zry) = zval(orbit, m);
        let two_z = CFloatExp {
            re: FloatExp::from_f64(2.0 * zrx),
            im: FloatExp::from_f64(2.0 * zry),
        };
        dz = two_z * dz + dz * dz + dc_c;
        m += 1;
        let (zx, zy) = bla_full_z(orbit, m, &dz);
        aux.push_exact((zx, zy), cmag);
        let mag2 = zx * zx + zy * zy;
        if mag2 > bailout2 {
            let nu = (mag2.ln() * 0.5 / std::f64::consts::LN_2).ln() / std::f64::consts::LN_2;
            return (Some(m as f64 + 1.0 - nu), aux);
        }
    }
}

/// BLA-skipping iteration mirroring `bla_iterate`, folding the reference aggregate on skips.
/// Returns (escape, aux, skips, full_steps).
fn run_folded(
    orbit: &[[f32; 4]],
    levels: &[Vec<BlaNode>],
    dc: (f64, f64),
    bailout2: f64,
    max_iter: u32,
    cmag: f64,
) -> (Option<f64>, Aux, u32, u32) {
    let dc_c = CFloatExp { re: FloatExp::from_f64(dc.0), im: FloatExp::from_f64(dc.1) };
    let mut dz = CFloatExp { re: FloatExp::ZERO, im: FloatExp::ZERO };
    let mut m: u32 = 0;
    let nstep = orbit.len().saturating_sub(1) as u32;
    let mut aux = Aux::init(bla_full_z(orbit, 0, &dz));
    let (mut skips, mut fulls) = (0u32, 0u32);
    loop {
        if m >= max_iter || m >= nstep {
            return (None, aux, skips, fulls);
        }
        let dzmag = dz.abs();
        let mut applied = false;
        for l in (0..levels.len()).rev() {
            let step = 1u32 << l;
            if (m & (step - 1)) != 0 {
                continue;
            }
            let Some(&node) = levels[l].get((m >> l) as usize) else { continue };
            if m + node.span > nstep || !dzmag.lt(node.r) {
                continue;
            }
            let ndz = node.a * dz + node.b * dc_c;
            let nm = m + node.span;
            let (zx, zy) = bla_full_z(orbit, nm, &ndz);
            if zx * zx + zy * zy > bailout2 {
                continue;
            }
            aux.fold_node(&node, mag(zx, zy));
            dz = ndz;
            m = nm;
            applied = true;
            skips += 1;
            break;
        }
        if applied {
            continue;
        }
        let (zrx, zry) = zval(orbit, m);
        let two_z = CFloatExp {
            re: FloatExp::from_f64(2.0 * zrx),
            im: FloatExp::from_f64(2.0 * zry),
        };
        dz = two_z * dz + dz * dz + dc_c;
        m += 1;
        fulls += 1;
        let (zx, zy) = bla_full_z(orbit, m, &dz);
        aux.push_exact((zx, zy), cmag);
        let mag2 = zx * zx + zy * zy;
        if mag2 > bailout2 {
            let nu = (mag2.ln() * 0.5 / std::f64::consts::LN_2).ln() / std::f64::consts::LN_2;
            return (Some(m as f64 + 1.0 - nu), aux, skips, fulls);
        }
    }
}

/// Sweep one view; print per-method fold error + the view's min |Z| (the stripe stressor).
/// Returns the trap max error (the oracle-bug canary) so the caller can assert on it.
fn analyze(label: &str, cx_str: &str, cy_str: &str, octaves: u64, dc_ext: f64) -> f64 {
    let p = crate::precision_for_octaves(octaves);
    let cx = crate::parse_bf(cx_str).unwrap();
    let cy = crate::parse_bf(cy_str).unwrap();
    let z0 = BigFloat::from_f64(0.0, p);
    let max_iter = 6000u32;
    let (orbit, len) = reference_orbit(&z0, &z0, &cx, &cy, formula::MANDELBROT, max_iter, p);
    let cmag = mag(to_f64(&cx), to_f64(&cy));
    let bailout2 = 1.0e10f64;
    let dc_max = FloatExp::from_f64(dc_ext * 1.5);
    let aux_p = AuxAggParams {
        trap_type: crate::coloring::TrapType::Point,
        trap_place: crate::coloring::TrapPlace::DEFAULT,
        trap_in: None,
        outline: None,
        stripe_freq: FREQ,
        cmag,
        power: POWER,
        stripe_tail_alpha: 0.0,
        trap_tail: 0,
        shape: None,
    };
    let levels = build_bla_mandel(&orbit, dc_max, 1.0e-6, aux_p);

    // Phase-1 precompute check: every node's seeded+merged aggregate must equal a brute-force
    // over its landing range (catches a wrong seed index, a broken merge, or a mis-placed guard).
    for (l, level) in levels.iter().enumerate() {
        for (j, node) in level.iter().enumerate() {
            let start = (j as u32) << l;
            let (bt, bx, bs) = brute_node_agg(&orbit, start, node.span, cmag);
            let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(1.0) + 1e-12;
            assert!(close(bt, node.agg_trap), "{label}: l{l} j{j} trap {bt} vs {}", node.agg_trap);
            assert!(close(bx, node.agg_tia), "{label}: l{l} j{j} tia {bx} vs {}", node.agg_tia);
            assert!(close(bs, node.agg_stripe), "{label}: l{l} j{j} stripe {bs} vs {}", node.agg_stripe);
        }
    }

    // Min |Z| along the reference (how ill-conditioned stripe's arg gets here). Skip Z_0 = 0
    // (the trivial Mandelbrot critical point) — aux accumulates z_{k≥1}, not z_0.
    let min_z = orbit
        .iter()
        .take(len as usize)
        .skip(1)
        .map(|z| mag(z[0] as f64 + z[2] as f64, z[1] as f64 + z[3] as f64))
        .fold(f64::INFINITY, f64::min);

    let grid = 48u32;
    let (mut tmax, mut tsum) = (0.0f64, 0.0f64);
    let (mut smax, mut ssum) = (0.0f64, 0.0f64);
    let (mut xmax, mut xsum) = (0.0f64, 0.0f64);
    let (mut cnt, mut esc_mismatch, mut tot_skips, mut tot_full) = (0u32, 0u32, 0u64, 0u64);
    for i in 0..grid {
        for j in 0..grid {
            let dcx = -dc_ext + 2.0 * dc_ext * (i as f64) / ((grid - 1) as f64);
            let dcy = -dc_ext + 2.0 * dc_ext * (j as f64) / ((grid - 1) as f64);
            let (ee, ea) = run_exact(&orbit, (dcx, dcy), bailout2, max_iter, cmag);
            let (fe, fa, sk, fl) = run_folded(&orbit, &levels, (dcx, dcy), bailout2, max_iter, cmag);
            let (Some(ei), Some(fi)) = (ee, fe) else { continue };
            cnt += 1;
            tot_skips += sk as u64;
            tot_full += fl as u64;
            if (ei - fi).abs() > 0.5 {
                esc_mismatch += 1;
            }
            tmax = tmax.max((ea.trap - fa.trap).abs());
            tsum += (ea.trap - fa.trap).abs();
            smax = smax.max((ea.stripe_avg() - fa.stripe_avg()).abs());
            ssum += (ea.stripe_avg() - fa.stripe_avg()).abs();
            xmax = xmax.max((ea.tia_avg() - fa.tia_avg()).abs());
            xsum += (ea.tia_avg() - fa.tia_avg()).abs();
        }
    }
    let c = cnt.max(1) as f64;
    eprintln!("\n=== {label}: ref len {len}, min|Z| {min_z:.3e}, {cnt} escaping px, {esc_mismatch} escape mismatch ===");
    eprintln!("  BLA: {tot_skips} skips / {tot_full} full steps");
    eprintln!("  trap   : max {:.3e}  mean {:.3e}", tmax, tsum / c);
    eprintln!("  stripe : max {:.3e}  mean {:.3e}   (0..1)", smax, ssum / c);
    eprintln!("  TIA    : max {:.3e}  mean {:.3e}   (0..1)", xmax, xsum / c);
    assert!(tot_skips > 0, "{label}: BLA never skipped — oracle exercised no folds");
    tmax
}

#[test]
fn aux_bla_fold_error() {
    // The seahorse valley is a structured boundary point whose orbit spirals near 0 (low |Z|),
    // so it already exercises stripe's ill-conditioned regime. Two pixel extents (shallower =
    // larger δc = looser BLA) bracket how the fold error scales with the perturbation size.
    let mut trap_worst = 0.0f64;
    let sx = "-0.7436438870371587047521915061147707";
    let sy = "0.131825904205311970493132056385139";
    trap_worst = trap_worst.max(analyze("seahorse δc~2e-12", sx, sy, 40, 2.0e-12));
    trap_worst = trap_worst.max(analyze("seahorse δc~2e-6", sx, sy, 40, 2.0e-6));
    // Canary across all views: trap's fold is a min over ~identical values → tiny error;
    // a large value signals an oracle bug (indexing / seam), not a method verdict.
    assert!(
        trap_worst < 0.05,
        "trap fold error {trap_worst:.3e} too large — oracle bug, not a method verdict"
    );
}

/// The parallel BLA build (scoped-thread level fill) must be BYTE-IDENTICAL to the serial build.
/// A non-escaping interior point (`c = -0.5`) runs the orbit to `max_iter`, giving `nstep` well
/// above `BLA_PAR_THRESHOLD` so the parallel path actually engages; the same orbit is built with
/// the threshold forced to `usize::MAX` (serial) and `0` (parallel) and the two GPU-flattened
/// trees are compared bit-for-bit (`to_bits`, so an extended-range NaN dip marker compares equal).
#[test]
fn build_bla_parallel_matches_serial() {
    let p = crate::precision_for_octaves(4);
    let cx = crate::parse_bf("-0.5").unwrap();
    let cy = crate::parse_bf("0.0").unwrap();
    let z0 = BigFloat::from_f64(0.0, p);
    let max_iter = 40_000u32;
    let (orbit, _len) = reference_orbit(&z0, &z0, &cx, &cy, formula::MANDELBROT, max_iter, p);
    let nstep = orbit.len().saturating_sub(1);
    assert!(
        nstep > BLA_PAR_THRESHOLD,
        "orbit too short to exercise the parallel path: nstep={nstep} <= {BLA_PAR_THRESHOLD}"
    );
    let dc_max = FloatExp::from_f64(1.0e-6);
    let aux_p = AuxAggParams {
        trap_type: crate::coloring::TrapType::Point,
        trap_place: crate::coloring::TrapPlace::DEFAULT,
        trap_in: None,
        outline: None,
        stripe_freq: FREQ,
        cmag: mag(to_f64(&cx), to_f64(&cy)),
        power: POWER,
        stripe_tail_alpha: 0.0,
        trap_tail: 0,
        shape: None,
    };
    let serial = build_bla_mandel_impl(&orbit, dc_max, 1.0e-6, &aux_p, usize::MAX, 2);
    let parallel = build_bla_mandel_impl(&orbit, dc_max, 1.0e-6, &aux_p, 0, 2);
    let (gs, gp) = (bla_to_gpu(&serial), bla_to_gpu(&parallel));
    assert_eq!(gs.len(), gp.len(), "flattened node count differs (level/merge shape changed)");
    for (i, (a, b)) in gs.iter().zip(&gp).enumerate() {
        for lane in 0..4 {
            assert_eq!(
                a[lane].to_bits(),
                b[lane].to_bits(),
                "BLA node {i} lane {lane}: serial {} vs parallel {}",
                a[lane],
                b[lane]
            );
        }
    }
}

/// The aux fast-path (`apply_bla_aux`) must produce a buffer BYTE-IDENTICAL to a full rebuild.
/// Build the tree with coloring A, patch it to coloring B in place, and compare against a full
/// `build_bla_mandel` + `bla_to_gpu` with B — across ALL FOUR lanes, so it checks both that the
/// geometry lanes survived untouched and that every agg lane was regenerated exactly. A 20k-node
/// interior orbit crosses `BLA_PAR_THRESHOLD`, exercising the parallel agg fold too.
#[test]
fn apply_bla_aux_matches_full_rebuild() {
    let p = crate::precision_for_octaves(4);
    let cx = crate::parse_bf("-0.5").unwrap();
    let cy = crate::parse_bf("0.0").unwrap();
    let z0 = BigFloat::from_f64(0.0, p);
    let (orbit, _len) = reference_orbit(&z0, &z0, &cx, &cy, formula::MANDELBROT, 20_000, p);
    assert!(orbit.len().saturating_sub(1) > BLA_PAR_THRESHOLD, "orbit too short for the parallel path");
    let dc_max = FloatExp::from_f64(1.0e-6);
    let cmag = mag(to_f64(&cx), to_f64(&cy));
    // Coloring A: trap type 0 (|Z|), one stripe frequency.
    let aux_a = AuxAggParams {
        trap_type: crate::coloring::TrapType::Point,
        trap_place: crate::coloring::TrapPlace::DEFAULT,
        trap_in: None,
        outline: None,
        stripe_freq: 5.0,
        cmag,
        power: POWER,
        stripe_tail_alpha: 0.0,
        trap_tail: 0,
        shape: None,
    };
    let mut buf = bla_to_gpu(&build_bla_mandel(&orbit, dc_max, 1.0e-6, aux_a.clone()));
    // Change to coloring B (trap type 2 + a different frequency, the trap's tail on: the aged lanes)
    // via the fast path.
    let aux_b = AuxAggParams {
        trap_type: crate::coloring::TrapType::Circle,
        trap_place: crate::coloring::TrapPlace::DEFAULT,
        trap_in: None,
        outline: None,
        stripe_freq: 12.5,
        cmag,
        power: POWER,
        stripe_tail_alpha: 0.0,
        trap_tail: 64,
        shape: None,
    };
    apply_bla_aux(&mut buf, &orbit, aux_b.clone());
    // Ground truth: a full rebuild with B.
    let full_b = bla_to_gpu(&build_bla_mandel(&orbit, dc_max, 1.0e-6, aux_b.clone()));
    assert_eq!(buf.len(), full_b.len(), "node count differs");
    for (i, (a, b)) in buf.iter().zip(&full_b).enumerate() {
        for lane in 0..4 {
            assert_eq!(
                a[lane].to_bits(),
                b[lane].to_bits(),
                "vec4 {i} lane {lane}: patched {} vs full-rebuild {}",
                a[lane],
                b[lane]
            );
        }
    }
}

/// Not a correctness gate (that is `apply_bla_aux_matches_full_rebuild`) — a manual measurement of
/// the aux fast-path speedup on a large orbit. Run with:
///   cargo test -p fractadyne-core aux_regen_speedup -- --ignored --nocapture
#[test]
#[ignore = "timing measurement, run manually"]
fn aux_regen_speedup() {
    let p = crate::precision_for_octaves(4);
    let cx = crate::parse_bf("-0.5").unwrap();
    let cy = crate::parse_bf("0.0").unwrap();
    let z0 = BigFloat::from_f64(0.0, p);
    let (orbit, _len) = reference_orbit(&z0, &z0, &cx, &cy, formula::MANDELBROT, 500_000, p);
    let nstep = orbit.len().saturating_sub(1);
    let dc_max = FloatExp::from_f64(1.0e-6);
    let cmag = mag(to_f64(&cx), to_f64(&cy));
    let aux_a = AuxAggParams {
        trap_type: crate::coloring::TrapType::Point,
        trap_place: crate::coloring::TrapPlace::DEFAULT,
        trap_in: None,
        outline: None,
        stripe_freq: 5.0,
        cmag,
        power: POWER,
        stripe_tail_alpha: 0.0,
        trap_tail: 0,
        shape: None,
    };
    let aux_b = AuxAggParams {
        trap_type: crate::coloring::TrapType::Circle,
        trap_place: crate::coloring::TrapPlace::DEFAULT,
        trap_in: None,
        outline: None,
        stripe_freq: 12.5,
        cmag,
        power: POWER,
        stripe_tail_alpha: 0.0,
        trap_tail: 0,
        shape: None,
    };
    let mut base = bla_to_gpu(&build_bla_mandel(&orbit, dc_max, 1.0e-6, aux_a.clone()));
    let median = |mut v: Vec<f64>| {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[v.len() / 2]
    };
    let full = median(
        (0..5)
            .map(|_| {
                let t = std::time::Instant::now();
                let _ = bla_to_gpu(&build_bla_mandel(&orbit, dc_max, 1.0e-6, aux_b.clone()));
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect(),
    );
    let fast = median(
        (0..5)
            .map(|_| {
                let t = std::time::Instant::now();
                apply_bla_aux(&mut base, &orbit, aux_b.clone());
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect(),
    );
    eprintln!(
        "aux regen (nstep={nstep}): full rebuild {full:.1} ms → aux patch {fast:.1} ms  ({:.1}× faster)",
        full / fast
    );
    assert!(fast < full, "aux patch ({fast:.1} ms) should beat a full rebuild ({full:.1} ms)");
}

// The Misiurewicz finder must Newton-snap from a nearby seed onto the exact pre-periodic point.
#[test]
fn misiurewicz_solver_snaps_to_known_points() {
    // c = -2 is Misiurewicz (2,1): Z_1=-2, Z_2=2, Z_3=2 ⇒ Z_3=Z_2.
    let seed = [crate::parse_bf("-1.98").unwrap(), crate::parse_bf("0.01").unwrap()];
    let m = find_misiurewicz(&seed, 2, 1, SolveScale::here(0.0), 0).expect("M(2,1) near c=-2");
    assert!(
        (to_f64(&m.cx) + 2.0).abs() < 1e-12 && to_f64(&m.cy).abs() < 1e-12,
        "M(2,1) should be c=-2, got ({}, {})",
        to_f64(&m.cx),
        to_f64(&m.cy)
    );

    // The verified three-spar Misiurewicz (4,1) (see validation/misiurewicz-4-1.fdn).
    let seed = [crate::parse_bf("-0.10110").unwrap(), crate::parse_bf("0.95629").unwrap()];
    let m = find_misiurewicz(&seed, 4, 1, SolveScale::here(1.0e3f64.log2()), 0).expect("M(4,1) three-spar");
    assert!(
        (to_f64(&m.cx) - (-0.10109636384562216)).abs() < 1e-12
            && (to_f64(&m.cy) - 0.9562865108091415).abs() < 1e-12,
        "M(4,1) off: ({}, {})",
        to_f64(&m.cx),
        to_f64(&m.cy)
    );
}

/// A BLA node's trap aggregate over a step that LANDS on an orbit dip stored in extended range
/// (`pack_sample`, under `EXT_SAMPLE_THRESHOLD`) is the dip's own distance, not its lane sums read
/// as a point near (4, k): at the 9.3e78 minibrot every node over a dip dropped it, and the point
/// and cross traps read ~1e-10 where the orbit comes within ~1e-40 (2026-11-15).
#[test]
fn a_node_landing_on_an_extended_dip_keeps_its_trap_distance() {
    let dip = (3.0e-60, -4.0e-60);
    let orbit = vec![pack_sample(0.25, 0.5), pack_sample(dip.0, dip.1), pack_sample(0.25, 0.5)];
    assert!(orbit[1][0] == 0.0 && orbit[1][2].abs() >= 2.0, "the dip is stored extended");
    let want = (dip.0 * dip.0 + dip.1 * dip.1).sqrt(); // 5e-60
    let cross = dip.0.abs().min(dip.1.abs()); // 3e-60
    for (trap, expect) in [(crate::coloring::TrapType::Point, want), (crate::coloring::TrapType::Cross, cross)] {
        let aux = AuxAggParams { trap_type: trap, ..AuxAggParams::default() };
        let [t, _, _, _, _] = bla_level0_aux(0, &orbit, &aux);
        assert!((t / expect - 1.0).abs() < 1e-6, "{trap:?}: aux lane {t:e}, the dip is {expect:e}");
        let one = CFloatExp { re: FloatExp::from_f64(1.0), im: FloatExp::ZERO };
        let node = bla_level0_node(0, &orbit, 1e-6, &aux, one, 2);
        assert!((node.agg_trap / expect - 1.0).abs() < 1e-6, "{trap:?}: node {:e}, the dip is {expect:e}", node.agg_trap);
    }
}

/// A placed trap's aggregates (F4) measure from the placed trap, as the frame's `trap_dist` does:
/// a node's lane is the placed distance of the sample it lands on, both in the full tree and in
/// the aux-only rebuild a slider change takes, and a merged node keeps the nearer of its two.
#[test]
fn a_placed_traps_aggregates_measure_from_the_placed_trap() {
    use crate::coloring::{TrapPlace, TrapType};
    let orbit = vec![pack_sample(0.0, 0.0), pack_sample(0.25, 0.5), pack_sample(-0.6, 0.1), pack_sample(0.4, -0.3)];
    for (shape, raw) in [
        (TrapType::Circle, TrapPlace { center: [0.1, 0.4], rotation: 0.0, size: 0.3, phase: 0.0, ..TrapPlace::DEFAULT }),
        (TrapType::Cross, TrapPlace { center: [-0.2, 0.15], rotation: 35.0, size: 1.0, phase: 0.0, ..TrapPlace::DEFAULT }),
        (TrapType::Point, TrapPlace { center: [0.5, -0.25], rotation: 0.0, size: 1.0, phase: 0.0, ..TrapPlace::DEFAULT }),
        // The sine wave shifted along itself (user 2026-11-25): its lane measures the phased curve.
        (TrapType::Sine, TrapPlace { center: [0.05, -0.1], rotation: 20.0, size: 0.8, phase: 75.0, ..TrapPlace::DEFAULT }),
    ] {
        let place = raw.for_shape(shape);
        let aux = AuxAggParams { trap_type: shape, trap_place: place, ..AuxAggParams::default() };
        let want: Vec<f64> = (1..orbit.len()).map(|k| {
            let (x, y) = sample_xy(&orbit[k]);
            place.dist(shape, x, y)
        }).collect();
        let unplaced: Vec<f64> = (1..orbit.len()).map(|k| {
            let (x, y) = sample_xy(&orbit[k]);
            shape.unit_dist(x, y)
        }).collect();
        assert!(want.iter().zip(&unplaced).any(|(a, b)| (a - b).abs() > 1e-3), "{shape:?}: the placement must matter here");
        for (n, &w) in want.iter().enumerate() {
            let [t, _, _, _, _] = bla_level0_aux(n, &orbit, &aux);
            assert_eq!(t, w, "{shape:?}: node {n}");
        }
        let lanes = bla_aux_lanes(&orbit, aux.clone());
        let levels = build_bla_mandel(&orbit, FloatExp::from_f64(1.0e-12), 1.0e-6, aux);
        let gpu = bla_to_gpu(&levels);
        assert_eq!(gpu.len(), lanes.len() * BLA_NODE_VEC4S);
        for (i, l) in lanes.iter().enumerate() {
            assert_eq!(gpu[BLA_NODE_VEC4S * i + 3][1], l[0], "{shape:?}: the rebuild's trap lane matches the tree's at node {i}");
        }
        // The root spans every step: the nearest approach of the whole orbit.
        let nearest = want.iter().copied().fold(f64::INFINITY, f64::min) as f32;
        assert_eq!(lanes.last().unwrap()[0], nearest, "{shape:?}: the root keeps the nearest approach");
    }
}

/// The inside's own trap (`AuxAggParams::trap_in`): the nodes' fifth vec4 `.y` measures from it,
/// in the full tree and the aux-only rebuild alike, while the trap's own lane is untouched; with no
/// inside trap that lane repeats the trap's.
#[test]
fn the_inside_trap_has_its_own_aggregate_lane() {
    use crate::coloring::{TrapPlace, TrapType};
    let orbit = vec![pack_sample(0.0, 0.0), pack_sample(0.25, 0.5), pack_sample(-0.6, 0.1), pack_sample(0.4, -0.3)];
    let inside = (TrapType::Circle, TrapPlace { center: [0.1, 0.4], rotation: 0.0, size: 0.3, phase: 0.0, ..TrapPlace::DEFAULT });
    let plain = AuxAggParams { trap_type: TrapType::Cross, ..AuxAggParams::default() };
    let with_in = AuxAggParams { trap_in: Some(inside), ..plain.clone() };
    let want: Vec<f64> = (1..orbit.len()).map(|k| {
        let (x, y) = sample_xy(&orbit[k]);
        inside.1.dist(inside.0, x, y)
    }).collect();
    for (n, &w) in want.iter().enumerate() {
        let [t, _, _, _, tin] = bla_level0_aux(n, &orbit, &with_in);
        let [t0, _, _, _, tin0] = bla_level0_aux(n, &orbit, &plain);
        assert_eq!(tin, w, "node {n}: the inside's own distance");
        assert_eq!(t, t0, "node {n}: the trap's lane is the trap's, inside trap or not");
        assert_eq!(tin0, t0, "node {n}: with no inside trap the lane repeats the trap's");
    }
    let gpu = bla_to_gpu(&build_bla_mandel(&orbit, FloatExp::from_f64(1.0e-12), 1.0e-6, with_in.clone()));
    let lanes = bla_aux_lanes(&orbit, with_in.clone());
    assert_eq!(gpu.len(), lanes.len() * BLA_NODE_VEC4S);
    for (i, l) in lanes.iter().enumerate() {
        assert_eq!(gpu[BLA_NODE_VEC4S * i + 4][1], l[4], "node {i}: the rebuild's inside lane matches the tree's");
    }
    let nearest = want.iter().copied().fold(f64::INFINITY, f64::min) as f32;
    assert_eq!(lanes.last().unwrap()[4], nearest, "the root keeps the inside trap's nearest approach");
    // The aux-only patch writes the lane into a tree built without it.
    let mut patched = bla_to_gpu(&build_bla_mandel(&orbit, FloatExp::from_f64(1.0e-12), 1.0e-6, plain.clone()));
    apply_bla_aux(&mut patched, &orbit, with_in.clone());
    assert_eq!(patched, gpu, "patching the lanes gives the tree built with them");
}

/// The tail forgets a hit of 0, and one too near for f32, as it forgets any other: an orbit that sits
/// at 0.25 from the cross but for two early hits, one exactly on it and one 1e-30 away. By the end of
/// the orbit, 1,800 iterations on, a tail of 4 has forgotten both, in the trap's lane and the
/// inside's own, in the complex tree, the fold tree and the aux-only rebuild. With the tail off the
/// nearest is still the 0, and a hit of 0 eight iterations old is still the nearest with it on.
/// (2026-11-30: 0 grew to 0, so at two deep views every pixel read exactly 0 at every length.)
#[test]
fn the_trap_tail_forgets_a_hit_of_zero() {
    use crate::coloring::TrapType;
    let orbit_with = |hits: &[(usize, f32)]| -> Vec<[f32; 4]> {
        let mut o = vec![[0.5f32, 0.25, 0.0, 0.0]; 2_049];
        o[0] = [0.0; 4];
        for &(k, x) in hits {
            o[k] = [x, 0.5, 0.0, 0.0];
        }
        o
    };
    // The inside's own trap, a point exactly where the first hit is: its hits are 0 and 1e-30 too, and
    // the rest of the orbit is sqrt(0.5^2 + 0.25^2) from it.
    let inside = (TrapType::Point, crate::coloring::TrapPlace { center: [0.0, 0.5], ..crate::coloring::TrapPlace::DEFAULT });
    let lanes = |hits: &[(usize, f32)], tail: u32| -> Vec<[f64; 2]> {
        let orbit = orbit_with(hits);
        let aux = AuxAggParams {
            trap_type: TrapType::Cross,
            trap_in: Some(inside),
            trap_tail: tail,
            ..AuxAggParams::default()
        };
        let complex = build_bla_mandel(&orbit, FloatExp::from_f64(1e-9), 1.0e-6, aux.clone());
        let fold = super::bla_fold::build_bla_fold(&orbit, FloatExp::from_f64(1e-9), 1.0e-6, aux.clone(), formula::BURNING_SHIP);
        let root = |l: &[f32; 7]| [f64::from(l[5]), f64::from(l[6])];
        let (c, f) = (&complex.last().unwrap()[0], &fold.last().unwrap()[0]);
        vec![
            [c.agg_trap_aged, c.agg_trap_in_aged],
            [f.agg_trap_aged, f.agg_trap_in_aged],
            root(bla_aux_lanes(&orbit, aux).last().unwrap()),
        ]
    };
    let early = [(1usize, 0.0f32), (200, 1.0e-30)];
    for [trap, inside] in lanes(&early, 4) {
        assert!((trap - 0.25).abs() < 1e-6, "a tail of 4 forgets both hits: {trap}");
        assert!((inside - 0.3125f64.sqrt()).abs() < 1e-6, "the inside's own: {inside}");
    }
    for [trap, inside] in lanes(&early, 0) {
        assert_eq!((trap, inside), (0.0, 0.0), "with the tail off the nearest is the hit of 0");
    }
    for [trap, inside] in lanes(&[(2_040, 0.0)], 4) {
        assert!(trap < 1e-15 && inside < 1e-15, "a hit of 0 eight iterations old is still the nearest: {trap}, {inside}");
    }
}

/// The trap's tail (F4 part 5): every node's aged lanes, the trap's and the inside's own, are the
/// brute-force aged minimum over its landing range, each distance times 2^(its age at the range's
/// end / tail), in the complex tree, the fold tree and the aux-only rebuild alike; with the tail off
/// they repeat the plain minimum. A long orbit at the seahorse valley, so the merges age hits across
/// many levels (sabotage: merging without the age is caught at level 1).
#[test]
fn the_trap_tail_ages_every_hit_by_its_distance_from_the_end() {
    use crate::coloring::{trap_tail_age, trap_tail_factor, TrapPlace, TrapType};
    let p = crate::precision_for_octaves(4);
    let cx = crate::parse_bf("-0.7436438870371587").unwrap();
    let cy = crate::parse_bf("0.1318259042053119").unwrap();
    let z0 = BigFloat::from_f64(0.0, p);
    let (orbit, _len) = reference_orbit(&z0, &z0, &cx, &cy, formula::MANDELBROT, 3_000, p);
    assert!(orbit.len() > 2_000, "the orbit escaped early: {}", orbit.len());
    let inside = (TrapType::Circle, TrapPlace { center: [0.1, 0.4], size: 0.3, ..TrapPlace::DEFAULT });
    for tail in [0u32, 16, 256] {
        let aux = AuxAggParams { trap_type: TrapType::Cross, trap_in: Some(inside), trap_tail: tail, ..AuxAggParams::default() };
        let brute = |start: usize, span: usize| {
            let end = start + span;
            let (mut t, mut tin) = (f64::INFINITY, f64::INFINITY);
            for (k, sample) in (start + 1..=end).zip(&orbit[start + 1..=end]) {
                let (x, y) = sample_xy(sample);
                let age = trap_tail_factor(tail, (end - k) as u32);
                let d = aux_trap_dist(x, y, &aux);
                t = t.min(trap_tail_age(d, age));
                tin = tin.min(trap_tail_age(aux_trap_in_dist(x, y, &aux, d), age));
            }
            (t, tin)
        };
        let close = |a: f64, b: f64| (a - b).abs() <= 1e-12 * a.abs();
        let complex = build_bla_mandel(&orbit, FloatExp::from_f64(1e-9), 1.0e-6, aux.clone());
        for (l, level) in complex.iter().enumerate() {
            for (j, n) in level.iter().enumerate() {
                let (t, tin) = brute(j << l, n.span as usize);
                assert!(close(t, n.agg_trap_aged), "tail {tail}, level {l} node {j}: aged {} against {t}", n.agg_trap_aged);
                assert!(close(tin, n.agg_trap_in_aged), "tail {tail}, level {l} node {j}: inside aged {} against {tin}", n.agg_trap_in_aged);
                if tail == 0 {
                    assert_eq!((n.agg_trap_aged, n.agg_trap_in_aged), (n.agg_trap, n.agg_trap_in), "tail off: the plain minimum");
                }
            }
        }
        let fold = super::bla_fold::build_bla_fold(&orbit, FloatExp::from_f64(1e-9), 1.0e-6, aux.clone(), formula::BURNING_SHIP);
        for (l, level) in fold.iter().enumerate() {
            for (j, n) in level.iter().enumerate() {
                let (t, tin) = brute(j << l, n.span as usize);
                assert!(close(t, n.agg_trap_aged) && close(tin, n.agg_trap_in_aged), "tail {tail}, fold level {l} node {j}");
            }
        }
        // The aux-only rebuild writes the same lanes, and the patch the tree's.
        let gpu = bla_to_gpu(&complex);
        let lanes = bla_aux_lanes(&orbit, aux.clone());
        for (i, ln) in lanes.iter().enumerate() {
            assert_eq!([gpu[BLA_NODE_VEC4S * i + 4][2], gpu[BLA_NODE_VEC4S * i + 4][3]], [ln[5], ln[6]], "tail {tail}, node {i}");
        }
    }
}

/// With the stripe TAIL on, a node's window lane (`agg_window`) is the window-weighted sum of its landing range,
/// `W = Σ (1−α)^(span−1−i)·tᵢ`, and a skip folding it as `s ← (1−α)^span·s + α·W` lands exactly
/// where the recurrence `s ← (1−α)·s + α·t` run term by term does. The fold before took the
/// range's plain mean: 0.23 off every-iteration through BLA at 1e30× (tail 16, 2026-11-15). The
/// plain sum stays in `agg_stripe` (the series prefix still folds it), and the aux-only lanes
/// (`bla_aux_lanes`, the live patch) must agree with the full build.
#[test]
fn the_tail_lane_is_the_window_weighted_sum_and_folds_exactly() {
    let p = crate::precision_for_octaves(40);
    let cx = crate::parse_bf("-0.7436438870371587047521915061147707").unwrap();
    let cy = crate::parse_bf("0.131825904205311970493132056385139").unwrap();
    let z0 = BigFloat::from_f64(0.0, p);
    let (orbit, _) = reference_orbit(&z0, &z0, &cx, &cy, formula::MANDELBROT, 3000, p);
    let alpha = stripe_tail_alpha(true, 16);
    assert_eq!(alpha, 1.0 / 16.0);
    assert_eq!(stripe_tail_alpha(false, 16), 0.0);
    let aux_p = AuxAggParams {
        stripe_freq: FREQ,
        stripe_tail_alpha: alpha,
        ..AuxAggParams::default()
    };
    let levels = build_bla_mandel(&orbit, FloatExp::from_f64(1e-12), 1.0e-6, aux_p.clone());
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(1.0) + 1e-12;
    for (l, level) in levels.iter().enumerate() {
        for (j, node) in level.iter().enumerate() {
            let start = (j as u32) << l;
            let (mut w, mut plain, mut s) = (0.0f64, 0.0f64, 0.3f64);
            for k in (start + 1)..=(start + node.span) {
                let (zx, zy) = zval(&orbit, k);
                let t = stripe_term(zx, zy);
                w = (1.0 - alpha) * w + t;
                plain += t;
                s = (1.0 - alpha) * s + alpha * t;
            }
            assert!(
                close(w, node.agg_window),
                "l{l} j{j}: window lane {} vs window sum {w}",
                node.agg_window
            );
            assert!(
                close(plain, node.agg_stripe),
                "l{l} j{j}: stripe lane {} vs the plain sum {plain}",
                node.agg_stripe
            );
            // The fold from s = 0.3 against the recurrence run term by term from 0.3.
            let s0 = s;
            let folded = 0.3 * (1.0 - alpha).powi(node.span as i32) + alpha * node.agg_window;
            assert!(
                close(folded, s0),
                "l{l} j{j}: folded {folded} vs term by term {s0}"
            );
        }
    }
    // The live patch's lanes are the full build's.
    let lanes = bla_aux_lanes(&orbit, aux_p.clone());
    let flat: Vec<(f32, f32)> = levels
        .iter()
        .flat_map(|lv| {
            lv.iter()
                .map(|n| (n.agg_stripe as f32, n.agg_window as f32))
        })
        .collect();
    assert_eq!(lanes.len(), flat.len());
    for (i, (a, b)) in lanes.iter().zip(&flat).enumerate() {
        assert_eq!(
            (a[2], a[3]),
            *b,
            "node {i}: patched stripe/window lanes differ from the build"
        );
    }
    // And the GPU packing: five vec4s a node, the window in the fifth.
    let gpu = bla_to_gpu(&levels);
    assert_eq!(gpu.len(), flat.len() * BLA_NODE_VEC4S);
    assert_eq!(gpu[BLA_NODE_VEC4S + 4][0], flat[1].1);
    // Tail off: the plain sum, as before.
    let plain = build_bla_mandel(
        &orbit,
        FloatExp::from_f64(1e-12),
        1.0e-6,
        AuxAggParams {
            stripe_freq: FREQ,
            ..AuxAggParams::default()
        },
    );
    let top = plain.last().unwrap()[0];
    let sum: f64 = (1..=top.span)
        .map(|k| {
            let (x, y) = zval(&orbit, k);
            stripe_term(x, y)
        })
        .sum();
    assert!(
        close(sum, top.agg_stripe),
        "tail off: {} vs the plain sum {sum}",
        top.agg_stripe
    );
}

/// The orbit's shape in the stripe's two lanes (coloring plan F3): over a node's run they are the
/// reference's own shape sums, `Σ w·term` and `Σ w`, as `ShapeSum` takes them along the same
/// points, for every kind; and the lane-only patch from the stripe's lanes makes the very buffer a
/// build with the shape does.
#[test]
fn the_shape_lanes_are_the_reference_orbits_own_sums() {
    use crate::coloring::{ShapeKind, ShapeSum};
    let p = crate::precision_for_octaves(4);
    // Inside the period-2 bulb: the orbit hops around its cycle, so its steps never shrink and every
    // kind goes on counting to the end.
    let cx = crate::parse_bf("-1.0").unwrap();
    let cy = crate::parse_bf("0.05").unwrap();
    let z0 = BigFloat::from_f64(0.0, p);
    let (orbit, _len) = reference_orbit(&z0, &z0, &cx, &cy, formula::MANDELBROT, 5_000, p);
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1e-12);
    // Each kind over the whole orbit and over a tail of 64 (both lanes window-weighted alike).
    for (kind, tail) in ShapeKind::ALL
        .into_iter()
        .flat_map(|k| [(k, 0u32), (k, 64)])
    {
        let aux = AuxAggParams {
            shape: Some(kind),
            stripe_tail_alpha: stripe_tail_alpha(tail > 0, tail),
            ..AuxAggParams::default()
        };
        let levels = build_bla_mandel(&orbit, FloatExp::from_f64(1e-12), 1.0e-6, aux.clone());
        let top = levels.last().unwrap()[0];
        let (x0, y0) = zval(&orbit, 0);
        let mut s = ShapeSum::new(kind, [x0, y0]).with_tail(tail);
        for k in 1..=top.span {
            let (x, y) = zval(&orbit, k);
            s.step([x, y]);
        }
        assert!(s.weight > 10.0, "{kind:?} tail {tail}: weight {}", s.weight);
        assert!(
            near(s.sum, top.agg_stripe) && near(s.weight, top.agg_window),
            "{kind:?} tail {tail}: lanes {} {} against the orbit's sums {} {}",
            top.agg_stripe,
            top.agg_window,
            s.sum,
            s.weight
        );
        let bits = |g: &[[f32; 4]]| g.iter().map(|v| v.map(f32::to_bits)).collect::<Vec<_>>();
        let mut gpu = bla_to_gpu(&build_bla_mandel(
            &orbit,
            FloatExp::from_f64(1e-12),
            1.0e-6,
            AuxAggParams::default(),
        ));
        apply_bla_aux(&mut gpu, &orbit, aux);
        assert!(
            bits(&gpu) == bits(&bla_to_gpu(&levels)),
            "{kind:?} tail {tail}: the patched lanes are not the build's"
        );
    }
}

/// How far a series may skip for the orbit's shape (coloring plan F3, `shape_series_cap`): to the
/// last point every pixel 2^`log2_dc` from the reference stays within the level-0 BLA radius of it,
/// 2·eps·|Z|. Pixels in eight directions at that distance, iterated by perturbation in f64, keep to
/// the radius through the cap and reach it one step past; a wider view caps no later, no view asks
/// nothing, and `shape_series_holds` is `skip <= cap`.
#[test]
fn the_shape_series_cap_is_where_pixels_leave_the_bla_radius() {
    let p = crate::precision_for_octaves(4);
    let cx = crate::parse_bf("-0.7435").unwrap();
    let cy = crate::parse_bf("0.1315").unwrap();
    let z0 = BigFloat::from_f64(0.0, p);
    let (orbit, len) = reference_orbit(&z0, &z0, &cx, &cy, formula::MANDELBROT, 5_000, p);
    let orbit = &orbit[..len as usize];
    let eps = 1.0e-6;
    // The narrowest view whose cap falls inside the orbit (it escapes at 67).
    let inside = |l: f64| {
        let c = shape_series_cap(orbit, l, eps, 2);
        c > 10 && (c as usize) + 2 < orbit.len()
    };
    let log2_dc = (-60..=-10)
        .map(f64::from)
        .find(|&l| inside(l))
        .expect("a view whose cap falls inside the orbit");
    let cap = shape_series_cap(orbit, log2_dc, eps, 2);
    let dc = f64::exp2(log2_dc);
    let mut past = 0.0f64;
    for k in 0..8 {
        let a = std::f64::consts::FRAC_PI_4 * f64::from(k);
        let (cr, ci) = (dc * a.cos(), dc * a.sin());
        let (mut dr, mut di) = (0.0f64, 0.0f64);
        for n in 0..=cap as usize + 1 {
            let (zr, zi) = zval(orbit, n as u32);
            let ratio = dr.hypot(di) / (2.0 * eps * zr.hypot(zi));
            if n >= 1 && n <= cap as usize {
                assert!(
                    ratio <= 1.0,
                    "direction {k}: point {n} (cap {cap}) is {ratio} of the radius away"
                );
            }
            if n == cap as usize + 1 {
                past = past.max(ratio);
            }
            // δ_{n+1} = 2·Z·δ + δ² + δc
            let (nr, ni) = (
                2.0 * (zr * dr - zi * di) + dr * dr - di * di + cr,
                2.0 * (zr * di + zi * dr) + 2.0 * dr * di + ci,
            );
            (dr, di) = (nr, ni);
        }
    }
    assert!(past > 0.9, "one point past the cap {cap} the pixels are only {past} of the radius away: the cap is loose");
    assert!(
        shape_series_cap(orbit, log2_dc + 8.0, eps, 2) <= cap,
        "a wider view caps later"
    );
    assert_eq!(
        shape_series_cap(orbit, f64::NEG_INFINITY, eps, 2),
        orbit.len() as u32,
        "no view, no cap"
    );
    for skip in [0, 1, cap / 2, cap - 1, cap, cap + 1, cap + 50] {
        assert_eq!(
            shape_series_holds(orbit, skip, log2_dc, eps, 2),
            skip <= cap,
            "skip {skip} against the cap {cap}"
        );
    }
}
