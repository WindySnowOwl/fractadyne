//! The right-hand control panel (the 2026 UI split out of main.rs). An
//! `impl FractadyneApp` block moved verbatim from `main.rs`.
use crate::*;
// Each row the command palette finds calls `reveal_mark` with its label's message
// (design/command-palette.md §3.6); each section keeps its open state (§4.7).
use crate::i18n::{id, Msg};
use crate::ui::command_palette::Section;

/// Width of the control panel's label column. One value for every row, so the controls share a
/// left edge instead of starting wherever the preceding label happened to end.
const PANEL_LABEL_W: f32 = 104.0;

/// One labeled control row: label on the LEFT, control to its right.
///
/// egui's own idiom appends the label - `Slider::text` and `ComboBox::from_label` both put it
/// AFTER the widget - which reads as a caption and leaves a column of ragged text down the right
/// of the panel. Label-first is the desktop convention for a settings panel, and a fixed-width
/// label column aligns the controls with each other as a side effect.
///
/// Checkboxes deliberately do NOT use this: a trailing label is the convention for a checkbox,
/// and the panel's seventeen already read correctly.
impl crate::FractadyneApp {
    /// The trap's shape (the orbit trap method's, or the inside's when the trap colors it, B5) and
    /// where it sits (F4): drawn with whichever uses it.
    fn trap_shape_row(&mut self, ui: &mut egui::Ui) {
        let before = self.coloring.trap_type;
        let r = labelled(ui, &tr!(panel_trap_shape), |ui| {
            egui::ComboBox::from_id_salt("panel_trap_shape")
                .selected_text(self.coloring.trap_type.label())
                .show_ui(ui, |ui| {
                    for t in TrapType::ALL {
                        ui.selectable_value(&mut self.coloring.trap_type, t, t.label());
                    }
                })
                .response
        });
        self.reveal_mark(ui, id::panel_trap_shape, &r);
        // The outline picked with none loaded asks for a drawing (F4 part 4).
        if self.coloring.trap_type != before {
            let ctx = ui.ctx().clone();
            self.coloring.trap_type = self.trap_outline_picked(&ctx, self.coloring.trap_type, before);
        }
        if self.coloring.trap_type == TrapType::Outline {
            self.trap_outline_row(ui);
        }
        trap_place_rows(
            ui,
            self.coloring.trap_type,
            &mut self.coloring.trap_place,
            &mut self.coloring.trap_phase_anim,
            &mut self.anim.trap_phase_speed,
        );
        self.trap_on_cycle_button(ui, false);
        self.trap_tail_rows(ui);
    }

    /// The orbit-shape method's rows (coloring plan F3): what of each orbit's shape colors the
    /// outside, and the tail-only mean with its length, as the stripe's.
    fn orbit_shape_rows(&mut self, ui: &mut egui::Ui) {
        use crate::ColoringLabel;
        use fractadyne_core::coloring::ShapeKind;
        let r = labelled(ui, &tr!(panel_orbit_shape), |ui| {
            egui::ComboBox::from_id_salt("panel_orbit_shape")
                .selected_text(self.coloring.orbit_shape.label())
                .show_ui(ui, |ui| {
                    for k in ShapeKind::ALL {
                        ui.selectable_value(&mut self.coloring.orbit_shape, k, k.label());
                    }
                })
                .response
                .on_hover_text(tr!(panel_orbit_shape_hover))
        });
        self.reveal_mark(ui, id::panel_orbit_shape, &r);
        ui.checkbox(&mut self.coloring.shape_tail, tr!(panel_stripe_tail))
            .on_hover_text(tr!(panel_shape_tail_hover));
        if self.coloring.shape_tail {
            reset_row(ui, &tr!(panel_tail_length), id::panel_shape_tail_length_hover, &mut self.coloring.shape_tail_len, fractadyne_state::ColoringSpec::default().shape_tail_len, |ui, v| {
                ui.add(
                    egui::Slider::new(v, 4..=1024)
                        .logarithmic(true)
                        .suffix(format!(" {}", tr!(panel_tail_length_unit)))
                        .custom_formatter(|n, _| crate::grouped_count(n))
                        .custom_parser(crate::parse_grouped_number),
                )
            });
        }
    }

    /// The Smooth method's band texture (coloring plan E1): which statistic moves the band edges,
    /// and by how much while one does.
    fn band_texture_rows(&mut self, ui: &mut egui::Ui) {
        use fractadyne_core::coloring::BandTexture;
        let label = |t: BandTexture| match t {
            BandTexture::None => tr!(panel_band_texture_none),
            BandTexture::Stripe => tr!(color_method_stripe),
            BandTexture::Triangle => tr!(color_method_triangle),
        };
        let r = labelled(ui, &tr!(panel_band_texture), |ui| {
            egui::ComboBox::from_id_salt("panel_band_texture")
                .selected_text(label(self.coloring.band_texture))
                .show_ui(ui, |ui| {
                    for t in BandTexture::ALL {
                        ui.selectable_value(&mut self.coloring.band_texture, t, label(t));
                    }
                })
                .response
                .on_hover_text(tr!(panel_band_texture_hover))
        });
        self.reveal_mark(ui, id::panel_band_texture, &r);
        if self.coloring.band_texture != BandTexture::None {
            reset_row(ui, &tr!(panel_band_texture_amount), id::panel_band_texture_amount_hover, &mut self.coloring.band_texture_amount, fractadyne_core::coloring::BAND_TEXTURE_AMOUNT_DEFAULT, |ui, v| {
                ui.add(egui::Slider::new(v, crate::slider_range::BAND_TEXTURE_AMOUNT))
            });
            // E2: only near the set.
            reset_row(ui, &tr!(panel_band_texture_near), id::panel_band_texture_near_hover, &mut self.coloring.band_texture_near, 0.0, |ui, v| {
                ui.add(
                    egui::Slider::new(v, crate::slider_range::BAND_TEXTURE_NEAR)
                        .suffix(" px"),
                )
            });
        }
    }

    /// The Smooth method's statistic layer (coloring plan E3): which statistic's gray lies over the
    /// colors, and while one does, how it merges, its contrast and its opacity.
    fn stat_layer_rows(&mut self, ui: &mut egui::Ui) {
        use fractadyne_core::coloring::{BandTexture, BlendMode};
        let label = |t: BandTexture| match t {
            BandTexture::None => tr!(panel_band_texture_none),
            BandTexture::Stripe => tr!(color_method_stripe),
            BandTexture::Triangle => tr!(color_method_triangle),
        };
        let blend = |b: BlendMode| match b {
            BlendMode::HardLight => tr!(panel_stat_layer_blend_hard_light),
            BlendMode::SoftLight => tr!(panel_stat_layer_blend_soft_light),
            BlendMode::Overlay => tr!(panel_stat_layer_blend_overlay),
            BlendMode::Multiply => tr!(panel_stat_layer_blend_multiply),
            BlendMode::Screen => tr!(panel_stat_layer_blend_screen),
        };
        let r = labelled(ui, &tr!(panel_stat_layer), |ui| {
            egui::ComboBox::from_id_salt("panel_stat_layer")
                .selected_text(label(self.coloring.stat_layer))
                .show_ui(ui, |ui| {
                    for t in BandTexture::ALL {
                        ui.selectable_value(&mut self.coloring.stat_layer, t, label(t));
                    }
                })
                .response
                .on_hover_text(tr!(panel_stat_layer_hover))
        });
        self.reveal_mark(ui, id::panel_stat_layer, &r);
        if self.coloring.stat_layer == BandTexture::None {
            return;
        }
        labelled(ui, &tr!(panel_stat_layer_blend), |ui| {
            egui::ComboBox::from_id_salt("panel_stat_layer_blend")
                .selected_text(blend(self.coloring.stat_layer_blend))
                .show_ui(ui, |ui| {
                    for b in BlendMode::ALL {
                        ui.selectable_value(&mut self.coloring.stat_layer_blend, b, blend(b));
                    }
                })
                .response
                .on_hover_text(tr!(panel_stat_layer_blend_hover));
        });
        reset_row(ui, &tr!(panel_stat_layer_contrast), id::panel_stat_layer_contrast_hover, &mut self.coloring.stat_layer_contrast, fractadyne_core::coloring::LAYER_CONTRAST_DEFAULT, |ui, v| {
            ui.add(egui::Slider::new(v, crate::slider_range::STAT_LAYER_CONTRAST))
        });
        reset_row(ui, &tr!(panel_stat_layer_opacity), id::panel_stat_layer_opacity_hover, &mut self.coloring.stat_layer_opacity, 1.0, |ui, v| {
            ui.add(egui::Slider::new(v, crate::slider_range::STAT_LAYER_OPACITY))
        });
    }

    /// The Smooth method's statistic bump (coloring plan E4): which statistic is read as a height,
    /// and while one is, its height.
    fn stat_bump_rows(&mut self, ui: &mut egui::Ui) {
        use fractadyne_core::coloring::BandTexture;
        let label = |t: BandTexture| match t {
            BandTexture::None => tr!(panel_band_texture_none),
            BandTexture::Stripe => tr!(color_method_stripe),
            BandTexture::Triangle => tr!(color_method_triangle),
        };
        let r = labelled(ui, &tr!(panel_stat_bump), |ui| {
            egui::ComboBox::from_id_salt("panel_stat_bump")
                .selected_text(label(self.coloring.stat_bump))
                .show_ui(ui, |ui| {
                    for t in BandTexture::ALL {
                        ui.selectable_value(&mut self.coloring.stat_bump, t, label(t));
                    }
                })
                .response
                .on_hover_text(tr!(panel_stat_bump_hover))
        });
        self.reveal_mark(ui, id::panel_stat_bump, &r);
        if self.coloring.stat_bump == BandTexture::None {
            return;
        }
        reset_row(ui, &tr!(panel_stat_bump_height), id::panel_stat_bump_height_hover, &mut self.coloring.stat_bump_height, fractadyne_core::coloring::BUMP_HEIGHT_DEFAULT, |ui, v| {
            ui.add(egui::Slider::new(v, crate::slider_range::STAT_BUMP_HEIGHT).suffix(" px"))
        });
    }

    /// The Smooth method's gloss (coloring plan E5): which statistic sets how strong the relief
    /// light's highlight is, and while one is, how much. Grayed out, saying why, while no highlight
    /// is drawn (the relief light, its slope from the distance and a highlight above 0).
    fn stat_gloss_rows(&mut self, ui: &mut egui::Ui) {
        use fractadyne_core::coloring::BandTexture;
        let label = |t: BandTexture| match t {
            BandTexture::None => tr!(panel_band_texture_none),
            BandTexture::Stripe => tr!(color_method_stripe),
            BandTexture::Triangle => tr!(color_method_triangle),
        };
        let e = &self.effects;
        let drawn = self.caps_now().distance_estimate
            && e.light
            && e.light_steep
            && e.light_highlight > 0.0;
        let r = ui
            .add_enabled_ui(drawn, |ui| {
                labelled(ui, &tr!(panel_stat_gloss), |ui| {
                    egui::ComboBox::from_id_salt("panel_stat_gloss")
                        .selected_text(label(self.coloring.stat_gloss))
                        .show_ui(ui, |ui| {
                            for t in BandTexture::ALL {
                                ui.selectable_value(&mut self.coloring.stat_gloss, t, label(t));
                            }
                        })
                        .response
                        .on_hover_text(tr!(panel_stat_gloss_hover));
                })
            })
            .response
            .on_disabled_hover_text(tr!(panel_stat_gloss_off));
        self.reveal_mark(ui, id::panel_stat_gloss, &r);
        if self.coloring.stat_gloss == BandTexture::None {
            return;
        }
        let r = ui
            .add_enabled_ui(drawn, |ui| {
                labelled(ui, &tr!(panel_stat_gloss_amount), |ui| {
                    ui.add(egui::Slider::new(&mut self.coloring.stat_gloss_amount, crate::slider_range::STAT_GLOSS_AMOUNT))
                })
            })
            .inner;
        if slider_double_clicked(&r) {
            self.coloring.stat_gloss_amount = fractadyne_core::coloring::GLOSS_AMOUNT_DEFAULT;
        }
        r.on_hover_text(format!("{}\n\n{}", tr!(panel_stat_gloss_amount_hover), tr!(panel_double_click_reset)))
            .on_disabled_hover_text(tr!(panel_stat_gloss_off));
    }

    /// The angle colorings (coloring plan D1), over any method of a family whose orbits have a final
    /// angle: Angle phase, and Binary decomposition with its strength while it is on.
    fn angle_rows(&mut self, ui: &mut egui::Ui) {
        let r = labelled(ui, &tr!(panel_angle_phase), |ui| {
            ui.add(egui::Slider::new(&mut self.coloring.angle_phase, crate::slider_range::ANGLE_PHASE))
        });
        if self.dialogs.uitest_angle_scroll {
            r.scroll_to_me(Some(egui::Align::Center));
        }
        self.reveal_mark(ui, id::panel_angle_phase, &r);
        if ui.clip_rect().contains_rect(r.rect) {
            let track = egui::vec2(ui.spacing().slider_width, r.rect.height());
            self.perf.layout.angle_track = Some(egui::Rect::from_min_size(r.rect.min, track));
        }
        if slider_double_clicked(&r) {
            self.coloring.angle_phase = 0.0;
        }
        r.on_hover_text(format!("{}\n\n{}", tr!(panel_angle_phase_hover), tr!(panel_double_click_reset)));
        // ⭐Angle phase is added to whichever method is chosen, and its cells can swamp it: at -1.5
        // most methods look alike, and a switch looked as if it left Decomposition's picture behind
        // (user, 2026-11-29). Said here while it is on; a click sets it to 0.
        // ⛔**UNDER the slider, never above it** (user, 2026-12-09). Under Method, the line appeared
        // as a drag of the slider left 0, moved the slider down a row mid-drag, and the drag stopped
        // there: `--uitest`'s `angle-phase-drag` step ended at 0.1, not 2.8, and passes with the line
        // here, where it moves only the rows below the slider. (Why the drag let go was not looked
        // into.)
        if self.coloring.angle_phase != 0.0 {
            let accent = ui.visuals().selection.stroke.color;
            let line = egui::Label::new(
                egui::RichText::new(tr!(panel_method_angle_phase))
                    .small()
                    .color(accent),
            )
            .truncate()
            .sense(egui::Sense::click());
            let r = ui.add(line);
            self.perf.layout.phase_note = ui.clip_rect().contains_rect(r.rect).then_some(r.rect);
            if r.on_hover_text(tr!(panel_method_angle_phase_hover))
                .clicked()
            {
                self.coloring.angle_phase = 0.0;
            }
        }
        let r = ui
            .checkbox(
                &mut self.coloring.binary_decomposition,
                tr!(panel_binary_decomposition),
            )
            .on_hover_text(tr!(panel_binary_decomposition_hover));
        self.reveal_mark(ui, id::panel_binary_decomposition, &r);
        if self.coloring.binary_decomposition {
            reset_row(ui, &tr!(panel_binary_decomposition_strength), id::panel_binary_decomposition_strength_hover, &mut self.coloring.binary_strength, fractadyne_core::coloring::BINARY_STRENGTH_DEFAULT, |ui, v| {
                ui.add(egui::Slider::new(v, crate::slider_range::BINARY_STRENGTH))
            });
        }
    }

