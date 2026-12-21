//! The self-test group `multibrot-sa` (`--selftest-filter multibrot-sa`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- series approximation engages for the Multibrot families ----
    // The order-3 coefficient recurrence for z^d is validated exactly in fractadyne-core;
    // here we confirm the app actually selects SA for these formulas (skip > 0) and the
    // GPU render is finite and bit-consistent with an SA-off render (the seed shader code
    // is formula-agnostic, already validated for Mandelbrot in modes 0 and 2).
    // ⛔A SEED PAST THE BAILOUT (found 2026-10-01, design/power-families.md phase 2). The walk
    // stops at the REFERENCE's escape, |Z|² > 1e12, so a skip could land two samples before
    // the reference's end with |Z| far past 256; the GPU's first test of the seeded pixel, a
    // step later, squared |z| past f32: |z|² = ∞, every smooth value −∞, a black frame —
    // Multibrot 5 at its first row's view here (a released family), Multibrot 6 at its deep
    // point at 1e45×. `sa_seed_max2` bounds the seed. These views are featureless, every pixel
    // escaping on the reference's own step, so ONE interior or non-finite pixel is the bug.
    pub(super) fn group_multibrot_sa(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let render = |req: &fractadyne_gpu::ExportRequest| st_render_iter(device, queue, req);
        let prev = self.fractal;
        self.julia_mode = false;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.use_custom_palette = false;
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 30_000;
        self.render_cfg.series_approx = true;
        // BLA subsumes SA in floatexp: with a tree built no seed is walked (phase 3). The
        // seed is what this asks about, so the tree is kept out of these views.
        let saved_bla = self.render_cfg.use_bla;
        self.render_cfg.use_bla = false;
        let mut rows: Vec<(FractalKind, String, String, f64)> = Vec::new();
        for kind in [
            FractalKind::Multibrot4,
            FractalKind::Multibrot5,
            FractalKind::Multibrot6,
            FractalKind::Multibrot7,
            FractalKind::Multibrot8,
        ] {
            if let Some(at) = family_view(kind.formula_id(), 1.0e5, N, 3_000) {
                rows.push((kind, format!("{:.17}", at.0), format!("{:.17}", at.1), 1.0e40));
            }
        }
        let (k6, x6, y6) = MULTIBROT_DEEP[3];
        debug_assert!(k6 == FractalKind::Multibrot6);
        rows.push((k6, x6.into(), y6.into(), 7.5e44));
        for (kind, x, y, mag) in rows {
            self.fractal = kind;
            let mut req = make(self, &x, &y, mag);
            req.max_iter = 30_000;
            let name = format!("{} SA seed stays in f32 range ({mag:.1e}×, featureless)", kind.name());
            let params = format!("mode {}, skip {} of a {}-sample reference", req.mode, req.sa_skip, req.orbit_len);
            match render(&req) {
                Some(px) => {
                    let v: Vec<f32> = px.iter().step_by(4).copied().collect();
                    let bad = v.iter().filter(|x| !(x.is_finite() && **x >= 0.0)).count();
                    let engaged = req.sa_skip > 0 && req.orbit_len < req.max_iter;
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Series approximation",
                        name,
                        params,
                        result: format!("{bad} of {} pixels interior or non-finite", v.len()),
                        threshold: "SA engaged, the reference escapes, every pixel escapes finite",
                        pass: engaged && bad == 0,
                    });
                }
                None => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Series approximation",
                    name,
                    params,
                    result: "render failed".into(),
                    threshold: "SA engaged, the reference escapes, every pixel escapes finite",
                    pass: false,
                }),
            }
        }
        self.render_cfg.use_bla = saved_bla;
        self.fractal = prev;
    }
}

