//! The self-test `formula-params`: a custom formula's parameters, which its shader reads from the
//! iterate uniform (`IterU.cparam`, 2026-11-30), are the values it is given, in every mode.
//!
//! Each formula's module is built with OTHER values, and then given the ones it is drawn with
//! (`CustomFormula::with_params`), as a slider gives them: a step that did not read the uniform would
//! draw the others. Its picture is held to the same formula with those values written into its TEXT,
//! whose module has them as constants: another module, with the same arithmetic, so the two can
//! differ only as the shader compiler treats a constant and a uniform. And the values must matter:
//! the picture of the others must be plainly another, and so must the key the app tells pictures
//! apart by (`custom_key_for`), which walks, tiles and caches go by: the module's own is the same.

use super::SelfCheck;
use crate::custom_formula::CustomFormula;
use crate::harness::corpus_view::{corpus_view, CorpusView, DEEP_9E43, SEAHORSE_4E12};
use crate::FractalKind;
use fractadyne_core::Viewport;
use std::sync::Arc;
use super::{push_check, Suite};

/// Small: a custom formula skips nothing, so a deep frame costs all its iterations.
const SIZE: [u32; 2] = [96, 72];

/// One formula: what it covers, its text with parameters and with the values written in, the values
/// it is drawn with and the others its module is built with, and the view.
struct Case {
    name: &'static str,
    text: &'static str,
    written: &'static str,
    values: &'static [(f64, f64)],
    others: &'static [(f64, f64)],
    /// `None`: at home, 200 iterations.
    view: Option<CorpusView>,
    /// The mode it must run in: 1 direct, 0 df32, 2 floatexp.
    mode: u32,
}

