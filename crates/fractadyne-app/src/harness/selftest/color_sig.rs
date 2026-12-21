//! The self-test group `color-sig` (`--selftest-filter color-sig`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- the inside's coloring restarts the average and redraws the overview map ----
    // Past 2^33 a settled view shows the progressive average of its samples, a COLOR image that
    // restarts only when `accum_color_sig` changes, and the overview map is drawn again only
    // when its key does. Neither covered the inside until 2026-11-19: `--shot-then
    // interior_palette=ice` on a 9.3e78 minibrot left it orange in both. No render: the two
    // keys are asked directly, before and after each change, and the control is that asking
    // twice with nothing changed gives the same keys (or every frame would restart the run).
    pub(super) fn group_color_sig(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use crate::InteriorMode;
        let was = (
            self.coloring.color_method,
            self.coloring.interior,
            self.coloring.interior_palette,
            self.coloring.interior_color,
            self.coloring.interior_fit,
            self.coloring.use_duotone,
            self.coloring.use_binary,
            self.coloring.palette_adjust,
        );
        self.coloring.palette_adjust = fractadyne_color::adjust::PaletteAdjust::NEUTRAL;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.interior = Some(InteriorMode::Trap);
        self.coloring.interior_palette = None;
        self.coloring.interior_fit = false;
        self.coloring.use_duotone = false;
        self.coloring.use_binary = false;
        let keys = |app: &Self| (app.accum_color_sig(0), app.minimap_key_now());
        let base = keys(self);
        let stable = keys(self) == base;
        let mut rows: Vec<(&str, bool, bool)> = Vec::new();
        self.coloring.interior_palette = fractadyne_color::preset_by_id("ice");
        let k = keys(self);
        rows.push(("its palette", k.0 != base.0, k.1 != base.1));
        self.coloring.interior_palette = None;
        self.coloring.interior_fit = true;
        let k = keys(self);
        rows.push(("its fit", k.0 != base.0, k.1 != base.1));
        self.coloring.interior_fit = false;
        self.coloring.interior = Some(InteriorMode::Solid);
        let solid = keys(self);
        rows.push(("solid", solid.0 != base.0, solid.1 != base.1));
        let other = if self.coloring.interior_color == [0.2, 0.4, 0.8] { [0.8, 0.4, 0.2] } else { [0.2, 0.4, 0.8] };
        self.coloring.interior_color = other;
        let k = keys(self);
        rows.push(("a solid inside's color", k.0 != solid.0, k.1 != solid.1));
        // The palette's brightness, contrast and saturation recolor every sample too.
        let before = keys(self);
        self.coloring.palette_adjust.saturation = 0.5;
        let k = keys(self);
        rows.push(("the palette's saturation", k.0 != before.0, k.1 != before.1));
        self.coloring.palette_adjust = fractadyne_color::adjust::PaletteAdjust { brightness: 0.3, ..fractadyne_color::adjust::PaletteAdjust::NEUTRAL };
        let k = keys(self);
        rows.push(("the palette's brightness", k.0 != before.0, k.1 != before.1));
        // Blend in OKLab (C7) recolors every sample too.
        self.coloring.palette_adjust = fractadyne_color::adjust::PaletteAdjust::NEUTRAL;
        let before = keys(self);
        self.coloring.palette_oklab = !self.coloring.palette_oklab;
        let k = keys(self);
        rows.push(("Blend in OKLab", k.0 != before.0, k.1 != before.1));
        self.coloring.palette_oklab = !self.coloring.palette_oklab;
        let pass = stable && rows.iter().all(|(_, a, m)| *a && *m);
        let yn = |b: bool| if b { "yes" } else { "NO" };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "consistency",
            name: "a change to the inside's coloring restarts a deep view's average and redraws the overview map".into(),
            params: "Smooth, the inside by the orbit trap; then its palette (ice), its fit, solid, a solid inside's color, the palette's saturation and brightness, and Blend in OKLab".into(),
            result: format!(
                "unchanged keys stable: {}; {}",
                yn(stable),
                rows.iter().map(|(w, a, m)| format!("{w}: average {}, map {}", yn(*a), yn(*m))).collect::<Vec<_>>().join("; ")
            ),
            threshold: "both keys unchanged when nothing changed, and both changed by each change",
            pass,
        });
        (
            self.coloring.color_method,
            self.coloring.interior,
            self.coloring.interior_palette,
            self.coloring.interior_color,
            self.coloring.interior_fit,
            self.coloring.use_duotone,
            self.coloring.use_binary,
            self.coloring.palette_adjust,
        ) = was;
    }
}