impl crate::FractadyneApp {
    pub(super) fn group_multibrot_sa_2(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        self.julia_mode = false;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.use_custom_palette = false;
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 4000;
        // Hermeticity (the v0.2.1 lesson, second occurrence): this check READS
        // `render_cfg.series_approx` via `current_export_request_for` — a session saved with
        // SA disabled (e.g. by tooling that stages the session file) made all three checks
        // report "SA did not engage" with no code defect present. Pin it like `color_method`.
        self.render_cfg.series_approx = true;
        // (fractal, center, a boundary view). The INTERIOR view (0.2, 0.1) is the original
        // three rows: every pixel stays interior through a skip of 3,999, and SA on and off
        // must agree exactly. ⚠It has no escaping pixel, so it could not see an SA that
        // misplaces an escape (found 2026-10-01, design/power-families.md phase 2, when
        // Multibrot 6–8 joined). So every power also gets a BOUNDARY view (`family_view`).
        // There SA on and off part on thousands of pixels — 4,555 of Multibrot 3's, 13,078 of
        // 4's — nearly all steep, and by the CPU's f64 orbit EQUALLY right: at the pixels
        // smooth by the CPU's own neighbors, SA on was wrong at 182 / 81 / 242 / 31 / 0 / 3
        // (Multibrot 3–8), SA off at 190 / 76 / 226 / 32 / 0 / 3. A 4,000-step boundary view is
        // chaotic, and a seed within 2^EPS of the stepped δ is one rounding more. So the
        // boundary row asks the question that has an answer: is SA any worse than no SA,
        // against an independent truth, where that truth is sure of itself.
        let mut sa_cases: Vec<(FractalKind, String, String, bool)> = vec![
            (FractalKind::Multibrot3, "0.2".into(), "0.1".into(), false),
            (FractalKind::Multibrot4, "0.2".into(), "0.1".into(), false),
            (FractalKind::Multibrot5, "0.2".into(), "0.1".into(), false),
        ];
        for kind in [
            FractalKind::Multibrot3,
            FractalKind::Multibrot4,
            FractalKind::Multibrot5,
            FractalKind::Multibrot6,
            FractalKind::Multibrot7,
            FractalKind::Multibrot8,
        ] {
            match family_view(kind.formula_id(), 1.0e7, N, self.render_cfg.max_iter) {
                Some(at) => sa_cases.push((kind, format!("{:.17}", at.0), format!("{:.17}", at.1), true)),
                None => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Series approximation",
                    name: format!("{} SA no worse than SA-off vs CPU @1e7× (boundary)", kind.name()),
                    params: String::new(),
                    result: "no ray from 0 reaches a boundary with smooth escaping pixels at 1e7×".into(),
                    threshold: "a view to test at",
                    pass: false,
                }),
            }
        }
        for (fractal, cx, cy, boundary) in sa_cases {
            let name = if boundary {
                format!("{} SA no worse than SA-off vs CPU @1e7× (boundary)", fractal.name())
            } else {
                format!("{} SA engages + matches SA-off @1e7×", fractal.name())
            };
            self.fractal = fractal;
            let mut vp = Viewport::new(N as f64, N as f64);
            vp.center_x = fractadyne_core::parse_bf(&cx).unwrap();
            vp.center_y = fractadyne_core::parse_bf(&cy).unwrap();
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * 1.0e7));
            vp.precision = fractadyne_core::precision_for_magnification(1.0e7);
            let mut on = self.current_export_request_for(&vp, false);
            on.width = N;
            on.height = N;
            on.ss = 1;
            let mut off = on.clone();
            off.sa_skip = 0;
            let (skip, mode) = (on.sa_skip, on.mode);
            match (
                st_render_iter(device, queue, &on),
                st_render_iter(device, queue, &off),
            ) {
                (Some(a), Some(b)) if skip > 0 && mode == 0 && !boundary => {
                    let finite = a.iter().step_by(4).all(|v| v.is_finite());
                    let (mut mism, mut esc) = (0u64, 0u64);
                    for i in 0..(a.len() / 4) {
                        let (ra, rb) = (a[i * 4], b[i * 4]);
                        let (ia, ib) = (ra < 0.0, rb < 0.0);
                        if ia != ib {
                            mism += 1;
                        } else if !ia {
                            esc += 1;
                            if (ra - rb).abs() > 0.5 {
                                mism += 1;
                            }
                        }
                    }
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Series approximation",
                        name,
                        params: format!("mode {mode}, skip {skip} of {} iter, {esc} escaped", on.max_iter),
                        result: format!("{mism} mismatch, {}", if finite { "finite" } else { "NON-FINITE!" }),
                        threshold: "skip>0, mode 0, finite, 0 mismatch",
                        pass: finite && mism == 0,
                    });
                }
                (Some(a), Some(b)) if skip > 0 && mode == 0 => {
                    let finite = a.iter().step_by(4).all(|v| v.is_finite());
                    let esc = a.iter().step_by(4).filter(|v| **v >= 0.0).count();
                    let nn = N as usize;
                    let t = cpu_family_iter(&on, fractal.formula_id(), N);
                    // The truth is sure of a pixel whose CPU neighbors agree with it (same
                    // class, within 2 iterations: the BLA check's "steep", inverted).
                    let sure = |k: usize| -> bool {
                        let (i, j) = (k % nn, k / nn);
                        let g = t[k * 4];
                        [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)].iter().all(|&(di, dj)| {
                            let (ni, nj) = (i as isize + di, j as isize + dj);
                            if ni < 0 || nj < 0 || ni as usize >= nn || nj as usize >= nn {
                                return true;
                            }
                            let gn = t[(nj as usize * nn + ni as usize) * 4];
                            (g < 0.0) == (gn < 0.0) && (g < 0.0 || (g - gn).abs() <= 2.0)
                        })
                    };
                    let wrong = |px: &[f32], k: usize| {
                        let (p, q) = (px[k * 4], t[k * 4]);
                        (p < 0.0) != (q < 0.0) || (p >= 0.0 && (p - q).abs() > 0.5)
                    };
                    let (mut n_sure, mut on_wrong, mut off_wrong) = (0u64, 0u64, 0u64);
                    for k in (0..nn * nn).filter(|&k| sure(k)) {
                        n_sure += 1;
                        on_wrong += u64::from(wrong(&a, k));
                        off_wrong += u64::from(wrong(&b, k));
                    }
                    // Two draws of the same sensitive set differ by tens (226 against 242);
                    // a seed that is wrong is wrong at thousands of pixels.
                    let bound = off_wrong + off_wrong / 4 + 10;
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "Series approximation",
                        name,
                        params: format!(
                            "mode {mode}, skip {skip} of {} iter, {esc} escaped, CPU sure of {n_sure} px",
                            on.max_iter
                        ),
                        result: format!(
                            "wrong vs CPU: SA on {on_wrong}, SA off {off_wrong}, {}",
                            if finite { "finite" } else { "NON-FINITE!" }
                        ),
                        threshold: "skip>0, mode 0, finite, escapes, CPU sure of ≥ 2,000 px, SA on ≤ 1.25 × SA off + 10",
                        pass: finite && esc > 0 && n_sure >= 2_000 && on_wrong <= bound,
                    });
                }
                _ => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Series approximation",
                    name,
                    params: format!("mode {mode}, skip {skip}"),
                    result: if skip == 0 { "SA did not engage (skip=0)".into() } else { "render failed / wrong mode".into() },
                    threshold: "skip>0, mode 0, finite, 0 mismatch",
                    pass: false,
                }),
            }
        }
    }
}