    /// The trap's tail (F4 part 5), the method's trap and the inside's alike: Tail only, and its
    /// length while it is on. Under the trap's shape, wherever that is drawn.
    fn trap_tail_rows(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.coloring.trap_tail, tr!(panel_trap_tail)).on_hover_text(tr!(panel_trap_tail_hover));
        if self.coloring.trap_tail {
            reset_row(ui, &tr!(panel_tail_length), id::panel_trap_tail_length_hover, &mut self.coloring.trap_tail_len, fractadyne_state::ColoringSpec::default().trap_tail_len, |ui, v| {
                ui.add(
                    egui::Slider::new(v, crate::slider_range::TRAP_TAIL_PANEL)
                        .logarithmic(true)
                        .suffix(format!(" {}", tr!(panel_tail_length_unit)))
                        .custom_formatter(|n, _| crate::grouped_count(n))
                        .custom_parser(crate::parse_grouped_number),
                )
            });
        }
        if self.trap_fit_offered() {
            self.trap_fit_row(ui);
        }
    }

    /// "Fit to view" (`crate::trap_fit`): its button, or Cancel and how far it has come. There
    /// whether the tail is on or off, since it can turn it either way.
    fn trap_fit_row(&mut self, ui: &mut egui::Ui) {
        if !self.trap_fit.busy() {
            if ui.button(tr!(panel_trap_fit)).on_hover_text(tr!(panel_trap_fit_hover)).clicked() {
                self.ask_trap_fit();
            }
            return;
        }
        let total = crate::trap_fit::TAILS.len() as u32;
        let status = match self.trap_fit.progress() {
            Some((0, n)) => tr!(panel_trap_fit_trying, number = (n + 1).min(total), total = total),
            Some((_, n)) => tr!(panel_trap_fit_larger, number = (n + 1).min(total), total = total),
            None => tr!(panel_trap_fit_waiting),
        };
        ui.horizontal(|ui| {
            if ui.button(tr!(dlg_cancel)).clicked() {
                self.trap_fit.stop();
            }
            ui.add(egui::Label::new(egui::RichText::new(status).weak()).truncate());
        });
    }

    /// The trap method's inside, when the trap colors it: a trap of its own, or the method's (the
    /// default). Its own has the same placement rows as the method's.
    fn inside_trap_rows(&mut self, ui: &mut egui::Ui) {
        let same = tr!(panel_inside_trap_same);
        let before = self.coloring.interior_trap;
        labelled(ui, &tr!(panel_inside_trap), |ui| {
            egui::ComboBox::from_id_salt("panel_inside_trap")
                .selected_text(self.coloring.interior_trap.map_or(same.clone(), |t| t.label()))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.coloring.interior_trap, None, same.as_str());
                    for t in TrapType::ALL {
                        ui.selectable_value(&mut self.coloring.interior_trap, Some(t), t.label());
                    }
                })
                .response
                .on_hover_text(tr!(panel_inside_trap_hover));
            if self.dialogs.uitest_inside_trap_scroll {
                ui.scroll_to_cursor(Some(egui::Align::Min));
            }
        });
        if self.coloring.interior_trap != before && self.coloring.interior_trap == Some(TrapType::Outline) {
            let ctx = ui.ctx().clone();
            if self.trap_outline_picked(&ctx, TrapType::Outline, TrapType::Point) != TrapType::Outline {
                self.coloring.interior_trap = before;
            }
        }
        if let Some(shape) = self.coloring.interior_trap {
            if shape == TrapType::Outline {
                self.trap_outline_row(ui);
            }
            trap_place_rows(
                ui,
                shape,
                &mut self.coloring.interior_trap_place,
                &mut self.coloring.trap_phase_anim,
                &mut self.anim.trap_phase_speed,
            );
            self.trap_on_cycle_button(ui, true);
        }
    }

    /// Place on the cycle (F4 part 2): onto the attracting cycle at the view's center, the next point
    /// each press; `inside`, the inside's own trap.
    fn trap_on_cycle_button(&mut self, ui: &mut egui::Ui, inside: bool) {
        if ui.button(tr!(panel_trap_on_cycle)).on_hover_text(tr!(panel_trap_on_cycle_hover)).clicked() {
            let placed = self.place_trap_on_cycle_for(inside);
            let msg = self.trap_cycle_message(placed);
            let ctx = ui.ctx().clone();
            self.set_toast(msg, &ctx);
        }
    }

    /// The panel's Brightness, Contrast and Saturation rows (`fractadyne_color::adjust`).
    fn palette_adjust_rows(&mut self, ui: &mut egui::Ui) {
        use fractadyne_color::adjust::PaletteAdjust;
        let neutral = PaletteAdjust::NEUTRAL;
        let adj = &mut self.coloring.palette_adjust;
        let rows: [(Msg, String, &mut f32, std::ops::RangeInclusive<f32>, f32); 3] = [
            (
                id::panel_palette_brightness,
                tr!(panel_palette_brightness_hover),
                &mut adj.brightness,
                crate::slider_range::PALETTE_BRIGHTNESS,
                neutral.brightness,
            ),
            (
                id::panel_palette_contrast,
                tr!(panel_palette_contrast_hover),
                &mut adj.contrast,
                crate::slider_range::PALETTE_CONTRAST,
                neutral.contrast,
            ),
            (
                id::panel_palette_saturation,
                tr!(panel_palette_saturation_hover),
                &mut adj.saturation,
                crate::slider_range::PALETTE_SATURATION,
                neutral.saturation,
            ),
        ];
        // Ringed after the loop, which holds the palette's adjustment.
        let mut marks = Vec::with_capacity(3);
        for (mark, hover, value, range, reset) in rows {
            let r = labelled(ui, &crate::i18n::text(mark), |ui| {
                ui.add(egui::Slider::new(value, range))
            });
            if slider_double_clicked(&r) {
                *value = reset;
            }
            marks.push((mark, r.clone()));
            r.on_hover_text(hover);
        }
        for (mark, r) in marks {
            self.reveal_mark(ui, mark, &r);
        }
    }
}

/// A trap's placement rows (F4): its center, and the turn only for a shape that turns and the size
/// only for one that has a size (`TrapSpec::turns`, `sized`), so no row does nothing. Double-click
/// puts a slider back. `phase_anim` and `phase_speed` are the phase's animation and its speed, one
/// pair for the method's trap and the inside's.
fn trap_place_rows(
    ui: &mut egui::Ui,
    shape: TrapType,
    place: &mut TrapPlace,
    phase_anim: &mut bool,
    phase_speed: &mut f32,
) {
    let reset = TrapPlace::DEFAULT;
    let spec = shape.spec();
    let center_hover = format!("{}\n\n{}", tr!(panel_trap_center_hover), tr!(panel_double_click_reset));
    let [cx, cy] = &mut place.center;
    for (label, value, d) in [
        (tr!(panel_trap_center_x), cx, reset.center[0]),
        (tr!(panel_trap_center_y), cy, reset.center[1]),
    ] {
        let r = labelled(ui, &label, |ui| {
            ui.add(kept_slider(value, crate::slider_range::TRAP_CENTER, 3))
        });
        if slider_double_clicked(&r) {
            *value = d;
        }
        r.on_hover_text(&center_hover);
    }
    // The point the shape turns around, an offset from its center (user 2026-12-08): every shape.
    let pivot_hover = format!(
        "{}\n\n{}",
        tr!(panel_trap_pivot_hover),
        tr!(panel_double_click_reset)
    );
    let [px, py] = &mut place.pivot;
    for (label, value) in [(tr!(panel_trap_pivot_x), px), (tr!(panel_trap_pivot_y), py)] {
        let r = labelled(ui, &label, |ui| {
            ui.add(kept_slider(value, crate::slider_range::TRAP_PIVOT, 3))
        });
        if slider_double_clicked(&r) {
            *value = 0.0;
        }
        r.on_hover_text(&pivot_hover);
    }
    if place.turns(shape) {
        reset_row(ui, &tr!(panel_trap_rotation), id::panel_trap_rotation_hover, &mut place.rotation, reset.rotation, |ui, v| {
            ui.add(
                kept_slider(v, crate::slider_range::TRAP_ROTATION, 1).suffix("°"),
            )
        });
    }
    if spec.sized {
        reset_row(ui, &tr!(panel_trap_size), id::panel_trap_size_hover, &mut place.size, reset.size, |ui, v| {
            ui.add(egui::Slider::new(v, crate::slider_range::TRAP_SIZE).logarithmic(true))
        });
    }
    // The square wave's harmonics (user 2026-11-25).
    if spec.harmonic {
        reset_row(ui, &tr!(panel_trap_harmonics), id::panel_trap_harmonics_hover, &mut place.harmonics, reset.harmonics, |ui, v| {
            ui.add(egui::Slider::new(v, crate::slider_range::TRAP_HARMONICS))
        });
    }
    // The sine wave's overlaid harmonics (user 2026-11-25).
    if spec.overlaid {
        reset_row(ui, &tr!(panel_trap_harmonics), id::panel_trap_sine_harmonics_hover, &mut place.sine_harmonics, reset.sine_harmonics, |ui, v| {
            ui.add(egui::Slider::new(v, crate::slider_range::TRAP_HARMONICS))
        });
    }
    // The ripples' rings (coloring plan §12).
    if shape == fractadyne_core::coloring::TrapType::Ripples {
        reset_row(ui, &tr!(panel_trap_rings), id::panel_trap_rings_hover, &mut place.waves.rings, reset.waves.rings, |ui, v| {
            ui.add(egui::Slider::new(
                v,
                crate::slider_range::TRAP_RINGS,
            ))
        });
    }
    // The vibrating ring's wave, lobes and amplitude (coloring plan §12).
    if shape == fractadyne_core::coloring::TrapType::RingWave {
        use fractadyne_core::coloring::RingWave;
        let w = &mut place.waves;
        let r = labelled(ui, &tr!(panel_trap_wave), |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut w.wave,
                    RingWave::Standing,
                    tr!(panel_trap_wave_standing),
                ) | ui.selectable_value(
                    &mut w.wave,
                    RingWave::Running,
                    tr!(panel_trap_wave_running),
                )
            })
            .inner
        });
        r.on_hover_text(tr!(panel_trap_wave_hover));
        reset_row(ui, &tr!(panel_trap_lobes), id::panel_trap_lobes_hover, &mut w.lobes, reset.waves.lobes, |ui, v| {
            ui.add(egui::Slider::new(
                v,
                crate::slider_range::TRAP_LOBES,
            ))
        });
        reset_row(ui, &tr!(panel_trap_amplitude), id::panel_trap_amplitude_hover, &mut w.amplitude, reset.waves.amplitude, |ui, v| {
            ui.add(kept_slider(
                v,
                crate::slider_range::TRAP_AMPLITUDE,
                2,
            ))
        });
    }
    // The vibrating polygon's sides, edge mode, edges' motion and amplitude (coloring plan §12).
    if shape == fractadyne_core::coloring::TrapType::PolygonWave {
        use fractadyne_core::coloring::EdgeMotion;
        let w = &mut place.waves;
        reset_row(ui, &tr!(panel_trap_sides), id::panel_trap_sides_hover, &mut w.sides, reset.waves.sides, |ui, v| {
            ui.add(egui::Slider::new(
                v,
                crate::slider_range::TRAP_SIDES,
            ))
        });
        reset_row(ui, &tr!(panel_trap_edge_mode), id::panel_trap_edge_mode_hover, &mut w.edge_mode, reset.waves.edge_mode, |ui, v| {
            ui.add(egui::Slider::new(
                v,
                crate::slider_range::TRAP_EDGE_MODE,
            ))
        });
        // Alternately needs even sides; with odd ones it is grayed out, and its reason is said under it
        // (⛔egui shows no hover text on a disabled widget).
        let even = w.sides.is_multiple_of(2);
        let r = labelled(ui, &tr!(panel_trap_edges), |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut r = ui.selectable_value(
                    &mut w.edges,
                    EdgeMotion::Together,
                    tr!(panel_trap_edges_together),
                );
                let alt = ui.add_enabled(
                    even,
                    egui::SelectableLabel::new(
                        w.edges == EdgeMotion::Alternate,
                        tr!(panel_trap_edges_alternate),
                    ),
                );
                if alt.clicked() {
                    w.edges = EdgeMotion::Alternate;
                }
                r |= alt;
                r |= ui.selectable_value(
                    &mut w.edges,
                    EdgeMotion::InTurn,
                    tr!(panel_trap_edges_in_turn),
                );
                r
            })
            .inner
        });
        r.on_hover_text(tr!(panel_trap_edges_hover));
        if !even {
            value_note(ui, tr!(panel_trap_edges_alternate_odd));
        }
        let top = fractadyne_core::coloring::polygon_amplitude_max(w.sides);
        reset_row(ui, &tr!(panel_trap_amplitude), id::panel_trap_amplitude_polygon_hover, &mut w.amplitude, reset.waves.amplitude.min(top), |ui, v| {
            ui.add(kept_slider(v, 0.0..=top, 2))
        });
    }
    // The drum (coloring plan §12): round or square; the round drum's mode (m, n), its diameters and its
    // circles, or the square plate's m and n, kept apart; then either's second mode, kept apart from the
    // first.
    if shape == fractadyne_core::coloring::TrapType::Drum {
        drum_rows(ui, &mut place.waves, reset.waves.mode, shape);
    }
    // A wave's phase, and its animation at its own Speed (user 2026-11-25; the palette's until stage
    // B5); every other shape that turns takes one too, which turns it (user 2026-12-08;
    // `TrapSpec::period`).
    if place.takes_phase(shape) {
        let r = labelled(ui, &tr!(panel_trap_phase), |ui| {
            ui.add(kept_slider(&mut place.phase, crate::slider_range::TRAP_PHASE, 1).suffix("°"))
        });
        if slider_double_clicked(&r) {
            place.phase = reset.phase;
        }
        // A running ring's phase turns it, as a shape's that turns does (`TrapType::phase_rule`).
        let what = if shape.phase_rule(place.waves).0 {
            tr!(panel_trap_phase_hover)
        } else if place.has_pivot() {
            tr!(panel_trap_phase_pivot_hover)
        } else {
            tr!(panel_trap_phase_turn_hover)
        };
        r.on_hover_text(format!("{}\n\n{}", what, tr!(panel_double_click_reset)));
        labelled(ui, "", |ui| {
            ui.checkbox(phase_anim, tr!(panel_trap_phase_animate)).on_hover_text(tr!(panel_trap_phase_animate_hover))
        });
        let r = labelled(ui, &tr!(panel_trap_phase_speed), |ui| {
            ui.add_enabled(*phase_anim, speed_slider(phase_speed))
        });
        if slider_double_clicked(&r) {
            *phase_speed = ANIM_SPEED_DEFAULT;
        }
        let hover = format!("{}\n\n{}", tr!(panel_trap_phase_speed_hover), tr!(panel_double_click_reset));
        r.on_hover_text(&hover).on_disabled_hover_text(hover);
    }
}

/// An animation's speed in cycles per second (stage B5): the palette's, the relief light's turn, the
/// distance glow's bands, a trap's phase. The range a saved session is held to
/// (`session_sanitize`).
const ANIM_SPEED: std::ops::RangeInclusive<f32> = 0.01..=2.0;
// Where a double-click puts an animation's speed back.
use fractadyne_state::ANIM_SPEED_DEFAULT;

/// An animation's Speed slider ([`ANIM_SPEED`], logarithmic: a slow turn is as easy to set as a fast
/// one).
fn speed_slider(speed: &mut f32) -> egui::Slider<'_> {
    egui::Slider::new(speed, ANIM_SPEED).suffix("/s").logarithmic(true)
}

/// A note in the value column, wrapped to it as a block (⛔a plain label in [`labelled`]'s row does not
/// wrap, so a long one widens the whole panel; in a wrapped row its second line runs back under the
/// widgets before it, which the UI walk's text check reads as drawn over them).
fn value_note(ui: &mut egui::Ui, text: String) {
    labelled(ui, "", |ui| ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap()));
}

/// A drum mode's two rows, its m and its n in `ranges`, each put back to `reset`'s by a double-click
/// (coloring plan §12).
fn mode_pair(
    ui: &mut egui::Ui,
    mode: &mut [u32; 2],
    reset: [u32; 2],
    labels: [String; 2],
    hovers: [String; 2],
    ranges: [std::ops::RangeInclusive<u32>; 2],
) {
    for (k, ((label, hover), range)) in labels.into_iter().zip(hovers).zip(ranges).enumerate() {
        let r = labelled(ui, &label, |ui| {
            ui.add(egui::Slider::new(&mut mode[k], range))
        });
        if slider_double_clicked(&r) {
            mode[k] = reset[k];
        }
        r.on_hover_text(format!("{}\n\n{}", hover, tr!(panel_double_click_reset)));
    }
}