impl crate::FractadyneApp {
    // ---- the overview map follows every coloring setting, not an animation (2026-11-25) ----
    // The user changed the inside's trap from the S curve to the sine wave under Triangle
    // inequality and the map kept the S: its key listed the palette and the inside's colors and
    // nothing the iteration measures. No render: the map's key is asked before and after each
    // change. Controls: nothing changed keeps it, and the palette's offset and the light's angle
    // turned by their animations do not redraw it (the map would stall them).
    pub(super) fn group_color_sig_2(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use crate::{ColorMethod as M, InteriorMode, TrapType as T};
        let was = (
            (self.coloring.color_method, self.coloring.interior, self.coloring.trap_type, self.coloring.trap_place),
            (self.coloring.stripe_freq, self.coloring.cycle, self.coloring.offset),
            (self.anim.palette_anim, self.anim.palette_anim_speed),
            (self.effects.light, self.effects.light_anim, self.effects.light_angle),
        );
        self.coloring.color_method = M::TriangleIneq;
        self.coloring.interior = Some(InteriorMode::Trap);
        self.coloring.trap_type = T::SCurve;
        self.coloring.trap_place = crate::TrapPlace::DEFAULT;
        self.anim.palette_anim = crate::PaletteAnim::Off;
        let base = self.minimap_key_now();
        let stable = self.minimap_key_now() == base;
        let mut rows: Vec<(&str, bool)> = Vec::new();
        let mut moved = |app: &mut Self, what: &'static str, change: &dyn Fn(&mut Self)| {
            let before = app.minimap_key_now();
            change(app);
            rows.push((what, app.minimap_key_now() != before));
        };
        moved(self, "the inside's trap, S curve to sine wave (Triangle inequality)", &|a| a.coloring.trap_type = T::Sine);
        moved(self, "the trap moved", &|a| a.coloring.trap_place.center = [0.25, -0.5]);
        self.coloring.color_method = M::OrbitTrap;
        self.coloring.interior = None;
        moved(self, "the method's trap shape (Orbit trap)", &|a| a.coloring.trap_type = T::Star);
        // Another drawing under the outline trap (F4 part 4): the key holds the outline by its own key.
        let was_outline =
            (self.coloring.trap_outline.clone(), self.coloring.trap_outline_gpu.clone(), self.coloring.trap_outline_name.clone());
        let drawing = |text: &str| fractadyne_core::outline::Outline::from_text(text).ok();
        self.coloring.set_outline(drawing("M -1 0 L 1 0 L 0 1"), "a.svg".into());
        self.coloring.trap_type = T::Outline;
        moved(self, "the outline's drawing (Orbit trap, Outline)", &|a| {
            a.coloring.set_outline(drawing("M -1 -1 L 1 1"), "b.svg".into())
        });
        (self.coloring.trap_outline, self.coloring.trap_outline_gpu, self.coloring.trap_outline_name) = was_outline;
        // The trap's tail (F4 part 5): its key is the trap's.
        let was_tail = (self.coloring.trap_tail, self.coloring.trap_tail_len);
        moved(self, "the trap's tail (Orbit trap)", &|a| {
            a.coloring.trap_tail = !a.coloring.trap_tail;
            a.coloring.trap_tail_len = 64;
        });
        (self.coloring.trap_tail, self.coloring.trap_tail_len) = was_tail;
        self.coloring.color_method = M::Stripe;
        moved(self, "the stripe density", &|a| a.coloring.stripe_freq += 1.5);
        moved(self, "the cycle", &|a| a.coloring.cycle *= 1.5);
        moved(self, "the offset", &|a| a.coloring.offset = (a.coloring.offset + 0.25).rem_euclid(1.0));
        // Turned by an animation: the map holds.
        self.anim.palette_anim = crate::PaletteAnim::Forward;
        self.anim.palette_anim_speed = 0.15;
        let animating = self.minimap_key_now();
        self.coloring.offset = (self.coloring.offset + 0.1).rem_euclid(1.0);
        let offset_held = self.minimap_key_now() == animating;
        self.effects.light = true;
        self.effects.light_anim = true;
        let lit = self.minimap_key_now();
        self.effects.light_angle = (self.effects.light_angle + 30.0).rem_euclid(360.0);
        let light_held = self.minimap_key_now() == lit;
        // The sine wave's phase turned by its animation.
        let was_phase = (self.coloring.trap_type, self.coloring.trap_place, self.coloring.trap_phase_anim);
        self.coloring.trap_type = T::Sine;
        self.coloring.trap_phase_anim = true;
        let turning = self.minimap_key_now();
        self.coloring.trap_place.phase = fractadyne_core::coloring::wrap_degrees(self.coloring.trap_place.phase + 40.0);
        let phase_held = self.minimap_key_now() == turning;
        (self.coloring.trap_type, self.coloring.trap_place, self.coloring.trap_phase_anim) = was_phase;
        let all_moved = rows.iter().all(|(_, m)| *m);
        let yn = |b: bool| if b { "yes" } else { "NO" };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "consistency",
            name: "the overview map redraws for every coloring setting, and holds while an animation turns one".into(),
            params: "the map's key before and after each change".into(),
            result: format!(
                "unchanged key stable: {}; {}; held while the palette animates the offset: {}, while the light turns: {}, while the sine's phase turns: {}",
                yn(stable),
                rows.iter().map(|(w, m)| format!("{w}: {}", yn(*m))).collect::<Vec<_>>().join("; "),
                yn(offset_held),
                yn(light_held),
                yn(phase_held)
            ),
            threshold: "stable, redrawn by each change, held by each animation",
            pass: stable && all_moved && offset_held && light_held && phase_held,
        });
        (
            (self.coloring.color_method, self.coloring.interior, self.coloring.trap_type, self.coloring.trap_place),
            (self.coloring.stripe_freq, self.coloring.cycle, self.coloring.offset),
            (self.anim.palette_anim, self.anim.palette_anim_speed),
            (self.effects.light, self.effects.light_anim, self.effects.light_angle),
        ) = was;
    }
}
