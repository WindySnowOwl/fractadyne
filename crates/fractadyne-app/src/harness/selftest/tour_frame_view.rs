//! The self-test `tour-frame-view` (2026-12-16): a rendered tour frame embeds its OWN view in its PNG,
//! the dual view's split and Julia pane included. A dual frame draws its split and its Julia pane from
//! the script (`dual_split`, `julia_view_*`), and the view text read them from the session's own
//! instead: a three-body film frame reopened with the session's split (0.523) and Julia pane.
//!
//! One dual frame at a split of 0.4, its Julia pane at 0.1 - 0.2i, zoom 2, turned 15 degrees, rendered
//! by the tour's own loop while the session's split is 0.6 and its Julia pane is somewhere else: the
//! view in the frame's PNG must carry the script's split and pane (and the main view's center), not
//! the session's. The session's values are set away from the script's on purpose: read from the
//! session, the check fails.

use super::SelfCheck;
use super::{push_check, Suite};

/// The frame's size: a 200x100 dual frame, each pane 100 px tall.
const W: u32 = 200;
const H: u32 = 100;
/// What the script says, and what the session says instead.
const SPLIT: f32 = 0.4;
const SESSION_SPLIT: f32 = 0.6;
const JRE: f64 = 0.1;
const JIM: f64 = -0.2;
const JZOOM: f64 = 2.0;
const JROT: f64 = 15.0;

/// The value of `key` in a view text.
fn field(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        l.strip_prefix(key)
            .and_then(|r| r.strip_prefix('='))
            .map(str::to_string)
    })
}

fn num(text: &str, key: &str) -> Option<f64> {
    field(text, key).and_then(|v| v.parse::<f64>().ok())
}

impl crate::FractadyneApp {
    /// Frame 0 of a one-frame dual tour, rendered by the tour's own loop: the view its PNG carries.
    #[inline(never)]
    fn tfv_tour_frame_view(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> Result<String, String> {
        let dir = std::env::temp_dir().join(format!(
            "fractadyne-selftest-tour-frame-view-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let script = format!(
            "format_version = 12\nname = \"Tour frame view check\"\n\n[render]\nsize = \"{W}x{H}\"\nfps = 1\nss = 1\n\n\
             [[keyframe]]\nt = 0\nfractal = \"Mandelbrot\"\nre = \"-0.5\"\nim = \"0.0\"\nzoom = 1.0\nmax_iter = 200\n\
             dual = true\ndual_split = {SPLIT}\njulia_re = -0.8\njulia_im = 0.156\n\
             julia_view_re = \"{JRE}\"\njulia_view_im = \"{JIM}\"\njulia_view_zoom = {JZOOM}\njulia_view_rotate = {JROT}\n\n\
             [[keyframe]]\nt = 1\n"
        );
        let path = dir.join("tour.toml");
        // Everything a tour render sets, put back after it (as `tour_trap_fit` does).
        let saved = (self.watermark, self.show_location);
        let saved_tour = (
            self.fractal,
            self.julia_mode,
            self.dual,
            self.dual_split,
            self.julia_c,
            self.viewport.clone(),
            self.julia_viewport.clone(),
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.export.ss,
            self.export.width,
        );
        (self.watermark, self.show_location) = (false, false);
        // The session's own split and Julia pane, away from the script's.
        self.dual_split = SESSION_SPLIT;
        self.julia_viewport.set_center_log2mag(
            fractadyne_core::BigFloat::from_f64(0.7, 64),
            fractadyne_core::BigFloat::from_f64(0.7, 64),
            3.0,
        );
        self.julia_viewport.rotation = 0.0;
        let ctx = egui::Context::default();
        let cfg = crate::scripting::TourRenderConfig {
            out: Some(dir.join("frames")),
            prefix: Some("frame".into()),
            overwrite: true,
            ..Default::default()
        };
        let result = std::fs::write(&path, script)
            .map_err(|e| e.to_string())
            .and_then(|_| {
                self.render_tour_to_dir(&ctx, device, queue, &path, &cfg)
                    .map(|_| ())
            })
            .and_then(|_| {
                fractadyne_export::read_png_metadata(&dir.join("frames").join("frame_00000.png"))
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| "the frame's PNG carries no view".to_string())
            });
        (self.watermark, self.show_location) = saved;
        (
            self.fractal,
            self.julia_mode,
            self.dual,
            self.dual_split,
            self.julia_c,
            self.viewport,
            self.julia_viewport,
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.export.ss,
            self.export.width,
        ) = saved_tour;
        let _ = std::fs::remove_dir_all(&dir);
        result
    }

    pub(super) fn tour_frame_view_checks(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> Vec<SelfCheck> {
        let params = format!(
            "a one-frame dual tour, {W}x{H}: dual_split {SPLIT}, the Julia pane at {JRE} {JIM}i, zoom {JZOOM}, turned {JROT} degrees; \
             the session's split {SESSION_SPLIT} and its Julia pane at 0.7 + 0.7i, unturned"
        );
        let (result, pass) = match self.tfv_tour_frame_view(device, queue) {
            Err(e) => (format!("could not render the tour: {e}"), false),
            Ok(view) => {
                let split = num(&view, "dual_split");
                let (jre, jim) = (
                    num(&view, "julia_view_center_re"),
                    num(&view, "julia_view_center_im"),
                );
                let jl2 = num(&view, "julia_view_upp_log2");
                let jrot = num(&view, "julia_view_rotation");
                let cre = num(&view, "center_re");
                // Zoom 1 is four units tall: the Julia pane, H px tall at zoom 2.
                let want_l2 = (4.0 / (JZOOM * H as f64)).log2();
                let near =
                    |v: Option<f64>, w: f64, tol: f64| v.is_some_and(|v| (v - w).abs() <= tol);
                let ok = field(&view, "dual").as_deref() == Some("1")
                    && near(split, SPLIT as f64, 1e-6)
                    && near(jre, JRE, 1e-12)
                    && near(jim, JIM, 1e-12)
                    && near(jl2, want_l2, 1e-9)
                    && near(jrot, JROT, 1e-9)
                    && near(cre, -0.5, 1e-12);
                (
                    format!(
                        "dual {:?}, split {split:?}, Julia pane at {jre:?} {jim:?}, upp log2 {jl2:?} (zoom {JZOOM}: {want_l2:.6}), turned {jrot:?}; \
                         main center_re {cre:?}",
                        field(&view, "dual")
                    ),
                    ok,
                )
            }
        };
        vec![SelfCheck {
            category: "Script",
            name: "a tour frame's PNG carries the frame's own view: the dual split and the Julia pane the script framed".into(),
            params,
            result,
            threshold: "dual=1; the script's split, Julia center, scale and turn (not the session's); the main view's center",
            pass,
        }]
    }
}

impl crate::FractadyneApp {
    // ---- A tour frame's PNG carries the frame's own view (2026-12-16) ----
    // The dual split and the Julia pane the script framed, not the session's: `tour_frame_view`.
    pub(super) fn group_tour_frame_view(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.tour_frame_view_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
