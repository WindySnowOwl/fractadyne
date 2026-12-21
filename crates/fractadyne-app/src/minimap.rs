//! The minimap: its view constants, key and image.

use super::*;

// ---- minimap overview ----
/// Fixed complex region the minimap thumbnail covers (center + half-extents), so the
/// "you are here" marker projects consistently regardless of the screen aspect.
pub(crate) const MINIMAP_CX: f64 = -0.5;

pub(crate) const MINIMAP_CY: f64 = 0.0;

pub(crate) const MINIMAP_HX: f64 = 1.6;

pub(crate) const MINIMAP_HY: f64 = 1.2;

/// Thumbnail render resolution (display size is scaled down in the overlay).
pub(crate) const MINIMAP_TW: u32 = 240;

pub(crate) const MINIMAP_TH: u32 = 180;

/// What the overview map was drawn for: the formula id, the custom formula's key (every custom
/// formula is id 1000), the palette (an index or a sentinel), the method, the palette's revision,
/// the inside's coloring (`inside_coloring_sig`), the palette's adjustments, and the whole coloring
/// (`minimap_coloring_sig`). See `FractadyneApp::minimap_key_now`.
pub(crate) type MinimapKey = (u32, u64, usize, u32, u32, u64, u64, u64);

impl FractadyneApp {

