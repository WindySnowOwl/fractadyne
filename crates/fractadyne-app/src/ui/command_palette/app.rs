//! The app's side of the palette: building the entries, running a command, the menu and toolbar items that run one, and drawing the palette.

use super::*;

impl FractadyneApp {
    /// Every entry, as things stand now: rebuilt each frame the palette is open, so a switch's
    /// state and what can run follow what the frame does.
    pub(crate) fn palette_entries(&self) -> Vec<Entry> {
        let mut v = Vec::with_capacity(220);
        for c in Cmd::ALL {
            v.push(self.cmd_entry(c));
        }
        // The three ways to show a formula (Fractal ▸ Show), as the menu words them.
        let family = self.fractal.display_name();
        let can_julia = self.fractal.supports_julia();
        for (m, idn, name, hint, none) in [
            (
                ShowMode::Set,
                "show.set",
                tr!(menu_show_set, name = family.as_str()),
                tr!(menu_show_set_hover, name = family.as_str()),
                None,
            ),
            (
                ShowMode::Julia,
                "show.julia",
                tr!(menu_show_julia),
                tr!(menu_show_julia_hover, name = family.as_str()),
                Some(tr!(menu_show_julia_none, name = family.as_str())),
            ),
            (
                ShowMode::Both,
                "show.both",
                tr!(menu_show_both),
                tr!(menu_show_both_hover, name = family.as_str()),
                Some(tr!(menu_show_both_none, name = family.as_str())),
            ),
        ] {
            let english = match m {
                ShowMode::Set => String::new(),
                ShowMode::Julia => english_of(id::menu_show_julia),
                ShowMode::Both => english_of(id::menu_show_both),
            };
            v.push(Entry {
                id: idn.into(),
                kind: Kind::Command,
                name,
                english,
                alias: String::new(),
                hint,
                place: Home::Fractal.label(),
                keys: "",
                state: Some(self.show_mode() == m),
                unavailable: if can_julia { None } else { none },
                action: Action::Show(m),
            });
        }
        // The fractals, as the picker lists them; the custom formula is its own command.
        let mut kinds: Vec<FractalKind> = FractalKind::ALL
            .into_iter()
            .filter(|k| *k != FractalKind::Custom)
            .collect();
        for k in FractalKind::AUTOMATA
            .into_iter()
            .chain(FractalKind::LSYSTEMS)
        {
            if !kinds.contains(&k) {
                kinds.push(k);
            }
        }
        for k in kinds {
            v.push(Entry {
                id: format!("fractal.{}", k.name()),
                kind: Kind::Fractal,
                name: k.display_name(),
                english: String::new(),
                alias: String::new(),
                hint: k.menu_hint(),
                place: Home::Fractal.label(),
                keys: "",
                state: None,
                unavailable: None,
                action: Action::Fractal(k),
            });
        }
        // The coloring methods, grayed where the family cannot color by them, with the method
        // list's reason.
        let caps = self.caps_now();
        let family_name = self.fractal.display_name();
        for m in ColorMethod::ALL {
            let unavailable = m.lacks(caps).map(|l| match l {
                Lacks::DistanceEstimate => self.no_derivative_reason(),
                Lacks::OrbitStatistics => {
                    tr!(coloring_needs_statistics, family = family_name.clone())
                }
            });
            v.push(Entry {
                id: format!("method.{}", m.key()),
                kind: Kind::Method,
                name: m.label(),
                english: english_of(method_msg(m)),
                alias: String::new(),
                hint: crate::ui::method_list::group_label(m.group()),
                place: format!("{} ▸ {}", tr!(menu_color), tr!(menu_color_method)),
                keys: "",
                state: None,
                unavailable,
                action: Action::Method(m),
            });
        }
        // The palettes: the presets, the saved gradients, then the three of the Palette menu's end.
        let palette_place = format!("{} ▸ {}", tr!(menu_color), tr!(menu_color_palette));
        for (i, p) in fractadyne_color::PRESETS.iter().enumerate() {
            v.push(Entry {
                id: format!("palette.{}", p.id),
                kind: Kind::Palette,
                name: p.name.to_string(),
                english: String::new(),
                alias: String::new(),
                hint: String::new(),
                place: palette_place.clone(),
                keys: "",
                state: None,
                unavailable: None,
                action: Action::Preset(i),
            });
        }
        for (i, sg) in self.saved_gradients.iter().enumerate() {
            v.push(Entry {
                id: format!("gradient.{}", sg.name),
                kind: Kind::Palette,
                name: sg.name.clone(),
                english: String::new(),
                alias: String::new(),
                hint: String::new(),
                place: palette_place.clone(),
                keys: "",
                state: None,
                unavailable: None,
                action: Action::Saved(i),
            });
        }
        for (idn, name, msg, action) in [
            (
                "palette.custom",
                tr!(menu_color_custom),
                id::menu_color_custom,
                Action::Custom,
            ),
            (
                "palette.duotone",
                tr!(menu_color_duotone),
                id::menu_color_duotone,
                Action::Duotone,
            ),
            (
                "palette.binary",
                tr!(menu_color_binary),
                id::menu_color_binary,
                Action::Binary,
            ),
        ] {
            v.push(Entry {
                id: idn.into(),
                kind: Kind::Palette,
                name,
                english: english_of(msg),
                alias: String::new(),
                hint: if action == Action::Binary {
                    tr!(menu_color_binary_hover)
                } else {
                    String::new()
                },
                place: palette_place.clone(),
                keys: "",
                state: None,
                unavailable: None,
                action,
            });
        }
        // The places: the Navigate menu's landmarks and its exact points, then the bookmarks.
        for (i, (name, ..)) in crate::FAMOUS.iter().enumerate() {
            v.push(Entry {
                id: format!("place.{name}"),
                kind: Kind::Place,
                name: name.to_string(),
                english: String::new(),
                alias: String::new(),
                hint: String::new(),
                place: Home::Navigate.label(),
                keys: "",
                state: None,
                unavailable: None,
                action: Action::Landmark(i),
            });
        }
        let exact_place = format!("{} ▸ {}", tr!(menu_navigate), tr!(menu_navigate_exact));
        for (i, (name, ..)) in crate::EXPRESSION_POI.iter().enumerate() {
            v.push(Entry {
                id: format!("exact.{name}"),
                kind: Kind::Place,
                name: name.to_string(),
                english: String::new(),
                alias: String::new(),
                hint: String::new(),
                place: exact_place.clone(),
                keys: "",
                state: None,
                unavailable: None,
                action: Action::Exact(i),
            });
        }
        for (i, b) in self.bookmarks.iter().enumerate() {
            v.push(Entry {
                id: format!("bookmark.{}", b.name),
                kind: Kind::Bookmark,
                name: b.name.clone(),
                english: String::new(),
                alias: String::new(),
                hint: String::new(),
                place: Home::NavigateBookmarks.label(),
                keys: "",
                state: None,
                unavailable: None,
                action: Action::Bookmark(i),
            });
        }
        // The Help window's topics.
        for (i, english) in crate::help::SECTION_NAMES.iter().enumerate() {
            let name = crate::help::section_title(i);
            v.push(Entry {
                id: format!(
                    "help-topic.{}",
                    english.to_ascii_lowercase().replace(' ', "-")
                ),
                kind: Kind::Help,
                english: if name == *english {
                    String::new()
                } else {
                    english.to_string()
                },
                alias: String::new(),
                name,
                hint: String::new(),
                place: tr!(app_help_title),
                keys: "",
                state: None,
                unavailable: None,
                action: Action::Help(i),
            });
        }
        // The control panel's settings (stage A2).
        v.extend(self.setting_entries());
        v
    }

