use super::*;
use fractadyne_core::formula as f;
use fractadyne_core::ir::{builtin_step, Builder, IrError, Val};

fn single(prog: Program) -> Formula {
    Formula::single(prog)
}

fn unary(op: fn(Val) -> Op) -> Formula {
    let mut b = Builder::new();
    let z = b.push(Op::Z);
    let v = b.push(op(z));
    let c = b.push(Op::C);
    let out = b.push(Op::Add(v, c));
    single(b.finish(out).unwrap())
}

#[test]
fn the_fixed_module_has_each_slot_marker_once_as_a_comment() {
    for m in SLOTS.iter().flat_map(|(b, e)| [*b, *e]) {
        assert_eq!(fixed().matches(m).count(), 1, "{m}");
        let (s, e) = marker_line(fixed(), m).unwrap();
        assert!(fixed()[s..e].trim_start().starts_with("//"), "{m} must sit on a comment line");
    }
    // And the fixed module itself still validates (the markers are comments; nothing else moved).
    validate(fixed()).unwrap();
}

#[test]
fn every_built_in_step_generates_a_valid_module_with_its_own_floatexp_paths() {
    let region = |b, e| {
        let (s0, _) = marker_line(fixed(), b).unwrap();
        let (_, s1) = marker_line(fixed(), e).unwrap();
        &fixed()[s0..s1]
    };
    let fe = region(FE_BEGIN, FE_END);
    assert!(fe.len() > 10_000, "the replaced region should be the fixed floatexp path ({} bytes)", fe.len());
    assert!(fe.contains("Floatexp perturbation (mode 2)"), "the replaced region is not the floatexp path");
    let chunk_fe = region(CHUNK_FE_BEGIN, CHUNK_FE_END);
    assert!(chunk_fe.contains("fn chunk_fe_at(") && chunk_fe.contains("Series-approximation seeding"));
    assert!(chunk_fe.contains("STEP-BOUNDED PASSES") && chunk_fe.trim_end().ends_with("CUSTOM_CHUNK_FE_END"));
    let mut built = 0;
    for id in 0..f::COUNT {
        let shader = build(&single(builtin_step(id).unwrap()), &[]).unwrap_or_else(|e| panic!("formula {id}: {e}"));
        let s = &shader.source;
        assert!(s.contains("var zn: Cdf = custom_tame(custom_step(z, c, zprev, iter));"));
        // The direct, df32 and floatexp smooth values, clamped.
        assert_eq!(s.matches("let smit = max(f32(iter) + 1.0 - nu, 0.0);").count(), 4, "every smooth value clamped");
        // And the resumable chunk passes: the direct step (z_{n-1} carried in the derivative's
        // slot), their smooth values, perturbed steps and rebases, and the resolve's DE.
        assert!(s.contains("let zn = custom_tame(custom_step(z, c, zp, iter));"), "the chunk pass's direct step");
        assert_eq!(s.matches("max(f32(iter) + 1.0 - nu, 0.0);").count(), 6, "all six smooth values clamped");
        assert_eq!(s.matches("dz = custom_tame(custom_pstep(z, dz, dc, iter));").count(), 2, "both mode-0 step slots, tamed");
        // Mode 2: the generated floatexp step (and the df32 tail's df32 one), in both passes.
        assert_eq!(s.matches("dz = custom_tame_fe(custom_fstep(Z, dz, dc, iter));").count(), 2, "both mode-2 slots");
        assert_eq!(s.matches("custom_tame(custom_pstep(Z, fe_to_cdf(dz), tail_dc(dc), iter))").count(), 2, "both tails");
        // A dip sample (stored extended-range) takes the all-floatexp step in both (GitHub #5).
        assert_eq!(
            s.matches("dz = custom_tame_fe(custom_fxstep(orbit_fe(r_ref), dz, dc, iter));").count(),
            2,
            "both mode-2 slots step a dip in floatexp"
        );
        assert_eq!(
            s.matches("if (orbit_is_ext(r_ref) || (all(r_ref == vec4<f32>(0.0)) && dz.e < CUSTOM_FX_DZ_E)) {").count(),
            2,
            "both mode-2 slots test for a dip and for the reference's zero under a tiny δz"
        );
        assert_eq!(s.matches("const CUSTOM_FX_DZ_E: i32 = -100;").count(), 1);
        assert_eq!(s.matches("let base = iter % CUSTOM_PHASES;").count(), 4, "all four rebases phase-aligned");
        assert!(s.contains("dz = cset(df_sub(z_full_re, r0.re), df_sub(z_full_im, r0.im));"), "the chunk rebase's names");
        assert!(s.contains("    let nrm = vec2<f32>(0.0, 0.0);\n    let de = 1.0e30;\n"), "the resolve's no-DE values");
        assert!(!s.contains("let de = de_log2(mag2, d, sm.w);"), "the resolve's DE survived");
        assert!(!s.contains(fe), "formula {id}: the fixed floatexp path is still present");
        assert!(!s.contains(chunk_fe), "formula {id}: the fixed floatexp chunk pass is still present");
        assert_eq!(s.matches("fn chunk_fe_at(").count(), 1, "formula {id}: one floatexp chunk body");
        assert_eq!(s.matches("fn fs_iterate_chunk_fe(").count(), 1, "formula {id}: one floatexp chunk entry point");
        assert!(SLOTS.iter().all(|(b, e)| !s.contains(b) && !s.contains(e)), "a marker survived");
        assert!(s.contains("fn fs_iterate(") && s.contains("fn vs_split_tiles("));
        assert_eq!(shader.precision, Precision::Df32, "formula {id}");
        // Every step but Phoenix's is perturbable (it reads z_prev); Newton's divides, which has
        // a perturbed form.
        assert_eq!(shader.perturbation.is_ok(), id != f::PHOENIX, "formula {id}: {:?}", shader.perturbation);
        assert_eq!(s.contains("fn custom_pphase0("), id != f::PHOENIX);
        assert_eq!(s.contains("fn custom_fphase0("), id != f::PHOENIX);
        assert_eq!(s.contains("fn custom_fxphase0("), id != f::PHOENIX);
        built += 1;
    }
    // The ten older families and the fifteen power families (design/power-families.md).
    assert_eq!(built, 25);
}