impl crate::FractadyneApp {
    /// The group's checks (see the module).
    pub(super) fn formula_params_checks(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        // At a deep view p1 = 1 is z² + c, whose picture is there, and the perturbed step reads it
        // (p1·δc); the others move the picture right out of the view. The real formulas' steps are
        // what the first three check.
        let deep = |view: &str| Some(corpus_view(view));
        let cases = [
            Case {
                name: "both parts of two parameters, direct",
                text: "z = z^3 + 3*(p1 + p2*c)*z^2 + c",
                written: "z = z^3 + 3*((0.4,0.1) + (0.05,0.25)*c)*z^2 + c",
                values: &[(0.4, 0.1), (0.05, 0.25)],
                others: &[(0.1, 0.4), (0.25, 0.05)],
                view: None,
                mode: 1,
            },
            Case {
                name: "a function of one, direct (the f32 tier)",
                text: "z = z^2 + c + p3*sin(z)",
                written: "z = z^2 + c + (0.5,0.1)*sin(z)",
                values: &[(0.0, 0.0), (0.0, 0.0), (0.5, 0.1)],
                others: &[(0.5, 0.1), (0.5, 0.1), (0.0, 0.5)],
                view: None,
                mode: 1,
            },
            Case {
                name: "an init section and a bailout, direct",
                text: "w = p1:\nt = z*z - |w| + p5 + c\nw = 2*real(z)*w\nz = t\n|z| + |w| <= 64",
                written: "w = (0.4,0.2):\nt = z*z - |w| + (-0.1,0.05) + c\nw = 2*real(z)*w\nz = t\n|z| + |w| <= 64",
                values: &[(0.4, 0.2), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0), (-0.1, 0.05)],
                others: &[(-0.1, 0.05), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0), (0.4, 0.2)],
                view: None,
                mode: 1,
            },
            Case {
                name: "the perturbed step, df32 at 3.9e12x",
                text: "z = z^2 + p1*c",
                written: "z = z^2 + (1,0)*c",
                values: &[(1.0, 0.0)],
                others: &[(0.5, 0.5)],
                view: deep(SEAHORSE_4E12),
                mode: 0,
            },
            Case {
                name: "the perturbed step, floatexp at 8.9e43x",
                text: "z = z^2 + p2*c",
                written: "z = z^2 + (1,0)*c",
                values: &[(9.0, 9.0), (1.0, 0.0)],
                others: &[(1.0, 0.0), (0.5, 0.5)],
                view: deep(DEEP_9E43),
                mode: 2,
            },
        ];
        let saved = (
            (self.fractal, self.julia_mode, self.custom.clone(), self.coloring.color_method),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter),
        );
        (self.julia_mode, self.coloring.color_method) = (false, crate::ColorMethod::Smooth);
        self.render_cfg.auto_iter = false;
        let mut checks = Vec::new();
        for c in &cases {
            let mut vp = Viewport::new(f64::from(SIZE[0]), f64::from(SIZE[1]));
            self.render_cfg.max_iter = match &c.view {
                Some(v) => {
                    vp.set_center_log2mag(v.re.clone(), v.im.clone(), v.log2mag);
                    v.iters
                }
                None => {
                    let at = |x: f64| fractadyne_core::BigFloat::from_f64(x, 64);
                    vp.set_center_mag(at(-0.4), at(0.0), 1.0);
                    200
                }
            };
            // Built with the others, then given the values; the text with the values; the others.
            let given = CustomFormula::compile(c.text, c.others).and_then(|f| f.with_params(c.values));
            let formulas = [given, CustomFormula::compile(c.written, &[]), CustomFormula::compile(c.text, c.others)];
            let mut modes = [9u32; 3];
            let mut keys = [0u64; 3];
            let mut app_keys = [0u64; 3];
            let mut counts: Vec<Vec<f32>> = Vec::new();
            let mut why = String::new();
            for (i, f) in formulas.into_iter().enumerate() {
                match f {
                    Ok(f) => {
                        keys[i] = f.shader.key;
                        self.custom = Some(Arc::new(f));
                        self.fractal = FractalKind::Custom;
                        app_keys[i] = self.custom_key_for(FractalKind::Custom);
                    }
                    Err(e) => {
                        why = format!("; {i} does not build: {e}");
                        break;
                    }
                }
                let mut r = Box::new(self.current_export_request_for(&vp, false));
                (r.width, r.height, r.ss) = (SIZE[0], SIZE[1], 1);
                modes[i] = r.mode;
                match fractadyne_gpu::render_lanes(device, queue, &r, crate::tunables::CORRECT_WORK_BUDGET) {
                    Ok(out) => counts.push(out.pixels.chunks_exact(4).map(|p| p[0]).collect()),
                    Err(e) => {
                        why = format!("; {i} does not render: {e}");
                        break;
                    }
                }
            }
            // Whole counts, the inside as one: the share of the pixels that differ, and how many
            // counts the picture has (a flat one would agree whatever the shader read).
            let whole = |v: f32| if v < 0.0 { -1 } else { v.floor() as i64 };
            let differ = |a: &[f32], b: &[f32]| a.iter().zip(b).filter(|(x, y)| whole(**x) != whole(**y)).count() as f64 / a.len().max(1) as f64;
            let (off, others, levels) = match &counts[..] {
                [a, b, o] => (
                    differ(a, b),
                    differ(a, o),
                    a.iter().map(|v| whole(*v)).collect::<std::collections::HashSet<_>>().len(),
                ),
                _ => (f64::NAN, f64::NAN, 0),
            };
            let same_module = keys[0] == keys[2] && keys[0] != keys[1] && keys[0] != 0;
            let told_apart = app_keys[0] != app_keys[2] && app_keys[0] != 0;
            checks.push(SelfCheck {
                category: "consistency",
                name: format!("a formula's parameters are the values it is given: {}", c.name),
                params: format!("{:?} at {:?}, its module built with {:?}, against {:?}; {}x{}", c.text, c.values, c.others, c.written, SIZE[0], SIZE[1]),
                result: format!(
                    "modes {modes:?}; {levels} counts; {:.2}% of the counts differ from the text's, {:.1}% from the other values'; one module for both values and another for the text: {same_module}; the app tells the two values apart: {told_apart}{why}",
                    100.0 * off,
                    100.0 * others
                ),
                threshold: "the mode it is for; at least 10 counts; at most 1% differ from the text's and at least 25% from the other values'; one module for both values, which the app tells apart",
                pass: modes == [c.mode; 3] && levels >= 10 && off <= 0.01 && others >= 0.25 && same_module && told_apart,
            });
        }
        let ((fractal, julia, custom, method), (iters, auto)) = saved;
        (self.fractal, self.julia_mode, self.custom, self.coloring.color_method) = (fractal, julia, custom, method);
        (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (iters, auto);
        checks
    }
}

impl crate::FractadyneApp {
    // ---- a custom formula's parameters, read from the uniform: `formula_params` ----
    pub(super) fn group_formula_params(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.formula_params_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