    /// A command's entry: its name and hover text as its menu item shows them now (a few change
    /// with the state, as the menu's do), its switch, and why it cannot run.
    pub(crate) fn cmd_entry(&self, c: Cmd) -> Entry {
        // ⭐Three names change with the state, and the English name searched changes with them:
        // in another language "extras back" found nothing after Turn off extras, and "turn off
        // extras" found the item that turns them back on (0.4.0-beta.5's language walks).
        let msg = match c {
            Cmd::AutoZoom if self.autopilot.active => id::menu_tools_autopilot_stop,
            Cmd::PauseAnimations if !self.anim.held.is_empty() => id::cmd_resume_animations,
            Cmd::Extras if self.extras_item() == crate::extras::ExtrasItem::TurnBackOn => id::menu_color_extras_back_on,
            _ => c.name_id(),
        };
        let name = match c {
            // What is running says so, as the menu item always did (stage A3).
            Cmd::RenderClient if self.farm_client.active() => {
                format!("{}  ({})", tr!(menu_file_render_client), tr!(menu_state_connected))
            }
            Cmd::ZoomVideo if self.zoom_video.child.is_some() => {
                format!("{}  ({})", tr!(menu_tools_render_zoom_video), tr!(menu_state_rendering))
            }
            Cmd::RenderTour if self.tour_render.child.is_some() => {
                format!("{}  ({})", tr!(menu_tools_render_tour), tr!(menu_state_rendering))
            }
            Cmd::RenderFarm if self.farm_controller.active() => {
                format!("{}  ({})", tr!(menu_tools_render_farm), tr!(menu_state_running))
            }
            Cmd::NextPalette => {
                tr!(
                    menu_toolbar_next_palette_hover,
                    name = fractadyne_color::PRESETS[self.coloring.palette_idx].name
                )
            }
            _ => crate::i18n::text(msg),
        };
        let english = match c {
            Cmd::NextPalette => String::new(),
            _ => english_of(msg),
        };
        let hint = match c {
            Cmd::Snapshot => self.snapshot_hover_text(),
            Cmd::CustomFormula => FractalKind::Custom.menu_hint(),
            Cmd::CheckUpdates => tr!(
                menu_help_check_updates_hover,
                track = self.update_track.as_str()
            ),
            Cmd::ClickZoom => {
                let factor = format!("{:.0}", self.render_cfg.click_zoom_factor);
                tr!(menu_toolbar_click_zoom_hover, factor = factor)
            }
            Cmd::Extras if self.extras_item() == crate::extras::ExtrasItem::TurnBackOn => tr!(menu_color_extras_back_on_hover),
            _ => c.hint_id().map(crate::i18n::text).unwrap_or_default(),
        };
        Entry {
            id: c.id().into(),
            kind: Kind::Command,
            name,
            english,
            alias: String::new(),
            hint,
            place: c.home().label(),
            keys: c.keys(),
            state: self.cmd_state(c),
            unavailable: self.cmd_unavailable(c),
            action: Action::Cmd(c),
        }
    }

