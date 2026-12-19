//! What moves the picture on its own, seen and paused in one place (design/command-palette.md §4.10,
//! stage B10). Seven things animate by themselves, each started beside the feature it animates: the
//! palette's colors, the relief light's turn, the glow's bands, a trap's phase, the orbit's racing
//! dot, the masses' motion and a Life universe running. The status bar's Animating item is there while
//! one of them is on; a click lists the ones that are, each with its own switch, and Pause all or
//! Resume. P and the command palette do the same.
//!
//! ⭐**Pause all freezes; it turns nothing off.** It holds what is on at that moment where it is (the
//! palette's offset, the light's angle, the bands, the phase, the dot, the masses' time, the
//! generation), and while held a clock neither moves nor asks for frames, so the graphics card
//! rests: the point of it at depth, where a trap's phase recalculates the whole picture at every
//! step. Resume lets them go on from there. Something started after the pause runs, and one switched
//! off while held lets go, so its switch turned on again starts it: a Play button never looks dead.
//! The pause is not saved.

use crate::{FractadyneApp, PaletteAnim};

/// One of the seven things that animate the picture on their own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Animation {
    Palette,
    Light,
    Glow,
    TrapPhase,
    OrbitDot,
    Masses,
    Life,
}

impl Animation {
    /// In the list's order: the coloring's, the effects', the overlay's, then the masses and Life.
    pub(crate) const ALL: [Animation; 7] = [
        Animation::Palette,
        Animation::Light,
        Animation::Glow,
        Animation::TrapPhase,
        Animation::OrbitDot,
        Animation::Masses,
        Animation::Life,
    ];

    /// Its name in the list: the thing that moves.
    pub(crate) fn name(self) -> String {
        match self {
            Animation::Palette => tr!(animating_palette),
            Animation::Light => tr!(animating_light),
            Animation::Glow => tr!(animating_glow),
            Animation::TrapPhase => tr!(animating_trap_phase),
            Animation::OrbitDot => tr!(animating_orbit_dot),
            Animation::Masses => tr!(animating_masses),
            Animation::Life => tr!(animating_life),
        }
    }
}

/// What the status bar's item shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Item {
    /// Nothing is on: the item's slot is kept, empty.
    Hidden,
    /// Something is on and moving.
    Animating,
    /// Everything that is on is held by Pause all.
    Paused,
}

/// What a toggle did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Toggled {
    Paused,
    /// The ones let go, for their clocks to start again from now.
    Resumed(Vec<Animation>),
    /// Nothing was on.
    Nothing,
}

/// Pause all's state: the animations it holds. Not saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Held(Vec<Animation>);

impl Held {
    /// Whether Pause all holds `a`.
    pub(crate) fn holds(&self, a: Animation) -> bool {
        self.0.contains(&a)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Hold every animation in `on` (the ones on now).
    pub(crate) fn pause(&mut self, on: &[Animation]) {
        self.0 = on.to_vec();
    }

    /// Let every held one go; they are returned, for their clocks to start again from now.
    pub(crate) fn resume(&mut self) -> Vec<Animation> {
        std::mem::take(&mut self.0)
    }

    /// Once a frame, with the ones on now: one switched off lets go, so switched on again it runs.
    pub(crate) fn keep_only(&mut self, on: &[Animation]) {
        self.0.retain(|a| on.contains(a));
    }

    /// What P, the item's button and the palette's command do: Resume while something is held, else
    /// Pause all while something is on, else nothing.
    pub(crate) fn toggle(&mut self, on: &[Animation]) -> Toggled {
        if !self.0.is_empty() {
            Toggled::Resumed(self.resume())
        } else if !on.is_empty() {
            self.pause(on);
            Toggled::Paused
        } else {
            Toggled::Nothing
        }
    }

    /// The item for `on`: "Paused" only when every one that is on is held; a held one beside one
    /// started since reads "Animating", since something moves.
    pub(crate) fn item(&self, on: &[Animation]) -> Item {
        if on.is_empty() {
            Item::Hidden
        } else if on.iter().all(|a| self.holds(*a)) {
            Item::Paused
        } else {
            Item::Animating
        }
    }
}

impl FractadyneApp {
    /// Whether `a` is on: its switch on, as its own clock reads it.
    pub(crate) fn animation_on(&self, a: Animation) -> bool {
        match a {
            Animation::Palette => {
                self.anim.palette_anim != PaletteAnim::Off && self.anim.palette_anim_speed > 0.0
            }
            Animation::Light => {
                self.effects.light && self.effects.light_anim && self.anim.light_spin_speed > 0.0
            }
            Animation::Glow => {
                self.effects.de && self.effects.de_anim && self.anim.glow_flow_speed > 0.0
            }
            Animation::TrapPhase => {
                self.coloring.trap_phase_anim
                    && self.anim.trap_phase_speed > 0.0
                    && self.phased_trap_drawn()
            }
            Animation::OrbitDot => self.anim.show_orbits && self.anim.orbit_anim,
            Animation::Masses => self.mass_play.playing && self.masses.is_some(),
            Animation::Life => self.fractal == crate::FractalKind::Life && self.life.playing,
        }
    }

