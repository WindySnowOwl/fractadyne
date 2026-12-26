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
use super::mass_pick::{self, Pick};
use super::panels::slider_double_clicked;
use crate::i18n::id;
use crate::mass_markers::{
    force_arrows, grid_lines, marker_lines, marker_reach, tour_alpha, tour_grid_alpha,
    tour_grid_lines, tour_scale, ARROW_EDGE, DISC_ALPHA, GRID_ALPHA, GRID_CELL, GRID_STEP,
    MARKER_LINE, MARKER_R, TOUR_GRID_ALPHA, TOUR_GRID_LINE,
};
use crate::mass_motion::{
    TrailColors, TrailLook, GRID_STRENGTH_DEFAULT, GRID_STRENGTH_MAX, GRID_STRENGTH_MIN,
    SPEED_DEFAULT, SPEED_MAX, SPEED_MIN, TRAIL_WIDTH_DEFAULT, TRAIL_WIDTH_MAX, TRAIL_WIDTH_MIN,
};
use crate::theme::BRAND_ACCENT;
use crate::FractadyneApp;
use fractadyne_core::masses::motion::{Body, Motion, Preset, T_MAX};
use fractadyne_core::masses::{
    Falloff, Mass, Masses, MASSES_MAX, MOMENTUM_MAX, PULL_MAX, SOFT_MAX, SOFT_MIN, SWIRL_MAX,
};

/// How near a press must land to a marker, in points, to drag its mass instead of the view.
const MARKER_REACH: f32 = 12.0;
/// The deepest view the markers show in (log2 of the magnification, about 1e13x): deeper a drag cannot
/// move a mass by a pixel (design §3 rule 6), and positions are typed in the panel.
pub(crate) const MARKER_LOG2_MAG_MAX: f64 = 43.0;
/// A velocity arrow reaches where the mass would be this much time later at that velocity.
const ARROW_TIME: f64 = 2.0;
/// The velocity arrow's tip handle's radius, in points.
const TIP_R: f32 = 4.0;
/// The time slider's reach for masses that are not a looping preset (a typed time goes to `T_MAX`).
const TIME_SPAN: f64 = 100.0;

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

/// The trails' colors in the panel: white, the picture's palette, or a palette of the list by name.
fn trail_colors_label(c: TrailColors) -> String {
    match c {
        TrailColors::White => tr!(masses_trail_white),
        TrailColors::Picture => tr!(masses_trail_picture),
        TrailColors::Preset(i) => fractadyne_color::PRESETS
            .get(i)
            .map_or_else(|| tr!(masses_trail_white), |p| p.name.to_string()),
    }
}

/// How many pieces a trail's round end at the mass is drawn with.
const TRAIL_CAP_PIECES: usize = 10;

