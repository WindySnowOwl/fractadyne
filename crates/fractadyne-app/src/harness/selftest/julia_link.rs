//! The self-test group `julia-link` (`--selftest-filter julia-link`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- The dual view's Julia pane on the set's palette map (coloring plan C11) ----
    // An export of each pane, both centered on c at 1e5x (so each center pixel is c in its own
    // plane): the set's pixel at c and the Julia pixel at z = c, whose orbit is the set's one
    // step on. Linked, the two centers are one color; unlinked (the CONTROL) they are a step of
    // the palette apart. Under the classic map, and under a fitted range, the set's and the
    // Julia pane's windows set unlike so that only the link can make the colors agree.
    pub(super) fn group_julia_link(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let saved_spec = self.coloring_spec();
        let saved = (self.fractal, self.julia_mode, self.julia_c, self.dual, self.render_cfg.max_iter, self.render_cfg.auto_iter);
        let saved_norm = (self.perf.norm_pal, self.perf.norm_shown, self.perf.norm_grad);
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.dual = true;
        // Outside the set: its critical orbit escapes after 17 iterations (`--render-iter`: the
        // set's count at c 16.90, the Julia count at z = c 15.90).
        self.julia_c = (-0.75, 0.2);
        self.render_cfg.max_iter = 2_000;
        self.render_cfg.auto_iter = false;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.use_custom_palette = false;
        self.coloring.use_duotone = false;
        self.coloring.use_binary = false;
        self.coloring.palette_idx = fractadyne_color::preset_by_id("ember").unwrap_or(0);
        self.coloring.palette_adjust = fractadyne_color::adjust::PaletteAdjust::NEUTRAL;
        // A whole palette in 16 iterations: one iteration is a clear step of it.
        self.coloring.cycle = 1.0;
        self.coloring.iter_div = 1;
        self.coloring.offset = 0.1;
        self.coloring.normalize_live = false;
        self.coloring.normalize_fit = false;
        self.coloring.transfer = fractadyne_core::coloring::Transfer::Linear;
        self.coloring.palette_aa = false;
        let (w, h) = (33u32, 33u32);
        let center = |app: &Self, julia: bool| -> Option<[u8; 3]> {
            let mut vp = Viewport::new(w as f64, h as f64);
            vp.center_x = fractadyne_core::BigFloat::from_f64(-0.75, 64);
            vp.center_y = fractadyne_core::BigFloat::from_f64(0.2, 64);
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0e-5 / h as f64);
            let mut req = app.current_export_request_for(&vp, julia);
            req.width = w;
            req.height = h;
            req.ss = 1;
            let (progress, cancel) = (std::sync::atomic::AtomicU32::new(0), std::sync::atomic::AtomicBool::new(false));
            let r = fractadyne_gpu::render_export(device, queue, &req, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok()?;
            let px = fractadyne_export::to_srgb8(&r.pixels);
            let i = ((h / 2 * w + w / 2) * 4) as usize;
            px.get(i..i + 3).map(|p| [p[0], p[1], p[2]])
        };
        // The largest channel difference between the two centers.
        let apart = |app: &mut Self, linked: bool| -> Option<u8> {
            app.coloring.julia_linked = linked;
            let (a, b) = (center(app, false)?, center(app, true)?);
            Some((0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap_or(0))
        };
        let classic = (apart(self, true), apart(self, false));
        // A fitted range on each pane, unlike: the set's 10..40, the Julia pane's 0..400.
        self.coloring.normalize_fit = true;
        self.perf.norm_pal = [Some((10.0, 40.0)), Some((0.0, 400.0))];
        self.perf.norm_shown = self.perf.norm_pal;
        self.perf.norm_grad = [Some(1.0), Some(1.0)];
        let fitted = (apart(self, true), apart(self, false));
        let maps = (self.export_map(false), {
            self.coloring.julia_linked = true;
            self.export_map(true)
        });
        // …and under a curve (C2): every curve measures from its floor, which the link lowers
        // by one (a square-root map once shifted by a cycle instead: z = c 0.15 of a cycle off).
        self.coloring.transfer = fractadyne_core::coloring::Transfer::Sqrt;
        let curved = (apart(self, true), apart(self, false));
        self.coloring.transfer = fractadyne_core::coloring::Transfer::Linear;
        (self.perf.norm_pal, self.perf.norm_shown, self.perf.norm_grad) = saved_norm;
        (self.fractal, self.julia_mode, self.julia_c, self.dual, self.render_cfg.max_iter, self.render_cfg.auto_iter) = saved;
        self.apply_coloring_spec(&saved_spec);
        let ok = |(linked, unlinked): (Option<u8>, Option<u8>)| linked.is_some_and(|l| l <= 3) && unlinked.is_some_and(|u| u >= 12);
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "consistency",
            name: "a linked Julia pane colors z = c as the set colors c".into(),
            params: "dual view, Julia c = -0.75+0.2i, both panes centered on c at 1e5x, 33x33, ember, Cycle 1; the classic map, then fitted ranges 10..40 (set) and 0..400 (Julia), linear and square root".into(),
            result: format!(
                "largest channel difference between the centers, linked / unlinked: classic {:?} / {:?}, fitted {:?} / {:?}, square root {:?} / {:?}; fitted maps set {:?}, Julia {:?}",
                classic.0, classic.1, fitted.0, fitted.1, curved.0, curved.1, maps.0, maps.1
            ),
            threshold: "linked <= 3 and unlinked >= 12 (the control), all three maps",
            pass: ok(classic) && ok(fitted) && ok(curved),
        });
    }
}