    /// An on/off command's state, as its menu checkbox or toolbar toggle shows it.
    fn cmd_state(&self, c: Cmd) -> Option<bool> {
        Some(match c {
            Cmd::ControlPanel => self.dialogs.right_panel_open,
            Cmd::Minimap => self.dialogs.minimap,
            Cmd::PerfPanel => self.perf.enabled,
            Cmd::Timestamp => self.render_cfg.show_timestamp,
            Cmd::AutoZoom => self.autopilot.active,
            Cmd::OrbitOverlay => self.anim.show_orbits,
            Cmd::OrbitNormalize => self.anim.orbit_normalize,
            Cmd::ClickZoom => self.click_zoom,
            Cmd::Fullscreen => self.fullscreen,
            _ => return None,
        })
    }

    /// Why `c` cannot run now, in the words its menu item uses when it is grayed; the palette's
    /// own words where the menu item has none.
    fn cmd_unavailable(&self, c: Cmd) -> Option<String> {
        let generic = || Some(tr!(cmd_palette_unavailable));
        match c {
            Cmd::SaveLife if self.fractal != FractalKind::Life => generic(),
            Cmd::SaveLsystem | Cmd::ExportSvg if self.fractal != FractalKind::LSystem => generic(),
            Cmd::Undo if self.nav.undo.len() <= 1 => generic(),
            Cmd::Redo if self.nav.redo.is_empty() => generic(),
            Cmd::FindMinibrot | Cmd::Solver if !self.caps_now().nucleus_finder => {
                Some(if self.fractal.caps().nucleus_finder {
                    tr!(masses_no_solver)
                } else {
                    tr!(menu_tools_no_nucleus, name = self.fractal.display_name())
                })
            }
            Cmd::AutoZoom if !self.fractal.is_escape_time() => {
                Some(tr!(menu_autopilot_none, name = self.fractal.display_name()))
            }
            Cmd::AutoZoom if self.dual => Some(tr!(menu_autopilot_dual_hover)),
            Cmd::OrbitNormalize if !self.anim.show_orbits => generic(),
            Cmd::RenderTour if self.playback.is_none() && self.tour_render.child.is_none() => {
                generic()
            }
            Cmd::ClosePlayer if self.playback.is_none() => generic(),
            Cmd::RenderFarm if self.playback.is_none() && !self.farm_controller.active() => {
                generic()
            }
            Cmd::LastBenchmark if self.bench.report.is_none() => generic(),
            Cmd::Extras if self.extras_item() == crate::extras::ExtrasItem::NothingOn => Some(tr!(menu_color_extras_none)),
            Cmd::PauseAnimations
                if self.anim.held.is_empty() && self.animations_on().is_empty() =>
            {
                Some(tr!(animating_none))
            }
            _ => None,
        }
    }

