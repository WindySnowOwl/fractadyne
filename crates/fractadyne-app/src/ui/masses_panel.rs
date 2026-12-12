//! The Masses section of the Controls panel and the masses' markers on the view (design/masses.md §4
//! points 1 and 2, §15). The section: up to four masses, each with its position, pull, swirl and
//! softness and a button that removes it, a button that adds one, how their pull falls off and the
//! momentum an orbit keeps (§17). Each
//! number is a slider and the formula sliders' exact field ([`super::formula_sliders::number_field`]):
//! past about 1e16x every bit of a setting is another picture (§3 rule 6), so a typed value is kept as
//! typed, and a slider never clamps one outside its reach. The markers: a ring at each mass, dragged to
//! move it.

use super::formula_sliders::{name_label, number_field, NAME_W, NUMBER_W};
use super::panels::slider_double_clicked;
use crate::theme::BRAND_ACCENT;
use crate::FractadyneApp;
use fractadyne_core::masses::{
    Falloff, Mass, Masses, MASSES_MAX, MOMENTUM_MAX, PULL_MAX, SOFT_MAX, SOFT_MIN, SWIRL_MAX,
};

/// How near a press must land to a marker, in points, to drag its mass instead of the view.
const MARKER_REACH: f32 = 12.0;
/// The markers' ring radius, in points.
const MARKER_R: f32 = 8.0;
/// The deepest view the markers show in (log2 of the magnification, about 1e13x): deeper a drag cannot
/// move a mass by a pixel (design §3 rule 6), and positions are typed in the panel.
const MARKER_LOG2_MAG_MAX: f64 = 43.0;

/// A mass whose marker is being dragged.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MassDrag {
    /// Which mass.
    index: usize,
    /// Whether on the dual view's Julia pane.
    julia_pane: bool,
    /// In a deep view, where the marker shows until the release puts the mass there.
    shown: Option<(f64, f64)>,
}

/// Where a new mass goes: the set's top first (design §10 item 6), then its bottom, left and right.
pub(crate) const NEW_PLACES: [(f64, f64); MASSES_MAX] =
    [(0.0, 0.8), (0.0, -0.8), (-1.4, 0.0), (0.6, 0.0)];

/// The new mass for a list of `n`: [`Mass::NEW`] at the first of [`NEW_PLACES`] none of the masses sits
/// on, so that two new masses never share a place.
pub(crate) fn new_mass(list: &[Mass]) -> Mass {
    let (x, y) = NEW_PLACES
        .into_iter()
        .find(|&(x, y)| !list.iter().any(|m| m.x == x && m.y == y))
        .unwrap_or(NEW_PLACES[0]);
    Mass { x, y, ..Mass::NEW }
}

/// One number of a mass: a slider over `range` (never clamping a value outside it; a double-click puts
/// back `default`) and its exact field. The value it leaves, `v` when nothing changed it.
#[allow(clippy::too_many_arguments)]
fn value_row(
    ui: &mut egui::Ui,
    name: &str,
    hover: &str,
    id: egui::Id,
    v: f64,
    range: std::ops::RangeInclusive<f64>,
    default: f64,
    log: bool,
) -> f64 {
    let mut out = v;
    ui.horizontal(|ui| {
        name_label(ui, name, NAME_W);
        let gap = ui.spacing().item_spacing.x;
        ui.spacing_mut().slider_width = (ui.available_width() - NUMBER_W - gap).clamp(50.0, 160.0);
        let mut s = v;
        let r = ui.add(
            egui::Slider::new(&mut s, range)
                .clamping(egui::SliderClamping::Never)
                .logarithmic(log)
                .show_value(false),
        );
        if r.changed() {
            out = s;
        }
        if slider_double_clicked(&r) {
            out = default;
        }
        r.on_hover_text(format!("{hover}\n\n{}", tr!(panel_double_click_reset)));
        if let Some(typed) = number_field(ui, id, v) {
            out = typed;
        }
    });
    out
}

