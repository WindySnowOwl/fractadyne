//! The self-test group `trap-tail` (`--selftest-filter trap-tail`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- the trap's tail draws a deep view again (coloring plan F4, part 5) ----
    // The coloring matrix's known-flat trap cells: at the seahorse at 1e20x every pixel's orbit
    // follows the reference for all but its last iterations and comes nearest the trap in that
    // shared stretch, so the whole orbit's nearest approach is nearly one value (the study,
    // 2026-11-26: the line trap's spread 0.000 whole, 8.1 at a tail of 256). With the tail the
    // picture has its structure back. This view runs the df32 loop, every iteration aging its
    // hits; `aux-bla` holds the BLA fold of the aged lanes to it at 1e30x.
    pub(super) fn group_trap_tail(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use crate::TrapType as T;
        let saved = (
            (self.fractal, self.julia_mode, self.coloring.color_method, self.coloring.trap_type, self.coloring.trap_place),
            (self.coloring.trap_tail, self.coloring.trap_tail_len, self.coloring.use_custom_palette, self.coloring.interior),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.series_approx, self.render_cfg.use_bla),
        );
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.color_method = crate::ColorMethod::OrbitTrap;
        self.coloring.interior = None;
        self.coloring.use_custom_palette = false;
        self.coloring.trap_place = crate::TrapPlace::DEFAULT;
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 12_000;
        self.render_cfg.series_approx = true;
        self.render_cfg.use_bla = true;
        let (w, h) = (320u32, 200u32);
        let progress = std::sync::atomic::AtomicU32::new(0);
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let at = |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the view's coordinate");
        let mut vp = Viewport::new(w as f64, h as f64);
        vp.set_center_mag(at(crate::harness::corpus_view::SEAHORSE_RE_37), at(crate::harness::corpus_view::SEAHORSE_IM), 1.0e20);
        for (shape, name) in [(T::Line, "line"), (T::Point, "point")] {
            self.coloring.trap_type = shape;
            let mut shots = Vec::new();
            for tail in [false, true] {
                self.coloring.trap_tail = tail;
                self.coloring.trap_tail_len = 256;
                let mut r = self.current_export_request_for(&vp, false);
                r.width = w;
                r.height = h;
                r.ss = 1;
                shots.push(match fractadyne_gpu::render_export(device, queue, &r, &progress, &cancel) {
                    Ok(x) => {
                        let bytes: Vec<u8> = x.pixels.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8).collect();
                        Some((frame::coherence(&bytes).0, bytes))
                    }
                    Err(e) => {
                        crate::harness::selftest::gpu_error(&e, "render_export");
                        None
                    }
                });
            }
            let (off, on) = (shots[0].as_ref().map(|s| s.0), shots[1].as_ref().map(|s| s.0));
            // Twice `frame::coherent`'s bar for a picture rather than a fill, and four times the
            // frame without the tail (the palette's fixed rate here, not fitted: on the RTX 3080 the
            // line 0.39 to 10.8, the point 0.02 to 4.1).
            let pass = matches!((off, on), (Some(a), Some(b)) if b >= 2.0 && b >= 4.0 * a.max(0.5));
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "consistency",
                name: format!("the trap's tail draws the {name} trap at the seahorse at 1e20x, flat without it"),
                params: "320x200, 12,000 iterations, the tail 256; the frame's luminance spread".into(),
                result: format!("spread without the tail {off:.2?}, with it {on:.2?}"),
                threshold: "with the tail at least 2 (twice a picture's bar), and four times without it",
                pass,
            });
        }
        (
            (self.fractal, self.julia_mode, self.coloring.color_method, self.coloring.trap_type, self.coloring.trap_place),
            (self.coloring.trap_tail, self.coloring.trap_tail_len, self.coloring.use_custom_palette, self.coloring.interior),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.series_approx, self.render_cfg.use_bla),
        ) = saved;
    }
}