    /// Runs `c` exactly as its menu item or toolbar button does.
    pub(crate) fn run_cmd(&mut self, ctx: &egui::Context, c: Cmd) {
        match c {
            Cmd::OpenView => self.open_view(ctx),
            Cmd::Gallery => {
                self.gallery.open = true;
                self.scan_gallery();
            }
            Cmd::Export => self.export.open = true,
            Cmd::Snapshot => self.snapshot(ctx),
            Cmd::OpenLife => self.life_open_file(),
            Cmd::LifeText => self.life.text_open = true,
            Cmd::SaveLife => self.life_save_file(),
            Cmd::OpenLsystem => self.lsystem_open_file(),
            Cmd::SaveLsystem => self.lsystem_save_file(),
            Cmd::ExportSvg => self.lsystem_export_svg(),
            Cmd::RenderClient => self.open_farm_client(),
            Cmd::Settings => self.dialogs.settings_open = true,
            Cmd::RefCache => self.dialogs.orbit_cache_open = true,
            Cmd::ResetApp => self.dialogs.reset_confirm_open = true,
            Cmd::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Cmd::CustomFormula => self.open_formula_dialog(),
            Cmd::FormulaLibrary => self.formula_library.open = true,
            Cmd::ZoomHome => {
                let now = ctx.input(|i| i.time);
                self.zoom_home(now);
            }
            Cmd::ResetView => self.reset_view(),
            Cmd::Undo => self.undo_view(),
            Cmd::Redo => self.redo_view(),
            Cmd::ControlPanel => self.dialogs.right_panel_open = !self.dialogs.right_panel_open,
            Cmd::Minimap => self.dialogs.minimap = !self.dialogs.minimap,
            Cmd::PerfPanel => self.perf.enabled = !self.perf.enabled,
            Cmd::Timestamp => self.render_cfg.show_timestamp = !self.render_cfg.show_timestamp,
            Cmd::LivePanel => self.blinken.cycle(),
            Cmd::PreviewMethods => self.method_sheet.open = true,
            Cmd::CustomColoring => self.color_hook_dialog.open = true,
            Cmd::BrowsePalettes => self
                .palette_browser
                .open_for(crate::ui::palette_browser::BrowserTarget::Outside),
            Cmd::EditGradient => self.coloring.palette_editor_open = true,
            Cmd::ResetColoring => self.reset_coloring_settings(),
            Cmd::Extras => self.press_extras(),
            Cmd::FindMinibrot => self.find_minibrot(ctx),
            Cmd::Solver => self.open_goto(),
            Cmd::AutoZoom => self.toggle_autopilot(ctx),
            Cmd::OrbitOverlay => self.anim.show_orbits = !self.anim.show_orbits,
            Cmd::OrbitNormalize => self.anim.orbit_normalize = !self.anim.orbit_normalize,
            Cmd::PlayTour => self.load_script(),
            Cmd::TourFromView => self.open_script_export(),
            Cmd::ZoomVideo => self.open_zoom_video(),
            Cmd::RenderTour => self.open_tour_render(),
            Cmd::ClosePlayer => self.stop_playback(),
            Cmd::RenderFarm => self.open_farm_controller(),
            Cmd::Benchmark => self.dialogs.bench_dialog_open = true,
            Cmd::LastBenchmark => self.dialogs.bench_open = true,
            Cmd::GoTo => self.open_goto(),
            Cmd::MisiExplorer => self.open_misiurewicz_explorer(),
            Cmd::Random => self.random_location(ctx),
            Cmd::ImportKfr => self.import_kfr(ctx),
            Cmd::Share => self.open_share(),
            Cmd::AddBookmark => self.add_bookmark(""),
            Cmd::ManageBookmarks => self.dialogs.bookmarks_open = true,
            Cmd::HelpReference => self.dialogs.help_open = true,
            Cmd::Welcome => self.dialogs.welcome_open = true,
            Cmd::Diagnostics => self.diagnostics.open = true,
            Cmd::Report => self.report.open = true,
            Cmd::Accelerated => self.dialogs.accelerated_open = true,
            Cmd::CheckUpdates => self.start_update_check(true),
            Cmd::Languages => self.language.window_open = true,
            Cmd::ZoomIn => self.zoom_center(crate::TOOLBAR_ZOOM_IN_FACTOR),
            Cmd::ZoomOut => self.zoom_center(crate::TOOLBAR_ZOOM_OUT_FACTOR),
            Cmd::ClickZoom => self.click_zoom = !self.click_zoom,
            Cmd::NextPalette => {
                self.coloring.palette_idx =
                    (self.coloring.palette_idx + 1) % fractadyne_color::PRESETS.len();
            }
            Cmd::Fullscreen => {
                self.fullscreen = !self.fullscreen;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
            }
            // As P does.
            Cmd::PauseAnimations => {
                self.forget_stopped_animations();
                self.toggle_pause_animations();
            }
        }
    }

