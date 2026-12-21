//! A setting's state and its reveal: whether its row is drawn, its switch, the palette's setting entries, showing a row (its section opened, the row scrolled to and ringed), and the sections' open state.

use super::*;

impl FractadyneApp {
    /// Why a setting's row is not drawn now, and the row that would bring it back (`None` when
    /// nothing in the panel does: another family, the dual view). `None` when it is drawn, perhaps
    /// grayed, which the panel itself explains.
    pub(crate) fn setting_hidden(&self, st: &Setting) -> Option<(String, Option<Msg>)> {
        let family = self.fractal.display_name();
        let not_for = || {
            Some((
                tr!(cmd_palette_not_for_family, family = family.as_str()),
                None,
            ))
        };
        let life = self.fractal == FractalKind::Life;
        let needs = |m: ColorMethod| {
            Some((
                tr!(cmd_palette_needs_method, method = m.label()),
                Some(id::panel_method),
            ))
        };
        match st.shown {
            Shown::Always => None,
            Shown::EscapeTime if !self.fractal.is_escape_time() => not_for(),
            Shown::NotLife if life => not_for(),
            Shown::BandRows
            | Shown::StripeRows
            | Shown::OrbitShape
            | Shown::Trap
            | Shown::AngleRows
                if life =>
            {
                not_for()
            }
            Shown::BandRows if !self.band_rows_shown() => {
                if self.coloring.color_method != ColorMethod::Smooth {
                    needs(ColorMethod::Smooth)
                } else {
                    Some((
                        tr!(coloring_needs_statistics, family = family.as_str()),
                        None,
                    ))
                }
            }
            Shown::StripeRows if !self.stripe_rows_shown() => needs(ColorMethod::Stripe),
            Shown::OrbitShape if !self.orbit_shape_rows_shown() => needs(ColorMethod::OrbitShape),
            Shown::Trap if !self.trap_row_shown() => needs(ColorMethod::OrbitTrap),
            Shown::AngleRows if !self.angle_rows_shown() => Some((
                tr!(coloring_needs_statistics, family = family.as_str()),
                None,
            )),
            Shown::Dual if !self.dual => {
                let path = format!(
                    "{} ▸ {} ▸ {}",
                    tr!(menu_fractal),
                    tr!(menu_show),
                    tr!(menu_show_both)
                );
                Some((tr!(cmd_palette_needs_dual, path = path), None))
            }
            Shown::Masses if !self.fractal.takes_masses() => not_for(),
            _ => None,
        }
    }

    /// An on/off setting's state.
    pub(crate) fn flip_state(&self, f: Flip) -> bool {
        match f {
            Flip::SnapZoom => self.render_cfg.snap_zoom,
            Flip::ClickZoomSnap => self.click_zoom_snap,
            Flip::ZoomTarget => self.render_cfg.show_zoom_target,
            Flip::StripeTail => self.coloring.stripe_tail,
            Flip::BinaryDecomposition => self.coloring.binary_decomposition,
            Flip::PaletteAa => self.coloring.palette_aa,
            Flip::Oklab => self.coloring.palette_oklab,
            Flip::Normalize => self.coloring.normalize_live,
            Flip::FitRange => self.coloring.normalize_fit,
            Flip::JuliaLinked => self.coloring.julia_linked,
            Flip::AutoIter => self.render_cfg.auto_iter,
            Flip::Light => self.effects.light,
            Flip::LightSteep => self.effects.light_steep,
            Flip::RotateLight => self.effects.light_anim,
            Flip::Glow => self.effects.de,
            Flip::AnimateGlow => self.effects.de_anim,
            Flip::Edge => self.effects.edge,
            Flip::EdgeInside => self.effects.edge_inside,
            Flip::Equipotentials => self.effects.grid,
            Flip::Rays => self.coloring.rays,
            Flip::OrbitAnim => self.anim.orbit_anim,
            Flip::Bla => self.render_cfg.use_bla,
            Flip::SeriesApprox => self.render_cfg.series_approx,
            Flip::GlitchCorrect => self.render_cfg.glitch_correct,
            Flip::FinishSound => self.render_cfg.finish_sound,
            Flip::PreferDetail => self.render_cfg.prefer_detail,
            Flip::Watermark => self.watermark,
            Flip::UpdateOnLaunch => self.update_check_on_launch,
        }
    }

