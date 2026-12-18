//! The Settings window (File ▸ Settings…, design/command-palette.md §4.1, stage B1): the app's
//! preferences in one window, in place of the File menu's Settings submenu and the control panel's
//! Advanced section. Its groups: Display, Rendering, Files, Updates, then Reset application state,
//! red and last.
//!
//! The Welcome window's first-run choices (theme, the "Fd" mark, updates, language) draw with the
//! functions here, so each is one control in both places. Every row calls `reveal_mark`, so Ctrl+P
//! can open the window and ring it, as it does a control panel row.

use crate::i18n::id;
use crate::theme::ThemeMode;
use crate::ui::command_palette::Section;
use crate::ui::labelled_at;
use crate::update::UpdateTrack;
use crate::{FractadyneApp, SnapshotMode};

/// The window's label column, in points: wider than the panel's, for labels such as "UI scale (font
/// size)" that the panel never had to fit.
pub(crate) const COLUMN: f32 = 176.0;

/// A group's heading. The unit tests find each group's rows between its heading and the next.
///
/// ⭐⭐A heading set in the same font, weight and color as the rows below it is not a heading: it
/// is the first row (the user, 2026-09-06, of the File ▸ Settings submenu this window replaces).
/// Bold, with room above it, so the groups read as groups.
fn group_heading(ui: &mut egui::Ui, s: Section) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(crate::i18n::text(s.name_id())).strong());
}

