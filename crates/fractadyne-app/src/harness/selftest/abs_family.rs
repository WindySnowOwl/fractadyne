//! The self-test group `abs-family` (`--selftest-filter abs-family`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- abs-family deep zoom: perturbation (df32) vs direct path ----
    // Burning Ship / Celtic / Buffalo are non-analytic: their shader perturbation
    // folds with `diffabs` at the abs cusps. There's no closed-form oracle for an
    // off-axis detail view, so we cross-check the new perturbation path (mode 0)
    // against the trusted direct path (mode 1) at a depth where direct df32 is still
    // accurate (~1e5×). They must agree everywhere except a tiny fraction of
    // fold-crossing pixels (where a diffabs branch flip is an inherent glitch).
    pub(super) fn group_abs_family(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        self.julia_mode = false;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.use_custom_palette = false;
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 2000;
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
        // ⛔⭐A glitch-corrected export keeps its supersampling. Correction runs for every
        // non-holomorphic family (and every Julia view), and it used to iterate and color at ONE
        // sample a pixel whatever the export asked for: a `--ss 2` Burning Ship came out at 1×,
        // and nothing said so. The corrected export at ss=2 must match the plain export at ss=2
        // (the same `fs_color` taps; correction only touches flagged pixels) far more closely
        // than the plain export at ss=1 does — a corrected frame that ignored ss would sit on
        // the ss=1 one instead. The ss=1→2 difference is also the proof the view has sub-pixel
        // detail for supersampling to change.
        // ⚠The view is the antenna's armada at 25×, structured detail in the direct path, where
        // the corrected export is its supersampled base frame colored — the code that lost
        // `ss`. A deep Burning Ship view is chaotic dust (the abs-family view below is a flat
        // field at 2,000 iterations, ss changes nothing), and the correction loop may move a
        // chaotic pixel legitimately, so a deep view would test the noise, not the plumbing.
        {
            use std::sync::atomic::{AtomicBool, AtomicU32};
            let saved_correct = self.render_cfg.glitch_correct;
            self.render_cfg.glitch_correct = true;
            self.fractal = FractalKind::BurningShip;
            let mag = 25.0;
            let mut vp = Viewport::new(N as f64, N as f64);
            vp.center_x = fractadyne_core::parse_bf("-1.755").unwrap();
            vp.center_y = fractadyne_core::parse_bf("-0.03").unwrap();
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * mag));
            vp.precision = fractadyne_core::precision_for_magnification(mag);
            let mut req2 = self.current_export_request_for(&vp, false);
            req2.width = N;
            req2.height = N;
            req2.ss = 2;
            let mut req1 = req2.clone();
            req1.ss = 1;
            let (progress, cancel) = (AtomicU32::new(0), AtomicBool::new(false));
            let plain = |r: &fractadyne_gpu::ExportRequest| {
                fractadyne_gpu::render_export(device, queue, r, &progress, &cancel)
                    .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export"))
                    .ok()
            };
            let applies = self.correction_wanted(false);
            let corrected = self.render_export_corrected(
                device, queue, &vp, false, N, N, Some(&req2), crate::render::CorrectionBudget::UNBOUNDED,
            );
            let (p1, p2) = (plain(&req1), plain(&req2));
            // Mean absolute RGB difference per pixel, linear 0–1.
            let mean_d = |a: &[f32], b: &[f32]| -> f64 {
                let s: f64 = a
                    .chunks_exact(4)
                    .zip(b.chunks_exact(4))
                    .map(|(x, y)| (0..3).map(|c| (x[c] - y[c]).abs() as f64).sum::<f64>() / 3.0)
                    .sum();
                s / (a.len() / 4).max(1) as f64
            };
            let (pass, result) = match (&corrected, &p1, &p2) {
                (Some(c), Some(p1), Some(p2)) if c.pixels.len() == p2.pixels.len() && p1.pixels.len() == p2.pixels.len() => {
                    let to_ss2 = mean_d(&c.pixels, &p2.pixels);
                    let ss_effect = mean_d(&p1.pixels, &p2.pixels);
                    (
                        applies && c.ss == 2 && ss_effect > 1.0e-3 && to_ss2 < 0.1 * ss_effect,
                        format!(
                            "corrected vs plain ss=2: mean Δ {to_ss2:.5}; plain ss=1 vs ss=2: {ss_effect:.5}; corrected reports ss={}",
                            c.ss
                        ),
                    )
                }
                _ => (
                    false,
                    format!(
                        "a render failed or the sizes differ (corrected {}, plain ss=1 {}, plain ss=2 {})",
                        corrected.is_some(),
                        p1.is_some(),
                        p2.is_some()
                    ),
                ),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Glitch",
                name: "a corrected export keeps its supersampling".into(),
                params: format!("Burning Ship {mag}× at -1.755, -0.03, {N}×{N}, ss=2, mode {}, correction applies: {applies}", req2.mode),
                result,
                threshold: "corrected ss=2 within a tenth of the plain ss=1→2 difference of the plain ss=2 export, which must exceed 0.001",
                pass,
            });
            self.render_cfg.glitch_correct = saved_correct;
        }

        // (family, center, mag) — boundary-detail regions rich in escaping pixels. The power
        // families (design/power-families.md B3) each on its own boundary, at a view with smooth
        // escaping pixels to compare (`family_view`).
        let mut abs_cases: Vec<(FractalKind, String, String, f64)> = vec![
            (FractalKind::BurningShip, "-1.7548".into(), "-0.0312".into(), 1.0e5),
            (FractalKind::Celtic, "-1.2566".into(), "0.0480".into(), 1.0e5),
            (FractalKind::Buffalo, "-1.7548".into(), "-0.0312".into(), 1.0e5),
        ];
        for kind in FractalKind::ALL.into_iter().filter(|k| k.power_family().is_some()) {
            match family_view(kind.formula_id(), 1.0e5, N, self.render_cfg.max_iter) {
                Some(at) => abs_cases.push((kind, format!("{:.17}", at.0), format!("{:.17}", at.1), 1.0e5)),
                None => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Abs-family deep zoom",
                    name: format!("{} perturbation vs CPU", kind.name()),
                    params: String::new(),
                    result: "no ray from 0 reaches a boundary with smooth escaping pixels at 1e5×".into(),
                    threshold: "a view to test at",
                    pass: false,
                }),
            }
        }
        for (fractal, cx, cy, mag) in abs_cases {
            self.fractal = fractal;
            let mut vp = Viewport::new(N as f64, N as f64);
            vp.center_x = fractadyne_core::parse_bf(&cx).unwrap();
            vp.center_y = fractadyne_core::parse_bf(&cy).unwrap();
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * mag));
            vp.precision = fractadyne_core::precision_for_magnification(mag);
            let mut pert = self.current_export_request_for(&vp, false);
            pert.width = N;
            pert.height = N;
            pert.ss = 1;
            let mut direct = pert.clone();
            direct.mode = 1; // force the trusted direct df32 path
            // A power family against the CPU's f64 orbit instead: the direct path's c is
            // f32-quantized here (the compiler folds df32; two ulps a pixel at |c| ≈ 1), and at
            // power 8 that quarter pixel moved the mean dwell past the bound (0.89 on a view
            // where the 1e6× twins check matched the CPU to a median 0.0002).
            let power_family = fractal.power_family().is_some();
            let truth = if power_family {
                Some(cpu_family_iter(&pert, fractal.formula_id(), N))
            } else {
                st_render_iter(device, queue, &direct)
            };
            let against = if power_family { "CPU" } else { "direct" };
            if let (Some(a), Some(b)) = (st_render_iter(device, queue, &pert), truth) {
                let (mut sum, mut n, mut big) = (0.0f64, 0u64, 0u64);
                for j in 0..nn {
                    for i in 0..nn {
                        if steep(&a, i, j) {
                            continue;
                        }
                        let k = j * nn + i;
                        let (ra, rb) = (a[k * 4], b[k * 4]);
                        if ra >= 0.0 && rb >= 0.0 {
                            let d = (ra - rb).abs() as f64;
                            sum += d;
                            n += 1;
                            if d > 2.0 {
                                big += 1;
                            }
                        }
                    }
                }
                let mean = if n == 0 { f64::INFINITY } else { sum / n as f64 };
                let frac = if n == 0 { 1.0 } else { big as f64 / n as f64 };
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Abs-family deep zoom",
                    name: format!("{} perturbation vs {against}", fractal.name()),
                    params: format!("{mag:.0e}× at {cx}, {cy}, mode {} vs {against}, n={n}", pert.mode),
                    result: format!("mean Δ={mean:.4} iter, >2iter {:.3}%", frac * 100.0),
                    threshold: "mode 0, mean<0.5, <2% differ, n>0",
                    pass: pert.mode == 0 && n > 0 && mean < 0.5 && frac < 0.02,
                });
            }

            // floatexp (mode 2) vs df32 (mode 0) at a depth both paths handle —
            // validates the new extended-range abs path against the validated df32
            // one (the two carry δz in different representations and must agree).
            let mid_mag = 1.0e10;
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * mid_mag));
            vp.precision = fractadyne_core::precision_for_magnification(mid_mag);
            let mut m0 = self.current_export_request_for(&vp, false);
            m0.width = N;
            m0.height = N;
            m0.ss = 1;
            m0.mode = 0;
            let mut m2 = m0.clone();
            m2.mode = 2;
            if let (Some(a), Some(b)) = (
                st_render_iter(device, queue, &m0),
                st_render_iter(device, queue, &m2),
            ) {
                let (mut sum, mut n, mut big) = (0.0f64, 0u64, 0u64);
                for j in 0..nn {
                    for i in 0..nn {
                        if steep(&a, i, j) {
                            continue;
                        }
                        let k = j * nn + i;
                        let (ra, rb) = (a[k * 4], b[k * 4]);
                        if ra >= 0.0 && rb >= 0.0 {
                            let d = (ra - rb).abs() as f64;
                            sum += d;
                            n += 1;
                            if d > 2.0 {
                                big += 1;
                            }
                        }
                    }
                }
                let mean = if n == 0 { f64::INFINITY } else { sum / n as f64 };
                let frac = if n == 0 { 1.0 } else { big as f64 / n as f64 };
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Abs-family deep zoom",
                    name: format!("{} floatexp vs df32", fractal.name()),
                    params: format!("{mid_mag:.0e}×, mode 2 vs 0, n={n}"),
                    result: format!("mean Δ={mean:.4} iter, >2iter {:.3}%", frac * 100.0),
                    threshold: "mean<0.5, <2% differ, n>0",
                    pass: n > 0 && mean < 0.5 && frac < 0.02,
                });
            }

            // Deep-zoom guard: past the df32 ceiling (~1e28×) the abs families switch
            // to the floatexp (mode 2) diffabs path. It must stay finite (no NaN/inf)
            // at extreme depth — where df32 perturbation would have underflowed to a
            // uniform screen. (Correctness is pinned by the matches above; whether a
            // blindly zoomed-in center lands on detail is not a correctness signal.)
            let deep_mag = 1.0e35;
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * deep_mag));
            vp.precision = fractadyne_core::precision_for_magnification(deep_mag);
            let mut deep = self.current_export_request_for(&vp, false);
            deep.width = N;
            deep.height = N;
            deep.ss = 1;
            if let Some(px) = st_render_iter(device, queue, &deep) {
                let dwell_finite = px.iter().step_by(4).all(|v| v.is_finite());
                let interior = px.iter().step_by(4).filter(|&&v| v < 0.0).count();
                // Detail = spread of escaped dwell. A uniform screen (mode breakdown)
                // would collapse this to ~0; real fractal structure spans many iters.
                let (mut lo, mut hi, mut esc) = (f32::INFINITY, f32::NEG_INFINITY, 0u64);
                for v in px.iter().step_by(4) {
                    if *v >= 0.0 {
                        lo = lo.min(*v);
                        hi = hi.max(*v);
                        esc += 1;
                    }
                }
                let spread = if esc > 0 { (hi - lo) as f64 } else { 0.0 };
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Abs-family deep zoom",
                    name: format!("{} deep finiteness @1e35×", fractal.name()),
                    params: format!("{deep_mag:.0e}×, mode {}", deep.mode),
                    result: format!(
                        "{} dwell, {esc} escaped / {interior} interior, spread {spread:.1} iter",
                        if dwell_finite { "finite" } else { "NON-FINITE!" }
                    ),
                    threshold: "mode 2, all finite",
                    pass: deep.mode == 2 && dwell_finite,
                });
            }
        }

        // ---- Phoenix deep zoom: two-term perturbation vs the trusted direct path ----
        // Phoenix (z' = z² + c − 0.5·z_{n-1}) carries a two-term δz recurrence with a rebased
        // previous term (rebase-to-0 works because the reference's z_{-1} = 0). Validate mode 0
        // (df32) and mode 2 (floatexp) against direct on the smooth region (steep/filament
        // pixels skipped) at 1e5× — deep enough to exercise δz rebasing, shallow enough that
        // direct df32 is still accurate. mode 2 is depth-independent, so it's checked here too.
        {
            self.fractal = FractalKind::Phoenix;
            let mag = 1.0e5;
            let mut vp = Viewport::new(N as f64, N as f64);
            vp.center_x = fractadyne_core::parse_bf("0.0").unwrap();
            vp.center_y = fractadyne_core::parse_bf("0.40").unwrap();
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * mag));
            vp.precision = fractadyne_core::precision_for_magnification(mag);
            let mut base = self.current_export_request_for(&vp, false);
            base.width = N;
            base.height = N;
            base.ss = 1;
            let mut direct = base.clone();
            direct.mode = 1;
            let mut m0 = base.clone();
            m0.mode = 0;
            let mut m2 = base.clone();
            m2.mode = 2;
            let ren = |req: &fractadyne_gpu::ExportRequest| st_render_iter(device, queue, req);
            let cmp = |a: &[f32], b: &[f32]| -> (f64, f64, u64) {
                let (mut sum, mut n, mut big) = (0.0f64, 0u64, 0u64);
                for j in 0..nn {
                    for i in 0..nn {
                        if steep(a, i, j) {
                            continue;
                        }
                        let k = j * nn + i;
                        let (ra, rb) = (a[k * 4], b[k * 4]);
                        if ra >= 0.0 && rb >= 0.0 {
                            let d = (ra - rb).abs() as f64;
                            sum += d;
                            n += 1;
                            if d > 2.0 {
                                big += 1;
                            }
                        }
                    }
                }
                let mean = if n == 0 { f64::INFINITY } else { sum / n as f64 };
                let frac = if n == 0 { 1.0 } else { big as f64 / n as f64 };
                (mean, frac, n)
            };
            if let (Some(d), Some(p0), Some(p2)) = (ren(&direct), ren(&m0), ren(&m2)) {
                let (mean0, frac0, n0) = cmp(&p0, &d);
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Phoenix deep zoom",
                    name: "Phoenix perturbation vs direct".into(),
                    params: format!("1e5×, mode 0 vs 1, n={n0}"),
                    result: format!("mean Δ={mean0:.4} iter, >2iter {:.3}%", frac0 * 100.0),
                    threshold: "mean<0.5, <2% differ, n>0",
                    pass: n0 > 0 && mean0 < 0.5 && frac0 < 0.02,
                });
                let (mean2, frac2, n2) = cmp(&p2, &p0);
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Phoenix deep zoom",
                    name: "Phoenix floatexp vs df32".into(),
                    params: format!("1e5×, mode 2 vs 0, n={n2}"),
                    result: format!("mean Δ={mean2:.4} iter, >2iter {:.3}%", frac2 * 100.0),
                    threshold: "mean<0.5, <2% differ, n>0",
                    pass: n2 > 0 && mean2 < 0.5 && frac2 < 0.02,
                });
            }
        }
    }
}