    /// The field an on/off setting's checkbox writes.
    fn flip_field(&mut self, f: Flip) -> &mut bool {
        match f {
            Flip::SnapZoom => &mut self.render_cfg.snap_zoom,
            Flip::ClickZoomSnap => &mut self.click_zoom_snap,
            Flip::ZoomTarget => &mut self.render_cfg.show_zoom_target,
            Flip::StripeTail => &mut self.coloring.stripe_tail,
            Flip::BinaryDecomposition => &mut self.coloring.binary_decomposition,
            Flip::PaletteAa => &mut self.coloring.palette_aa,
            Flip::Oklab => &mut self.coloring.palette_oklab,
            Flip::Normalize => &mut self.coloring.normalize_live,
            Flip::FitRange => &mut self.coloring.normalize_fit,
            Flip::JuliaLinked => &mut self.coloring.julia_linked,
            Flip::AutoIter => &mut self.render_cfg.auto_iter,
            Flip::Light => &mut self.effects.light,
            Flip::LightSteep => &mut self.effects.light_steep,
            Flip::RotateLight => &mut self.effects.light_anim,
            Flip::Glow => &mut self.effects.de,
            Flip::AnimateGlow => &mut self.effects.de_anim,
            Flip::Edge => &mut self.effects.edge,
            Flip::EdgeInside => &mut self.effects.edge_inside,
            Flip::Equipotentials => &mut self.effects.grid,
            Flip::Rays => &mut self.coloring.rays,
            Flip::OrbitAnim => &mut self.anim.orbit_anim,
            Flip::Bla => &mut self.render_cfg.use_bla,
            Flip::SeriesApprox => &mut self.render_cfg.series_approx,
            Flip::GlitchCorrect => &mut self.render_cfg.glitch_correct,
            Flip::FinishSound => &mut self.render_cfg.finish_sound,
            Flip::PreferDetail => &mut self.render_cfg.prefer_detail,
            Flip::Watermark => &mut self.watermark,
            Flip::UpdateOnLaunch => &mut self.update_check_on_launch,
        }
    }

    /// The palette's entries for the settings. A row under a heading inside its section shows the
    /// heading in its place, and is found by the heading and its label together too.
    pub(crate) fn setting_entries(&self) -> Vec<Entry> {
        let script = crate::i18n::active().script.clone();
        SETTINGS
            .iter()
            .enumerate()
            .map(|(i, st)| {
                let name = crate::i18n::text(st.name);
                let section = st.section.place();
                let (place, alias, english) = match st.group {
                    None => (section, String::new(), english_of(st.name)),
                    Some(g) => {
                        let heading = crate::i18n::text(g);
                        let english = english_of(st.name);
                        (
                            format!("{section} ▸ {heading}"),
                            heading_and_label(&script, &heading, &name),
                            if english.is_empty() {
                                english
                            } else {
                                heading_and_label("Latn", &english_of(g), &english)
                            },
                        )
                    }
                };
                Entry {
                    id: format!("setting.{}", st.id),
                    kind: Kind::Setting,
                    name,
                    english,
                    alias,
                    hint: st.hint.map(crate::i18n::text).unwrap_or_default(),
                    place,
                    keys: "",
                    state: st.flip.map(|f| self.flip_state(f)),
                    unavailable: self.setting_hidden(st).map(|(why, _)| why),
                    action: Action::Setting(i),
                }
            })
            .collect()
    }