impl FractadyneApp {
    /// The Masses section's rows (design/masses.md §4 point 1): for a family that takes masses
    /// ([`crate::fractal::FractalKind::takes_masses`]). A change replaces [`Self::masses`] whole
    /// (`Masses::new` holds each value to what the arithmetic takes), and every key the picture is
    /// cached by follows (`masses_now`, `custom_reference_key`).
    pub(crate) fn masses_section(&mut self, ui: &mut egui::Ui) {
        let mut list: Vec<Mass> = self
            .masses
            .as_ref()
            .map(|m| m.list().to_vec())
            .unwrap_or_default();
        let mut falloff = self.masses.as_ref().map(|m| m.falloff).unwrap_or_default();
        let mut momentum = self.masses.as_ref().map_or(0.0, Masses::momentum);
        let was = (list.clone(), falloff, momentum);
        if list.is_empty() {
            ui.label(egui::RichText::new(tr!(masses_none)).small().weak());
        }
        let mut remove = None;
        for (i, m) in list.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(tr!(masses_mass, n = i + 1)).strong());
                if ui
                    .small_button(crate::icons::DELETE)
                    .on_hover_text(tr!(masses_remove_hover))
                    .clicked()
                {
                    remove = Some(i);
                }
            });
            let id = |k: &str| egui::Id::new(("mass_value", i, k.to_string()));
            let place = NEW_PLACES[i.min(MASSES_MAX - 1)];
            let position = tr!(masses_position_hover);
            m.x = value_row(
                ui,
                &tr!(masses_x),
                &position,
                id("x"),
                m.x,
                -2.0..=2.0,
                place.0,
                false,
            );
            m.y = value_row(
                ui,
                &tr!(masses_y),
                &position,
                id("y"),
                m.y,
                -2.0..=2.0,
                place.1,
                false,
            );
            m.pull = value_row(
                ui,
                &tr!(masses_pull),
                &tr!(masses_pull_hover),
                id("pull"),
                m.pull,
                -PULL_MAX..=PULL_MAX,
                Mass::NEW.pull,
                false,
            );
            m.swirl = value_row(
                ui,
                &tr!(masses_swirl),
                &tr!(masses_swirl_hover),
                id("swirl"),
                m.swirl,
                -SWIRL_MAX..=SWIRL_MAX,
                Mass::NEW.swirl,
                false,
            );
            m.soft = value_row(
                ui,
                &tr!(masses_soft),
                &tr!(masses_soft_hover),
                id("soft"),
                m.soft,
                SOFT_MIN..=SOFT_MAX,
                Mass::NEW.soft,
                true,
            );
        }
        if let Some(i) = remove {
            list.remove(i);
        }
        let full = list.len() >= MASSES_MAX;
        let add = ui
            .add_enabled(
                !full,
                egui::Button::new(format!("{}  {}", crate::icons::ADD, tr!(masses_add))),
            )
            .on_hover_text(tr!(masses_add_hover))
            .on_disabled_hover_text(tr!(masses_add_full));
        if add.clicked() {
            list.push(new_mass(&list));
        }
        if !list.is_empty() {
            super::labelled(ui, &tr!(masses_falloff), |ui| {
                let label = |f: Falloff| match f {
                    Falloff::Plane => tr!(masses_falloff_plane),
                    Falloff::Space => tr!(masses_falloff_space),
                };
                egui::ComboBox::from_id_salt("panel_masses_falloff")
                    .selected_text(label(falloff))
                    .show_ui(ui, |ui| {
                        for f in [Falloff::Plane, Falloff::Space] {
                            ui.selectable_value(&mut falloff, f, label(f));
                        }
                    })
                    .response
                    .on_hover_text(tr!(masses_falloff_hover));
            });
            // The momentum (design/masses.md §17): how much of its last pull an orbit keeps.
            momentum = value_row(
                ui,
                &tr!(masses_momentum),
                &tr!(masses_momentum_hover),
                egui::Id::new("mass_momentum"),
                momentum,
                0.0..=MOMENTUM_MAX,
                0.0,
                false,
            );
        }
        // Compared by bits: a value typed equal to the one shown is no change.
        let bits = |l: &[Mass]| {
            l.iter()
                .flat_map(|m| [m.x, m.y, m.pull, m.swirl, m.soft])
                .map(f64::to_bits)
                .collect::<Vec<_>>()
        };
        if bits(&list) != bits(&was.0) || falloff != was.1 || momentum.to_bits() != was.2.to_bits()
        {
            self.masses = (!list.is_empty()).then(|| Masses::new(list, falloff, momentum));
        }
    }

    /// The viewport of the pane the markers are drawn in: the dual view's Julia pane with `julia_pane`,
    /// else the main view.
    fn marker_viewport(&self, julia_pane: bool) -> &fractadyne_core::Viewport {
        if julia_pane {
            &self.julia_viewport
        } else {
            &self.viewport
        }
    }

    /// Whether the masses' markers are on a pane (design §4 point 2): a family that takes masses, some
    /// masses, the pane shallower than [`MARKER_LOG2_MAG_MAX`], and no tour playing (a presentation, not
    /// an interaction). A mass sits in the plane the orbits move in, so its marker is at the same numbers
    /// in the parameter plane and in a Julia set's.
    pub(crate) fn mass_markers_shown(&self, julia_pane: bool) -> bool {
        self.fractal.takes_masses()
            && self.masses.as_ref().is_some_and(|m| !m.list().is_empty())
            && self.marker_viewport(julia_pane).log2_magnification() < MARKER_LOG2_MAG_MAX
            && !self.tour_playing()
    }

    /// Each mass's marker in `rect` (`ppp` pixels a point): its index, where it is on screen (the
    /// dragged one where the drag holds it), and the mass.
    fn mass_marker_points(
        &self,
        rect: egui::Rect,
        ppp: f64,
        julia_pane: bool,
    ) -> Vec<(usize, egui::Pos2, Mass)> {
        let Some(m) = self.masses.as_ref() else {
            return Vec::new();
        };
        let vp = self.marker_viewport(julia_pane);
        m.list()
            .iter()
            .enumerate()
            .map(|(i, mass)| {
                let at = match self.pointer.mass_drag {
                    Some(MassDrag {
                        index,
                        shown: Some(p),
                        ..
                    }) if index == i => p,
                    _ => (mass.x, mass.y),
                };
                let (px, py) = vp.pixel_of_f64(at);
                (
                    i,
                    egui::pos2(
                        rect.min.x + (px / ppp) as f32,
                        rect.min.y + (py / ppp) as f32,
                    ),
                    *mass,
                )
            })
            .collect()
    }

    /// The marker within [`MARKER_REACH`] of `p`, the nearest.
    fn mass_marker_at(
        &self,
        rect: egui::Rect,
        ppp: f64,
        p: egui::Pos2,
        julia_pane: bool,
    ) -> Option<usize> {
        self.mass_marker_points(rect, ppp, julia_pane)
            .into_iter()
            .map(|(i, q, _)| (i, q.distance(p)))
            .filter(|&(_, d)| d <= MARKER_REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// A press on a marker drags its mass, not the pane (design §4 point 2). Returns whether a mass is
    /// being dragged on this pane this frame, so the pane's own pan and turn step aside. In direct
    /// arithmetic the picture follows the drag; deeper, where a moved mass needs a new reference orbit,
    /// the marker moves and the mass takes its place on the release.
    pub(crate) fn mass_marker_drag(
        &mut self,
        response: &egui::Response,
        rect: egui::Rect,
        ppp: f64,
        ctx: &egui::Context,
        julia_pane: bool,
    ) -> bool {
        let on_this_pane = |d: &MassDrag| d.julia_pane == julia_pane;
        if !self.mass_markers_shown(julia_pane) {
            if self.pointer.mass_drag.is_some_and(|d| on_this_pane(&d)) {
                self.pointer.mass_drag = None;
            }
            return false;
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            let press = ctx.input(|i| i.pointer.press_origin());
            if let Some(index) = press.and_then(|p| self.mass_marker_at(rect, ppp, p, julia_pane)) {
                self.pointer.mass_drag = Some(MassDrag {
                    index,
                    julia_pane,
                    shown: None,
                });
            }
        }
        let Some(MassDrag { index: i, .. }) = self.pointer.mass_drag.filter(on_this_pane) else {
            if response
                .hover_pos()
                .is_some_and(|p| self.mass_marker_at(rect, ppp, p, julia_pane).is_some())
            {
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            }
            return false;
        };
        let vp = self.marker_viewport(julia_pane);
        let julia = julia_pane || (!self.dual && self.julia_mode);
        let deep = !self
            .live_render_mode(self.fractal, julia, vp.magnification())
            .is_direct();
        if response.dragged_by(egui::PointerButton::Primary) {
            if let Some(p) = response.interact_pointer_pos() {
                let l = p - rect.min;
                let at = self
                    .marker_viewport(julia_pane)
                    .complex_at_pixel_f64(l.x as f64 * ppp, l.y as f64 * ppp);
                if deep {
                    self.pointer.mass_drag = Some(MassDrag {
                        index: i,
                        julia_pane,
                        shown: Some(at),
                    });
                } else {
                    self.move_mass(i, at);
                }
            }
        }
        if response.drag_stopped() || !ctx.input(|inp| inp.pointer.primary_down()) {
            if let Some(MassDrag {
                index,
                shown: Some(at),
                ..
            }) = self.pointer.mass_drag
            {
                self.move_mass(index, at);
            }
            self.pointer.mass_drag = None;
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        true
    }

    /// Put mass `i` at `(x, y)`, keeping the rest.
    fn move_mass(&mut self, i: usize, (x, y): (f64, f64)) {
        let Some(m) = self.masses.as_ref() else {
            return;
        };
        let mut list = m.list().to_vec();
        let Some(mass) = list.get_mut(i) else { return };
        mass.x = x;
        mass.y = y;
        self.masses = Some(Masses::new(list, m.falloff, m.momentum()));
    }

    /// Draw the masses' markers on `painter` (a pane's `rect`), after the picture: a ring at each mass
    /// with a plus for a pull or a minus for a push, a turning arc for a swirl, and its number; the one
    /// under the pointer or being dragged in the accent color.
    pub(crate) fn draw_mass_markers(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        ppp: f64,
        hover: Option<egui::Pos2>,
        julia_pane: bool,
    ) {
        if !self.mass_markers_shown(julia_pane) {
            return;
        }
        let hot = self
            .pointer
            .mass_drag
            .map(|d| d.index)
            .or_else(|| hover.and_then(|p| self.mass_marker_at(rect, ppp, p, julia_pane)));
        for (i, p, m) in self.mass_marker_points(rect, ppp, julia_pane) {
            if !rect.expand(MARKER_REACH).contains(p) {
                continue;
            }
            let col = if hot == Some(i) {
                BRAND_ACCENT
            } else {
                egui::Color32::WHITE
            };
            let stroke = egui::Stroke::new(1.5_f32, col);
            painter.circle_filled(p, MARKER_R + 2.0, egui::Color32::from_black_alpha(110));
            painter.circle_stroke(p, MARKER_R, stroke);
            let h = MARKER_R * 0.55;
            if m.pull != 0.0 {
                painter.line_segment([p - egui::vec2(h, 0.0), p + egui::vec2(h, 0.0)], stroke);
            }
            if m.pull > 0.0 {
                painter.line_segment([p - egui::vec2(0.0, h), p + egui::vec2(0.0, h)], stroke);
            }
            if m.swirl != 0.0 {
                // A three-quarter arc outside the ring, ending in a tick that shows which way it turns.
                let r = MARKER_R + 4.0;
                let dir = if m.swirl > 0.0 { -1.0 } else { 1.0 };
                let pts: Vec<egui::Pos2> = (0..=12)
                    .map(|k| {
                        let a = dir * (k as f32 / 12.0) * 1.5 * std::f32::consts::PI;
                        p + egui::vec2(a.cos(), a.sin()) * r
                    })
                    .collect();
                if let (Some(&end), Some(&before)) =
                    (pts.last(), pts.get(pts.len().wrapping_sub(2)))
                {
                    let back = (before - end).normalized() * 4.0;
                    let side = egui::vec2(-back.y, back.x) * 0.6;
                    painter.line_segment([end, end + back + side], stroke);
                    painter.line_segment([end, end + back - side], stroke);
                }
                painter.add(egui::Shape::line(pts, stroke));
            }
            painter.text(
                p + egui::vec2(MARKER_R + 3.0, -(MARKER_R + 3.0)),
                egui::Align2::LEFT_BOTTOM,
                format!("{}", i + 1),
                egui::FontId::proportional(11.0),
                col,
            );
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ui/masses_panel/tests.rs"]
mod tests;
