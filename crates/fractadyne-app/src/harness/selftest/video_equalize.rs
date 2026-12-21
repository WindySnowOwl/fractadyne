//! The self-test group `video-equalize` (`--selftest-filter video-equalize`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    pub(super) fn group_video_equalize(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use fractadyne_core::coloring::Transfer;
        let saved_spec = self.coloring_spec();
        let saved = (self.fractal, self.julia_mode, self.dual, self.effects.light, self.effects.de);
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.dual = false;
        c6b_setup(self);
        let depths: Vec<f64> = (0..=40).map(|i| i as f64 * 0.5).collect();
        // Halfway between distribution anchors (the furthest from either), and on one.
        let mids = [10.125, 10.5, 15.375, 15.5];
        let r = self.video_equalize_check(device, queue, (SX, SY), (640, 360), 20.0, 3_000, &depths, &mids, &[Transfer::Linear, Transfer::Log]);
        (self.fractal, self.julia_mode, self.dual, self.effects.light, self.effects.de) = saved;
        self.apply_coloring_spec(&saved_spec);
        match r {
            Ok((readings, colors)) => {
                let worst = readings.iter().map(|x| x.max).fold(0.0f64, f64::max);
                let worst_mean = readings.iter().map(|x| x.mean).fold(0.0f64, f64::max);
                let control = readings.iter().map(|x| x.control_max).fold(0.0f64, f64::max);
                let at = readings.iter().max_by(|a, b| a.max.total_cmp(&b.max)).map_or(0.0, |x| x.log2mag);
                let cat = readings.iter().max_by(|a, b| a.control_max.total_cmp(&b.control_max)).map_or(0.0, |x| x.log2mag);
                let ms = readings.iter().map(|x| x.ms).fold(0.0f64, f64::max);
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Zoom video",
                    name: "a frame's distribution read from its strips is the frame's own".into(),
                    params: format!(
                        "a dive into ({SX}, {SY}), 640x360 frames from 1x to 2^20, cap 3000; {} depths every half octave; each strip summarized as a video \
                             summarizes it (8 values a block, by area); Equalize colors' remap over the frame's window from it against the assembled frame's \
                             every escaped sample, linear and log, 2 sweeps; the blocks' means alone as the control",
                        readings.len()
                    ),
                    result: format!(
                        "the remap at most {worst:.3} of a sweep from the frame's own (at 2^{at}), {worst_mean:.4} on average over its samples at the \
                             most; the control's {control:.3} (at 2^{cat}); a reading took {ms:.1} ms at most"
                    ),
                    threshold: "at most 0.04 of a sweep anywhere, 0.01 on average at every depth (the live view's own histogram: 0.013 to 0.056); \
                                    the control 0.1 or more somewhere",
                    pass: readings.len() == depths.len() && worst <= 0.04 && worst_mean <= 0.01 && control >= 0.1,
                });
                let line = |c: &crate::harness::video_eq_check::ColorsAt| {
                    format!(
                        "{} at 2^{}: {:.2}% apart (max {:.2} levels), control {:.0}%, the fullest of 16 colors {:.1}% equalized, {:.1}% by the frame's own distribution, {:.1}% fitted (log weight {})",
                        c.transfer.key(),
                        c.log2mag,
                        c.apart * 100.0,
                        c.worst,
                        c.control * 100.0,
                        c.fullest_eq * 100.0,
                        c.fullest_own * 100.0,
                        c.fullest_fit * 100.0,
                        c.log_weight
                    )
                };
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Zoom video",
                    name: "an equalized video frame between two octaves is its definition".into(),
                    params: format!(
                        "the same dive; frames at 2^{:?} (halfway between distribution anchors, a quarter octave apart, and on one), linear and log; \
                             the assembler's colors with the video's map and the anchors' blended distribution against the CPU's reading of the palette at \
                             each escaped sample's equalized position; the share at 0 as the control; equal areas over the window's samples",
                        mids
                    ),
                    result: colors.iter().map(line).collect::<Vec<_>>().join("; "),
                    threshold: "the dissolve's weight 0 or 1 (the CPU's reading applies); at most 0.5% of the escaped samples more than 1 level apart, \
                                    the control 5% or more; equalized, the fullest color at most 1.25/16 (7.8%); fitted, above 1.5/16 (9.4%) somewhere",
                    pass: colors.len() == 2 * mids.len()
                        && colors.iter().all(|c| (c.log_weight == 0.0 || c.log_weight == 1.0) && c.apart <= 0.005 && c.control >= 0.05 && c.fullest_eq <= 1.25 / 16.0)
                        && colors.iter().any(|c| c.fullest_fit > 1.5 / 16.0),
                });
            }
            Err(e) => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Zoom video",
                name: "a frame's distribution read from its strips is the frame's own".into(),
                params: format!("a dive into ({SX}, {SY}), 640x360 frames from 1x to 2^20"),
                result: format!("could not assemble: {e}"),
                threshold: "assembles",
                pass: false,
            }),
        }
    }
}
