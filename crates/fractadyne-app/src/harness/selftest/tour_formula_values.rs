//! The self-test `tour-formula-values`: in a rendered tour whose custom formula's values change from
//! frame to frame, every frame of a deep view shows its own values.
//!
//! A tour starts the next frame's reference while this one renders. Until 2026-11-30 it built it with
//! this frame's values, and nothing that took it checked them, so a deep frame was drawn about the
//! reference of the values before it: a step came one frame late. The formula here makes that the
//! whole picture: a constant p1 added in every step is in the reference alone, as the step of the
//! pixels' differences from it has no p1. So a frame with a stale reference is the picture of the
//! values it was built for, and each frame is held to a still of its own values and, the control,
//! must be plainly another than one of the frame before's.

use super::SelfCheck;
use crate::custom_formula::CustomFormula;
use crate::harness::corpus_view::{corpus_field, corpus_view, SEAHORSE_4E12};
use crate::FractalKind;
use fractadyne_core::Viewport;
use std::sync::Arc;
use super::{push_check, Suite};

const SIZE: [u32; 2] = [160, 90];
const FORMULA: &str = "z = z^2 + c + p1";
/// Each frame's value of p1: the view is 1e-12 tall.
const VALUES: [(f64, f64); 4] = [(1e-13, 0.0), (-1.5e-13, 1e-13), (-4e-13, 2e-13), (3e-13, -1e-13)];

/// How many pixels of two RGBA8 pictures differ, as a share; 1 if they are not the same size.
fn apart(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(x, y)| x != y).count() as f64 / (a.len() / 4) as f64
}

/// The request, rendered, as the PNG of a tour frame holds it.
#[inline(never)]
fn still(device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, req: &fractadyne_gpu::ExportRequest) -> Vec<u8> {
    let (progress, cancel) = (std::sync::atomic::AtomicU32::new(0), std::sync::atomic::AtomicBool::new(false));
    fractadyne_gpu::render_export(device, queue, req, &progress, &cancel)
        .map(|r| fractadyne_export::to_srgb8_dithered(&r.pixels, r.width))
        .unwrap_or_default()
}