#[test]
fn generated_built_in_steps_are_the_built_in_helper_calls() {
    // Mandelbrot: the fixed module's `zn = c_sqr(z); ... zn = c_add(zn, c);`.
    let s = build(&single(builtin_step(f::MANDELBROT).unwrap()), &[]).unwrap().source;
    assert!(s.contains(
        "fn custom_phase0(z: Cdf, c: Cdf, zp: Cdf) -> Cdf {\n    let v0 = z;\n    let v1 = c_sqr(v0);\n    \
         let v2 = c;\n    let v3 = c_add(v1, v2);\n    return v3;\n}"
    ));
    // Multibrot 3: `c_mul(c_sqr(z), z)`.
    let s = build(&single(builtin_step(f::MULTIBROT3).unwrap()), &[]).unwrap().source;
    assert!(s.contains("let v1 = c_sqr(v0);\n    let v2 = c_mul(v1, v0);"));
    // Phoenix's `0.5` is exact in f32, so it scales with `df_mul_f32` as the built-in does.
    let s = build(&single(builtin_step(f::PHOENIX).unwrap()), &[]).unwrap().source;
    assert!(s.contains("c_scale(v4, 0.5)"));
}

#[test]
fn powers_hybrids_parameters_and_functions_generate_valid_modules() {
    // z^7 + c: the square-and-multiply chain.
    let mut b = Builder::new();
    let z = b.push(Op::Z);
    let p = b.push(Op::PowI(z, 7));
    let c = b.push(Op::C);
    let out = b.push(Op::Add(p, c));
    let s = build(&single(b.finish(out).unwrap()), &[]).unwrap();
    assert!(s.source.contains("let v1_0 = c_mul(c_sqr(v0), v0);"));
    assert!(s.source.contains("let v1_1 = c_mul(c_sqr(v1_0), v0);"));
    assert_eq!(s.power, 7.0);

    // A three-phase hybrid: a switch over the iteration.
    let hybrid = Formula::new([f::MANDELBROT, f::BURNING_SHIP, f::MULTIBROT3].iter().map(|&id| builtin_step(id).unwrap()).collect()).unwrap();
    let s = build(&hybrid, &[]).unwrap();
    assert!(s.source.contains("switch (iter % 3u)") && s.source.contains("default: { return custom_phase2(z, c, zp); }"));
    assert!((s.power - 12f32.cbrt()).abs() < 1e-6);

    // z² + p0·z + c, its parameter read from the uniform as df32, whatever the value.
    let mut b = Builder::new();
    let z = b.push(Op::Z);
    let s2 = b.push(Op::Sqr(z));
    let k = b.push(Op::Param(0));
    let kz = b.push(Op::Mul(k, z));
    let t = b.push(Op::Add(s2, kz));
    let c = b.push(Op::C);
    let out = b.push(Op::Add(t, c));
    let formula = single(b.finish(out).unwrap());
    assert!(matches!(build(&formula, &[]), Err(CustomError::Ir(IrError::MissingParam { index: 0, supplied: 0 }))));
    let s = build(&formula, &[(0.1, -0.25)]).unwrap();
    assert!(s.source.contains("= cset(iu.cparam[0].xy, iu.cparam[0].zw);"));
    assert_eq!(s.params[0], [0.1, (0.1 - 0.1f32 as f64) as f32, -0.25, 0.0]);
    assert_eq!(s.params[1..], [[0.0; 4]; PARAMS - 1]);

    // Every elementary function and a complex power: valid, and the f32 tier.
    for (name, op) in [
        ("exp", (|v| Op::Func(Func::Exp, v)) as fn(Val) -> Op),
        ("log", |v| Op::Func(Func::Log, v)),
        ("sqrt", |v| Op::Func(Func::Sqrt, v)),
        ("sin", |v| Op::Func(Func::Sin, v)),
        ("cos", |v| Op::Func(Func::Cos, v)),
        ("tan", |v| Op::Func(Func::Tan, v)),
        ("sinh", |v| Op::Func(Func::Sinh, v)),
        ("cosh", |v| Op::Func(Func::Cosh, v)),
        ("tanh", |v| Op::Func(Func::Tanh, v)),
    ] {
        let s = build(&unary(op), &[]).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(s.precision, Precision::F32, "{name}");
        assert!(s.source.contains(&format!("cf_{name}(v0)")), "{name}");
        // Every function has a perturbed form, carried through the small-argument helpers.
        assert!(s.perturbation.is_ok(), "{name}: {:?}", s.perturbation);
        let small = [
            "cf_sin_small(", "cf_sinh_small(", "cf_expm1(", "cf_tanh_diff(", "cf_tan_diff(", "cf_log_diff(", "cf_sqrt_diff(",
        ];
        let pstep = &s.source[s.source.find("fn custom_pphase0(").expect("a perturbed step")..];
        assert!(small.iter().any(|h| pstep.contains(h)), "{name}: no small-argument helper in its perturbed step");
    }
    // The shader's tanh_diff branches where the interpreter's does.
    let split = format!("if (abs(p.re.x) >= {:?}) {{", fractadyne_core::ir::TANH_DIFF_SPLIT as f32);
    assert!(F32_HELPERS.contains(&split), "cf_tanh_diff's split is not TANH_DIFF_SPLIT ({split})");
    let mut b = Builder::new();
    let z = b.push(Op::Z);
    let w = b.push(Op::Const(2.5, 0.5));
    let p = b.push(Op::Pow(z, w));
    let s = build(&single(b.finish(p).unwrap()), &[]).unwrap();
    assert_eq!(s.precision, Precision::F32);
    assert_eq!(s.power, 2.0, "no power law: smooth coloring falls back to 2");

    // Everything else in the op set, in one program.
    let mut b = Builder::new();
    let z = b.push(Op::Z);
    let n = b.push(Op::Neg(z));
    let cj = b.push(Op::Conj(n));
    let ar = b.push(Op::AbsRe(cj));
    let ai = b.push(Op::AbsIm(ar));
    let re = b.push(Op::Re(ai));
    let im = b.push(Op::Im(ai));
    let nm = b.push(Op::Norm(z));
    let sc = b.push(Op::Scale(re, 0.1));
    let d = b.push(Op::Div(sc, nm));
    let s1 = b.push(Op::Sub(d, im));
    let c = b.push(Op::C);
    let out = b.push(Op::Add(s1, c));
    let s = build(&single(b.finish(out).unwrap()), &[]).unwrap();
    assert!(s.source.contains("df_mul(v5.re, vec2<f32>(0.1,"), "an inexact f32 scale uses df_mul");
    assert_eq!(s.precision, Precision::Df32);
}

