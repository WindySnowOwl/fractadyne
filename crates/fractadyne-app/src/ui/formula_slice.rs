//! The Controls panel's Slice section, while a custom formula is showing: what the picture's plane is
//! tilted into, how steeply, and which point it goes through ([`crate::formula_slice`]).

use super::formula_sliders::{fixed_field, name_label, number_field, short, NAME_W, NUMBER_W};
use super::panels::slider_double_clicked;
use crate::custom_formula::CustomFormula;
use crate::formula_slice::{anchor_number, why_not, Slice};
use crate::{FractadyneApp, FractalKind};
use fractadyne_core::ir::parse::MAX_PARAMS;
use fractadyne_core::ir::slice::{can_slice, Axis};
use std::sync::Arc;

/// How far the slope's and the start's sliders reach, either way. The fields beside them take more.
const REACH: f64 = 2.0;
/// The most of an anchor's digits a hover shows.
const SHOWN_DIGITS: usize = 400;

/// What the "Through two points" boxes hold, as typed: the first point's c and value, then the
/// second's, each a real and an imaginary part.
#[derive(Default)]
pub(crate) struct SlicePoints {
    boxes: [[String; 2]; 4],
    error: Option<String>,
}

/// An axis as the panel names it.
fn axis_name(axis: Axis) -> String {
    match axis {
        Axis::Param(k) => format!("p{}", k + 1),
        Axis::Start => tr!(slice_start),
    }
}

/// A number's row: its name, a slider and its field. Returns the value it was given, if any.
fn number_row(ui: &mut egui::Ui, id: &str, name: &str, hover: &str, was: f64) -> Option<f64> {
    let mut v = was;
    ui.horizontal(|ui| {
        name_label(ui, name, NAME_W);
        let gap = ui.spacing().item_spacing.x;
        ui.spacing_mut().slider_width = (ui.available_width() - NUMBER_W - gap).clamp(50.0, 160.0);
        // ⛔Never clamped, as the formula's own sliders are not: a value past the ends stays.
        let r = ui.add(egui::Slider::new(&mut v, -REACH..=REACH).clamping(egui::SliderClamping::Never).show_value(false));
        if slider_double_clicked(&r) {
            v = 0.0;
        }
        r.on_hover_text(format!("{hover}\n\n{}", tr!(panel_double_click_reset)));
        if let Some(typed) = number_field(ui, egui::Id::new(("formula_slice", id)), was) {
            v = typed;
        }
    });
    (v.to_bits() != was.to_bits()).then_some(v)
}

/// An anchor's digits, cut where a hover would not show them.
fn digits(text: &str) -> String {
    let mut s: String = text.chars().take(SHOWN_DIGITS).collect();
    if s.len() < text.len() {
        s.push('…');
    }
    s
}

impl FractadyneApp {
    /// The view's center as an anchor, to every digit it has.
    pub(crate) fn center_anchor(&self) -> [String; 2] {
        [&self.viewport.center_x, &self.viewport.center_y].map(fractadyne_core::to_decimal_string)
    }

    /// The Controls panel's section, while a custom formula is showing.
    pub(crate) fn formula_slice_section(&mut self, ui: &mut egui::Ui) {
        let Some(c) = self.custom.clone().filter(|_| self.fractal == FractalKind::Custom) else { return };
        egui::CollapsingHeader::new(tr!(panel_section_slice))
            .id_salt("fractadyne.panel.slice")
            .default_open(true)
            .show(ui, |ui| {
                self.slice_axis_row(ui, &c);
                let Some(s) = &c.slice else { return };
                let mut new = s.clone();
                let name = axis_name(s.axis);
                let hover = tr!(slice_slope_hover, name = name.as_str());
                let re = number_row(ui, "slope_re", &tr!(slice_slope_re), &hover, s.slope.0);
                let im = number_row(ui, "slope_im", &tr!(slice_slope_im), &hover, s.slope.1);
                new.slope = (re.unwrap_or(s.slope.0), im.unwrap_or(s.slope.1));
                let mut changed = re.is_some() || im.is_some();
                if s.axis == Axis::Start {
                    let re = number_row(ui, "start_re", &tr!(slice_start_re), &tr!(slice_start_hover), s.start.0);
                    let im = number_row(ui, "start_im", &tr!(slice_start_im), &tr!(slice_start_hover), s.start.1);
                    new.start = (re.unwrap_or(s.start.0), im.unwrap_or(s.start.1));
                    changed |= re.is_some() || im.is_some();
                }
                if changed {
                    self.set_formula_slice(Some(new), &c.params, ui.ctx());
                }
                ui.horizontal(|ui| {
                    name_label(ui, &tr!(slice_through), NAME_W);
                    let at = |i: usize| short(s.anchor[i].parse().unwrap_or(0.0));
                    ui.add(egui::Label::new(format!("{}, {}", at(0), at(1))).truncate()).on_hover_text(tr!(
                        slice_through_hover,
                        name = name.as_str(),
                        re = digits(&s.anchor[0]),
                        im = digits(&s.anchor[1])
                    ));
                });
                if ui.button(tr!(slice_use_center)).on_hover_text(tr!(slice_use_center_hover)).clicked() {
                    let (moved, params) = s.anchored(&c.params, self.center_anchor());
                    self.set_formula_slice(Some(moved), &params, ui.ctx());
                }
                egui::CollapsingHeader::new(tr!(slice_points))
                    .id_salt("fractadyne.panel.slice.points")
                    .show(ui, |ui| self.slice_points_rows(ui, &c, s.axis, &name));
                if let Some(note) = c.slice_depth_note() {
                    ui.label(egui::RichText::new(note).weak().small());
                }
            });
    }

