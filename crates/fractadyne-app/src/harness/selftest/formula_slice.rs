//! The self-test `formula-slice`: a custom formula along a slice (`ir::slice`) draws the picture of
//! the formula with the slice worked out by hand, in every mode it is drawn in, a view keeps it, and
//! the formula dialog applies and saves a formula with its own.
//!
//! At a deep point the slice's anchor is that point's every digit, and the slope 1: with `c' = 2c −
//! anchor`, `z² + c + p1` is then z² + c at half the magnification. An anchor cut to `f64` (the
//! control) is another picture there, and the GPU's rows cannot tell the two apart.
//!
//! Deep, the counts are compared by their MEDIAN difference. In a deep view of a seahorse a
//! thousandth of a pixel moves a quarter to a half of the single counts by over 0.1, and the median
//! by 0.2 at most; a wrong picture moves it by tens or more (2026-12-01). Drawn directly, at home,
//! the counts are low and nothing moves them, so there it is the SHARE of them over 0.1 off, as a
//! wrong picture's median is only 0.1 to 0.7 off.

use super::SelfCheck;
use crate::custom_formula::CustomFormula;
use crate::formula_slice::Slice;
use crate::harness::corpus_view::{corpus_field, corpus_view, DEEP_9E43, SEAHORSE_4E12};
use crate::FractalKind;
use fractadyne_core::Viewport;
use std::sync::Arc;
use super::{push_check, Suite};

/// Small: a custom formula skips nothing, so a deep frame costs all its iterations.
const SIZE: [u32; 2] = [96, 72];
/// The Julia constant of the Julia case.
const JULIA: (f64, f64) = (-0.8, 0.156);

/// One slice: what it covers, the formula, its parameters and the slice; the formula that draws the
/// same picture; and another slice, which must not.
struct Case {
    name: &'static str,
    text: &'static str,
    params: &'static [(f64, f64)],
    slice: String,
    same: &'static str,
    other: String,
    /// A corpus view. `None`: at home, 200 iterations.
    view: Option<&'static str>,
    /// How many octaves deeper the sliced view is than the one that draws the same.
    deeper: f64,
    julia: bool,
    /// The mode both must run in: 1 direct, 0 df32, 2 floatexp.
    mode: u32,
}

impl crate::FractadyneApp {
    /// The counts of `f` in `vp`, as its export would draw it, and the mode; `c_plane`: with the shader
    /// of a view of c even in a Julia view.
    fn slice_counts(
        &mut self,
        gpu: (&eframe::wgpu::Device, &eframe::wgpu::Queue),
        f: CustomFormula,
        vp: &Viewport,
        c_plane: bool,
    ) -> Result<(u32, Vec<f32>), String> {
        self.custom = Some(Arc::new(f));
        self.fractal = FractalKind::Custom;
        let mut r = Box::new(self.current_export_request_for(vp, self.julia_mode));
        (r.width, r.height, r.ss) = (SIZE[0], SIZE[1], 1);
        if c_plane {
            r.custom = self.custom.as_ref().map(|c| c.shader.clone());
        }
        let out = fractadyne_gpu::render_lanes(gpu.0, gpu.1, &r, crate::tunables::CORRECT_WORK_BUDGET).map_err(|e| e.to_string())?;
        Ok((r.mode, out.pixels.chunks_exact(4).map(|p| p[0]).collect()))
    }

