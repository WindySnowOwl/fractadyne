//! A custom formula's sliders on screen: the Controls panel's section while it is showing, and their
//! editor in the Custom formula dialog. [`crate::formula_sliders`] reads and writes their lines in
//! the formula's text.

use super::panels::slider_double_clicked;
use crate::formula_sliders::{self as lines, part_name, FormulaSlider, Part, Problem};
use crate::{FractadyneApp, FractalKind};
use fractadyne_core::ir::parse::MAX_PARAMS;
use std::sync::Arc;

/// The width the panel gives a slider's name, as its other rows' labels.
pub(super) const NAME_W: f32 = 104.0;
/// The width of a slider's name in the editor.
const NAME_FIELD_W: f32 = 130.0;
/// The width of a number's field, in the panel and in the editor: as wide as [`short`] needs.
pub(super) const NUMBER_W: f32 = 72.0;
/// The largest number the editor's range fields take: inside the GPU's own range.
const FIELD_MAX: f64 = 1.0e30;

/// A slider's name in a column `width` wide. It is the author's own words, so a long one is cut
/// short, and resting on it shows the whole.
pub(super) fn name_label(ui: &mut egui::Ui, name: &str, width: f32) {
    let h = ui.spacing().interact_size.y;
    ui.allocate_ui_with_layout(egui::vec2(width, h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(width);
        ui.add(egui::Label::new(name).truncate()).on_hover_text(name);
    });
}

