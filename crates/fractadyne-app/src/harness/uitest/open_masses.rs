//! The `--uitest` screens of one family: the masses and the mirrors and lenses (`uitest_open_screen`'s arms,
//! lifted out in hygiene stage 7f, HRN-02).

use super::*;

impl crate::FractadyneApp {
    pub(super) fn open_masses(&mut self, _ctx: &egui::Context, s: Screen) {
        match s {
            // One mass where the drag starts, on a plain view of the set: the home view, or 1e9x at
            // the turned steps' point, unturned but for its own step; the base without the drag.
            Screen::MassMarkerBase
            | Screen::MassMarkerDrag
            | Screen::MassMarkerDragTurned
            | Screen::MassMarkerDragDeep => {
                use crate::UiPointer::{ViewMove, ViewPress, ViewRelease};
                use fractadyne_core::masses::{Falloff, Mass, Masses};
                let deep = matches!(s, Screen::MassMarkerDragDeep);
                self.uitest_plain_home();
                let (cx, cy, mag) = if deep {
                    (
                        -0.743_643_887_037_158_7,
                        0.131_825_904_205_311_9,
                        MASS_DRAG_DEEP_MAG,
                    )
                } else {
                    (-0.5, 0.0, 1.0)
                };
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(cx, 64),
                    fractadyne_core::BigFloat::from_f64(cy, 64),
                    mag,
                );
                self.viewport.rotation = if matches!(s, Screen::MassMarkerDragTurned) {
                    MASS_TURN
                } else {
                    0.0
                };
                let ((x0, y0), (x1, y1)) = MASS_DRAG;
                let (mx, my) = self.viewport.complex_at_pixel_f64(
                    f64::from(x0) * self.viewport.width_px,
                    f64::from(y0) * self.viewport.height_px,
                );
                self.masses = Some(Masses::new(
                    vec![Mass {
                        x: mx,
                        y: my,
                        ..Mass::NEW
                    }],
                    Falloff::Plane,
                    0.0,
                ));
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
                if !matches!(s, Screen::MassMarkerBase) {
                    let mut q = std::collections::VecDeque::new();
                    q.push_back(ViewMove(x0, y0));
                    q.push_back(ViewPress(x0, y0));
                    for k in 1..=15 {
                        let f = k as f32 / 15.0;
                        q.push_back(ViewMove(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f));
                    }
                    q.push_back(ViewRelease(x1, y1));
                    self.harness.uitest_pointer = q;
                }
            }
            // The mirrors and lenses (design/optics.md step 6): one of each kind and a mass for the
            // panel, or one element where the drag starts, on the home view (1e9x for the deep step).
            Screen::ElementPanel
            | Screen::ElementDrag
            | Screen::ElementDragEnd
            | Screen::ElementDragShape
            | Screen::ElementDragDeep => {
                use crate::ui::optics_panel::new_element;
                use crate::UiPointer::{ViewMove, ViewPress, ViewRelease};
                use fractadyne_core::masses::{Falloff, Mass, Masses};
                use fractadyne_core::optics::{Element, Kind, Optics, Side};
                let deep = matches!(s, Screen::ElementDragDeep);
                self.uitest_plain_home();
                let (cx, cy, mag) = if deep {
                    (
                        -0.743_643_887_037_158_7,
                        0.131_825_904_205_311_9,
                        MASS_DRAG_DEEP_MAG,
                    )
                } else {
                    (-0.5, 0.0, 1.0)
                };
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(cx, 64),
                    fractadyne_core::BigFloat::from_f64(cy, 64),
                    mag,
                );
                self.viewport.rotation = 0.0;
                let ((x0, y0), (x1, y1)) = MASS_DRAG;
                let list = element_drag_setup(s, &self.viewport);
                let list = if matches!(s, Screen::ElementPanel) {
                    let mut l = Vec::new();
                    for (k, side) in [
                        (Kind::Line, Side::Front),
                        (Kind::Arc, Side::Both),
                        (Kind::Parabola, Side::Back),
                        (Kind::Lens, Side::Both),
                    ] {
                        let e = new_element(k, &l);
                        l.push(Element { side, ..e });
                    }
                    l
                } else {
                    list
                };
                let masses = if matches!(s, Screen::ElementPanel) {
                    Masses::new(
                        [Mass {
                            x: 0.35,
                            y: 0.0,
                            ..Mass::NEW
                        }],
                        Falloff::Plane,
                        0.0,
                    )
                } else {
                    Masses::default()
                };
                self.masses = Some(masses.with_optics(Optics::new(list, 0.25)));
                // The panel's section open at the elements' rows, for the eye: the parabolic mirror's
                // open, the rest folded to their header rows (stage B8).
                self.dialogs.uitest_masses_scroll = matches!(s, Screen::ElementPanel);
                if matches!(s, Screen::ElementPanel) {
                    self.masses_selected = Some(crate::ui::mass_pick::Pick::Element(2));
                }
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
                if !matches!(s, Screen::ElementPanel) {
                    let mut q = std::collections::VecDeque::new();
                    q.push_back(ViewMove(x0, y0));
                    q.push_back(ViewPress(x0, y0));
                    for k in 1..=15 {
                        let f = k as f32 / 15.0;
                        q.push_back(ViewMove(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f));
                    }
                    q.push_back(ViewRelease(x1, y1));
                    self.harness.uitest_pointer = q;
                }
            }
            Screen::ShaderWait => self.uitest_shader_wait_view(),
            Screen::ShaderWaitDone => self.uitest_shader_wait_lens(),
            // One mass or mirror open at a time (stage B8).
            Screen::MassesFolded | Screen::MassesPickMarker | Screen::MassesPickHeader | Screen::MassesFoldHeader
            | Screen::MassesDeleteMirror | Screen::MassesDeleteUnseen | Screen::MassesDeleteMass => {
                self.uitest_masses_pick_setup(s);
            }
            // The distortion grid round a pull, a push and a swirl standing, on the home view.
            Screen::MassGrid => {
                use fractadyne_core::masses::{Falloff, Mass, Masses};
                self.uitest_plain_home();
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(-0.5, 64),
                    fractadyne_core::BigFloat::from_f64(0.0, 64),
                    1.0,
                );
                self.viewport.rotation = 0.0;
                let mass = |x: f64, y: f64, pull: f64, swirl: f64| Mass {
                    x,
                    y,
                    pull,
                    swirl,
                    soft: 0.05,
                };
                self.masses = Some(Masses::new(
                    [
                        mass(-0.1, 0.55, 0.05, 0.0),
                        mass(-1.1, -0.3, -0.04, 0.0),
                        mass(0.2, -0.5, 0.0, 0.05),
                    ],
                    Falloff::Plane,
                    0.0,
                ));
                self.mass_play.grid = true;
                self.mass_play.grid_strength = 3.0;
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
            }
            // A tour held on the figure eight, its markers on: with its grid, or on the turned dual view.
            Screen::MassTourMarkers | Screen::MassTourDual => {
                self.set_show_mode(crate::ShowMode::Set);
                self.render_cfg.aa = 1;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.normalize_live = false;
                self.effects.light = false;
                self.masses = None;
                let rest = if matches!(s, Screen::MassTourDual) {
                    format!(
                        "rotate = {MASS_TURN:?}\ndual = true\njulia_re = -0.4\njulia_im = 0.55\n"
                    )
                } else {
                    "mass_grid = 3\n".to_string()
                };
                let text = format!(
                    "format_version = 9\nname = \"Marked masses\"\n\
                     [[keyframe]]\nt = 0\nre = \"-0.5\"\nim = \"0\"\nzoom = 1\nmax_iter = 2000\n\
                     masses_preset = \"eight\"\nmasses_time = {MASS_MOTION_T:?}\nmass_markers = true\n{rest}hold = 600\n"
                );
                match crate::scripting::parse_tour_text(&text) {
                    Ok(pb) => self.begin_playback(pb),
                    Err(e) => self.pending_toast = Some(format!("mass-tour-markers: {e}")),
                }
            }
            // A tour held on a Siegel disk's orbits under a pull, as dots.
            Screen::MassTourOrbits => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.render_cfg.aa = 1;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.normalize_live = false;
                self.effects.light = false;
                self.dialogs.minimap = false;
                self.masses = None;
                let ((cr, ci), (a, b), (c, d)) = (MASS_ORBITS_C, MASS_ORBITS_FROM, MASS_ORBITS_TO);
                let ((n, steps), [x, y, pull]) = (MASS_ORBITS, MASS_ORBITS_MASS);
                let text = format!(
                    "format_version = 10\nname = \"Bent orbits\"\n\
                     [[keyframe]]\nt = 0\nre = \"-0.36\"\nim = \"-0.33\"\nzoom = 2.9\nmax_iter = 2000\n\
                     julia = true\njulia_re = {cr:?}\njulia_im = {ci:?}\nmasses = [[{x:?}, {y:?}, {pull:?}]]\n\
                     orbits = true\norbit_re = {a:?}\norbit_im = {b:?}\norbit_to = [{c:?}, {d:?}]\n\
                     orbit_count = {n}\norbit_steps = {steps}\norbit_style = \"dots\"\nhold = 600\n"
                );
                match crate::scripting::parse_tour_text(&text) {
                    Ok(pb) => self.begin_playback(pb),
                    Err(e) => self.pending_toast = Some(format!("mass-tour-orbits: {e}")),
                }
            }
            // The window's own orbit overlay, the pointer on a point whose orbit a mass bends.
            Screen::MassOrbitCursor | Screen::ElementOrbitCursor => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.julia_mode = false;
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 2_000;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.normalize_live = false;
                self.effects.light = false;
                self.dialogs.minimap = false;
                self.click_zoom = false;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(-0.1, 64),
                    fractadyne_core::BigFloat::from_f64(0.25, 64),
                    1.6,
                );
                self.viewport.rotation = 0.0;
                self.masses = Some(if matches!(s, Screen::ElementOrbitCursor) {
                    element_cursor_masses()
                } else {
                    puller(MASS_CURSOR_MASS)
                });
                (self.anim.show_orbits, self.anim.orbit_normalize, self.anim.orbit_anim) = (true, false, false);
                let (x, y) = self.viewport.pixel_of_f64(MASS_CURSOR_AT);
                let at = ((x / self.viewport.width_px) as f32, (y / self.viewport.height_px) as f32);
                self.harness.uitest_pointer = [crate::UiPointer::ViewMove(at.0, at.1)].into_iter().collect();
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
            }
            // The masses in orbit (design/masses.md §18): the figure eight on the home view, at a time,
            // trails on; playing from it; or at time 5 with mass 1's marker dragged.
            Screen::MassMotionEight
            | Screen::MassMotionPlay
            | Screen::MassMotionDrag
            | Screen::MassTrailComet => {
                use crate::UiPointer::{ViewMove, ViewPress, ViewRelease};
                use fractadyne_core::masses::motion::{Motion, Preset};
                self.uitest_plain_home();
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(-0.5, 64),
                    fractadyne_core::BigFloat::from_f64(0.0, 64),
                    1.0,
                );
                self.viewport.rotation = 0.0;
                let t = if matches!(s, Screen::MassMotionDrag) {
                    MASS_MOTION_DRAG_T
                } else {
                    MASS_MOTION_T
                };
                let eight = Preset::Eight.setup();
                let motion = Motion {
                    t,
                    ..*eight.motion()
                };
                self.masses = Some(eight.with_motion(motion));
                self.mass_play.speed = crate::mass_motion::SPEED_DEFAULT;
                self.mass_play.trails = true;
                // The comet in Ice, fading; the other steps the window's plain line.
                self.mass_play.trail_look = if matches!(s, Screen::MassTrailComet) {
                    crate::mass_motion::TrailLook {
                        colors: crate::mass_motion::TrailColors::Preset(
                            fractadyne_color::preset_by_spec("ice").unwrap_or(0),
                        ),
                        fade: MASS_TRAIL_FADE,
                        width: MASS_TRAIL_WIDTH,
                        comet: true,
                    }
                } else {
                    crate::mass_motion::TrailLook::default()
                };
                // The comet's check reads the picture on both sides of each trail, so the step sets the
                // coloring it was measured on: the session's default map, in Ember. In a full walk the
                // julia-linked steps leave a cycle of 1.0 (a whole palette in 16 iterations), and the
                // trails then cross bands too busy to read: 8 points of the 30 the check needs, 0 straight
                // after those steps, 33 with the step alone (2026-12-16).
                if matches!(s, Screen::MassTrailComet) {
                    let d = fractadyne_state::ColoringSpec::default();
                    self.coloring.use_custom_palette = false;
                    self.coloring.use_duotone = false;
                    self.coloring.use_binary = false;
                    self.coloring.palette_idx =
                        fractadyne_color::preset_by_id("ember").unwrap_or(0);
                    self.coloring.cycle = d.cycle;
                    self.coloring.iter_div = d.iter_div;
                    self.coloring.offset = d.offset;
                    self.coloring.normalize_fit = d.normalize_fit;
                    self.coloring.palette_aa = d.palette_aa;
                    self.anim.palette_anim = crate::PaletteAnim::Off;
                }
                self.play_masses(matches!(s, Screen::MassMotionPlay));
                // The panel's Masses section open at its Motion rows, for the eye.
                self.dialogs.uitest_masses_scroll = matches!(s, Screen::MassMotionEight);
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
                if matches!(s, Screen::MassMotionDrag) {
                    let ((x0, y0), (x1, y1)) = mass_motion_drag(&self.viewport);
                    let mut q = std::collections::VecDeque::new();
                    q.push_back(ViewMove(x0, y0));
                    q.push_back(ViewPress(x0, y0));
                    for k in 1..=15 {
                        let f = k as f32 / 15.0;
                        q.push_back(ViewMove(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f));
                    }
                    q.push_back(ViewRelease(x1, y1));
                    self.harness.uitest_pointer = q;
                }
            }
            _ => unreachable!("{s:?} is not one of the masses screens"),
        }
    }
}
