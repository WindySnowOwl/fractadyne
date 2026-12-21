//! The self-test `tour-coloring`: in a rendered tour whose keyframes change the coloring (tour format
//! 6), each frame is drawn in the coloring its keyframes have named up to it.
//!
//! A keyframe's `coloring` table replaces the settings it names when the camera arrives there, and
//! a keyframe's `palette_offset` sets the palette's offset (color cycling). The tour here holds one
//! deep view and steps the coloring one keyframe a frame: Smooth, then the stripe average, then the
//! orbit trap's star, then the same with the palette half a cycle on. Each frame is held to a still
//! of the view with those settings put on the coloring directly, not through the tour's keys, so a
//! key read wrongly, a change that came a frame late or an offset left out each shows. The control:
//! from frame 1 on, a frame must be plainly another picture than the frame before's still.

use super::SelfCheck;
use crate::harness::corpus_view::{corpus_field, corpus_view, SEAHORSE_4E12};
use crate::FractalKind;
use crate::{TrapPlace, TrapType};
use fractadyne_core::Viewport;
use super::{push_check, Suite};

const SIZE: [u32; 2] = [160, 90];

/// What each frame's keyframe adds, as the tour's TOML says it.
const KEYFRAMES: [&str; 4] = [
    "palette_offset = 0.0\n",
    "coloring = { method = \"stripe\" }\n",
    "coloring = { method = \"trap\", trap = \"star\" }\n",
    "palette_offset = 0.5\n",
];

/// How many pixels of two RGBA8 pictures differ, as a share; 1 if they are not the same size.
fn apart(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(x, y)| x != y)
        .count() as f64
        / (a.len() / 4) as f64
}

/// The request, rendered, as the PNG of a tour frame holds it.
#[inline(never)]
fn still(
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
    req: &fractadyne_gpu::ExportRequest,
) -> Vec<u8> {
    let (progress, cancel) = (
        std::sync::atomic::AtomicU32::new(0),
        std::sync::atomic::AtomicBool::new(false),
    );
    fractadyne_gpu::render_export(device, queue, req, &progress, &cancel)
        .map(|r| fractadyne_export::to_srgb8_dithered(&r.pixels, r.width))
        .unwrap_or_default()
}

