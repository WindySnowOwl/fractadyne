//! The self-test group `tour-equalize` (`--selftest-filter tour-equalize`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- Equalize colors in tours and zoom videos (coloring plan C6b) ----
    pub(super) fn group_tour_equalize(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let saved_spec = self.coloring_spec();
        let saved = (self.fractal, self.julia_mode, self.dual, self.julia_c, self.viewport.clone(), self.render_cfg.max_iter, self.render_cfg.auto_iter);
        let saved_more = (self.export.ss, self.export.width, self.watermark, self.show_location, self.effects.light, self.effects.de);
        c6b_setup(self);
        // The frame rebuilt from it must be the loop's: no mark on it, no location stamp.
        (self.watermark, self.show_location) = (false, false);
        let r = self.tour_equalize_check(device, queue);
        (self.fractal, self.julia_mode, self.dual, self.julia_c, self.viewport, self.render_cfg.max_iter, self.render_cfg.auto_iter) = saved;
        (self.export.ss, self.export.width, self.watermark, self.show_location, self.effects.light, self.effects.de) = saved_more;
        self.apply_coloring_spec(&saved_spec);
        let (result, pass) = match &r {
            Ok(c) => (
                format!(
                    "{} frames; the anchor file version {:?} with {} distributions; from it {} of 7 frames identical, frames 2..5 alone {} of 3; \
                         the middle frame rebuilt with the anchors' blend {} bytes apart, with the first keyframe's distribution {:.0}% of its pixels apart, \
                         the second's {:.0}%, none {:.0}%; Equalize colors off {:.1} levels from it",
                    c.frames,
                    c.file_version,
                    c.file_distributions,
                    c.from_file_same,
                    c.shard_same,
                    c.blend_bytes_apart,
                    c.first_apart * 100.0,
                    c.second_apart * 100.0,
                    c.none_apart * 100.0,
                    c.control_mean
                ),
                c.pass(),
            ),
            Err(e) => (format!("could not render the tour: {e}"), false),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Script",
            name: "a tour's frames are equalized by their keyframes' distributions, blended at their time".into(),
            params: "Seahorse Valley 2x to 200x in 2 s, 7 frames at 160x90, normalized, Equalize colors 100%, 2 sweeps, unity, point sampled; \
                         rendered here, from --dump-norm-anchors' file, as frames 2..5 alone, and with Equalize colors off; frame 3 (halfway) rebuilt \
                         through the frame loop's setup with the blend, either keyframe's distribution and none"
                .into(),
            result,
            threshold: "7 frames; the file version 2 with both distributions; every frame from the file and of the run identical; the blend's \
                            rebuild identical (0 bytes), each other rebuild 5% or more of its pixels apart; off 2 levels or more apart",
            pass,
        });
    }
}