/// A formula that reads p1 and p3 (and not p2), as `z = z^2 + p1*z + p3`.
fn reads_p1_and_p3() -> Formula {
    let mut b = Builder::new();
    let z = b.push(Op::Z);
    let s = b.push(Op::Sqr(z));
    let (p1, p3) = (b.push(Op::Param(0)), b.push(Op::Param(2)));
    let pz = b.push(Op::Mul(p1, z));
    let t = b.push(Op::Add(s, pz));
    let out = b.push(Op::Add(t, p3));
    single(b.finish(out).unwrap())
}

#[test]
fn another_value_is_the_same_module_and_another_picture() {
    let f = reads_p1_and_p3();
    let a = build(&f, &[(0.5, 0.0), (9.0, 9.0), (1.0, -2.0)]).unwrap();
    assert_eq!(a.params[0], [0.5, 0.0, 0.0, 0.0]);
    assert_eq!(a.params[2], [1.0, 0.0, -2.0, 0.0]);
    // Each number on its own: a new picture from the same module, as building it afresh makes it.
    let mut pictures = vec![a.picture];
    for values in [
        [(0.25, 0.0), (9.0, 9.0), (1.0, -2.0)],
        [(0.5, 1.0e-30), (9.0, 9.0), (1.0, -2.0)],
        [(0.5 + 1.0e-12, 0.0), (9.0, 9.0), (1.0, -2.0)],
        [(0.5, 0.0), (9.0, 9.0), (1.5, -2.0)],
        [(0.5, 0.0), (9.0, 9.0), (1.0, 2.0)],
        [(1.0, -2.0), (9.0, 9.0), (0.5, 0.0)],
    ] {
        let b = a.with_params(&values).unwrap();
        let fresh = build(&f, &values).unwrap();
        assert!(Arc::ptr_eq(&a.source, &b.source), "{values:?}: the module is shared, not made again");
        assert_eq!((b.key, &*fresh.source), (a.key, &*a.source), "{values:?}");
        assert_eq!((b.picture, b.params), (fresh.picture, fresh.params), "{values:?}");
        assert!(!pictures.contains(&b.picture), "{values:?} drew the picture of other values");
        pictures.push(b.picture);
    }
    assert_eq!([0, 1, 2, 3, PARAMS].map(|i| a.reads(i)), [true, false, true, false, false]);
    // One the formula does not read is no part of the picture, whatever it is.
    let unread = a.with_params(&[(0.5, 0.0), (-1.0e300, 3.0), (1.0, -2.0), (7.0, 7.0)]).unwrap();
    assert_eq!((unread.picture, unread.params), (a.picture, a.params));
    // Another formula with the same values is another picture too.
    let other = build(&single(builtin_step(f::MANDELBROT).unwrap()), &[]).unwrap();
    assert!(other.key != a.key && other.picture != a.picture);
    assert_eq!(uniform_params(None), [[0.0; 4]; PARAMS]);
    assert_eq!(uniform_params(Some(&a)), a.params);
}

