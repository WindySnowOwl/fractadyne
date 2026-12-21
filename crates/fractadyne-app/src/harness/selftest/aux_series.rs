//! The self-test group `aux-series` (`--selftest-filter aux-series`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- aux-series: the series prefix must not drop the coloring statistics (A5a) ----
    // A BLA view whose reference escapes early (a SHORT ESCAPER, the deep exterior) runs the
    // series approximation even under a statistics method (`sa_short_escaper`: it seeds δz past
    // an early-iteration glitch), and the seed skips the first `sa_skip` iterations. Stripe,
    // TIA and the orbit trap accumulate over every iteration, so the prefix must reach them as
    // the BLA skips do. Compared as `aux-bla` compares BLA on and off: the colored render with
    // the series as the export builds it, and the same request with the series off. The method
    // is set BEFORE the request is built, as an export does, so the reference, its series and
    // its tree are the ones a real stripe or trap export gets.
    pub(super) fn group_aux_series(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.use_custom_palette = false;
        let saved = (
            self.coloring.color_method,
            self.coloring.stripe_freq,
            self.coloring.trap_type,
            self.coloring.stripe_tail,
            self.coloring.stripe_tail_len,
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.render_cfg.series_approx,
            self.render_cfg.use_bla,
        );
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 20_000; // > 2 × the reference's 3,090: a short escaper
        self.render_cfg.series_approx = true;
        self.render_cfg.use_bla = true;
        let nn = N as usize;
        let mut vp = Viewport::new(N as f64, N as f64);
        vp.center_x = fractadyne_core::parse_bf(SX).unwrap();
        vp.center_y = fractadyne_core::parse_bf(SY).unwrap();
        vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * 1.0e30));
        vp.precision = fractadyne_core::precision_for_magnification(1.0e30);
        let prog = std::sync::atomic::AtomicU32::new(0);
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let rex = |req: &fractadyne_gpu::ExportRequest| {
            fractadyne_gpu::render_export(device, queue, req, &prog, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok().map(|r| r.pixels)
        };
        // The stripe TAIL is a case of its own, and approximate: its window weighs the last
        // iterations before the seed, where each pixel has drifted from the reference the
        // aggregates come from. Measured 0.029 off, so it is held to maxΔ < 0.06 only, enough to
        // catch a prefix that is dropped (0.70). BLA ALONE is exact for it since its nodes carry
        // the window-weighted sum (2026-11-15: 0.23 → 0.0000), and held to < 0.01.
        // The placed traps (F4) too: the prefix the series skips folds the reference's
        // aggregates, which must measure from the moved trap.
        let at = crate::TrapPlace::DEFAULT;
        let turned = crate::TrapPlace { center: [-0.2, 0.15], rotation: 35.0, ..at };
        let ringed = crate::TrapPlace { center: [0.1, 0.4], size: 0.3, ..at };
        for (m, tt, freq, tail, place, label) in [
            (crate::ColorMethod::Stripe, crate::TrapType::Point, 5.0f32, false, at, "stripe"),
            (crate::ColorMethod::Stripe, crate::TrapType::Point, 5.0, true, at, "stripe-tail-16"),
            (crate::ColorMethod::TriangleIneq, crate::TrapType::Point, 1.0, false, at, "triangle-ineq"),
            (crate::ColorMethod::OrbitTrap, crate::TrapType::Point, 1.0, false, at, "orbit-trap-point"),
            (crate::ColorMethod::OrbitTrap, crate::TrapType::Cross, 1.0, false, at, "orbit-trap-cross"),
            (crate::ColorMethod::OrbitTrap, crate::TrapType::Cross, 1.0, false, turned, "orbit-trap-cross-placed"),
            (crate::ColorMethod::OrbitTrap, crate::TrapType::Circle, 1.0, false, ringed, "orbit-trap-circle-placed"),
        ] {
            self.coloring.color_method = m;
            self.coloring.trap_type = tt;
            self.coloring.trap_place = place;
            self.coloring.stripe_freq = freq;
            self.coloring.stripe_tail = tail;
            self.coloring.stripe_tail_len = 16;
            let mut with = self.current_export_request_for(&vp, false);
            with.width = N;
            with.height = N;
            with.ss = 1;
            // The truth: every iteration taken, no series and no BLA skip.
            let mut truth = with.clone();
            truth.sa_skip = 0;
            truth.bla_on = 0;
            // BLA alone (no series), as the view would run without the short-escaper rule.
            let mut bla_only = with.clone();
            bla_only.sa_skip = 0;
            let (skip, bla_on, mode, orbit_len) = (with.sa_skip, with.bla_on, with.mode, with.orbit_len);
            let engaged = skip > 0 && bla_on == 1 && mode == 2;
            let diff = |a: &[f32], b: &[f32]| -> (f32, u64) {
                let (mut maxd, mut nd) = (0.0f32, 0u64);
                for k in 0..a.len().min(b.len()) {
                    let d = (a[k] - b[k]).abs();
                    maxd = maxd.max(d);
                    if d > 0.02 {
                        nd += 1;
                    }
                }
                (maxd, nd)
            };
            let bla_alone_d = match (rex(&bla_only), rex(&truth)) {
                (Some(x), Some(t)) => Some(diff(&x, &t).0),
                _ => None,
            };
            let bla_alone = bla_alone_d.map_or(String::new(), |d| format!("; BLA alone vs truth maxΔ {d:.4}"));
            match (rex(&with), rex(&truth)) {
                (Some(a), Some(b)) if engaged && a.len() == b.len() => {
                    let (maxd, nd) = diff(&a, &b);
                    let chans = (nn * nn * 4) as u64;
                    let pass = if tail {
                        maxd < 0.06 && bla_alone_d.is_some_and(|d| d < 0.01)
                    } else {
                        maxd < 0.1 && nd < chans / 100
                    };
                    push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                        category: "BLA",
                        name: format!("{label}: series prefix == every iteration @1e30×"),
                        params: format!("sa_skip {skip} of orbit {orbit_len}, max_iter 20000, maxΔ {maxd:.4}{bla_alone}"),
                        result: format!("{nd}/{chans} channels >2%"),
                        threshold: if tail {
                            "series engaged, maxΔ<0.06 (the prefix: approximate); BLA alone maxΔ<0.01"
                        } else {
                            "series engaged, maxΔ<0.1, <1% differ"
                        },
                        pass,
                    });
                }
                _ => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "BLA",
                    name: format!("{label}: series prefix == every iteration @1e30×"),
                    params: format!("sa_skip {skip}, orbit {orbit_len}, bla_on {bla_on}, mode {mode}"),
                    result: "render failed, or the series did not engage (not a short escaper here)".into(),
                    threshold: "series engaged",
                    pass: false,
                }),
            }
        }
        (
            self.coloring.color_method,
            self.coloring.stripe_freq,
            self.coloring.trap_type,
            self.coloring.stripe_tail,
            self.coloring.stripe_tail_len,
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.render_cfg.series_approx,
            self.render_cfg.use_bla,
        ) = saved;
        self.coloring.trap_place = crate::TrapPlace::DEFAULT;
    }
}