impl crate::FractadyneApp {
    /// The tour's frames, one value each, as RGBA8 from their PNGs, rendered by the tour's own loop.
    #[inline(never)]
    fn tfv_tour_frames(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Result<Vec<Vec<u8>>, String> {
        let dir = std::env::temp_dir().join(format!("fractadyne-selftest-tour-formula-values-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        // Format 3, whose values step at their keyframes: one keyframe a frame.
        let mut script = format!(
            "format_version = 3\nname = \"Tour formula values check\"\n\n[render]\nsize = \"{}x{}\"\nfps = 1\nss = 1\n\n",
            SIZE[0], SIZE[1]
        );
        for (i, (re, im)) in VALUES.iter().enumerate() {
            script += &format!("[[keyframe]]\nt = {i}\nformula_params = [[{re:?}, {im:?}]]\n");
            if i == 0 {
                script += &format!(
                    "re = \"{}\"\nim = \"{}\"\nzoom = \"{}\"\nmax_iter = {}\nformula = \"{FORMULA}\"\n",
                    corpus_field(SEAHORSE_4E12, "center_re"),
                    corpus_field(SEAHORSE_4E12, "center_im"),
                    corpus_field(SEAHORSE_4E12, "zoom"),
                    corpus_field(SEAHORSE_4E12, "max_iter")
                );
            }
        }
        let path = dir.join("tour.toml");
        let ctx = egui::Context::default();
        let cfg = crate::scripting::TourRenderConfig {
            out: Some(dir.join("frames")),
            prefix: Some("frame".into()),
            overwrite: true,
            ..Default::default()
        };
        let frames = std::fs::write(&path, script)
            .map_err(|e| e.to_string())
            .and_then(|_| self.render_tour_to_dir(&ctx, device, queue, &path, &cfg).map(|_| ()))
            .and_then(|_| {
                (0..VALUES.len())
                    .map(|i| {
                        let png = dir.join("frames").join(format!("frame_{i:05}.png"));
                        fractadyne_export::read_png_rgba8(&png).map(|(_, _, px)| px).map_err(|e| format!("frame {i}: {e}"))
                    })
                    .collect()
            });
        let _ = std::fs::remove_dir_all(&dir);
        frames
    }

    /// A still of the tour's view with each of its values.
    #[inline(never)]
    fn tfv_stills(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Result<(Vec<Vec<u8>>, u32), String> {
        let v = corpus_view(SEAHORSE_4E12);
        let mut vp = Viewport::new(f64::from(SIZE[0]), f64::from(SIZE[1]));
        vp.set_center_log2mag(v.re, v.im, v.log2mag);
        self.fractal = FractalKind::Custom;
        self.render_cfg.max_iter = v.iters;
        let formula = CustomFormula::compile(FORMULA, &[])?;
        let mut mode = 9;
        let mut stills = Vec::new();
        for value in VALUES {
            self.custom = Some(Arc::new(formula.with_params(&[value])?));
            self.invalidate_refs();
            let mut req = self.current_export_request_for(&vp, false);
            (req.width, req.height, req.ss) = (SIZE[0], SIZE[1], 1);
            mode = req.mode;
            stills.push(still(device, queue, &req));
        }
        Ok((stills, mode))
    }

    pub(super) fn tour_formula_values_checks(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        // Everything a tour render or a still sets, put back after it (as `tour-trap-fit` does).
        let saved_spec = self.coloring_spec();
        let saved = (
            (self.fractal, self.julia_mode, self.dual, self.julia_c, self.viewport.clone()),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.export.ss, self.export.width),
            (self.watermark, self.show_location, self.custom.clone()),
        );
        (self.julia_mode, self.dual, self.watermark, self.show_location) = (false, false, false, false);
        (self.render_cfg.auto_iter, self.export.ss) = (false, 1);
        self.coloring.color_method = crate::ColorMethod::Smooth;
        (self.coloring.normalize_live, self.coloring.normalize_fit) = (false, false);
        let frames = self.tfv_tour_frames(device, queue);
        self.render_cfg.auto_iter = false;
        let stills = self.tfv_stills(device, queue);
        let ((fractal, julia, dual, c, viewport), (iters, auto, ss, width), (mark, location, custom)) = saved;
        (self.fractal, self.julia_mode, self.dual, self.julia_c, self.viewport) = (fractal, julia, dual, c, viewport);
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.export.ss, self.export.width) = (iters, auto, ss, width);
        (self.watermark, self.show_location) = (mark, location);
        if let Some(f) = &custom {
            crate::calibration::set_custom_factor(f.shader.cost_factor);
        }
        self.custom = custom;
        self.invalidate_refs();
        self.apply_coloring_spec(&saved_spec);

        let params = format!("{FORMULA}, {}x{}, ss 1, 3.9e12x, p1 {VALUES:?}, one frame each", SIZE[0], SIZE[1]);
        let (pass, result) = match (frames, stills) {
            (Ok(frames), Ok((stills, mode))) => {
                let own: Vec<f64> = frames.iter().zip(&stills).map(|(f, s)| apart(f, s)).collect();
                let before: Vec<f64> = frames.iter().skip(1).zip(&stills).map(|(f, s)| apart(f, s)).collect();
                let show = |v: &[f64]| v.iter().map(|x| format!("{:.1}%", x * 100.0)).collect::<Vec<_>>().join(", ");
                (
                    mode != 1
                        && own.len() == VALUES.len()
                        && own.iter().all(|&x| x <= 0.02)
                        && before.len() + 1 == VALUES.len()
                        && before.iter().all(|&x| x >= 0.25),
                    format!(
                        "mode {mode}; pixels apart from a still of the frame's own value: {}; of the frame before's (from frame 1, the control): {}",
                        show(&own),
                        show(&before)
                    ),
                )
            }
            (f, s) => (false, format!("no pictures to compare: {}", f.err().or(s.err()).unwrap_or_default())),
        };
        vec![SelfCheck {
            category: "Script",
            name: "a rendered tour's frame shows its own formula values, not the frame before's".into(),
            params,
            result,
            threshold: "a perturbed view; at most 2% of the pixels from its own value's still, 25% or more from the frame before's",
            pass,
        }]
    }
}

impl crate::FractadyneApp {
    // ---- A rendered tour's frames show their own formula values (2026-11-30) ----
    // Not the frame before's, whose reference the frame after it was given: `tour_formula_values`.
    pub(super) fn group_tour_formula_values(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.tour_formula_values_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