    /// A command's menu item, drawn from the table (stage A3, design §3.8): its icon, its name as
    /// the palette shows it now, its keys, its hover text, grayed with the reason it cannot run (or
    /// left out, `Cmd::hidden_when_unavailable`), ticked when it is a switch. A click runs it as the
    /// palette does (`run_cmd`); a command's item closes the menu, a switch's leaves it open.
    pub(crate) fn menu_cmd(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, c: Cmd) {
        let e = self.cmd_entry(c);
        if e.unavailable.is_some() && c.hidden_when_unavailable() {
            return;
        }
        let mut label = match c.menu_icon() {
            Some(icon) => format!("{icon}  {}", e.name),
            None => e.name.clone(),
        };
        if !e.keys.is_empty() {
            label = format!("{label}  ({})", e.keys);
        }
        let enabled = e.unavailable.is_none();
        // Auto-zoom's item is a start/stop button named by what it does now ("Stop auto-zoom"),
        // as it always was; the toolbar's button is lit while it runs.
        let switch = e.state.filter(|_| c != Cmd::AutoZoom);
        let mut r = match switch {
            Some(on) => {
                let mut on = on;
                ui.add_enabled(enabled, egui::Checkbox::new(&mut on, label))
            }
            None => ui.add_enabled(enabled, egui::Button::new(label)),
        };
        if !e.hint.is_empty() {
            r = r.on_hover_text(&e.hint);
        }
        if let Some(why) = &e.unavailable {
            r = r.on_disabled_hover_text(why);
        }
        // The item `--uitest`'s `menu-switch` and `menu-command` steps click (stage A3).
        if self.harness.uitest_menu_target == Some(c) {
            self.perf.layout.menu_item = Some(r.rect);
        }
        if r.clicked() {
            self.run_cmd(ctx, c);
            if switch.is_none() {
                ui.close_menu();
            }
        }
    }