/// A trail as a mesh (design/masses.md §21): its points on the screen (oldest first), `look`'s width
/// times `scale`, its colors and cover along it, smooth-edged over `feather` points as egui draws its
/// own lines, with a round end at the mass. Where it is thinner than the feather it is the feather
/// wide and fainter, so a comet's tail thins away.
fn trail_mesh(
    pts: &[egui::Pos2],
    look: &TrailLook,
    pal: Option<&crate::mass_motion::TrailPalette>,
    scale: f32,
    feather: f32,
) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let n = pts.len();
    if n < 2 || pts.iter().any(|p| !p.is_finite()) {
        return mesh;
    }
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    // The core's half width and its color at `u` along the trail.
    let at = |u: f64| {
        let half = 0.5 * look.width_at(u) as f32 * scale;
        let (core, thin) = if 2.0 * half < feather {
            (0.0, 2.0 * half / feather)
        } else {
            (half - 0.5 * feather, 1.0)
        };
        let (rgb, alpha) = crate::mass_markers::trail_color(look, pal, u);
        let c = egui::Color32::from_rgba_unmultiplied(
            byte(rgb[0]),
            byte(rgb[1]),
            byte(rgb[2]),
            byte(alpha * thin),
        );
        (core, c)
    };
    let clear = egui::Color32::TRANSPARENT;
    let mut normal = egui::vec2(0.0, 1.0);
    let mut tangent = egui::vec2(1.0, 0.0);
    for i in 0..n {
        let along = pts[(i + 1).min(n - 1)] - pts[i.saturating_sub(1)];
        if along.length_sq() > 1.0e-12 {
            tangent = along.normalized();
            normal = tangent.rot90();
        }
        let (core, c) = at(i as f64 / (n - 1) as f64);
        let p = pts[i];
        for (q, col) in [
            (p + normal * (core + feather), clear),
            (p + normal * core, c),
            (p - normal * core, c),
            (p - normal * (core + feather), clear),
        ] {
            mesh.colored_vertex(q, col);
        }
        if i > 0 {
            let (a, b) = (4 * (i as u32 - 1), 4 * i as u32);
            for s in 0..3 {
                mesh.add_triangle(a + s, a + s + 1, b + s + 1);
                mesh.add_triangle(a + s, b + s + 1, b + s);
            }
        }
    }
    // The round end at the mass: a half disc ahead of the last point, its edge feathered.
    let (core, c) = at(1.0);
    let head = pts[n - 1];
    let middle = mesh.vertices.len() as u32;
    mesh.colored_vertex(head, c);
    for k in 0..=TRAIL_CAP_PIECES {
        let a = std::f32::consts::PI * k as f32 / TRAIL_CAP_PIECES as f32;
        let dir = normal * a.cos() + tangent * a.sin();
        mesh.colored_vertex(head + dir * core, c);
        mesh.colored_vertex(head + dir * (core + feather), clear);
        if k > 0 {
            let (p, q) = (middle + 1 + 2 * (k as u32 - 1), middle + 1 + 2 * k as u32);
            mesh.add_triangle(middle, p, q);
            mesh.add_triangle(p, p + 1, q + 1);
            mesh.add_triangle(p, q + 1, q);
        }
    }
    mesh
}

/// One number of a mass: a slider over `range` (never clamping a value outside it; a double-click puts
/// back `default`) and its exact field. The value it leaves, `v` when nothing changed it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn value_row(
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

