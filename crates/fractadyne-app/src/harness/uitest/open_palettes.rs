//! The `--uitest` screens of one family: the palettes, their browser, editor and adjustments (`uitest_open_screen`'s arms,
//! lifted out in hygiene stage 7f, HRN-02).

use super::*;

impl crate::FractadyneApp {
    pub(super) fn open_palettes(&mut self, ctx: &egui::Context, s: Screen) {
        match s {
            Screen::PaletteBrowserDual | Screen::PaletteBrowserDualJulia => {
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.set_show_mode(crate::ShowMode::Both);
                self.reset_view();
                self.render_cfg.auto_iter = true;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
                self.coloring.palette_idx = fractadyne_color::preset_by_id("diwali").unwrap_or(0);
                self.palette_browser.panes = if matches!(s, Screen::PaletteBrowserDualJulia) {
                    crate::ui::palette_browser::BrowserPanes::Julia
                } else {
                    crate::ui::palette_browser::BrowserPanes::Both
                };
                self.palette_browser.open_for(crate::ui::palette_browser::BrowserTarget::Outside);
                self.perf.other_work.take_worst_ms();
            }
            // By the seahorse valley, where the palette aliases at the default density (the self-test
            // `palette-aa`'s view): the control, then the palette anti-aliased.
            Screen::PaletteAaBase | Screen::PaletteAa => {
                if matches!(s, Screen::PaletteAaBase) {
                    self.set_show_mode(crate::ShowMode::Set);
                    self.set_fractal(crate::FractalKind::Mandelbrot);
                    self.viewport.set_center_mag(
                        fractadyne_core::BigFloat::from_f64(-0.7435, 64),
                        fractadyne_core::BigFloat::from_f64(0.1315, 64),
                        800.0,
                    );
                    self.render_cfg.auto_iter = false;
                    self.render_cfg.max_iter = 6000;
                }
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                // A fixed palette map: with "Normalize deep colors" on, the window was still gliding
                // after the jump here when the control was captured, and the background's change
                // passed for the anti-aliasing's (2026-11-13).
                self.coloring.normalize_live = false;
                self.coloring.palette_aa = matches!(s, Screen::PaletteAa);
                self.dialogs.right_panel_open = true;
            }
            // Custom coloring (B10). Point sampled: a hook's `palette()` is not anti-aliased, so with
            // the palette's anti-aliasing on the Smooth example would not be the method's Smooth.
            Screen::ColorHookOff | Screen::ColorHookSmooth | Screen::ColorHookFringe | Screen::ColorHookError | Screen::ColorHookTurnedOff => {
                if matches!(s, Screen::ColorHookOff) {
                    self.set_show_mode(crate::ShowMode::Set);
                    self.set_fractal(crate::FractalKind::Mandelbrot);
                    self.reset_view();
                    self.render_cfg.auto_iter = true;
                }
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                // ⛔The classic map, set here: inherited from julia-linked-fit, "Always fit range"
                // engaged at the home view or not by timing (C2), and color-hook-off could show a
                // carried fit that the later steps had lost (2026-11-21: 4.2 levels in a full walk,
                // 39.8 in a subset), failing a comparison of two identical colorings.
                self.coloring.normalize_fit = false;
                self.coloring.palette_aa = false;
                self.dialogs.right_panel_open = true;
                self.color_hook_dialog.open = true;
                let example = |n: &str| fractadyne_gpu::color_hook::EXAMPLES.iter().find(|(f, _)| *f == n).map_or("", |(_, t)| *t);
                match s {
                    Screen::ColorHookSmooth => {
                        let _ = self.coloring.hook.set_text(example("smooth.wgsl"), None, None);
                    }
                    Screen::ColorHookFringe => {
                        let _ = self.coloring.hook.set_text(example("fringe.wgsl"), None, None);
                    }
                    Screen::ColorHookError => {
                        let _ = self.coloring.hook.set_text(example("fringe.wgsl"), None, None);
                        let _ = self.coloring.hook.set_text(UITEST_BROKEN_HOOK, None, None);
                    }
                    _ => self.coloring.hook.turn_off(),
                }
            }
            // C2: the Julia-link steps' point as a single view (at the home view no gradient reading
            // lands in a step's time, so "Always fit range" never engages: `[fd-palette]` drawn=None),
            // its range always fitted so the curve applies; then the curve, then the wrap and steps,
            // each step one change from the one before.
            Screen::PaletteScaleLinear | Screen::PaletteScale | Screen::PaletteWrapSteps | Screen::Equalize => {
                if matches!(s, Screen::PaletteScaleLinear) {
                    let (cx, cy) = UITEST_JULIA_LINK_C;
                    self.set_show_mode(crate::ShowMode::Set);
                    self.set_fractal(crate::FractalKind::Mandelbrot);
                    let at = |v: f64| fractadyne_core::BigFloat::from_f64(v, 64);
                    self.viewport.set_center_mag(at(cx), at(cy), 100.0);
                    self.render_cfg.auto_iter = false;
                    self.render_cfg.max_iter = 2_000;
                    self.coloring.use_custom_palette = false;
                    self.coloring.use_duotone = false;
                    self.coloring.use_binary = false;
                    self.coloring.palette_idx = fractadyne_color::preset_by_id("ember").unwrap_or(0);
                }
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                self.coloring.normalize_fit = true;
                self.coloring.palette_aa = false;
                self.dialogs.right_panel_open = true;
                self.coloring.transfer = if matches!(s, Screen::PaletteScaleLinear | Screen::Equalize) { fractadyne_core::coloring::Transfer::Linear } else { fractadyne_core::coloring::Transfer::Sqrt };
                // C6: the PaletteScaleLinear view with Equalize colors at 75%.
                self.coloring.equalize = if matches!(s, Screen::Equalize) { 0.75 } else { 0.0 };
                if matches!(s, Screen::PaletteWrapSteps) {
                    self.coloring.wrap = fractadyne_core::coloring::Wrap::Mirror;
                    self.coloring.steps = 6;
                }
            }
            // The view as palette-aa left it, the palette's saturation at 0.
            Screen::PaletteAdjust => {
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                self.coloring.palette_aa = true;
                self.coloring.palette_adjust =
                    fractadyne_color::adjust::PaletteAdjust { saturation: 0.0, ..fractadyne_color::adjust::PaletteAdjust::NEUTRAL };
                self.dialogs.right_panel_open = true;
            }
            // The view as palette-aa left it (the adjustment neutral again), Blend in OKLab on (C7).
            Screen::PaletteOklab => {
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.interior = Some(crate::InteriorMode::Solid);
                self.coloring.normalize_live = false;
                self.coloring.palette_aa = true;
                self.coloring.palette_adjust = fractadyne_color::adjust::PaletteAdjust::NEUTRAL;
                self.coloring.palette_oklab = true;
                self.dialogs.right_panel_open = true;
            }
            Screen::PaletteEditor => {
                self.coloring.palette_editor_open = true;
                // ⭐⭐**Seed a real custom gradient, or this step screenshots the EMPTY STATE.**
                // It did exactly that until P3′: with no custom palette the editor has nothing to
                // select, so the strip, the segment ribbon and the selected-segment canvas — the
                // whole surface this screen exists to review — were all absent from the one
                // screenshot that was supposed to show them, and the walk still passed.
                self.coloring.custom_palette = self.preset_as_stops(0);
                self.coloring.custom_palette_flat = false;
                self.rebuild_segments_from_palette();
                self.coloring.use_custom_palette = true;
                // ⚠Kept CONSISTENT: segment `i`'s left endpoint is stop `i`, and the click
                // handlers maintain that. Seeding them apart would screenshot a state the UI
                // cannot actually reach — "Segment 3" over a stop belonging to neither of its
                // ends, which is the very incoherence beta.42 fixed.
                self.coloring.sel_stop = 1;
                self.coloring.sel_segment = 1;
                // Non-default curves on a few segments, so the ribbon shows VARIETY rather than a
                // row of identical diagonals — a ribbon of linear cells cannot show whether the
                // per-segment curve is being drawn at all.
                // ⚠Segment 2 is kind 5 (Bézier) with hand-set control points, so the walk
                // screenshots the CONTROL POINTS and not only the five named curves — the two
                // handles are a different widget, and a canvas showing a midpoint ring says
                // nothing about whether they draw or where they sit.
                for (i, (blend, space, params)) in [
                    (2u8, 0u8, [0.0; 4]),
                    (5, 0, [0.15, 0.95, 0.7, 0.25]),
                    (1, 1, [0.0; 4]),
                    (4, 0, [0.0; 4]),
                ]
                .into_iter()
                .enumerate()
                {
                    if let Some(s) = self.coloring.custom_segments.get_mut(i) {
                        s.blend = blend;
                        s.space = space;
                        s.blend_params = params;
                    }
                }
                // Select the Bézier segment, so the detail panel below the strip is showing the
                // thing this step was extended to cover, and keep the stop selection on that
                // segment's own left endpoint — the invariant the click handlers maintain.
                self.coloring.sel_segment = 1;
                self.coloring.sel_stop = 1;
                // Expand the paste-import section and seed it, so the walk covers that UI too
                // rather than only the stop rows it shares with every other run.
                self.coloring.paste_open = true;
                self.coloring.paste_text = "#000000, #8b1a1a, #ff8800, #ffe6b3".to_string();
                self.coloring.ring_view = false;
                self.coloring.gradient_name = "Ember rework".to_string();
                // ⚠**Seed the LIBRARY too, or "Saved (0) ▾" is all this walk has ever shown of
                // it** — the same empty-state trap that let this step photograph an editor with no
                // gradient in it for months. In memory only: `save_gradient_library` is not called,
                // so the harness writes nothing to the user's config.
                //
                // ⚠⚠**Promote FIRST, through the editor's own call.** Opening the editor promotes
                // Linear segments to identity Béziers, so a library entry cloned from the
                // pre-promotion segments would not match the live gradient a frame later — and the
                // "which saved gradient is this?" tick, which compares SEGMENTS, would correctly
                // report none. Seeding the post-promotion state is what makes this step show a
                // library entry that is actually selected; going through
                // `promote_linear_to_bezier` rather than hand-writing the result means the seed
                // cannot drift from what the editor does.
                //
                // ⚠**Unconditional, both halves.** Guarding on "the library is empty" made this
                // seed correct only on the FIRST editor step: every later one rebuilds
                // `custom_segments` from the preset again (unpromoted), so the promoted library
                // entry no longer matched and the ring step photographed "Custom" where the bar
                // step showed the gradient's name.
                if let Some(mut g) = self.editable_gradient() {
                    g.promote_linear_to_bezier();
                    self.store_segments(&g);
                }
                self.saved_gradients = vec![crate::SavedGradient {
                    name: "Ember rework".to_string(),
                    segment: self.coloring.custom_segments.clone(),
                    tags: vec!["favorites".to_string(), "aesthetic".to_string()],
                }];
            }
            // The same seeded gradient, shown as a ring. ⚠The paste box stays SHUT here so the
            // ring is what the screenshot is of — the bar step already covers that section, and a
            // step that shows two things at once reviews neither.
            Screen::PaletteEditorRing => {
                self.uitest_open_screen(ctx, Screen::PaletteEditor);
                self.coloring.paste_open = false;
                self.coloring.ring_view = true;
            }
            // ⭐The color picker is a POPUP — nothing in the walk can click a swatch, so
            // the one surface whose labels this step exists to review would never appear.
            // Opened directly by its (deliberately stable) id.
            Screen::ColorPicker => {
                self.uitest_open_screen(ctx, Screen::PaletteEditor);
                self.coloring.paste_open = false;
                ctx.memory_mut(|m| {
                    m.open_popup(egui::Id::new("stop_color").with("popup"));
                });
            }
            // The view stays as the live step before left it: only the browser opens.
            Screen::PaletteBrowserDeep => self.palette_browser.open_for(crate::ui::palette_browser::BrowserTarget::Outside),
            Screen::PaletteBrowserRefining => {
                // The browser opens later, over the view as it refines (`uitest_watch_sheet`).
                self.uitest_refining_view(ctx, 60_000);
            }
            Screen::MethodSheetRefining => {
                self.uitest_refining_view(ctx, 50_000);
                self.method_sheet.open = true;
            }
            Screen::PaletteBrowser | Screen::PaletteBrowserTags => {
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
                if matches!(s, Screen::PaletteBrowser) {
                    self.coloring.palette_idx = fractadyne_color::preset_by_id("diwali").unwrap_or(0);
                } else {
                    self.palette_browser.filter = vec!["warm".to_string()];
                    // The editor steps leave one saved gradient, tagged by hand (in memory only).
                    if !self.saved_gradients.is_empty() {
                        self.apply_saved_gradient(0);
                    }
                }
                self.palette_browser.open_for(crate::ui::palette_browser::BrowserTarget::Outside);
            }
            Screen::PaletteDropdown | Screen::PaletteDropdownHolidays | Screen::PaletteDropdownCollections => {
                self.dialogs.right_panel_open = true;
                self.coloring.palette_idx = match s {
                    Screen::PaletteDropdownHolidays => fractadyne_color::HOLIDAY_PRESETS.start + 3, // Holi: past the first screenful
                    Screen::PaletteDropdownCollections => fractadyne_color::preset_by_id("amethyst").unwrap_or(0),
                    _ => 10, // Mondrian: a banded swatch, part way down the list
                };
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
                self.dialogs.open_palette_dropdown = true;
            }
            Screen::PalettePreview | Screen::PalettePreviewRevert => {
                self.dialogs.right_panel_open = true;
                self.coloring.palette_idx = 10; // Mondrian chosen, as the step before
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
                use crate::palette_preview::PaletteRow;
                use crate::UiPointer::{Gone, OnPaletteRow};
                if matches!(s, Screen::PalettePreview) {
                    self.dialogs.open_palette_dropdown = true;
                    // Onto Ice, the list's second row: a cool ramp against Mondrian's primaries.
                    // One event a frame, and the first land before the list has drawn and are
                    // dropped (`life_pointer_event`), hence several; they all put the pointer in
                    // the same place, and the step's quiet period outlasts the preview's pause.
                    self.harness.uitest_pointer = std::iter::repeat_n(OnPaletteRow(PaletteRow::Preset(1)), 6).collect();
                } else {
                    // Nothing open (`uitest_apply` closed the list): the pointer leaves as well.
                    self.harness.uitest_pointer = [Gone].into_iter().collect();
                }
            }
            Screen::PaletteEditCurrent | Screen::PaletteEditCancel => {
                // An older custom gradient, NOT on screen: Ice, saved under a name. Ember chosen.
                let ice = &fractadyne_color::PRESETS[1];
                self.store_segments(&fractadyne_color::segment::Gradient::from_stops(ice.name, ice.stops));
                self.coloring.custom_palette_flat = false;
                self.coloring.gradient_name = "Old ice".into();
                self.coloring.palette_idx = 0;
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
                self.coloring.palette_rev = self.coloring.palette_rev.wrapping_add(1);
                self.dialogs.right_panel_open = true;
                // What both "Edit gradient…" buttons do, and all they do. The Cancel step's Cancel
                // is pressed by the step driver once the editor has taken its baseline.
                self.coloring.palette_editor_open = true;
            }
            _ => unreachable!("{s:?} is not one of the palettes screens"),
        }
    }
}
