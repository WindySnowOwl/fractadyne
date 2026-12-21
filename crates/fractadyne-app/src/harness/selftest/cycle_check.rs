//! The self-test group `cycle-check` (`--selftest-filter cycle-check`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ⭐THE EXACT-REPEAT CHECK (`CYCLE_CHECK`, `cycle_check_on` in mandelbrot.wgsl). A pixel whose
    // z repeats bit for bit in a direct loop can never escape, so it ends there as interior. The
    // claim is "the same picture, sooner", and each half has a vacuous way to pass, so all of it
    // is asserted: the iteration buffer bit for bit with the check off (the single dispatch AND
    // the chunked walk, which carry it separately); pixels that do cycle (else nothing ran); and
    // the time (else the check never fired). It was found on a Multibrot 8 Julia set at
    // c ≈ 0.32295 + 0.98330i (2026-11-06), whose cycling pixels were false interior that the honest
    // step (below) now lets escape; at the same c Multibrot 4's Julia set has REAL interior (6.7%,
    // and double precision agrees), which is what this check needs to cycle.
    pub(super) fn group_cycle_check(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let saved = (self.fractal, self.julia_mode, self.julia_c, self.render_cfg.max_iter, self.render_cfg.auto_iter, self.coloring.color_method);
        self.fractal = FractalKind::from_name("Multibrot 4").unwrap_or(FractalKind::Mandelbrot);
        self.julia_mode = true;
        self.julia_c = MB4_JULIA_C;
        // 20,000, not the 267,346 that found it: with the check off this pass is the old cost,
        // and on a slow card (the GT 710) it must stay well inside the watchdog.
        self.render_cfg.max_iter = 20_000;
        self.render_cfg.auto_iter = false;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        let (w, h) = (256u32, 358u32);
        let mut vp = Viewport::new(w as f64, h as f64);
        vp.center_x = fractadyne_core::BigFloat::from_f64(0.0, 64);
        vp.center_y = fractadyne_core::BigFloat::from_f64(0.0, 64);
        vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(4.0 / h as f64);
        let mut req = self.current_export_request_for(&vp, true);
        req.width = w;
        req.height = h;
        req.ss = 1;
        (self.fractal, self.julia_mode, self.julia_c, self.render_cfg.max_iter, self.render_cfg.auto_iter, self.coloring.color_method) = saved;
        // The GPU's own time for the iterate pass where the device has timestamps (the readback
        // around it is the same either way and would swamp the difference), else the wall: the
        // median of three WARMED passes (`render_iter_timed`). ⛔Not `render_iter`'s, which times
        // a cold pass, and the RX 6800 XT's timestamps read a cold pass far short: this check read
        // 8.12 ms with it against 7.66 ms without there (2026-11-13), both artifacts, where the
        // RTX 3080 read 1.80 against 32.51.
        // Timed in rounds that alternate the two, and judged by the median round
        // (`speed_rounds`): once each, with the check on first, the RX 6800 XT failed 5 of 20 runs
        // at 3.75 to 4.82 times as fast (2026-12-01). The limit was 4, and that card is at about
        // 4.1: the median of rounds was steadier there, and still failed 2 of 10 runs (the least,
        // 3.89; the least single round of 50, 3.62). It is 3 on every card, the user's choice: the
        // RTX 3080 and 3070 are at 17 and 18.5, and a check that never fires should be at 1.
        let timed = |on: bool| {
            fractadyne_gpu::set_cycle_check(on);
            match fractadyne_gpu::render_iter_timed(device, queue, &req, 3) {
                Ok((r, t)) => {
                    let gpu: Vec<f64> = t.iter().map(|x| x[0]).filter(|g| g.is_finite() && *g > 0.0).collect();
                    let mut v: Vec<f64> = if !gpu.is_empty() && gpu.len() == t.len() { gpu } else { t.iter().map(|x| x[1]).collect() };
                    v.sort_by(|a, b| a.total_cmp(b));
                    (Some(r), v.get(v.len() / 2).copied().unwrap_or(f64::NAN))
                }
                Err(_) => (None, f64::NAN),
            }
        };
        // 0: with the check on; 1: with it off. The pictures are each one's first.
        let (mut pictures, mut ms) = ([None, None], [Vec::new(), Vec::new()]);
        for round in 0..speed_rounds::ROUNDS {
            for i in speed_rounds::order(round) {
                let (picture, t) = timed(i == 0);
                pictures[i] = pictures[i].take().or(picture);
                ms[i].push(t);
            }
        }
        let ([on, off], [on_ms, off_ms]) = (pictures, ms);
        let faster = speed_rounds::median_ratio(&off_ms, &on_ms);
        fractadyne_gpu::set_cycle_check(true);
        let walk = fractadyne_gpu::render_iter_chunked(device, queue, &req, 3_000).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_chunked")).ok();
        fractadyne_gpu::set_cycle_check(crate::tunables::cost().cycle_check == 1);
        let differ = |a: &[f32], b: &[f32]| a.iter().zip(b).filter(|(x, y)| x.to_bits() != y.to_bits()).count();
        let (pass, result) = match (&on, &off, &walk) {
            (Some(a), Some(b), Some(c)) if a.pixels.len() == b.pixels.len() && a.pixels.len() == c.pixels.len() => {
                let (d_off, d_walk) = (differ(&a.pixels, &b.pixels), differ(&a.pixels, &c.pixels));
                let cycling = a.pixels.chunks(4).filter(|p| p[0] < 0.0).count();
                (
                    req.mode == 1 && d_off == 0 && d_walk == 0 && cycling > 0 && faster > 3.0,
                    format!(
                        "mode {}; {d_off} texels differ from the check off, {d_walk} from a walk in \
                             3,000-iteration windows; {cycling} interior px; {faster:.2} times as fast; \
                             each round's ms {on_ms:.2?} against {off_ms:.2?}",
                        req.mode
                    ),
                )
            }
            _ => (false, "render failed".into()),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "IterChunk",
            name: "exact-repeat check: the same picture, sooner".into(),
            params: "Multibrot 4 Julia c 0.32295+0.98330i, 256x358, 20k iter, check on/off + 3k windows".into(),
            result,
            threshold: "direct; 0 texels differ either way; interior px > 0; the median of 5 alternated rounds over 3 times as fast",
            pass,
        });
    }
}

