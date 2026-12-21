//! The self-test group `bla` (`--selftest-filter bla`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- BLA (bilinear approximation): GPU render must match the non-BLA render ----
    // Enable BLA on a deep floatexp (mode 2) Mandelbrot view and compare against the same
    // request with BLA off (SA also off, to isolate BLA). The multi-level skip + escape
    // revert must reproduce the full perturbation everywhere except rare boundary pixels.
    pub(super) fn group_bla(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.use_custom_palette = false;
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 5000;
        self.render_cfg.series_approx = false; // isolate BLA
        self.render_cfg.use_bla = true;
        let nn = N as usize;
        let steep = |px: &[f32], i: usize, j: usize| -> bool {
            let g = px[(j * nn + i) * 4];
            for (di, dj) in [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)] {
                let (ni, nj) = (i as isize + di, j as isize + dj);
                if ni >= 0 && nj >= 0 && (ni as usize) < nn && (nj as usize) < nn {
                    let gn = px[(nj as usize * nn + ni as usize) * 4];
                    if (g < 0.0) != (gn < 0.0) || (g >= 0.0 && gn >= 0.0 && (g - gn).abs() > 2.0) {
                        return true;
                    }
                }
            }
            false
        };
        // Deep 38-digit minibrot nucleus (mode 2, BLA-eligible).
        const NX: &str = "-0.74364388703715887077806454349323251348";
        const NY: &str = "0.131825904205312292821097354874199108694";
        let mut vp = Viewport::new(N as f64, N as f64);
        vp.center_x = fractadyne_core::parse_bf(NX).unwrap();
        vp.center_y = fractadyne_core::parse_bf(NY).unwrap();
        vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * 1.0e30));
        vp.precision = fractadyne_core::precision_for_magnification(1.0e30);
        let mut on = self.current_export_request_for(&vp, false);
        on.width = N;
        on.height = N;
        on.ss = 1;
        let mut off = on.clone();
        off.bla_on = 0;
        let (bla_on, mode) = (on.bla_on, on.mode);
        match (
            st_render_iter(device, queue, &on),
            st_render_iter(device, queue, &off),
        ) {
            (Some(a), Some(b)) if bla_on == 1 && mode == 2 => {
                // Compare all non-boundary pixels (b = non-BLA is the ground-truth mask):
                // interior↔interior and escaped-with-|Δ|<0.5 agree; anything else mismatches.
                let (mut mism, mut esc, mut interior) = (0u64, 0u64, 0u64);
                for j in 0..nn {
                    for i in 0..nn {
                        if steep(&b, i, j) {
                            continue;
                        }
                        let k = j * nn + i;
                        let (ra, rb) = (a[k * 4], b[k * 4]);
                        match (ra < 0.0, rb < 0.0) {
                            (true, true) => interior += 1,
                            (false, false) => {
                                esc += 1;
                                if (ra - rb).abs() > 0.5 {
                                    mism += 1;
                                }
                            }
                            _ => mism += 1,
                        }
                    }
                }
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "BLA",
                    name: "BLA render == non-BLA @1e30×".into(),
                    params: format!("Mandelbrot mode 2, bla_on {bla_on}, {esc} escaped / {interior} interior"),
                    result: format!("{mism} mismatch"),
                    threshold: "bla engaged, 0 mismatch",
                    pass: mism == 0 && (esc + interior) > 0,
                });
            }
            _ => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "BLA",
                name: "BLA render == non-BLA @1e30×".into(),
                params: format!("bla_on {bla_on}, mode {mode}"),
                result: if bla_on == 0 { "BLA did not engage".into() } else { "render failed / wrong mode".into() },
                threshold: "bla engaged, mean<0.5, <2% differ, n>0",
                pass: false,
            }),
        }
        // Escape-path coverage: the nucleus view above is all-interior, so it never exercises
        // BLA's escape-overshoot revert. A deep BOUNDARY view (many escapers) does — BLA on
        // must still match BLA off on every escaped pixel.
        {
            let mut vp = Viewport::new(N as f64, N as f64);
            vp.center_x = fractadyne_core::parse_bf(SX).unwrap();
            vp.center_y = fractadyne_core::parse_bf(SY).unwrap();
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * 1.0e30));
            vp.precision = fractadyne_core::precision_for_magnification(1.0e30);
            let mut on = self.current_export_request_for(&vp, false);
            on.width = N;
            on.height = N;
            on.ss = 1;
            let mut off = on.clone();
            off.bla_on = 0;
            let (bon, mode) = (on.bla_on, on.mode);
            if let (Some(a), Some(b)) = (
                st_render_iter(device, queue, &on),
                st_render_iter(device, queue, &off),
            ) {
                let (mut mism, mut esc) = (0u64, 0u64);
                for j in 0..nn {
                    for i in 0..nn {
                        if steep(&b, i, j) {
                            continue;
                        }
                        let k = j * nn + i;
                        let (ra, rb) = (a[k * 4], b[k * 4]);
                        match (ra < 0.0, rb < 0.0) {
                            (false, false) => {
                                esc += 1;
                                if (ra - rb).abs() > 0.5 {
                                    mism += 1;
                                }
                            }
                            (true, true) => {}
                            _ => mism += 1,
                        }
                    }
                }
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "BLA",
                    name: "BLA escape path == non-BLA @1e30× (boundary)".into(),
                    params: format!("seahorse boundary, mode {mode}, bla_on {bon}, {esc} escaped"),
                    result: format!("{mism} mismatch"),
                    threshold: "bla engaged, escapers>100, 0 mismatch",
                    pass: bon == 1 && mode == 2 && esc > 100 && mism == 0,
                });
            }
        }
        // Multibrot 3–8 (design/power-families.md phase 3, B6): the same question at each
        // power's deep chaotic point, whose pixels escape hundreds to thousands of steps apart —
        // level 0's A = d·Z^(d−1) and radius 2·eps·|Z|/(d−1), and the merge every power shares.
        // And every fold family (phase 4, B7) at a deep point whose pixels are mostly stable,
        // through its real 2×2 tree. A BLA that is no faster proves nothing, so the skips must
        // SHOW (`CTR_BLA_SKIP`). Glitch detection off in both renders: the fold families'
        // requests carry it for the export's corrector, and the question is plain BLA against
        // plain perturbation.
        let prev = self.fractal;
        self.render_cfg.max_iter = 30_000;
        for (kind, x, y) in MULTIBROT_DEEP.iter().chain(FOLD_DEEP.iter()).copied() {
            self.fractal = kind;
            let mut vp = Viewport::new(N as f64, N as f64);
            vp.center_x = fractadyne_core::parse_bf(x).unwrap();
            vp.center_y = fractadyne_core::parse_bf(y).unwrap();
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * 1.0e30));
            vp.precision = fractadyne_core::precision_for_magnification(1.0e30);
            let mut on = self.current_export_request_for(&vp, false);
            on.width = N;
            on.height = N;
            on.ss = 1;
            on.glitch_on = 0;
            let mut off = on.clone();
            off.bla_on = 0;
            let (bon, mode) = (on.bla_on, on.mode);
            let name = format!("{} BLA == non-BLA @1e30× (deep boundary)", kind.name());
            // A fold row's CHAOS FLOOR: the render without BLA, shifted a thousandth of a pixel.
            let fold = fractadyne_core::fold_shape(kind.formula_id()).is_some();
            let shifted = fold.then(|| {
                let mut s = off.clone();
                let [rh, ih, rl, il] = s.ref_offset.to_array();
                let px = s.span_mantissa.x / N as f64;
                s.ref_offset = fractadyne_gpu::RefOffset::from_df32(rh as f64 + rl as f64 + 1.0e-3 * px, ih as f64 + il as f64);
                s
            });
            match (
                fractadyne_gpu::render_iter(device, queue, &on)
                    .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter"))
                    .ok(),
                st_render_iter(device, queue, &off),
            ) {
                (Some(ra), Some(b)) => {
                    let a = &ra.pixels;
                    let skips = ra.counters[fractadyne_gpu::CTR_BLA_SKIP];
                    let count = |a: &[f32]| {
                        let (mut mism, mut esc) = (0u64, 0u64);
                        for j in 0..nn {
                            for i in 0..nn {
                                if steep(&b, i, j) {
                                    continue;
                                }
                                let k = j * nn + i;
                                let (va, vb) = (a[k * 4], b[k * 4]);
                                match (va < 0.0, vb < 0.0) {
                                    (false, false) => {
                                        esc += 1;
                                        if (va - vb).abs() > 0.5 {
                                            mism += 1;
                                        }
                                    }
                                    (true, true) => {}
                                    _ => mism += 1,
                                }
                            }
                        }
                        (mism, esc)
                    };
                    let (mism, esc) = count(a);
                    // ⚠A fold's pixel can be "smooth" (its neighbors within 2 iterations) and still
                    // turn on the DIRECTION of an error far below a pixel — the core traced one
                    // where BLA's state was 4e-12 off and a δc nudge moving it 7e-11 changed
                    // nothing. So a fold row is held to its CHAOS FLOOR, the mismatches of the
                    // same render shifted a thousandth of a pixel: measured 2026-10-01, BLA's
                    // 95 / 1 / 2 / 1 against the shift's 178 / 1 / 6 / 4 (Celtic, Burning Ship
                    // 3, 4, Celtic 5), and 0 wherever the shift gave 0.
                    let floor = shifted.as_ref().and_then(|s| st_render_iter(device, queue, s)).map(|p| count(&p).0);
                    let (ok, threshold) = match floor {
                        Some(fl) => (mism <= fl + fl / 4, "bla engaged and skipping, escapers>100, mismatch ≤ 1.25 × a 0.001-px shift's"),
                        None => (mism == 0, "bla engaged and skipping, escapers>100, 0 mismatch"),
                    };
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "BLA",
                        name,
                        params: format!("mode {mode}, bla_on {bon}, {skips} skips, {esc} smooth escapers"),
                        result: match floor {
                            Some(fl) => format!("{mism} mismatch (a 0.001-px shift: {fl})"),
                            None => format!("{mism} mismatch"),
                        },
                        threshold,
                        pass: bon == 1 && mode == 2 && skips > 0 && esc > 100 && ok,
                    });
                }
                _ => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "BLA",
                    name,
                    params: format!("mode {mode}, bla_on {bon}"),
                    result: "render failed".into(),
                    threshold: "bla engaged and skipping, escapers>100, 0 mismatch",
                    pass: false,
                }),
            }
        }
        // ⭐The folds have no series approximation, so a deep view's INTERIOR ground through every
        // iteration until the 2×2 tree (Burning Ship inside its main body at 1e30×, 30,000
        // iterations: 5.1 s of GPU without it, 4 ms with). Inside each fold's main body (c =
        // 0.1 − 0.05i: off both axes, and off Re z² = 0, where Celtic's fold radius would be 0),
        // every pixel interior in both renders, and the tree carrying them: ≥ 5 skips a pixel.
        for kind in FractalKind::ALL.into_iter().filter(|k| fractadyne_core::fold_shape(k.formula_id()).is_some()) {
            self.fractal = kind;
            let mut vp = Viewport::new(N as f64, N as f64);
            vp.center_x = fractadyne_core::parse_bf("0.1").unwrap();
            vp.center_y = fractadyne_core::parse_bf("-0.05").unwrap();
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * 1.0e30));
            vp.precision = fractadyne_core::precision_for_magnification(1.0e30);
            let mut on = self.current_export_request_for(&vp, false);
            on.width = N;
            on.height = N;
            on.ss = 1;
            on.glitch_on = 0;
            let mut off = on.clone();
            off.bla_on = 0;
            let name = format!("{} BLA carries a deep interior @1e30×", kind.name());
            let threshold = "bla engaged, every pixel interior in both, ≥ 5 skips a pixel";
            match (
                fractadyne_gpu::render_iter(device, queue, &on)
                    .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter"))
                    .ok(),
                st_render_iter(device, queue, &off),
            ) {
                (Some(ra), Some(b)) => {
                    let n = (nn * nn) as u64;
                    let int_a = ra.pixels.iter().step_by(4).filter(|v| **v < 0.0).count() as u64;
                    let int_b = b.iter().step_by(4).filter(|v| **v < 0.0).count() as u64;
                    let skips = ra.counters[fractadyne_gpu::CTR_BLA_SKIP];
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "BLA",
                        name,
                        params: format!("mode {}, bla_on {}, {skips} skips over {n} px", on.mode, on.bla_on),
                        result: format!("interior {int_a} with BLA, {int_b} without"),
                        threshold,
                        pass: on.bla_on == 1 && on.mode == 2 && int_a == n && int_b == n && skips >= 5 * n,
                    });
                }
                _ => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "BLA",
                    name,
                    params: format!("mode {}, bla_on {}", on.mode, on.bla_on),
                    result: "render failed".into(),
                    threshold,
                    pass: false,
                }),
            }
        }
        self.fractal = prev;
        self.render_cfg.max_iter = 5000;
        self.render_cfg.use_bla = false;
        self.render_cfg.series_approx = true;
    }
}