impl crate::FractadyneApp {
    /// The tour's frames, one keyframe each, as RGBA8 from their PNGs, rendered by the tour's own loop.
    #[inline(never)]
    fn tc_tour_frames(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> Result<Vec<Vec<u8>>, String> {
        let dir = std::env::temp_dir().join(format!(
            "fractadyne-selftest-tour-coloring-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut script = format!(
            "format_version = 6\nname = \"Tour coloring check\"\n\n[render]\nsize = \"{}x{}\"\nfps = 1\nss = 1\n\n",
            SIZE[0], SIZE[1]
        );
        for (i, k) in KEYFRAMES.iter().enumerate() {
            script += &format!("[[keyframe]]\nt = {i}\n{k}");
            if i == 0 {
                script += &format!(
                    "re = \"{}\"\nim = \"{}\"\nzoom = \"{}\"\nmax_iter = {}\n",
                    corpus_field(SEAHORSE_4E12, "center_re"),
                    corpus_field(SEAHORSE_4E12, "center_im"),
                    corpus_field(SEAHORSE_4E12, "zoom"),
                    corpus_field(SEAHORSE_4E12, "max_iter")
                );
            }
            script += "\n";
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
            .and_then(|_| {
                self.render_tour_to_dir(&ctx, device, queue, &path, &cfg)
                    .map(|_| ())
            })
            .and_then(|_| {
                (0..KEYFRAMES.len())
                    .map(|i| {
                        let png = dir.join("frames").join(format!("frame_{i:05}.png"));
                        fractadyne_export::read_png_rgba8(&png)
                            .map(|(_, _, px)| px)
                            .map_err(|e| format!("frame {i}: {e}"))
                    })
                    .collect()
            });
        let _ = std::fs::remove_dir_all(&dir);
        frames
    }

    /// A still of the tour's view in each frame's coloring, set on the coloring directly.
    #[inline(never)]
    fn tc_stills(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> (Vec<Vec<u8>>, u32) {
        let v = corpus_view(SEAHORSE_4E12);
        let mut vp = Viewport::new(f64::from(SIZE[0]), f64::from(SIZE[1]));
        vp.set_center_log2mag(v.re, v.im, v.log2mag);
        self.fractal = FractalKind::Mandelbrot;
        self.render_cfg.max_iter = v.iters;
        self.invalidate_refs();
        let mut mode = 9;
        let mut stills = Vec::new();
        for i in 0..KEYFRAMES.len() {
            match i {
                0 => {
                    (self.coloring.color_method, self.coloring.offset) =
                        (crate::ColorMethod::Smooth, 0.0)
                }
                1 => self.coloring.color_method = crate::ColorMethod::Stripe,
                2 => {
                    (self.coloring.color_method, self.coloring.trap_type) =
                        (crate::ColorMethod::OrbitTrap, TrapType::Star)
                }
                _ => self.coloring.offset = 0.5,
            }
            let mut req = self.current_export_request_for(&vp, false);
            (req.width, req.height, req.ss) = (SIZE[0], SIZE[1], 1);
            mode = req.mode;
            stills.push(still(device, queue, &req));
        }
        (stills, mode)
    }

    pub(super) fn tour_coloring_checks(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> Vec<SelfCheck> {
        // Everything a tour render or a still sets, put back after it (as `tour-formula-values` does).
        let saved_spec = self.coloring_spec();
        let saved = (
            (
                self.fractal,
                self.julia_mode,
                self.dual,
                self.julia_c,
                self.viewport.clone(),
            ),
            (
                self.render_cfg.max_iter,
                self.render_cfg.auto_iter,
                self.export.ss,
                self.export.width,
            ),
            (self.watermark, self.show_location, self.custom.clone()),
        );
        (
            self.julia_mode,
            self.dual,
            self.watermark,
            self.show_location,
        ) = (false, false, false, false);
        (self.render_cfg.auto_iter, self.export.ss) = (false, 1);
        self.fractal = FractalKind::Mandelbrot;
        self.custom = None;
        // The coloring both start from: Smooth, nothing fitted to the frame, the star's place its own.
        self.coloring.color_method = crate::ColorMethod::Smooth;
        (self.coloring.normalize_live, self.coloring.normalize_fit) = (false, false);
        self.coloring.trap_type = TrapType::Point;
        self.coloring.trap_place = TrapPlace::DEFAULT;
        self.coloring.offset = 0.0;
        let start = self.coloring_spec();
        let frames = self.tc_tour_frames(device, queue);
        self.apply_coloring_spec(&start);
        self.render_cfg.auto_iter = false;
        let (stills, mode) = self.tc_stills(device, queue);
        let (
            (fractal, julia, dual, c, viewport),
            (iters, auto, ss, width),
            (mark, location, custom),
        ) = saved;
        (
            self.fractal,
            self.julia_mode,
            self.dual,
            self.julia_c,
            self.viewport,
        ) = (fractal, julia, dual, c, viewport);
        (
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.export.ss,
            self.export.width,
        ) = (iters, auto, ss, width);
        (self.watermark, self.show_location) = (mark, location);
        if let Some(f) = &custom {
            crate::calibration::set_custom_factor(f.shader.cost_factor);
        }
        self.custom = custom;
        self.invalidate_refs();
        self.apply_coloring_spec(&saved_spec);

        let params = format!(
            "format 6, {}x{}, ss 1, 3.9e12x; frames: Smooth, the stripe average, the trap's star, the star with palette_offset 0.5",
            SIZE[0], SIZE[1]
        );
        let (pass, result) = match frames {
            Ok(frames) => {
                let own: Vec<f64> = frames
                    .iter()
                    .zip(&stills)
                    .map(|(f, s)| apart(f, s))
                    .collect();
                let before: Vec<f64> = frames
                    .iter()
                    .skip(1)
                    .zip(&stills)
                    .map(|(f, s)| apart(f, s))
                    .collect();
                let show = |v: &[f64]| {
                    v.iter()
                        .map(|x| format!("{:.1}%", x * 100.0))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                (
                    mode != 1
                        && stills.iter().all(|s| !s.is_empty())
                        && own.len() == KEYFRAMES.len()
                        && own.iter().all(|&x| x <= 0.02)
                        && before.len() + 1 == KEYFRAMES.len()
                        && before.iter().all(|&x| x >= 0.25),
                    format!(
                        "mode {mode}; pixels apart from a still in the frame's own coloring: {}; from the frame before's (from frame 1, the control): {}",
                        show(&own),
                        show(&before)
                    ),
                )
            }
            Err(e) => (false, format!("no frames to compare: {e}")),
        };
        vec![SelfCheck {
            category: "Script",
            name: "a rendered tour's frame is drawn in the coloring its keyframes name".into(),
            params,
            result,
            threshold: "a perturbed view; at most 2% of the pixels from its own coloring's still, 25% or more from the frame before's",
            pass,
        }]
    }
}

impl crate::FractadyneApp {
    // ---- A rendered tour's frames are drawn in their keyframes' coloring (format 6, 0.4.0) ----
    // Smooth, the stripe average, the trap's star, then the palette half a cycle on: `tour_coloring`.
    pub(super) fn group_tour_coloring(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.tour_coloring_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