#[test]
fn a_value_that_does_not_fit_is_refused_and_so_is_a_missing_one() {
    let f = reads_p1_and_p3();
    let a = build(&f, &[(0.0, 0.0); 3]).unwrap();
    assert!(matches!(a.with_params(&[(0.0, 0.0); 2]), Err(CustomError::Ir(IrError::MissingParam { index: 2, supplied: 2 }))));
    assert!(matches!(a.with_params(&[(0.0, 1.0e39), (0.0, 0.0), (0.0, 0.0)]), Err(CustomError::OutOfRange(v)) if v == 1.0e39));
    assert!(matches!(a.with_params(&[(0.0, 0.0), (0.0, 0.0), (f64::NAN, 0.0)]), Err(CustomError::OutOfRange(_))));
    // More than the uniform holds.
    let mut b = Builder::new();
    let k = b.push(Op::Param(PARAMS as u16));
    let z = b.push(Op::Z);
    let out = b.push(Op::Add(z, k));
    assert!(matches!(build(&single(b.finish(out).unwrap()), &[(0.0, 0.0); PARAMS + 1]), Err(CustomError::Invalid(_))));
}

#[test]
fn constants_outside_f32_range_are_refused() {
    let mut b = Builder::new();
    let z = b.push(Op::Z);
    let k = b.push(Op::Const(1.0e300, 0.0));
    let out = b.push(Op::Add(z, k));
    assert_eq!(build(&single(b.finish(out).unwrap()), &[]).map(|s| s.key), Err(CustomError::OutOfRange(1.0e300)));
}