/// The drum's rows (coloring plan §12): Round or Square; the round drum's diameters and circles, or
/// the square plate's m and n; then a second mode, either drum's. A pair the drum cannot draw is
/// refused (the plate's m = n is still everywhere; a second mode equal to the first, or on the plate
/// its swap, goes still at one phase of the blend), and the reason said beside it for two seconds
/// (⛔egui shows no hover text on a disabled widget, and a refused value has nothing to hover).
fn drum_rows(
    ui: &mut egui::Ui,
    w: &mut fractadyne_core::coloring::TrapWaves,
    reset: [u32; 2],
    shape: fractadyne_core::coloring::TrapType,
) {
    use crate::slider_range::{TRAP_DRUM_M, TRAP_DRUM_N, TRAP_PLATE_MODE};
    use fractadyne_core::coloring::{
        second_mode, DrumShape, DRUM_MODE2_DEFAULT, DRUM_PAIRS, PLATE_MODE2_DEFAULT, PLATE_PAIRS,
    };
    let was = w.drum;
    let r = labelled(ui, &tr!(panel_trap_drum_shape), |ui| {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut w.drum, DrumShape::Round, tr!(panel_trap_drum_round))
                | ui.selectable_value(&mut w.drum, DrumShape::Square, tr!(panel_trap_drum_square))
        })
        .inner
    });
    r.on_hover_text(tr!(panel_trap_drum_shape_hover));
    // The modes carried across are held to the new outline's ranges and kept apart; the other shapes'
    // settings beside them stay as they are.
    if w.drum != was {
        let c = w.for_shape(shape);
        w.mode = c.mode;
        w.mode2 = c.mode2;
    }
    let square = w.drum == DrumShape::Square;
    let clash = |first: [u32; 2], second: [u32; 2]| {
        second == first || (square && second == [first[1], first[0]])
    };
    let refused_id = ui.id().with("drum-mode-refused");
    let now = ui.input(|i| i.time);
    let mut refused: Option<String> = None;
    let before = w.mode;
    if square {
        let labels = [tr!(panel_trap_plate_m), tr!(panel_trap_plate_n)];
        let hovers = [tr!(panel_trap_plate_m_hover), tr!(panel_trap_plate_n_hover)];
        mode_pair(
            ui,
            &mut w.mode,
            reset,
            labels,
            hovers,
            [TRAP_PLATE_MODE, TRAP_PLATE_MODE],
        );
        if w.mode[0] == w.mode[1] {
            w.mode = before;
            refused = Some(tr!(panel_trap_plate_same));
        }
    } else {
        let labels = [tr!(panel_trap_drum_m), tr!(panel_trap_drum_n)];
        let hovers = [tr!(panel_trap_drum_m_hover), tr!(panel_trap_drum_n_hover)];
        mode_pair(
            ui,
            &mut w.mode,
            reset,
            labels,
            hovers,
            [TRAP_DRUM_M, TRAP_DRUM_N],
        );
    }
    if w.mode2.is_some_and(|m2| clash(w.mode, m2)) {
        w.mode = before;
        refused = Some(tr!(panel_trap_mode2_same));
    }
    let mut on = w.mode2.is_some();
    let pairs = if square { PLATE_PAIRS } else { DRUM_PAIRS };
    let mut picked = None;
    // Wrapped: where the checkbox and the menu do not fit side by side the menu goes under it (⛔in one
    // row they widened the whole panel, 304 to 325 px in English).
    let r = labelled(ui, "", |ui| {
        ui.horizontal_wrapped(|ui| {
            let r = ui.checkbox(&mut on, tr!(panel_trap_mode2));
            // The suggested pairs: each sets both modes and turns the second on.
            ui.menu_button(tr!(panel_trap_drum_suggest), |ui| {
                for (a, b) in pairs {
                    if ui
                        .button(format!("({}, {}) + ({}, {})", a[0], a[1], b[0], b[1]))
                        .clicked()
                    {
                        picked = Some((a, b));
                        ui.close_menu();
                    }
                }
            })
            .response
            .on_hover_text(tr!(panel_trap_drum_suggest_hover));
            r
        })
        .inner
    });
    r.on_hover_text(tr!(panel_trap_mode2_hover));
    if let Some((a, b)) = picked {
        w.mode = a;
        w.mode2 = Some(b);
        on = true;
    }
    let default2 = if square {
        PLATE_MODE2_DEFAULT
    } else {
        DRUM_MODE2_DEFAULT
    };
    if on != w.mode2.is_some() {
        w.mode2 = on.then(|| second_mode(w.drum, w.mode, default2));
    }
    if let Some(mut second) = w.mode2 {
        let before = second;
        let hover = tr!(panel_trap_mode2_hover);
        let labels = [tr!(panel_trap_mode2_m), tr!(panel_trap_mode2_n)];
        let ranges = if square {
            [TRAP_PLATE_MODE, TRAP_PLATE_MODE]
        } else {
            [TRAP_DRUM_M, TRAP_DRUM_N]
        };
        mode_pair(
            ui,
            &mut second,
            default2,
            labels,
            [hover.clone(), hover],
            ranges,
        );
        if square && second[0] == second[1] {
            second = before;
            refused = Some(tr!(panel_trap_plate_same));
        } else if clash(w.mode, second) {
            second = before;
            refused = Some(tr!(panel_trap_mode2_same));
        }
        w.mode2 = Some(second);
    }
    if let Some(why) = refused {
        ui.ctx().data_mut(|d| d.insert_temp(refused_id, (now, why)));
    }
    // The reason stays two seconds after a refusal.
    let last: Option<(f64, String)> = ui.ctx().data(|d| d.get_temp(refused_id));
    if let Some((t, why)) = last.filter(|(t, _)| now - t < 2.0) {
        value_note(ui, why);
        crate::diag::repaint_after(
            ui.ctx(),
            std::time::Duration::from_secs_f64((2.0 - (now - t)).max(0.05)),
        );
    }
}

/// A palette map curve's name (C2).
pub(crate) fn transfer_label(t: fractadyne_core::coloring::Transfer) -> String {
    match t {
        fractadyne_core::coloring::Transfer::Linear => tr!(transfer_linear),
        fractadyne_core::coloring::Transfer::Sqrt => tr!(transfer_sqrt),
        fractadyne_core::coloring::Transfer::Cbrt => tr!(transfer_cbrt),
        fractadyne_core::coloring::Transfer::Root4 => tr!(transfer_root4),
        fractadyne_core::coloring::Transfer::Log => tr!(transfer_log),
        fractadyne_core::coloring::Transfer::LogLog => tr!(transfer_loglog),
        fractadyne_core::coloring::Transfer::Square => tr!(transfer_square),
    }
}

/// A wrap's name (C2).
pub(crate) fn wrap_label(w: fractadyne_core::coloring::Wrap) -> String {
    match w {
        fractadyne_core::coloring::Wrap::Repeat => tr!(wrap_repeat),
        fractadyne_core::coloring::Wrap::Mirror => tr!(wrap_mirror),
        fractadyne_core::coloring::Wrap::Clamp => tr!(wrap_clamp),
    }
}

/// An edge shading curve's name (C3).
pub(crate) fn edge_curve_label(c: fractadyne_core::coloring::EdgeCurve) -> String {
    use fractadyne_core::coloring::EdgeCurve as E;
    match c {
        E::Linear => tr!(edge_curve_linear),
        E::Sqrt => tr!(edge_curve_sqrt),
        E::Square => tr!(edge_curve_square),
        E::Smooth => tr!(edge_curve_smooth),
        E::Hard => tr!(edge_curve_hard),
    }
}

/// A labelled slider row that resets to `default` on a double-click, with the hover text that says
/// so: the row the panel draws some sixty times (hygiene stage 4b, UI-03). `add` builds the widget
/// over the value (`egui::Slider::new(v, range)`, `kept_slider(v, ..)`); the row's label and hover
/// are the panel's messages. The hover text is built only while the row is hovered (UI-04: it was
/// formatted every frame for every row, two catalog lookups each).
pub(crate) fn reset_row<T: Copy>(
    ui: &mut egui::Ui,
    label: &str,
    hover: crate::i18n::Msg,
    value: &mut T,
    default: T,
    add: impl FnOnce(&mut egui::Ui, &mut T) -> egui::Response,
) -> egui::Response {
    let r = labelled(ui, label, |ui| add(ui, value));
    if slider_double_clicked(&r) {
        *value = default;
    }
    r.on_hover_ui(|ui| {
        // As `on_hover_text` lays a tooltip out (egui 0.31: the width cap, then a label).
        ui.set_max_width(ui.spacing().tooltip_width);
        ui.label(format!("{}\n\n{}", crate::i18n::text(hover), tr!(panel_double_click_reset)));
    })
}

/// Whether `r`, a slider's response, was double-clicked: on its value box, or on its handle or track.
/// ⚠egui's slider senses only DRAGS on the track (`Sense::drag()`, egui 0.31 `slider.rs`), so
/// `Response::double_clicked` saw a double-click on the value box alone and the handle did nothing
/// (user, 2026-11-20). A double-click of the button with the pointer over the slider counts too.
/// ⚠So does a TRIPLE: egui counts a third click within 0.6 s of the first, so a double-click soon
/// after a click on the slider (setting it, then resetting it) is a triple to egui, and was missed
/// (the uitest's `slider-double-click-reset`, 0.58 s after its control's click). A triple-click
/// means nothing else on a slider.
/// ⚠And egui counts clicks by time alone, WHEREVER they land: one click on a slider within 0.6 s of
/// a double-click on another (or on the light dial) was a triple, and reset it (2026-11-22). So both
/// of the last two clicks must have landed on this slider ([`note_clicks`]).
pub(crate) fn slider_double_clicked(r: &egui::Response) -> bool {
    // Every pass, whatever this one holds: the click before a double-click is noted in its own.
    note_clicks(&r.ctx);
    let b = egui::PointerButton::Primary;
    let multi = r.double_clicked()
        || (r.hovered()
            && r.ctx.input(|i| {
                i.pointer.button_double_clicked(b) || i.pointer.button_triple_clicked(b)
            }));
    multi && last_two_clicks_in(&r.ctx, r.interact_rect)
}

/// Where the primary button's last two clicks landed, newest first, and the pass they were last
/// brought up to date in ([`note_clicks`]).
#[derive(Clone, Copy, Default)]
struct RecentClicks {
    pass: Option<u64>,
    at: [Option<egui::Pos2>; 2],
}

fn recent_clicks_id() -> egui::Id {
    egui::Id::new("fd-recent-clicks")
}

/// Records where this pass's clicks of the primary button landed, once a pass, whoever asks first.
/// The app asks at the start of every frame (`update`), so a click on any widget counts as the one
/// before, and [`slider_double_clicked`] asks again for a context the app does not drive (tests).
/// A release is a click when egui says this pass had one; a drag's release is not.
pub(crate) fn note_clicks(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    let mut rc: RecentClicks = ctx
        .data(|d| d.get_temp(recent_clicks_id()))
        .unwrap_or_default();
    if rc.pass == Some(pass) {
        return;
    }
    rc.pass = Some(pass);
    let b = egui::PointerButton::Primary;
    ctx.input(|i| {
        if !i.pointer.button_clicked(b) {
            return;
        }
        for e in &i.events {
            if let egui::Event::PointerButton {
                pos,
                button,
                pressed: false,
                ..
            } = e
            {
                if *button == b {
                    rc.at = [Some(*pos), rc.at[0]];
                }
            }
        }
    });
    ctx.data_mut(|d| d.insert_temp(recent_clicks_id(), rc));
}

/// Did the primary button's last two clicks both land in `rect`?
fn last_two_clicks_in(ctx: &egui::Context, rect: egui::Rect) -> bool {
    let rc: RecentClicks = ctx
        .data(|d| d.get_temp(recent_clicks_id()))
        .unwrap_or_default();
    rc.at.iter().all(|p| p.is_some_and(|p| rect.contains(p)))
}

/// The light's direction as a picture (user, 2026-11-22: "2.2 rad is hard for most people to
/// read"): a dial at the start of the Light angle row, a sun on its rim where the light comes from
/// and an arrow from it across the dial the way the light shines.
/// ⭐The angle turns counterclockwise from the right, up a quarter turn, ON SCREEN: measured
/// 2026-11-22 on the overview, the light at 0 left the right half at 0.84 of its unlit shade and
/// the left at 0.34; at π/2 the top half at 0.88 and the bottom at 0.31. A screen point's y grows
/// DOWN, hence the minus in [`dial_point`] and [`dial_angle_at`].
/// A press or a drag on it points the light at the pointer (on round, past the dial's edge); a
/// double-click puts `reset` back, as the row's slider does. `angle` and `reset` are in degrees,
/// as the row shows them (user, 2026-11-28); the dial's geometry works in radians.
pub(crate) fn light_dial(ui: &mut egui::Ui, angle: &mut f32, reset: f32) -> egui::Response {
    let side = ui.spacing().interact_size.y;
    let (rect, mut r) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click_and_drag());
    let c = rect.center();
    if r.is_pointer_button_down_on() {
        if let Some(a) = r.interact_pointer_pos().and_then(|p| dial_angle_at(c, p)).map(f32::to_degrees) {
            if a != *angle {
                *angle = a;
                r.mark_changed();
            }
        }
    }
    // After the press above, which a double-click's second press is too: the reset wins.
    if slider_double_clicked(&r) && *angle != reset {
        *angle = reset;
        r.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let w = ui.style().interact(&r);
        let ring = if w.bg_stroke.width > 0.0 { w.bg_stroke } else { ui.visuals().widgets.noninteractive.bg_stroke };
        let painter = ui.painter();
        let rad = side * 0.5 - 0.5;
        painter.circle(c, rad, ui.visuals().extreme_bg_color, ring);
        let ink = egui::Stroke::new(1.5_f32, w.fg_stroke.color);
        let sun = dial_point(c, rad - 3.0, angle.to_radians());
        let tip = dial_point(c, rad - 1.5, angle.to_radians() + std::f32::consts::PI);
        painter.line_segment([sun, tip], ink);
        // The arrowhead: two strokes back from the tip, about 35 degrees either side of the shaft.
        let back = (sun - tip).normalized() * (side * 0.25);
        for turn in [-0.6f32, 0.6] {
            let (s, co) = turn.sin_cos();
            painter.line_segment([tip, tip + egui::vec2(back.x * co - back.y * s, back.x * s + back.y * co)], ink);
        }
        painter.circle(sun, 2.75, DIAL_SUN, egui::Stroke::new(1.0_f32, w.fg_stroke.color));
    }
    r
}

/// The view's rotation as a picture (design/view-rotation.md R4): a dial whose needle points where
/// the picture's top now is, straight up unturned and round counterclockwise with the picture. A
/// press or a drag on it turns the view to bring the top to the pointer ([`view_turn_at`]); a
/// double-click puts it back to 0. `angle` in degrees, (-180, 180].
pub(crate) fn view_turn_dial(ui: &mut egui::Ui, angle: &mut f64) -> egui::Response {
    let side = ui.spacing().interact_size.y;
    let (rect, mut r) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click_and_drag());
    let c = rect.center();
    if r.is_pointer_button_down_on() {
        if let Some(a) = r.interact_pointer_pos().and_then(|p| view_turn_at(c, p)) {
            if a != *angle {
                *angle = a;
                r.mark_changed();
            }
        }
    }
    if slider_double_clicked(&r) && *angle != 0.0 {
        *angle = 0.0;
        r.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let w = ui.style().interact(&r);
        let ring = if w.bg_stroke.width > 0.0 { w.bg_stroke } else { ui.visuals().widgets.noninteractive.bg_stroke };
        let painter = ui.painter();
        let rad = side * 0.5 - 0.5;
        painter.circle(c, rad, ui.visuals().extreme_bg_color, ring);
        let ink = egui::Stroke::new(1.5_f32, w.fg_stroke.color);
        let up = (*angle as f32 + 90.0).to_radians();
        let tip = dial_point(c, rad - 1.5, up);
        painter.line_segment([dial_point(c, rad * 0.45, up + std::f32::consts::PI), tip], ink);
        painter.circle_filled(tip, 2.5, DIAL_SUN);
    }
    r
}

/// The rotation that brings the picture's top to the pointer `p` on a dial centered at `c`:
/// [`dial_angle_at`] less the quarter turn the top stands at unturned, in (-180, 180].
pub(crate) fn view_turn_at(c: egui::Pos2, p: egui::Pos2) -> Option<f64> {
    dial_angle_at(c, p).map(|a| fractadyne_core::wrap_rotation(f64::from(a.to_degrees()) - 90.0))
}

/// The sun on the light's dial: one warm yellow in either theme, ringed in the text's color.
const DIAL_SUN: egui::Color32 = egui::Color32::from_rgb(255, 200, 40);

/// The point `r` from `c` in the direction `angle`: radians counterclockwise from the right, on
/// screen, where a point's y grows down.
pub(crate) fn dial_point(c: egui::Pos2, r: f32, angle: f32) -> egui::Pos2 {
    c + egui::vec2(r * angle.cos(), -r * angle.sin())
}

/// The direction from `c` to `p` in [0, 2π], as [`dial_point`] turns it; `None` at `c` itself.
pub(crate) fn dial_angle_at(c: egui::Pos2, p: egui::Pos2) -> Option<f32> {
    let (dx, dy) = (p.x - c.x, c.y - p.y);
    (dx * dx + dy * dy > 1.0e-6).then(|| dy.atan2(dx).rem_euclid(std::f32::consts::TAU))
}

