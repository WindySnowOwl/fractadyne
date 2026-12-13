//! The Masses section of the Controls panel and the masses' markers on the view (design/masses.md §4
//! points 1 and 2, §15, §18). The section: up to four masses, each with its position, pull, swirl and
//! softness, its start velocity and a pin, and a button that removes it; a button that adds one; how
//! their pull falls off and the momentum an orbit keeps (§17); and their motion in each other's pull
//! (§18): a preset, play, step and reset, the time, the speed and the trails. Each number is a slider
//! and the formula sliders' exact field ([`super::formula_sliders::number_field`]): past about 1e16x
//! every bit of a setting is another picture (§3 rule 6), so a typed value is kept as typed, and a
//! slider never clamps one outside its reach. The rows are where the masses START; the markers show
//! where they are at the motion's time: a ring at each mass, dragged to move it, an arrow for its
//! velocity whose tip is dragged to change it, a Shift-drag on the ring throws it, and the trail
//! behind it.

use super::formula_sliders::{name_label, number_field, NAME_W, NUMBER_W};
use super::panels::slider_double_clicked;
use crate::mass_motion::{
    GRID_STRENGTH_DEFAULT, GRID_STRENGTH_MAX, GRID_STRENGTH_MIN, SPEED_DEFAULT, SPEED_MAX,
    SPEED_MIN,
};
use crate::theme::BRAND_ACCENT;
use crate::FractadyneApp;
use fractadyne_core::masses::motion::{Body, Motion, Preset, T_MAX};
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
/// A velocity arrow reaches where the mass would be this much time later at that velocity.
const ARROW_TIME: f64 = 2.0;
/// The velocity arrow's tip handle's radius, in points.
const TIP_R: f32 = 4.0;
/// The time slider's reach for masses that are not a looping preset (a typed time goes to `T_MAX`).
const TIME_SPAN: f64 = 100.0;
/// The distortion grid's cell at most, in points (a power of two in plane units at most this), and
/// how far apart its lines' points are drawn.
const GRID_CELL_PX: f64 = 48.0;
const GRID_STEP_PX: f64 = 6.0;

/// What a drag on the masses' markers is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum DragKind {
    /// Moving the mass.
    Move,
    /// Setting its velocity: its arrow's tip dragged, or the mass thrown (Shift-drag).
    Velocity,
}

/// A mass whose marker is being dragged.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MassDrag {
    /// Which mass.
    index: usize,
    /// Whether on the dual view's Julia pane.
    julia_pane: bool,
    /// Moving it or setting its velocity.
    kind: DragKind,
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