#[test]
fn the_cpu_tame_mirrors_the_shader_rules() {
    let t = TAME as f64;
    assert_eq!(tame_f64((5.0, -6.0)), (5.0, -6.0), "ordinary values pass through");
    assert_eq!(tame_f64((1.0e20, -3.0)), (t, -3.0), "only the overflowing part is clamped");
    assert_eq!(tame_f64((-f64::INFINITY, 1.0e30)), (-t, t), "infinities keep their sign");
    // NaN is an overflowed component (∞ − ∞ in a df32 add, on a compiler that keeps the two-sum):
    // as big as ∞, with no sign to keep.
    assert_eq!(tame_f64((f64::NAN, -1.0e16)), (t, -t), "NaN overflowed: +TAME");
    assert_eq!(tame_f64((f64::NAN, 3.0)), (t, 3.0), "NaN beside an ordinary part");
    assert_eq!(tame_f64((f64::NAN, f64::NAN)), (t, t), "all NaN: |z| as both parts overflowed");
    // The shader source carries the same threshold, as bits.
    let s = build(&single(builtin_step(f::MANDELBROT).unwrap()), &[]).unwrap().source;
    assert!(s.contains(&format!("{:#x}u", TAME.to_bits())));
}

/// The estimate must over-price every measured built-in (direct factors from
/// validation/calibration/ceilings.toml, RTX 3080): a guard against device loss may err only high.
#[test]
fn the_cost_estimate_over_prices_every_measured_built_in() {
    let measured = [
        (f::MANDELBROT, 1.00),
        (f::MULTIBROT3, 1.27),
        (f::MULTIBROT4, 1.54),
        (f::MULTIBROT5, 1.77),
        (f::TRICORN, 0.86),
        (f::BURNING_SHIP, 0.81),
        (f::CELTIC, 0.87),
        (f::BUFFALO, 0.94),
        (f::PHOENIX, 1.24),
    ];
    for (id, direct) in measured {
        let est = cost_factor(&single(builtin_step(id).unwrap()));
        assert!(est >= direct * 1.15, "formula {id}: estimate {est:.2} vs measured {direct}");
        assert!(est <= direct * 3.5, "formula {id}: estimate {est:.2} is uselessly high vs {direct}");
    }
    // A dearer formula prices dearer.
    let deep = |src_ops: u32| {
        let mut b = Builder::new();
        let z = b.push(Op::Z);
        let p = b.push(Op::PowI(z, src_ops));
        let c = b.push(Op::C);
        let out = b.push(Op::Add(p, c));
        cost_factor(&single(b.finish(out).unwrap()))
    };
    assert!(deep(9) > deep(3));
}

/// The floatexp step keeps every perturbation in floatexp: each rule lands on its floatexp form,
/// and df32 appears only for reference-side and full-size values.
#[test]
fn the_floatexp_step_keeps_the_perturbations_in_floatexp() {
    let fphase = |formula: &Formula| {
        let s = build(formula, &[]).unwrap().source;
        let at = s.find("fn custom_fphase0(").expect("a floatexp step");
        let end = at + s[at..].find("\n}\n").expect("its end");
        s[at..end].to_string()
    };
    let parse = |src: &str| fractadyne_core::ir::parse::parse(src).unwrap();
    // Mandelbrot: P(z² + c) = (2Z + δz)·δz + δc. The full-size 2Z + δz is the one df32 value built
    // from a perturbation; the product and the sum stay floatexp, and so does the result. The
    // product takes it as `c_add_lo` forms it, with 2Z scaled limb by limb, so Z's low word is
    // still in it (GitHub #5): `c_scale` and `c_add` round to f32 on the GPU.
    let m = fphase(&single(builtin_step(f::MANDELBROT).unwrap()));
    assert!(m.contains("fe_mul_cdf(v1, c_add_lo(cset(v0.re * 2.0, v0.im * 2.0), fe_to_cdf(v1)))"), "{m}");
    assert!(m.contains("fe_add("), "{m}");
    assert!(!m.contains("fe_from_cdf("), "a floatexp result, not a collapsed one: {m}");
    // Each fold and function on its floatexp form.
    for (formula, helper) in [
        (single(builtin_step(f::BURNING_SHIP).unwrap()), "sf_diffabs("),
        (parse("sin(z) + c"), "fe_sin_small("),
        (parse("sinh(z) + c"), "fe_sinh_small("),
        (parse("exp(z) + c"), "fe_expm1("),
        (parse("tanh(z) + c"), "fe_tanh_diff("),
        (parse("tan(z) + c"), "fe_tan_diff("),
        (parse("z^2 + c/(z + 2)"), "fe_div_cdf("),
        (parse("log(z*z + 1) + c"), "fe_log_diff("),
        (parse("sqrt(z) + c"), "fe_sqrt_diff("),
        (parse("z^2.5 + c"), "fe_pow_diff("),
        (parse("(z + 1)^(0.5, 0.25) + c"), "fe_pow_diff("),
    ] {
        let p = fphase(&formula);
        assert!(p.contains(helper), "{helper} missing: {p}");
        assert!(!p.contains("fe_from_cdf(v"), "a perturbation collapsed and re-expanded: {p}");
    }
    // A non-perturbable formula (a power whose exponent varies) still gets the (never dispatched)
    // stub the mode-2 loop calls.
    let s = build(&parse("z^c + c"), &[]).unwrap().source;
    assert!(s.contains("fn custom_fstep(z: Cdf, dz: Fe, dc: Fe, iter: u32) -> Fe { return dz; }"));
    assert!(s.contains("fn custom_fxstep(z: Fe, dz: Fe, dc: Fe, iter: u32) -> Fe { return dz; }"));
}