    /// The animations on now, in the list's order.
    pub(crate) fn animations_on(&self) -> Vec<Animation> {
        Animation::ALL.into_iter().filter(|a| self.animation_on(*a)).collect()
    }

    /// Whether Pause all holds `a`: its clock does not move, nor ask for a frame.
    pub(crate) fn animation_held(&self, a: Animation) -> bool {
        self.anim.held.holds(a)
    }

    /// Once a frame, before the clocks: what was switched off lets go of the pause.
    pub(crate) fn forget_stopped_animations(&mut self) {
        if !self.anim.held.is_empty() {
            let on = self.animations_on();
            self.anim.held.keep_only(&on);
        }
    }

    /// P, the item's button and the palette's command: Pause all, or Resume.
    pub(crate) fn toggle_pause_animations(&mut self) {
        let on = self.animations_on();
        match self.anim.held.toggle(&on) {
            Toggled::Paused => {
                // The generation on screen, not one a frame or two ahead of it.
                if self.animation_held(Animation::Life) {
                    self.life.hold();
                }
            }
            Toggled::Resumed(released) => self.restart_clocks(&released),
            Toggled::Nothing => {}
        }
    }

    /// Resume: each clock that measures the time since its last step starts again from now, so the
    /// time held is not run through at once.
    fn restart_clocks(&mut self, released: &[Animation]) {
        for a in released {
            match a {
                // Its next step is timed from now (`advance_palette_anim`).
                Animation::TrapPhase => self.anim.phase_step_at = f64::NAN,
                Animation::Masses => self.mass_play.restart_clock(),
                Animation::Life => self.life.restart_clock(),
                // The others step by the frame's own time, which a frame paints whether or not it
                // runs them.
                _ => {}
            }
        }
    }

    /// The item's list switches `a` on or off, as its own control does. The palette's animation
    /// comes back as the kind it was when the list turned it off.
    pub(crate) fn switch_animation(&mut self, a: Animation, on: bool) {
        match a {
            Animation::Palette => {
                if on {
                    self.anim.palette_anim = self.anim.listed_palette.unwrap_or(PaletteAnim::Forward);
                } else {
                    self.anim.listed_palette = Some(self.anim.palette_anim);
                    self.anim.palette_anim = PaletteAnim::Off;
                }
            }
            Animation::Light => self.effects.light_anim = on,
            Animation::Glow => self.effects.de_anim = on,
            Animation::TrapPhase => self.coloring.trap_phase_anim = on,
            Animation::OrbitDot => self.anim.orbit_anim = on,
            Animation::Masses => self.play_masses(on),
            Animation::Life => {
                if self.life.playing != on {
                    self.life_toggle_play();
                }
            }
        }
    }