    /// Render the static home-view thumbnail for the minimap (fixed complex region), as
    /// an egui image. Cheap (small, direct path); only called when the thumbnail key
    /// changes. Returns `None` if the GPU render fails.
    fn render_minimap_image(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> Option<egui::ColorImage> {
        let mut vp = Viewport::new(MINIMAP_TW as f64, MINIMAP_TH as f64);
        vp.center_x = fractadyne_core::BigFloat::from_f64(MINIMAP_CX, 64);
        vp.center_y = fractadyne_core::BigFloat::from_f64(MINIMAP_CY, 64);
        vp.units_per_pixel = fractadyne_core::FloatExp::from_f64((2.0 * MINIMAP_HX) / MINIMAP_TW as f64);
        vp.precision = 64;
        let mut req = self.current_export_request_for(&vp, false);
        req.width = MINIMAP_TW;
        req.height = MINIMAP_TH;
        req.ss = 1;
        req.max_iter = req.max_iter.clamp(200, 600);
        // The map is part of the SCREEN, so it shows a palette picker's hover preview as the view
        // does; the export request it borrows deliberately does not (`view_lut`).
        (req.lut, req.lut_smooth) = self.view_lut();
        req.interior_col = self.view_interior_color();
        req.interior = self.view_interior_shade(self.coloring.color_method, 0);
        let progress = std::sync::atomic::AtomicU32::new(0);
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let res = fractadyne_gpu::render_export(device, queue, &req, &progress, &cancel).ok()?;
        // Linear RGBA f32 → sRGB u8 (approx gamma) for display.
        let n = (res.width * res.height) as usize;
        let mut pixels = Vec::with_capacity(n * 4);
        for i in 0..n {
            for k in 0..3 {
                let c = res.pixels[i * 4 + k].clamp(0.0, 1.0);
                pixels.push((c.powf(1.0 / 2.2) * 255.0 + 0.5) as u8);
            }
            pixels.push(255);
        }
        Some(egui::ColorImage::from_rgba_unmultiplied(
            [res.width as usize, res.height as usize],
            &pixels,
        ))
    }

    /// Refresh the cached minimap thumbnail if its key (formula / palette / method)
    /// changed. No-op when the minimap is hidden.
    pub(crate) fn update_minimap(
        &mut self,
        ctx: &egui::Context,
        gpu: &Option<(eframe::wgpu::Device, eframe::wgpu::Queue)>,
    ) {
        // Shown for single Mandelbrot-family views and in dual view (the left panel is the
        // Mandelbrot map); hidden only for a single Julia view, where a Mandelbrot overview
        // wouldn't correspond to the shown set — and for a Life universe, which has none.
        if !self.dialogs.minimap || (self.julia_mode && !self.dual) || !self.fractal.is_escape_time() {
            return;
        }
        let key = self.minimap_key_now();
        if self.minimap_key == Some(key) && self.minimap_tex.is_some() {
            return;
        }
        if let Some((dev, q)) = gpu {
            if let Some(img) = self.render_minimap_image(dev, q) {
                let tex = ctx.load_texture("fractadyne.minimap", img, egui::TextureOptions::LINEAR);
                self.minimap_tex = Some(tex);
                self.minimap_key = Some(key);
            }
        }
    }

    /// The session's coloring hook, as start-up restores it: from its file when that still builds,
    /// else the text the session kept; one that does not build is turned off. Split out of
    /// `new_state` for the self-test `round-trip` (2026-11-25).
    pub(crate) fn restore_session_hook(&mut self, hook_saved: &str, params_saved: &[f32], path_saved: &str) {
        if !hook_saved.is_empty() {
            let (text, params) = (hook_saved, params_saved);
            let from_file = (!path_saved.is_empty())
                .then(|| std::path::PathBuf::from(&path_saved))
                .and_then(|p| coloring_hook::read_hook_file(&p).ok().map(|t| (t, p)));
            let restored = match from_file {
                Some((file_text, path)) => self.coloring.hook.set_text(&file_text, Some(params), Some(path)),
                None => self.coloring.hook.set_text(text, Some(params), None),
            };
            if let Err(e) = restored {
                diag::log_line("hook", &format!("the session's coloring hook does not build, so it is off: {e}"));
                self.coloring.hook.turn_off();
            }
        }
    }

    /// The overview map's key as things stand ([`MinimapKey`]): when it differs from the one the
    /// map was drawn for, the map is drawn again.
    pub(crate) fn minimap_key_now(&self) -> MinimapKey {
        // Key includes the palette identity (preset index or a sentinel) and a revision so
        // the thumbnail refreshes when the gradient / duotone colors change.
        let duo_hash = self
            .coloring
            .duotone_lo
            .iter()
            .chain(&self.coloring.duotone_hi)
            .fold(0u32, |a, &c| a.wrapping_mul(16_777_619) ^ c.to_bits());
        // A previewed row first, as `active_gradient` reads it: the map shows what the view shows.
        // A previewed preset keys exactly as the chosen preset would, since it draws the same.
        use crate::palette_preview::PaletteRow;
        let (pal_idx, pal_rev) = if let Some(PaletteRow::Preset(i)) = self.previewed_row() {
            (i, 0)
        } else if let Some(PaletteRow::Saved(i)) = self.previewed_row() {
            (usize::MAX - 3, i as u32)
        } else if self.coloring.use_binary {
            (usize::MAX - 2, duo_hash)
        } else if self.coloring.use_duotone {
            (usize::MAX - 1, duo_hash)
        } else if self.coloring.use_custom_palette {
            (usize::MAX, self.coloring.palette_rev)
        } else {
            (self.coloring.palette_idx, 0)
        };
        (
            self.fractal.formula_id(),
            // The custom formula's values and the masses: the map is drawn with them.
            self.values_key_now(),
            pal_idx,
            self.coloring.color_method.gpu_id(),
            pal_rev,
            // The inside, as the map draws it (`current_export_request_for`'s interior shade and
            // `view_interior_color`): it stayed in the old inside palette after a change until
            // 2026-11-19 (`--shot-then interior_palette=ice`, the map in the shot's corner).
            self.inside_coloring_sig(self.coloring.color_method, self.shown_interior_palette()),
            // The palette's brightness, contrast and saturation (the map is drawn with them).
            self.palette_adjust_sig(),
            // Every other coloring setting the map is drawn with.
            self.minimap_coloring_sig(),
        )
    }

    /// The coloring the overview map is drawn with, as a key: everything a view keeps of it
    /// (`coloring_spec`), so the map follows every setting, one added later included. Found
    /// 2026-11-25: the inside's trap changed from the S curve to the sine wave and the map kept the
    /// S, its key listing the palette and the inside's colors but no trap, stripe density, cycle or
    /// offset. Less what an animation is turning: the map is a still drawn on this thread, and
    /// redrawn every frame it would stall the animation; the value counts again once it stops.
    pub(crate) fn minimap_coloring_sig(&self) -> u64 {
        use std::hash::Hasher;
        struct Sink(std::collections::hash_map::DefaultHasher);
        impl std::io::Write for Sink {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.write(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut s = self.coloring_spec();
        // Each animation at its own speed (stage B5).
        if self.anim.palette_anim_speed > 0.0 && !matches!(self.anim.palette_anim, PaletteAnim::Off | PaletteAnim::Random) {
            s.offset = 0.0;
        }
        if self.anim.light_spin_speed > 0.0 && self.effects.light && self.effects.light_anim {
            s.light_angle = 0.0;
        }
        // The sine wave's phase, which its animation turns (the method's trap's and the inside's).
        if self.anim.trap_phase_speed > 0.0 && self.coloring.trap_phase_anim {
            s.trap_phase = 0.0;
            s.interior_trap_phase = 0.0;
        }
        // The trap outline (F4 part 4) by its key, and only when a drawn trap measures from it: its
        // text runs to thousands of points, and its name draws nothing.
        s.trap_outline = String::new();
        s.trap_outline_name = String::new();
        let mut sink = Sink(Default::default());
        let _ = serde_json::to_writer(&mut sink, &s);
        sink.0.write_u64(self.coloring.outline_for(self.coloring.trap()).map_or(0, |o| o.key()));
        sink.0.finish()
    }
}
