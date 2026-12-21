//! The `--uitest` screens of one family: the orbit traps, the stripe tail and the distance and trap recoloring (`uitest_open_screen`'s arms,
//! lifted out in hygiene stage 7f, HRN-02).

use super::*;

impl crate::FractadyneApp {
    pub(super) fn open_traps(&mut self, _ctx: &egui::Context, s: Screen) {
        match s {
            Screen::TrapTailFit => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.dialogs.right_panel_open = true;
                self.viewport.rotation = 0.0;
                self.render_cfg.aa = 1;
                let v = crate::harness::corpus_view::corpus_view(crate::harness::corpus_view::DIVE_1E77);
                (self.render_cfg.auto_iter, self.render_cfg.max_iter) = (false, v.iters);
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.trap_type = crate::TrapType::Point;
                self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                (self.coloring.trap_tail, self.coloring.trap_tail_len) = (true, 256);
                self.viewport.set_center_log2mag(v.re, v.im, v.log2mag);
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
                self.ask_trap_fit();
            }
            Screen::StripeTailOff => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                // ⚠Anti-aliasing OFF: progressive supersampling puts a jitter in the GPU key, and
                // the restart a coloring change causes would re-iterate for that reason alone,
                // hiding the defect. An explicit count, so the steps cannot differ by an
                // auto-scaled budget.
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 1_000;
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = false;
                self.coloring.color_method = crate::ColorMethod::Stripe;
                self.coloring.stripe_tail = false;
                // The shortest tail, so tail on and off look clearly different.
                self.coloring.stripe_tail_len = 4;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(STRIPE_TAIL_AT.0, 64),
                    fractadyne_core::BigFloat::from_f64(STRIPE_TAIL_AT.1, 64),
                    2.0e3,
                );
                self.pointer.settle_t = [-1.0e9, -1.0e9]; // settled, not interacting
            }
            // EXACTLY what the "Tail only" checkbox does (`ui/panels.rs`): flip the setting.
            Screen::StripeTailToggle => self.coloring.stripe_tail = true,
            Screen::StripeTailAway => self.viewport.pan_complex(STRIPE_TAIL_PAN, 0.0),
            Screen::StripeTailOn => self.viewport.pan_complex(-STRIPE_TAIL_PAN, 0.0),
            // The stripe tail's setup and view, with Smooth (anti-aliasing off for the same reason).
            Screen::DistanceRecolorSmooth => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 1_000;
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = false;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(STRIPE_TAIL_AT.0, 64),
                    fractadyne_core::BigFloat::from_f64(STRIPE_TAIL_AT.1, 64),
                    2.0e3,
                );
                self.pointer.settle_t = [-1.0e9, -1.0e9]; // settled, not interacting
            }
            // EXACTLY what the method box does (`ui/panels.rs`): set the method.
            Screen::DistanceRecolorSwitch => self.coloring.color_method = crate::ColorMethod::Distance,
            Screen::DistanceRecolorAway => self.viewport.pan_complex(STRIPE_TAIL_PAN, 0.0),
            Screen::DistanceRecolorOn => self.viewport.pan_complex(-STRIPE_TAIL_PAN, 0.0),
            Screen::FringeRecolors => self.coloring.color_method = crate::ColorMethod::Fringe,
            // The stripe tail's setup at the floatexp view (the count the matrix gives it), with the
            // point trap.
            Screen::TrapRecolorStripe => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 25_000;
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = false;
                self.coloring.color_method = crate::ColorMethod::Stripe;
                self.coloring.stripe_tail = false;
                self.coloring.trap_type = crate::TrapType::Point;
                let (cx, cy) = crate::arg_center("uitest", TRAP_RECOLOR_AT.0, TRAP_RECOLOR_AT.1, TRAP_RECOLOR_LOG2MAG);
                self.viewport.set_center_log2mag(cx, cy, TRAP_RECOLOR_LOG2MAG);
                self.pointer.settle_t = [-1.0e9, -1.0e9]; // settled, not interacting
            }
            // EXACTLY what the trap-shape box does (`ui/panels.rs`): set the shape.
            Screen::TrapRecolorShape => self.coloring.trap_type = crate::TrapType::Cross,
            Screen::TrapRecolorSwitch => self.coloring.color_method = crate::ColorMethod::OrbitTrap,
            Screen::TrapRecolorAway => self.viewport.pan_complex(TRAP_RECOLOR_PAN, 0.0),
            Screen::TrapRecolorOn => self.viewport.pan_complex(-TRAP_RECOLOR_PAN, 0.0),
            Screen::TrapRecolorPoint => self.coloring.trap_type = crate::TrapType::Point,
            // C6c: the equalize step's view under the orbit trap, its values fitted by "Always fit
            // range", point sampled, linear; then Equalize colors at 75%.
            Screen::TrapFit | Screen::EqualizeTrap => {
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = true;
                self.coloring.palette_aa = false;
                self.coloring.transfer = fractadyne_core::coloring::Transfer::Linear;
                self.coloring.equalize = if matches!(s, Screen::EqualizeTrap) { 0.75 } else { 0.0 };
                self.dialogs.right_panel_open = true;
            }
            // F4: the same view under a placed trap, Equalize off; the cross moved and turned, then
            // the circle moved and sized.
            Screen::TrapPlaceCross | Screen::TrapPlaceCircle => {
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.equalize = 0.0;
                let d = crate::TrapPlace::DEFAULT;
                (self.coloring.trap_type, self.coloring.trap_place) = if matches!(s, Screen::TrapPlaceCross) {
                    (crate::TrapType::Cross, crate::TrapPlace { center: [-0.2, 0.15], rotation: 35.0, ..d })
                } else {
                    (crate::TrapType::Circle, crate::TrapPlace { center: [0.1, 0.4], size: 0.3, ..d })
                };
                self.dialogs.right_panel_open = true;
            }
            // F4 part 2: view U, the point trap coloring the inside, Place on the cycle pressed once.
            Screen::TrapOnCycle => {
                let at = |v: f64| fractadyne_core::BigFloat::from_f64(v, 64);
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.viewport.set_center_mag(at(-0.9173735445860097), at(0.22966943698602013), 45.7);
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 3_000;
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.trap_type = crate::TrapType::Point;
                self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                let placed = self.place_trap_on_cycle();
                let msg = self.trap_cycle_message(placed);
                self.queue_toast(msg);
                self.dialogs.right_panel_open = true;
            }
            // F4 part 3: the overview under the point trap, then the star.
            Screen::TrapShapePoint | Screen::TrapShapeStar => {
                if matches!(s, Screen::TrapShapePoint) {
                    let at = |v: f64| fractadyne_core::BigFloat::from_f64(v, 64);
                    self.viewport.set_center_mag(at(-0.6), at(0.0), 1.0);
                    self.render_cfg.auto_iter = false;
                    self.render_cfg.max_iter = 1_000;
                }
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                self.coloring.trap_type = if matches!(s, Screen::TrapShapeStar) { crate::TrapType::Star } else { crate::TrapType::Point };
                self.dialogs.right_panel_open = true;
            }
            // The star's view, the sine wave at phase 0 and then a quarter wave on; the animation off
            // (a clock: the step must settle).
            Screen::TrapSinePhase0 | Screen::TrapSinePhase => {
                // The tail `trap-tail` turned on, off again.
                self.coloring.trap_tail = false;
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                self.coloring.trap_type = crate::TrapType::Sine;
                let phase = if matches!(s, Screen::TrapSinePhase) { 90.0 } else { 0.0 };
                self.coloring.trap_place = crate::TrapPlace { phase, ..crate::TrapPlace::DEFAULT };
                self.coloring.trap_phase_anim = false;
                self.dialogs.right_panel_open = true;
            }
            // The sine wave turning: Animate the phase at the default Speed, as the user's session that
            // looked blocky had it (2026-11-25): automatic iterations from 400 and supersampling 4x.
            // An automatic count holds no finished picture while its budget settles, and stepped
            // every frame the phase showed a shrunk one each time (1042x632 of 1575x956).
            Screen::TrapPhaseAnimating => {
                self.render_cfg.auto_iter = true;
                self.render_cfg.max_iter = 400;
                self.harness.uitest_held_aa.get_or_insert(self.render_cfg.aa);
                self.render_cfg.aa = 4;
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                self.coloring.trap_type = crate::TrapType::Sine;
                self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                self.coloring.trap_phase_anim = true;
                self.anim.trap_phase_speed = 0.15;
                self.dialogs.right_panel_open = true;
            }
            // The sine wave's view with four harmonics overlaid; the phase at 0, its animation off.
            Screen::TrapSineHarmonics => {
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                self.coloring.trap_type = crate::TrapType::Sine;
                self.coloring.trap_place = crate::TrapPlace { sine_harmonics: 4, ..crate::TrapPlace::DEFAULT };
                self.coloring.trap_phase_anim = false;
                self.dialogs.right_panel_open = true;
            }
            // The standing-wave shapes' view (coloring plan §12): the point, then each shape at its
            // defaults, the drum also as a square plate and with a second mode at an even blend (45°).
            Screen::TrapWavePoint | Screen::TrapWaveShape(..) => {
                use fractadyne_core::coloring::{DrumShape, TrapWaves, DRUM_MODE2_DEFAULT};
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                let (shape, waves, phase) = match s {
                    Screen::TrapWaveShape(t, WaveShapeKind::Square) => {
                        (t, TrapWaves { drum: DrumShape::Square, ..TrapWaves::DEFAULT }, 0.0)
                    }
                    Screen::TrapWaveShape(t, WaveShapeKind::TwoModes) => {
                        (t, TrapWaves { mode2: Some(DRUM_MODE2_DEFAULT), ..TrapWaves::DEFAULT }, 45.0)
                    }
                    Screen::TrapWaveShape(t, WaveShapeKind::Plain) => (t, TrapWaves::DEFAULT, 0.0),
                    _ => (crate::TrapType::Point, TrapWaves::DEFAULT, 0.0),
                };
                self.coloring.trap_type = shape;
                self.coloring.trap_place = crate::TrapPlace { phase, waves, ..crate::TrapPlace::DEFAULT };
                self.coloring.trap_phase_anim = false;
                self.dialogs.right_panel_open = true;
            }
            // The same view under the square wave, of one harmonic and then of twelve; the phase's
            // animation off (a clock).
            Screen::TrapSquareWave1 | Screen::TrapSquareWave => {
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                self.coloring.trap_type = crate::TrapType::SquareWave;
                let harmonics = if matches!(s, Screen::TrapSquareWave) { 12 } else { 1 };
                self.coloring.trap_place = crate::TrapPlace { harmonics, ..crate::TrapPlace::DEFAULT };
                self.coloring.trap_phase_anim = false;
                self.dialogs.right_panel_open = true;
            }
            // F4 part 4: the star's view, the outline of a heart-like drawing (two arcs as polylines
            // and a point), as an SVG file's would be set.
            Screen::TrapShapeOutline => {
                let arc = |cx: f64, a0: f64| -> Vec<[f64; 2]> {
                    (0..=12).map(|k| a0 + std::f64::consts::PI * k as f64 / 12.0).map(|a| [cx + 0.5 * a.cos(), 0.5 * a.sin()]).collect()
                };
                let paths = [arc(0.5, 0.0), arc(-0.5, 0.0), vec![[-1.0, 0.0], [0.0, -1.2], [1.0, 0.0]]];
                let o = fractadyne_core::outline::Outline::from_paths(&paths).expect("the walk's outline");
                self.coloring.set_outline(Some(o), "heart.svg".into());
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                self.coloring.trap_type = crate::TrapType::Outline;
                self.coloring.trap_phase_anim = false;
                self.dialogs.right_panel_open = true;
            }
            // The drawing's view and trap, with text's outline as the Text… window's Use sets it.
            Screen::TrapShapeText => {
                self.trap_text_dialog.text = "Fd".into();
                self.trap_text_dialog.font = crate::trap_text::FontChoice::default();
                let (o, name) =
                    crate::trap_text::text_outline_in("Fd", &self.trap_text_dialog.font)
                        .expect("the walk's text");
                self.coloring.set_outline(Some(o), name);
                self.coloring.trap_type = crate::TrapType::Outline;
                self.trap_text_dialog.open = true;
                self.dialogs.right_panel_open = true;
            }
            // F4 part 5: the point at the same view with the trap's tail on, the shortest, to show at
            // this depth: most orbits here escape within a few dozen iterations, and at 8 the frame
            // moved 2.9 levels, the inside most (RTX 3080, 2026-11-26).
            Screen::TrapTail => {
                self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                self.coloring.interior = None;
                self.coloring.interior_trap = None;
                self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                self.coloring.trap_type = crate::TrapType::Point;
                self.coloring.trap_tail = true;
                self.coloring.trap_tail_len = 4;
                self.coloring.trap_phase_anim = false;
                self.dialogs.right_panel_open = true;
            }
            _ => unreachable!("{s:?} is not one of the traps screens"),
        }
    }
}
