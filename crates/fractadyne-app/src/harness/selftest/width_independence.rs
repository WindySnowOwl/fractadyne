//! The self-test group `width-independence` (`--selftest-filter width-independence`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    pub(super) fn group_width_independence(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        const WIX: &str = crate::harness::corpus_view::SEAHORSE_RE_36;
        const WIY: &str = crate::harness::corpus_view::SEAHORSE_IM;
        let (h, narrow, wide) = (128u32, 160u32, 240u32);
        let saved_iter = self.render_cfg.max_iter;
        let saved_auto = self.render_cfg.auto_iter;
        self.render_cfg.auto_iter = false;
        for (label, mag, iter, tol, bound) in [
            ("direct f64 (1e2x)", 1.0e2_f64, 2_000u32, 0usize, "0 texels differ"),
            (
                "perturbation (1e30x)",
                1.0e30_f64,
                60_000u32,
                64usize,
                "<= 64 texels differ (measured glitch noise; a misframing differs in 10,000s)",
            ),
        ] {
            let mut vp = Viewport::new(wide as f64, h as f64);
            vp.center_x = fractadyne_core::parse_bf(WIX).unwrap();
            vp.center_y = fractadyne_core::parse_bf(WIY).unwrap();
            // ⚠upp from the HEIGHT — the anchor the whole check rests on.
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (h as f64 * mag));
            vp.precision = fractadyne_core::precision_for_magnification(mag);
            self.render_cfg.max_iter = iter;
            let (diffs, compared, note) =
                self.selfcheck_width_independence(device, queue, &vp, h, narrow, wide);
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Framing",
                name: format!("a wider canvas contains the narrower one — {label}"),
                params: format!(
                    "{narrow}px vs {wide}px at h={h}, {iter} iter, {compared} texels compared"
                ),
                result: note,
                threshold: bound,
                pass: diffs <= tol,
            });
        }
        self.render_cfg.max_iter = saved_iter;
        self.render_cfg.auto_iter = saved_auto;
    }
}