impl crate::FractadyneApp {
    // ⭐THE EXACT-REPEAT CHECK IN THE PERTURBATION LOOP, WITH THE ORBIT TRAP (2026-11-07;
    // `cycle_check_on` and `ref_fold`). Mode 0's next step reads only the reference index and δz,
    // so a repeat of both ends the pixel as interior; orbit statistics no longer turn the check
    // off, since by the repeat the trap has seen the whole cycle. Found on a Multibrot 7 orbit-trap
    // view at 6.4e6× and 250,000 iterations, where 0.5% of the samples were interior and took 85%
    // of the frame's iterations. This frame is one of that view's minibrots with the reference
    // inside it, the case the fold exists for: a pixel that follows the reference has an index
    // that only climbs, and without the fold it never repeated (40% of this frame's interior was
    // caught). Asserted as for the direct check, on the COLORED image (the trap colors the
    // interior, so a nearest approach cut short would show): bit for bit with the check off;
    // interior pixels; mode 0; a fold found; and the WORK, the loop trips the shader counts on
    // its 1-in-64 grid. Not the time: a frame this small is one dispatch, as long as its slowest
    // pixel, and a pixel on the minibrot's edge settles too slowly to repeat (measured 29.7 ms
    // against 32.8 ms for a third of the work).
    pub(super) fn group_cycle_check_2(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let saved = (
            self.fractal,
            self.julia_mode,
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.coloring.color_method,
            self.coloring.trap_type,
        );
        self.fractal = FractalKind::from_name("Multibrot 7").unwrap_or(FractalKind::Mandelbrot);
        self.julia_mode = false;
        self.render_cfg.max_iter = 20_000;
        self.render_cfg.auto_iter = false;
        self.coloring.color_method = crate::ColorMethod::OrbitTrap;
        self.coloring.trap_type = crate::TrapType::Point;
        let (w, h) = (256u32, 160u32);
        let span = MB7_MINIBROT_SPAN;
        let mut vp = Viewport::new(w as f64, h as f64);
        vp.center_x = fractadyne_core::parse_bf(MB7_MINIBROT[0]).unwrap();
        vp.center_y = fractadyne_core::parse_bf(MB7_MINIBROT[1]).unwrap();
        vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(span / h as f64);
        vp.precision = fractadyne_core::precision_for_magnification(4.0 / span);
        let mut req = self.current_export_request_for(&vp, false);
        req.width = w;
        req.height = h;
        req.ss = 1;
        (
            self.fractal,
            self.julia_mode,
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.coloring.color_method,
            self.coloring.trap_type,
        ) = saved;
        use std::sync::atomic::{AtomicBool, AtomicU32};
        let (progress, cancel) = (AtomicU32::new(0), AtomicBool::new(false));
        let colored = |on: bool| {
            fractadyne_gpu::set_cycle_check(on);
            fractadyne_gpu::render_export(device, queue, &req, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok()
        };
        let timed = |on: bool| {
            fractadyne_gpu::set_cycle_check(on);
            let t0 = std::time::Instant::now();
            let r = fractadyne_gpu::render_iter(device, queue, &req).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter")).ok();
            let wall = t0.elapsed().as_secs_f64() * 1000.0;
            let ms = r.as_ref().map_or(wall, |r| if r.iterate_ms > 0.0 { r.iterate_ms } else { wall });
            (r, ms)
        };
        let _warm = timed(true);
        let (raw, on_ms) = timed(true);
        let (_, off_ms) = timed(false);
        let (img_on, img_off) = (colored(true), colored(false));
        fractadyne_gpu::set_cycle_check(crate::tunables::cost().cycle_check == 1);
        let fold = req.ref_fold();
        let differ = |a: &[f32], b: &[f32]| a.iter().zip(b).filter(|(x, y)| x.to_bits() != y.to_bits()).count();
        let (pass, result) = match (&raw, &img_on, &img_off) {
            (Some(r), Some(a), Some(b)) if a.pixels.len() == b.pixels.len() => {
                let d = differ(&a.pixels, &b.pixels);
                let interior = r.pixels.chunks(4).filter(|p| p[0] < 0.0).count();
                let trips =
                    |x: &fractadyne_gpu::ExportResult| fractadyne_gpu::StepStats::from_u64_slots(&x.counters).executed;
                let (t_on, t_off) = (trips(a), trips(b));
                (
                    req.mode == 0 && d == 0 && interior > 0 && fold[1] > 0 && t_off > 0 && t_on * 2 < t_off,
                    format!(
                        "mode {}; {d} colored px differ from the check off; {interior} interior px; \
                             reference period {} from sample {}; {t_on} loop trips against {t_off} (1 px \
                             in 64); {on_ms:.2} ms against {off_ms:.2} ms",
                        req.mode,
                        fold[1],
                        fold[0].saturating_sub(fold[1]),
                    ),
                )
            }
            _ => (false, "render failed".into()),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "IterChunk",
            name: "exact-repeat check in perturbation: the same trap picture, sooner".into(),
            params: "Multibrot 7 minibrot at 0.7740990+0.2441822i, 7.2e7x, 256x160, 20k iter, trap".into(),
            result,
            threshold: "mode 0; 0 px differ; interior px > 0; reference folded; trips on < off / 2",
            pass,
        });
    }
}