#[cfg(test)]
#[path = "../../tests/unit/ui/panels/light_dial_tests.rs"]
mod light_dial_tests;

#[cfg(test)]
#[path = "../../tests/unit/ui/panels/view_turn_dial_tests.rs"]
mod view_turn_dial_tests;

#[cfg(test)]
#[path = "../../tests/unit/ui/panels/slider_reset_tests.rs"]
mod slider_reset_tests;

/// A slider showing `decimals` places for a value the app also sets itself, finer than that: the
/// view's turn, the trap's center, pivot, turn and phase, the light's angle (a view file's, "Place on
/// the cycle"'s, an animation's or a tour's). ⛔Never egui's default clamping (`Always`): it writes
/// the value back EVERY FRAME, rounded to the decimals shown, whether or not anyone touched the
/// slider (egui 0.31 `Slider::add_contents` → `set_value` → `round_to_decimals`). A view turned
/// -126.7° then "turned" every frame (`wrap_rotation` gives -126.69999999999999 back), stayed
/// interacting and held a black frame (2026-12-09); a trap center lost its digits past the third.
/// `Edits` clamps and rounds only what the user enters.
pub(crate) fn kept_slider<'a, N: egui::emath::Numeric>(
    value: &'a mut N,
    range: std::ops::RangeInclusive<N>,
    decimals: usize,
) -> egui::Slider<'a> {
    egui::Slider::new(value, range)
        .fixed_decimals(decimals)
        .clamping(egui::SliderClamping::Edits)
}

#[cfg(test)]
#[path = "../../tests/unit/ui/panels/kept_slider_tests.rs"]
mod kept_slider_tests;

