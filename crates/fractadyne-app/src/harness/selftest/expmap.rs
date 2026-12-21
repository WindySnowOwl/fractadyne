//! The self-test group `expmap` (`--selftest-filter expmap`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ⭐EXPONENTIAL-MAP STRIPS (`design/zoom-video.md` §7, phase E0's gate; `harness/expmap_check`):
    // a strip's texels against the arbitrary-precision oracle at the points the CPU geometry
    // puts them, in each arithmetic mode a strip renders in, with a quarter-turn control.
    pub(super) fn group_expmap(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let saved = (
            self.fractal,
            self.julia_mode,
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.export.width,
            self.render_cfg.use_bla,
        );
        self.fractal = crate::fractal::FractalKind::Mandelbrot;
        self.julia_mode = false;
        // (regime, center, layout, strip, cap, the mode the strip must render in, BLA asked for
        // (`--bla` / `--no-bla`), and BLA where it is the point). Frames of 160×90 from 1×:
        // 577-texel strips, so each strip is quick and the oracle samples a whole one. A strip in
        // the df32 band renders as floatexp, BLA as asked (`with_strip_arithmetic`): the oracle
        // judges it without BLA, and the check after these the BLA strip against that one. The
        // zoomasm format's octave strips sample texel CORNERS (Kalles Fraktaler's convention):
        // the last case judges that placement.
        use fractadyne_core::StripRows::{Conformal, Octave};
        let cases = [
            ("direct", SX, SY, Conformal, 6u64, 3_000u32, 1u32, true, Some(false)),
            ("df32-band (floatexp, BLA off)", SX, SY, Conformal, 40, 12_000, 2, false, Some(false)),
            ("floatexp", CRX, CRY, Conformal, 93, 30_000, 2, true, None),
            ("zoomasm-layout df32-band", SX, SY, Octave, 40, 12_000, 2, false, Some(false)),
        ];
        for (regime, cx, cy, layout, k, cap, want_mode, use_bla, want_bla) in cases {
            self.render_cfg.use_bla = use_bla;
            let got = self.expmap_strip_check(device, queue, cx, cy, (160.0, 90.0), layout, k, cap, 48);
            let (result, pass) = match &got {
                Ok(c) => (
                    format!(
                        "mode {}, BLA {}{}, {}x{}: {}/{} exact, {} sensitive, {} wrong{}; interior {}/{} agree; NF err {:.4} \
                             [{}]; normals off {} [{}], {} with no finite DE; control differs {}/{}; chunked {}",
                        c.mode,
                        if c.bla { "on" } else { "off" },
                        if c.mode == 1 { "" } else if c.reused { " on the dive's reference" } else { " on ITS OWN reference" },
                        c.width, c.rows, c.matched, c.sampled, c.sensitive, c.wrong.len(),
                        if c.wrong.is_empty() { String::new() } else { format!(" ({})", c.wrong[0]) },
                        c.interior - c.interior_wrong, c.interior, c.nf_err, c.nf_worst, c.normals_bad,
                        c.normal_worst, c.derivative_overflow,
                        c.control_differ, c.sampled, c.chunked_all,
                    ),
                    c.pass() && c.mode == want_mode && want_bla.is_none_or(|b| c.bla == b),
                ),
                Err(e) => (format!("could not render: {e}"), false),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Zoom video",
                name: format!("a {regime} strip matches the oracle where the geometry puts it"),
                params: format!(
                    "strip {k} of a dive into ({cx}, {cy}), 160x90 frames from 1x, cap {cap}, {} strips",
                    if layout == Octave { "octave (texel corners)" } else { "conformal (texel centers)" }
                ),
                result,
                threshold: "rendered in the named mode and BLA state, a perturbation strip on the dive's reference (built 4 strips \
                                deeper); every sampled texel's count exact and fraction within 0.05, \
                                or its smooth count the oracle's within 1e-3 texel; at least 60% exact; interior agrees; \
                                unit normals where the derivative is finite; every tile chunked; the quarter-turn \
                                control differs on at least 30%",
                pass,
            });
        }
        // BLA on a df32-band strip (the dialog's default): the BLA-off strip judged above, with
        // BLA, by the rule the BLA group holds every BLA render to.
        let (k, cap) = (40u64, 12_000u32);
        let (result, pass) = match self.expmap_bla_check(device, queue, SX, SY, (160.0, 90.0), k, cap) {
            Ok(c) => (
                format!(
                    "tables {:?}, mode {}, {} iterations skipped; {} texels compared ({} steep left out): {} mismatch{}",
                    c.tables,
                    c.mode,
                    c.skipped,
                    c.compared,
                    c.steep,
                    c.mismatch,
                    if c.first.is_empty() { String::new() } else { format!(", first {}", c.first) }
                ),
                c.pass(),
            ),
            Err(e) => (format!("could not render: {e}"), false),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Zoom video",
            name: "a df32-band strip with BLA is the strip without it".into(),
            params: format!("strip {k} of a dive into ({SX}, {SY}), 160x90 frames from 1x, cap {cap}, on the dive's reference"),
            result,
            threshold: "a BLA table in the BLA strip only, floatexp, BLA skips iterations; at least 1000 texels off the steep \
                            ones (a neighbor across the boundary or 2+ iterations away), each both interior or both escaped \
                            within 0.5 iteration (the BLA group's rule)",
            pass,
        });
        (
            self.fractal,
            self.julia_mode,
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.export.width,
            self.render_cfg.use_bla,
        ) = saved;
    }
}