    /// Shows a setting where it lives: the panel (or the window) opened, its section opened, its row
    /// scrolled to and ringed. A setting its context hides shows the row that brings it back, if
    /// the panel has one.
    pub(crate) fn reveal_setting(&mut self, ctx: &egui::Context, i: usize) {
        let st = SETTINGS[i];
        let (section, mark) = match self.setting_hidden(&st) {
            None => (st.section, st.name),
            Some((_, Some(instead))) => (Section::Coloring, instead),
            Some((_, None)) => return,
        };
        match section.host() {
            Host::Panel => self.dialogs.right_panel_open = true,
            Host::Settings => self.dialogs.settings_open = true,
            Host::Export => self.export.open = true,
        }
        self.cmd_palette.reveal = Some(Reveal {
            section,
            mark,
            since: ctx.input(|i| i.time),
        });
        self.cmd_palette.revealed = None;
        ctx.request_repaint();
    }

    /// Flips an on/off setting, as its checkbox does.
    pub(crate) fn flip_setting(&mut self, f: Flip) {
        let v = self.flip_field(f);
        *v = !*v;
    }

    /// A section header's `open` this frame: a reveal aimed at it first, then the walk's own, then,
    /// once when the panel first draws, the state the session kept.
    pub(crate) fn section_open(
        &self,
        ui: &egui::Ui,
        s: Section,
        walk: Option<bool>,
    ) -> Option<bool> {
        if let Some(r) = self.cmd_palette.reveal {
            if r.section == s && ui.ctx().input(|i| i.time) - r.since < REVEAL_SCROLL_S {
                return Some(true);
            }
        }
        if walk.is_some() {
            return walk;
        }
        if !self.panel_sections.applied {
            return self.panel_sections.open.get(s.key()).copied();
        }
        None
    }

    /// Keeps a section's open state for the session, and lets a reveal ring its header.
    pub(crate) fn note_section<R>(
        &mut self,
        ui: &egui::Ui,
        s: Section,
        r: &egui::CollapsingResponse<R>,
    ) {
        self.panel_sections
            .open
            .insert(s.key().to_string(), r.openness > 0.5);
        self.reveal_mark(ui, s.name_id(), &r.header_response);
    }

    /// Rings a control panel row when it is the one being revealed (design §3.6), and scrolls to
    /// it while its section opens. Each row a setting names calls this once with its label's
    /// message. ⛔Paints only: a ring that took room would move the rows under the pointer.
    pub(crate) fn reveal_mark(&mut self, ui: &egui::Ui, mark: Msg, resp: &egui::Response) {
        let Some(r) = self.cmd_palette.reveal else {
            return;
        };
        if r.mark != mark {
            return;
        }
        let now = ui.ctx().input(|i| i.time);
        let left = ui.max_rect().left().min(resp.rect.left());
        let row =
            egui::Rect::from_x_y_ranges(left..=resp.rect.right(), resp.rect.y_range()).expand(2.0);
        if now - r.since < REVEAL_SCROLL_S {
            ui.scroll_to_rect(row, Some(egui::Align::Center));
        }
        let fade = (1.0 - ((now - r.since) / REVEAL_S).clamp(0.0, 1.0)) as f32;
        let color = ui.visuals().selection.stroke.color.gamma_multiply(fade);
        ui.painter().rect_stroke(
            row,
            4.0,
            egui::Stroke::new(2.0_f32, color),
            egui::StrokeKind::Outside,
        );
        self.cmd_palette.revealed = Some((mark, row, ui.clip_rect().contains_rect(row)));
        ui.ctx().request_repaint();
    }

    /// Ends a reveal once its ring has faded.
    pub(crate) fn reveal_tick(&mut self, ctx: &egui::Context) {
        if let Some(r) = self.cmd_palette.reveal {
            if ctx.input(|i| i.time) - r.since > REVEAL_S {
                self.cmd_palette.reveal = None;
            }
        }
    }
}