/// GitHub #5: the step a DIP sample takes (`custom_fxstep`, a reference value below f32's range)
/// keeps every value in floatexp — the reference's own `Z` too, which the df32 forms read as 0 —
/// and computes only what has no floatexp form (a function of a reference value) in df32.
#[test]
fn the_dip_step_keeps_the_reference_value_in_floatexp() {
    let fxphase = |formula: &Formula| {
        let s = build(formula, &[]).unwrap().source;
        let at = s.find("fn custom_fxphase0(").expect("a dip step");
        let end = at + s[at..].find("\n}\n").expect("its end");
        s[at..end].to_string()
    };
    let parse = |src: &str| fractadyne_core::ir::parse::parse(src).unwrap();
    // Mandelbrot: (2Z + δz)·δz + δc, all floatexp. No value is collapsed to df32 (that is what
    // zeroed the 2Z·δz term), and the reference's c comes in widened.
    let m = fxphase(&single(builtin_step(f::MANDELBROT).unwrap()));
    assert!(m.starts_with("fn custom_fxphase0(z: Fe, c: Cdf, dz: Fe, dc: Fe) -> Fe {"), "{m}");
    assert!(!m.contains("fe_to_cdf("), "a value collapsed to df32: {m}");
    assert!(!m.contains("fe_mul_cdf("), "a df32 factor: {m}");
    assert!(m.contains("fe_mul(") && m.contains("fe_add("), "{m}");
    // The folds on their scalar-floatexp forms, with the reference side in floatexp too.
    let b = fxphase(&single(builtin_step(f::BURNING_SHIP).unwrap()));
    assert!(b.contains("sf_diffabs(sf_re(v") || b.contains("sf_diffabs(sf_im(v"), "{b}");
    assert!(!b.contains("sf_from_df("), "{b}");
    // A function of the reference value has no floatexp form: df32, widened back.
    let s = fxphase(&parse("sin(z) + c"));
    assert!(s.contains("fe_sin_small(") && s.contains("fe_from_cdf(cf_"), "{s}");
}

