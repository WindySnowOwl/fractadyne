//! The `--uitest` screens of one family: the formula editor, its sliders and values, the formula library, Life and the L-system (`uitest_open_screen`'s arms,
//! lifted out in hygiene stage 7f, HRN-02).

use super::*;

impl crate::FractadyneApp {
    pub(super) fn open_formula(&mut self, ctx: &egui::Context, s: Screen) {
        match s {
            // From the bottom of the panel, as someone left it there: the formula's sliders, at its
            // top, must come into view with the formula. (The full walk's earlier steps leave the panel
            // scrolled, and all four steps failed in it with nothing on screen to drag, 2026-11-30.)
            Screen::FormulaSliderBase | Screen::FormulaSliderDeepBase => {
                let deep = matches!(s, Screen::FormulaSliderDeepBase);
                self.uitest_scroll_panel_down(ctx);
                self.uitest_show_slider_formula(if deep { UITEST_SLIDER_DEEP } else { UITEST_SLIDER_HOME }, deep);
            }
            Screen::FormulaValue => {
                self.uitest_show_slider_formula(UITEST_SLIDER_HOME, false);
                self.render_cfg.max_iter = 20_000;
            }
            Screen::FormulaSliderEditor => {
                self.open_formula_dialog();
                self.formula_dialog.textbook = false;
                self.formula_dialog.source = UITEST_SLIDER_EDITOR.into();
                self.formula_dialog.params[0] = ("0.2".into(), "0".into());
                self.formula_dialog.params[1] = ("1".into(), "0".into());
            }
            Screen::FormulaValueSections => self.uitest_show_slider_formula(UITEST_VALUE_SECTIONS, false),
            // The tour's first picture; `uitest_frame` starts the tour once it is up.
            Screen::TourValuesHome => self.uitest_show_slider_formula(UITEST_SLIDER_HOME, false),
            Screen::TourValuesDeep => self.uitest_show_slider_formula(UITEST_SLIDER_DEEP, true),
            // The same for a long drag, with the sliders in view (see `FormulaSliderBase`).
            Screen::FormulaSliderLong | Screen::FormulaSliderDeepLong => {
                let deep = matches!(s, Screen::FormulaSliderDeepLong);
                self.uitest_show_slider_formula(if deep { UITEST_SLIDER_DEEP } else { UITEST_SLIDER_HOME }, deep);
            }
            Screen::FormulaSliderDeepInside => self.uitest_show_slider_formula(UITEST_SLIDER_INSIDE, true),
            Screen::FormulaSliderDeepSlow | Screen::FormulaSliderDeepHeld => {
                self.uitest_show_slider_formula(UITEST_SLIDER_DEEP, true)
            }
            Screen::FormulaSliderDeepDual => {
                self.uitest_show_slider_formula(UITEST_SLIDER_DEEP, true);
                self.set_show_mode(crate::ShowMode::Both);
            }
            Screen::FormulaSliderDeepFe => {
                self.uitest_show_slider_formula(UITEST_SLIDER_FE, true);
                let v = crate::harness::corpus_view::corpus_view(crate::harness::corpus_view::DEEP_9E43);
                self.render_cfg.max_iter = v.iters;
                self.viewport.set_center_log2mag(v.re, v.im, v.log2mag);
                self.invalidate_refs();
            }
            Screen::FormulaSliceFlat | Screen::FormulaSliceParam | Screen::FormulaSliceStart => {
                use fractadyne_core::ir::slice::Axis;
                self.uitest_show_slider_formula(UITEST_SLIDER_HOME, false);
                let axis = if matches!(s, Screen::FormulaSliceStart) { Axis::Start } else { Axis::Param(0) };
                let mut slice = crate::formula_slice::Slice::flat(axis, self.center_anchor());
                if !matches!(s, Screen::FormulaSliceFlat) {
                    slice.slope = UITEST_SLICE_SLOPE;
                }
                let params = self.custom.as_ref().map(|c| c.params.clone()).unwrap_or_default();
                self.set_formula_slice(Some(slice), &params, ctx);
            }
            // Down on the track where its value is, 20 small moves, one long one to where it is let go.
            // ⚠The base's formula and view again: every step begins on Mandelbrot
            // (`uitest_close_all`), and a drag without them drew that instead.
            Screen::FormulaSlider | Screen::FormulaSliderDeep => {
                use crate::UiPointer::{FormulaTrackMove, FormulaTrackPress, FormulaTrackRelease};
                // (Not from the panel's bottom: the same formula again doesn't scroll it, by design.)
                let deep = matches!(s, Screen::FormulaSliderDeep);
                self.uitest_show_slider_formula(if deep { UITEST_SLIDER_DEEP } else { UITEST_SLIDER_HOME }, deep);
                let (from, to) = UITEST_SLIDER_DRAG;
                let mut q: std::collections::VecDeque<_> = [FormulaTrackMove(from), FormulaTrackPress(from)].into_iter().collect();
                q.extend((1..=20).map(|k| FormulaTrackMove(from - 0.01 * k as f32)));
                q.extend([FormulaTrackMove(to), FormulaTrackRelease(to)]);
                self.harness.uitest_dial_seen = None;
                self.harness.uitest_dial_waits = 0;
                self.harness.uitest_pointer = q;
            }
            Screen::Formula => {
                // Applied the direct way (as a session, a view file or `--formula` does), with a
                // per-run nonce as `formula-apply-async` has, so its pipelines compile COLD on
                // every run: with the driver's own shader cache warm this step compiled in ~20 ms,
                // and only the first run of a build showed the 1.6 s compile the live stall guards
                // then read as a GPU pass in the lethal band (`Perf::ui_compile_ms`).
                let nonce = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.subsec_nanos() % 1_000_000) as f64
                    * 1.0e-12;
                let src = "z = z^3 - p1*z + c";
                self.open_formula_dialog();
                self.formula_dialog.source = src.into();
                self.formula_dialog.params[0] = ("0.5".into(), "0".into());
                match crate::custom_formula::CustomFormula::compile(src, &[(0.5 + nonce, 0.0)]) {
                    Ok(c) => self.apply_custom_formula(c),
                    Err(e) => self.formula_dialog.error = Some(e),
                }
            }
            Screen::FormulaError => {
                self.open_formula_dialog();
                self.formula_dialog.source = "z = z^3 - p1*z +\nfn1(z)".into();
            }
            Screen::FormulaFunctions => {
                self.open_formula_dialog();
                self.formula_dialog.source = "z = sin(z) + cos(z)*cos(z) + c".into();
                self.formula_dialog.tab = crate::ui::formula_keypad::Tab::Functions;
            }
            Screen::FormulaApplyAsync => {
                // A number in the TEXT that no step and NO EARLIER RUN used, so this module has never
                // been compiled: the driver keeps its own on-disk shader cache, and with a fixed
                // formula a second walk recompiled the module in ~20 ms — measured when a
                // planted render-thread compile passed the freeze check below. A per-run nonce
                // (sub-1e-6, invisible) changes a literal in it, hence the module. ⛔Not a
                // parameter's value: the module holds none (2026-11-30).
                let nonce = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.subsec_nanos() % 1_000_000) as f64
                    * 1.0e-12;
                let (src, p) = (format!("z = z^4 - p1*z + {:?}*c", 1.0 + nonce), [(0.3125, -0.0625)]);
                let src = src.as_str();
                self.open_formula_dialog();
                self.formula_dialog.source = src.into();
                self.formula_dialog.params[0] = (p[0].0.to_string(), p[0].1.to_string());
                match crate::custom_formula::CustomFormula::compile(src, &p) {
                    Ok(c) => {
                        self.harness.uitest_async_key = Some(c.shader.key);
                        self.apply_custom_formula_async(c, None);
                    }
                    Err(e) => self.formula_dialog.error = Some(e),
                }
            }
            Screen::FormulaParens | Screen::FormulaComplete => {
                let parens = matches!(s, Screen::FormulaParens);
                let src = if parens {
                    "t = sqr((z + p1)*(z - c)) ; a (comment)\nz = flip(abs(t)) + (c"
                } else {
                    "t = sqr(z)\nz = t*co"
                };
                self.open_formula_dialog();
                self.formula_dialog.source = src.into();
                // The cursor just past `sqr(…)`'s closing parenthesis, or at the end after `co`.
                let at = if parens { src.find("))").map_or(0, |i| i + 2) } else { src.chars().count() };
                let id = egui::Id::new("formula_source");
                crate::ui::formula_editor::store_cursor(ctx, id, at);
                ctx.memory_mut(|m| m.request_focus(id));
            }
            Screen::TextbookSpecimen => self.formula_dialog.specimen = true,
            Screen::FormulaTextbook => {
                self.open_formula_dialog();
                self.formula_dialog.source = "; a hybrid, typeset\nt = sqr(z), w = (t - p1*conj(t))/(t^2 + 1)\n\
                     z = w + sqrt(|t| + cabs(z)) - exp(-z/2) + (0.25, -0.1)*c\nz = z + ("
                    .into();
                self.formula_dialog.textbook = true;
            }
            Screen::FormulaTextbookCaret | Screen::FormulaTextbookSelect => {
                use crate::ui::textbook::edit::{Dir, Editor};
                self.open_formula_dialog();
                let src = "t = sqr(z) ; square\nz = t + c";
                let mut ed = Editor::new(src);
                ed.place_at(src.len());
                if matches!(s, Screen::FormulaTextbookCaret) {
                    // c/(1 + p1), out of the parentheses, then ^: the caret in the empty exponent.
                    for ch in "/(1+p1".chars() {
                        ed.type_char(ch);
                    }
                    ed.step(Dir::Right, false);
                    ed.type_char('^');
                } else {
                    for ch in "/(1+p1".chars() {
                        ed.type_char(ch);
                    }
                    ed.step(Dir::Right, false);
                    ed.step(Dir::Right, false);
                    for ch in "+pix".chars() {
                        ed.type_char(ch);
                    }
                    // Back over `pix` and the `+`, then the fraction whole.
                    for _ in 0..5 {
                        ed.step(Dir::Left, true);
                    }
                }
                self.formula_dialog.source = ed.synced.clone();
                self.formula_dialog.editor = ed;
                self.formula_dialog.textbook = true;
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("formula_textbook")));
            }
            Screen::FormulaTextbookComplete => {
                self.open_formula_dialog();
                let src = "t = sqr(z)\nz = t*co";
                let mut ed = crate::ui::textbook::edit::Editor::new(src);
                ed.place_at(src.len());
                self.formula_dialog.source = ed.synced.clone();
                self.formula_dialog.editor = ed;
                self.formula_dialog.textbook = true;
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("formula_textbook")));
            }
            Screen::FormulaCollection => {
                self.saved_formulas = Vec::new();
                self.formula_library.shelf = Some(crate::ui::formula_library::Shelf::Collection);
                self.formula_library.open = true;
            }
            Screen::FormulaLibraryFrm | Screen::FormulaLibraryFiltered => {
                // A `.frm` file of our own, imported as Import does, then 150 more entries: past the
                // row cap. In memory only: nothing is saved.
                let frm = b"; a sample, written for this screen\n\
                    Mandel (XAXIS) { z = 0: z = sqr(z) + pixel, |z| <= 4 }\n\
                    Trig { z = pixel: z = fn1(z)*fn2(z) + pixel, |z| < 64 }\n\
                    Newt { z = pixel: f1 = z^3 - 1, z = z - f1/(3*z^2 - f3*f1), |f1| > 1e-10 }\n\
                    Screen { z = pixel: z = z*z + whitesq, |z| <= 4 }\n";
                let got = crate::formula_library::from_frm(frm, "sample.frm");
                self.saved_formulas = Vec::new();
                crate::formula_library::merge(&mut self.saved_formulas, got.formulas.clone());
                let many: Vec<_> = (1..=150)
                    .map(|k| crate::formula_library::SavedFormula {
                        name: format!("Power {k:03}"),
                        source: format!("z = z^{} + c", k + 1),
                        ..Default::default()
                    })
                    .collect();
                crate::formula_library::merge(&mut self.saved_formulas, many);
                self.pending_toast = got.sentence();
                self.formula_dialog.textbook = false;
                self.formula_library.shelf = Some(crate::ui::formula_library::Shelf::Mine);
                if matches!(s, Screen::FormulaLibraryFiltered) {
                    self.formula_library.set_filter("power 12");
                }
                self.formula_library.open = true;
            }
            Screen::FractalDropdown => {
                self.set_fractal(crate::FractalKind::BurningShip4);
                self.dialogs.open_fractal_dropdown = true;
            }
            Screen::LifeDraw => {
                // The gun at generation 0, 12 px a cell, the Draw tool on, the panel open.
                self.life_open_library("Gosper glider gun");
                self.life.tool = crate::life_view::LifeTool::Draw;
                self.dialogs.right_panel_open = true;
                self.viewport.reset_to(14.5, 3.5);
                self.viewport.units_per_pixel = fractadyne_core::FloatExp::from_f64(1.0 / 12.0);
                // A drag from cell (2, −6) to (6, −6), then a click on (2, −6). One event a frame.
                // Then it leaves: every later step was written for a harness with no pointer.
                use crate::UiPointer::{Gone, Move, Press, Release};
                self.harness.uitest_pointer =
                    [Move(2, -6), Press(2, -6), Move(4, -6), Move(6, -6), Release(6, -6), Move(2, -6), Press(2, -6), Release(2, -6), Gone]
                        .into_iter()
                        .collect();
            }
            Screen::LifeAutoZoom => {
                // A dive started on the Mandelbrot set, then the view turned to a Life universe: the
                // dive stops there (`autopilot_step`). The gun, framed, the Pan tool, the panel open;
                // a moment, then A, then a moment for a dive to show if one started. One key batch a
                // frame, as the palette steps feed theirs.
                // (One view: the dual view would stop the dive itself.)
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                if !self.autopilot.active {
                    self.toggle_autopilot(ctx);
                }
                self.life_open_library("Gosper glider gun");
                self.life.tool = crate::life_view::LifeTool::Pan;
                self.dialogs.right_panel_open = true;
                let q = &mut self.harness.uitest_keys;
                q.extend(std::iter::repeat_with(Vec::new).take(10));
                q.push_back(vec![egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]);
                q.extend(std::iter::repeat_with(Vec::new).take(30));
            }
            Screen::LifeDiesOut => {
                // At five times the usual speed, with frames enough for twice the generations it has.
                self.life_open_library("Diehard");
                self.life.tool = crate::life_view::LifeTool::Pan;
                self.life.speed = 150.0;
                self.life.playing = true;
                self.dialogs.right_panel_open = true;
                self.harness.uitest_keys.extend(std::iter::repeat_with(Vec::new).take(120));
            }
            Screen::LSystem => {
                // The dragon, framed, the order following the zoom; the panel open.
                self.lsystem_open_library("Heighway dragon");
                self.dialogs.right_panel_open = true;
            }
            Screen::LSystemDrawOn => {
                // ABOP's fractal plant, drawn on to 45% (paused there: a still to judge).
                self.lsystem_open_library("Plant (ABOP 1.24f)");
                self.lsystem.progress = 0.45;
                self.dialogs.right_panel_open = true;
            }
            Screen::FormulaClassicApplied => {
                let e = crate::formula_library::collection().iter().find(|e| e.name == "Magnet I").cloned();
                match e.map(|e| (crate::custom_formula::CustomFormula::compile(&e.source, &[]), e.view)) {
                    Some((Ok(c), Some(view))) => {
                        self.apply_custom_formula(c);
                        self.apply_start_view(&view);
                    }
                    other => self.pending_toast = Some(format!("formula-classic-applied: {:?}", other.map(|o| o.0.err()))),
                }
            }
            Screen::FormulaCollectionApplied => {
                // At once, not off the render thread as Apply does: the step's settle then waits on
                // the render as for any view.
                let e = crate::formula_library::collection().iter().find(|e| e.name == "Celtic Julia").cloned();
                match e.map(|e| (crate::custom_formula::CustomFormula::compile(&e.source, &[]), e.view)) {
                    Some((Ok(c), Some(view))) => {
                        self.apply_custom_formula(c);
                        self.apply_start_view(&view);
                    }
                    other => self.pending_toast = Some(format!("formula-collection-applied: {:?}", other.map(|o| o.0.err()))),
                }
            }
            Screen::FormulaRespell => {
                self.open_formula_dialog();
                self.formula_dialog.source = "; ln as a textbook writes it\nz = ln(z^2 + c) + cot(z)*p1".into();
            }
            Screen::FormulaLibrary | Screen::FormulaLibraryTypeset => {
                self.formula_dialog.textbook = matches!(s, Screen::FormulaLibraryTypeset);
                // In memory only, as the gradient screen seeds its library: nothing is saved.
                let entry = |name: &str, source: &str, params: &[(&str, &str)]| crate::formula_library::SavedFormula {
                    name: name.into(),
                    source: source.into(),
                    params: params.iter().map(|(re, im)| [re.to_string(), im.to_string()]).collect(),
                    ..Default::default()
                };
                self.saved_formulas = vec![
                    entry("Cubic with a parameter", "z = z^3 - p1*z + c", &[("0.5", "0")]),
                    entry("From a newer build", "z = z^2 + fn9(z) + c", &[]),
                    entry("Hybrid square", "t = sqr(z)\nz = t + p1*conj(t) + c ; hybrid", &[("0.25", "-0.125")]),
                    entry(
                        "Perpendicular Burning Ship, the variant with the flipped imaginary part and a long name",
                        "z = (real(z) - flip(abs(imag(z))))^2 + c",
                        &[],
                    ),
                    entry("Sine", "z = sin(z) + c", &[]),
                ];
                crate::formula_library::sort(&mut self.saved_formulas);
                match crate::custom_formula::CustomFormula::compile("z = z^3 - p1*z + c", &[(0.5, 0.0)]) {
                    Ok(c) => self.apply_custom_formula(c),
                    Err(e) => self.formula_dialog.error = Some(e),
                }
                self.formula_library.open = true;
            }
            _ => unreachable!("{s:?} is not one of the formula screens"),
        }
    }
}