    /// A command's toolbar button, drawn from the table (stage A3): its icon, lit while a switch is
    /// on, grayed with the reason it cannot run, and the toolbar's own hover text
    /// (`Self::tool_hint`). A click runs it as the palette does. Returns its response; nothing for a
    /// command this family's bar leaves out (`Cmd::off_toolbar_for`).
    pub(crate) fn tool_cmd(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, c: Cmd) -> Option<egui::Response> {
        if c.off_toolbar_for(self.fractal) {
            return None;
        }
        let e = self.cmd_entry(c);
        let icon = c.tool_icon().unwrap_or("?");
        let enabled = e.unavailable.is_none();
        // `add_enabled` on the widget, never `add_enabled_ui` round it: the bar is one wrapping row,
        // and a nested `Ui` is clipped at the window's edge instead of wrapping (2026-09-07).
        let mut r = match e.state {
            Some(on) => ui.add_enabled(enabled, egui::SelectableLabel::new(on, icon)),
            None => ui.add_enabled(enabled, egui::Button::new(icon)),
        };
        r = r.on_hover_text(self.tool_hint(c));
        if let Some(why) = &e.unavailable {
            r = r.on_disabled_hover_text(why);
        }
        if r.clicked() {
            self.run_cmd(ctx, c);
        }
        Some(r)
    }

    /// A toolbar button's hover text: the button shows an icon alone, so its text names it first.
    pub(crate) fn tool_hint(&self, c: Cmd) -> String {
        match c {
            Cmd::OpenView => tr!(menu_toolbar_open_hover),
            Cmd::Gallery => tr!(menu_toolbar_gallery_hover),
            Cmd::Export => tr!(menu_toolbar_export_hover),
            Cmd::Snapshot => self.snapshot_hover_text(),
            Cmd::Share => tr!(menu_toolbar_share_hover),
            Cmd::ZoomIn => tr!(menu_toolbar_zoom_in_hover),
            Cmd::ZoomOut => tr!(menu_toolbar_zoom_out_hover),
            Cmd::ClickZoom => {
                let factor = format!("{:.0}", self.render_cfg.click_zoom_factor);
                let base = tr!(menu_toolbar_click_zoom_hover, factor = factor);
                if self.dual {
                    format!("{base} {}", tr!(menu_toolbar_click_zoom_dual))
                } else {
                    base
                }
            }
            Cmd::AutoZoom if self.autopilot.active => tr!(menu_toolbar_autopilot_running_hover),
            Cmd::AutoZoom => tr!(menu_toolbar_autopilot_hover),
            Cmd::ResetView => tr!(menu_toolbar_reset_hover),
            Cmd::ZoomHome => tr!(menu_toolbar_home_hover),
            Cmd::NextPalette => {
                tr!(menu_toolbar_next_palette_hover, name = fractadyne_color::PRESETS[self.coloring.palette_idx].name)
            }
            Cmd::PerfPanel => tr!(menu_view_perf_panel),
            Cmd::Fullscreen => tr!(menu_toolbar_fullscreen_hover),
            _ => self.cmd_entry(c).hint,
        }
    }