impl FractadyneApp {
    pub(crate) fn draw_settings_window(&mut self, ctx: &egui::Context) {
        if !self.dialogs.settings_open {
            self.perf.layout.settings_window = None;
            return;
        }
        let mut open = true;
        let mut fits = true;
        let shown = egui::Window::new(tr!(menu_file_settings))
            .id(egui::Id::new("fractadyne.settings"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(470.0)
            .show(ctx, |ui| {
                // A short window scrolls; at 1280x800 every row shows at once (the walk checks).
                // ⛔`min_scrolled_height` too: a window keeps the size it had, and a scroll area takes
                // only the height it is given, so without it the window never grew past where it
                // started and Updates' second row and Reset were below the fold (the walk, 12-18).
                let max_h = (ctx.screen_rect().height() - 140.0).max(160.0);
                let out = egui::ScrollArea::vertical()
                    .max_height(max_h)
                    .min_scrolled_height(max_h)
                    .show(ui, |ui| self.settings_rows(ui));
                fits = out.content_size.y <= out.inner_rect.height() + 0.5;
            });
        if let Some(w) = shown {
            self.perf.layout.settings_window = Some((w.response.rect, fits));
        }
        self.dialogs.settings_open &= open;
    }

    fn settings_rows(&mut self, ui: &mut egui::Ui) {
        group_heading(ui, Section::Display);
        let r = labelled_at(ui, COLUMN, &tr!(menu_settings_theme), |ui| {
            self.theme_choice(ui)
        });
        self.reveal_mark(ui, id::menu_settings_theme, &r);
        let r = labelled_at(ui, COLUMN, &tr!(menu_settings_ui_scale), |ui| {
            let pct = |v: f32| tr!(common_percent, value = (v * 100.0).round() as i32);
            egui::ComboBox::from_id_salt("fractadyne.settings.ui_scale")
                .selected_text(pct(self.ui_scale))
                .show_ui(ui, |ui| {
                    for v in [0.8_f32, 0.9, 1.0, 1.1, 1.25, 1.5] {
                        if ui
                            .selectable_label((self.ui_scale - v).abs() < 0.01, pct(v))
                            .clicked()
                        {
                            self.ui_scale = v;
                        }
                    }
                })
                .response
        });
        self.reveal_mark(ui, id::menu_settings_ui_scale, &r);
        let r = labelled_at(ui, COLUMN, &tr!(menu_settings_fps), |ui| {
            let name = |v: Option<f64>| match v {
                None => tr!(menu_settings_fps_uncapped),
                Some(f) => tr!(menu_settings_fps_n, fps = f.round() as i32),
            };
            egui::ComboBox::from_id_salt("fractadyne.settings.fps")
                .selected_text(name(self.fps_cap))
                .show_ui(ui, |ui| {
                    for v in [None, Some(30.0), Some(60.0), Some(120.0)] {
                        if ui.selectable_label(self.fps_cap == v, name(v)).clicked() {
                            self.fps_cap = v;
                        }
                    }
                })
                .response
        });
        self.reveal_mark(ui, id::menu_settings_fps, &r);
        let r = labelled_at(ui, COLUMN, &tr!(welcome_language), |ui| {
            let r = self.language_combo(ui, "fractadyne.settings.language");
            if ui.button(tr!(language_more)).clicked() {
                self.language.window_open = true;
            }
            r
        });
        self.reveal_mark(ui, id::welcome_language, &r);
        let r = self.watermark_checkbox(ui);
        self.reveal_mark(ui, id::menu_view_watermark, &r);

        group_heading(ui, Section::Rendering);
        // Live-render work budget: detail-vs-speed for the deep-zoom preview.
        let r = labelled_at(ui, COLUMN, &tr!(panel_work_budget), |ui| {
            ui.add(
                egui::Slider::new(&mut self.render_cfg.work_budget_scale, 0.25..=8.0)
                    .suffix("×")
                    .logarithmic(true),
            )
        })
        .on_hover_text(tr!(panel_work_budget_hover));
        self.reveal_mark(ui, id::panel_work_budget, &r);
        // Motion sharpness floor: cap how pixelated a continuous deep zoom is allowed to get.
        let r = labelled_at(ui, COLUMN, &tr!(panel_min_motion_res), |ui| {
            ui.add(
                egui::Slider::new(&mut self.render_cfg.min_motion_res, 0.30..=1.0)
                    .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                    .custom_parser(|s| {
                        s.trim().trim_end_matches('%').parse::<f64>().ok().map(|v| {
                            if v > 1.0 {
                                v / 100.0
                            } else {
                                v
                            }
                        })
                    }),
            )
        })
        .on_hover_text(tr!(panel_min_motion_res_hover));
        self.reveal_mark(ui, id::panel_min_motion_res, &r);
        // KF-style stepping: hold the last detailed frame (geometrically tracked) through motion
        // instead of rendering coarse intermediate frames.
        let r = ui
            .checkbox(&mut self.render_cfg.prefer_detail, tr!(panel_prefer_detail))
            .on_hover_text(tr!(panel_prefer_detail_hover));
        self.reveal_mark(ui, id::panel_prefer_detail, &r);
        // Another graphics card for the settle's supersampling (design/multi-gpu-live.md L2).
        self.second_gpu_row(ui);
        // The accelerators, whose names mean little without the theory: on by default, and safe to
        // leave alone.
        let r = ui
            .checkbox(&mut self.render_cfg.use_bla, tr!(panel_bla))
            .on_hover_text(tr!(panel_bla_hover));
        self.reveal_mark(ui, id::panel_bla, &r);
        let r = ui
            .checkbox(&mut self.render_cfg.series_approx, tr!(panel_series_approx))
            .on_hover_text(tr!(panel_series_approx_hover));
        self.reveal_mark(ui, id::panel_series_approx, &r);

        group_heading(ui, Section::Files);
        // What the camera button does. The first press asks; this is where the answer lives
        // afterwards, so "don't ask again" is never a trap.
        let r = labelled_at(ui, COLUMN, &tr!(menu_settings_snapshot), |ui| {
            self.snapshot_choice(ui)
        });
        self.reveal_mark(ui, id::menu_settings_snapshot, &r);
        let r = ui
            .checkbox(&mut self.render_cfg.finish_sound, tr!(panel_finish_sound))
            .on_hover_text(tr!(panel_finish_sound_hover));
        self.reveal_mark(ui, id::panel_finish_sound, &r);
        // Opens another window, so no verb of its own and no icon.
        if ui
            .button(tr!(menu_settings_refcache))
            .on_hover_text(tr!(menu_settings_refcache_hover))
            .clicked()
        {
            self.dialogs.orbit_cache_open = true;
        }

        group_heading(ui, Section::Updates);
        let r = labelled_at(ui, COLUMN, &tr!(settings_update_track), |ui| {
            self.update_track_choice(ui)
        });
        self.reveal_mark(ui, id::settings_update_track, &r);
        let r = self.update_on_launch_checkbox(ui);
        self.reveal_mark(ui, id::menu_settings_updates_on_launch, &r);

        // Red and last, its own confirmation unchanged: it deletes everything, bookmarks included.
        ui.add_space(8.0);
        ui.separator();
        let red = ui.visuals().error_fg_color;
        let label = format!("{}  {}", crate::icons::RESET_APP, tr!(menu_file_reset));
        if ui
            .add(egui::Button::new(egui::RichText::new(label).color(red)))
            .on_hover_text(tr!(menu_file_reset_hover))
            .clicked()
        {
            self.dialogs.reset_confirm_open = true;
        }
    }

    /// Dark or Light, applied at once. The Welcome window's and the Settings window's one control.
    pub(crate) fn theme_choice(&mut self, ui: &mut egui::Ui) -> egui::Response {
        let mut row: Option<egui::Response> = None;
        for m in [ThemeMode::Dark, ThemeMode::Light] {
            let r = ui.selectable_label(self.theme == m, m.label());
            if r.clicked() {
                self.theme = m;
                crate::theme::apply_theme(ui.ctx(), m);
            }
            row = Some(match row {
                Some(o) => o.union(r),
                None => r,
            });
        }
        row.expect("two themes")
    }

    /// The "Fd" mark, on the live view and in exports: one switch, the Welcome window's and the
    /// Settings window's (it was two, View's and the Welcome window's, and showed only with both on).
    pub(crate) fn watermark_checkbox(&mut self, ui: &mut egui::Ui) -> egui::Response {
        ui.checkbox(&mut self.watermark, tr!(menu_view_watermark))
            .on_hover_text(tr!(menu_view_watermark_hover))
    }

    /// Whether the app asks GitHub for a newer release when it starts: the one consent item of the
    /// Welcome window, and the Settings window's.
    pub(crate) fn update_on_launch_checkbox(&mut self, ui: &mut egui::Ui) -> egui::Response {
        ui.checkbox(
            &mut self.update_check_on_launch,
            tr!(menu_settings_updates_on_launch),
        )
        .on_hover_text(tr!(menu_settings_updates_on_launch_hover))
    }

    /// Stable or Beta: which releases count as an update.
    pub(crate) fn update_track_choice(&mut self, ui: &mut egui::Ui) -> egui::Response {
        let mut row: Option<egui::Response> = None;
        for t in UpdateTrack::ALL {
            let r = ui
                .selectable_value(&mut self.update_track, t, t.label())
                .on_hover_text(match t {
                    UpdateTrack::Stable => tr!(menu_settings_updates_stable_hover),
                    UpdateTrack::Beta => tr!(menu_settings_updates_beta_hover),
                });
            row = Some(match row {
                Some(o) => o.union(r),
                None => r,
            });
        }
        row.expect("two tracks")
    }

    /// What the camera button (Ctrl+S) does: ask, save the screen, or render.
    fn snapshot_choice(&mut self, ui: &mut egui::Ui) -> egui::Response {
        let mut row: Option<egui::Response> = None;
        for m in SnapshotMode::ALL {
            let r = ui
                .selectable_value(&mut self.snapshot_mode, m, m.label())
                .on_hover_text(match m {
                    SnapshotMode::Ask => tr!(menu_settings_snapshot_ask_hover),
                    SnapshotMode::Screen => tr!(menu_settings_snapshot_screen_hover),
                    SnapshotMode::Render => tr!(menu_settings_snapshot_render_hover),
                });
            row = Some(match row {
                Some(o) => o.union(r),
                None => r,
            });
        }
        row.expect("three modes")
    }
}