    /// The group's checks (see the module).
    pub(super) fn formula_slice_checks(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        // A corpus view's center as an anchor: all of its digits, or the ones an f64 holds.
        let anchor = |fdn: &str| format!("{},{}", corpus_field(fdn, "center_re"), corpus_field(fdn, "center_im"));
        let cut = |fdn: &str| {
            let at = |k| corpus_field(fdn, k).parse::<f64>().expect("a corpus view's coordinate");
            format!("{:?},{:?}", at("center_re"), at("center_im"))
        };
        let cases = [
            Case {
                name: "a tilted parameter, direct",
                text: "z = z^3 + 3*p1*z^2 + c",
                params: &[(0.4, 0.1)],
                slice: "p1;0.05,0.25;-0.25,0.5".into(),
                same: "z = z^3 + 3*((0.4,0.1) + (0.05,0.25)*(c - (-0.25,0.5)))*z^2 + c",
                other: "p1;0,0;-0.25,0.5".into(),
                view: None,
                deeper: 0.0,
                julia: false,
                mode: 1,
            },
            Case {
                name: "a tilted start, direct",
                text: "z = z^2 + c",
                params: &[],
                slice: "start;0.5,0.25;-0.5,0.25;0.1,0".into(),
                same: "s = (0.1,0) + (0.5,0.25)*(c - (-0.5,0.25))\nz = (z + s)^2 + c - s",
                other: "start;0,0;-0.5,0.25;0,0".into(),
                view: None,
                deeper: 0.0,
                julia: false,
                mode: 1,
            },
            Case {
                name: "a tilted start in a Julia view, which it does not tilt",
                text: "z = z^2 + c",
                params: &[],
                slice: "start;0.5,0.25;-0.5,0.25;0.1,0".into(),
                same: "z = z^2 + c",
                // The same slice, drawn with the shader of a view of c: the set moved by the start.
                other: "start;0.5,0.25;-0.5,0.25;0.1,0".into(),
                view: None,
                deeper: 0.0,
                julia: true,
                mode: 1,
            },
            Case {
                name: "a tilted parameter, df32 at 3.9e12x",
                text: "z = z^2 + c + p1",
                params: &[(0.0, 0.0)],
                slice: format!("p1;1,0;{}", anchor(SEAHORSE_4E12)),
                same: "z = z^2 + c",
                // At 3.9e12x an f64 still names the place, so the control is the plane untilted.
                other: format!("p1;0,0;{}", anchor(SEAHORSE_4E12)),
                view: Some(SEAHORSE_4E12),
                deeper: 1.0,
                julia: false,
                mode: 0,
            },
            Case {
                name: "a tilted parameter through every digit of a point, floatexp at 8.9e43x",
                text: "z = z^2 + c + p1",
                params: &[(0.0, 0.0)],
                slice: format!("p1;1,0;{}", anchor(DEEP_9E43)),
                same: "z = z^2 + c",
                other: format!("p1;1,0;{}", cut(DEEP_9E43)),
                view: Some(DEEP_9E43),
                deeper: 1.0,
                julia: false,
                mode: 2,
            },
        ];
        let saved = (
            (self.fractal, self.julia_mode, self.julia_c, self.custom.clone(), self.coloring.color_method),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter),
        );
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.render_cfg.auto_iter = false;
        self.julia_c = JULIA;
        let mut checks = Vec::new();
        for c in &cases {
            self.julia_mode = c.julia;
            let mut view = |deeper: f64| {
                let mut vp = Viewport::new(f64::from(SIZE[0]), f64::from(SIZE[1]));
                match c.view {
                    Some(fdn) => {
                        let v = corpus_view(fdn);
                        self.render_cfg.max_iter = v.iters;
                        vp.set_center_log2mag(v.re, v.im, v.log2mag + deeper);
                    }
                    None => {
                        let at = |x: f64| fractadyne_core::BigFloat::from_f64(x, 64);
                        self.render_cfg.max_iter = 200;
                        vp.set_center_mag(at(if c.julia { 0.0 } else { -0.4 }), at(0.0), 1.0);
                    }
                }
                vp
            };
            let (near, far) = (view(c.deeper), view(0.0));
            let along = |line: &str| Slice::from_text(line).and_then(|s| CustomFormula::compile_sliced(c.text, c.params, s));
            let mut why = String::new();
            let mut draw = |app: &mut Self, f: Result<CustomFormula, String>, vp: &Viewport, c_plane: bool| {
                f.and_then(|f| app.slice_counts((device, queue), f, vp, c_plane)).unwrap_or_else(|e| {
                    why.push_str(&format!("; {e}"));
                    (9, Vec::new())
                })
            };
            let (m1, sliced) = draw(self, along(&c.slice), &near, false);
            let picture = self.custom_key_for(FractalKind::Custom);
            let (m2, same) = draw(self, CustomFormula::compile(c.same, &[]), &far, false);
            let (_, other) = draw(self, along(&c.other), &near, c.julia);
            // The app must tell the two slices apart even where the GPU's rows do not.
            let told_apart = c.julia || self.custom_key_for(FractalKind::Custom) != picture;
            let levels = same.iter().filter(|v| **v >= 0.0).map(|v| v.floor() as i64).collect::<std::collections::HashSet<_>>().len();
            let a = difference(&sliced, &same);
            let b = difference(&sliced, &other);
            let ok = if c.mode == 1 { a.over <= 0.01 && b.over >= 0.25 } else { a.median <= 0.5 && a.one <= 0.03 && b.median >= 5.0 };
            checks.push(SelfCheck {
                category: "consistency",
                name: format!("a slice draws its formula worked out by hand: {}", c.name),
                params: format!("{:?} along {}, against {:?}; {}x{}", c.text, cut_line(&c.slice), c.same, SIZE[0], SIZE[1]),
                result: format!(
                    "modes {m1} and {m2}; {levels} counts; the median count is {:.4} off, {:.2}% are over 0.1 off and {:.2}% of the pixels escape in one only; against the control {:.2}, {:.1}% and {:.1}%; the app tells the two apart: {told_apart}{why}",
                    a.median,
                    100.0 * a.over,
                    100.0 * a.one,
                    b.median,
                    100.0 * b.over,
                    100.0 * b.one
                ),
                threshold: "the mode it is for; at least 10 counts; direct: at most 1% over 0.1 off (or in one only), and at least 25% of the control's; deep: the median at most 0.5 off and at most 3% in one only, and the control's at least 5 off; told apart",
                pass: (m1, m2) == (c.mode, c.mode) && levels >= 10 && ok && told_apart && why.is_empty(),
            });
        }
        self.julia_mode = false;
        checks.push(self.slice_depth_check());
        checks.push(self.slice_view_check());
        checks.push(self.slice_dialog_check());
        let ((fractal, julia, julia_c, custom, method), (iters, auto)) = saved;
        (self.fractal, self.julia_mode, self.julia_c, self.custom) = (fractal, julia, julia_c, custom);
        self.coloring.color_method = method;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (iters, auto);
        checks
    }

    /// ⛔A tilted start is drawn directly however deep the view is: by perturbation its picture looks
    /// right and is wrong (`ir::slice`). Without it, and with a tilted parameter, deep zoom works.
    fn slice_depth_check(&mut self) -> SelfCheck {
        let mut vp = Viewport::new(f64::from(SIZE[0]), f64::from(SIZE[1]));
        let v = corpus_view(SEAHORSE_4E12);
        vp.set_center_log2mag(v.re, v.im, v.log2mag);
        let mut modes = Vec::new();
        for line in ["", "p1;0.5,0;0,0", "start;0.5,0;0,0;0,0"] {
            self.custom = Slice::from_text(line)
                .and_then(|s| CustomFormula::compile_sliced("z = z^2 + p1 + c", &[], s))
                .ok()
                .map(Arc::new);
            self.fractal = FractalKind::Custom;
            modes.push(self.render_mode(FractalKind::Custom, false, vp.magnification()).to_u32());
        }
        SelfCheck {
            category: "consistency",
            name: "a tilted start is drawn directly, and nothing else is".into(),
            params: "z = z^2 + p1 + c at 3.9e12x: no slice, a tilted parameter, a tilted start".into(),
            result: format!("modes {modes:?}"),
            threshold: "0 (df32), 0 and 1 (direct)",
            pass: modes == [0, 0, 1],
        }
    }

    /// A sliced view's file carries the slice, and says it needs format 8; one without a slice is
    /// written as before and takes a slice away; and one that does not read is never drawn untilted.
    fn slice_view_check(&mut self) -> SelfCheck {
        let line = format!("p1;0.5,-0.25;{},{}", corpus_field(DEEP_9E43, "center_re"), corpus_field(DEEP_9E43, "center_im"));
        let made = |line: &str| {
            Slice::from_text(line)
                .and_then(|s| CustomFormula::compile_sliced("z = z^2 + p1*z + c", &[(0.25, -0.125)], s))
                .map(Arc::new)
        };
        let (Ok(sliced), Ok(plain)) = (made(&line), made("")) else {
            return SelfCheck {
                category: "View format",
                name: "a sliced view carries its slice".into(),
                params: String::new(),
                result: "the formula does not build".into(),
                threshold: "it builds",
                pass: false,
            };
        };
        let format = |blob: &str| blob.lines().find_map(|l| l.strip_prefix("format_version=")).unwrap_or("none").to_string();
        let shown = |app: &Self| app.custom.as_ref().map(|c| (c.slice_line(), c.shader.picture));
        (self.custom, self.fractal) = (Some(sliced.clone()), FractalKind::Custom);
        let blob = self.view_metadata();
        (self.custom, self.fractal) = (Some(plain.clone()), FractalKind::Custom);
        let plain_blob = self.view_metadata();
        self.fractal = FractalKind::Mandelbrot;
        let loaded = self.load_view_metadata(&blob);
        let back = loaded.note().is_none() && self.fractal == FractalKind::Custom && shown(self) == Some((line.clone(), sliced.shader.picture));
        let gone = self.load_view_metadata(&plain_blob).note().is_none() && shown(self) == Some((String::new(), plain.shader.picture));
        let broken = blob.lines().map(|l| if l.starts_with("formula_slice=") { "formula_slice=p9;1,0;0,0" } else { l }).collect::<Vec<_>>().join("\n");
        self.fractal = FractalKind::Mandelbrot;
        let refused = !self.load_view_metadata(&broken).problems.is_empty() && self.fractal == FractalKind::Mandelbrot;
        let formats = (format(&blob), format(&plain_blob));
        let keys = (blob.matches("\nformula_slice=").count(), plain_blob.matches("formula_slice").count());
        self.fractal = FractalKind::Mandelbrot;
        SelfCheck {
            category: "View format",
            name: "a sliced view carries its slice".into(),
            params: format!("{}, another view, then back; the same without a slice; a slice that does not read", cut_line(&line)),
            result: format!("formats {formats:?}, slice keys {keys:?}; restored {back}, taken away {gone}, refused {refused}"),
            threshold: "formats 8 and 2, 1 and 0 keys; restored to every digit, taken away by a view without one, and refused unread",
            pass: formats == ("8".into(), "2".into()) && keys == (1, 0) && back && gone && refused,
        }
    }
}