/// A folded mass's header line: where it starts and how hard it pulls, and its swirl when it has one.
fn mass_summary(m: &Mass) -> String {
    use mass_pick::short;
    if m.swirl == 0.0 {
        tr!(masses_summary, x = short(m.x), y = short(m.y), pull = short(m.pull))
    } else {
        tr!(masses_summary_swirl, x = short(m.x), y = short(m.y), pull = short(m.pull), swirl = short(m.swirl))
    }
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
        // One mass or mirror open at a time (stage B8, `mass_pick`): each shows its header row, the
        // selected one its rows too.
        let elements = self.optics_now().list().len();
        let sel = mass_pick::in_range(self.masses_selected, list.len(), elements);
        let mut pick = sel;
        for (i, m) in list.iter_mut().enumerate() {
            let body = &mut motion.bodies[i];
            let open = sel == Some(Pick::Mass(i));
            let summary = mass_summary(m);
            let head = ui.horizontal_wrapped(|ui| {
                let (clicked, name) = mass_pick::fold_head(ui, open, &tr!(masses_mass, n = i + 1));
                ui.checkbox(&mut body.pinned, tr!(masses_pinned))
                    .on_hover_text(tr!(masses_pinned_hover));
                if ui
                    .small_button(crate::icons::DELETE)
                    .on_hover_text(tr!(masses_remove_hover))
                    .clicked()
                {
                    remove = Some(i);
                }
                if !open {
                    mass_pick::summary_label(ui, summary);
                }
                (clicked, name)
            });
            let (clicked, name) = head.inner;
            if clicked {
                pick = mass_pick::toggled(pick, Pick::Mass(i));
            }
            if let Some(r) = self.perf.layout.mass_heads.get_mut(i) {
                *r = ui.clip_rect().contains_rect(name.rect).then_some(name.rect);
            }
            if !open {
                continue;
            }
            self.reveal_mark(ui, id::masses_mass, &name);
            self.perf.layout.masses_rows = Some(Pick::Mass(i));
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
            pick = mass_pick::after_remove(pick, Pick::Mass(i));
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
            // A new mass opens, to be set.
            pick = Some(Pick::Mass(list.len() - 1));
        }
        self.masses_selected = pick;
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
            // The mirrors and lenses ride on the masses (design/optics.md): kept.
            let optics = self.optics_now();
            let masses = (!list.is_empty())
                .then(|| Masses::new(list, falloff, momentum).with_motion(motion));
            self.masses = crate::masses_text::with_elements(masses, &optics);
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
        // The mirrors and lenses, in the same list (design/optics.md §8).
        self.optics_rows(ui);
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
        if self.mass_play.trails {
            self.trail_rows(ui);
        }
    }

    /// How the trails are drawn (§21), under their checkbox: their colors, the fade toward the tail,
    /// the width and the comet.
    fn trail_rows(&mut self, ui: &mut egui::Ui) {
        let mut look = self.mass_play.trail_look;
        super::labelled(ui, &tr!(masses_trail_colors), |ui| {
            egui::ComboBox::from_id_salt("panel_masses_trail_colors")
                .selected_text(trail_colors_label(look.colors))
                .height(360.0)
                .show_ui(ui, |ui| {
                    for c in [TrailColors::White, TrailColors::Picture] {
                        ui.selectable_value(&mut look.colors, c, trail_colors_label(c));
                    }
                    ui.separator();
                    for (i, p) in fractadyne_color::PRESETS.iter().enumerate() {
                        ui.selectable_value(&mut look.colors, TrailColors::Preset(i), p.name);
                    }
                })
                .response
                .on_hover_text(tr!(masses_trail_colors_hover));
        });
        let fade = value_row(
            ui,
            &tr!(masses_trail_fade),
            &tr!(masses_trail_fade_hover),
            egui::Id::new("mass_trail_fade"),
            look.fade,
            0.0..=1.0,
            0.0,
            false,
        );
        if fade.is_finite() {
            look.fade = fade.clamp(0.0, 1.0);
        }
        let width = value_row(
            ui,
            &tr!(masses_trail_width),
            &tr!(masses_trail_width_hover),
            egui::Id::new("mass_trail_width"),
            look.width,
            TRAIL_WIDTH_MIN..=TRAIL_WIDTH_MAX,
            TRAIL_WIDTH_DEFAULT,
            true,
        );
        if width.is_finite() {
            look.width = width.clamp(TRAIL_WIDTH_MIN, TRAIL_WIDTH_MAX);
        }
        ui.checkbox(&mut look.comet, tr!(masses_trail_comet))
            .on_hover_text(tr!(masses_trail_comet_hover));
        self.mass_play.trail_look = look;
    }

    /// The viewport of the pane the markers are drawn in: the dual view's Julia pane with `julia_pane`,
    /// else the main view.
    pub(crate) fn marker_viewport(&self, julia_pane: bool) -> &fractadyne_core::Viewport {
        if julia_pane {
            &self.julia_viewport
        } else {
            &self.viewport
        }
    }

    /// Whether a pane has markers to show (design §4 point 2): a family that takes masses, some masses,
    /// and the pane shallower than [`MARKER_LOG2_MAG_MAX`]. A mass sits in the plane the orbits move in,
    /// so its marker is at the same numbers in the parameter plane and in a Julia set's.
    fn mass_markers_fit(&self, julia_pane: bool) -> bool {
        self.fractal.takes_masses()
            && self.masses.as_ref().is_some_and(|m| !m.list().is_empty())
            && self.marker_viewport(julia_pane).log2_magnification() < MARKER_LOG2_MAG_MAX
    }

    /// Whether the window's own markers are on a pane, to look at and to drag: not while a tour plays (a
    /// presentation, not an interaction), which draws its own ([`Self::draw_tour_mass_markers`]).
    pub(crate) fn mass_markers_shown(&self, julia_pane: bool) -> bool {
        self.mass_markers_fit(julia_pane) && !self.tour_playing()
    }

    /// The screen point of plane point `at` in `rect` (`ppp` pixels a point) on a pane.
    pub(crate) fn marker_screen(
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
    pub(crate) fn marker_plane(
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

    /// A pane in its own pixels.
    pub(crate) fn pane_px(&self, julia_pane: bool) -> egui::Rect {
        let vp = self.marker_viewport(julia_pane);
        let size = egui::vec2(vp.width_px as f32, vp.height_px as f32);
        egui::Rect::from_min_size(egui::Pos2::ZERO, size)
    }

    /// Whether mass `i`'s marker is inside a pane.
    pub(crate) fn mass_marker_in_view(&self, i: usize, julia_pane: bool) -> bool {
        let pane = self.pane_px(julia_pane);
        self.mass_markers_shown(julia_pane)
            && self
                .mass_marker_points(pane, 1.0, julia_pane)
                .iter()
                .any(|&(k, p, _, _)| k == i && pane.contains(p))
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

    /// The mass, or the mirror or lens, whose marker a click on a pane landed on this frame (a press
    /// with no drag), if one did. Asked by the pane's own click too (click-to-zoom, the dual view's
    /// Julia point), which steps aside for it.
    pub(crate) fn marker_click(
        &self,
        response: &egui::Response,
        rect: egui::Rect,
        ppp: f64,
        julia_pane: bool,
    ) -> Option<Pick> {
        if !response.clicked_by(egui::PointerButton::Primary) {
            return None;
        }
        let p = response.interact_pointer_pos()?;
        let mass = self
            .mass_markers_shown(julia_pane)
            .then(|| self.mass_marker_at(rect, ppp, p, julia_pane))
            .flatten()
            .map(|(i, _)| Pick::Mass(i));
        mass.or_else(|| {
            self.element_markers_shown(julia_pane)
                .then(|| self.element_at(rect, ppp, p, julia_pane))
                .flatten()
                .map(|(i, _)| Pick::Element(i))
        })
    }

    /// A click on a marker selects its mass, or its mirror or lens (stage B8): the Masses section
    /// opens on its rows, its header brought into view and ringed as a palette reveal is. Returns
    /// whether the click was on one.
    pub(crate) fn pick_marker_click(
        &mut self,
        response: &egui::Response,
        rect: egui::Rect,
        ppp: f64,
        ctx: &egui::Context,
        julia_pane: bool,
    ) -> bool {
        let Some(pick) = self.marker_click(response, rect, ppp, julia_pane) else {
            return false;
        };
        self.masses_selected = Some(pick);
        self.dialogs.right_panel_open = true;
        let mark = match pick {
            Pick::Mass(_) => id::masses_mass,
            Pick::Element(_) => id::optics_element,
        };
        self.cmd_palette.reveal = Some(crate::ui::command_palette::Reveal {
            section: crate::ui::command_palette::Section::Masses,
            mark,
            since: ctx.input(|i| i.time),
        });
        true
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
        self.masses = Some(
            Masses::new(list, m.falloff, m.momentum())
                .with_motion(*m.motion())
                .with_optics(m.optics().clone()),
        );
    }

    /// Take mass `i` out, keeping the rest, their motion and the mirrors and lenses.
    pub(crate) fn remove_mass(&mut self, i: usize) {
        let Some(m) = self.masses.as_ref().filter(|m| i < m.list().len()) else {
            return;
        };
        let (mut list, mut motion, optics) = (m.list().to_vec(), *m.motion(), m.optics().clone());
        let (falloff, momentum) = (m.falloff, m.momentum());
        list.remove(i);
        motion.remove(i);
        let masses = (!list.is_empty())
            .then(|| Masses::new(list, falloff, momentum).with_motion(motion));
        self.masses = crate::masses_text::with_elements(masses, &optics);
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

    /// The distortion grid on a pane (design/masses.md §18 item 8), under the masses where they are now:
    /// [`grid_lines`], which moves with the picture. A playing tour's (`tour`, its strength) is drawn
    /// larger, as its rendered frames have it.
    fn draw_mass_grid(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        ppp: f64,
        julia_pane: bool,
        tour: Option<f64>,
    ) {
        let Some(m) = self.masses_moved() else {
            return;
        };
        let vp = self.marker_viewport(julia_pane);
        let (lines, width, white) = match tour {
            Some(strength) => {
                let k = tour_scale(rect.height());
                (
                    tour_grid_lines(vp, &m, strength, f64::from(k) * ppp),
                    TOUR_GRID_LINE * k,
                    f32::from(TOUR_GRID_ALPHA) * tour_grid_alpha(strength),
                )
            }
            None => (
                grid_lines(
                    vp,
                    &m,
                    self.mass_play.grid_strength,
                    GRID_CELL * ppp,
                    GRID_STEP * ppp,
                    false,
                ),
                1.0,
                f32::from(GRID_ALPHA),
            ),
        };
        for line in lines {
            let pts: Vec<egui::Pos2> = line
                .points
                .iter()
                .map(|&(x, y)| {
                    egui::pos2(rect.min.x + (x / ppp) as f32, rect.min.y + (y / ppp) as f32)
                })
                .collect();
            painter.add(egui::Shape::line(
                pts,
                egui::Stroke::new(
                    width,
                    egui::Color32::from_white_alpha((white * line.alpha) as u8),
                ),
            ));
        }
    }

    /// One mass's marker at `p`, `scale` times the window's size, `alpha` of it showing: the arrows of
    /// its force on a dark edge, then the ring on its dark disc with the sign and the swirl's arc.
    /// `selected` puts a white edge round the color, which alone is lost on a picture of its own color.
    fn paint_marker(
        painter: &egui::Painter,
        p: egui::Pos2,
        m: &Mass,
        scale: f32,
        col: egui::Color32,
        alpha: f32,
        selected: bool,
    ) {
        let dark = egui::Color32::from_black_alpha(DISC_ALPHA).gamma_multiply(alpha);
        let stroke = egui::Stroke::new(MARKER_LINE * scale, col.gamma_multiply(alpha));
        let edge = egui::Stroke::new((MARKER_LINE + 2.0 * ARROW_EDGE) * scale, dark);
        let draw = |lines: &[Vec<egui::Vec2>], stroke: egui::Stroke| {
            for line in lines {
                painter.add(egui::Shape::line(
                    line.iter().map(|&d| p + d).collect(),
                    stroke,
                ));
            }
        };
        let arrows = force_arrows(m, scale);
        let white = egui::Stroke::new((MARKER_LINE + 2.0) * scale, egui::Color32::WHITE.gamma_multiply(alpha));
        if selected {
            draw(&arrows, egui::Stroke::new(edge.width + 2.0 * scale, dark));
            draw(&arrows, white);
        } else {
            draw(&arrows, edge);
        }
        draw(&arrows, stroke);
        painter.circle_filled(p, (MARKER_R + 2.0) * scale, dark);
        if selected {
            painter.circle_stroke(p, MARKER_R * scale, white);
        }
        painter.circle_stroke(p, MARKER_R * scale, stroke);
        draw(&marker_lines(m, scale), stroke);
    }

    /// A playing tour's markers (`mass_markers`, design §19 item 4), as its rendered frames have them
    /// ([`crate::mass_markers::stamp_mass_markers`]): the ring, its sign, its swirl and its force's
    /// arrows, sized by the pane, with none of the handles.
    fn draw_tour_mass_markers(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        ppp: f64,
        julia_pane: bool,
    ) {
        let Some(masses) = self.masses_moved() else {
            return;
        };
        let k = tour_scale(rect.height());
        for m in masses.list() {
            let p = self.marker_screen(rect, ppp, julia_pane, (m.x, m.y));
            let (a, b) = (p - rect.min, rect.max - p);
            let alpha = tour_alpha(m, a.min_elem().min(b.min_elem()), k);
            if alpha > 0.0 {
                Self::paint_marker(painter, p, m, k, egui::Color32::WHITE, alpha, false);
            }
        }
    }

    /// Draw the masses' trails on a pane `look`'s way (§21), each `scale` times its width in points: one
    /// mesh per mass, its width, color and cover along it.
    fn draw_mass_trails(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        ppp: f64,
        julia_pane: bool,
        look: &TrailLook,
        scale: f32,
    ) {
        let Some(trail) = self.mass_trail() else {
            return;
        };
        let n = self.masses.as_ref().map_or(0, |m| m.list().len());
        let pal = self.trail_lut(look.colors);
        let feather = 1.0 / ppp.max(0.25) as f32;
        for j in 0..n {
            let pts: Vec<egui::Pos2> = trail
                .iter()
                .map(|p| self.marker_screen(rect, ppp, julia_pane, p[j]))
                .collect();
            painter.add(trail_mesh(&pts, look, pal.as_ref(), scale, feather));
        }
    }

    /// Draw the masses' markers on `painter` (a pane's `rect`), after the picture: the distortion grid
    /// and the trails behind them (§18), then a ring at each mass with a plus for a pull or a minus for
    /// a push, a turning arc for a swirl, the arrows of its force, its velocity arrow, and its number;
    /// the selected one, and the one under the pointer or being dragged, in the accent color.
    pub(crate) fn draw_mass_markers(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        ppp: f64,
        hover: Option<egui::Pos2>,
        julia_pane: bool,
    ) {
        if !self.mass_markers_shown(julia_pane) {
            if self.tour_playing() && self.mass_markers_fit(julia_pane) {
                if self.mass_play.tour_grid > 0.0 {
                    let strength = Some(self.mass_play.tour_grid);
                    self.draw_mass_grid(painter, rect, ppp, julia_pane, strength);
                }
                // A tour's trails at its scale, as its frames draw them (`stamp_mass_trails`).
                if let Some(look) = self.mass_play.tour_trails {
                    let k = tour_scale(rect.height());
                    self.draw_mass_trails(painter, rect, ppp, julia_pane, &look, k);
                }
                if self.mass_play.tour_markers {
                    self.draw_tour_mass_markers(painter, rect, ppp, julia_pane);
                }
            }
            return;
        }
        if self.mass_play.grid {
            self.draw_mass_grid(painter, rect, ppp, julia_pane, None);
        }
        if self.mass_play.trails {
            let look = self.mass_play.trail_look;
            self.draw_mass_trails(painter, rect, ppp, julia_pane, &look, 1.0);
        }
        let hot = self.pointer.mass_drag.map(|d| d.index).or_else(|| {
            hover
                .and_then(|p| self.mass_marker_at(rect, ppp, p, julia_pane))
                .map(|h| h.0)
        });
        for (i, p, m, tip) in self.mass_marker_points(rect, ppp, julia_pane) {
            if !rect.expand(marker_reach(&m)).contains(p) {
                continue;
            }
            let selected = self.masses_selected == Some(Pick::Mass(i));
            let col = if hot == Some(i) || selected {
                BRAND_ACCENT
            } else {
                egui::Color32::WHITE
            };
            let stroke = egui::Stroke::new(MARKER_LINE, col);
            Self::paint_marker(painter, p, &m, 1.0, col, 1.0, selected);
            if let Some(tip) = tip.filter(|&q| q.distance(p) > MARKER_R + 2.0) {
                // The arrow from the ring's edge to the tip, with a head and a handle to drag.
                let dir = (tip - p).normalized();
                painter.line_segment([p + dir * MARKER_R, tip], stroke);
                let side = egui::vec2(-dir.y, dir.x) * 4.0;
                painter.line_segment([tip, tip - dir * 7.0 + side], stroke);
                painter.line_segment([tip, tip - dir * 7.0 - side], stroke);
                painter.circle_stroke(tip, TIP_R, egui::Stroke::new(1.0_f32, col));
            }
            painter.text(
                p + egui::vec2(MARKER_R + 3.0, -(MARKER_R + 3.0)),
                egui::Align2::LEFT_BOTTOM,
                format!("{}", i + 1),
                egui::FontId::proportional(11.0),
                if selected { egui::Color32::WHITE } else { col },
            );
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ui/masses_panel/tests.rs"]
mod tests;