    /// The status bar's Animating item, last in the bar: "Animating", or "Paused" while Pause all
    /// holds everything that is on, in a slot of one width whether it shows or not. ⚠The bar's layout
    /// must not change with it (see the limit slot in `draw_status_bar`): both words measured in this
    /// language, the wider one's slot kept, the word drawn transparent and deaf while nothing is on.
    /// Returns the text drawn, for the bar's record.
    pub(crate) fn animating_item(&mut self, ui: &mut egui::Ui) -> String {
        let popup = egui::Id::new("fractadyne.animating");
        let open = ui.memory(|m| m.is_popup_open(popup));
        let on = self.animations_on();
        let item = self.anim.held.item(&on);
        let words = [tr!(status_animating), tr!(status_animating_paused)];
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let sizes = words
            .clone()
            .map(|w| ui.fonts(|f| f.layout_no_wrap(w, font.clone(), egui::Color32::WHITE).size()));
        let slot = egui::vec2(sizes[0].x.max(sizes[1].x), sizes[0].y.max(sizes[1].y));
        // While its list is open it stays, so turning the last one off there does not pull the list
        // away from under the pointer.
        let shown = item != Item::Hidden || open;
        // Its separator from the readouts before it, the same width either way, unseen with it.
        // ⛔Not in a `ui.scope`: a scope is a child area, its first widget is never wrapped, and
        // where the readouts left under its width on the row (an L-system's in Korean) the
        // separator went past the window's edge, the bar 1290 px wide in 1280 (0.4.0-beta.5's
        // language walks). Drawn in the bar itself, it wraps as every separator there does.
        let stroke = ui.visuals().widgets.noninteractive.bg_stroke.color;
        if !shown {
            ui.visuals_mut().widgets.noninteractive.bg_stroke.color = egui::Color32::TRANSPARENT;
        }
        ui.separator();
        ui.visuals_mut().widgets.noninteractive.bg_stroke.color = stroke;
        let text = words[usize::from(item == Item::Paused)].clone();
        let color = if shown { ui.visuals().hyperlink_color } else { egui::Color32::TRANSPARENT };
        let sense = if shown { egui::Sense::click() } else { egui::Sense::hover() };
        let r = ui
            .allocate_ui_with_layout(slot, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(egui::RichText::new(&text).monospace().color(color))
                        .wrap_mode(egui::TextWrapMode::Extend)
                        .sense(sense),
                )
            })
            .inner;
        self.perf.layout.animating_item = shown.then_some(r.rect);
        if !shown {
            return text;
        }
        if r.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup));
        }
        let r = r.on_hover_text(tr!(status_animating_hover));
        egui::popup::popup_above_or_below_widget(
            ui,
            popup,
            &r,
            egui::AboveOrBelow::Above,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| self.animating_list(ui),
        );
        if !ui.memory(|m| m.is_popup_open(popup)) {
            self.anim.listed.clear();
            self.anim.listed_palette = None;
        }
        text
    }

    /// The item's list: each animation on, or switched off here since the list opened, with its
    /// switch and "paused" while held; then Pause all or Resume.
    fn animating_list(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(220.0);
        for a in self.animations_on() {
            if !self.anim.listed.contains(&a) {
                self.anim.listed.push(a);
            }
        }
        for a in Animation::ALL {
            if !self.anim.listed.contains(&a) {
                continue;
            }
            ui.horizontal(|ui| {
                let mut on = self.animation_on(a);
                if ui.checkbox(&mut on, a.name()).changed() {
                    self.switch_animation(a, on);
                }
                if on && self.animation_held(a) {
                    ui.weak(tr!(animating_held));
                }
            });
        }
        ui.separator();
        let any_held = !self.anim.held.is_empty();
        let (label, enabled) = if any_held {
            (tr!(animating_resume), true)
        } else {
            (tr!(animating_pause_all), !self.animations_on().is_empty())
        };
        let r = ui
            .add_enabled(enabled, egui::Button::new(format!("{label}  (P)")))
            .on_hover_text(tr!(animating_pause_hover));
        if r.clicked() {
            self.toggle_pause_animations();
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/animating/tests.rs"]
mod tests;