/// `v` short enough for its field: four digits, or an exponent past what they can say
/// ("-0.001235", "12346", "-4.60e-13").
pub(crate) fn short(v: f64) -> String {
    let a = v.abs();
    if v == 0.0 {
        return "0".into();
    }
    if !(1.0e-3..1.0e6).contains(&a) {
        return format!("{v:.2e}");
    }
    let decimals = (3 - a.log10().floor() as i32).max(0) as usize;
    let s = format!("{v:.decimals$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// A one-line text field `width` wide. ⛔Not `TextEdit::desired_width`, which a grid overrules: a
/// field in one is as wide as its column was on the frame before, so a new column's stays as narrow as
/// the least a column can be (40 points; `p1`'s real part was, until 2026-11-30).
pub(crate) fn fixed_field(ui: &mut egui::Ui, field: egui::TextEdit<'_>, width: f32) -> egui::Response {
    let h = ui.spacing().interact_size.y;
    ui.add_sized([width, h], field.clip_text(true))
}

/// A number's field: [`short`] until it is being edited, then the whole number. Returns a number
/// typed in it, once it is done (Enter, or leaving the field) and only if the text was changed.
/// ⛔Not egui's own (`DragValue`, or the number beside a `Slider`), for two reasons. It is as wide
/// as its text: at a range of 1e-12 "-0.00000000000046" widened the whole panel, so that a drag
/// resized the picture. And it takes back the text it shows, rounded, when it is clicked and left:
/// with six decimals 5e-13 became 0 (2026-11-30).
pub(super) fn number_field(ui: &mut egui::Ui, id: egui::Id, v: f64) -> Option<f64> {
    let whole = v.to_string();
    let editing = ui.data(|d| d.get_temp::<String>(id));
    let mut text = editing.clone().unwrap_or_else(|| short(v));
    let r = fixed_field(ui, egui::TextEdit::singleline(&mut text).id(id.with("field")), NUMBER_W);
    if r.has_focus() {
        // The first frame in it still showed the short number, and nothing has been typed yet.
        let keep = if editing.is_some() { text.clone() } else { whole.clone() };
        ui.data_mut(|d| d.insert_temp(id, keep));
    }
    if !r.lost_focus() {
        return None;
    }
    ui.data_mut(|d| d.remove_temp::<String>(id));
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        return None;
    }
    editing.map(|_| text).filter(|t| *t != whole)?.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

/// A part in words: "p1, real part".
fn part_words(param: usize, part: Part) -> String {
    let name = format!("p{}", param + 1);
    match part {
        Part::Re => tr!(formula_slider_part_re, name = name),
        Part::Im => tr!(formula_slider_part_im, name = name),
    }
}

/// A new slider for a part whose value is `v`: from minus to plus a whole number at least 2 and at
/// least twice as far from 0 as `v`, so that `v` has room on both sides, with `v` as its default.
pub(crate) fn new_slider(param: usize, part: Part, v: f64) -> FormulaSlider {
    let v = if v.is_finite() { v.clamp(-FIELD_MAX / 4.0, FIELD_MAX / 4.0) } else { 0.0 };
    let m = (2.0 * v.abs()).ceil().max(2.0);
    FormulaSlider { param, part, name: part_name(param, part), min: -m, max: m, default: v }
}

impl FractadyneApp {
    /// The sliders of the custom formula on screen, for the parameters it reads.
    pub(crate) fn shown_formula_sliders(&self) -> Vec<FormulaSlider> {
        let Some(c) = self.custom.as_ref().filter(|_| self.fractal == FractalKind::Custom) else { return Vec::new() };
        // Not `shader.reads`: a tilted parameter's value is still where the slice's plane is.
        lines::read(&c.source).0.into_iter().filter(|s| c.reads(s.param)).collect()
    }

    /// The Controls panel's section for them, while a formula that has any is showing. The panel
    /// scrolls to it when that formula appears, so that its sliders show wherever the panel was; not
    /// when only a value changed, nor as a tour plays.
    pub(crate) fn formula_slider_section(&mut self, ui: &mut egui::Ui) {
        use std::hash::{Hash, Hasher};
        let sliders = self.shown_formula_sliders();
        if sliders.is_empty() {
            self.formula_dialog.sliders_seen = 0;
            return;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.custom.as_ref().map(|c| &c.source).hash(&mut h);
        let seen = std::mem::replace(&mut self.formula_dialog.sliders_seen, h.finish());
        let section = egui::CollapsingHeader::new(tr!(panel_section_formula))
            .id_salt("fractadyne.panel.formula")
            .default_open(true)
            .show(ui, |ui| {
                for s in &sliders {
                    self.formula_slider_row(ui, s);
                }
            });
        if seen != self.formula_dialog.sliders_seen && !self.tour_playing() {
            section.header_response.scroll_to_me(Some(egui::Align::Min));
        }
    }

    fn formula_slider_row(&mut self, ui: &mut egui::Ui, s: &FormulaSlider) {
        let Some((re, im)) = self.custom.as_ref().and_then(|c| c.params.get(s.param).copied()) else { return };
        let was = match s.part {
            Part::Re => re,
            Part::Im => im,
        };
        let mut v = was;
        ui.horizontal(|ui| {
            name_label(ui, &s.name, NAME_W);
            let gap = ui.spacing().item_spacing.x;
            ui.spacing_mut().slider_width = (ui.available_width() - NUMBER_W - gap).clamp(50.0, 160.0);
            // ⛔Never clamped: a value outside the range, saved or typed, stays as it is.
            let r = ui.add(egui::Slider::new(&mut v, s.min..=s.max).clamping(egui::SliderClamping::Never).show_value(false));
            if slider_double_clicked(&r) {
                v = s.default;
            }
            if self.perf.layout.formula_track.is_none() && ui.clip_rect().contains_rect(r.rect) {
                let track = egui::vec2(ui.spacing().slider_width, r.rect.height());
                self.perf.layout.formula_track = Some(egui::Rect::from_min_size(r.rect.min, track));
            }
            r.on_hover_text(format!("{}\n\n{}", part_words(s.param, s.part), tr!(panel_double_click_reset)));
            let id = egui::Id::new(("formula_slider_value", s.param, s.part == Part::Im));
            if let Some(typed) = number_field(ui, id, was) {
                v = typed;
            }
        });
        if v.to_bits() != was.to_bits() {
            self.set_formula_value(s.param, s.part, v, ui.ctx());
        }
    }

    /// Give the custom formula on screen a new value for one number, as a slider does on every frame
    /// of a drag: no shader is compiled, and a deep view builds its next reference once the one it is
    /// building is in ([`Self::drop_other_values_refs`]).
    pub(crate) fn set_formula_value(&mut self, param: usize, part: Part, value: f64, ctx: &egui::Context) {
        let Some(c) = self.custom.clone() else { return };
        let mut params = c.params.clone();
        let Some(p) = params.get_mut(param) else { return };
        match part {
            Part::Re => p.0 = value,
            Part::Im => p.1 = value,
        }
        match c.with_params(&params) {
            Ok(new) => {
                // The dialog's own field follows, while its text is this formula's.
                if self.formula_dialog.source == c.source {
                    self.formula_dialog.set_value(param, part, value);
                }
                // A tilt of this formula still compiling (the Slice section) gets the value too, or it
                // would put the old one back.
                if let Some(p) = self.formula_dialog.pending.as_mut().filter(|p| p.formula.source == new.source) {
                    if let Ok(f) = p.formula.with_params(&new.params) {
                        p.formula = f;
                    }
                }
                self.show_formula_values(Arc::new(new), ctx);
            }
            // Past what the GPU holds (only a typed value can be): the old one stays.
            Err(e) => self.set_toast(e, ctx),
        }
    }
}

impl FractadyneApp {
    /// Show new values of the custom formula on screen, whose module is the same: a slider's, or its
    /// slice's.
    pub(super) fn show_formula_values(&mut self, new: Arc<crate::custom_formula::CustomFormula>, ctx: &egui::Context) {
        self.custom = Some(new);
        self.drop_other_values_refs();
        // Both views are in motion while it drags, as the Julia view is while the pointer drives its
        // constant.
        self.pointer.settle_t = [ctx.input(|i| i.time); 2];
        self.schedule_repaint(ctx);
    }
}

/// The dialog's editor of the sliders of `source`: a row for each, which rewrites its line in the
/// text, a menu to add one, and each slider line that does not read. `params` are the dialog's
/// fields and `reads` which of them the formula reads. Returns whether it changed anything.
pub(crate) fn editor(ui: &mut egui::Ui, source: &mut String, params: &mut [(String, String)], reads: &[bool; MAX_PARAMS]) -> bool {
    let (sliders, problems) = lines::read(source);
    let mut new_text: Option<String> = None;
    let mut changed = false;
    let value = |params: &[(String, String)], param: usize, part: Part| {
        let (re, im) = &params[param];
        let typed = if part == Part::Re { re } else { im };
        typed.trim().parse::<f64>().ok().filter(|v| v.is_finite())
    };
    ui.horizontal(|ui| {
        let free: Vec<(usize, Part)> = (0..MAX_PARAMS)
            .filter(|&i| reads[i])
            .flat_map(|i| [(i, Part::Re), (i, Part::Im)])
            .filter(|&(i, part)| !sliders.iter().any(|s| (s.param, s.part) == (i, part)))
            .collect();
        ui.add_enabled_ui(!free.is_empty(), |ui| {
            ui.menu_button(tr!(formula_slider_add), |ui| {
                for (param, part) in free {
                    if ui.button(part_words(param, part)).clicked() {
                        let v = value(params, param, part).unwrap_or(0.0);
                        new_text = Some(lines::set(source, &new_slider(param, part, v)));
                        ui.close_menu();
                    }
                }
            })
            .response
            .on_hover_text(tr!(formula_slider_add_hover));
        });
        // The values the author gave, back into the fields above.
        let differ = sliders.iter().any(|s| reads[s.param] && value(params, s.param, s.part) != Some(s.default));
        if !sliders.is_empty()
            && ui
                .add_enabled(differ, egui::Button::new(tr!(formula_slider_defaults)))
                .on_hover_text(tr!(formula_slider_defaults_hover))
                .clicked()
        {
            for s in sliders.iter().filter(|s| reads[s.param]) {
                let field = &mut params[s.param];
                *(if s.part == Part::Re { &mut field.0 } else { &mut field.1 }) = s.default.to_string();
            }
            changed = true;
        }
    });
    if !sliders.is_empty() {
        egui::Grid::new("formula_slider_rows").num_columns(6).spacing([8.0, 4.0]).show(ui, |ui| {
            let head = |ui: &mut egui::Ui, text: String| {
                ui.label(egui::RichText::new(text).weak().small());
            };
            head(ui, String::new());
            head(ui, tr!(formula_slider_name));
            head(ui, tr!(formula_slider_from));
            head(ui, tr!(formula_slider_to));
            head(ui, tr!(formula_slider_default));
            ui.end_row();
            for s in &sliders {
                let mut e = s.clone();
                let mut edited = false;
                ui.label(part_name(s.param, s.part));
                // While it is being typed the name is the field's own: read back from the text, a
                // space at its end would be gone, and an emptied one would be "p1" at once.
                let id = egui::Id::new(("formula_slider_name", s.param, s.part == Part::Im));
                let mut name = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| s.name.clone());
                let r = fixed_field(ui, egui::TextEdit::singleline(&mut name).id(id.with("field")), NAME_FIELD_W);
                if r.changed() {
                    e.name = name.clone();
                    edited = true;
                }
                match r.has_focus() {
                    true => ui.data_mut(|d| d.insert_temp(id, name)),
                    false => ui.data_mut(|d| d.remove_temp::<String>(id)).map_or((), drop),
                }
                // ⛔Each end stays on its own side of the other: a line whose range is empty does not
                // read, and its row would be gone. A number on the wrong side is not taken.
                let mut number = |ui: &mut egui::Ui, which: &str, v: &mut f64, lo: f64, hi: f64| {
                    if let Some(n) = number_field(ui, id.with(which), *v).filter(|n| (lo..=hi).contains(n)) {
                        *v = n;
                        edited = true;
                    }
                };
                number(ui, "min", &mut e.min, -FIELD_MAX, s.max.next_down());
                number(ui, "max", &mut e.max, s.min.next_up(), FIELD_MAX);
                number(ui, "default", &mut e.default, s.min, s.max);
                if ui.button(crate::icons::DELETE).on_hover_text(tr!(formula_slider_remove_hover)).clicked() {
                    new_text = Some(lines::remove(source, s.param, s.part));
                } else if edited {
                    e.default = e.default.clamp(e.min, e.max);
                    new_text = Some(lines::set(source, &e));
                }
                ui.end_row();
            }
        });
    }
    let note = |ui: &mut egui::Ui, text: String| {
        ui.label(egui::RichText::new(text).small().color(ui.visuals().warn_fg_color));
    };
    for (line, problem) in problems {
        note(ui, match problem {
            Problem::Parameter => tr!(formula_slider_bad_parameter, line = line),
            Problem::Quote => tr!(formula_slider_bad_quote, line = line),
            Problem::Range => tr!(formula_slider_bad_range, line = line),
        });
    }
    for s in sliders.iter().filter(|s| !reads[s.param]) {
        note(ui, tr!(formula_slider_unread, name = part_name(s.param, s.part), param = format!("p{}", s.param + 1)));
    }
    if let Some(text) = new_text {
        *source = text;
        changed = true;
    }
    changed
}

#[cfg(test)]
#[path = "../../tests/unit/ui/formula_sliders/tests.rs"]
mod tests;
