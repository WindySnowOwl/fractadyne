//! The self-test group `coloring-reset` (`--selftest-filter coloring-reset`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- Color > Reset coloring settings puts the tuned values back and keeps the choices ----
    // No render: every value it resets is set away from a new session's, every choice it keeps is
    // set to something not the default too, then the reset runs and both lists are read back.
    pub(super) fn group_coloring_reset(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use fractadyne_color::adjust::PaletteAdjust;
        let c0 = (
            self.coloring.cycle,
            self.coloring.iter_div,
            self.coloring.offset,
            self.coloring.palette_adjust,
            self.coloring.normalize_live,
            self.coloring.normalize_fit,
            (self.coloring.transfer, self.coloring.wrap, self.coloring.steps, self.coloring.equalize),
            (self.coloring.palette_aa, self.coloring.palette_oklab),
        );
        let k0 = (
            self.coloring.color_method,
            self.coloring.palette_idx,
            self.coloring.interior,
            self.coloring.interior_palette,
            self.coloring.trap_type,
            self.anim.palette_anim,
            self.anim.palette_anim_speed,
            self.coloring.julia_linked,
        );
        let d = fractadyne_state::ColoringSpec::default();
        let speed0 = fractadyne_state::SessionState::default().palette_anim_speed;
        // Away from the defaults.
        self.coloring.cycle = 0.9;
        self.coloring.iter_div = 8;
        self.coloring.offset = 0.7;
        self.coloring.palette_adjust = PaletteAdjust { brightness: 0.4, contrast: -0.3, saturation: 1.6 };
        self.coloring.normalize_live = !d.normalize_live;
        self.coloring.normalize_fit = !d.normalize_fit;
        self.coloring.transfer = fractadyne_core::coloring::Transfer::Sqrt;
        self.coloring.wrap = fractadyne_core::coloring::Wrap::Mirror;
        self.coloring.steps = 8;
        self.coloring.equalize = 0.6;
        self.coloring.palette_aa = !d.palette_aa;
        self.coloring.palette_oklab = !d.palette_oklab;
        self.anim.palette_anim = crate::PaletteAnim::ALL[1];
        self.anim.palette_anim_speed = 1.5;
        // The choices, not their defaults.
        let method = crate::ColorMethod::Stripe;
        let palette = fractadyne_color::preset_by_id("ice").unwrap_or(1);
        let inside = Some(crate::InteriorMode::Trap);
        let inside_palette = fractadyne_color::preset_by_id("ember");
        let trap = crate::TrapType::Cross;
        self.coloring.color_method = method;
        self.coloring.palette_idx = palette;
        self.coloring.interior = inside;
        self.coloring.interior_palette = inside_palette;
        self.coloring.trap_type = trap;
        self.coloring.julia_linked = !d.julia_linked;
        self.reset_coloring_settings();
        let c = &self.coloring;
        let reset = c.cycle == d.cycle
            && c.iter_div == d.iter_div
            && c.offset == d.offset
            && c.palette_adjust.is_neutral()
            && c.normalize_live == d.normalize_live
            && c.normalize_fit == d.normalize_fit
            && c.transfer == crate::transfer_of_spec(&d)
            && c.equalize == d.equalize
            && c.palette_aa == d.palette_aa
            && c.palette_oklab == d.palette_oklab
            && self.anim.palette_anim == crate::PaletteAnim::Off
            && self.anim.palette_anim_speed == speed0;
        let kept = c.color_method == method
            && c.palette_idx == palette
            && c.interior == inside
            && c.interior_palette == inside_palette
            && c.trap_type == trap
            && c.julia_linked == !d.julia_linked
            && c.wrap == fractadyne_core::coloring::Wrap::Mirror
            && c.steps == 8;
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "consistency",
            name: "Reset coloring settings puts the tuned values back and keeps the choices".into(),
            params: "Cycle, Divide iterations, Offset, the palette's adjustment, the normalization switches, the Scale (square root) and Equalize (60%), Blend in OKLab, anti-aliasing and animation set away from their defaults; method stripe, palette ice, the inside by the trap in ember, trap cross, the Julia link on, Wrap mirror, 8 Steps".into(),
            result: format!("tuned values back to a new session's: {reset}; choices kept: {kept}"),
            threshold: "both",
            pass: reset && kept,
        });
        (
            self.coloring.cycle,
            self.coloring.iter_div,
            self.coloring.offset,
            self.coloring.palette_adjust,
            self.coloring.normalize_live,
            self.coloring.normalize_fit,
            (self.coloring.transfer, self.coloring.wrap, self.coloring.steps, self.coloring.equalize),
            (self.coloring.palette_aa, self.coloring.palette_oklab),
        ) = c0;
        (
            self.coloring.color_method,
            self.coloring.palette_idx,
            self.coloring.interior,
            self.coloring.interior_palette,
            self.coloring.trap_type,
            self.anim.palette_anim,
            self.anim.palette_anim_speed,
            self.coloring.julia_linked,
        ) = k0;
    }
}
