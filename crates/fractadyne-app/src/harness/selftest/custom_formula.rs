//! The self-test group `custom-formula` (`--selftest-filter custom-formula`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- custom formulas: generated shader modules (design/custom-formulas.md phase 2) ----
    // (1) A built-in's step generated from the formula IR must render BIT FOR BIT as the
    //     built-in (direct mode, smooth-iteration channel) — the generated code is the built-in's
    //     own helper calls, so any difference is a splice or codegen bug.
    // (2) Formulas with no built-in: the GPU against the IR's f64 interpreter (which the core
    //     tests hold bit-identical to every built-in), pixel by pixel at the shader's own pixel
    //     centers.
    pub(super) fn group_custom_formula(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use fractadyne_core::ir;
        self.julia_mode = false;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.use_custom_palette = false;
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 1000;
        let nn = N as usize;
        let view = |cx: f64, cy: f64, span: f64| {
            let mut vp = Viewport::new(N as f64, N as f64);
            vp.center_x = fractadyne_core::BigFloat::from_f64(cx, 64);
            vp.center_y = fractadyne_core::BigFloat::from_f64(cy, 64);
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(span / N as f64);
            vp.precision = 64;
            vp
        };
        // The power families each over the whole set (design/power-families.md B1): the
        // built-in's chain is the generated module's, helper for helper.
        let twins: Vec<(FractalKind, f64, f64, f64)> = [
            (FractalKind::Mandelbrot, -0.745, 0.112, 0.02),
            (FractalKind::Multibrot3, 0.0, 0.0, 3.0),
            (FractalKind::Tricorn, -0.2, 0.0, 3.5),
            (FractalKind::BurningShip, -1.7548, -0.0312, 0.05),
        ]
        .into_iter()
        .chain(FractalKind::ALL.into_iter().filter(|k| k.power_family().is_some()).map(|k| (k, 0.0, 0.0, 3.0)))
        .collect();
        for (fractal, cx, cy, span) in twins {
            self.fractal = fractal;
            let mut base = self.current_export_request_for(&view(cx, cy, span), false);
            base.width = N;
            base.height = N;
            base.ss = 1;
            base.mode = 1;
            let step = ir::builtin_step(fractal.formula_id()).expect("every built-in has a step");
            let built = fractadyne_gpu::custom::build(&ir::Formula::single(step), &[]);
            let mut gen = base.clone();
            gen.formula = fractadyne_core::formula::CUSTOM;
            gen.custom = built.as_ref().ok().map(|s| std::sync::Arc::new(s.clone()));
            let name = format!("generated {} = built-in", fractal.name());
            if let Err(e) = &built {
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Custom formula (GPU)",
                    name,
                    params: format!("direct, span {span}"),
                    result: format!("build failed: {e}"),
                    threshold: "builds",
                    pass: false,
                });
                continue;
            }
            let d = fractadyne_core::formula::power(fractal.formula_id());
            if fractal.power_family().is_some() && d >= 7 {
                // From power 7 the two part by POLICY, not by step: a generated module tames an
                // escaping value past 1e15 (`custom_tame`), which z⁷ from |z| = 256 reaches, and
                // Multibrot 8 escapes at 128 (`bail2_of`) where the module escapes at 256. Leaving
                // those pixels out by the CPU orbit failed on chaotic ones (the GPU's orbit is not
                // the CPU's there), so the built-in is judged against the CPU interpreter with ITS
                // policy instead, as the iterated formulas below are: under 1% disagree (|Δ| > 0.01
                // or status) and none of the escapes within 20 steps. Powers to 6 stay bit for bit.
                let Some(a) = st_render_iter(device, queue, &base) else { continue };
                let bail2 = if d == 8 { 128.0 * 128.0 } else { 256.0 * 256.0 };
                let centre = (base.center[0] as f64 + base.center[2] as f64, base.center[1] as f64 + base.center[3] as f64);
                let scale = 2f64.powi(base.delta_exp);
                let (sx, sy) = (base.span_mantissa.x / N as f64, base.span_mantissa.y / N as f64);
                // The CPU's smooth value at c (−∞ = interior) and its step count.
                let cpu_at = |c: (f64, f64)| {
                    let pts = fractadyne_core::orbit_points((0.0, 0.0), c, fractal.formula_id(), base.max_iter as usize, bail2);
                    let (x, y) = *pts.last().unwrap();
                    let mag2 = x * x + y * y;
                    let steps = pts.len() - 1;
                    let v = if mag2 > bail2 {
                        steps as f64 + 1.0 - (mag2.ln() * 0.5 / 2f64.ln()).ln() / f64::from(d).ln()
                    } else {
                        f64::NEG_INFINITY
                    };
                    (v, steps)
                };
                let agree = |g: f64, cpu: f64| if cpu.is_finite() { g >= 0.0 && (g - cpu).abs() < 0.01 } else { g < 0.0 };
                const PROBE: f64 = 1.0e-5;
                let (mut escaped, mut disagree, mut early, mut early_bad) = (0u64, 0u64, 0u64, 0u64);
                for k in 0..nn * nn {
                    let (i, j) = ((k % nn) as f64, (k / nn) as f64);
                    let c = (
                        centre.0 + sx * ((i + 0.5) - N as f64 * 0.5) * scale,
                        centre.1 + sy * (N as f64 * 0.5 - (j + 0.5)) * scale,
                    );
                    let (cpu, steps) = cpu_at(c);
                    let g = a[k * 4] as f64;
                    let same = agree(g, cpu);
                    escaped += cpu.is_finite() as u64;
                    disagree += (!same) as u64;
                    // An early escape must agree — unless the CPU's own value does not survive
                    // c ± PROBE: at power 8 an f32 error grows ~1,000× a step, and an orbit landing
                    // by the bailout radius escapes a step apart on the two (an escape-step tie,
                    // as the Chaotic kind below judges).
                    if cpu.is_finite()
                        && steps <= 20
                        && [(PROBE, 0.0), (-PROBE, 0.0), (0.0, PROBE), (0.0, -PROBE)]
                            .iter()
                            .all(|p| (cpu_at((c.0 + p.0, c.1 + p.1)).0 - cpu).abs() < 0.01)
                    {
                        early += 1;
                        early_bad += (!same) as u64;
                    }
                }
                let px = (nn * nn) as u64;
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Custom formula (GPU)",
                    name: format!("{}: direct built-in = CPU interpreter", fractal.name()),
                    params: format!("direct, span {span}, {escaped} escaped px, {early} stable within 20 it"),
                    result: format!(
                        "{disagree} px disagree ({:.3}%), {early_bad} of the stable early escapes",
                        disagree as f64 * 100.0 / px as f64
                    ),
                    threshold: "<1% disagree, 0 stable early, >10% escaped",
                    pass: disagree * 100 < px && early_bad == 0 && early > 0 && escaped * 10 > px,
                });
                continue;
            }
            if let (Some(a), Some(b)) = (st_render_iter(device, queue, &base), st_render_iter(device, queue, &gen)) {
                let (mut escaped, mut differ) = (0u64, 0u64);
                for k in 0..nn * nn {
                    escaped += (a[k * 4] >= 0.0) as u64;
                    differ += (a[k * 4].to_bits() != b[k * 4].to_bits()) as u64;
                }
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Custom formula (GPU)",
                    name,
                    params: format!("direct, span {span}, {escaped} escaped px"),
                    result: format!("{differ} px differ"),
                    threshold: "0 differ, >10% escaped",
                    pass: differ == 0 && escaped * 10 > (nn * nn) as u64,
                });
            }
        }

        // (2) GPU vs the CPU interpreter at the shader's own pixel centers. A pixel DISAGREES when
        // its escape status differs or its smooth values are more than `tol` apart. Three kinds:
        //  - Iterated df32 formulas: only the boundary's chaotic pixels may part company (<1%), and
        //    none that escape within EARLY iterations — too few steps for df32 rounding to grow.
        //  - Each f32-tier function EVALUATED ONCE per pixel: `z' = z + 8·(f(c) + 1 + 2i)` grows
        //    linearly, escapes after a few steps, and its smooth value encodes |f(c) + 1 + 2i|
        //    (the offset makes a sign error in either component change it). Nothing is amplified,
        //    so only f32-vs-f64 rounding separates the two. (A first cut, `z' = 100·f(c)`, escaped
        //    at n = 1, where the smooth value is negative: 0 of 484,000 pixels escaped on either
        //    side, and the check could not have seen a wrong function.)
        //  - `sin z + c` iterated, a stress test of the overflow guard. The family expands by
        //    |cos z| ≈ cosh(Im z) per step, so f32 rounding reaches O(1) within ~10 iterations
        //    (measured: a pixel's GPU and CPU orbits escaped at |z| ≈ 2.7e3 and 6e23) and only
        //    loose agreement is possible. Its gate is that NO smooth value is non-finite: before
        //    `custom_tame`, 3,044 pixels escaped as −∞, which the color pass paints as interior.
        //    Agreement is judged only where the CPU's own value survives c ± 1e-5 (an error per
        //    step about f32 range reduction's at |z| ≈ 256); elsewhere the orbit is chaos on any
        //    GPU. A bound on ALL pixels (<5%) was one GPU's calibration: the RTX 3080 disagreed on
        //    3.0% and the RX 6800 XT on 7.1%, while the 3080 disagreed on 0 of 43,692 stable pixels
        //    (90%). A sin off by 1e-4 (1e-5) relative fails it: 5.9% (0.17%) of stable pixels.
        //  - Formulas whose own dynamics amplify rounding even in early escapes, judged like the
        //    stress test on the pixels stable under c ± PROBE: Magnet I lingers by the repelling
        //    point |z| ≈ 4 of its far map z²/4 (×2 per step: GPU and CPU orbits escaping at
        //    steps 14–20 measured 0.01–0.6 apart; 0 of 44,160 stable pixels disagree), and
        //    Barnsley M1 branches on the sign of Re z. Its stable pixels still part company at
        //    the rim of its oval (RTX 3080: 32 of 47,156, every one CPU-interior and GPU-escaped
        //    after 110–297 steps, mirror-symmetric in the four quadrants): there each step
        //    multiplies by |c| > 1, and an orbit kept bounded in exact arithmetic is kicked off
        //    by rounding injected EVERY step — which a one-time move of c does not model.
        enum Kind {
            Iterated,
            Once,
            Stress,
            Chaotic,
        }
        let hybrid = ir::Formula::new(vec![
            ir::builtin_step(fractadyne_core::formula::MANDELBROT).unwrap(),
            ir::builtin_step(fractadyne_core::formula::BURNING_SHIP).unwrap(),
        ])
        .unwrap();
        let quad_param = {
            let mut b = ir::Builder::new();
            let z = b.push(ir::Op::Z);
            let s = b.push(ir::Op::Sqr(z));
            let p = b.push(ir::Op::Param(0));
            let pz = b.push(ir::Op::Mul(p, z));
            let t = b.push(ir::Op::Add(s, pz));
            let c = b.push(ir::Op::C);
            let out = b.push(ir::Op::Add(t, c));
            ir::Formula::single(b.finish(out).unwrap())
        };
        let sine = {
            let mut b = ir::Builder::new();
            let z = b.push(ir::Op::Z);
            let s = b.push(ir::Op::Func(ir::Func::Sin, z));
            let c = b.push(ir::Op::C);
            let out = b.push(ir::Op::Add(s, c));
            ir::Formula::single(b.finish(out).unwrap())
        };
        // Each f32-tier function once: z' = z + 8·(f(c) + 1 + 2i) (a complex power takes the
        // exponent 1.5+0.5i).
        let once = |f: Option<ir::Func>| {
            let mut b = ir::Builder::new();
            let z = b.push(ir::Op::Z);
            let c = b.push(ir::Op::C);
            let v = match f {
                Some(f) => b.push(ir::Op::Func(f, c)),
                None => {
                    let w = b.push(ir::Op::Const(1.5, 0.5));
                    b.push(ir::Op::Pow(c, w))
                }
            };
            let k = b.push(ir::Op::Const(1.0, 2.0));
            let s = b.push(ir::Op::Add(v, k));
            let t = b.push(ir::Op::Scale(s, 8.0));
            let out = b.push(ir::Op::Add(z, t));
            ir::Formula::single(b.finish(out).unwrap())
        };
        use ir::Func as F;
        let mut cpu_cases: Vec<(String, ir::Formula, Vec<(f64, f64)>, (f64, f64, f64), Kind)> = vec![
            ("hybrid Mandelbrot/Burning Ship".into(), hybrid, vec![], (-0.5, 0.0, 3.5), Kind::Iterated),
            ("z² + p·z + c (parameter)".into(), quad_param, vec![(0.25, -0.1)], (-0.3, 0.0, 3.5), Kind::Iterated),
            ("sin z + c, iterated (f32 tier)".into(), sine, vec![], (0.0, 0.0, 6.0), Kind::Stress),
        ];
        for f in [F::Exp, F::Log, F::Sqrt, F::Sin, F::Cos, F::Tan, F::Sinh, F::Cosh, F::Tanh] {
            cpu_cases.push((format!("{f:?}"), once(Some(f)), vec![], (0.0, 0.0, 12.0), Kind::Once));
        }
        cpu_cases.push(("c^(1.5+0.5i)".into(), once(None), vec![], (0.0, 0.0, 12.0), Kind::Once));
        // Fractint's sections (phase 3), on the shader's init and bailout slots: an init section
        // and a variable kept from step to step (Manowar), an if block (Barnsley M1), the
        // formula's own test ending an orbit at escape or at a fixed point (Magnet I), and
        // `maxit` (the uniform: read as 0, nothing would escape) with the four roundings.
        for (label, src, view_at, kind) in [
            ("Manowar (init, variables, bailout)", "z = c, z1 = c:\nt = z\nz = z*z + z1 + c\nz1 = t\n|z| <= 4", (-0.15, 0.0, 0.8), Kind::Iterated),
            (
                "Barnsley M1 (if block)",
                "z = c:\nif (real(z) >= 0)\n z = (z - 1)*c\nelse\n z = (z + 1)*c\nendif\n|z| <= 4",
                (0.0, 0.0, 4.0),
                Kind::Chaotic,
            ),
            (
                "Magnet I (escape or converge)",
                "z = sqr((z^2 + c - 1)/(2*z + c - 2))\n|z| <= 100 && |z - 1| > 0.000001",
                (1.3, 0.0, 4.4),
                Kind::Chaotic,
            ),
            (
                "maxit and rounding",
                "z = z^2 + c*(maxit/1000) + floor(c*3)/16 + ceil(c*2)/32 + trunc(c*5)/64 + round(c*7)/128",
                (-0.5, 0.0, 3.5),
                Kind::Iterated,
            ),
        ] {
            match ir::parse::parse(src) {
                Ok(f) => cpu_cases.push((label.into(), f, vec![], view_at, kind)),
                Err(e) => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Custom formula (GPU)",
                    name: format!("{label}: GPU = CPU interpreter"),
                    params: String::new(),
                    result: format!("does not read: {e}"),
                    threshold: "reads",
                    pass: false,
                }),
            }
        }
        // The collection's quaternion formulas (0.4.0), read from the collection the Formula
        // window offers, at their own starting views: a second complex variable kept from step to
        // step, `|w|`, `real`, `imag`, `flip` and `conj`, two parameters, and their own test.
        for name in [
            "Quaternion Julia set, lobed cut",
            "Quaternion Mandelbrot with a j term",
            "Quaternion Mandelbrot, off the plane",
        ] {
            let num = |s: &str| s.trim().parse::<f64>().map_err(|e| format!("{s:?}: {e}"));
            let read = crate::formula_library::collection()
                .iter()
                .find(|f| f.name == name)
                .ok_or_else(|| "not in the collection".to_string())
                .and_then(|f| {
                    let formula = ir::parse::parse(&f.source).map_err(|e| e.to_string())?;
                    let params = f
                        .params
                        .iter()
                        .map(|[re, im]| Ok((num(re)?, num(im)?)))
                        .collect::<Result<Vec<_>, String>>()?;
                    let view = f.view.as_ref().ok_or("no starting view")?;
                    Ok((
                        formula,
                        params,
                        (
                            num(&view.center[0])?,
                            num(&view.center[1])?,
                            3.0 / num(&view.zoom)?,
                        ),
                    ))
                });
            match read {
                Ok((formula, params, view_at)) => {
                    // A Julia set's boundary is chaos to f32 as Barnsley's is: the lobed cut's GPU
                    // and CPU agreed on every pixel's escape but parted on 1.17% of them in the
                    // step or the value (RTX 3080, 2026-12-08), so it is judged on the pixels
                    // stable under c ± PROBE. The Mandelbrot sets hold the 1% bound.
                    let kind = if name.contains("Julia") {
                        Kind::Chaotic
                    } else {
                        Kind::Iterated
                    };
                    cpu_cases.push((
                        format!("{name} (the collection's)"),
                        formula,
                        params,
                        view_at,
                        kind,
                    ));
                }
                Err(e) => push_check(
                    &mut suite.checks,
                    &mut suite.last_check_t,
                    SelfCheck {
                        category: "Custom formula (GPU)",
                        name: format!("{name} (the collection's): GPU = CPU interpreter"),
                        params: String::new(),
                        result: format!("does not read: {e}"),
                        threshold: "reads",
                        pass: false,
                    },
                ),
            }
        }
        // The functions-once cases report as ONE check (their total, and the worst function).
        let (mut once_n, mut once_bad, mut once_escaped, mut once_worst) = (0u64, 0u64, 0u64, (0u64, String::new()));
        for (label, formula, params, (cx, cy, span), kind) in cpu_cases {
            self.fractal = FractalKind::Mandelbrot;
            let mut req = self.current_export_request_for(&view(cx, cy, span), false);
            req.width = N;
            req.height = N;
            req.ss = 1;
            req.mode = 1;
            req.formula = fractadyne_core::formula::CUSTOM;
            if matches!(kind, Kind::Once) {
                req.max_iter = 64; // linear growth: n ≈ 32/|f(c) + 1 + 2i|
            }
            if matches!(kind, Kind::Chaotic) {
                req.max_iter = 300; // the probe runs five orbits a pixel; the interior runs to the cap
            }
            let shader = match fractadyne_gpu::custom::build(&formula, &params) {
                Ok(s) => s,
                Err(e) => {
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Custom formula (GPU)",
                        name: format!("{label}: GPU = CPU interpreter"),
                        params: String::new(),
                        result: format!("build failed: {e}"),
                        threshold: "builds",
                        pass: false,
                    });
                    continue;
                }
            };
            let power = shader.power as f64;
            let precision = shader.precision;
            req.custom = Some(std::sync::Arc::new(shader));
            let Some(gpu) = st_render_iter(device, queue, &req) else { continue };
            // The shader's pixel center: center + step·((i + ½) − N/2)·2^delta_exp (y flipped).
            let centre = (req.center[0] as f64 + req.center[2] as f64, req.center[1] as f64 + req.center[3] as f64);
            let scale = 2f64.powi(req.delta_exp);
            let (sx, sy) = (req.span_mantissa.x / N as f64, req.span_mantissa.y / N as f64);
            let bail2 = 256.0 * 256.0;
            let tol = if matches!(kind, Kind::Once) { 1.0e-3 } else { 0.01 };
            const EARLY: usize = 20;
            let (mut escaped, mut disagree, mut early, mut early_bad, mut nonfinite) = (0u64, 0u64, 0u64, 0u64, 0u64);
            // Escaped with a smooth value the clamp did not flatten: the pixels that can show a
            // wrong value at all.
            let mut informative = 0u64;
            // The disagreements by kind: escape status, the escape step (|Δ| ≥ ½), or the value
            // at the same step (a last point 1% apart in log|z|: an orbit that parted earlier).
            let (mut bad_status, mut bad_step, mut bad_value) = (0u64, 0u64, 0u64);
            // Stress only: the pixels whose CPU value survives c ± PROBE and c ± PROBE·i — an
            // error per step about the size of f32 range reduction at |z| ≈ 256 — and how many
            // of those the GPU gets wrong. A pixel that fails the probe is chaos on any GPU.
            const PROBE: f64 = 1.0e-5;
            let (mut stable, mut stable_bad) = (0u64, 0u64);
            // The CPU's smooth value at c (−1 = interior) and its step count.
            let own_test = formula.has_bailout();
            let cpu_at = |c: (f64, f64)| {
                let pts = ir::orbit_points(&formula, (0.0, 0.0), c, &params, req.max_iter as usize, bail2)
                    .expect("parameters supplied");
                // The generated step's overflow guard, mirrored (it can only touch the last point).
                let (x, y) = fractadyne_gpu::custom::tame_f64(*pts.last().unwrap());
                let mag2 = x * x + y * y;
                let steps = pts.len() - 1;
                let nu = |mag2: f64| (mag2.ln() * 0.5 / 2f64.ln()).ln() / power.ln();
                // …and its smooth value, clamped at 0 as the generated module clamps it. A formula's
                // own test ends the orbit where it says: SETTLED, which is inside, where the last
                // step was small (design/custom-formulas.md §12, core `ir::deriv::settled`), else
                // escaped, unless it ran to the cap; the module's log-log term applies only past
                // |z| = 2, the step count below.
                let settled = steps >= 1 && {
                    let (z, b) = (pts[steps], pts[steps - 1]);
                    ir::deriv::settled(z, (z.0 - b.0, z.1 - b.1))
                };
                let v = if own_test {
                    match (steps < req.max_iter as usize, settled, mag2 > 4.0) {
                        (false, ..) | (true, true, _) => -1.0,
                        (true, false, true) => (steps as f64 + 1.0 - nu(mag2)).max(0.0),
                        (true, false, false) => steps as f64,
                    }
                } else if mag2 > bail2 {
                    (steps as f64 + 1.0 - nu(mag2)).max(0.0)
                } else {
                    -1.0
                };
                (v, steps)
            };
            let agree = |a: f64, b: f64| if a < 0.0 || b < 0.0 { (a < 0.0) == (b < 0.0) } else { (a - b).abs() < tol };
            for j in 0..nn {
                // The interpreter walks every pixel to the cap; Manowar's took 9.3–10.4 s with
                // no breadcrumb, at the watchdog's 10 s window, and a busier run tripped it.
                if j > 0 && j % 64 == 0 {
                    crate::diag::breadcrumb(format!("selftest: {label}: CPU interpreter, row {j} of {nn}"));
                }
                for i in 0..nn {
                    let c = (
                        centre.0 + sx * ((i as f64 + 0.5) - N as f64 * 0.5) * scale,
                        centre.1 + sy * (N as f64 * 0.5 - (j as f64 + 0.5)) * scale,
                    );
                    let (cpu, steps) = cpu_at(c);
                    let g = gpu[(j * nn + i) * 4] as f64;
                    nonfinite += (!g.is_finite()) as u64;
                    escaped += (cpu >= 0.0) as u64;
                    informative += (cpu > 0.5) as u64;
                    let same = agree(cpu, g);
                    disagree += (!same) as u64;
                    if matches!(kind, Kind::Stress | Kind::Chaotic)
                        && [(PROBE, 0.0), (-PROBE, 0.0), (0.0, PROBE), (0.0, -PROBE)]
                            .iter()
                            .all(|d| agree(cpu, cpu_at((c.0 + d.0, c.1 + d.1)).0))
                    {
                        stable += 1;
                        stable_bad += (!same) as u64;
                    }
                    if !same {
                        if cpu < 0.0 || g < 0.0 {
                            bad_status += 1;
                        } else if (cpu - g).abs() >= 0.5 {
                            bad_step += 1;
                        } else {
                            bad_value += 1;
                        }
                    }
                    if cpu >= 0.0 && steps <= EARLY {
                        early += 1;
                        early_bad += (!same) as u64;
                    }
                }
            }
            let px = (nn * nn) as u64;
            let frac = disagree as f64 / px as f64;
            match kind {
                Kind::Once => {
                    once_n += px;
                    once_bad += disagree;
                    once_escaped += informative;
                    if disagree >= once_worst.0 {
                        once_worst = (disagree, label);
                    }
                }
                Kind::Iterated => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Custom formula (GPU)",
                    name: format!("{label}: GPU = CPU interpreter"),
                    params: format!("direct, span {span}, {precision:?}, {escaped} escaped px, {early} within {EARLY} it"),
                    result: format!(
                        "{disagree} px disagree ({:.3}%): status {bad_status}, step {bad_step}, value {bad_value}; \
                             {early_bad} of the early escapes",
                        frac * 100.0
                    ),
                    threshold: "<1% disagree, 0 early, >10% escaped",
                    pass: frac < 0.01 && early_bad == 0 && early > 0 && escaped * 10 > px,
                }),
                Kind::Stress => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Custom formula (GPU)",
                    name: format!("{label}: overflow guard"),
                    params: format!("direct, span {span}, {precision:?}, {escaped} escaped px"),
                    result: format!(
                        "{nonfinite} non-finite, {disagree} px disagree ({:.3}%): status {bad_status}, step {bad_step}, \
                             value {bad_value}; {early_bad} of {early} escaping within {EARLY} it; \
                             {stable_bad} of {stable} stable under c ± {PROBE:e}",
                        frac * 100.0
                    ),
                    threshold: "0 non-finite, <0.1% of stable px disagree, ≥75% stable, >10% escaped",
                    pass: nonfinite == 0 && stable_bad * 1000 < stable && stable * 4 >= px * 3 && escaped * 10 > px,
                }),
                Kind::Chaotic => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Custom formula (GPU)",
                    name: format!("{label}: GPU = CPU interpreter"),
                    params: format!("direct, span {span}, {precision:?}, {escaped} escaped px"),
                    result: format!(
                        "{stable_bad} of {stable} px stable under c ± {PROBE:e} disagree; all px: {disagree} ({:.3}%): \
                             status {bad_status}, step {bad_step}, value {bad_value}; {nonfinite} non-finite",
                        frac * 100.0
                    ),
                    threshold: "<0.1% of stable px disagree, ≥75% stable, >10% escaped, 0 non-finite",
                    pass: nonfinite == 0 && stable_bad * 1000 < stable && stable * 4 >= px * 3 && escaped * 10 > px,
                }),
            }
        }
        let once_frac = once_bad as f64 / once_n.max(1) as f64;
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Custom formula (GPU)",
            name: "f32-tier functions, each once: GPU = CPU interpreter".into(),
            params: format!("10 functions, span 12, {once_escaped} of {once_n} px escaped with smooth > 0.5"),
            result: format!(
                "{once_bad} px disagree ({:.4}%), worst {} ({})",
                once_frac * 100.0,
                once_worst.1,
                once_worst.0
            ),
            threshold: "<0.1% disagree (|Δ| > 1e-3), >25% informative",
            pass: once_frac < 0.001 && once_escaped * 4 > once_n,
        });

        // A formula with sections is not resumable: the chunk pass neither runs its init section
        // nor carries its variables, so a chunked path must fall back to the single pass for it.
        // The export path once did not (`--render` drew the Lambda parameter plane black and
        // Spider blank), and the checks above, single passes, could not see it. The control, a
        // formula without sections, must chunk — or "did not chunk" would prove nothing.
        for (label, src, (cx, cy, span), want_chunked) in [
            ("z² + c (control)", "z = z^2 + c", (-0.5, 0.0, 3.0), true),
            ("Manowar (sections)", "z = c, z1 = c:\nt = z\nz = z*z + z1 + c\nz1 = t\n|z| <= 4", (-0.15, 0.0, 0.8), false),
        ] {
            self.fractal = FractalKind::Mandelbrot;
            let mut req = self.current_export_request_for(&view(cx, cy, span), false);
            req.width = N;
            req.height = N;
            req.ss = 1;
            req.mode = 1;
            req.max_iter = 400;
            req.formula = fractadyne_core::formula::CUSTOM;
            let built = ir::parse::parse(src).map_err(|e| e.to_string()).and_then(|f| {
                fractadyne_gpu::custom::build(&f, &[]).map_err(|e| e.to_string())
            });
            let name = format!("{label}: chunked render = single pass");
            let shader = match built {
                Ok(s) => s,
                Err(e) => {
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Custom formula (GPU)",
                        name,
                        params: String::new(),
                        result: format!("build failed: {e}"),
                        threshold: "builds",
                        pass: false,
                    });
                    continue;
                }
            };
            req.custom = Some(std::sync::Arc::new(shader));
            let single = st_render_iter(device, queue, &req);
            let mut passes = Vec::new();
            let chunked = fractadyne_gpu::render_iter_chunked_timed(device, queue, &req, 64, &mut passes)
                .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_chunked_timed"))
                .ok();
            let (pass, result) = match (&single, &chunked) {
                (Some(a), Some(r)) if a.len() == r.pixels.len() => {
                    let differ = a.iter().zip(&r.pixels).filter(|(x, y)| x.to_bits() != y.to_bits()).count();
                    let escaped = a.chunks(4).filter(|p| p[0] >= 0.0).count();
                    (
                        differ == 0 && passes.is_empty() != want_chunked && escaped * 10 > a.len() / 4,
                        format!("{} chunk passes, {differ} texels differ, {escaped} escaped px", passes.len()),
                    )
                }
                _ => (false, "render failed".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Custom formula (GPU)",
                name,
                params: format!("direct, span {span}, 400 iterations, 64 a pass"),
                result,
                threshold: if want_chunked { "chunked, 0 differ, >10% escaped" } else { "not chunked, 0 differ, >10% escaped" },
                pass,
            });
        }

        // (3) PERTURBATION (mode 0), which takes a custom formula past the f32 wall.
        // (a) The generated perturbed step (`ir::perturb`) against each built-in's hand-written
        //     one, on the SAME reference orbit — the built-in's own request with only the formula
        //     and module swapped, SA and BLA off in both. The rule table orders the arithmetic
        //     differently ((2Z + δ)·δ against 2Z·δ + δ²), so the renders need not be identical:
        //     on a main component's boundary (where bisection lands) escape by `max_iter` is
        //     chaotic, and 2–14% of pixels flip between the two — evenly, the CPU interpreter
        //     siding with each about half the time (measured). So the CPU interpreter in f64
        //     settles every pixel, and the generated step must be right no less often than the
        //     hand-written one (beyond the ±3σ of a fair coin), and its smooth value no further
        //     off.
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 2000;
        let max_iter = 2000u32;
        let bail2 = 256.0 * 256.0;
        // Every helper below takes the iteration BUDGET: the ring formulas run 2,000, while the
        // functions and division run 60 (see (b)), where single precision can follow them.
        let cpu_smooth = |formula: &ir::Formula, params: &[(f64, f64)], c: (f64, f64), power: f64, budget: u32| -> f64 {
            let pts = ir::orbit_points(formula, (0.0, 0.0), c, params, budget as usize, bail2).unwrap();
            let (x, y) = fractadyne_gpu::custom::tame_f64(*pts.last().unwrap());
            let mag2 = x * x + y * y;
            if mag2 > bail2 {
                ((pts.len() - 1) as f64 + 1.0 - (mag2.ln() * 0.5 / 2f64.ln()).ln() / power.ln()).max(0.0)
            } else {
                -1.0
            }
        };
        // Over a set of pixels, split across threads: a 2000-iteration frame on one core takes
        // long enough (10 s) to trip the hang watchdog.
        let cpu_pixels = |formula: &ir::Formula, params: &[(f64, f64)], power: f64, cs: &[(f64, f64)], budget: u32| -> Vec<f64> {
            let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
            std::thread::scope(|s| {
                let parts: Vec<_> = cs
                    .chunks(cs.len().div_ceil(threads).max(1))
                    .map(|part| s.spawn(move || part.iter().map(|&c| cpu_smooth(formula, params, c, power, budget)).collect::<Vec<_>>()))
                    .collect();
                parts.into_iter().flat_map(|h| h.join().expect("a CPU interpreter thread panicked")).collect()
            })
        };
        // Every view sits ON its formula's boundary, found by bisecting between an interior
        // point (c = 0) and an escaping one. Hand-picking a point for a formula nobody has
        // explored is how a check ends up comparing a flat frame — hand-picked views here were
        // all interior (Tricorn) or had a reference escaping in under 20 steps (three others).
        let boundary = |formula: &ir::Formula, params: &[(f64, f64)], outside: (f64, f64), budget: u32| -> Option<(f64, f64)> {
            // Escaped = the last point is past the bailout, an escape ON the last step included,
            // as the GPU, the CPU interpreter and the bignum oracle all count it. (`pts.len() <=
            // budget` missed the last step: for `√(z⁴ + c)` the bisection then settled on the
            // curve between escape at step 59 and at 60, whose "inside" end the bignum oracle
            // calls escaped — no deep bracket along any ray.)
            let escapes = |c: (f64, f64)| {
                let pts = ir::orbit_points(formula, (0.0, 0.0), c, params, budget as usize, bail2).unwrap();
                pts.last().is_some_and(|z| z.0 * z.0 + z.1 * z.1 > bail2)
            };
            // The escaping end: the direction's first multiple that escapes (the Buffalo set
            // still holds −0.9−0.7i).
            let mut inside = (0.0, 0.0);
            let mut outside = [1.0, 2.0, 4.0].iter().map(|k| (outside.0 * k, outside.1 * k)).find(|&o| escapes(o))?;
            if escapes(inside) {
                return None;
            }
            for _ in 0..48 {
                let mid = ((inside.0 + outside.0) * 0.5, (inside.1 + outside.1) * 0.5);
                if escapes(mid) { outside = mid } else { inside = mid }
            }
            Some(inside)
        };
        let no_boundary = |name: String, outside: (f64, f64)| SelfCheck {
            category: "Custom formula (GPU)",
            name,
            params: String::new(),
            result: format!("no boundary between 0 and 4×({}{:+}i)", outside.0, outside.1),
            threshold: "a boundary to test at",
            pass: false,
        };
        let bf = |v: f64| fractadyne_core::BigFloat::from_f64(v, 64);
        // Each family at 1e6× on its own boundary, and Mandelbrot's seahorse valley at 1e8×.
        // The built-ins bisect into the THIRD quadrant: with Im c > 0 the Burning Ship's |Im|
        // fold never engages (Im z' = 2|x||y| + Im c stays positive), and a mutant dropping
        // that fold from the generated step passed every first-quadrant view (measured).
        let third = (-0.9, -0.7);
        let mut pert_twins = vec![(
            FractalKind::Mandelbrot,
            fractadyne_core::parse_bf(crate::harness::corpus_view::SEAHORSE_RE_36).unwrap(),
            fractadyne_core::parse_bf(crate::harness::corpus_view::SEAHORSE_IM).unwrap(),
            1.0e8,
        )];
        // The power families too (design/power-families.md B2, B3): the built-in's generic
        // binomial perturbation and its folds against the generated module and the CPU.
        let power_families = FractalKind::ALL.into_iter().filter(|k| k.power_family().is_some());
        for fractal in [
            FractalKind::Mandelbrot,
            FractalKind::Multibrot3,
            FractalKind::Multibrot4,
            FractalKind::Multibrot5,
            FractalKind::Tricorn,
            FractalKind::BurningShip,
            FractalKind::Celtic,
            FractalKind::Buffalo,
        ]
        .into_iter()
        .chain(power_families)
        {
            let step = ir::builtin_step(fractal.formula_id()).expect("every built-in has a step");
            match boundary(&ir::Formula::single(step), &[], third, max_iter) {
                Some(at) => pert_twins.push((fractal, bf(at.0), bf(at.1), 1.0e6)),
                None => push_check(
                    &mut suite.checks,
                    &mut suite.last_check_t,
                    no_boundary(format!("generated {} perturbation = built-in", fractal.name()), third),
                ),
            }
        }
        for (fractal, cx, cy, mag) in pert_twins {
            self.fractal = fractal;
            let at = (fractadyne_core::to_f64(&cx), fractadyne_core::to_f64(&cy));
            let mut vp = Viewport::new(N as f64, N as f64);
            vp.center_x = cx;
            vp.center_y = cy;
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * mag));
            vp.precision = fractadyne_core::precision_for_magnification(mag).max(64);
            let mut base = self.current_export_request_for(&vp, false);
            base.width = N;
            base.height = N;
            base.ss = 1;
            base.sa_skip = 0;
            base.bla_on = 0;
            let formula = ir::Formula::single(ir::builtin_step(fractal.formula_id()).expect("every built-in has a step"));
            let Ok(shader) = fractadyne_gpu::custom::build(&formula, &[]) else { continue };
            let power = shader.power as f64;
            let mut gen = base.clone();
            gen.formula = fractadyne_core::formula::CUSTOM;
            gen.custom = Some(std::sync::Arc::new(shader));
            let (Some(a), Some(b)) = (st_render_iter(device, queue, &base), st_render_iter(device, queue, &gen)) else {
                continue;
            };
            let scale = 2f64.powi(base.delta_exp);
            let (sx, sy) = (base.span_mantissa.x / N as f64, base.span_mantissa.y / N as f64);
            // Both renders against the CPU, pixel by pixel: right = the same status and within 2
            // iterations; and among pixels both get right, how far each smooth value is off (an
            // error in the smooth value moves every pixel, so its median shows it; chaos moves
            // both renders alike).
            let cs: Vec<(f64, f64)> = (0..nn * nn)
                .map(|k| {
                    let (i, j) = (k % nn, k / nn);
                    (
                        at.0 + sx * ((i as f64 + 0.5) - N as f64 * 0.5) * scale,
                        at.1 + sy * (N as f64 * 0.5 - (j as f64 + 0.5)) * scale,
                    )
                })
                .collect();
            let close = |v: f32, cpu: f64| if v < 0.0 || cpu < 0.0 { (v < 0.0) == (cpu < 0.0) } else { (v as f64 - cpu).abs() <= 2.0 };
            let (mut escaped, mut base_only, mut gen_only) = (0u64, 0u64, 0u64);
            let (mut err_base, mut err_gen) = (Vec::new(), Vec::new());
            let cpu_gen = cpu_pixels(&formula, &[], power, &cs, max_iter);
            // Each side against the CPU under ITS OWN policy. A generated module tames an escaping
            // value past 1e15 and escapes at 256; a power family's built-in does neither from power
            // 7 (z⁷ needs no tame; Multibrot 8 escapes at 128): judged by the module's policy, the
            // built-in looked 1.6–3.6× worse in the smooth value where it was the more exact one.
            let cpu_base = if fractal.power_family().is_some() {
                let id = fractal.formula_id();
                let b2 = if id == fractadyne_core::formula::MULTIBROT8 { 128.0 * 128.0 } else { bail2 };
                let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
                std::thread::scope(|s| {
                    let parts: Vec<_> = cs
                        .chunks(cs.len().div_ceil(threads).max(1))
                        .map(|part| {
                            s.spawn(move || {
                                part.iter()
                                    .map(|&c| {
                                        let pts = fractadyne_core::orbit_points((0.0, 0.0), c, id, max_iter as usize, b2);
                                        let (x, y) = *pts.last().unwrap();
                                        let m2 = x * x + y * y;
                                        if m2 > b2 {
                                            (pts.len() - 1) as f64 + 1.0 - (m2.ln() * 0.5 / 2f64.ln()).ln() / power.ln()
                                        } else {
                                            -1.0
                                        }
                                    })
                                    .collect::<Vec<_>>()
                            })
                        })
                        .collect();
                    parts.into_iter().flat_map(|h| h.join().expect("a CPU thread panicked")).collect::<Vec<f64>>()
                })
            } else {
                cpu_gen.clone()
            };
            for (k, (cb, cg)) in cpu_base.into_iter().zip(cpu_gen).enumerate() {
                let (x, y) = (a[k * 4], b[k * 4]);
                escaped += (x >= 0.0) as u64;
                let (bx, gy) = (close(x, cb), close(y, cg));
                base_only += (bx && !gy) as u64;
                gen_only += (gy && !bx) as u64;
                if bx && gy && cb >= 0.0 && cg >= 0.0 {
                    err_base.push((x as f64 - cb).abs());
                    err_gen.push((y as f64 - cg).abs());
                }
            }
            let median = |v: &mut Vec<f64>| {
                if v.is_empty() {
                    return f64::INFINITY;
                }
                let mid = v.len() / 2;
                *v.select_nth_unstable_by(mid, f64::total_cmp).1
            };
            let (med_base, med_gen) = (median(&mut err_base), median(&mut err_gen));
            let px = (nn * nn) as u64;
            let allowance = 3.0 * ((base_only + gen_only) as f64).sqrt() + 3.0;
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Custom formula (GPU)",
                name: format!("generated {} perturbation = built-in", fractal.name()),
                params: format!(
                    "{mag:.0e}× at {:.9}{:+.9}i, mode {}, ref {}, {:.1}% escaped",
                    at.0,
                    at.1,
                    base.mode,
                    base.orbit_len,
                    escaped as f64 * 100.0 / px as f64
                ),
                result: format!(
                    "right only in built-in {base_only} / only in generated {gen_only} px; median |Δ| to CPU {med_base:.5} / {med_gen:.5} over {} px",
                    err_base.len()
                ),
                // Which side is under test: the generated module, against a built-in of long
                // standing — or, for a power family (design/power-families.md B2), the new
                // built-in, against the generated module that passed its own gates.
                threshold: if fractal.power_family().is_some() {
                    "mode 0, ref >100, 10–99% escaped; built-in no worse (3σ; median ×1.25 + 1e-4)"
                } else {
                    "mode 0, ref >100, 10–99% escaped; generated no worse (3σ; median ×1.25 + 1e-4)"
                },
                pass: base.mode == 0
                    && base.orbit_len > 100
                    && escaped * 10 > px
                    && escaped * 100 < px * 99
                    && if fractal.power_family().is_some() {
                        (gen_only as f64) <= base_only as f64 + allowance && med_base <= med_gen * 1.25 + 1.0e-4
                    } else {
                        (base_only as f64) <= gen_only as f64 + allowance && med_gen <= med_base * 1.25 + 1.0e-4
                    },
            });
        }

        // (b) Formulas no built-in covers, at 1e6× — past the f32 wall, where the direct path is
        //     blocks — on the GPU's perturbation path against the CPU interpreter in f64 (which
        //     resolves this view's 1.4e-8 pixel easily). The reference orbit is the IR's own
        //     bignum one at the view center, which sits on the formula's boundary as above.
        //     ⚠The BUDGET differs by class, and the tolerance with it. The ring formulas run
        //     2,000 iterations to 0.01 of the smooth value. Functions and division run 60, on
        //     status and within 2 iterations: on a boundary view their long orbits are chaotic
        //     transients that no single-precision path follows (measured at 2,000: direct f32
        //     iteration at 1e2× missed 50% of `sin z + c`'s smooth values, perturbation at 1e6×
        //     33%, the f64 perturbed step on the CPU none of the sampled ones), and an explosive
        //     escape (sin z jumping past f32's range) leaves a smooth value that moves ~0.1
        //     between f32 and f64. At 60, perturbation's status disagreed on 10 of 48,400.
        let mag = 1.0e6;
        let pert_cases: Vec<(&str, ir::Formula, Vec<(f64, f64)>, u32)> = vec![
            (
                "hybrid Mandelbrot/Burning Ship",
                ir::Formula::new(vec![
                    ir::builtin_step(fractadyne_core::formula::MANDELBROT).unwrap(),
                    ir::builtin_step(fractadyne_core::formula::BURNING_SHIP).unwrap(),
                ])
                .unwrap(),
                vec![],
                2000,
            ),
            ("z² + p·z + c", ir::parse::parse("z^2 + p1*z + c").unwrap(), vec![(0.25, -0.1)], 2000),
            ("|z|·z + conj(z)² + c", ir::parse::parse("|z|*z*0.3 + conj(z)^2 + c").unwrap(), vec![], 2000),
            // Functions and division: their perturbed forms run the small-argument helpers
            // and the δ-quotient on the GPU.
            ("sin z + c", ir::parse::parse("sin(z) + c").unwrap(), vec![], 60),
            ("sin z + cos z·cos z + c", ir::parse::parse("z = sin(z) + cos(z)*cos(z) + c").unwrap(), vec![], 60),
            // ½·exp z − ½ and ½·sinh z have attracting fixed points at c = 0 (plain exp z + c
            // escapes there, sinh z + c is parabolic) — each exercises a small-argument helper.
            ("½·exp z − ½ + c", ir::parse::parse("0.5*exp(z) - 0.5 + c").unwrap(), vec![], 60),
            ("½·sinh z + c", ir::parse::parse("0.5*sinh(z) + c").unwrap(), vec![], 60),
            ("z²·tanh z + c", ir::parse::parse("z*z*tanh(z) + c").unwrap(), vec![], 60),
            ("z² + c/(z + 2)", ir::parse::parse("z^2 + c/(z + 2)").unwrap(), vec![], 60),
            // The branch-cut functions and fixed-exponent powers (`DiffLog`, `DiffSqrt`,
            // `DiffPow`): principal values, which jump across the negative real axis. At the
            // functions' budget: their log, exp and pow run in f32 on the GPU, and at 2,000
            // iterations 8–18% of these pixels disagreed with f64 (250–400 early escapers
            // called interior) — the chaos of long orbits that single precision cannot follow,
            // not the rules: the same formulas' deep bignum checks showed 0 of 1,024.
            // `log(z + 0.5)`: 0 must be interior to bisect from (with `+ 2` the real orbit of
            // c = 0 climbs without a fixed point), and the argument must go NEGATIVE on the real
            // axis for the cut view below to cross log's own cut — with `log(z + 1)` it never
            // did there (a crossing test that ignored crossings passed it). `√(z⁴ + c)`, not
            // `z² + c·√(z + 1)`: that one's bisected point sat in an interior sliver thinner
            // than a 1e6× pixel (all 48,400 escaped, in f64 and on the GPU alike).
            ("z^2.5 + c", ir::parse::parse("z^2.5 + c").unwrap(), vec![], 60),
            ("z² + 0.1·log(z + ½) + c", ir::parse::parse("z^2 + 0.1*log(z + 0.5) + c").unwrap(), vec![], 60),
            ("√(z⁴ + c)", ir::parse::parse("sqrt(z^4 + c)").unwrap(), vec![], 60),
            ("z^p + c, p = 2.2 + 0.3i", ir::parse::parse("z^p1 + c").unwrap(), vec![(2.2, 0.3)], 60),
        ];
        let first = (0.9, 0.7);
        // The rays a boundary is looked for along, in order: exp-type sets escape to the right
        // and fold back elsewhere, so one ray does not serve every formula.
        let rays = [first, (-0.9, -0.7), (-0.9, 0.7), (0.9, -0.7), (1.2, 0.2)];
        for (label, formula, params, budget) in &pert_cases {
            let budget = *budget;
            // The ring formulas' tight tolerance; the others' status-and-2-iterations (above).
            let tol = if budget > 60 { 0.01 } else { 2.0 };
            let Some(at) = rays.iter().find_map(|&r| boundary(formula, params, r, budget)) else {
                push_check(&mut suite.checks, &mut suite.last_check_t, no_boundary(format!("{label}: perturbed GPU = CPU interpreter"), first));
                continue;
            };
            self.fractal = FractalKind::Mandelbrot;
            let mut vp = Viewport::new(N as f64, N as f64);
            vp.center_x = bf(at.0);
            vp.center_y = bf(at.1);
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * mag));
            vp.precision = fractadyne_core::precision_for_magnification(mag).max(64);
            let mut req = self.current_export_request_for(&vp, false);
            let zero = fractadyne_core::BigFloat::from_f64(0.0, vp.precision);
            let Ok((mut orbit, _, _)) =
                ir::reference_orbit(formula, &zero, &zero, &vp.center_x, &vp.center_y, params, budget, vp.precision)
            else {
                continue;
            };
            let len = fractadyne_gpu::custom::trim_reference(&mut orbit);
            let Ok(shader) = fractadyne_gpu::custom::build(formula, params) else { continue };
            let power = shader.power as f64;
            req.width = N;
            req.height = N;
            req.ss = 1;
            req.mode = 0;
            req.sa_skip = 0;
            req.bla_on = 0;
            req.max_iter = budget;
            req.orbit = std::sync::Arc::new(orbit);
            req.orbit_len = len;
            req.ref_offset = fractadyne_gpu::RefOffset::ZERO;
            req.formula = fractadyne_core::formula::CUSTOM;
            req.custom = Some(std::sync::Arc::new(shader));
            let Some(gpu) = st_render_iter(device, queue, &req) else { continue };
            // The floatexp step on the same view: mode 2 forced, the df32 tail off (it would run
            // every step at 1e6×). Its explosive escapes are the ones the deep views of (c),
            // ~1e-11 wide, never meet: an untamed floatexp step passed every (c) check.
            let mut fe_req = req.clone();
            fe_req.mode = 2;
            fractadyne_gpu::set_tail_df32(false);
            let gpu_fe = st_render_iter(device, queue, &fe_req);
            fractadyne_gpu::set_tail_df32(true);
            let Some(gpu_fe) = gpu_fe else { continue };
            let scale = 2f64.powi(req.delta_exp);
            let (sx, sy) = (req.span_mantissa.x / N as f64, req.span_mantissa.y / N as f64);
            let cs: Vec<(f64, f64)> = (0..nn * nn)
                .map(|k| {
                    let (i, j) = (k % nn, k / nn);
                    (
                        at.0 + sx * ((i as f64 + 0.5) - N as f64 * 0.5) * scale,
                        at.1 + sy * (N as f64 * 0.5 - (j as f64 + 0.5)) * scale,
                    )
                })
                .collect();
            let cpu = cpu_pixels(formula, params, power, &cs, budget);
            let px = (nn * nn) as u64;
            for (gpu, mode_text) in [(&gpu, "mode 0"), (&gpu_fe, "mode 2 forced, df32 tail off")] {
                let (mut escaped, mut disagree, mut missed) = (0u64, 0u64, 0u64);
                for (k, &cpu) in cpu.iter().enumerate() {
                    let g = gpu[k * 4] as f64;
                    escaped += (cpu >= 0.0) as u64;
                    let same = if cpu < 0.0 || g < 0.0 { (cpu < 0.0) == (g < 0.0) } else { (cpu - g).abs() < tol };
                    disagree += (!same) as u64;
                    missed += (cpu >= 0.0 && cpu < budget as f64 - 10.0 && g < 0.0) as u64;
                }
                let frac = disagree as f64 / px as f64;
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Custom formula (GPU)",
                    name: if mode_text == "mode 0" {
                        format!("{label}: perturbed GPU = CPU interpreter")
                    } else {
                        format!("{label}: floatexp perturbed GPU = CPU interpreter")
                    },
                    params: format!("1e6× at {:.9}{:+.9}i, {budget} iter, {mode_text}, ref {len}, {escaped} escaped px", at.0, at.1),
                    result: format!("{disagree} px disagree ({:.3}%), {missed} early escapes called interior", frac * 100.0),
                    // ⚠The 2% bound alone let through a NaN that froze escaping orbits:
                    // `z²·tanh z`'s perturbed step as sinh(δ)·sech·sech is inf·0 once δ is large,
                    // and 72 pixels escaping by iteration 43 rendered interior (0.149%). Pixels
                    // escaping 10 or more iterations before the budget are far from any rounding
                    // edge — measured 0–3 called interior per case with the step correct — so
                    // those get a bound of their own.
                    threshold: if budget > 60 {
                        "<2% disagree (status, or |Δ| ≥ 0.01); ≤10 escaping 10+ iter early called interior; >10% escaped, some interior"
                    } else {
                        "<2% disagree (status, or > 2 iter); ≤10 escaping 10+ iter early called interior; >10% escaped, some interior"
                    },
                    pass: frac < 0.02 && missed <= 10 && escaped * 10 > px && escaped < px,
                });
            }
        }

        // (c) The APP's deep pipeline, end to end: the custom formula applied as the app holds
        //     it, and the export request built exactly as for any view — mode selection
        //     (`render_mode`), the reference from the IR (`render::custom_reference`), no SA, BLA
        //     or glitch correction — at 1e12×, 1e20× (past f64) and 1e40× (past f32's exponent
        //     floor, where the app picks floatexp perturbation; the short-budget formulas
        //     shallower, see below). The truth is the IR interpreter in bignum at each sampled
        //     pixel's own c (a 32×32 grid). The view is on the formula's boundary: the f64
        //     bisection above, continued in bignum along the same ray, since an f64 point is
        //     only good to ~1e-16.
        //     Every view is rendered three ways against that one truth: as the app picks the
        //     mode; with the floatexp path (mode 2) FORCED and its df32 tail OFF, so the
        //     generated floatexp step runs every step — at these depths the tail would take
        //     over at once (|δz| ≥ 2^-60) and the floatexp step of a function or quotient
        //     formula would never run; and that forced render again in resumable passes,
        //     which must match it bit for bit.
        let deep_prec = fractadyne_core::precision_for_magnification(1.0e40).max(64) + 32;
        let big = |v: f64| fractadyne_core::BigFloat::from_f64(v, deep_prec);
        // The escape is read off the orbit's samples at the GPU's bailout (256²): the reference
        // walk itself runs on to |z|² > 1e12. Also returned: how close any deciding sample came
        // to the bailout (relative, in |z|²) — a pixel within 1e-4 of it is decided by rounding
        // in ANY single-precision escape test, and is no test of the perturbation. (Measured: a
        // view bisected onto the curve |z₂₀₀₀| = 256 had every pixel within 1e-8 of it at
        // 1e20×; f64 perturbation and bignum split them, the GPU's f32 test called all interior.)
        let big_eval = |formula: &ir::Formula, params: &[(f64, f64)], c: &[fractadyne_core::BigFloat; 2], power: f64, budget: u32| {
            let z = big(0.0);
            let (orbit, _, _) = ir::reference_orbit(formula, &z, &z, &c[0], &c[1], params, budget, deep_prec)
                .expect("a perturbable formula evaluates in bignum");
            let mut margin = f64::INFINITY;
            for (n, s) in orbit.iter().enumerate().skip(1) {
                // Tamed as the GPU and the f64 interpreter tame an escaping value (an explosive
                // step can pass f32's range, where the packed sample holds inf or NaN).
                let (x, y) = fractadyne_gpu::custom::tame_f64(fractadyne_core::sample_xy(s));
                let mag2 = x * x + y * y;
                margin = margin.min((mag2 / bail2 - 1.0).abs());
                if mag2 > bail2 {
                    let smooth = (n as f64 + 1.0 - (mag2.ln() * 0.5 / 2f64.ln()).ln() / power.ln()).max(0.0);
                    return (smooth, margin);
                }
            }
            (-1.0, margin)
        };
        let big_smooth = |formula: &ir::Formula, params: &[(f64, f64)], c: &[fractadyne_core::BigFloat; 2], power: f64, budget: u32| {
            big_eval(formula, params, c, power, budget).0
        };
        // The boundary point along `toward`, in bignum, to within 1e-3 of a view at `mag`: the
        // f64 bisection, then a bracket in bignum (the f64 verdict need not hold there — on
        // `|z|·z + conj(z)² + c` the two disagreed for 1e-12 around it), then halvings of a
        // ≤1e-6 bracket. An f64 offset from one base point resolves only ~2e-22 of a 1e-6
        // bracket, so the base moves to the inside end whenever the halvings stall, and the
        // next round bisects the remaining bracket afresh — ~50 bits a round.
        let deep_boundary = |formula: &ir::Formula, padded: &[(f64, f64)], power: f64, toward: (f64, f64), budget: u32, mag: f64| {
            let at = boundary(formula, padded, toward, budget)?;
            let hyp = toward.0.hypot(toward.1);
            let dir = (toward.0 / hyp, toward.1 / hyp);
            let point = |base: &[fractadyne_core::BigFloat; 2], d: f64| {
                [
                    fractadyne_core::add_f64(&base[0], d * dir.0, deep_prec),
                    fractadyne_core::add_f64(&base[1], d * dir.1, deep_prec),
                ]
            };
            let mut base = [big(at.0), big(at.1)];
            let escapes = |base: &[fractadyne_core::BigFloat; 2], d: f64| {
                big_smooth(formula, padded, &point(base, d), power, budget) >= 0.0
            };
            let steps = (6..=15).rev().map(|k| 10f64.powi(-k));
            let mut d_in = std::iter::once(0.0).chain(steps.clone().map(|d| -d)).find(|&d| !escapes(&base, d))?;
            let mut d_out = steps.clone().find(|&d| escapes(&base, d))?;
            let target = 1.0e-3 * 3.0 / mag;
            loop {
                for _ in 0..64 {
                    let mid = 0.5 * (d_in + d_out);
                    if mid <= d_in || mid >= d_out {
                        break;
                    }
                    if escapes(&base, mid) { d_out = mid } else { d_in = mid }
                }
                base = point(&base, d_in);
                let w = d_out - d_in;
                if w <= target {
                    return Some(base);
                }
                (d_in, d_out) = (0.0, w);
            }
        };
        // Whether a 1e20× view at `centre` can be judged at all: a 3×3 probe, each point
        // decidable in f32 (see `big_eval`). A boundary piece where the escape time varies
        // smoothly is, at that depth, all one level curve of |z_n| — measured on the first
        // quadrant of `|z|·z + conj(z)² + c`: 0 of 1,024 samples decidable.
        // And MIXED: both statuses among the nine. A bisected point can be the edge of an
        // escaping sliver thinner than the sample spacing — measured, the Mandelbrot/Burning
        // Ship hybrid's at 1e40×: every one of 1,024 samples interior in bignum.
        // And STABLE: each keeps its status and escape (±2) with c moved 1e-12 of a pixel. The
        // same hybrid's third-quadrant view is chaotic — at 1e12× six sampled pixels escaped at
        // 470–1,714 in bignum, and at c ± 1e-12 px changed status or moved by 90–1,300
        // iterations; f64 perturbation and the GPU each gave other values again (83% of samples
        // "disagreed"). No finite precision can follow such a view, so it tests nothing.
        let decidable_at = |formula: &ir::Formula,
                            padded: &[(f64, f64)],
                            power: f64,
                            centre: &[fractadyne_core::BigFloat; 2],
                            budget: u32,
                            mag: f64,
                            need_mixed: bool| {
            let w = 3.0 / mag;
            let nudge = 1.0e-12 * w / N as f64;
            let pairs: Vec<((f64, f64), (f64, f64))> = (0..9)
                .map(|k| {
                    let (i, j) = ((k % 3) as f64 - 1.0, (k / 3) as f64 - 1.0);
                    let at = |d: f64| {
                        [
                            fractadyne_core::add_f64(&centre[0], 0.4 * w * i + d, deep_prec),
                            fractadyne_core::add_f64(&centre[1], 0.4 * w * j + d, deep_prec),
                        ]
                    };
                    (big_eval(formula, padded, &at(0.0), power, budget), big_eval(formula, padded, &at(nudge), power, budget))
                })
                .collect();
            let ok = pairs.iter().filter(|(e, _)| e.1 >= 1.0e-4).count();
            let escaped = pairs.iter().filter(|(e, _)| e.0 >= 0.0).count();
            let stable = pairs
                .iter()
                .filter(|((a, _), (b, _))| if *a < 0.0 || *b < 0.0 { (*a < 0.0) == (*b < 0.0) } else { (a - b).abs() <= 2.0 })
                .count();
            ok >= 8 && stable >= 8 && (!need_mixed || (1..=8).contains(&escaped))
        };
        // (b)'s ring cases, except that `|z|·z + conj(z)² + c` has no such view along any of the
        // four rays (its boundary is smooth there, measured), so conj comes in through a
        // Mandelbrot/Tricorn hybrid instead; and functions and division at (b)'s short budget,
        // where the bignum oracle is also affordable (sin and cos cost 110–560 µs a bignum
        // iteration, measured at 128–512 bits — 1,000× a ring step).
        let deep_cases: Vec<(&str, ir::Formula, Vec<(f64, f64)>, u32)> = vec![
            pert_cases[0].clone(),
            pert_cases[1].clone(),
            (
                "hybrid Mandelbrot/Tricorn",
                ir::Formula::new(vec![
                    ir::builtin_step(fractadyne_core::formula::MANDELBROT).unwrap(),
                    ir::builtin_step(fractadyne_core::formula::TRICORN).unwrap(),
                ])
                .unwrap(),
                vec![],
                2000,
            ),
            pert_cases[3].clone(),
            pert_cases[4].clone(),
            pert_cases[8].clone(),
        ];
        // The branch-cut functions and powers (at the short budget: a bignum `log`, `sqrt` or
        // power also costs ~1 ms an iteration at 1e40×'s precision — atan, ln, exp — and a
        // 2,000-iteration bisection took minutes a ray; measured, the group ran past 10 min).
        // (label, formula, params, budget, the rays a view is looked for along)
        let mut deep_cases: Vec<(String, ir::Formula, Vec<(f64, f64)>, u32, Vec<(f64, f64)>)> = deep_cases
            .into_iter()
            .chain(pert_cases[9..].iter().cloned())
            .map(|(l, f, p, b)| (l.to_string(), f, p, b, rays.to_vec()))
            .collect();
        // ⭐ACROSS THE CUT: formulas again, bisected along the NEGATIVE REAL AXIS, so the view's
        // center — the reference — sits ON the branch cut (its upper side) with half the pixels
        // below it, and the orbit keeps returning to the axes. The views above missed sqrt's
        // cut: a sqrt that never took the difference branch passed them all (planted,
        // measured). A log whose crossings were never seen failed only the complex power's —
        // with `log(z + 1)`, whose argument stays positive on the axis; with `log(z + 0.5)` its
        // own deep view fails too (50%).
        // ⚠A crossing's jump is O(1) (`−2i√x` for sqrt, `2πi` for log), unlike a fold's, which
        // is as small as the reference's distance from the fold. In single precision it
        // swallows the pixel's own offset, so every pixel below then follows the same
        // conjugate-of-reference orbit: measured at 1e12×, exactly half of `√(z⁴ + c)`'s and
        // `z^2.5 + c`'s samples wrong (512 of 1,024, 493 of 986). The rule is exact (core's
        // `the_branch_cut_functions_jump_where_their_principal_values_do`); what fails is the
        // precision a single reference leaves. So these views test the crossing where a pixel
        // survives it — 1e5× and shallower, still perturbed (the direct path gives way at
        // ~1e4–1e5×) — and the limit is stated in Help.
        // Not `z^2.5 + c` nor the log formula: with the reference ON the cut, their orbits pass
        // near later crossings, where a pixel carries an O(1) δ and is then iterated at f32's
        // precision — 10–15% of samples off at 1e4–1e5×, while the f64 perturbation of the same
        // reference agreed with bignum on every one sampled. That is the single reference's
        // limit (a pixel on the other branch wants a reference of its own), not the rule's:
        // the log formula's ordinary deep view crosses too, and the planted "never a crossing"
        // broke it at 50%. The complex power covers the same `cf_pow_diff`.
        deep_cases.extend(
            pert_cases[11..]
                .iter()
                .map(|(l, f, p, b)| (format!("{l} across the cut"), f.clone(), p.clone(), *b, vec![(-1.0, 0.0)])),
        );
        let mut fe_depth_cases: Vec<String> = Vec::new();
        for (label, formula, params, budget, rays) in &deep_cases {
            let budget = *budget;
            self.render_cfg.max_iter = budget;
            let mut padded = params.clone();
            padded.resize(fractadyne_core::ir::parse::MAX_PARAMS, (0.0, 0.0));
            let Ok(shader) = fractadyne_gpu::custom::build(formula, &padded) else { continue };
            let power = shader.power as f64;
            // The depths. The ring formulas at 1e12×, 1e20× and the deepest of 1e40× and 1e32×
            // (both floatexp as the app picks it) where the view can be judged, else 1e20×
            // alone. At the short budget the view sits on the level curve |z₆₀| = bailout,
            // smooth at these scales, and the band of pixels within 1e-4 of it (in |z|², see
            // `big_eval`) has a FIXED width in c: 27% of a 1e12× view of `sin z + c`
            // (measured: probe margins 6e-5–4e-4 at 1.2e-12 off the curve), more of the
            // quotient's (8e-6–4e-5). Those test at the deepest of 1e12…1e9× where the view can
            // be judged — chosen by the bignum oracle alone, never by what the GPU renders, and
            // every one 1e4× past the f32 wall. The boundaries are found lazily, ray by ray (a
            // bignum sin bisection costs ~1.5 s).
            // Across the cut, only where single precision can still hold a pixel past the jump
            // (see the note at `deep_cases`): 1e5× or 1e4×, the shallowest perturbed depth.
            // After a crossing the pixel carries an O(1) δ and each later step evaluates its
            // function on full-size values in f32: the pixel is iterated at about the DIRECT
            // path's precision. And the view need not hold both statuses: every smooth value on
            // the far side depends on the branch (the planted sqrt broke an ALL-escaping view at
            // 50%).
            let across = label.ends_with("across the cut");
            let candidates: &[f64] = if across {
                &[1.0e5, 1.0e4]
            } else if budget > 60 {
                &[1.0e40, 1.0e32, 1.0e20]
            } else {
                &[1.0e12, 1.0e11, 1.0e10, 1.0e9, 1.0e8, 1.0e7]
            };
            let mut boundaries: Vec<Option<Option<[fractadyne_core::BigFloat; 2]>>> = vec![None; rays.len()];
            let mut found = None;
            'depth: for &mag in candidates {
                for (r, &toward) in rays.iter().enumerate() {
                    let c = boundaries[r]
                        .get_or_insert_with(|| deep_boundary(formula, &padded, power, toward, budget, candidates[0]));
                    if let Some(c) = c.as_ref().filter(|c| decidable_at(formula, &padded, power, c, budget, mag, !across)) {
                        found = Some((c.clone(), toward, mag));
                        break 'depth;
                    }
                }
            }
            let Some((centre, toward, deepest)) = found else {
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Custom formula (GPU)",
                    name: format!("{label}: deep app pipeline = bignum"),
                    params: String::new(),
                    result: format!(
                        "no boundary view decidable in f32 at {:.0e}×–{:.0e}× along {} rays",
                        candidates[0],
                        candidates[candidates.len() - 1],
                        rays.len()
                    ),
                    threshold: "a boundary to test at",
                    pass: false,
                });
                continue;
            };
            let mut mags: Vec<f64> = if budget > 60 { vec![1.0e12, 1.0e20, deepest] } else { vec![deepest] };
            mags.dedup();
            if deepest >= crate::tunables::PERT_FE_THRESHOLD {
                fe_depth_cases.push(format!("{label} at {deepest:.0e}×"));
            }
            self.fractal = FractalKind::Custom;
            self.julia_mode = false;
            self.custom = Some(std::sync::Arc::new(crate::custom_formula::CustomFormula::from_parts(
                label.to_string(),
                padded.clone(),
                formula.clone(),
                shader,
            )));
            for &mag in &mags {
                let mut vp = Viewport::new(N as f64, N as f64);
                vp.center_x = centre[0].clone();
                vp.center_y = centre[1].clone();
                vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * mag));
                vp.precision = fractadyne_core::precision_for_magnification(mag).max(64);
                let mut req = self.current_export_request_for(&vp, false);
                req.width = N;
                req.height = N;
                req.ss = 1;
                let (mode, orbit_len, has_custom) = (req.mode, req.orbit_len, req.custom.is_some());
                let want_mode = if mag >= crate::tunables::PERT_FE_THRESHOLD { 2 } else { 0 };
                let Some(gpu) = st_render_iter(device, queue, &req) else { continue };
                // The floatexp step on every step: mode 2 forced, the df32 tail off (a
                // process-wide switch, restored at once), single pass and in passes. A mode-0
                // request carries everything mode 2 reads (the offsets are mantissas at
                // `delta_exp` on both paths).
                let mut fe_req = req.clone();
                fe_req.mode = 2;
                fractadyne_gpu::set_tail_df32(false);
                let fe_single = st_render_iter(device, queue, &fe_req);
                // Odd windows, several per render at either budget.
                let window = if budget > 60 { 517 } else { 17 };
                let mut passes = Vec::new();
                let fe_chunked = fractadyne_gpu::render_iter_chunked_timed(device, queue, &fe_req, window, &mut passes)
                    .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_chunked, custom floatexp"))
                    .ok();
                fractadyne_gpu::set_tail_df32(true);
                let (Some(fe_single), Some(fe_chunked)) = (fe_single, fe_chunked) else { continue };
                let bit_diffs = |a: &[f32], b: &[f32]| {
                    if a.len() == b.len() {
                        a.iter().zip(b).filter(|(x, y)| x.to_bits() != y.to_bits()).count()
                    } else {
                        usize::MAX
                    }
                };
                let chunk_diffs = bit_diffs(&fe_single, &fe_chunked.pixels);
                // In mode 2 as the app runs it (the tail on), the floatexp steps hand over to
                // the df32 tail mid-orbit — in passes too, where a pass can end on either side.
                let mut app_passes = Vec::new();
                let app_chunk_diffs = if mode == 2 {
                    fractadyne_gpu::render_iter_chunked_timed(device, queue, &req, window, &mut app_passes)
                        .map(|r| bit_diffs(&gpu, &r.pixels))
                        .unwrap_or(usize::MAX)
                } else {
                    0
                };
                let scale = 2f64.powi(req.delta_exp);
                let (sx, sy) = (req.span_mantissa.x / N as f64, req.span_mantissa.y / N as f64);
                const G: usize = 32;
                let samples: Vec<(usize, [fractadyne_core::BigFloat; 2])> = (0..G * G)
                    .map(|k| {
                        let (i, j) = ((k % G) * nn / G + nn / (2 * G), (k / G) * nn / G + nn / (2 * G));
                        let c = [
                            fractadyne_core::add_f64(&centre[0], sx * ((i as f64 + 0.5) - N as f64 * 0.5) * scale, deep_prec),
                            fractadyne_core::add_f64(&centre[1], sy * (N as f64 * 0.5 - (j as f64 + 0.5)) * scale, deep_prec),
                        ];
                        (j * nn + i, c)
                    })
                    .collect();
                let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
                let evals: Vec<(f64, f64)> = std::thread::scope(|s| {
                    let parts: Vec<_> = samples
                        .chunks(samples.len().div_ceil(threads))
                        .map(|part| {
                            let padded = &padded;
                            s.spawn(move || part.iter().map(|(_, c)| big_eval(formula, padded, c, power, budget)).collect::<Vec<_>>())
                        })
                        .collect();
                    parts.into_iter().flat_map(|h| h.join().expect("a bignum oracle thread panicked")).collect()
                });
                // An explosive escape's smooth value moves ~0.1 between f32 and exact (see
                // (b)), so the median bound is the ring formulas' 0.01 only for them.
                let med_tol = if budget > 60 { 0.01 } else { 0.25 };
                // Judged as the twin check judges: the same status and within 2 iterations.
                // Single-precision perturbation drifts from the exact value on pixels escaping
                // late in a chaotic region (Mandelbrot/Tricorn at 1e12×: 0.01–11 iterations on
                // 47 of 1,024, all escaping past iteration 1,860), as the built-ins do there;
                // what this check exists for — the pipeline's mode, reference and module — gets
                // most pixels wrong when it breaks. An offset in the smooth value moves every
                // pixel, so the median error over pixels escaped in both is held to 0.01.
                // → (disagree, judged, escaped, median |Δ|) of one render against the truth.
                let judge = |gpu: &[f32]| {
                    let (mut escaped, mut disagree, mut judged, mut errs) = (0usize, 0usize, 0usize, Vec::new());
                    for ((k, _), &(cpu, margin)) in samples.iter().zip(&evals) {
                        if margin < 1.0e-4 {
                            continue;
                        }
                        judged += 1;
                        let g = gpu[k * 4] as f64;
                        escaped += (cpu >= 0.0) as usize;
                        let same = if cpu < 0.0 || g < 0.0 { (cpu < 0.0) == (g < 0.0) } else { (cpu - g).abs() <= 2.0 };
                        disagree += (!same) as usize;
                        if cpu >= 0.0 && g >= 0.0 {
                            errs.push((cpu - g).abs());
                        }
                    }
                    let median = if errs.is_empty() {
                        f64::INFINITY
                    } else {
                        let mid = errs.len() / 2;
                        *errs.select_nth_unstable_by(mid, f64::total_cmp).1
                    };
                    (disagree, judged, escaped, median)
                };
                let n = samples.len();
                // ≥3/4 of the samples decidable, for enough of them to judge by: a view on the
                // budget's own level curve (as the bisection puts it, since it counts an escape
                // on the last step) keeps a band around it that no f32 escape test decides, a
                // fixed width in c — measured 16–20% of the short-budget views of `√(z⁴ + c)`
                // at 1e10× and the sin/cos formula at 1e12× (822 and 855 of 1,024 judged).
                let judged_ok = |(disagree, judged, escaped, median): (usize, usize, usize, f64)| {
                    judged * 4 >= n * 3
                        && disagree * 50 < judged
                        && median < med_tol
                        && if across { escaped > 0 } else { escaped * 10 > judged && escaped < judged }
                };
                let tol_text = if budget > 60 { "0.01" } else { "0.25" };
                let app = judge(&gpu);
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Custom formula (GPU)",
                    name: format!("{label}: deep app pipeline = bignum at {mag:.0e}×"),
                    params: format!(
                        "boundary toward {}{:+}i, {budget} iter, mode {mode}, ref {orbit_len}, {} of {n} sampled px decidable in f32, {} of them escaped",
                        toward.0, toward.1, app.1, app.2
                    ),
                    result: format!(
                        "{} of {} disagree ({:.2}%), median |Δ| {:.5}{}",
                        app.0,
                        app.1,
                        app.0 as f64 * 100.0 / app.1.max(1) as f64,
                        app.3,
                        if mode == 2 {
                            format!("; in {} passes {app_chunk_diffs} texels differ", app_passes.len())
                        } else {
                            String::new()
                        }
                    ),
                    threshold: format!(
                        "mode {want_mode} with the custom module; ≥75% decidable; <2% differ in status or by >2 iter; median |Δ| < {tol_text}; {}{}",
                        if across { "some escaped (either side of the cut)" } else { ">10% escaped, some interior" },
                        if want_mode == 2 { "; in ≥2 passes 0 texels differ" } else { "" }
                    )
                    .leak(),
                    pass: mode == want_mode
                        && has_custom
                        && judged_ok(app)
                        && (mode != 2 || (app_passes.len() >= 2 && app_chunk_diffs == 0)),
                });
                let fe = judge(&fe_single);
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Custom formula (GPU)",
                    name: format!("{label}: floatexp step (mode 2 forced, df32 tail off) = bignum at {mag:.0e}×"),
                    params: format!(
                        "{budget} iter, ref {orbit_len}, the same samples ({} decidable, {} escaped), and the render in passes of {window}",
                        fe.1, fe.2
                    ),
                    result: format!(
                        "{} of {} disagree ({:.2}%), median |Δ| {:.5}; in {} passes {} texels differ",
                        fe.0,
                        fe.1,
                        fe.0 as f64 * 100.0 / fe.1.max(1) as f64,
                        fe.3,
                        passes.len(),
                        chunk_diffs
                    ),
                    threshold: format!(
                        "as the app pipeline's (median |Δ| < {tol_text}); ≥2 passes, 0 texels differ"
                    )
                    .leak(),
                    pass: judged_ok(fe) && passes.len() >= 2 && chunk_diffs == 0,
                });
            }
        }
        // The fallback above must not quietly drop the floatexp depth for every formula.
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Custom formula (GPU)",
            name: "deep app pipeline reaches the floatexp depth".into(),
            params: String::new(),
            result: if fe_depth_cases.is_empty() { "none".into() } else { fe_depth_cases.join(", ") },
            threshold: "at least one formula tested where the app picks floatexp (≥1e28×)",
            pass: !fe_depth_cases.is_empty(),
        });

        self.render_cfg.max_iter = max_iter;

        // (d) RESUMABLE PASSES: a custom module carries its own chunk pass (`fs_iterate_chunk`
        //     with the generated step spliced in), so a custom view splits its iterations
        //     across passes like a built-in. As for the built-ins ("chunked render is
        //     bit-identical"): odd window sizes, so boundaries land mid-phase for a hybrid, and a
        //     rebase storm (a 97-sample reference) so they land on rebases. Also covered: z_{n-1}
        //     carried across passes (Phoenix's step reads it; the chunk pass keeps it where a
        //     built-in keeps its derivative) and Julia mode (where that slot starts at 1, not 0).
        //     ⚠Each render must SHOW passes: `render_iter_chunked_timed` falls back to one
        //     unbounded dispatch out of scope, which would agree trivially.
        let phoenix = ir::Formula::single(ir::builtin_step(fractadyne_core::formula::PHOENIX).unwrap());
        let hybrid = pert_cases[0].1.clone();
        let chunk_cases: Vec<(&str, ir::Formula, Vec<(f64, f64)>, bool, f64, u32, u32, bool, u32)> = vec![
            // (label, formula, params, julia, magnification, max_iter, window, truncate, mode)
            ("Phoenix step (reads z_{n-1}), direct", phoenix.clone(), vec![], false, 1.0, 2_000, 137, false, 1),
            ("sin z + c (f32 functions), direct", ir::parse::parse("sin(z) + c").unwrap(), vec![], false, 1.0, 600, 37, false, 1),
            ("hybrid Mandelbrot/Burning Ship, direct", hybrid.clone(), vec![], false, 1.0, 2_000, 137, false, 1),
            ("z³ − p·z + c (a parameter), direct", ir::parse::parse("z^3 - p1*z + c").unwrap(), vec![(0.4, 0.0)], false, 1.0, 2_000, 137, false, 1),
            // Julia mode with a step that reads z_{n-1}: the slot carrying it starts at 1 there.
            ("Phoenix step, Julia, direct", phoenix, vec![], true, 1.0, 2_000, 137, false, 1),
            ("hybrid Mandelbrot/Burning Ship, perturbed 1e6×", hybrid.clone(), vec![], false, 1.0e6, 3_000, 517, false, 0),
            ("hybrid Mandelbrot/Burning Ship, 7-sample reference (rebase storm)", hybrid, vec![], false, 1.0e6, 3_000, 517, true, 0),
        ];
        for (label, formula, params, julia, mag, max_iter, window, truncate, want_mode) in chunk_cases {
            let mut padded = params.clone();
            padded.resize(fractadyne_core::ir::parse::MAX_PARAMS, (0.0, 0.0));
            let Ok(shader) = fractadyne_gpu::custom::build(&formula, &padded) else { continue };
            // Perturbed cases sit on the formula's boundary (as (b)); direct ones at home.
            let at = if mag > 1.0e4 { boundary(&formula, &padded, first, max_iter) } else { Some((-0.5, 0.0)) };
            let Some(at) = at else {
                push_check(&mut suite.checks, &mut suite.last_check_t, no_boundary(format!("{label}: chunked = single pass"), first));
                continue;
            };
            self.fractal = FractalKind::Custom;
            self.julia_mode = julia;
            self.julia_c = (0.56667, 0.0); // the classic Phoenix Julia constant (p = −0.5)
            self.custom = Some(std::sync::Arc::new(crate::custom_formula::CustomFormula::from_parts(
                label.to_string(),
                padded.clone(),
                formula.clone(),
                shader,
            )));
            self.render_cfg.max_iter = max_iter;
            let mut vp = Viewport::new(N as f64, N as f64);
            vp.center_x = bf(at.0);
            vp.center_y = bf(at.1);
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * mag));
            vp.precision = fractadyne_core::precision_for_magnification(mag).max(64);
            let mut req = self.current_export_request_for(&vp, julia);
            req.width = N;
            req.height = N;
            req.ss = 1;
            let built_len = req.orbit_len;
            if truncate {
                // 7 samples, not the built-ins' 97: here pixels Zhuoran-rebase about every ten
                // iterations, so a 97-sample cut was never reached (measured: the same 14.9M
                // rebases, the same image). Odd, so the end-of-orbit rebase alternates phase.
                let short: Vec<[f32; 4]> = req.orbit.iter().take(7).copied().collect();
                req.orbit = std::sync::Arc::new(short);
                req.orbit_len = 7;
            }
            let single = st_render_iter(device, queue, &req);
            let mut passes = Vec::new();
            let chunked = fractadyne_gpu::render_iter_chunked_timed(device, queue, &req, window, &mut passes)
                .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_chunked, custom"))
                .ok();
            let (pass, result) = match (&single, &chunked) {
                _ if req.mode != want_mode || req.custom.is_none() => {
                    (false, format!("ran in mode {} (custom module {}), not mode {want_mode}", req.mode, req.custom.is_some()))
                }
                (Some(a), Some(r)) if a.len() == r.pixels.len() => {
                    let diffs = a.iter().zip(&r.pixels).filter(|(x, y)| x.to_bits() != y.to_bits()).count();
                    let px = a.len() / 4;
                    let escaped = (0..px).filter(|&k| a[k * 4] >= 0.0).count();
                    let reb = r.counters[fractadyne_gpu::CTR_REBASE];
                    (
                        diffs == 0 && passes.len() >= 2 && escaped * 10 > px && escaped < px,
                        format!(
                            "mode {}, ref {built_len}→{}, {} passes — {diffs} texels differ; {escaped} of {px} px escaped, rebase {reb}",
                            req.mode,
                            req.orbit_len,
                            passes.len()
                        ),
                    )
                }
                _ => (false, "render failed".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Custom formula (GPU)",
                name: format!("{label}: chunked = single pass"),
                params: format!("{mag:.0e}×, {max_iter} iter, window {window}"),
                result,
                threshold: "0 texels differ, ≥2 passes, >10% escaped, some interior",
                pass,
            });
        }
        self.julia_mode = false;
        self.fractal = FractalKind::Mandelbrot;
    }
}