    /// Runs an entry's action, as its menu does. A setting is shown where it lives, or, chosen with
    /// Ctrl+Enter and on/off, switched as its checkbox does.
    fn run_palette_action(&mut self, ctx: &egui::Context, a: Action, ctrl: bool) {
        match a {
            Action::Setting(i) => match SETTINGS[i].flip {
                Some(f) if ctrl => self.flip_setting(f),
                _ => self.reveal_setting(ctx, i),
            },
            Action::Cmd(c) => self.run_cmd(ctx, c),
            Action::Fractal(k) => self.set_fractal(k),
            Action::Show(m) => self.set_show_mode(m),
            Action::Method(m) => self.coloring.color_method = m,
            Action::Preset(i) => {
                self.coloring.palette_idx = i;
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
            }
            Action::Saved(i) => self.apply_saved_gradient(i),
            Action::Custom => {
                if self.coloring.custom_palette.is_empty() {
                    self.coloring.custom_palette = self.preset_as_stops(self.coloring.palette_idx);
                }
                self.coloring.use_custom_palette = true;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
            }
            Action::Duotone => {
                self.coloring.use_duotone = true;
                self.coloring.use_custom_palette = false;
                self.coloring.use_binary = false;
            }
            Action::Binary => {
                self.coloring.use_binary = true;
                self.coloring.use_custom_palette = false;
                self.coloring.use_duotone = false;
            }
            Action::Landmark(i) => {
                let (name, cx, cy, mag) = crate::FAMOUS[i];
                self.goto_location(cx, cy, mag, name, ctx);
            }
            Action::Exact(i) => {
                let (name, re, im, mag) = crate::EXPRESSION_POI[i];
                self.goto_expression(re, im, mag, name, ctx);
            }
            Action::Bookmark(i) => self.bookmark_jump(i),
            Action::Help(i) => {
                self.dialogs.help_section = i;
                self.dialogs.help_open = true;
            }
        }
    }

    /// Opens the palette (Ctrl+P, the toolbar's search button, Help ▸ Find a command…).
    pub(crate) fn open_command_palette(&mut self) {
        self.cmd_palette.show();
    }

    /// Draws the palette while it is open and takes what was chosen as a target for the end of the
    /// frame. An entry that cannot run stays listed with its reason, and Enter on it does nothing.
    pub(crate) fn draw_command_palette(&mut self, ctx: &egui::Context) {
        if !self.cmd_palette.open {
            return;
        }
        let entries = self.palette_entries();
        let recent = self.cmd_palette.recent.clone();
        // Ranked again only when the query, the texts or the recent list changed (`OrderCache`).
        let key = order_key(&entries, &recent);
        let mut cache = self.cmd_palette.order_cache.take();
        let out = palette_ui(ctx, &mut self.cmd_palette, &entries, |q| {
            cached_order(&mut cache, key, q, || rank(&entries, q, &recent))
        });
        self.cmd_palette.order_cache = cache;
        self.cmd_palette.field_focused = ctx.memory(|m| m.has_focus(field_id()));
        self.cmd_palette.shown = out
            .order
            .iter()
            .take(40)
            .map(|&i| entries[i].id.clone())
            .collect();
        self.cmd_palette.shown_unavailable = out
            .order
            .iter()
            .take(40)
            .filter_map(|&i| {
                entries[i]
                    .unavailable
                    .clone()
                    .map(|why| (entries[i].id.clone(), why))
            })
            .collect();
        if let Some((i, ctrl)) = out.run {
            let e = &entries[i];
            // A setting its context hides still goes somewhere on Enter when a panel row brings it
            // back: that row is shown (design §3.6, decision 9.4: never change the picture from a
            // search).
            let shows_instead = match e.action {
                Action::Setting(s) if !ctrl => self
                    .setting_hidden(&SETTINGS[s])
                    .is_some_and(|(_, row)| row.is_some()),
                _ => false,
            };
            if e.unavailable.is_none() || shows_instead {
                self.cmd_palette.pending = Some(Pending {
                    id: e.id.clone(),
                    action: e.action,
                    ctrl,
                });
                // Ctrl+Enter keeps the palette open on a switch, so several can be set in a row.
                if !(ctrl && e.state.is_some()) {
                    self.cmd_palette.open = false;
                }
            }
        }
        if out.close {
            self.cmd_palette.open = false;
        }
        ctx.request_repaint();
    }

    /// Runs the entry chosen this frame, once the frame's UI is done (design §3.7), and notes it as
    /// recently used.
    pub(crate) fn run_palette_pending(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.cmd_palette.pending.take() {
            self.cmd_palette.note_used(&p.id);
            self.run_palette_action(ctx, p.action, p.ctrl);
            ctx.request_repaint();
        }
    }
}