/// Whether the live view fits the palette to the picture's own values under `method`
/// (`live_norm_window`), given "Normalize deep colors" (or `--normalize`) and "Always fit range":
/// Smooth under either, the orbit trap under the second alone, the orbit's shape always (coloring
/// plan F3), no other method.
fn palette_fitted(method: ColorMethod, normalize: bool, fit_range: bool) -> bool {
    match method {
        ColorMethod::Smooth => normalize || fit_range,
        ColorMethod::OrbitTrap => fit_range,
        ColorMethod::OrbitShape => true,
        ColorMethod::Stripe | ColorMethod::TriangleIneq | ColorMethod::Distance | ColorMethod::Fringe | ColorMethod::Decomposition => false,
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ui/panels/palette_fitted_tests.rs"]
mod palette_fitted_tests;

pub(crate) fn labelled<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    labelled_at(ui, PANEL_LABEL_W, label, add)
}

/// `labelled` with a label column of `column` points, for a window wider than the panel (the
/// Settings window).
pub(crate) fn labelled_at<R>(
    ui: &mut egui::Ui,
    column: f32,
    label: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.horizontal(|ui| {
        // PAD to the column rather than laying the label out inside a fixed-size child: a
        // child `Ui` shrinks to its content, so the controls still began wherever each label
        // happened to end - label-first but just as ragged, which was half the point.
        // A label wider than the column simply pushes its control right; that is preferable
        // to truncating a name the user needs to read.
        let used = ui.label(label).rect.width();
        if used < column {
            ui.add_space(column - used);
        }
        add(ui)
    })
    .inner
}

impl FractadyneApp {
    /// A Life view's own colorings (design/automata.md §12) in place of the method rows: the list,
    /// each with what it shows, and the chosen one's setting (a double-click puts it back). The
    /// escape-time methods never reach a Life frame, so they are not shown for it.
    pub(crate) fn life_coloring_rows(&mut self, ui: &mut egui::Ui) {
        use fractadyne_core::life::LifeColoring as C;
        let name = |c: C| match c {
            C::State => tr!(life_coloring_state),
            C::Age => tr!(life_coloring_age),
            C::Trail => tr!(life_coloring_trail),
            C::Birth => tr!(life_coloring_birth),
            C::Neighbors => tr!(life_coloring_neighbors),
            C::Distance => tr!(life_coloring_distance),
        };
        let about = |c: C| match c {
            C::State => tr!(life_coloring_state_hover),
            C::Age => tr!(life_coloring_age_hover),
            C::Trail => tr!(life_coloring_trail_hover),
            C::Birth => tr!(life_coloring_birth_hover),
            C::Neighbors => tr!(life_coloring_neighbors_hover),
            C::Distance => tr!(life_coloring_distance_hover),
        };
        labelled(ui, &tr!(life_coloring), |ui| {
            egui::ComboBox::from_id_salt("life_coloring")
                .selected_text(name(self.life.coloring))
                .width(150.0)
                .show_ui(ui, |ui| {
                    for c in C::ALL {
                        ui.selectable_value(&mut self.life.coloring, c, name(c))
                            .on_hover_text(about(c));
                    }
                })
                .response
                .on_hover_text(format!(
                    "{}\n\n{}",
                    about(self.life.coloring),
                    tr!(life_coloring_hover)
                ));
        });
        let c = self.life.coloring;
        if let (Some((lo, hi)), Some(default)) = (c.setting_range(), c.default_setting()) {
            let (label, hover) = match c {
                C::Age => (tr!(life_coloring_span), tr!(life_coloring_span_hover)),
                C::Trail => (
                    tr!(life_coloring_trail_length),
                    tr!(life_coloring_trail_length_hover),
                ),
                C::Birth => (tr!(life_coloring_cycle), tr!(life_coloring_cycle_hover)),
                _ => (tr!(life_coloring_scale), tr!(life_coloring_scale_hover)),
            };
            let slot = c.shader_id() as usize;
            let mut v = self.life.coloring_setting();
            let r = labelled(ui, &label, |ui| {
                let s = egui::Slider::new(&mut v, lo..=hi).logarithmic(c != C::Distance);
                ui.add(if c == C::Distance {
                    s.suffix("×").max_decimals(2)
                } else {
                    s.suffix(format!(" {}", tr!(life_coloring_generations)))
                        .max_decimals(0)
                })
            });
            if slider_double_clicked(&r) {
                v = default;
            }
            r.on_hover_text(format!("{hover}\n\n{}", tr!(panel_double_click_reset)));
            self.life.coloring_settings[slot] = c.clamp_setting(v);
        }
        if c.reads_counters() && self.life.status().counters_over_budget {
            ui.label(
                egui::RichText::new(tr!(life_coloring_over_budget))
                    .small()
                    .color(ui.visuals().warn_fg_color),
            );
        }
    }

    /// The "Log color scale" checkbox, drawn identically in the Color menu and the Controls
    /// panel — one function so the two can never disagree about its state, its wording, or when
    /// it is live.
    ///
    /// ⭐**Disabled unless some normalization is active, because otherwise it does nothing at
    /// all.** `log_palette` is read only inside the normalized mapping: live, inside the
    /// `normalize_live` branch of `live_norm_cycle_offset`; offline, only by
    /// `render_export_normalized`. With both off it is a control that silently changes no pixel,
    /// which is worse than an absent one — the user concludes the feature is broken.
    ///
    /// ⚠The gate is `normalize_live || normalize`, not just the live flag: `normalize` is the
    /// EXPORT-side switch (`--normalize`), and someone who launched with it still needs this
    /// checkbox to steer their exports even with the live view un-normalized.
    /// "Always fit range" — the range-fit half of normalization, drawn identically in the panel and
    /// the Color menu so the two can never disagree, as the Scale ([`Self::scale_row`]).
    ///
    /// ⭐**Why this is a separate control and not a looser threshold.** "Normalize deep colors" is a
    /// Nyquist ALIASING guard (`mean|Δ smooth-iter| × cycle > 0.5`): on a smooth view it declines by
    /// design, because remapping a view that reads correctly only changes the picture for nothing.
    /// But people read "normalize" as "fit the palette to what is on screen", and reported it as
    /// broken when it sat there declining (2026-09-17, 2026-09-18). The threshold is calibrated
    /// against two regressions in OPPOSITE directions — flat-gray at shallow depth, and "cities at
    /// night" — so moving it to satisfy the request risks both. Asking the question outright costs
    /// one checkbox and leaves the guard alone.
    ///
    /// ⚠Indented under the line above, because it modifies it rather than standing on its own. Not
    /// grayed when normalization is off: this checkbox is itself a way to TURN normalization on.
    /// Grayed, with the reason, for a method it cannot change: it fits the escape count (Smooth) or
    /// the orbit trap's own values (`live_norm_window`). The setting is kept.
    pub(crate) fn fit_range_checkbox(&mut self, ui: &mut egui::Ui) -> egui::Response {
        let method = self.coloring.color_method;
        let fits =
            method.can(crate::Capability::NormalizedExport) || method == ColorMethod::OrbitTrap;
        ui.horizontal(|ui| {
            ui.add_space(ui.spacing().indent * 0.5);
            ui.add_enabled(
                fits,
                egui::Checkbox::new(&mut self.coloring.normalize_fit, tr!(panel_fit_range)),
            )
            .on_hover_text(tr!(panel_fit_range_hover))
            .on_disabled_hover_text(self.fit_off_reason(tr!(panel_fit_range_method_hover)))
        })
        .inner
    }

    /// The orbit overlay's switch, one definition for the Tools menu and the Overlays section
    /// (stage B9): its name and its hover text the same in both, and the command palette's.
    pub(crate) fn orbit_overlay_checkbox(&mut self, ui: &mut egui::Ui) -> egui::Response {
        ui.checkbox(&mut self.anim.show_orbits, tr!(menu_tools_orbits))
            .on_hover_text(tr!(menu_tools_orbits_hover))
    }

    /// The minimap's switch, one definition for the View menu and the Overlays section (stage B9).
    pub(crate) fn minimap_checkbox(&mut self, ui: &mut egui::Ui) -> egui::Response {
        ui.checkbox(&mut self.dialogs.minimap, tr!(menu_view_minimap))
            .on_hover_text(tr!(menu_view_minimap_hover))
    }

    /// "Normalize deep colors", drawn the same in the panel and the Color menu, each with its own
    /// `hover`. Grayed, with the reason, for a method it cannot change (user, 2026-11-29): it fits
    /// the escape count, which only Smooth colors by (`live_norm_window`, and exports and zoom videos
    /// the same). The setting is kept.
    pub(crate) fn normalize_checkbox(
        &mut self,
        ui: &mut egui::Ui,
        hover: String,
    ) -> egui::Response {
        let fits = self
            .coloring
            .color_method
            .can(crate::Capability::NormalizedExport);
        ui.add_enabled(
            fits,
            egui::Checkbox::new(&mut self.coloring.normalize_live, tr!(menu_color_normalize)),
        )
        .on_hover_text(hover)
        .on_disabled_hover_text(self.fit_off_reason(tr!(panel_normalize_method_hover)))
    }

    /// Why a fit control is grayed: the orbit's shape is fitted whatever it says (F3), else
    /// `otherwise`.
    fn fit_off_reason(&self, otherwise: String) -> String {
        if self.coloring.color_method == ColorMethod::OrbitShape {
            tr!(panel_shape_fitted_hover)
        } else {
            otherwise
        }
    }

    /// Whether the palette is fitted under the chosen method ([`palette_fitted`]), so that the
    /// Scale's curve (C2) and Equalize (C6) apply.
    fn scale_applies(&self) -> bool {
        let c = &self.coloring;
        palette_fitted(c.color_method, c.normalize_live || c.normalize, c.normalize_fit)
    }

    /// Why the Scale is grayed out, where it is.
    fn scale_off_reason(&self) -> String {
        match self.coloring.color_method {
            ColorMethod::Smooth => tr!(panel_scale_off_hover),
            ColorMethod::OrbitTrap => tr!(panel_scale_trap_off_hover),
            _ => tr!(panel_scale_method_hover),
        }
    }

    /// Scale (coloring plan C2, what "Log color scale" was): the curve the fitted palette takes the
    /// values through. A list in the panel. Grayed, with the reason, where it would change no pixel
    /// (user, 2026-11-29; measured in every method); the choice is kept.
    ///
    /// ⛔The reason goes in `on_disabled_hover_text`: egui shows `on_hover_text` only on an enabled
    /// control, so the one this had there never showed.
    pub(crate) fn scale_row(&mut self, ui: &mut egui::Ui) {
        let live = self.scale_applies();
        // INDENTED, because it is a sub-option of the checkboxes above it — the same idiom the
        // "Click to zoom" / "Factor" pair already uses in this panel. The two marks say different
        // things and both are wanted: graying says "you cannot use this right now", the indent
        // says "this belongs to the line above" — which is the half that tells you WHY, and it
        // says it before you go hunting for a tooltip.
        ui.add_enabled_ui(live, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(ui.spacing().indent * 0.5);
                ui.label(tr!(panel_scale));
                // As wide as the widest name, whichever is chosen, so the row never widens the panel.
                let font = egui::TextStyle::Button.resolve(ui.style());
                let widest = fractadyne_core::coloring::Transfer::ALL
                    .iter()
                    .map(|t| ui.fonts(|f| f.layout_no_wrap(transfer_label(*t), font.clone(), egui::Color32::WHITE).size().x))
                    .fold(0.0_f32, f32::max);
                let sp = ui.spacing();
                let box_w = widest + sp.icon_width + sp.icon_spacing + 2.0 * sp.button_padding.x;
                let r = egui::ComboBox::from_id_salt("panel_scale")
                    .width(box_w)
                    .selected_text(transfer_label(self.coloring.transfer))
                    .show_ui(ui, |ui| {
                        for t in fractadyne_core::coloring::Transfer::ALL {
                            ui.selectable_value(&mut self.coloring.transfer, t, transfer_label(t));
                        }
                    });
                let rect = r.response.rect;
                self.perf.layout.scale_box = ui.clip_rect().contains_rect(rect).then_some(rect);
                self.perf.layout.scale_open = r.inner.is_some();
                r.response.on_hover_text(tr!(panel_scale_hover)).on_disabled_hover_text(self.scale_off_reason());
            });
        });
    }

    /// Equalize (coloring plan C6): how much histogram coloring is mixed into the fitted palette, a
    /// slider indented under the Scale, drawn the same in the panel and the Color menu. Grayed where
    /// the Scale is, as it would change no pixel there either, with its own reasons (it spreads the
    /// escape count, or the trap's values: C6c).
    pub(crate) fn equalize_row(&mut self, ui: &mut egui::Ui) {
        let method = self.coloring.color_method;
        ui.add_enabled_ui(self.scale_applies(), |ui| {
            ui.horizontal(|ui| {
                ui.add_space(ui.spacing().indent * 0.5);
                ui.label(tr!(panel_equalize));
                let r = ui.add(
                    egui::Slider::new(&mut self.coloring.equalize, crate::slider_range::EQUALIZE)
                        .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                        .custom_parser(|t| t.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|v| v / 100.0)),
                );
                if slider_double_clicked(&r) {
                    self.coloring.equalize = fractadyne_state::ColoringSpec::default().equalize;
                }
                r.on_hover_text(format!("{}\n\n{}", tr!(panel_equalize_hover), tr!(panel_double_click_reset)))
                    .on_disabled_hover_text(match method {
                        ColorMethod::Smooth => tr!(panel_scale_off_hover),
                        ColorMethod::OrbitTrap => tr!(panel_equalize_trap_off_hover),
                        _ => tr!(panel_equalize_method_hover),
                    });
            });
        });
    }

    /// Right-side control panel (Coloring + Navigation sections) plus the reopen handle shown
    /// when it's hidden. No-op in fullscreen.
    /// The panel's conditions for its rows that come and go, used by the panel and by the command
    /// palette (`Shown`), so the palette can say why a row is not there and the two cannot disagree.
    /// The Smooth method's band texture, layer, bump and gloss: a family with orbit statistics.
    pub(crate) fn band_rows_shown(&self) -> bool {
        self.coloring.color_method == ColorMethod::Smooth
            && ColorMethod::Stripe.lacks(self.caps_now()).is_none()
    }

    /// The stripe average's density and tail: the stripe method's, or a stripe texture's, layer's,
    /// bump's or gloss's under Smooth.
    pub(crate) fn stripe_rows_shown(&self) -> bool {
        let stripe = fractadyne_core::coloring::BandTexture::Stripe;
        let c = &self.coloring;
        c.color_method == ColorMethod::Stripe
            || (c.color_method == ColorMethod::Smooth
                && (c.band_texture == stripe
                    || c.stat_layer == stripe
                    || c.stat_bump == stripe
                    || c.stat_gloss == stripe))
    }

    /// The orbit's shape rows (F3): its method, or a coloring hook that reads the shape.
    pub(crate) fn orbit_shape_rows_shown(&self) -> bool {
        let hook_shape = self
            .coloring
            .hook
            .active
            .as_ref()
            .is_some_and(|h| h.stats.has(fractadyne_core::coloring::Stat::Shape));
        self.coloring.color_method == ColorMethod::OrbitShape || hook_shape
    }

    /// The orbit trap's shape row: the trap method's, or, with the inside's rows, an inside the trap
    /// colors.
    pub(crate) fn trap_row_shown(&self) -> bool {
        let m = self.coloring.color_method;
        m == ColorMethod::OrbitTrap || self.coloring.inside_reads_trap(m)
    }

    /// The angle colorings (D1): a family with orbit statistics.
    pub(crate) fn angle_rows_shown(&self) -> bool {
        ColorMethod::Decomposition.lacks(self.caps_now()).is_none()
    }

    /// Whether any effect is on: Effects opens at start when it holds one (design/command-palette.md
    /// §4.7), unless the session kept it closed.
    pub(crate) fn effects_in_use(&self) -> bool {
        let e = &self.effects;
        e.light || e.de || e.edge || e.grid || self.coloring.rays
    }

    pub(crate) fn draw_right_panel(&mut self, ctx: &egui::Context) {
        self.reveal_tick(ctx);
        // Set again below where the Cycle slider and the light's dial draw this frame.
        self.perf.layout.cycle_slider = None;
        self.perf.layout.iterations_row = None;
        self.perf.layout.formula_track = None;
        self.perf.layout.light_dial = None;
        self.perf.layout.phase_note = None;
        self.perf.layout.angle_track = None;
        self.perf.layout.normalize_box = None;
        self.perf.layout.fit_range_box = None;
        self.perf.layout.scale_box = None;
        self.perf.layout.scale_open = false;
        if !self.fullscreen && self.dialogs.right_panel_open {
            let panel = egui::SidePanel::right("coloring_panel")
                .default_width(280.0)
                .show(ctx, |ui| {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        // ▶ points toward the right edge the panel collapses to (it's docked right).
                        if ui
                            .small_button("\u{23F5}")
                            .on_hover_text(tr!(panel_hide_hover))
                            .clicked()
                        {
                            self.dialogs.right_panel_open = false;
                        }
                        ui.label(egui::RichText::new(tr!(panel_title)).strong());
                    });
                    ui.separator();
                    // Scroll the sections when they don't fit the window height (header stays pinned).
                    let scrolled = egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if self.fractal == FractalKind::Life {
                                // The family's own name (`FractalKind::name`), as the heading always read.
                                egui::CollapsingHeader::new(FractalKind::Life.display_name())
                                    .id_salt("fractadyne.panel.life")
                                    .default_open(true)
                                    .show(ui, |ui| self.life_panel(ui));
                            }
                            if self.fractal == FractalKind::LSystem {
                                egui::CollapsingHeader::new(FractalKind::LSystem.display_name())
                                    .id_salt("fractadyne.panel.lsystem")
                                    .default_open(true)
                                    .show(ui, |ui| self.lsystem_panel(ui));
                            }
                            self.formula_slider_section(ui);
                            self.formula_slice_section(ui);
                            self.navigate_section(ui);
                            // Quality above Coloring (design/command-palette.md §4.6): three rows, so Iterations is on
                            // screen without scrolling past the coloring's. Escape-time settings: a Life universe has
                            // none.
                            if self.fractal.is_escape_time() {
                                self.quality_section(ui);
                            }
                            self.coloring_section(ui);
                            // Relief and glow are escape-time settings, as Quality's: a Life universe has none.
                            if self.fractal.is_escape_time() {
                                // The masses (design/masses.md §4 point 1, §15) and the mirrors and lenses (design/optics.md
                                // step 6), for a family that takes them; open from the start when the view has some.
                                if self.fractal.takes_masses() {
                                    // Its header rows and open rows, as this drawing records them (stage B8).
                                    self.perf.layout.mass_heads = Default::default();
                                    self.perf.layout.element_heads = Default::default();
                                    self.perf.layout.masses_rows = None;
                                    let held = self.dialogs.uitest_masses_scroll.then_some(true);
                                    let open = self.section_open(ui, Section::Masses, held);
                                    let r = egui::CollapsingHeader::new(tr!(masses_section_all))
                                        .id_salt("fractadyne.panel.masses")
                                        .default_open(self.masses.is_some())
                                        .open(open)
                                        .show(ui, |ui| self.masses_section(ui));
                                    if held.is_some() {
                                        // The Motion rows at the bottom of the section in view (the walk's screen).
                                        if let Some(body) = &r.body_response {
                                            ui.scroll_to_rect(body.rect, Some(egui::Align::Max));
                                        }
                                    }
                                    self.note_section(ui, Section::Masses, &r);
                                    r.header_response
                                        .on_hover_text(tr!(masses_section_all_hover));
                                }
                                // Open at start when an effect is on, unless the session kept it closed (§4.7).
                                self.effects_section(ui);
                            } // escape-time sections
                              // The orbit overlay's options lived as an indented block inside the View MENU
                              // until 2026-08-13 (UI review: a panel's worth of controls in a dropdown). The
                              // toggle is mirrored in Tools ▸ Orbit overlay. Open at start when an overlay is on,
                              // unless the session kept it closed (design/command-palette.md §4.7).
                            self.overlays_section(ui);
                            // The Advanced section's rows (the accelerators, the live render budget, the motion
                            // floor, the second card, the finish sound) are in File ▸ Settings… since stage B1
                            // (design/command-palette.md §4.1), and glitch correction in the Export window alone.
                            // Per-fractal info, LAST and closed by default: it is reference material, not a
                            // control, and it was previously the panel's top section - the most valuable space in
                            // the panel spent on something read once. Its header was also `self.fractal.name()`,
                            // i.e. literally "Mandelbrot", which reads as a formula SELECTOR next to the toolbar
                            // dropdown that actually is one.
                            let info = self.fractal.info();
                            let custom_src = (self.fractal == FractalKind::Custom)
                                .then(|| self.custom.as_ref().map(|c| c.source.clone()))
                                .flatten();
                            egui::CollapsingHeader::new(tr!(
                                panel_section_about,
                                name = self.fractal.display_name()
                            ))
                            // Keyed by the family, as the header's text used to key it: each remembers its own state.
                            .id_salt(("fractadyne.panel.about", self.fractal.name()))
                            .default_open(false)
                            .show(ui, |ui| {
                                match &custom_src {
                                    Some(src) => ui.monospace(src),
                                    None => ui.monospace(self.fractal.formula()),
                                };
                                ui.add_space(4.0);
                                ui.label(self.fractal.about());
                                if !info.reference.is_empty() {
                                    ui.add_space(4.0);
                                    ui.hyperlink_to(
                                        format!("{} \u{2197}", tr!(panel_about_reference)),
                                        info.reference,
                                    );
                                }
                            });
                            // Performance section, docked at the bottom of this same panel
                            // (toggle via the Perf button or the View menu).
                            if self.perf.enabled {
                                egui::CollapsingHeader::new(tr!(panel_section_performance))
                                    .id_salt("fractadyne.panel.performance")
                                    .default_open(true)
                                    .show(ui, |ui| {
                                        self.perf_section(ui);
                                    });
                            }
                        });
                    self.perf.layout.panel_scroll = Some(scrolled.id);
                });
            self.perf.layout.right_panel = Some(panel.response.rect);
            // The session's section states went in on this first drawing; egui keeps them from here.
            self.panel_sections.applied = true;
        } else {
            self.perf.layout.right_panel = None;
        }

        // Reopen handle when the control panel is hidden (and not fullscreen).
        if !self.fullscreen && !self.dialogs.right_panel_open {
            egui::Area::new(egui::Id::new("panel_reopen"))
                .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-8.0, 36.0))
                .show(ctx, |ui| {
                    if ui
                        .button("\u{2630}")
                        .on_hover_text(tr!(panel_show_hover))
                        .clicked()
                    {
                        self.dialogs.right_panel_open = true;
                    }
                });
        }
    }

    /// The control panel's Navigate section.
    fn navigate_section(&mut self, ui: &mut egui::Ui) {
        let open = self.section_open(ui, Section::Navigate, None);
        let section = egui::CollapsingHeader::new(tr!(panel_section_navigate))
            .id_salt("fractadyne.panel.navigate")
            .default_open(true)
            .open(open)
            .show(ui, |ui| {
                let r = labelled(ui, &tr!(panel_zoom_speed), |ui| {
                    ui.add(
                        egui::Slider::new(&mut self.render_cfg.zoom_rate, 0.25..=4.0)
                            .suffix("×")
                            .logarithmic(true),
                    )
                })
                .on_hover_text(tr!(panel_zoom_speed_hover));
                self.reveal_mark(ui, id::panel_zoom_speed, &r);
                let r = ui
                    .checkbox(&mut self.render_cfg.snap_zoom, tr!(panel_snap_zoom))
                    .on_hover_text(tr!(panel_snap_zoom_hover));
                self.reveal_mark(ui, id::panel_snap_zoom, &r);
                // The view's rotation (design/view-rotation.md R4): a dial showing where the picture's
                // top is, and the degrees; double-click puts it back to 0. Not for Life or an
                // L-system, whose renderers draw unturned.
                if self.fractal.is_escape_time() {
                    let before = self.viewport.rotation;
                    let (dial, r) = labelled(ui, &tr!(panel_view_rotation), |ui| {
                        let dial = view_turn_dial(ui, &mut self.viewport.rotation);
                        let spacing = ui.spacing_mut();
                        spacing.slider_width =
                            (spacing.slider_width - dial.rect.width() - spacing.item_spacing.x)
                                .max(40.0);
                        // ⛔`kept_slider`: egui's default slider wrote -126.7 back every frame, which
                        // `wrap_rotation` takes to -126.69999999999999, so a view turned that way
                        // "turned" every frame, stayed interacting and held a black or coarse frame
                        // (the gallery's period-159 minibrot, 2026-12-09).
                        let r = ui.add(
                            kept_slider(&mut self.viewport.rotation, -180.0..=180.0, 1).suffix("°"),
                        );
                        (dial, r)
                    });
                    if self.dialogs.uitest_navigate_scroll {
                        dial.scroll_to_me(Some(egui::Align::Center));
                    }
                    self.reveal_mark(ui, id::panel_view_rotation, &dial.union(r.clone()));
                    self.perf.layout.view_dial =
                        ui.clip_rect().contains_rect(dial.rect).then_some(dial.rect);
                    dial.on_hover_text(format!(
                        "{}\n\n{}",
                        tr!(panel_view_rotation_dial_hover),
                        tr!(panel_double_click_reset)
                    ));
                    if slider_double_clicked(&r) {
                        self.viewport.rotation = 0.0;
                    }
                    r.on_hover_text(format!(
                        "{}\n\n{}",
                        tr!(panel_view_rotation_hover),
                        tr!(panel_double_click_reset)
                    ));
                    if self.viewport.rotation != before {
                        self.viewport.rotation =
                            fractadyne_core::wrap_rotation(self.viewport.rotation);
                        // A turn only if the angle it wraps to is another: a value written back that
                        // wraps to the one before is no motion.
                        if self.viewport.rotation != before {
                            self.view_turned(ui.ctx());
                        }
                    }
                }

                // Click-to-zoom tool: arm a click to dive into the point by a fixed factor. Off by
                // default; drag still pans and Shift/right-drag still box-zoom. Works in the dual
                // view too, on whichever panel the click lands in — where it takes the plain click
                // and Julia pinning moves to Ctrl+click for as long as the tool is armed.
                ui.checkbox(&mut self.click_zoom, tr!(panel_click_zoom))
                    .on_hover_text(tr!(panel_click_zoom_hover));
                ui.add_enabled_ui(self.click_zoom, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(format!("    {}", tr!(panel_click_zoom_factor)));
                        for f in crate::CLICK_ZOOM_FACTORS {
                            ui.selectable_value(
                                &mut self.render_cfg.click_zoom_factor,
                                f,
                                format!("{f:.0}×"),
                            );
                        }
                    });
                    // Snap: the reason the tool is usually hard to aim is that a miss of d pixels
                    // becomes d × factor pixels once the scale shrinks, so at 50× a click that
                    // looked perfect is a third of a panel out. Solving for the nucleus takes the
                    // aim out of it.
                    let r = ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        ui.checkbox(&mut self.click_zoom_snap, tr!(panel_click_zoom_snap))
                            .on_hover_text(tr!(panel_click_zoom_snap_hover))
                    });
                    self.reveal_mark(ui, id::panel_click_zoom_snap, &r.inner);
                });
                // Auto-zoom's settings, in their one home (design/command-palette.md §4.2): how deep it
                // dives, what it puts first, what it aims at, and its outline. It is started and stopped
                // by A, the toolbar's helm and Tools ▸ Auto-zoom. Not for a Life universe or an
                // L-system: they have no fractal edge for it to dive into (`Cmd::off_toolbar_for`).
                if self.fractal.is_escape_time() {
                    ui.separator();
                    ui.label(
                        egui::RichText::new(tr!(panel_autozoom_group))
                            .weak()
                            .small(),
                    );
                    // Auto-zoom (autopilot) dive limit, edited in decimal orders (1eN×) but stored as log2.
                    let mut dive_log10 = self.autopilot.dive_log2 / std::f64::consts::LOG2_10;
                    let r = labelled(ui, &tr!(panel_dive_limit), |ui| {
                        ui.add(
                            egui::Slider::new(&mut dive_log10, 30.0..=5000.0)
                                .logarithmic(true)
                                .custom_formatter(|n, _| format!("1e{n:.0}×")),
                        )
                    })
                    .on_hover_text(tr!(panel_dive_limit_hover));
                    self.reveal_mark(ui, id::panel_dive_limit, &r);
                    if r.changed() {
                        self.autopilot.dive_log2 = dive_log10 * std::f64::consts::LOG2_10;
                    }
                    // What the auto-zoom puts first. Either way the screen never shows a frame that
                    // has not been proven to hold a picture (design/verified-present.md).
                    let r = labelled(ui, &tr!(panel_autopilot_priority), |ui| {
                        use crate::autopilot::AutopilotPriority as P;
                        ui.horizontal(|ui| {
                            ui.selectable_value(
                                &mut self.autopilot.priority,
                                P::Speed,
                                tr!(menu_tools_priority_speed),
                            )
                            .on_hover_text(tr!(panel_priority_speed_hover));
                            ui.selectable_value(
                                &mut self.autopilot.priority,
                                P::Quality,
                                tr!(menu_tools_priority_quality),
                            )
                            .on_hover_text(tr!(panel_priority_quality_hover));
                        })
                        .response
                    });
                    self.reveal_mark(ui, id::panel_autopilot_priority, &r);
                    // What the auto-zoom aims at.
                    let r = labelled(ui, &tr!(panel_autopilot_target), |ui| {
                        use crate::autopilot::AutopilotTarget as T;
                        ui.horizontal(|ui| {
                            ui.selectable_value(
                                &mut self.autopilot.target,
                                T::Detail,
                                tr!(menu_tools_target_detail),
                            )
                            .on_hover_text(tr!(panel_target_detail_hover));
                            ui.selectable_value(
                                &mut self.autopilot.target,
                                T::Misiurewicz,
                                tr!(menu_tools_target_misiurewicz),
                            )
                            .on_hover_text(tr!(panel_target_misiurewicz_hover));
                        })
                        .response
                    });
                    self.reveal_mark(ui, id::panel_autopilot_target, &r);
                    let r = ui
                        .checkbox(
                            &mut self.render_cfg.show_zoom_target,
                            tr!(menu_view_zoom_target),
                        )
                        .on_hover_text(tr!(menu_view_zoom_target_hover));
                    self.reveal_mark(ui, id::menu_view_zoom_target, &r);
                }
            });
        self.note_section(ui, Section::Navigate, &section);
    }

    /// The control panel's Quality section (escape-time families; the caller asks).
    fn quality_section(&mut self, ui: &mut egui::Ui) {
        let open = self.section_open(ui, Section::Quality, None);
        let section = egui::CollapsingHeader::new(tr!(panel_section_quality))
            .id_salt("fractadyne.panel.quality")
            .default_open(true)
            .open(open)
            .show(ui, |ui| {
                let r = ui.checkbox(&mut self.render_cfg.auto_iter, tr!(panel_auto_iter));
                self.reveal_mark(ui, id::panel_auto_iter, &r);
                let label = if self.render_cfg.auto_iter {
                    tr!(panel_iterations_base)
                } else {
                    tr!(panel_iterations)
                };
                let r = labelled(ui, &label, |ui| {
                    ui.add(
                        egui::Slider::new(
                            &mut self.render_cfg.max_iter,
                            64..=crate::MAX_ITER_LIMIT,
                        )
                        .logarithmic(true)
                        // Comma-grouped (`10,000,000`) — a seven-digit count is easy to misread by
                        // a factor of ten, which is exactly the setting that can stall the app.
                        .custom_formatter(|n, _| crate::grouped_count(n))
                        .custom_parser(crate::parse_grouped_number),
                    )
                })
                .on_hover_text(tr!(panel_iterations_hover));
                self.reveal_mark(ui, id::panel_iterations, &r);
                self.perf.layout.iterations_row =
                    ui.clip_rect().contains_rect(r.rect).then_some(r.rect);
                // Detail note: the coarse count only applies while moving. If the view is
                // settled and still resolution-limited (huge window at extreme depth), an
                // export renders at full resolution — otherwise the settled preview already
                // matches it. Show the current effective (settled) count so the user knows
                // the true detail level once motion stops.
                let log2mag = self.viewport.log2_magnification();
                let want_iter = if self.render_cfg.auto_iter {
                    self.viewport.recommended_max_iter(self.render_cfg.max_iter)
                } else {
                    self.render_cfg.max_iter
                };
                let settled_iter = want_iter
                    .min(crate::MAX_ITER_LIMIT)
                    .min(zoom_iter_cap(log2mag).max(256));
                let px = (self.viewport.width_px * self.viewport.height_px).max(1.0) as u64;
                let res_limited = px.saturating_mul(settled_iter.max(1) as u64)
                    > self.effective_work_budget().saturating_mul(6);
                if res_limited {
                    let accent = theme::ui_accent(ui.ctx());
                    ui.label(
                        egui::RichText::new(format!(
                            "⚠ {}",
                            tr!(panel_res_limited, count = settled_iter),
                        ))
                        .small()
                        .color(accent),
                    );
                }
                ui.separator();
                let r = labelled(ui, &tr!(panel_anti_alias), |ui| {
                    egui::ComboBox::from_id_salt("panel_anti_alias")
                        .selected_text(match self.render_cfg.aa {
                            1 => tr!(panel_anti_alias_off),
                            2 => "2×".to_string(),
                            3 => "3×".to_string(),
                            4 => "4×".to_string(),
                            _ => "8×".to_string(),
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.render_cfg.aa,
                                1,
                                tr!(panel_anti_alias_off),
                            );
                            ui.selectable_value(&mut self.render_cfg.aa, 2, "2×");
                            ui.selectable_value(&mut self.render_cfg.aa, 3, "3×");
                            ui.selectable_value(&mut self.render_cfg.aa, 4, "4×");
                            ui.selectable_value(&mut self.render_cfg.aa, 8, "8×");
                        })
                        .response
                        .on_hover_text(tr!(panel_anti_alias_hover))
                });
                self.reveal_mark(ui, id::panel_anti_alias, &r);
            });
        self.note_section(ui, Section::Quality, &section);
    }

    /// The control panel's Coloring section.
    fn coloring_section(&mut self, ui: &mut egui::Ui) {
        let open = self.section_open(ui, Section::Coloring, None);
        let section = egui::CollapsingHeader::new(tr!(panel_section_coloring))
            .id_salt("fractadyne.panel.coloring")
            .default_open(true)
            .open(open)
            .show(ui, |ui| {
                // ⭐A family without a derivative has no distance estimate
                // (`FormulaCaps::distance_estimate`), so Distance would color the whole view one
                // color: it is grayed out with the reason. A session that already holds it keeps it
                // and says why under the box, rather than switching the method on its own.
                // ⭐Likewise Newton records no orbit statistics, so stripe, triangle, the traps and
                // decomposition would color it one color: each method says what the family lacks.
                // ⭐The list is `method_list`'s, shared with Color ▸ Method (coloring plan B6): the
                // methods under headings, each tooltip saying what it shows and what choosing it
                // costs here.
                // A Life view colors its cells its own way (design/automata.md §12): its list in place
                // of the method rows, and of the rest only what a Life frame reads (the palette and
                // its look, Offset).
                let life = self.fractal == FractalKind::Life;
                if life {
                    self.life_coloring_rows(ui);
                } else {
                    // As the view has them: no distance estimate with masses either (`caps_now`).
                    let caps = self.caps_now();
                    let method_row = labelled(ui, &tr!(panel_method), |ui| {
                        if std::mem::take(&mut self.dialogs.open_method_list) {
                            // The combo box's own id rule (see the fractal dropdown in menus.rs).
                            let popup = ui
                                .make_persistent_id(egui::Id::new("panel_method"))
                                .with("popup");
                            ui.memory_mut(|m| m.open_popup(popup));
                        }
                        // ⚠**AS WIDE AS THE WIDEST METHOD, whichever is chosen.** A box that fits its
                        // text grew with "Distance estimate", and with the sheet's button beside it the
                        // row then outgrew the panel by 2 px: the panel widened, the canvas narrowed, and
                        // a switch the list calls a recolor calculated the whole view again (the uitest's
                        // method-switch-cost, 2026-11-13). Sized to the widest name, the row's width
                        // does not depend on the choice.
                        let font = egui::TextStyle::Button.resolve(ui.style());
                        let widest = ColorMethod::ALL
                            .iter()
                            .map(|m| {
                                ui.fonts(|f| {
                                    f.layout_no_wrap(m.label(), font.clone(), egui::Color32::WHITE)
                                        .size()
                                        .x
                                })
                            })
                            .fold(0.0_f32, f32::max);
                        let sp = ui.spacing();
                        let box_w =
                            (widest + sp.icon_width + sp.icon_spacing + 2.0 * sp.button_padding.x)
                                .max(sp.combo_width);
                        let combo = egui::ComboBox::from_id_salt("panel_method")
                            .width(box_w)
                            .selected_text(self.coloring.color_method.label())
                            .height(480.0)
                            .show_ui(ui, |ui| {
                                self.method_list(ui);
                            });
                        if combo.inner.is_none() {
                            // The list is closed: a forced tooltip ends with it.
                            self.dialogs.uitest_method_tooltip = None;
                        }
                        let r = combo.response.on_hover_text(tr!(panel_method_hover));
                        // The method sheet: this view in every method, side by side (B7).
                        if ui
                            .small_button(crate::icons::GALLERY)
                            .on_hover_text(tr!(method_sheet_open_hover))
                            .clicked()
                        {
                            self.method_sheet.open = true;
                        }
                        r
                    });
                    self.reveal_mark(ui, id::panel_method, &method_row);
                    if let Some(l) = self.coloring.color_method.lacks(caps) {
                        let note = match l {
                            // The masses' reason where the family has a distance estimate of its own.
                            fractadyne_core::coloring::Lacks::DistanceEstimate
                                if self.fractal.caps().distance_estimate =>
                            {
                                tr!(masses_method_no_derivative)
                            }
                            fractadyne_core::coloring::Lacks::DistanceEstimate => {
                                tr!(
                                    panel_method_no_derivative,
                                    family = self.fractal.display_name()
                                )
                            }
                            fractadyne_core::coloring::Lacks::OrbitStatistics => {
                                tr!(
                                    panel_method_no_statistics,
                                    family = self.fractal.display_name()
                                )
                            }
                        };
                        ui.label(
                            egui::RichText::new(note)
                                .small()
                                .color(ui.visuals().warn_fg_color),
                        );
                    }
                    // ⭐A coloring hook colors the view in place of the method (B10): said here, under
                    // the method, so a method that seems to change little is explained, and a save of the
                    // hook's file that does not build is seen without the window open. Truncated, so a
                    // long file name never widens the panel (the method row's own rule above).
                    if self.color_hook_for(self.fractal).is_some() {
                        let name = self
                            .coloring
                            .hook
                            .path
                            .as_deref()
                            .and_then(|p| p.file_name())
                            .map_or_else(
                                || tr!(color_hook_panel_unnamed),
                                |s| s.to_string_lossy().into_owned(),
                            );
                        let accent = ui.visuals().selection.stroke.color;
                        let line = egui::Label::new(
                            egui::RichText::new(tr!(color_hook_panel, name = name))
                                .small()
                                .color(accent),
                        )
                        .truncate()
                        .sense(egui::Sense::click());
                        if ui
                            .add(line)
                            .on_hover_text(tr!(color_hook_panel_hover))
                            .clicked()
                        {
                            self.color_hook_dialog.open = true;
                        }
                        if self.coloring.hook.error.is_some() {
                            let warn = egui::RichText::new(tr!(color_hook_panel_error))
                                .small()
                                .color(ui.visuals().warn_fg_color);
                            let hover = format!(
                                "{}\n\n{}",
                                tr!(color_hook_error_kept),
                                tr!(color_hook_panel_hover)
                            );
                            if ui
                                .add(
                                    egui::Label::new(warn)
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                )
                                .on_hover_text(hover)
                                .clicked()
                            {
                                self.color_hook_dialog.open = true;
                            }
                        }
                    }
                    // The Smooth method's band texture (E1): a statistic moves the band edges along its
                    // texture. A family with no orbit statistics has nothing to texture them with.
                    if self.band_rows_shown() {
                        self.band_texture_rows(ui);
                        // ...and its statistic layer (E3), bump (E4) and gloss (E5), on the same terms.
                        self.stat_layer_rows(ui);
                        self.stat_bump_rows(ui);
                        self.stat_gloss_rows(ui);
                    }
                    // The stripe average's density and tail: the stripe method's, or a stripe texture's,
                    // layer's, bump's or gloss's.
                    if self.stripe_rows_shown() {
                        let r = labelled(ui, &tr!(panel_stripe_density), |ui| {
                            ui.add(
                                egui::Slider::new(
                                    &mut self.coloring.stripe_freq,
                                    crate::slider_range::STRIPE_FREQ,
                                )
                                .logarithmic(true),
                            )
                        });
                        self.reveal_mark(ui, id::panel_stripe_density, &r);
                        if slider_double_clicked(&r) {
                            self.coloring.stripe_freq =
                                fractadyne_state::ColoringSpec::default().stripe_freq;
                        }
                        r.on_hover_text(tr!(panel_double_click_reset));
                        let r = ui
                            .checkbox(&mut self.coloring.stripe_tail, tr!(panel_stripe_tail))
                            .on_hover_text(tr!(panel_stripe_tail_hover));
                        self.reveal_mark(ui, id::panel_stripe_tail, &r);
                        if self.coloring.stripe_tail {
                            reset_row(
                                ui,
                                &tr!(panel_tail_length),
                                id::panel_tail_length_hover,
                                &mut self.coloring.stripe_tail_len,
                                fractadyne_state::ColoringSpec::default().stripe_tail_len,
                                |ui, v| {
                                    ui.add(
                                        egui::Slider::new(v, 4..=1024)
                                            .logarithmic(true)
                                            .suffix(format!(" {}", tr!(panel_tail_length_unit)))
                                            .custom_formatter(|n, _| crate::grouped_count(n))
                                            .custom_parser(crate::parse_grouped_number),
                                    )
                                },
                            );
                        }
                    }
                    // What of the orbit's shape colors the outside, and its tail (F3): also for a
                    // coloring hook that reads it (`l.shape`), whatever the method.
                    if self.orbit_shape_rows_shown() {
                        self.orbit_shape_rows(ui);
                    }
                    // The trap's shape beside the method that uses it. When only the inside uses the
                    // trap, it is with the inside's rows at the end of the section.
                    if self.coloring.color_method == ColorMethod::OrbitTrap {
                        self.trap_shape_row(ui);
                    }
                    // The angle colorings (D1), over whichever method.
                    if self.angle_rows_shown() {
                        self.angle_rows(ui);
                    }
                }
                // The palette, and how it looks.
                ui.separator();
                // ⭐**The collapsed label NAMES a saved gradient rather than saying "Custom".** The
                // whole reason to save one is to refer to it later; a control that can only report
                // the slot it occupies makes the library invisible from here.
                let live_saved = self.live_saved_gradient();
                let pal_name: String = if self.coloring.use_binary {
                    tr!(menu_color_binary)
                } else if self.coloring.use_duotone {
                    tr!(menu_color_duotone)
                } else if let Some(i) = live_saved {
                    self.saved_gradients[i].name.clone()
                } else if self.coloring.use_custom_palette {
                    tr!(menu_color_custom)
                } else {
                    fractadyne_color::PRESETS[self.coloring.palette_idx]
                        .name
                        .to_string()
                };
                // The chosen palette's swatch, not a hover preview's: the box names the choice.
                let pal_swatch = if self.coloring.use_binary
                    || self.coloring.use_duotone
                    || self.coloring.use_custom_palette
                {
                    self.chosen_gradient()
                        .bake(fractadyne_color::segment::LUT_SIZE)
                } else {
                    // A preset's table is baked once (`preset_lut`), not per frame.
                    crate::ui::menus::preset_lut(self.coloring.palette_idx).clone()
                };
                let palette_row = labelled(ui, &tr!(panel_palette), |ui| {
                    if std::mem::take(&mut self.dialogs.open_palette_dropdown) {
                        // The combo box's own id rule (see the fractal dropdown in menus.rs).
                        let popup = ui
                            .make_persistent_id(egui::Id::new("panel_palette"))
                            .with("popup");
                        ui.memory_mut(|m| m.open_popup(popup));
                        self.coloring.palette_preview.reopened();
                    }
                    let combo = egui::ComboBox::from_id_salt("panel_palette")
                        .selected_text(crate::ui::menus::palette_box_text(ui, &pal_name))
                        // Tall enough for a good run of the presets; it scrolls past that.
                        .height(430.0)
                        .show_ui(ui, |ui| {
                            let is_preset = !self.coloring.use_custom_palette
                                && !self.coloring.use_duotone
                                && !self.coloring.use_binary;
                            // The hover preview, as in Color ▸ Palette: reported from inside the
                            // open list, so closing it any way at all reverts the view.
                            self.coloring.palette_preview.picker_open();
                            // Each with its swatch, as Color ▸ Palette shows them: the same
                            // control on two surfaces (`preset_palette_rows`).
                            if let Some(i) = self.preset_palette_rows(
                                ui,
                                is_preset.then_some(self.coloring.palette_idx),
                                true,
                            ) {
                                self.coloring.palette_idx = i;
                                self.coloring.use_custom_palette = false;
                                self.coloring.use_duotone = false;
                                self.coloring.use_binary = false;
                            }
                            // The user's saved gradients, on the same footing as the presets — the
                            // Color ▸ Palette menu carries the identical list, and the two are the
                            // same control on two surfaces.
                            if !self.saved_gradients.is_empty() {
                                ui.separator();
                                if let Some(i) = self.saved_gradient_rows(ui, live_saved) {
                                    self.apply_saved_gradient(i);
                                }
                                ui.separator();
                            }
                            // ⚠Ticked only when the custom palette is not one of the saved entries
                            // above, or picking a saved gradient would check two rows at once.
                            if ui
                                .selectable_label(
                                    self.coloring.use_custom_palette && live_saved.is_none(),
                                    format!("{} {}", tr!(menu_color_custom), crate::icons::EDIT),
                                )
                                .clicked()
                            {
                                if self.coloring.custom_palette.is_empty() {
                                    self.coloring.custom_palette =
                                        self.preset_as_stops(self.coloring.palette_idx);
                                }
                                self.coloring.use_custom_palette = true;
                                self.coloring.use_duotone = false;
                                self.coloring.use_binary = false;
                            }
                            if ui
                                .selectable_label(
                                    self.coloring.use_duotone,
                                    tr!(menu_color_duotone),
                                )
                                .clicked()
                            {
                                self.coloring.use_duotone = true;
                                self.coloring.use_custom_palette = false;
                                self.coloring.use_binary = false;
                            }
                            if ui
                                .selectable_label(self.coloring.use_binary, tr!(menu_color_binary))
                                .on_hover_text(tr!(menu_color_binary_hover))
                                .clicked()
                            {
                                self.coloring.use_binary = true;
                                self.coloring.use_custom_palette = false;
                                self.coloring.use_duotone = false;
                            }
                        });
                    crate::ui::menus::paint_palette_box_swatch(
                        ui,
                        combo.response.rect,
                        &pal_swatch,
                    );
                    // The palette browser: every palette over this view, side by side, by tag.
                    if ui
                        .small_button(crate::icons::GALLERY)
                        .on_hover_text(tr!(menu_color_browse_hover))
                        .clicked()
                    {
                        self.palette_browser
                            .open_for(crate::ui::palette_browser::BrowserTarget::Outside);
                    }
                    combo.response
                });
                self.reveal_mark(ui, id::panel_palette, &palette_row);
                if self.coloring.use_duotone || self.coloring.use_binary {
                    // Two shared colors. (Binary: interior/exterior; duotone: shadow/highlight.)
                    let (lo_lbl, hi_lbl) = if self.coloring.use_binary {
                        (tr!(panel_in_set), tr!(panel_out_of_set))
                    } else {
                        (tr!(panel_shadow), tr!(panel_highlight))
                    };
                    // ⭐The hex sits under each swatch rather than beside it: the panel is 298 px
                    // and two swatches with their labels already fill the row, so an inline value
                    // would wrap. It is a readout here, not a field — the gradient editor is where
                    // a color gets typed, and duplicating an editable field in two places would
                    // duplicate the "which one wins" question with it.
                    // The app's swatch, which shows a display-space color as it renders (egui's took it
                    // for linear light and drew it lighter).
                    ui.horizontal(|ui| {
                        if let Some(c) = crate::color_swatch(
                            ui,
                            egui::Id::new("panel_duotone_lo"),
                            self.coloring.duotone_lo,
                            &lo_lbl,
                        ) {
                            self.coloring.duotone_lo = c;
                        }
                        ui.label(lo_lbl.as_str());
                        if let Some(c) = crate::color_swatch(
                            ui,
                            egui::Id::new("panel_duotone_hi"),
                            self.coloring.duotone_hi,
                            &hi_lbl,
                        ) {
                            self.coloring.duotone_hi = c;
                        }
                        ui.label(hi_lbl.as_str());
                    });
                    ui.horizontal(|ui| {
                        for c in [self.coloring.duotone_lo, self.coloring.duotone_hi] {
                            let [r, g, b] = crate::rgb_bytes(c);
                            ui.label(
                                egui::RichText::new(format!("{}  {r} {g} {b}", crate::hex_of(c)))
                                    .monospace()
                                    .weak()
                                    .small(),
                            );
                        }
                    });
                } else if ui.button(tr!(menu_color_edit_gradient)).clicked() {
                    // Only OPENS it: the editor starts from the gradient on screen, and takes its
                    // Cancel point first (`palette_editor_window`).
                    self.coloring.palette_editor_open = true;
                }
                // The palette's brightness, contrast and saturation (user request 2026-11-15): the
                // palette as it colors the view, its stops untouched; a recolor, never a pass. A
                // double-click puts one back (no reset button: the rows stay as wide as the others).
                self.palette_adjust_rows(ui);
                // The palette's anti-aliasing (coloring plan C8): a recolor, no pass.
                let r = ui
                    .checkbox(&mut self.coloring.palette_aa, tr!(panel_palette_aa))
                    .on_hover_text(tr!(panel_palette_aa_hover));
                self.reveal_mark(ui, id::panel_palette_aa, &r);
                // Blend in OKLab (coloring plan C7): every palette baked with its blends in OKLab; a
                // recolor, no pass.
                let r = ui
                    .checkbox(&mut self.coloring.palette_oklab, tr!(panel_palette_oklab))
                    .on_hover_text(tr!(panel_palette_oklab_hover));
                self.reveal_mark(ui, id::panel_palette_oklab, &r);
                // Where a pixel's value lands on the palette: rate, divisor, offset, the fitted
                // range, and the animation that moves the offset.
                ui.separator();
                // Every slider here resets on a double-click, to a new session's value (user,
                // 2026-11-20); Color ▸ Reset coloring settings puts the section's numbers back at once.
                let d = fractadyne_state::ColoringSpec::default();
                if !life {
                    let r = labelled(ui, &tr!(panel_cycle), |ui| {
                        ui.add(egui::Slider::new(
                            &mut self.coloring.cycle,
                            crate::slider_range::CYCLE,
                        ))
                    });
                    self.perf.layout.cycle_slider =
                        ui.clip_rect().contains_rect(r.rect).then_some(r.rect);
                    self.reveal_mark(ui, id::panel_cycle, &r);
                    if slider_double_clicked(&r) {
                        self.coloring.cycle = d.cycle;
                    }
                    r.on_hover_text(tr!(panel_double_click_reset));
                    // "Divide iterations": under Cycle, because it scales what Cycle chose. ⭐Grayed out
                    // where it would change no pixel (another method, or a range fit), with a tooltip
                    // that says why — a live control that does nothing reads as a broken one.
                    let applies = self.iter_div_applies();
                    let per_palette = crate::iterations_per_palette(self.color_cycle())
                        .map_or(0, |n| n.round() as u64);
                    // ⚠The readout is the FIXED palette's. While "Normalize deep colors" is remapping
                    // the view, the screen shows the fitted palette instead, so the tooltip says so
                    // rather than state a rate the picture is not using.
                    let mut hover = tr!(panel_iter_div_hover, count = per_palette);
                    if (0..=self.dual as usize).any(|vi| self.live_norm_window(vi).is_some()) {
                        hover = format!("{hover}\n\n{}", tr!(panel_iter_div_normalized_note));
                    }
                    hover = format!("{hover}\n\n{}", tr!(panel_double_click_reset));
                    let r = labelled(ui, &tr!(panel_iter_div), |ui| {
                        ui.add_enabled(
                            applies,
                            egui::Slider::new(
                                &mut self.coloring.iter_div,
                                1..=fractadyne_state::ITER_DIV_MAX,
                            )
                            .logarithmic(true),
                        )
                    });
                    self.reveal_mark(ui, id::panel_iter_div, &r);
                    if slider_double_clicked(&r) {
                        self.coloring.iter_div = d.iter_div;
                    }
                    r.on_hover_text(hover).on_disabled_hover_text(
                        if self.coloring.color_method == crate::ColorMethod::Smooth {
                            tr!(panel_iter_div_fit_hover)
                        } else {
                            tr!(panel_iter_div_method_hover)
                        },
                    );
                }
                let r = labelled(ui, &tr!(panel_offset), |ui| {
                    ui.add(egui::Slider::new(
                        &mut self.coloring.offset,
                        crate::slider_range::OFFSET,
                    ))
                });
                self.reveal_mark(ui, id::panel_offset, &r);
                if slider_double_clicked(&r) {
                    self.coloring.offset = d.offset;
                }
                r.on_hover_text(tr!(panel_double_click_reset));
                if !life {
                    // How the palette continues past its end, and the bands a cycle is cut into (C2).
                    let r = labelled(ui, &tr!(panel_wrap), |ui| {
                        egui::ComboBox::from_id_salt("panel_wrap")
                            .selected_text(wrap_label(self.coloring.wrap))
                            .show_ui(ui, |ui| {
                                for w in fractadyne_core::coloring::Wrap::ALL {
                                    ui.selectable_value(&mut self.coloring.wrap, w, wrap_label(w));
                                }
                            })
                            .response
                            .on_hover_text(tr!(panel_wrap_hover))
                    });
                    self.reveal_mark(ui, id::panel_wrap, &r);
                    let r = labelled(ui, &tr!(panel_steps), |ui| {
                        ui.add(
                            egui::Slider::new(
                                &mut self.coloring.steps,
                                0..=fractadyne_core::coloring::MAX_STEPS,
                            )
                            .custom_formatter(|n, _| {
                                if n < 0.5 {
                                    tr!(panel_steps_off)
                                } else {
                                    format!("{n:.0}")
                                }
                            }),
                        )
                    });
                    self.reveal_mark(ui, id::panel_steps, &r);
                    if slider_double_clicked(&r) {
                        self.coloring.steps = d.steps;
                    }
                    r.on_hover_text(format!(
                        "{}\n\n{}",
                        tr!(panel_steps_hover),
                        tr!(panel_double_click_reset)
                    ));
                    // ⭐Normalization FIRST, then the mapping it selects. The Scale is read only
                    // inside the normalized path, so with normalization off it changed nothing — and
                    // it sat ABOVE the switch that gives it meaning.
                    let r = self.normalize_checkbox(ui, tr!(panel_normalize_hover));
                    if self.dialogs.uitest_normalize_scroll {
                        r.scroll_to_me(Some(egui::Align::Center));
                    }
                    self.perf.layout.normalize_box =
                        ui.clip_rect().contains_rect(r.rect).then_some(r.rect);
                    self.reveal_mark(ui, id::menu_color_normalize, &r);
                    let r = self.fit_range_checkbox(ui);
                    self.perf.layout.fit_range_box =
                        ui.clip_rect().contains_rect(r.rect).then_some(r.rect);
                    self.reveal_mark(ui, id::panel_fit_range, &r);
                    self.scale_row(ui);
                    self.equalize_row(ui);
                    // C11: the Julia pane on the set's map. Only where there is a Julia pane, and grayed
                    // where it would change no pixel (another method: each plane colors its own values).
                    if self.dual {
                        let r = ui
                            .add_enabled(
                                self.coloring.color_method == ColorMethod::Smooth,
                                egui::Checkbox::new(
                                    &mut self.coloring.julia_linked,
                                    tr!(panel_julia_linked),
                                ),
                            )
                            .on_hover_text(tr!(panel_julia_linked_hover))
                            .on_disabled_hover_text(tr!(panel_julia_linked_method_hover));
                        self.reveal_mark(ui, id::panel_julia_linked, &r);
                    }
                    let r = labelled(ui, &tr!(panel_animate), |ui| {
                        egui::ComboBox::from_id_salt("panel_animate")
                            .selected_text(self.anim.palette_anim.name())
                            .show_ui(ui, |ui| {
                                for m in PaletteAnim::ALL {
                                    ui.selectable_value(&mut self.anim.palette_anim, m, m.name());
                                }
                            })
                            .response
                    });
                    self.reveal_mark(ui, id::panel_animate, &r);
                    // The palette's own speed: the light, the glow and a trap's phase each have theirs
                    // under their own switch (stage B5, design/command-palette.md §4.5).
                    let r = labelled(ui, &tr!(panel_anim_speed), |ui| {
                        ui.add_enabled(
                            self.anim.palette_anim != PaletteAnim::Off,
                            speed_slider(&mut self.anim.palette_anim_speed),
                        )
                    });
                    self.reveal_mark(ui, id::panel_anim_speed, &r);
                    if slider_double_clicked(&r) {
                        self.anim.palette_anim_speed = ANIM_SPEED_DEFAULT;
                    }
                    let hover = format!(
                        "{}\n\n{}",
                        tr!(panel_anim_speed_hover),
                        tr!(panel_double_click_reset)
                    );
                    r.on_hover_text(&hover).on_disabled_hover_text(hover);
                    if self.anim.palette_anim == PaletteAnim::Random
                        && ui.button(tr!(panel_shuffle_gradient)).clicked()
                    {
                        self.anim.random_palette.reshuffle();
                    }
                    // The inside: what colors it, the trap's shape when only the inside uses the trap,
                    // its palette and fit. Last, so the main palette never moves when the inside
                    // changes (user, 2026-11-15 and 2026-11-20).
                    ui.separator();
                    self.inside_rows(ui);
                    if self.coloring.color_method != ColorMethod::OrbitTrap
                        && self.coloring.inside_reads_trap(self.coloring.color_method)
                    {
                        self.trap_shape_row(ui);
                    } else if self.coloring.color_method == ColorMethod::OrbitTrap
                        && self.coloring.interior_of(ColorMethod::OrbitTrap)
                            == crate::InteriorMode::Trap
                    {
                        // The trap method colors the inside by its trap: the same, or one of the inside's own.
                        self.inside_trap_rows(ui);
                    }
                    self.inside_palette_rows(ui);
                }
            });
        self.note_section(ui, Section::Coloring, &section);
    }

    /// The control panel's Effects section (escape-time families; the caller asks), scrolled to when the walk asks.
    fn effects_section(&mut self, ui: &mut egui::Ui) {
        let open = self.section_open(ui, Section::Effects, self.dialogs.uitest_effects_open);
        let effects = egui::CollapsingHeader::new(tr!(panel_section_effects))
            .id_salt("fractadyne.panel.effects")
            .default_open(self.effects_in_use())
            .open(open)
            .show(ui, |ui| {
                // ⭐Relief lighting and the glow read the distance estimate's slope and value, which
                // a family without a derivative does not have: both are grayed out there with the
                // reason. A switch already on stays on (it comes back with a family that has one),
                // and the note says it does nothing here.
                // Nor with masses (`caps_now`), which say so themselves (design/masses.md §15).
                let has_de = self.caps_now().distance_estimate;
                let no_de = self.no_derivative_reason();
                if !has_de
                    && (self.effects.light
                        || self.effects.de
                        || self.effects.edge
                        || self.effects.grid
                        || self.coloring.rays)
                {
                    let note = if self.fractal.caps().distance_estimate {
                        tr!(masses_effects_no_de)
                    } else {
                        tr!(panel_effects_no_de, family = self.fractal.display_name())
                    };
                    ui.label(
                        egui::RichText::new(note)
                            .small()
                            .color(ui.visuals().warn_fg_color),
                    );
                }
                let r = ui
                    .add_enabled(
                        has_de,
                        egui::Checkbox::new(&mut self.effects.light, tr!(panel_relief_lighting)),
                    )
                    .on_hover_text(tr!(panel_relief_lighting_hover))
                    .on_disabled_hover_text(&no_de);
                self.reveal_mark(ui, id::panel_relief_lighting, &r);
                ui.add_enabled_ui(has_de && self.effects.light, |ui| {
                    let d = fractadyne_state::ColoringSpec::default();
                    // The dial first, the slider shortened by its width: the number stays in line
                    // with the rows below.
                    let (dial, r) = labelled(ui, &tr!(panel_light_angle), |ui| {
                        let dial = light_dial(ui, &mut self.effects.light_angle, d.light_angle);
                        let spacing = ui.spacing_mut();
                        spacing.slider_width =
                            (spacing.slider_width - dial.rect.width() - spacing.item_spacing.x)
                                .max(40.0);
                        let r = ui.add(
                            kept_slider(
                                &mut self.effects.light_angle,
                                crate::slider_range::LIGHT_ANGLE,
                                1,
                            )
                            .suffix("°"),
                        );
                        (dial, r)
                    });
                    self.perf.layout.light_dial =
                        ui.clip_rect().contains_rect(dial.rect).then_some(dial.rect);
                    self.reveal_mark(ui, id::panel_light_angle, &dial.union(r.clone()));
                    dial.on_hover_text(format!(
                        "{}\n\n{}",
                        tr!(panel_light_angle_dial_hover),
                        tr!(panel_double_click_reset)
                    ));
                    if slider_double_clicked(&r) {
                        self.effects.light_angle = d.light_angle;
                    }
                    r.on_hover_text(tr!(panel_double_click_reset));
                    let r = labelled(ui, &tr!(panel_relief), |ui| {
                        ui.add(
                            egui::Slider::new(
                                &mut self.effects.light_height,
                                crate::slider_range::LIGHT_HEIGHT,
                            )
                            .logarithmic(true),
                        )
                    });
                    self.reveal_mark(ui, id::panel_relief, &r);
                    if slider_double_clicked(&r) {
                        self.effects.light_height = d.light_height;
                    }
                    r.on_hover_text(format!(
                        "{}\n\n{}",
                        tr!(panel_relief_hover),
                        tr!(panel_double_click_reset)
                    ));
                    // The surface (coloring plan C5): its slope from the distance, and a highlight on
                    // it. Each row grayed out without the slope says why.
                    let r = ui
                        .checkbox(&mut self.effects.light_steep, tr!(panel_relief_steep))
                        .on_hover_text(tr!(panel_relief_steep_hover));
                    self.reveal_mark(ui, id::panel_relief_steep, &r);
                    let steep = self.effects.light_steep;
                    let r = ui
                        .add_enabled_ui(steep, |ui| {
                            labelled(ui, &tr!(panel_relief_steep_px), |ui| {
                                ui.add(
                                    egui::Slider::new(
                                        &mut self.effects.light_steep_px,
                                        crate::slider_range::RELIEF_STEEP_PX,
                                    )
                                    .logarithmic(true)
                                    .suffix(" px"),
                                )
                            })
                        })
                        .inner;
                    self.reveal_mark(ui, id::panel_relief_steep_px, &r);
                    if slider_double_clicked(&r) {
                        self.effects.light_steep_px = d.light_steep_px;
                    }
                    r.on_hover_text(format!(
                        "{}\n\n{}",
                        tr!(panel_relief_steep_px_hover),
                        tr!(panel_double_click_reset)
                    ))
                    .on_disabled_hover_text(tr!(panel_relief_steep_off));
                    let r = ui
                        .add_enabled_ui(steep, |ui| {
                            labelled(ui, &tr!(panel_relief_highlight), |ui| {
                                ui.add(egui::Slider::new(
                                    &mut self.effects.light_highlight,
                                    crate::slider_range::RELIEF_HIGHLIGHT,
                                ))
                            })
                        })
                        .inner;
                    self.reveal_mark(ui, id::panel_relief_highlight, &r);
                    if slider_double_clicked(&r) {
                        self.effects.light_highlight = d.light_highlight;
                    }
                    r.on_hover_text(format!(
                        "{}\n\n{}",
                        tr!(panel_relief_highlight_hover),
                        tr!(panel_double_click_reset)
                    ))
                    .on_disabled_hover_text(tr!(panel_relief_highlight_off));
                    let r = ui
                        .add_enabled_ui(steep, |ui| {
                            labelled(ui, &tr!(panel_relief_shininess), |ui| {
                                ui.add(
                                    egui::Slider::new(
                                        &mut self.effects.light_shininess,
                                        crate::slider_range::RELIEF_SHININESS,
                                    )
                                    .logarithmic(true),
                                )
                            })
                        })
                        .inner;
                    self.reveal_mark(ui, id::panel_relief_shininess, &r);
                    if slider_double_clicked(&r) {
                        self.effects.light_shininess = d.light_shininess;
                    }
                    r.on_hover_text(format!(
                        "{}\n\n{}",
                        tr!(panel_relief_shininess_hover),
                        tr!(panel_double_click_reset)
                    ))
                    .on_disabled_hover_text(tr!(panel_relief_highlight_off));
                    let r = ui
                        .add_enabled_ui(steep, |ui| {
                            labelled(ui, &tr!(panel_relief_highlight_color), |ui| {
                                if let Some(c) = crate::color_swatch(
                                    ui,
                                    egui::Id::new("panel_relief_highlight_color"),
                                    self.effects.light_highlight_color,
                                    &tr!(panel_relief_highlight_color_hover),
                                ) {
                                    self.effects.light_highlight_color = c;
                                }
                            })
                        })
                        .response
                        .on_disabled_hover_text(tr!(panel_relief_highlight_off));
                    self.reveal_mark(ui, id::panel_relief_highlight_color, &r);
                    let r = ui
                        .checkbox(&mut self.effects.light_anim, tr!(panel_rotate_light))
                        .on_hover_text(tr!(panel_rotate_light_hover));
                    self.reveal_mark(ui, id::panel_rotate_light, &r);
                    let r = labelled(ui, &tr!(panel_light_spin_speed), |ui| {
                        ui.add_enabled(
                            self.effects.light_anim,
                            speed_slider(&mut self.anim.light_spin_speed),
                        )
                    });
                    self.reveal_mark(ui, id::panel_light_spin_speed, &r);
                    if slider_double_clicked(&r) {
                        self.anim.light_spin_speed = ANIM_SPEED_DEFAULT;
                    }
                    let hover = format!(
                        "{}\n\n{}",
                        tr!(panel_light_spin_speed_hover),
                        tr!(panel_double_click_reset)
                    );
                    r.on_hover_text(&hover).on_disabled_hover_text(hover);
                });
                let r = ui
                    .add_enabled(
                        has_de,
                        egui::Checkbox::new(&mut self.effects.de, tr!(panel_distance_glow)),
                    )
                    .on_hover_text(tr!(panel_distance_glow_hover))
                    .on_disabled_hover_text(&no_de);
                self.reveal_mark(ui, id::panel_distance_glow, &r);
                ui.add_enabled_ui(has_de && self.effects.de, |ui| {
                    let d = fractadyne_state::ColoringSpec::default();
                    let r = labelled(ui, &tr!(panel_glow), |ui| {
                        ui.add(egui::Slider::new(
                            &mut self.effects.de_strength,
                            crate::slider_range::GLOW_STRENGTH,
                        ))
                    });
                    self.reveal_mark(ui, id::panel_glow, &r);
                    if slider_double_clicked(&r) {
                        self.effects.de_strength = d.de_strength;
                    }
                    r.on_hover_text(tr!(panel_double_click_reset));
                    let r = labelled(ui, &tr!(panel_band_width), |ui| {
                        ui.add(
                            egui::Slider::new(
                                &mut self.effects.de_width,
                                crate::slider_range::GLOW_WIDTH,
                            )
                            .logarithmic(true),
                        )
                    });
                    self.reveal_mark(ui, id::panel_band_width, &r);
                    if slider_double_clicked(&r) {
                        self.effects.de_width = d.de_width;
                    }
                    r.on_hover_text(format!(
                        "{}\n\n{}",
                        tr!(panel_band_width_hover),
                        tr!(panel_double_click_reset)
                    ));
                    let r = ui
                        .checkbox(&mut self.effects.de_anim, tr!(panel_animate_glow))
                        .on_hover_text(tr!(panel_animate_glow_hover));
                    self.reveal_mark(ui, id::panel_animate_glow, &r);
                    let r = labelled(ui, &tr!(panel_glow_flow_speed), |ui| {
                        ui.add_enabled(
                            self.effects.de_anim,
                            speed_slider(&mut self.anim.glow_flow_speed),
                        )
                    });
                    self.reveal_mark(ui, id::panel_glow_flow_speed, &r);
                    if slider_double_clicked(&r) {
                        self.anim.glow_flow_speed = ANIM_SPEED_DEFAULT;
                    }
                    let hover = format!(
                        "{}\n\n{}",
                        tr!(panel_glow_flow_speed_hover),
                        tr!(panel_double_click_reset)
                    );
                    r.on_hover_text(&hover).on_disabled_hover_text(hover);
                });
                // Edge shading (coloring plan C3): it reads the distance estimate, as the glow does.
                let r = ui
                    .add_enabled(
                        has_de,
                        egui::Checkbox::new(&mut self.effects.edge, tr!(panel_edge_shading)),
                    )
                    .on_hover_text(tr!(panel_edge_shading_hover))
                    .on_disabled_hover_text(&no_de);
                self.reveal_mark(ui, id::panel_edge_shading, &r);
                ui.add_enabled_ui(has_de && self.effects.edge, |ui| {
                    let d = fractadyne_state::ColoringSpec::default();
                    let r = labelled(ui, &tr!(panel_edge_width), |ui| {
                        ui.add(
                            egui::Slider::new(
                                &mut self.effects.edge_width,
                                crate::slider_range::EDGE_WIDTH,
                            )
                            .logarithmic(true)
                            .suffix(" px"),
                        )
                    });
                    self.reveal_mark(ui, id::panel_edge_width, &r);
                    if slider_double_clicked(&r) {
                        self.effects.edge_width = d.edge_width;
                    }
                    r.on_hover_text(format!(
                        "{}\n\n{}",
                        tr!(panel_edge_width_hover),
                        tr!(panel_double_click_reset)
                    ));
                    let r = labelled(ui, &tr!(panel_edge_strength), |ui| {
                        ui.add(egui::Slider::new(
                            &mut self.effects.edge_strength,
                            crate::slider_range::EDGE_STRENGTH,
                        ))
                    });
                    self.reveal_mark(ui, id::panel_edge_strength, &r);
                    if slider_double_clicked(&r) {
                        self.effects.edge_strength = d.edge_strength;
                    }
                    r.on_hover_text(tr!(panel_double_click_reset));
                    let r = labelled(ui, &tr!(panel_edge_curve), |ui| {
                        egui::ComboBox::from_id_salt("panel_edge_curve")
                            .selected_text(edge_curve_label(self.effects.edge_curve))
                            .show_ui(ui, |ui| {
                                for c in fractadyne_core::coloring::EdgeCurve::ALL {
                                    ui.selectable_value(
                                        &mut self.effects.edge_curve,
                                        c,
                                        edge_curve_label(c),
                                    );
                                }
                            })
                            .response
                            .on_hover_text(tr!(panel_edge_curve_hover))
                    });
                    self.reveal_mark(ui, id::panel_edge_curve, &r);
                    // The color, or the inside's: the set's edge smoothed by the distance.
                    let r = labelled(ui, &tr!(panel_edge_color), |ui| {
                        let inside = self.effects.edge_inside;
                        ui.add_enabled_ui(!inside, |ui| {
                            if let Some(c) = crate::color_swatch(
                                ui,
                                egui::Id::new("panel_edge_color"),
                                self.effects.edge_color,
                                &tr!(panel_edge_color_hover),
                            ) {
                                self.effects.edge_color = c;
                            }
                        });
                        ui.checkbox(&mut self.effects.edge_inside, tr!(panel_edge_inside))
                            .on_hover_text(tr!(panel_edge_inside_hover))
                    });
                    // One row: the color and the inside's checkbox beside it.
                    self.reveal_mark(ui, id::panel_edge_color, &r);
                    self.reveal_mark(ui, id::panel_edge_inside, &r);
                });
                // Equipotential lines (coloring plan C10): they read the distance estimate too.
                let r = ui
                    .add_enabled(
                        has_de,
                        egui::Checkbox::new(&mut self.effects.grid, tr!(panel_equipotentials)),
                    )
                    .on_hover_text(tr!(panel_equipotentials_hover))
                    .on_disabled_hover_text(&no_de);
                self.reveal_mark(ui, id::panel_equipotentials, &r);
                // The rays (D1): with the lines above, a mesh; alone, rays. The rows below are both's.
                let r = ui
                    .add_enabled(
                        has_de,
                        egui::Checkbox::new(&mut self.coloring.rays, tr!(panel_equipotential_rays)),
                    )
                    .on_hover_text(tr!(panel_equipotential_rays_hover))
                    .on_disabled_hover_text(&no_de);
                self.reveal_mark(ui, id::panel_equipotential_rays, &r);
                ui.add_enabled_ui(has_de && (self.effects.grid || self.coloring.rays), |ui| {
                    let d = fractadyne_state::ColoringSpec::default();
                    let r = labelled(ui, &tr!(panel_equipotential_spacing), |ui| {
                        ui.add(
                            egui::Slider::new(
                                &mut self.effects.grid_spacing,
                                crate::slider_range::GRID_SPACING,
                            )
                            .logarithmic(true)
                            .suffix(" px"),
                        )
                    });
                    self.reveal_mark(ui, id::panel_equipotential_spacing, &r);
                    if slider_double_clicked(&r) {
                        self.effects.grid_spacing = d.equipotential_spacing;
                    }
                    r.on_hover_text(format!(
                        "{}\n\n{}",
                        tr!(panel_equipotential_spacing_hover),
                        tr!(panel_double_click_reset)
                    ));
                    let r = labelled(ui, &tr!(panel_equipotential_width), |ui| {
                        ui.add(
                            egui::Slider::new(
                                &mut self.effects.grid_width,
                                crate::slider_range::GRID_WIDTH,
                            )
                            .logarithmic(true)
                            .suffix(" px"),
                        )
                    });
                    self.reveal_mark(ui, id::panel_equipotential_width, &r);
                    if slider_double_clicked(&r) {
                        self.effects.grid_width = d.equipotential_width;
                    }
                    r.on_hover_text(format!(
                        "{}\n\n{}",
                        tr!(panel_equipotential_width_hover),
                        tr!(panel_double_click_reset)
                    ));
                    let r = labelled(ui, &tr!(panel_equipotential_strength), |ui| {
                        ui.add(egui::Slider::new(
                            &mut self.effects.grid_strength,
                            crate::slider_range::GRID_STRENGTH,
                        ))
                    });
                    self.reveal_mark(ui, id::panel_equipotential_strength, &r);
                    if slider_double_clicked(&r) {
                        self.effects.grid_strength = d.equipotential_strength;
                    }
                    r.on_hover_text(tr!(panel_double_click_reset));
                    let r = ui
                        .scope(|ui| {
                            labelled(ui, &tr!(panel_equipotential_color), |ui| {
                                if let Some(c) = crate::color_swatch(
                                    ui,
                                    egui::Id::new("panel_equipotential_color"),
                                    self.effects.grid_color,
                                    &tr!(panel_equipotential_color_hover),
                                ) {
                                    self.effects.grid_color = c;
                                }
                            })
                        })
                        .response;
                    self.reveal_mark(ui, id::panel_equipotential_color, &r);
                });
            });
        self.note_section(ui, Section::Effects, &effects);
        if self.dialogs.uitest_effects_scroll && self.dialogs.uitest_effects_open == Some(true) {
            effects.header_response.scroll_to_me(Some(egui::Align::Min));
        }
    }

    /// The control panel's Overlays section.
    fn overlays_section(&mut self, ui: &mut egui::Ui) {
        let open = self.section_open(ui, Section::Overlays, None);
        let overlays_in_use = self.anim.show_orbits
            || self.dialogs.minimap
            || self.render_cfg.show_timestamp
            || self.blinken.size != crate::blinken::Size::Off;
        let section = egui::CollapsingHeader::new(tr!(panel_section_overlays))
            .id_salt("fractadyne.panel.overlays")
            .default_open(overlays_in_use)
            .open(open)
            .show(ui, |ui| {
                self.orbit_overlay_checkbox(ui);
                ui.add_enabled_ui(self.anim.show_orbits, |ui| {
                    ui.checkbox(
                        &mut self.anim.orbit_normalize,
                        tr!(menu_tools_orbits_normalize),
                    )
                    .on_hover_text(tr!(menu_tools_orbits_normalize_hover));
                    let r = ui
                        .checkbox(&mut self.anim.orbit_anim, tr!(panel_orbit_anim))
                        .on_hover_text(tr!(panel_orbit_anim_hover));
                    self.reveal_mark(ui, id::panel_orbit_anim, &r);
                    let r = labelled(ui, &tr!(panel_orbit_speed), |ui| {
                        ui.add_enabled(
                            self.anim.orbit_anim,
                            egui::Slider::new(&mut self.anim.orbit_anim_speed, 1.0..=40.0)
                                .suffix("/s"),
                        )
                    });
                    self.reveal_mark(ui, id::panel_orbit_speed, &r);
                });
                self.minimap_checkbox(ui);
                // Every overlay in one place (design/command-palette.md §4.4, stage B4): the
                // elapsed-time clock, and the live render panel's size and opacity. The View menu
                // keeps the clock's switch and the panel's sizes; the opacity slider was in its menu,
                // and a slider does not belong in one.
                ui.checkbox(
                    &mut self.render_cfg.show_timestamp,
                    tr!(menu_view_timestamp),
                )
                .on_hover_text(tr!(menu_view_timestamp_hover));
                {
                    use crate::blinken::Size;
                    let sizes = [
                        (
                            Size::Off,
                            tr!(menu_view_live_off),
                            tr!(menu_view_live_off_hover),
                        ),
                        (
                            Size::Strip,
                            tr!(menu_view_live_strip),
                            tr!(menu_view_live_strip_hover),
                        ),
                        (
                            Size::Panel,
                            tr!(menu_view_live_panel_size),
                            tr!(menu_view_live_panel_size_hover),
                        ),
                        (
                            Size::Full,
                            tr!(menu_view_live_full),
                            tr!(menu_view_live_full_hover),
                        ),
                    ];
                    let shown = sizes
                        .iter()
                        .find(|(s, ..)| *s == self.blinken.size)
                        .map(|(_, l, _)| l.clone())
                        .unwrap_or_default();
                    labelled(ui, &tr!(menu_view_live_panel), |ui| {
                        egui::ComboBox::from_id_salt("fractadyne.panel.live_panel")
                            .selected_text(shown)
                            .show_ui(ui, |ui| {
                                for (size, label, tip) in sizes {
                                    ui.selectable_value(&mut self.blinken.size, size, label)
                                        .on_hover_text(tip);
                                }
                            })
                            .response
                    })
                    .on_hover_text(tr!(menu_view_live_panel_hover));
                    // Its opacity, under it: grayed while there is no panel to see through.
                    let r = labelled(ui, &tr!(menu_view_live_opacity), |ui| {
                        ui.add_enabled(
                            self.blinken.size != Size::Off,
                            egui::Slider::new(&mut self.blinken.opacity, 0.3..=1.0),
                        )
                    });
                    self.reveal_mark(ui, id::menu_view_live_opacity, &r);
                }
            });
        self.note_section(ui, Section::Overlays, &section);
    }
}