/// Fractint's sections generate valid modules: the init section before the loop, persistent
/// variables as per-pixel globals, the formula's own bailout in place of the escape test, and
/// comparisons and `if` blocks. Such a formula is neither perturbable nor resumable; a formula
/// without sections keeps the escape test and has no init.
#[test]
fn fractint_sections_generate_valid_modules() {
    let parse = |src: &str| fractadyne_core::ir::parse::parse(src).unwrap_or_else(|e| panic!("{src:?}: {e}"));
    let cases = [
        // The own test's stop: settled (inside, its lanes written) or escaped (design/custom-formulas.md §12).
        ("z = 0.5:\n z = c*z*(1 - z)\n |z| <= 100", ["fn custom_init(", "z = custom_init(z, c);", "cv_settled = true; } else { escaped = true; }"]),
        ("z = pixel, z1 = pixel:\n t = z\n z = sqr(z) + z1 + pixel\n z1 = t\n |z| <= 4", ["var<private> cv0: Cdf;", "cv0 = v", "cv_go = v"]),
        ("z = pixel:\n if (real(z) >= 0)\n  z = (z - 1)*p1\n else\n  z = (z + 1)*p1\n endif\n |z| <= 4", ["cf_select(", "cf_cmp(df_order(", "cv_go"]),
        ("z = sqr((z^2 + c - 1)/(2*z + c - 2))\n |z| <= 100 && |z - 1| > 0.000001", ["cf_bool(", "cf_cmp(", "cv_go"]),
        // `maxit` reads the uniform; the rounding functions round df32 part by part.
        (
            "z = pixel, iter = 0:\n iter = iter + 1\n z = sqr(z) + pixel\n if (iter == maxit)\n  z = floor(z*8)/8 + ceil(z) + trunc(z) + round(z)\n endif\n |z| <= 4",
            ["df_from_u32(iu.max_iter)", "df_round(", "cv_go"],
        ),
    ];
    for (src, want) in cases {
        let s = build(&parse(src), &[(0.5, 0.0)]).unwrap_or_else(|e| panic!("{src:?}: {e}"));
        for w in want {
            assert!(s.source.contains(w), "{src:?}: no {w:?}");
        }
        assert!(!s.resumable && s.perturbation.is_err(), "{src:?}");
    }
    // Without sections, rounding and `maxit` resume across passes (z is all the state) but do not
    // perturb.
    for src in ["round(z^2 + c)", "z^2 + c*maxit/1000"] {
        let s = build(&parse(src), &[]).unwrap_or_else(|e| panic!("{src:?}: {e}"));
        assert!(s.resumable && s.perturbation.is_err(), "{src:?}");
    }
    let plain = build(&parse("z^2 + c"), &[]).unwrap();
    assert!(plain.resumable && plain.perturbation.is_ok());
    assert!(!plain.source.contains("custom_init") && !plain.source.contains("cv_go"));
    assert!(plain
        .source
        .contains("if (dot(zf, zf) > bail2) { escaped = true; break; }"));
    assert!(
        !plain.settles && !plain.source.contains("custom_settled"),
        "no test of its own: nothing settles"
    );
}

/// A formula with a test of its own settles (design/custom-formulas.md §12): its module writes a
/// settled orbit's lanes, and the one built with its derivative ([`build_settled`]) keeps the
/// derivative's change for the distance; one without a test, or whose iterate has no complex
/// derivative, has no such module.
#[test]
fn a_formula_that_settles_writes_its_basins_lanes() {
    let parse = |src: &str| {
        fractadyne_core::ir::parse::parse(src).unwrap_or_else(|e| panic!("{src:?}: {e}"))
    };
    let newton = parse("w = z\nz = z - (z^3 - 1)/(3*z^2)\n|z - w| > 0.000000001");
    let plain = build(&newton, &[]).unwrap();
    assert!(plain.settles && !plain.distance);
    for w in [
        "fn custom_settled(",
        "cv_settled = true;",
        "aux_out = custom_settled(",
        "aux_out = vec4<f32>(0.0, 1.0e30, -1.0, 0.0);",
    ] {
        assert!(plain.source.contains(w), "no {w:?}");
    }
    assert!(
        !plain.source.contains("cv_k_ddz = cdf_f32(c_sub(cv"),
        "no derivative: no distance"
    );
    for julia in [false, true] {
        let derived = build_settled(&newton, &[], julia)
            .unwrap()
            .expect("Newton's step has a derivative");
        assert!(derived.settles && derived.distance);
        assert!(
            derived.source.contains("cv_k_ddz = cdf_f32(c_sub(cv"),
            "julia {julia}"
        );
    }
    assert!(
        build_settled(&parse("z^2 + c"), &[], false)
            .unwrap()
            .is_none(),
        "no test of its own"
    );
    assert!(
        build_settled(
            &parse("w = z\nz = conj(z)^2 + c\n|z - w| > 0.000001"),
            &[],
            false
        )
        .unwrap()
        .is_none(),
        "no complex derivative"
    );
}

#[test]
fn the_key_follows_the_source() {
    let m = build(&single(builtin_step(f::MANDELBROT).unwrap()), &[]).unwrap();
    let again = build(&single(builtin_step(f::MANDELBROT).unwrap()), &[]).unwrap();
    let ship = build(&single(builtin_step(f::BURNING_SHIP).unwrap()), &[]).unwrap();
    assert_eq!(m.key, again.key);
    assert_ne!(m.key, ship.key);
}