    /// What to tilt: nothing, one of the parameters the formula reads, or where its orbits start.
    fn slice_axis_row(&mut self, ui: &mut egui::Ui, c: &CustomFormula) {
        let now = c.slice.as_ref().map(|s| s.axis);
        let mut pick = now;
        let axes = (0..MAX_PARAMS as u16).map(Axis::Param).filter(|a| can_slice(&c.formula, *a).is_ok()).chain([Axis::Start]);
        ui.horizontal(|ui| {
            name_label(ui, &tr!(slice_tilt), NAME_W);
            egui::ComboBox::from_id_salt("formula_slice_axis")
                .selected_text(now.map_or_else(|| tr!(slice_nothing), axis_name))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut pick, None, tr!(slice_nothing));
                    for a in axes {
                        let can = can_slice(&c.formula, a);
                        let r = ui.add_enabled_ui(can.is_ok(), |ui| ui.selectable_value(&mut pick, Some(a), axis_name(a))).inner;
                        if let Err(why) = can {
                            r.on_disabled_hover_text(why_not(why));
                        }
                    }
                })
                .response
                .on_hover_text(tr!(slice_tilt_hover));
        });
        if pick != now {
            // Flat, about the view's center: nothing on screen changes until the slope does.
            let slice = pick.map(|axis| Slice::flat(axis, self.center_anchor()));
            self.set_formula_slice(slice, &c.params, ui.ctx());
        }
    }

    /// The boxes for a plane through two points, and their button.
    fn slice_points_rows(&mut self, ui: &mut egui::Ui, c: &CustomFormula, axis: Axis, name: &str) {
        let points = &mut self.formula_dialog.slice_points;
        let half = ((ui.available_width() - NAME_W - 2.0 * ui.spacing().item_spacing.x) / 2.0).clamp(60.0, 140.0);
        for (row, pair) in points.boxes.iter_mut().enumerate() {
            let label = match row {
                0 => tr!(slice_first_c),
                1 => tr!(slice_first_value, name = name),
                2 => tr!(slice_second_c),
                _ => tr!(slice_second_value, name = name),
            };
            ui.horizontal(|ui| {
                name_label(ui, &label, NAME_W);
                for (text, hint) in pair.iter_mut().zip(["re", "im"]) {
                    if fixed_field(ui, egui::TextEdit::singleline(text).hint_text(hint), half).changed() {
                        points.error = None;
                    }
                }
            });
        }
        if ui.button(tr!(slice_points_apply)).on_hover_text(tr!(slice_points_hover, name = name)).clicked() {
            // An empty box is 0, as the dialog's parameters are.
            let filled = |t: &str| if t.trim().is_empty() { "0".to_string() } else { t.to_string() };
            let c_of = |k: usize| {
                let [re, im] = points.boxes[k].each_ref().map(|t| anchor_number(&filled(t)));
                Some([re?, im?])
            };
            let value_of = |k: usize| {
                let [re, im] = points.boxes[k].each_ref().map(|t| filled(t).trim().parse::<f64>().ok().filter(|v| v.is_finite()));
                Some((re?, im?))
            };
            match (c_of(0), value_of(1), c_of(2), value_of(3)) {
                (Some(c1), Some(v1), Some(c2), Some(v2)) => match Slice::through(axis, &c.params, (c1, v1), (c2, v2)) {
                    Some((slice, params)) => {
                        points.error = None;
                        self.set_formula_slice(Some(slice), &params, ui.ctx());
                    }
                    None => points.error = Some(tr!(slice_points_same)),
                },
                _ => points.error = Some(tr!(slice_points_bad)),
            }
        }
        if let Some(e) = &self.formula_dialog.slice_points.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
    }

    /// Draw the custom formula on screen along `slice`, or none, with these parameters. Tilting what
    /// it already tilts is only new values, as a slider's are; tilting something else is another
    /// module, compiled off the render thread while the view keeps its picture.
    pub(crate) fn set_formula_slice(&mut self, slice: Option<Slice>, params: &[(f64, f64)], ctx: &egui::Context) {
        let Some(c) = self.custom.clone() else { return };
        let tilts = |s: &Option<Slice>| s.as_ref().map(|s| s.axis);
        let values_only = tilts(&c.slice) == tilts(&slice);
        match c.with_slice(slice).and_then(|f| f.with_params(params)) {
            Ok(new) => {
                self.formula_dialog.slice_changed(&new.source);
                if self.formula_dialog.source == new.source {
                    for (k, &(re, im)) in new.params.iter().enumerate() {
                        if c.params[k] != (re, im) {
                            self.formula_dialog.set_value(k, crate::formula_sliders::Part::Re, re);
                            self.formula_dialog.set_value(k, crate::formula_sliders::Part::Im, im);
                        }
                    }
                }
                if values_only {
                    self.formula_dialog.pending = None; // an older tilt still compiling is out of date
                    self.show_formula_values(Arc::new(new), ctx);
                } else {
                    self.apply_custom_formula_async(new, None);
                    self.schedule_repaint(ctx);
                }
            }
            // Past what the GPU holds (only a typed value can be): the old one stays.
            Err(e) => self.set_toast(e, ctx),
        }
    }
}