/// A preset's name in the panel.
fn preset_label(p: Preset) -> String {
    match p {
        Preset::Binary => tr!(masses_preset_binary),
        Preset::Planet => tr!(masses_preset_planet),
        Preset::Rosette => tr!(masses_preset_rosette),
        Preset::Triangle => tr!(masses_preset_triangle),
        Preset::Eight => tr!(masses_preset_eight),
    }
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

/// What the Motion rows asked for, done after the rows are drawn (each replaces the masses).
#[derive(Default)]
struct MotionAsk {
    preset: Option<Preset>,
    play: Option<bool>,
    step: bool,
    reset: bool,
}

impl FractadyneApp {
    /// The Masses section's rows (design/masses.md §4 point 1, §18): for a family that takes masses
    /// ([`crate::fractal::FractalKind::takes_masses`]). A change replaces [`Self::masses`] whole
    /// (`Masses::new` and `with_motion` hold each value to what the arithmetic takes), and every key
    /// the picture is cached by follows (`masses_now`, `custom_reference_key`).
    pub(crate) fn masses_section(&mut self, ui: &mut egui::Ui) {
        let mut list: Vec<Mass> = self
            .masses
            .as_ref()
            .map(|m| m.list().to_vec())
            .unwrap_or_default();
        let mut falloff = self.masses.as_ref().map(|m| m.falloff).unwrap_or_default();
        let mut momentum = self.masses.as_ref().map_or(0.0, Masses::momentum);
        let mut motion = self.mass_motion();
        let was = (list.clone(), falloff, momentum, motion);
        if list.is_empty() {
            ui.label(egui::RichText::new(tr!(masses_none)).small().weak());
        }
        let mut remove = None;
        for (i, m) in list.iter_mut().enumerate() {
            let body = &mut motion.bodies[i];
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(tr!(masses_mass, n = i + 1)).strong());
                ui.checkbox(&mut body.pinned, tr!(masses_pinned))
                    .on_hover_text(tr!(masses_pinned_hover));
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
            // Its start velocity (§18), x then y; a pinned mass has none.
            if !body.pinned {
                ui.horizontal(|ui| {
                    name_label(ui, &tr!(masses_velocity), NAME_W);
                    if let Some(v) = number_field(ui, id("vx"), body.vx) {
                        body.vx = v;
                    }
                    if let Some(v) = number_field(ui, id("vy"), body.vy) {
                        body.vy = v;
                    }
                })
                .response
                .on_hover_text(tr!(masses_velocity_hover));
            }
        }
        if let Some(i) = remove {
            list.remove(i);
            motion.remove(i);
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
            motion.bodies[list.len()] = Body::default();
            list.push(new_mass(&list));
        }
        let mut ask = MotionAsk::default();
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
            // The distortion grid (§18 item 8): how the masses pull the plane, drawn on the view.
            ui.checkbox(&mut self.mass_play.grid, tr!(masses_grid))
                .on_hover_text(tr!(masses_grid_hover));
            if self.mass_play.grid {
                let s = value_row(
                    ui,
                    &tr!(masses_grid_strength),
                    &tr!(masses_grid_strength_hover),
                    egui::Id::new("mass_grid_strength"),
                    self.mass_play.grid_strength,
                    GRID_STRENGTH_MIN..=GRID_STRENGTH_MAX,
                    GRID_STRENGTH_DEFAULT,
                    true,
                );
                if s.is_finite() {
                    self.mass_play.grid_strength = s.clamp(GRID_STRENGTH_MIN, GRID_STRENGTH_MAX);
                }
            }
            self.motion_rows(ui, &mut motion, &mut ask);
        }
        // Compared by bits: a value typed equal to the one shown is no change.
        let bits = |l: &[Mass], m: &Motion| {
            let mut b: Vec<u64> = l
                .iter()
                .flat_map(|m| [m.x, m.y, m.pull, m.swirl, m.soft])
                .map(f64::to_bits)
                .collect();
            for body in &m.bodies[..l.len()] {
                b.extend([body.vx.to_bits(), body.vy.to_bits(), u64::from(body.pinned)]);
            }
            b.push(m.t.to_bits());
            b
        };
        if bits(&list, &motion) != bits(&was.0, &was.3)
            || falloff != was.1
            || momentum.to_bits() != was.2.to_bits()
        {
            if motion.t != was.3.t {
                // A time typed or scrubbed: the picture holds there.
                self.play_masses(false);
            }
            self.masses = (!list.is_empty())
                .then(|| Masses::new(list, falloff, momentum).with_motion(motion));
        }
        if let Some(p) = ask.preset {
            self.apply_mass_preset(p);
        }
        if ask.reset {
            self.reset_masses();
        }
        if ask.step {
            self.step_masses();
        }
        if let Some(on) = ask.play {
            self.play_masses(on);
        }
    }

    /// The Motion rows (design §18): a preset, play or pause, step, reset, the time, the speed, the
    /// trails. The time edits `motion` in place; the buttons and the preset are asked for in `ask`.
    fn motion_rows(&mut self, ui: &mut egui::Ui, motion: &mut Motion, ask: &mut MotionAsk) {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(tr!(masses_motion)).strong())
            .on_hover_text(tr!(masses_motion_hover));
        let current = self.mass_preset();
        super::labelled(ui, &tr!(masses_preset), |ui| {
            egui::ComboBox::from_id_salt("panel_masses_preset")
                .selected_text(current.map_or_else(|| tr!(masses_preset_choose), preset_label))
                .show_ui(ui, |ui| {
                    for p in Preset::ALL {
                        if ui
                            .selectable_label(current == Some(p), preset_label(p))
                            .clicked()
                        {
                            ask.preset = Some(p);
                        }
                    }
                })
                .response
                .on_hover_text(tr!(masses_preset_hover));
        });
        ui.horizontal(|ui| {
            name_label(ui, "", NAME_W);
            let playing = self.mass_play.playing;
            let (icon, hover) = if playing {
                (crate::icons::PAUSE, tr!(masses_pause))
            } else {
                (crate::icons::PLAY, tr!(masses_play))
            };
            if ui.button(icon).on_hover_text(hover).clicked() {
                ask.play = Some(!playing);
            }
            if ui
                .button(crate::icons::FORWARD)
                .on_hover_text(tr!(masses_step))
                .clicked()
            {
                ask.step = true;
            }
            if ui
                .button(crate::icons::SKIP_BACK)
                .on_hover_text(tr!(masses_reset))
                .clicked()
            {
                ask.reset = true;
            }
        });
        let span = current.and_then(Preset::period).unwrap_or(TIME_SPAN);
        let t = value_row(
            ui,
            &tr!(masses_time),
            &tr!(masses_time_hover),
            egui::Id::new("mass_time"),
            motion.t,
            0.0..=span,
            0.0,
            false,
        );
        motion.t = if t.is_finite() {
            t.clamp(0.0, T_MAX)
        } else {
            motion.t
        };
        let speed = value_row(
            ui,
            &tr!(masses_speed),
            &tr!(masses_speed_hover),
            egui::Id::new("mass_speed"),
            self.mass_play.speed,
            SPEED_MIN..=SPEED_MAX,
            SPEED_DEFAULT,
            true,
        );
        if speed.is_finite() {
            self.mass_play.speed = speed.clamp(SPEED_MIN, SPEED_MAX);
        }
        ui.checkbox(&mut self.mass_play.trails, tr!(masses_trails))
            .on_hover_text(tr!(masses_trails_hover));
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

    /// The screen point of plane point `at` in `rect` (`ppp` pixels a point) on a pane.
    fn marker_screen(
        &self,
        rect: egui::Rect,
        ppp: f64,
        julia_pane: bool,
        at: (f64, f64),
    ) -> egui::Pos2 {
        let (px, py) = self.marker_viewport(julia_pane).pixel_of_f64(at);
        egui::pos2(
            rect.min.x + (px / ppp) as f32,
            rect.min.y + (py / ppp) as f32,
        )
    }

    /// The plane point under screen point `p` in `rect` on a pane.
    fn marker_plane(
        &self,
        rect: egui::Rect,
        ppp: f64,
        julia_pane: bool,
        p: egui::Pos2,
    ) -> (f64, f64) {
        let l = p - rect.min;
        self.marker_viewport(julia_pane)
            .complex_at_pixel_f64(l.x as f64 * ppp, l.y as f64 * ppp)
    }

    /// Each mass's marker in `rect` (`ppp` pixels a point): its index, where it is on screen (where the
    /// motion has it at its time, the dragged one where the drag holds it), the mass, and its velocity
    /// arrow's tip on screen (`None` for a pinned or still mass).
    fn mass_marker_points(
        &self,
        rect: egui::Rect,
        ppp: f64,
        julia_pane: bool,
    ) -> Vec<(usize, egui::Pos2, Mass, Option<egui::Pos2>)> {
        let Some(m) = self.masses_moved() else {
            return Vec::new();
        };
        let v = self.mass_velocities_now();
        m.list()
            .iter()
            .enumerate()
            .map(|(i, mass)| {
                let at = match self.pointer.mass_drag {
                    Some(MassDrag {
                        index,
                        kind: DragKind::Move,
                        shown: Some(p),
                        ..
                    }) if index == i => p,
                    _ => (mass.x, mass.y),
                };
                let (vx, vy) = v[i];
                let tip = (vx != 0.0 || vy != 0.0).then(|| {
                    self.marker_screen(
                        rect,
                        ppp,
                        julia_pane,
                        (at.0 + vx * ARROW_TIME, at.1 + vy * ARROW_TIME),
                    )
                });
                (i, self.marker_screen(rect, ppp, julia_pane, at), *mass, tip)
            })
            .collect()
    }

    /// The marker (or, with `tips`, a velocity arrow's tip, nearer than the rings) within
    /// [`MARKER_REACH`] of `p`, the nearest: its index and whether it is a tip.
    fn mass_marker_at(
        &self,
        rect: egui::Rect,
        ppp: f64,
        p: egui::Pos2,
        julia_pane: bool,
    ) -> Option<(usize, DragKind)> {
        let points = self.mass_marker_points(rect, ppp, julia_pane);
        let near = |q: egui::Pos2| q.distance(p) <= MARKER_REACH;
        let tip = points
            .iter()
            .filter_map(|&(i, _, _, tip)| tip.filter(|&q| near(q)).map(|q| (i, q.distance(p))))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = tip {
            return Some((i, DragKind::Velocity));
        }
        points
            .into_iter()
            .map(|(i, q, _, _)| (i, q.distance(p)))
            .filter(|&(_, d)| d <= MARKER_REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| (i, DragKind::Move))
    }

    /// A press on a marker drags its mass, not the pane (design §4 point 2); on a velocity arrow's tip,
    /// or with Shift held on the ring, it sets the mass's velocity (a throw, §18). Returns whether a
    /// mass is being dragged on this pane this frame, so the pane's own pan and turn step aside. In
    /// direct arithmetic the picture follows a move; deeper, where a moved mass needs a new reference
    /// orbit, the marker moves and the mass takes its place on the release. At a time past 0 a drag
    /// first makes the masses' places then their new start (it picks the mass up where it is) and
    /// pauses the motion.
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
            let shift = ctx.input(|i| i.modifiers.shift);
            if let Some((index, kind)) =
                press.and_then(|p| self.mass_marker_at(rect, ppp, p, julia_pane))
            {
                let pinned = self.mass_motion().bodies[index].pinned;
                let kind = if shift && !pinned {
                    DragKind::Velocity
                } else {
                    kind
                };
                self.play_masses(false);
                self.rebase_masses();
                self.pointer.mass_drag = Some(MassDrag {
                    index,
                    julia_pane,
                    kind,
                    shown: None,
                });
            }
        }
        let Some(MassDrag { index: i, kind, .. }) = self.pointer.mass_drag.filter(on_this_pane)
        else {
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
                let at = self.marker_plane(rect, ppp, julia_pane, p);
                match kind {
                    // A velocity changes no picture at time 0 (the drag made the time 0): set live.
                    DragKind::Velocity => {
                        if let Some(m) = self.masses.as_ref().and_then(|m| m.list().get(i).copied())
                        {
                            let v = ((at.0 - m.x) / ARROW_TIME, (at.1 - m.y) / ARROW_TIME);
                            self.set_mass_velocity(i, v);
                        }
                    }
                    DragKind::Move if deep => {
                        self.pointer.mass_drag = Some(MassDrag {
                            index: i,
                            julia_pane,
                            kind,
                            shown: Some(at),
                        });
                    }
                    DragKind::Move => self.move_mass(i, at),
                }
            }
        }
        if response.drag_stopped() || !ctx.input(|inp| inp.pointer.primary_down()) {
            if let Some(MassDrag {
                index,
                kind: DragKind::Move,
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

    /// Put mass `i` at `(x, y)`, keeping the rest (at a time past 0, from the masses' places then:
    /// [`Self::rebase_masses`]).
    fn move_mass(&mut self, i: usize, (x, y): (f64, f64)) {
        self.rebase_masses();
        let Some(m) = self.masses.as_ref() else {
            return;
        };
        let mut list = m.list().to_vec();
        let Some(mass) = list.get_mut(i) else { return };
        mass.x = x;
        mass.y = y;
        self.masses = Some(Masses::new(list, m.falloff, m.momentum()).with_motion(*m.motion()));
    }

    /// Mass `i`'s start velocity put at `v` (at a time past 0, from the masses' places then).
    fn set_mass_velocity(&mut self, i: usize, (vx, vy): (f64, f64)) {
        self.rebase_masses();
        if let Some(m) = self.masses.take() {
            let mut motion = *m.motion();
            if i < m.list().len() && vx.is_finite() && vy.is_finite() {
                motion.bodies[i].vx = vx;
                motion.bodies[i].vy = vy;
            }
            self.masses = Some(m.with_motion(motion));
        }
    }

    /// The distortion grid on a pane (design/masses.md §18 item 8): lines at multiples of a power of two
    /// in the plane, about [`GRID_CELL_PX`] apart on screen (so the grid moves with the picture), each
    /// point drawn where [`crate::mass_motion::grid_point`] puts it under the masses where they are now.
    fn draw_mass_grid(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        ppp: f64,
        julia_pane: bool,
    ) {
        let Some(m) = self.masses_moved() else {
            return;
        };
        let strength = self.mass_play.grid_strength;
        // The view's plane bounds, from its four corners (it may be turned).
        let corners = [
            rect.left_top(),
            rect.right_top(),
            rect.left_bottom(),
            rect.right_bottom(),
        ]
        .map(|c| self.marker_plane(rect, ppp, julia_pane, c));
        let (x0, x1) = corners
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), c| (a.min(c.0), b.max(c.0)));
        let (y0, y1) = corners
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), c| (a.min(c.1), b.max(c.1)));
        // Plane units a point: across the top edge.
        let (a, b) = (corners[0], corners[1]);
        let upp = (b.0 - a.0).hypot(b.1 - a.1) / f64::from(rect.width()).max(1.0);
        if !(upp.is_finite() && upp > 0.0) {
            return;
        }
        // A power of two at most GRID_CELL_PX points, from its bits.
        let cell = f64::from_bits((GRID_CELL_PX * upp).to_bits() & 0xFFF0_0000_0000_0000);
        let step = upp * GRID_STEP_PX;
        let stroke = egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(90));
        let (kx0, kx1) = ((x0 / cell).floor() - 1.0, (x1 / cell).ceil() + 1.0);
        let (ky0, ky1) = ((y0 / cell).floor() - 1.0, (y1 / cell).ceil() + 1.0);
        if !(kx1 - kx0 <= 400.0 && ky1 - ky0 <= 400.0) {
            return;
        }
        let line = |a: (f64, f64), b: (f64, f64)| {
            let span = (b.0 - a.0).abs().max((b.1 - a.1).abs());
            let n = (span / step).ceil().clamp(1.0, 2000.0) as usize;
            let pts: Vec<egui::Pos2> = (0..=n)
                .map(|i| {
                    let f = i as f64 / n as f64;
                    let q = (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
                    let d = crate::mass_motion::grid_point(&m, q, strength);
                    self.marker_screen(rect, ppp, julia_pane, d)
                })
                .collect();
            painter.add(egui::Shape::line(pts, stroke));
        };
        let (ya, yb) = (ky0 * cell, ky1 * cell);
        let (xa, xb) = (kx0 * cell, kx1 * cell);
        let mut k = kx0;
        while k <= kx1 {
            line((k * cell, ya), (k * cell, yb));
            k += 1.0;
        }
        let mut k = ky0;
        while k <= ky1 {
            line((xa, k * cell), (xb, k * cell));
            k += 1.0;
        }
    }

    /// Draw the masses' markers on `painter` (a pane's `rect`), after the picture: the distortion grid
    /// and the trails behind them (§18), then a ring at each mass with a plus for a pull or a minus for
    /// a push, a turning arc for a swirl, its velocity arrow, and its number; the one under the pointer
    /// or being dragged in the accent color.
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
        if self.mass_play.grid {
            self.draw_mass_grid(painter, rect, ppp, julia_pane);
        }
        if self.mass_play.trails {
            if let Some(trail) = self.mass_trail() {
                let n = self.masses.as_ref().map_or(0, |m| m.list().len());
                let stroke = egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(150));
                for j in 0..n {
                    let pts: Vec<egui::Pos2> = trail
                        .iter()
                        .map(|p| self.marker_screen(rect, ppp, julia_pane, p[j]))
                        .collect();
                    painter.add(egui::Shape::line(pts, stroke));
                }
            }
        }
        let hot = self.pointer.mass_drag.map(|d| d.index).or_else(|| {
            hover
                .and_then(|p| self.mass_marker_at(rect, ppp, p, julia_pane))
                .map(|h| h.0)
        });
        for (i, p, m, tip) in self.mass_marker_points(rect, ppp, julia_pane) {
            if !rect.expand(MARKER_REACH).contains(p) {
                continue;
            }
            let col = if hot == Some(i) {
                BRAND_ACCENT
            } else {
                egui::Color32::WHITE
            };
            let stroke = egui::Stroke::new(1.5_f32, col);
            if let Some(tip) = tip.filter(|&q| q.distance(p) > MARKER_R + 2.0) {
                // The arrow from the ring's edge to the tip, with a head and a handle to drag.
                let dir = (tip - p).normalized();
                painter.line_segment([p + dir * MARKER_R, tip], stroke);
                let side = egui::vec2(-dir.y, dir.x) * 4.0;
                painter.line_segment([tip, tip - dir * 7.0 + side], stroke);
                painter.line_segment([tip, tip - dir * 7.0 - side], stroke);
                painter.circle_stroke(tip, TIP_R, egui::Stroke::new(1.0_f32, col));
            }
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
