//! The self-test group `palette-adjust` (`--selftest-filter palette-adjust`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- Brightness, contrast and saturation (user 2026-11-15) ----
    // They rewrite the baked palette table (`PaletteAdjust::apply`), so an export with them is,
    // pixel for pixel, the export without them with each escaped pixel's color put through the
    // adjustment (`PaletteAdjust::color`, whose OKLab math the color crate's unit tests hold to
    // its definition). This holds the app's export to that: point sampled, the palette's
    // anti-aliasing off, at the palette map check's view, the escaped pixels by the count lane.
    // The only difference allowed is the table's interpolation taken before the adjustment
    // rather than after. The CONTROL: the unadjusted export must be plainly another picture.
    pub(super) fn group_palette_adjust(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use fractadyne_color::adjust::PaletteAdjust;
        let saved_spec = self.coloring_spec();
        let saved = (
            self.fractal,
            self.julia_mode,
            self.dual,
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.effects.light,
            self.effects.de,
        );
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.dual = false;
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 8_000;
        self.effects.light = false;
        self.effects.de = false;
        self.coloring.hook.turn_off();
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.use_custom_palette = false;
        self.coloring.use_duotone = false;
        self.coloring.use_binary = false;
        self.coloring.palette_idx = fractadyne_color::preset_by_id("unity").unwrap_or(0);
        self.coloring.normalize_live = false;
        self.coloring.normalize_fit = false;
        let (w, h) = (160u32, 90u32);
        let at = |s: &str| {
            fractadyne_core::parse_bf_prec(s, 256).expect("the tour point's coordinate")
        };
        let mut vp = Viewport::new(w as f64, h as f64);
        vp.set_center_mag(
            at(crate::harness::corpus_view::CORPUS_07_RE),
            at(crate::harness::corpus_view::CORPUS_07_IM),
            1e10,
        );
        let adjust = PaletteAdjust {
            brightness: 0.35,
            contrast: 0.4,
            saturation: 0.6,
        };
        let mut lanes = self.lanes_request_for(&vp, false, None);
        (lanes.width, lanes.height) = (w, h);
        let mut shots = Vec::new();
        for a in [PaletteAdjust::NEUTRAL, adjust] {
            self.coloring.palette_adjust = a;
            let mut req = self.current_export_request_for(&vp, false);
            (req.width, req.height, req.ss) = (w, h, 1);
            req.aa_palette = fractadyne_gpu::PaletteAa::Off;
            let (progress, cancel) = (
                std::sync::atomic::AtomicU32::new(0),
                std::sync::atomic::AtomicBool::new(false),
            );
            shots.push(
                fractadyne_gpu::render_export(device, queue, &req, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok()
                    .map(|x| x.pixels),
            );
        }
        (
            self.fractal,
            self.julia_mode,
            self.dual,
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.effects.light,
            self.effects.de,
        ) = saved;
        self.apply_coloring_spec(&saved_spec);
        let counts: Option<Vec<f32>> = fractadyne_gpu::render_lanes(
            device,
            queue,
            &lanes,
            crate::tunables::CORRECT_WORK_BUDGET,
        ).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_lanes")).ok()
        .map(|r| r.pixels.chunks_exact(4).map(|t| t[0]).collect());
        let (pass, result) = match (&shots[0], &shots[1], &counts) {
            (Some(n), Some(a), Some(counts))
                if n.len() == a.len() && n.len() == counts.len() * 4 && !n.is_empty() =>
            {
                let level = |x: &[f32], y: [f32; 3]| {
                    (0..3)
                        .map(|k| (x[k] - y[k]).abs() * 255.0)
                        .fold(0.0f32, f32::max)
                };
                let (mut escaped, mut bad, mut worst, mut control) =
                    (0usize, 0usize, 0.0f32, 0usize);
                for ((u, v), &count) in n.chunks_exact(4).zip(a.chunks_exact(4)).zip(counts) {
                    if count < 0.0 {
                        continue;
                    }
                    escaped += 1;
                    let d = level(v, adjust.color([u[0], u[1], u[2]]));
                    worst = worst.max(d);
                    bad += (d > 1.0) as usize;
                    control += (level(v, [u[0], u[1], u[2]]) > 1.0) as usize;
                }
                let share = |k: usize| k as f64 / escaped.max(1) as f64;
                (
                    escaped > 1000 && share(bad) <= 0.005 && share(control) >= 0.25,
                    format!(
                        "{:.2}% of {escaped} escaped pixels more than 1 level from the adjusted color (max {worst:.2} levels); the unadjusted export {:.0}% apart",
                        share(bad) * 100.0,
                        share(control) * 100.0
                    ),
                )
            }
            _ => (false, "no render, or no count lane".into()),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "export",
            name: "brightness, contrast and saturation are each color put through the adjustment".into(),
            params: format!(
                "the coloring-method tour's point at 1e10x, {w}x{h}, ss 1, point sampled, unity; brightness 0.35, contrast 0.4, saturation 0.6"
            ),
            result,
            threshold: "over 1000 escaped pixels; at most 0.5% more than 1 level apart; the control 25% or more",
            pass,
        });
    }
}