impl crate::FractadyneApp {
    /// The dialog has no field for the slice, and formulas can differ in theirs alone, as two of the
    /// collection's do. Through the app's own Apply, Save, panel change and dialog opening, each
    /// step's slice must be the one that was chosen last. (`FormulaDialog::slice_line`'s rules have
    /// unit tests; this is whether the app calls them.)
    fn slice_dialog_check(&mut self) -> SelfCheck {
        use crate::formula_library::{collection, SavedFormula};
        let ctx = eframe::egui::Context::default();
        let dialog = std::mem::take(&mut self.formula_dialog);
        let viewport = self.viewport.clone();
        // Without their views: this is about the slice.
        let tilted: Vec<SavedFormula> =
            collection().iter().filter(|e| !e.slice.is_empty()).map(|e| SavedFormula { view: None, ..e.clone() }).collect();
        let mut wrong: Vec<String> = Vec::new();
        let mut steps = 0;
        let mut compiled_first = false;
        if let [a, b, ..] = tilted.as_slice() {
            let of = |line: &str| Slice::from_text(line).ok().flatten();
            let (in_a, in_b) = (of(&a.slice), of(&b.slice));
            if a.source != b.source || in_a.is_none() || in_a == in_b {
                wrong.push("the collection's two do not differ in their slice alone".into());
            }
            let turned = in_a.clone().map(|s| Slice { slope: (-0.2, 0.1), ..s });
            let mut check = |name: &str, got: Option<Slice>, want: &Option<Slice>| {
                steps += 1;
                if got != *want {
                    wrong.push(format!("{name}: {got:?}"));
                }
            };
            let shown = |app: &Self| app.custom.as_ref().and_then(|c| c.slice.clone());
            let saved = |app: &Self| of(&app.dialog_formula_entry("x").slice);
            let show = |app: &mut Self, source: &str, slice: &Option<Slice>| {
                app.custom = CustomFormula::compile_sliced(source, &[], slice.clone()).ok().map(Arc::new);
                app.fractal = FractalKind::Custom;
            };
            // The app does this every frame.
            let settle = |app: &mut Self| {
                let t = std::time::Instant::now();
                while app.formula_dialog.pending.is_some() && t.elapsed().as_secs() < 60 {
                    app.poll_formula_compile(&ctx);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            };

            // Untilted on screen, the first loaded: Save has its slice, and so has Apply, clicked again
            // while it compiles (or at once, if it already is).
            show(self, &a.source, &None);
            self.formula_dialog.load_entry(a);
            check("loaded over no slice, saved", saved(self), &in_a);
            self.apply_dialog_formula();
            self.apply_dialog_formula();
            settle(self);
            check("loaded over no slice, applied twice", shown(self), &in_a);
            // The second, over the first: the same text, another slice.
            self.formula_dialog.load_entry(b);
            check("loaded over another slice, saved", saved(self), &in_b);
            self.apply_dialog_formula();
            settle(self);
            check("loaded over another slice, applied", shown(self), &in_b);
            // It showed, so the dialog follows the screen: here another slice of it, as from a view file.
            show(self, &a.source, &turned);
            check("changed on screen since, saved", saved(self), &turned);
            self.apply_dialog_formula();
            settle(self);
            check("changed on screen since, applied", shown(self), &turned);
            // Loaded, then a change in the panel, which is later.
            self.formula_dialog.load_entry(b);
            self.set_formula_slice(in_a.clone(), &[], &ctx);
            settle(self);
            check("changed in the panel after loading, saved", saved(self), &in_a);
            // The dialog opened while another fractal shows, and Apply there.
            self.fractal = FractalKind::Mandelbrot;
            self.open_formula_dialog();
            check("opened while another fractal shows, saved", saved(self), &in_a);
            self.apply_dialog_formula();
            settle(self);
            check("opened while another fractal shows, applied", shown(self), &in_a);
            // A tilt chosen in the panel, still compiling: a formula nothing else here compiles.
            let own = "z = z^2 + 1.0625*c";
            show(self, own, &None);
            self.open_formula_dialog();
            self.set_formula_slice(in_b.clone(), &[], &ctx);
            compiled_first = self.formula_dialog.pending.is_some() && shown(self).is_none();
            check("a tilt still compiling, saved", saved(self), &in_b);
            settle(self);
            check("a tilt still compiling, shown", shown(self), &in_b);
        } else {
            wrong.push(format!("{} sliced formulas in the collection", tilted.len()));
        }
        self.formula_dialog = dialog;
        self.viewport = viewport;
        SelfCheck {
            category: "consistency",
            name: "the formula dialog applies and saves a formula with its own slice".into(),
            params: "the collection's two that differ in their slice alone, loaded, applied, saved and changed in turn".into(),
            result: format!("{steps} checked; wrong: {wrong:?}; a tilt was caught while it compiled: {compiled_first}"),
            threshold: "11 checked, none wrong, and one caught while it compiled",
            pass: steps == 11 && wrong.is_empty() && compiled_first,
        }
    }
}

/// A slice's line, cut for a check's parameters: a deep anchor is long.
fn cut_line(line: &str) -> String {
    let mut s: String = line.chars().take(60).collect();
    if s.len() < line.len() {
        s.push('…');
    }
    s
}

/// How far apart two pictures' counts are: the median difference where both escape, the share of
/// the pixels that escape in one only, and the share that is either of those or over 0.1 off.
struct Difference {
    median: f64,
    one: f64,
    over: f64,
}

/// [`Difference`] of `a` and `b`; all NaN, which passes no limit, for two that cannot be compared.
fn difference(a: &[f32], b: &[f32]) -> Difference {
    if a.is_empty() || a.len() != b.len() {
        return Difference { median: f64::NAN, one: f64::NAN, over: f64::NAN };
    }
    let share = |n: usize| n as f64 / a.len() as f64;
    let mut d: Vec<f64> = a.iter().zip(b).filter(|(x, y)| **x >= 0.0 && **y >= 0.0).map(|(x, y)| f64::from((x - y).abs())).collect();
    let one = a.iter().zip(b).filter(|(x, y)| (**x >= 0.0) != (**y >= 0.0)).count();
    let over = one + d.iter().filter(|v| **v > 0.1).count();
    d.sort_by(f64::total_cmp);
    Difference { median: d.get(d.len() / 2).copied().unwrap_or(f64::NAN), one: share(one), over: share(over) }
}

impl crate::FractadyneApp {
    // ---- a custom formula along a slice: `formula_slice` ----
    pub(super) fn group_formula_slice(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.formula_slice_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
