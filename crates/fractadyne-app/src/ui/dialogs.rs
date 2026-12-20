//! Modal dialog surfaces — `impl FractadyneApp` blocks moved verbatim out of `main.rs`
//! (the 2026 UI split out of main.rs). Each `draw_*_dialog(ctx)` is a no-op
//! unless its `*_open` flag is set; the event loop calls them as a flat sequence.

use crate::*;

/// Depth-based default dive duration (seconds) for "Script to current view": a base plus ~1.5 s per
/// order of magnitude, so a deep dive lasts long enough to stay watchable (fast dives flash
/// single-color frames at extreme zoom). Rounded to whole seconds; clamped to a sane range.
fn default_dive_secs(log10mag: f64) -> f64 {
    (8.0 + 1.5 * log10mag.max(0.0)).round().clamp(8.0, 3600.0)
}

/// Middle-elide a path so BOTH ends survive. Left-truncation hides the drive, right-truncation
/// hides the leaf, and it is the two ends together that let someone recognize where a file went.
/// Operates on chars, not bytes, so a non-ASCII user directory cannot split a codepoint.
fn elide_middle(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max || max < 5 {
        return s.to_string();
    }
    let keep = max - 1; // room for the ellipsis
    let head = keep.div_ceil(2);
    let tail = keep - head;
    let h: String = s.chars().take(head).collect();
    let t: String = s.chars().skip(n - tail).collect();
    format!("{h}…{t}")
}

/// Reveal a directory in the platform file manager. Best-effort and deliberately silent on
/// failure: this is a convenience next to a path that is already displayed in full, so the user
/// can always copy it by hand if the launch does not work.
pub(crate) fn open_in_file_manager(dir: &std::path::Path) -> std::io::Result<()> {
    #[cfg(windows)]
    let mut cmd = {
        let mut c = std::process::Command::new(crate::exec_resolve::system32("explorer.exe"));
        c.arg(dir);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new(crate::exec_resolve::external_or_bare("open"));
        c.arg(dir);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new(crate::exec_resolve::external_or_bare("xdg-open"));
        c.arg(dir);
        c
    };
    cmd.spawn().map(|_| ())
}

/// The crash dialog's text in the language in use (`diag::show_fatal_dialog` fills in what
/// happened, the error, what to try and the report's path; `diag::advice` the phrases'
/// placeholders). Handed to `diag` at start-up and on a language change.
pub(crate) fn crash_dialog_text() -> crate::diag::CrashText {
    crate::diag::CrashText {
        title: tr!(crash_dialog_title),
        body: tr!(
            crash_dialog_body,
            what = "{what}",
            reason = "{reason}",
            tips = "{tips}",
            path = "{path}",
            url = crate::ISSUES_URL,
            email = crate::REPORT_EMAIL
        ),
        phrases: crate::diag::advice::Phrases {
            summary_driver_compiling: tr!(crash_what_driver_compiling, module = "{module}"),
            summary_driver: tr!(crash_what_driver, module = "{module}"),
            summary_device_lost: tr!(crash_what_device_lost),
            summary_module: tr!(crash_what_module, module = "{module}"),
            summary_native: tr!(crash_what_native),
            summary_bug: tr!(crash_what_bug),
            summary_window: tr!(crash_what_window),
            summary_no_device: tr!(crash_what_no_device),
            summary_unsupported: tr!(crash_what_unsupported),
            phase_window: tr!(crash_phase_window),
            phase_device: tr!(crash_phase_device),
            phase_shaders: tr!(crash_phase_shaders),
            phase_running: tr!(crash_phase_running),
            when: tr!(crash_detail_when, phase = "{phase}"),
            shader: tr!(crash_detail_shader, shader = "{shader}"),
            activity: tr!(crash_detail_activity, activity = "{activity}"),
            graphics: tr!(crash_detail_graphics, card = "{card}", api = "{api}", driver = "{driver}"),
            graphics_no_driver: tr!(crash_detail_graphics_no_driver, card = "{card}", api = "{api}"),
            tip_next_opengl: tr!(crash_tip_next_opengl),
            tip_remote: tr!(crash_tip_remote),
            tip_driver_vendor: tr!(crash_tip_driver_vendor, vendor = "{vendor}"),
            tip_driver: tr!(crash_tip_driver),
            tip_other_card: tr!(crash_tip_other_card),
            tip_again: tr!(crash_tip_again),
            tip_newer: tr!(crash_tip_newer),
        },
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ui/dialogs/welcome_tests.rs"]
mod welcome_tests;

impl FractadyneApp {
    /// Post-crash prompt: offer to send a report when the PREVIOUS session ended without a clean
    /// shutdown, with a "don't ask again" opt-out.
    ///
    /// ⚠Asking, not sending. `diag` has already written the report to disk either way; this only
    /// offers to open the existing Report-an-issue dialog, which previews the full text before
    /// anything leaves the machine and carries the crash report AND the crashing location (`.fdn`)
    /// as selectable artifacts. Nothing is transmitted from here.
    ///
    /// ⚠Suppressed for `launched_for_a_task` (see where `crash_prompt_open` is initialized): a modal
    /// in front of `--uitest` / `--livetest` would block them exactly the way the welcome dialog
    /// once did.
    pub(crate) fn draw_crash_prompt(&mut self, ctx: &egui::Context) {
        if !self.dialogs.crash_prompt_open {
            return;
        }
        let mut open = true;
        egui::Window::new(tr!(dlg_crash_title))
            .id(egui::Id::new("fractadyne.dlg.crash-prompt"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(tr!(dlg_crash_intro));
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(tr!(dlg_crash_review))
                        .weak()
                        .small(),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(egui::RichText::new(tr!(dlg_crash_report)).strong())
                        .on_hover_text(tr!(dlg_crash_report_hover))
                        .clicked()
                    {
                        self.report.open = true;
                        self.dialogs.crash_prompt_open = false;
                    }
                    if ui.button(tr!(dlg_crash_not_now)).clicked() {
                        self.dialogs.crash_prompt_open = false;
                    }
                });
                ui.add_space(4.0);
                // Persisted, and phrased as the user's intent ("stop asking") rather than the
                // implementation ("suppress prompt").
                let mut dont_ask = self.crash_prompt_disabled;
                if ui
                    .checkbox(&mut dont_ask, tr!(dlg_crash_dont_ask))
                    .on_hover_text(tr!(dlg_crash_dont_ask_hover))
                    .changed()
                {
                    self.crash_prompt_disabled = dont_ask;
                }
            });
        if !open {
            self.dialogs.crash_prompt_open = false;
        }
    }

    /// "Turn off the second graphics device?" (`DialogState::second_device_prompt`): the previous
    /// session ended unexpectedly, or lost its graphics card, with a second device open. The device
    /// may be the cause; turning it off stores [`crate::gpu_worker::OFF`], keeping it changes nothing.
    /// Below the crash-report prompt when both are up.
    pub(crate) fn draw_second_device_prompt(&mut self, ctx: &egui::Context) {
        let Some(desc) = self.dialogs.second_device_prompt.clone() else { return };
        let mut open = true;
        let below = if self.dialogs.crash_prompt_open { 170.0 } else { 0.0 };
        egui::Window::new(tr!(dlg_second_device_title))
            .id(egui::Id::new("fractadyne.dlg.second-device"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, below])
            .show(ctx, |ui| {
                ui.label(tr!(dlg_second_device_intro, device = &desc));
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(tr!(dlg_second_device_note))
                        .weak()
                        .small(),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(egui::RichText::new(tr!(dlg_second_device_off)).strong()).clicked() {
                        self.render_cfg.worker_gpu = crate::gpu_worker::OFF.to_string();
                        self.dialogs.second_device_prompt = None;
                        crate::diag::log_line("worker", &format!("second graphics device turned off after the previous session ended unexpectedly with it in use ({desc})"));
                    }
                    if ui.button(tr!(dlg_second_device_keep)).clicked() {
                        self.dialogs.second_device_prompt = None;
                        crate::diag::log_line("worker", &format!("second graphics device kept on after the previous session ended unexpectedly with it in use ({desc})"));
                    }
                });
            });
        if !open {
            // Closing the window keeps the setting, like "Keep it on".
            self.dialogs.second_device_prompt = None;
        }
    }

    /// W7 (§5.7): "Iteration setting set aside" (`DialogState::iteration_quarantine`): the previous
    /// session did not end cleanly while asking more of a pixel than the default would, so this one
    /// started on the default. Keeping it changes nothing; restoring puts the old setting back, which
    /// is saved like any change. Below the other start-up prompts when they are up.
    pub(crate) fn draw_iteration_quarantine(&mut self, ctx: &egui::Context) {
        let Some(q) = self.dialogs.iteration_quarantine else { return };
        let mut open = true;
        let below = if self.dialogs.crash_prompt_open { 200.0 } else { 0.0 }
            + if self.dialogs.second_device_prompt.is_some() { 150.0 } else { 0.0 };
        egui::Window::new(tr!(dlg_quarantine_title))
            .id(egui::Id::new("fractadyne.dlg.iteration-quarantine"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, below])
            .show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(q.notice());
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(tr!(dlg_quarantine_change)).weak().small(),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(egui::RichText::new(tr!(dlg_quarantine_keep)).strong()).clicked() {
                        self.dialogs.iteration_quarantine = None;
                        crate::diag::log_line("start", &format!("kept {} after the set-aside notice", q.restored.log_describe()));
                    }
                    if ui.button(tr!(dlg_quarantine_restore, setting = q.outcome.ask.describe())).clicked() {
                        self.render_cfg.max_iter = q.outcome.ask.max_iter;
                        self.render_cfg.auto_iter = q.outcome.ask.auto_iter;
                        self.dialogs.iteration_quarantine = None;
                        crate::diag::log_line("start", &format!("restored {} from the set-aside notice", q.outcome.ask.log_describe()));
                    }
                });
            });
        if !open {
            // Closing the window keeps the default, like "Keep the default".
            self.dialogs.iteration_quarantine = None;
        }
    }

    /// First-run welcome overlay: a short quick-start shown once on a fresh install (and
    /// re-openable from Help). Deep-zoom explorers are opaque to newcomers — this covers the
    /// first-two-minutes controls and offers a couple of one-click destinations, then gets out of
    /// the way. Deliberately NOT a tutorial or a "simple mode": nothing is hidden, and the full
    /// Help (F1) is one click away. Dismissing it persists `welcome_seen` so it never nags.
    pub(crate) fn draw_welcome_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.welcome_open {
            return;
        }
        let mut open = self.dialogs.welcome_open;
        let (mut dismiss, mut open_help, mut open_settings) = (false, false, false);
        let mut goto: Option<(&str, &str, &str, f64)> = None;
        egui::Window::new(tr!(welcome_title))
            .id(egui::Id::new("fractadyne.welcome"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                // The language first: everything below is in it (design/multilingual.md §8).
                self.welcome_language_row(ui);
                ui.add_space(4.0);
                ui.label(tr!(welcome_intro));
                ui.add_space(6.0);
                let row = |ui: &mut egui::Ui, k: &str, d: &str| {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [96.0, ui.spacing().interact_size.y],
                            egui::Label::new(egui::RichText::new(k).monospace().strong())
                                .halign(egui::Align::LEFT),
                        );
                        ui.label(d);
                    });
                };
                row(ui, &tr!(welcome_key_drag), &tr!(welcome_key_drag_does));
                row(ui, &tr!(welcome_key_scroll), &tr!(welcome_key_scroll_does));
                row(ui, &tr!(welcome_key_space), &tr!(welcome_key_space_does));
                row(ui, &format!("{} {}", crate::icons::CLICK_ZOOM, tr!(welcome_key_click)), &tr!(welcome_key_click_does));
                row(ui, "M", &tr!(welcome_key_m_does));
                ui.add_space(6.0);
                ui.label(egui::RichText::new(tr!(welcome_landmarks)).weak().small());
                ui.horizontal_wrapped(|ui| {
                    // A few shallow, striking destinations (see `FAMOUS`).
                    for entry in &[FAMOUS[0], FAMOUS[1], FAMOUS[6]] {
                        if ui.button(entry.0).clicked() {
                            goto = Some(*entry);
                        }
                    }
                });
                ui.add_space(8.0);
                ui.separator();
                // ── Setup strip ─────────────────────────────────────────────────────────────
                // Deliberately SHORT, and the rule that keeps it short: a first-run screen carries
                // only what is consequential, awkward to discover later, or a matter of consent.
                // Everything else belongs in File → Settings, which is one click away below — a
                // welcome screen that grows into a settings panel is a wall between the user and
                // the fractal, and the landmark buttons above are what actually get them moving.
                //
                // Theme and update track are NOT new here; they live in File → Settings…, and each
                // is drawn by the Settings window's own function, so it is one control in both
                // places (design/command-palette.md §4.1). They are surfaced because first run is
                // when people want them and least know where to look. The other two rows are
                // orientation, not settings.
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr!(welcome_theme)).weak().small());
                    self.theme_choice(ui);
                    ui.add_space(12.0);
                    // The brand-mark opt-out belongs at first run, not in a menu: someone who is
                    // going to publish frames wants that choice BEFORE they render, not after
                    // finding it later. Applies to the live view and to exports.
                    self.watermark_checkbox(ui);
                });
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr!(welcome_updates)).weak().small());
                    // ⚠The one CONSENT item on this screen: a network request the app makes on the
                    // user's behalf. That belongs at first run rather than buried in a menu.
                    self.update_on_launch_checkbox(ui);
                    if self.update_check_on_launch {
                        self.update_track_choice(ui);
                    }
                });
                ui.add_space(4.0);
                // Where things go — answers "where did my screenshot end up?" before it is asked.
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr!(welcome_files)).weak().small());
                    let dir = fractadyne_state::config_dir();
                    let shown = dir
                        .as_ref()
                        .map(|d| d.display().to_string())
                        .unwrap_or_else(|| tr!(welcome_no_config));
                    ui.label(
                        egui::RichText::new(elide_middle(&shown, 46)).monospace().small(),
                    )
                    .on_hover_text(&shown);
                    if let Some(d) = dir {
                        if ui.small_button(tr!(welcome_open)).clicked() {
                            let _ = open_in_file_manager(&d);
                        }
                    }
                });
                // The adapter, as text. Not a setting — but nearly every hard problem this project
                // has hit is hardware-specific, and a user who can read their GPU straight off this
                // screen writes a far better bug report. It also confirms which card was picked,
                // which is not obvious on a dual-GPU laptop.
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr!(welcome_rendering_on)).weak().small());
                    ui.label(egui::RichText::new(&self.gpu_name).small());
                });
                ui.add_space(8.0);
                ui.separator();
                // The start button first, from the right; Help and the pointer to Settings then take
                // the room left, the pointer wrapping in it. Laid out before the button, a longer
                // translation ran under it.
                crate::theme::action_row(ui, |ui| {
                    if ui
                        .add(egui::Button::new(
                            egui::RichText::new(tr!(welcome_get_started)).color(egui::Color32::WHITE),
                        ).fill(egui::Color32::from_rgb(0x3A, 0x7A, 0xB0)))
                        .clicked()
                    {
                        dismiss = true;
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if ui.button(tr!(welcome_open_help)).clicked() {
                            open_help = true;
                        }
                        // It was a pointer, not a button, while Settings was a submenu a button could
                        // not open. Settings is a window now (stage B1), so the line opens it; a
                        // link, so it still reads as the pointer it was, and wraps in the room left.
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            let more = egui::Label::new(
                                egui::RichText::new(tr!(welcome_more_in_settings, icon = crate::icons::SETTINGS))
                                    .small()
                                    .color(ui.visuals().hyperlink_color),
                            )
                            .wrap()
                            .sense(egui::Sense::click());
                            if ui.add(more).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                open_settings = true;
                            }
                        });
                    });
                });
            });
        // A landmark button both jumps AND dismisses — the user is off exploring.
        if let Some((name, cx, cy, mag)) = goto {
            self.goto_location(cx, cy, mag, name, ctx);
            dismiss = true;
        }
        if open_help {
            self.dialogs.help_open = true;
            dismiss = true;
        }
        if open_settings {
            self.dialogs.settings_open = true;
            dismiss = true;
        }
        // The window's own [x], "Get started", a landmark, or opening Help or Settings dismiss it.
        // Persist happens via the session save (welcome_seen = !welcome_open).
        self.dialogs.welcome_open = open && !dismiss;
    }

    /// "Go to location" dialog — jump to a pasted center/zoom, or copy the current one to share.
    pub(crate) fn draw_goto_dialog(&mut self, ctx: &egui::Context) {
        if !self.goto.open {
            return;
        }
        let mut open = self.goto.open;
        let mut go = false;
        let mut close_goto = false;
        let mut copy = false;
        let mut poi: Option<usize> = None;
        let mut find_feat = false;
        let mut cancel_feat = false;
        let mut help_expr = false;
        egui::Window::new(tr!(dlg_goto_title))
            .id(egui::Id::new("fractadyne.dlg.goto"))
            .open(&mut open)
            .resizable(false)
            .default_width(420.0)
            .show(ctx, |ui| {
                // Cartesian or polar entry. The math is the ONE evaluator either way; polar just
                // composes `x0 + r·cos θ`, `y0 + r·sin θ` (see `compose_polar`) on Go — the
                // discoverable half of the coordinate-expression feature, no new grammar.
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr!(dlg_goto_enter_as)).weak().small());
                    ui.selectable_value(&mut self.goto.polar, false, "x, y");
                    ui.selectable_value(&mut self.goto.polar, true, tr!(dlg_goto_polar));
                    // The fields accept a whole grammar (fractions, functions, constants); the
                    // reference for it is one click away rather than something to remember.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("?")
                            .on_hover_text(tr!(dlg_goto_help_hover))
                            .clicked()
                        {
                            help_expr = true;
                        }
                    });
                });
                let mut fields_changed = false;
                if self.goto.polar {
                    ui.label(egui::RichText::new(tr!(dlg_goto_polar_offset)).weak().small());
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 8.0) * 0.5;
                        fields_changed |= ui.add(egui::TextEdit::singleline(&mut self.goto.polar_x0).desired_width(w).hint_text("x0")).changed();
                        fields_changed |= ui.add(egui::TextEdit::singleline(&mut self.goto.polar_y0).desired_width(f32::INFINITY).hint_text("y0")).changed();
                    });
                    ui.label(egui::RichText::new(tr!(dlg_goto_polar_radius)).weak().small());
                    ui.horizontal(|ui| {
                        fields_changed |= ui.add(egui::TextEdit::singleline(&mut self.goto.polar_r).desired_width(150.0).hint_text("r")).changed();
                        fields_changed |= ui.add(egui::TextEdit::singleline(&mut self.goto.polar_theta).desired_width(120.0).hint_text("θ")).changed();
                        egui::ComboBox::from_id_salt("goto_angle_unit")
                            .selected_text(self.goto.polar_unit.label())
                            .show_ui(ui, |ui| {
                                for u in crate::AngleUnit::ALL {
                                    if ui.selectable_value(&mut self.goto.polar_unit, u, u.label()).changed() {
                                        fields_changed = true;
                                    }
                                }
                            });
                    });
                } else {
                    ui.label(egui::RichText::new(tr!(dlg_goto_re)).weak().small());
                    fields_changed |= ui.add(egui::TextEdit::singleline(&mut self.goto.x).desired_width(f32::INFINITY)).changed();
                    ui.label(egui::RichText::new(tr!(dlg_goto_im)).weak().small());
                    fields_changed |= ui.add(egui::TextEdit::singleline(&mut self.goto.y).desired_width(f32::INFINITY)).changed();
                }
                ui.label(egui::RichText::new(tr!(dlg_goto_zoom)).weak().small());
                let rz = ui.add(egui::TextEdit::singleline(&mut self.goto.zoom).desired_width(220.0));
                // Live warning for the flat-frame trap BEFORE the jump is made: the solver
                // reaches depths the renderer's fixed iteration count cannot resolve, and a
                // correct coordinate under a solid-color frame reads as a bug. Auto-iteration
                // never warns — its budget follows the jump like a hand zoom.
                if let Some((have, typical)) = crate::parse_zoom_to_log2(&self.goto.zoom)
                    .and_then(|t| {
                        crate::deep_jump_iter_shortfall(
                            t,
                            self.render_cfg.max_iter,
                            self.render_cfg.auto_iter,
                        )
                    })
                {
                    ui.label(
                        egui::RichText::new(format!(
                            "⚠ {}",
                            tr!(dlg_goto_iter_warning, have = have, typical = typical)
                        ))
                        .small()
                        .color(ui.visuals().warn_fg_color),
                    );
                }
                // Same rule as the k/p boxes below: a message describes the inputs that produced
                // it, so editing any of them retires it rather than leaving a stale verdict.
                if fields_changed || rz.changed() {
                    self.goto.msg = None;
                }
                if let Some(m) = &self.goto.msg {
                    ui.colored_label(egui::Color32::from_rgb(0xE0, 0x6C, 0x60), m);
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    go = crate::theme::confirm_button(ui, &tr!(dlg_go)).clicked();
                    if ui.button(format!("{} {}", crate::icons::COPY, tr!(dlg_copy))).on_hover_text(tr!(dlg_goto_copy_hover)).clicked() {
                        copy = true;
                    }
                    if ui.button(tr!(dlg_use_current)).clicked() {
                        self.goto.x = fractadyne_core::to_decimal_string(&self.viewport.center_x);
                        self.goto.y = fractadyne_core::to_decimal_string(&self.viewport.center_y);
                        self.goto.zoom = fmt_zoom_field(self.viewport.log2_magnification());
                        // A view's center is x/y — there's no natural offset+angle for it, so show
                        // the filled cartesian fields rather than leaving the polar fields (which it
                        // did not touch) looking as if the button did nothing.
                        self.goto.polar = false;
                        self.goto.msg = None;
                    }
                    // ⚠**Not the last row in this window, and that is deliberate.** The Go-to
                    // dialog is really two tools sharing a frame: paste a coordinate and Go, or
                    // open "Go to feature" and solve one. Each action sits with the fields it acts
                    // on, so pushing Go below the feature section would separate it from its own
                    // inputs. `UI-DESIGN.md` §8.2 records this as the one place the bottom rule
                    // does not apply, rather than pretending it does.
                    if crate::theme::cancel_button(ui, &tr!(dlg_cancel))
                        .on_hover_text(tr!(dlg_goto_cancel_hover))
                        .clicked()
                    {
                        close_goto = true;
                    }
                });
                ui.label(
                    egui::RichText::new(tr!(dlg_goto_paste_note))
                        .weak()
                        .small(),
                );

                ui.separator();
                egui::CollapsingHeader::new(tr!(dlg_goto_feature))
                    .id_salt("fractadyne.dlg.goto.feature")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(tr!(dlg_goto_feature_poi)).weak().small());
                        egui::ComboBox::from_id_salt("goto_poi")
                            .selected_text(tr!(dlg_goto_feature_poi_pick))
                            .width(260.0)
                            .show_ui(ui, |ui| {
                                for (i, (name, ..)) in crate::MISIUREWICZ_POI.iter().enumerate() {
                                    if ui.selectable_label(false, *name).clicked() {
                                        poi = Some(i);
                                    }
                                }
                            });
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(tr!(dlg_goto_feature_solve))
                                .weak()
                                .small(),
                        );
                        ui.horizontal(|ui| {
                            ui.selectable_value(
                                &mut self.goto.feat_kind,
                                crate::FeatureKind::Misiurewicz,
                                tr!(dlg_goto_feature_misiurewicz),
                            );
                            ui.selectable_value(
                                &mut self.goto.feat_kind,
                                crate::FeatureKind::Minibrot,
                                tr!(dlg_goto_feature_minibrot),
                            );
                        });
                        if self.goto.feat_kind == crate::FeatureKind::Misiurewicz {
                            ui.horizontal(|ui| {
                                ui.label(tr!(dlg_goto_feature_preperiod));
                                let rk = ui.add(
                                    egui::TextEdit::singleline(&mut self.goto.feat_k)
                                        .hint_text(tr!(dlg_goto_feature_auto_hint))
                                        .desired_width(48.0),
                                );
                                ui.add_space(8.0);
                                ui.label(tr!(dlg_goto_feature_period));
                                let rp = ui.add(
                                    egui::TextEdit::singleline(&mut self.goto.feat_p)
                                        .hint_text(tr!(dlg_goto_feature_auto_hint))
                                        .desired_width(48.0),
                                );
                                // ⚠A message names the (k,p) it was about. Editing either field
                                // makes it describe inputs that are no longer there — and because
                                // a failed solve LEAVES its numbers in these boxes, clearing them
                                // back to "auto" left a red line still quoting the pair you had
                                // just deleted, reading as though blank fields had produced it.
                                if rk.changed() || rp.changed() {
                                    self.goto.msg = None;
                                }
                                // ⭐A way BACK to auto. A successful detect writes its numbers
                                // into these boxes so you can see what was found — which quietly
                                // makes "auto" a one-shot: every later press re-uses the pair
                                // from last time, and the only way back was to clear two boxes by
                                // hand and know that blank meant auto. Shown only when there is
                                // something to clear, so it is never a button that does nothing.
                                if !self.goto.feat_k.is_empty() || !self.goto.feat_p.is_empty() {
                                    ui.add_space(6.0);
                                    if ui
                                        .small_button(tr!(dlg_goto_feature_auto))
                                        .on_hover_text(tr!(dlg_goto_feature_auto_hover))
                                        .clicked()
                                    {
                                        self.goto.feat_k.clear();
                                        self.goto.feat_p.clear();
                                        self.goto.msg = None;
                                    }
                                }
                            })
                            .response
                            .on_hover_text(tr!(dlg_goto_feature_kp_hover));
                        }
                        // While a solve runs: a spinner, its elapsed time, and no second button
                        // press. The work is off-thread now (see `goto_feature`), so the window
                        // keeps painting — which is the only reason a spinner here means anything.
                        if let Some(elapsed) = self.feature_solve.as_ref().map(|f| f.started.elapsed()) {
                            ui.horizontal(|ui| {
                                ui.add(egui::Spinner::new().size(16.0));
                                ui.label(egui::RichText::new(tr!(dlg_goto_feature_solving)).weak());
                                // The ticking number is MONOSPACE and right-aligned in a
                                // reserved width, so the line doesn't bounce as digits change —
                                // the status-bar reflow rule (any element whose width follows a
                                // live value is a reflow bug; see `ui/menus.rs`).
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{:>7.1}s",
                                        elapsed.as_secs_f64()
                                    ))
                                    .weak()
                                    .monospace(),
                                );
                                ui.label(
                                    egui::RichText::new(tr!(dlg_goto_feature_solving_note))
                                        .weak(),
                                );
                                // ⭐A VISIBLE way out. Closing the dialog already abandons the
                                // search (see `poll_feature_solve`), but nothing said so, and now
                                // that the solve reaches the depth asked for, the wait is real:
                                // measured on a 902-step orbit, 2,000 octaves is 0.07 s, 50,000 is
                                // 16 s, and the 192,672 behind a 1e58000× request is 159 s — and a
                                // longer (k, p) scales that again. Abandoning is enough: the
                                // worker owns no shared state, so dropping its channel lets it
                                // finish into nothing.
                                if crate::theme::cancel_button(ui, &tr!(dlg_cancel))
                                    .on_hover_text(tr!(dlg_goto_feature_cancel_hover))
                                    .clicked()
                                {
                                    cancel_feat = true;
                                }
                            });
                        } else {
                            find_feat = ui
                                .button(tr!(dlg_goto_feature_find))
                                .on_hover_text(tr!(dlg_goto_feature_find_hover))
                                .clicked();
                        }
                    });
            });
        if let Some(i) = poi {
            let (name, cx, cy, mag) = crate::MISIUREWICZ_POI[i];
            self.goto_location(cx, cy, mag, name, ctx);
            self.goto.open = false;
        }
        if find_feat {
            self.goto_feature(ctx);
        }
        if cancel_feat {
            // Drop the receiver: the worker's `send` then fails and its result is discarded.
            self.feature_solve = None;
            self.goto.msg = Some(tr!(dlg_goto_solve_cancelled));
        }
        if copy {
            ctx.copy_text(format!(
                "center_re={}\ncenter_im={}\nzoom={}",
                self.goto.x, self.goto.y, self.goto.zoom
            ));
        }
        if help_expr {
            self.dialogs.help_section = crate::help::section_index(crate::help::EXPRESSIONS_SECTION);
            self.dialogs.help_open = true;
        }
        if go {
            // Polar entry composes into the real/imaginary expression fields, then goes through the
            // exact same parse-and-jump — so Copy, precision, and the flat-frame warning are unchanged.
            // Each polar field is checked on its own FIRST, so an error names "r" or "θ" at a
            // position in what was typed, not a position in the composed string nobody saw.
            let polar_err = self.goto.polar.then(|| {
                crate::polar_field_error(
                    &self.goto.polar_x0,
                    &self.goto.polar_y0,
                    &self.goto.polar_r,
                    &self.goto.polar_theta,
                )
            });
            match polar_err {
                Some(Some(err)) => self.goto.msg = Some(err),
                Some(None) => {
                    let (re, im) = crate::compose_polar(
                        &self.goto.polar_x0,
                        &self.goto.polar_y0,
                        &self.goto.polar_r,
                        &self.goto.polar_theta,
                        self.goto.polar_unit,
                    );
                    self.goto.x = re;
                    self.goto.y = im;
                    self.apply_goto(); // clears goto_open on success
                }
                None => self.apply_goto(),
            }
        }
        // Closed if the user hit the window's ✕ (open=false) or Go succeeded.
        self.goto.open = open && self.goto.open && !close_goto;
    }

    /// The Snapshot button's hover text: says what it WILL do, since that now depends on a setting.
    pub(crate) fn snapshot_hover_text(&self) -> String {
        let what = match self.snapshot_mode {
            crate::SnapshotMode::Ask => tr!(dlg_snapshot_hover_ask),
            crate::SnapshotMode::Screen => tr!(dlg_snapshot_hover_screen),
            crate::SnapshotMode::Render => tr!(dlg_snapshot_hover_render),
        };
        format!("{what} (Ctrl+S)")
    }

    /// The first-press Snapshot choice. Two accept buttons (screen capture / full render) and a
    /// Cancel, with the full render's real cost stated in its own words — size, supersampling,
    /// format and the warning — because a "quick" camera icon that quietly starts a 5K×ss4 EXR
    /// at five million iterations is how the 2026-09-12 device loss began. "Remember" is on by
    /// default (the user asked for a choice that sticks) and reversible in File ▸ Settings.
    pub(crate) fn draw_snapshot_choice_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.snapshot_choice_open {
            return;
        }
        let mut open = true;
        let mut choice: Option<crate::SnapshotMode> = None;
        let mut cancel = false;
        let (w, h, ss) = (self.export.width.max(1), self.export_height(), self.export.ss.max(1));
        let fmt = match self.export.format {
            crate::ExportFormat::Exr => "EXR",
            f => f.label(),
        };
        egui::Window::new(tr!(dlg_snapshot_title))
            .id(egui::Id::new("fractadyne.dlg.snapshot-choice"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(480.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(tr!(dlg_snapshot_question));
                ui.add_space(6.0);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        if crate::theme::confirm_button(ui, &tr!(dlg_snapshot_screen)).clicked() {
                            choice = Some(crate::SnapshotMode::Screen);
                        }
                        ui.label(egui::RichText::new(tr!(dlg_snapshot_screen_tag)).weak().small());
                    });
                    ui.label(tr!(dlg_snapshot_screen_note));
                });
                ui.add_space(4.0);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        if ui.button(tr!(dlg_snapshot_render)).clicked() {
                            choice = Some(crate::SnapshotMode::Render);
                        }
                        ui.label(egui::RichText::new(tr!(dlg_snapshot_render_tag)).weak().small());
                    });
                    ui.label(tr!(
                        dlg_snapshot_render_note,
                        size = format!("{w}×{h}"),
                        ss = ss,
                        format = fmt,
                    ));
                });
                ui.add_space(6.0);
                ui.checkbox(
                    &mut self.dialogs.snapshot_choice_remember,
                    tr!(dlg_snapshot_remember),
                );
                ui.label(
                    egui::RichText::new(tr!(dlg_snapshot_change))
                        .weak()
                        .small(),
                );
                ui.add_space(4.0);
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(dlg_cancel)).clicked() {
                        cancel = true;
                    }
                });
            });
        if let Some(c) = choice {
            if self.dialogs.snapshot_choice_remember {
                self.snapshot_mode = c;
            }
            self.dialogs.snapshot_choice_open = false;
            match c {
                crate::SnapshotMode::Screen => self.quick_screenshot(),
                crate::SnapshotMode::Render => {
                    if let Some((dev, q)) = self.gpu.clone() {
                        self.quick_export(ctx, dev, q);
                    } else {
                        self.set_toast(tr!(dlg_gpu_not_available), ctx);
                    }
                }
                crate::SnapshotMode::Ask => {}
            }
            return;
        }
        self.dialogs.snapshot_choice_open = open && !cancel;
    }

    /// "Share location" (.fdn) dialog — copy/paste/apply/save/load a self-contained location.
    pub(crate) fn draw_share_dialog(&mut self, ctx: &egui::Context) {
        if !self.share.open {
            return;
        }
        let mut open = self.share.open;
        let (mut copy, mut apply, mut save, mut load) = (false, false, false, false);
        let mut close = false;
        egui::Window::new(tr!(dlg_share_title))
            .id(egui::Id::new("fractadyne.dlg.share"))
            .open(&mut open)
            .resizable(true)
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(tr!(dlg_share_intro))
                        .weak()
                        .small(),
                );
                ui.add_space(4.0);
                // ⭐⭐The thumbnail is what turns a folder of `.fdn` files into a catalog: deep
                // locations are otherwise indistinguishable coordinate files. Optional because it
                // is most of the file size — a deep fractal is close to incompressible.
                ui.checkbox(
                    &mut self.share.include_thumb,
                    tr!(dlg_share_thumb),
                )
                .on_hover_text(tr!(dlg_share_thumb_hover));
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.share.text)
                            .desired_width(f32::INFINITY)
                            .desired_rows(10)
                            .code_editor(),
                    );
                });
                if let Some(m) = &self.share.msg {
                    ui.colored_label(egui::Color32::from_rgb(0xE0, 0xA0, 0x30), m);
                }
                ui.add_space(4.0);
                // The tools that act ON the text box stay with it; the window's own actions are
                // the row below.
                ui.horizontal(|ui| {
                    copy = ui.button(format!("{} {}", crate::icons::COPY, tr!(dlg_copy))).on_hover_text(tr!(dlg_share_copy_hover)).clicked();
                    if ui.button(tr!(dlg_use_current)).clicked() {
                        // Wrapped, as the dialog opens with it: bare, a later Copy carried no
                        // checksum, so damage on the way could not be noticed (review finding 13).
                        self.rebuild_share_text();
                        self.share.msg = None;
                    }
                    save = ui.button(format!("{} {}", crate::icons::SAVE, tr!(dlg_share_save))).clicked();
                    load = ui.button(tr!(dlg_share_load)).clicked();
                });
                ui.add_space(6.0);
                ui.separator();
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(dlg_close)).clicked() {
                        close = true;
                    }
                    apply = crate::theme::confirm_button(ui, &tr!(dlg_share_apply)).on_hover_text(tr!(dlg_share_apply_hover)).clicked();
                });
            });
        if copy {
            ctx.copy_text(self.share.text.clone());
            self.share.msg = Some(tr!(dlg_share_copied));
        }
        if save {
            self.save_share_file();
        }
        if load {
            self.load_share_file();
        }
        if apply {
            self.apply_share_text(ctx); // clears share_open on success
        }
        self.share.open = open && self.share.open && !close;
    }

    /// "Report an issue" dialog (Help → Report an issue…): a description + selectable artifacts
    /// (system info, current location, recent log, latest crash report), a full preview of exactly
    /// what will be sent, then GitHub issue (primary, [`crate::ISSUES_URL`]) / Copy / Save /
    /// Email to [`crate::REPORT_EMAIL`]. Nothing is
    /// transmitted until the user acts, and system info is one checkbox to exclude.
    pub(crate) fn draw_report_dialog(&mut self, ctx: &egui::Context) {
        if !self.report.open {
            return;
        }
        let mut open = self.report.open;
        // The machine profile the report's System section carries (`machine::warm`: quick part now,
        // the event log and the CPU timing on a thread).
        crate::machine::warm(&self.sysinfo, self.render_state.as_ref(), ctx);
        let has_crash = crate::diag::latest_crash().is_some();
        let has_crash_view = crate::diag::latest_crash_view().is_some();
        let (mut copy, mut save, mut email, mut gmail, mut github) =
            (false, false, false, false, false);
        egui::Window::new(tr!(dlg_report_title))
            .id(egui::Id::new("fractadyne.dlg.report"))
            .open(&mut open)
            .resizable(true)
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(tr!(dlg_report_intro))
                        .weak()
                        .small(),
                );
                ui.add_space(6.0);
                egui::Grid::new("report_classify")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(tr!(dlg_report_type));
                        egui::ComboBox::from_id_salt("report_kind")
                            .selected_text(self.report.kind.ui_label())
                            .show_ui(ui, |ui| {
                                for k in crate::IssueKind::ALL {
                                    ui.selectable_value(&mut self.report.kind, k, k.ui_label());
                                }
                            });
                        ui.end_row();
                        ui.label(tr!(dlg_report_severity));
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt("report_sev")
                                .selected_text(self.report.severity.ui_label())
                                .show_ui(ui, |ui| {
                                    for s in crate::Severity::ALL {
                                        ui.selectable_value(&mut self.report.severity, s, s.ui_label());
                                    }
                                });
                            ui.add_space(16.0);
                            ui.label(tr!(dlg_report_repro));
                            egui::ComboBox::from_id_salt("report_repro")
                                .selected_text(self.report.repro.ui_label())
                                .show_ui(ui, |ui| {
                                    for r in crate::Repro::ALL {
                                        ui.selectable_value(&mut self.report.repro, r, r.ui_label());
                                    }
                                });
                        });
                        ui.end_row();
                    });
                ui.add_space(6.0);
                ui.label(tr!(dlg_report_describe));
                ui.add(
                    egui::TextEdit::multiline(&mut self.report.description)
                        .desired_width(f32::INFINITY)
                        .desired_rows(5)
                        .hint_text(tr!(dlg_report_describe_hint)),
                );
                ui.add_space(6.0);
                ui.label(egui::RichText::new(tr!(dlg_report_include)).weak().small());
                ui.checkbox(&mut self.report.include_sysinfo, tr!(dlg_report_sysinfo));
                ui.checkbox(&mut self.report.include_location, tr!(dlg_report_location));
                ui.checkbox(&mut self.report.include_log, tr!(dlg_report_log));
                ui.checkbox(&mut self.report.include_frames, tr!(dlg_report_frames));
                ui.add_enabled_ui(has_crash, |ui| {
                    ui.checkbox(
                        &mut self.report.include_crash,
                        if has_crash { tr!(dlg_report_crash) } else { tr!(dlg_report_crash_none) },
                    );
                });
                // The location a crash happened at, recorded as a `.fdn` beside the crash report.
                // Its own line because the crash report omits the coordinates and a device-loss
                // relaunch reopens at Home — so this is the only artifact that reproduces the loss.
                ui.add_enabled_ui(has_crash_view, |ui| {
                    ui.checkbox(
                        &mut self.report.include_crash_view,
                        if has_crash_view {
                            tr!(dlg_report_crash_view)
                        } else {
                            tr!(dlg_report_crash_view_none)
                        },
                    )
                    .on_hover_text(tr!(dlg_report_crash_view_hover));
                });
                // Only offered once a test has actually been run — an issue that claims a test
                // result it does not have is worse than one that claims nothing. Help →
                // Diagnostics… produces it, and its "Attach to an issue report…" ticks this.
                let has_test = self.diagnostics.last.is_some();
                ui.add_enabled_ui(has_test, |ui| {
                    ui.checkbox(
                        &mut self.report.include_test,
                        if has_test {
                            tr!(dlg_report_test)
                        } else {
                            tr!(dlg_report_test_none)
                        },
                    )
                    .on_hover_text(tr!(dlg_report_test_hover));
                });

                let report = self.build_report();
                ui.add_space(4.0);
                egui::CollapsingHeader::new(tr!(dlg_report_preview, size = format!("{} KB", report.len() / 1024)))
                    .id_salt("fractadyne.dlg.report.preview")
                    .default_open(false)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(260.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(&mut report.as_str())
                                        .desired_width(f32::INFINITY)
                                        .font(egui::TextStyle::Monospace),
                                );
                            });
                    });

                if let Some(m) = &self.report.msg {
                    ui.colored_label(egui::Color32::from_rgb(0xE0, 0xA0, 0x30), m);
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    github = ui
                        .button(egui::RichText::new(tr!(dlg_report_github)).strong())
                        .on_hover_text(tr!(dlg_report_github_hover))
                        .clicked();
                    copy = ui
                        .button(format!("{} {}", crate::icons::COPY, tr!(dlg_report_copy)))
                        .on_hover_text(tr!(dlg_report_copy_hover))
                        .clicked();
                    save = ui.button(format!("{} {}", crate::icons::SAVE, tr!(dlg_report_save))).on_hover_text(tr!(dlg_report_save_hover)).clicked();
                });
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr!(dlg_report_by_email)).weak().small());
                    gmail = ui
                        .button(tr!(dlg_report_gmail))
                        .on_hover_text(tr!(dlg_report_gmail_hover, address = crate::REPORT_EMAIL))
                        .clicked();
                    email = ui
                        .button(tr!(dlg_report_email))
                        .on_hover_text(tr!(dlg_report_email_hover))
                        .clicked();
                });
                ui.label(
                    egui::RichText::new(tr!(dlg_report_tip))
                        .weak()
                        .small(),
                );
                ui.add_space(6.0);
                ui.separator();
                // ⚠**Close, not Cancel.** Nothing here is pending — every button above acts
                // immediately (opens a browser, writes a file, fills the clipboard) — so there is
                // nothing to abandon; this only dismisses the window.
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(dlg_close)).clicked() {
                        self.report.open = false;
                    }
                });
            });
        if github {
            ctx.copy_text(self.build_report());
            // The report itself can't ride the URL (length limits) — it's on the clipboard; the
            // new-issue page opens with the title prefilled and a paste hint as the body.
            ctx.open_url(egui::OpenUrl::new_tab(crate::issue_new_url(&self.report_subject())));
            self.report.msg = Some(tr!(dlg_report_opened_github));
        }
        if copy {
            ctx.copy_text(self.build_report());
            self.report.msg = Some(tr!(dlg_report_copied));
        }
        if save {
            if let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
                .set_directory(self.dialog_dir_default())
                .set_file_name("fractadyne-report.txt")
                .add_filter(tr!(dlg_filter_text), &["txt"])
                .save_file())
            {
                self.remember_dir(&path);
                match std::fs::write(&path, self.build_report().as_bytes()) {
                    Ok(()) => self.report.msg = Some(tr!(dlg_report_saved, path = path.display().to_string())),
                    Err(e) => self.report.msg = Some(tr!(dlg_save_failed, error = e.to_string())),
                }
            }
        }
        if email {
            ctx.copy_text(self.build_report());
            ctx.open_url(egui::OpenUrl::same_tab(crate::issue_mailto_url(&self.report_subject())));
            self.report.msg = Some(tr!(dlg_report_opened_email));
        }
        if gmail {
            ctx.copy_text(self.build_report());
            // Gmail web compose — reliable for webmail users without an OS mailto handler. The body
            // can't hold the report (URL length), so it's on the clipboard to paste.
            let url = format!(
                "https://mail.google.com/mail/?view=cm&fs=1&to={}&su={}",
                crate::mailto_encode(crate::REPORT_EMAIL),
                crate::mailto_encode(&self.report_subject()),
            );
            ctx.open_url(egui::OpenUrl::new_tab(url));
            self.report.msg = Some(tr!(dlg_report_opened_gmail));
        }
        self.report.open = open && self.report.open;
    }

    /// "This location looks damaged" — the checksum did not match, so ask before jumping.
    ///
    /// ⭐⭐**Informs, then offers to proceed.** A failed checksum on a pasted location almost
    /// always means a truncated or mangled copy, and the honest thing is to say so and let the
    /// user decide: the coordinates may still be perfectly good, and refusing outright would
    /// strand someone whose only copy of a deep location came out of a chat window.
    ///
    /// ⚠**Loading anyway is the SECONDARY action.** It is not destructive — nothing is
    /// overwritten, and the previous view stays in history — so it does not get the red
    /// treatment the reset dialog uses; but it is the one that acts on data we have said is
    /// suspect, so Cancel is the default-weight button and this one is plain.
    pub(crate) fn draw_checksum_dialog(&mut self, ctx: &egui::Context) {
        let Some(p) = &self.dialogs.pending_view else {
            return;
        };
        let (source, found, computed) = (p.source.clone(), p.found.clone(), p.computed.clone());
        let mut open = true;
        let (mut load_anyway, mut cancel) = (false, false);
        egui::Window::new(tr!(dlg_checksum_title))
            .id(egui::Id::new("fractadyne.dlg.checksum"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(480.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.colored_label(
                    egui::Color32::from_rgb(0xE0, 0x9C, 0x40),
                    format!("⚠  {}", tr!(dlg_checksum_mismatch)),
                );
                ui.add_space(4.0);
                ui.label(tr!(dlg_checksum_why));
                ui.add_space(6.0);
                ui.label(egui::RichText::new(tr!(dlg_checksum_source)).weak().small());
                ui.label(egui::RichText::new(&source).monospace().small());
                ui.add_space(4.0);
                egui::Grid::new("checksum-compare").num_columns(2).show(ui, |ui| {
                    ui.label(egui::RichText::new(tr!(dlg_checksum_in_file)).weak().small());
                    ui.label(egui::RichText::new(&found).monospace().small());
                    ui.end_row();
                    ui.label(egui::RichText::new(tr!(dlg_checksum_from_data)).weak().small());
                    ui.label(egui::RichText::new(&computed).monospace().small());
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(tr!(dlg_checksum_load_note))
                        .weak()
                        .small(),
                );
                ui.add_space(8.0);
                ui.separator();
                // Added right-to-left: Cancel first so it lands rightmost.
                crate::theme::action_row(ui, |ui| {
                    cancel = crate::theme::cancel_button(ui, &tr!(dlg_cancel)).clicked();
                    if ui
                        .button(tr!(dlg_checksum_load))
                        .on_hover_text(tr!(dlg_checksum_load_hover))
                        .clicked()
                    {
                        load_anyway = true;
                    }
                });
            });
        if load_anyway {
            if let Some(p) = self.dialogs.pending_view.take() {
                let report = self.load_view_metadata(&p.text);
                let zoom = crate::fmt_zoom_log2(self.viewport.log2_magnification());
                // ⭐The load report still gets surfaced. The checksum said something is wrong;
                // the report says WHAT, and after a mismatch that is the more useful half.
                self.set_toast(
                    match report.note() {
                        None => tr!(dlg_checksum_loaded, zoom = &zoom),
                        Some(n) => tr!(dlg_checksum_loaded_note, zoom = &zoom, note = n),
                    },
                    ctx,
                );
            }
        } else if cancel || !open {
            self.dialogs.pending_view = None;
            self.set_toast(tr!(dlg_checksum_not_loaded), ctx);
        }
    }

    /// A location text file (File ▸ Open view or location on a `.fdn` or `.txt`) the app could not
    /// load on its own (`open_text_location`). It parses as BOTH formats: "Which program saved this
    /// location?", and the user chooses. As NEITHER: "Not a location Fractadyne can read", and why.
    /// Either way the window shows what was inferred — the encoding, the line endings, the control
    /// characters removed — and each format's verdict (the lines missing, a value that does not
    /// read), so a failure is never a bare "not a location". Cancel, Close, or closing the window
    /// loads nothing.
    pub(crate) fn draw_txt_choice_dialog(&mut self, ctx: &egui::Context) {
        use crate::txt_location::{fdn_line, kfr_line, read_as_lines, TxtKind};
        let Some(p) = &self.dialogs.pending_txt else {
            return;
        };
        let (source, ask) = (p.source.clone(), p.ask);
        let mut lines = read_as_lines(&p.info);
        lines.push(fdn_line(&p.findings.fdn));
        lines.push(kfr_line(&p.findings.kfr));
        let mut open = true;
        let (mut choice, mut close) = (None, false);
        let title = if ask { tr!(dlg_txt_title) } else { tr!(dlg_txt_unreadable_title) };
        egui::Window::new(title)
            .id(egui::Id::new("fractadyne.dlg.txt-choice"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(520.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(if ask { tr!(dlg_txt_why) } else { tr!(dlg_txt_unreadable_why) });
                ui.add_space(6.0);
                for l in &lines {
                    ui.label(egui::RichText::new(format!("•  {l}")).small());
                }
                ui.add_space(6.0);
                ui.label(egui::RichText::new(tr!(dlg_checksum_source)).weak().small());
                ui.label(egui::RichText::new(&source).monospace().small());
                ui.add_space(8.0);
                ui.separator();
                // Added right-to-left: Cancel / Close first so it lands rightmost.
                crate::theme::action_row(ui, |ui| {
                    if ask {
                        close = crate::theme::cancel_button(ui, &tr!(dlg_cancel)).clicked();
                        if ui.button(tr!(app_filter_kfr)).clicked() {
                            choice = Some(TxtKind::KallesFraktaler);
                        }
                        if ui.button(tr!(app_filter_fdn)).clicked() {
                            choice = Some(TxtKind::Fractadyne);
                        }
                    } else {
                        close = ui.button(tr!(dlg_close)).clicked();
                    }
                });
            });
        if let Some(kind) = choice {
            if let Some(p) = self.dialogs.pending_txt.take() {
                self.load_txt_as(kind, p.text, p.source, ctx);
            }
        } else if close || !open {
            self.dialogs.pending_txt = None;
            if ask {
                self.set_toast(tr!(dlg_checksum_not_loaded), ctx);
            }
        }
    }

    /// "Reset application state" confirmation dialog — permanently deletes all saved data.
    pub(crate) fn draw_reset_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.reset_confirm_open {
            return;
        }
        let mut open = self.dialogs.reset_confirm_open;
        let (mut confirm, mut cancel) = (false, false);
        egui::Window::new(tr!(dlg_reset_title))
            .id(egui::Id::new("fractadyne.dlg.reset-confirm"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.colored_label(
                    egui::Color32::from_rgb(0xE0, 0x6C, 0x60),
                    format!("⚠  {}", tr!(dlg_reset_warning)),
                );
                ui.add_space(2.0);
                ui.label(format!("• {}", tr!(dlg_reset_session)));
                ui.label(format!("• {}", tr!(dlg_reset_bookmarks)));
                // The whole config folder goes, so these do too: the list said nothing of them
                // (review finding 3).
                ui.label(format!("• {}", tr!(dlg_reset_gradients)));
                ui.label(format!("• {}", tr!(dlg_reset_formulas)));
                ui.label(format!("• {}", tr!(dlg_reset_refcache)));
                ui.add_space(6.0);
                ui.label(egui::RichText::new(tr!(dlg_reset_location)).weak().small());
                ui.label(
                    egui::RichText::new(fractadyne_state::state_location_display())
                        .monospace()
                        .small(),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(tr!(dlg_reset_note))
                        .weak()
                        .small(),
                );
                ui.add_space(8.0);
                ui.separator();
                // ⚠**Cancel stays LEFT of the destructive button, which is the reverse of every
                // other dialog and is deliberate** (`UI-DESIGN.md` §8.2): matching the usual order
                // would put "Reset everything" where the eye and the cursor arrive first. Added
                // right-to-left, so Reset is added first to land rightmost.
                crate::theme::action_row(ui, |ui| {
                    if ui
                        .add(egui::Button::new(
                            egui::RichText::new(tr!(dlg_reset_confirm)).color(egui::Color32::WHITE),
                        ).fill(egui::Color32::from_rgb(0xB0, 0x3A, 0x30)))
                        .clicked()
                    {
                        confirm = true;
                    }
                    cancel = crate::theme::cancel_button(ui, &tr!(dlg_cancel)).clicked();
                });
            });
        if confirm {
            match fractadyne_state::reset_all() {
                Ok(_) => {
                    // Don't recreate what we just deleted; reflect the cleared bookmarks in the UI.
                    self.suppress_autosave = true;
                    self.bookmarks.clear();
                    // ⚠The libraries too: kept in memory, the next save of either brought every
                    // deleted entry back (review finding 3).
                    self.saved_gradients.clear();
                    self.saved_formulas.clear();
                    self.library_base.clear();
                    // The orbit cache lived in that directory too: drop its index so a later
                    // lookup does not hand out paths that no longer exist.
                    crate::refcache_persist::set_dir_override(None);
                    self.set_toast(tr!(dlg_reset_done), ctx);
                }
                Err(e) => self.set_toast(tr!(dlg_reset_failed, error = e.to_string()), ctx),
            }
            self.dialogs.reset_confirm_open = false;
        } else if cancel {
            self.dialogs.reset_confirm_open = false;
        } else {
            self.dialogs.reset_confirm_open = open && self.dialogs.reset_confirm_open;
        }
    }

    /// Open the "Script to current view" dialog, seeding the dive duration from the current zoom
    /// depth (deeper ⇒ longer, so the dive isn't a blur) and clearing the notation.
    pub(crate) fn open_script_export(&mut self) {
        let log10mag = self.viewport.log2_magnification() / std::f64::consts::LOG2_10;
        self.dialogs.script_export_secs = default_dive_secs(log10mag);
        self.dialogs.script_export_note.clear();
        self.dialogs.script_export_open = true;
    }

    /// "Script to current view" dialog — build a tour that zooms from the full view down to the
    /// current view, with an optional caption and a chosen duration, and save it as a `.toml`.
    pub(crate) fn draw_script_export_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.script_export_open {
            return;
        }
        let log2mag = self.viewport.log2_magnification();
        let log10mag = log2mag / std::f64::consts::LOG2_10;
        let mut open = self.dialogs.script_export_open;
        let mut save = false;
        egui::Window::new(tr!(dlg_tour_title))
            .id(egui::Id::new("fractadyne.dlg.tour-from-view"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(440.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(tr!(dlg_tour_intro)).weak());
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr!(dlg_tour_destination)).weak().small());
                    ui.label(
                        egui::RichText::new(format!(
                            "{} · {}×",
                            self.fractal.display_name(),
                            crate::fmt_zoom_field(log2mag)
                        ))
                        .monospace()
                        .small(),
                    );
                });
                ui.add_space(8.0);

                ui.label(tr!(dlg_tour_notation));
                ui.add(
                    egui::TextEdit::multiline(&mut self.dialogs.script_export_note)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .hint_text(tr!(dlg_tour_notation_hint)),
                );
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    ui.label(tr!(dlg_tour_duration));
                    ui.add(
                        egui::DragValue::new(&mut self.dialogs.script_export_secs)
                            .speed(0.5)
                            .range(1.0..=7200.0)
                            .suffix(" s"),
                    );
                    let rate = if self.dialogs.script_export_secs > 0.0 {
                        log10mag / self.dialogs.script_export_secs
                    } else {
                        0.0
                    };
                    ui.label(
                        egui::RichText::new(tr!(dlg_tour_rate, rate = crate::i18n::decimal(rate, 1)))
                            .weak()
                            .small(),
                    );
                    if ui
                        .small_button(tr!(dlg_tour_reset))
                        .on_hover_text(tr!(dlg_tour_reset_hover))
                        .clicked()
                    {
                        self.dialogs.script_export_secs = default_dive_secs(log10mag);
                    }
                });
                ui.label(
                    egui::RichText::new(tr!(dlg_tour_duration_note))
                        .weak()
                        .small(),
                );
                ui.add_space(10.0);
                ui.separator();
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(dlg_cancel)).clicked() {
                        self.dialogs.script_export_open = false;
                    }
                    if ui.button(format!("{} {}", crate::icons::SAVE, tr!(dlg_tour_save))).clicked() {
                        save = true;
                    }
                });
            });
        self.dialogs.script_export_open = open && self.dialogs.script_export_open;
        if save {
            self.save_dive_script();
        }
    }

    /// Build the tour TOML and write it via a save-file dialog.
    fn save_dive_script(&mut self) {
        let secs = self.dialogs.script_export_secs.clamp(1.0, 7200.0);
        let note = self.dialogs.script_export_note.trim().to_string();
        let toml = self.build_dive_script(&note, secs);
        if let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(dlg_tour_filter), &["toml"])
            .set_directory(self.dialog_dir_default())
            .set_file_name("dive-to-view.toml")
            .save_file())
        {
            self.remember_dir(&path);
            let ctx_msg = match std::fs::write(&path, toml.as_bytes()) {
                Ok(()) => tr!(
                    dlg_tour_saved,
                    file = path.file_name().and_then(|n| n.to_str()).unwrap_or("script.toml"),
                ),
                Err(e) => tr!(dlg_save_failed, error = e.to_string()),
            };
            self.pending_toast = Some(ctx_msg);
            self.dialogs.script_export_open = false;
        }
    }

    /// Compose the tour script that dives from the full view to the current center/zoom.
    ///
    /// A deep dive must keep the center **fixed** on the target while zooming — panning the center
    /// during a deep zoom sends the intermediate frames to points that aren't on the target's path,
    /// which at extreme magnification are off the set entirely (a black / uniform screen). So the
    /// dive is three phases: show the whole set, **pan onto the target at low zoom** (mag 8), then
    /// zoom straight in with the center OMITTED so it's inherited (held fixed on the point). Shallow
    /// targets (≤ 8×) just zoom directly — panning-while-zooming is harmless that shallow.
    pub(crate) fn build_dive_script(&self, note: &str, secs: f64) -> String {
        let log2mag = self.viewport.log2_magnification();
        let log10mag = log2mag / std::f64::consts::LOG2_10;
        let cx = fractadyne_core::to_decimal_string(&self.viewport.center_x);
        let cy = fractadyne_core::to_decimal_string(&self.viewport.center_y);
        let (hx, hy) = self.fractal.default_center();
        let target_mag = self.viewport.magnification(); // saturates to ∞ past ~1e308×
        // Target zoom, always emitted as a QUOTED scientific string. A bare `{target_mag}` is a
        // trap: Rust's f64 Display never uses exponent form, so 1e87 prints as an 88-digit integer
        // literal — which TOML parses as an i64 and rejects ("too large to fit in the target type")
        // for any dive past ~1e19. `{:e}` gives the shortest round-tripping form; past f64's ~1e308
        // ceiling `target_mag` saturates to ∞ (Display "inf"), so fall back to the log10 magnitude.
        let target_zoom = if log10mag < 300.0 {
            format!("\"{target_mag:e}\"")
        } else {
            format!("\"1e{log10mag:.6}\"")
        };
        // The budget the destination actually wants, so the deep end isn't rendered flat while
        // the shallow frames still cost almost nothing (they interpolate up from 2000).
        let target_iter = self
            .viewport
            .recommended_max_iter(self.render_cfg.max_iter)
            .max(2_000);
        // An L-system's full view is its framed home, at a magnification of its own; an
        // escape-time family's is 1×. "Deep" and the recentering zoom are measured from it.
        let ls_home = (self.fractal == crate::FractalKind::LSystem).then(|| self.lsystem_home_view());
        let home_l10 = ls_home.map_or(0.0, |(_, l10)| l10);
        let deep = log10mag - home_l10 > 8f64.log10();
        const SWOOP_SECS: f64 = 4.0;
        // A turned view: the dive turns the picture to it on the way in (design/view-rotation.md).
        let rotate_line = match self.viewport.rotation {
            0.0 => String::new(),
            r => format!("rotate = {r:?}\n"),
        };

        let mut s = String::new();
        s.push_str("# Fractadyne tour — generated by \"Tour from current view\".\n");
        s.push_str("# Zooms from the full view to a saved location. Play: Tools → Play tour;\n");
        s.push_str("# render: fractadyne --render-tour <this file> --out frames --mp4.\n");
        // A sliced formula needs the format that has slices: an older build warns then.
        let sliced = self.fractal == crate::FractalKind::Custom && self.custom.as_ref().is_some_and(|c| c.slice.is_some());
        // And masses the format that has them (design/masses.md §15), mirrors and lenses theirs
        // (design/optics.md step 5).
        let masses = self.masses.clone().filter(|m| {
            (!m.list().is_empty() || !m.optics().list().is_empty()) && self.fractal.takes_masses()
        });
        let format = if masses
            .as_ref()
            .is_some_and(|m| !m.optics().list().is_empty())
        {
            crate::scripting::OPTICS_FORMAT
        } else if masses
            .as_ref()
            .is_some_and(fractadyne_core::masses::Masses::moving)
        {
            crate::scripting::MOTION_FORMAT
        } else if masses.as_ref().is_some_and(|m| m.momentum() != 0.0) {
            crate::scripting::MOMENTUM_FORMAT
        } else if masses.is_some() {
            crate::scripting::MASSES_FORMAT
        } else if sliced {
            crate::scripting::SLICE_FORMAT
        } else {
            2
        };
        s.push_str(&format!("format_version = {format}\n"));
        s.push_str("name = \"Dive to view\"\n\n");
        s.push_str("[render]\n");
        s.push_str("size = \"1920x1080\"\n");
        s.push_str("fps = 30\n\n");
        // The destination, named once — keyframes reference it (and so can anything added later).
        s.push_str("[[location]]\n");
        s.push_str("id = \"target\"\n");
        s.push_str(&format!("re = \"{cx}\"\n"));
        s.push_str(&format!("im = \"{cy}\"\n\n"));

        // Phase 1 — the whole set (classic framing). `t` is absolute seconds throughout.
        s.push_str("[[keyframe]]            # full view\n");
        s.push_str("id = \"home\"\n");
        s.push_str("t = 0.0\n");
        s.push_str(&format!("fractal = \"{}\"\n", self.fractal.name()));
        // A custom view's formula, or the tour would refuse `fractal = "Custom"`. TOML's own string
        // quoting (via the toml crate) carries line breaks, quotes and any character verbatim.
        if let Some(c) = self.custom.as_ref().filter(|_| self.fractal == crate::FractalKind::Custom) {
            s.push_str(&format!("formula = {}\n", toml::Value::String(c.source.clone())));
            let used = &c.params[..c.params_used()];
            if !used.is_empty() {
                let pairs: Vec<String> = used.iter().map(|(re, im)| format!("[{re:?}, {im:?}]")).collect();
                s.push_str(&format!("formula_params = [{}]\n", pairs.join(", ")));
            }
            if c.slice.is_some() {
                s.push_str(&format!("formula_slice = {}\n", toml::Value::String(c.slice_line())));
            }
        }
        // The masses, each number exact (`{:?}`), held to the destination (inherited forward); with a
        // motion, each mass's start velocity and pin and the motion's time, held too.
        if let Some(m) = masses.as_ref().filter(|m| !m.list().is_empty()) {
            let moving = m.moving();
            let list: Vec<String> = m
                .list()
                .iter()
                .zip(m.motion().bodies)
                .map(|(m, b)| {
                    let motion = if moving {
                        format!(", {:?}, {:?}, {}", b.vx, b.vy, u8::from(b.pinned))
                    } else {
                        String::new()
                    };
                    format!(
                        "[{:?}, {:?}, {:?}, {:?}, {:?}{motion}]",
                        m.x, m.y, m.pull, m.swirl, m.soft
                    )
                })
                .collect();
            s.push_str(&format!("masses = [{}]\n", list.join(", ")));
            if m.falloff.power() != 1 {
                s.push_str(&format!("masses_falloff = {}\n", m.falloff.power()));
            }
            if m.momentum() != 0.0 {
                s.push_str(&format!("masses_momentum = {:?}\n", m.momentum()));
            }
            if m.motion().t != 0.0 {
                s.push_str(&format!("masses_time = {:?}\n", m.motion().t));
            }
        }
        // The mirrors and lenses, each in the command line's form with every number exact, and their
        // softness: held to the destination too.
        if let Some(o) = masses
            .as_ref()
            .map(|m| m.optics())
            .filter(|o| !o.list().is_empty())
        {
            let list: Vec<String> = o
                .list()
                .iter()
                .map(|e| toml::Value::String(crate::masses_text::element_text(e)).to_string())
                .collect();
            s.push_str(&format!("elements = [{}]\n", list.join(", ")));
            s.push_str(&format!("elements_softness = {:?}\n", o.softness()));
        }
        if self.julia_mode {
            s.push_str("julia = true\n");
        }
        if let Some(([x, y], l10)) = ls_home {
            // An L-system's own coordinates: from its framed home view, with its system, order and
            // angle (the tour leaves the order to follow the zoom unless it is fixed).
            let st = &self.lsystem;
            s.push_str(&format!("lsystem = {}\n", toml::Value::String(st.system.to_text())));
            match st.fixed_order {
                Some(n) => s.push_str(&format!("order = {n}\n")),
                None => s.push_str("order = \"auto\"\n"),
            }
            if let Some(a) = st.angle {
                s.push_str(&format!("angle = {a}\n"));
            }
            s.push_str(&format!("re = \"{x}\"\n"));
            s.push_str(&format!("im = \"{y}\"\n"));
            s.push_str(&format!("zoom = \"1e{l10:.9}\"\n"));
        } else {
            s.push_str(&format!("re = \"{hx}\"\n"));
            s.push_str(&format!("im = \"{hy}\"\n"));
            s.push_str("zoom = 1.0\n");
        }
        s.push_str("max_iter = 2000\n");
        s.push_str("hold = 1.5\n\n");

        let total = if deep {
            // Phase 2 — pan onto the target while still zoomed out (so the pan never happens deep).
            s.push_str("[[keyframe]]            # recenter onto the target (still zoomed out)\n");
            s.push_str("id = \"recenter\"\n");
            s.push_str(&format!("t = {}\n", 1.5 + SWOOP_SECS));
            s.push_str("location = \"target\"\n");
            match ls_home {
                Some(_) => s.push_str(&format!("zoom = \"1e{:.9}\"\n", home_l10 + 8f64.log10())),
                None => s.push_str("zoom = 8.0\n"),
            }
            s.push_str("max_iter = 3000\n");
            s.push_str("ease = \"smooth\"\n");
            s.push_str("hold = 0.5\n\n");
            // Phase 3 — the dive. Center inherited ⇒ held fixed on the point.
            s.push_str("[[keyframe]]            # dive in (center fixed — inherited from above)\n");
            s.push_str("id = \"dive\"\n");
            s.push_str(&format!("t = {}\n", 1.5 + SWOOP_SECS + 0.5 + secs));
            s.push_str(&format!("zoom = {target_zoom}\n"));
            s.push_str(&format!("max_iter = {target_iter}\n"));
            s.push_str(&rotate_line);
            s.push_str("ease = \"out\"        # decelerate onto the point\n");
            s.push_str("hold = 2.0\n");
            1.5 + SWOOP_SECS + 0.5 + secs + 2.0
        } else {
            // Shallow: a single zoom straight to the target.
            s.push_str("[[keyframe]]            # zoom to the current view\n");
            s.push_str("id = \"dive\"\n");
            s.push_str(&format!("t = {}\n", 1.5 + secs));
            s.push_str("location = \"target\"\n");
            s.push_str(&format!("zoom = {target_zoom}\n"));
            s.push_str(&format!("max_iter = {target_iter}\n"));
            s.push_str(&rotate_line);
            s.push_str("ease = \"out\"\n");
            s.push_str("hold = 2.0\n");
            1.5 + secs + 2.0
        };

        if !note.is_empty() {
            s.push('\n');
            s.push_str("[[annotation]]\n");
            s.push_str("kind = \"caption\"\n");
            // Escape backslashes and quotes so the TOML basic string round-trips.
            let esc = note.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n");
            s.push_str(&format!("text = \"{esc}\"\n"));
            s.push_str("t = 0.0\n");
            s.push_str(&format!("secs = {total:.1}\n"));
        }
        s
    }

    /// Transient status toast (fades out over ~4.5s), e.g. the minibrot-finder result.
    pub(crate) fn draw_toast(&mut self, ctx: &egui::Context) {
        let Some((msg, t0)) = self.toast.clone() else {
            return;
        };
        let age = ctx.input(|i| i.time) - t0;
        if age < 4.5 {
            let fade = ((4.5 - age) / 0.6).clamp(0.0, 1.0) as f32;
            egui::Area::new(egui::Id::new("fractadyne.toast"))
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 12.0))
                .interactable(false)
                .show(ctx, |ui| {
                    let fill = ui.visuals().extreme_bg_color.gamma_multiply(fade);
                    let accent = ui.visuals().hyperlink_color.gamma_multiply(fade);
                    let ink = ui.visuals().strong_text_color().gamma_multiply(fade);
                    egui::Frame::popup(ui.style())
                        .fill(fill)
                        .stroke(egui::Stroke::new(1.0_f32, accent))
                        .show(ui, |ui| {
                            // Wrap only for a message that would not fit the window: the default
                            // wrap width broke "…Misiurewicz point… (36 s; any input stops)" in
                            // the middle of its parenthesis. Messages that want two lines carry
                            // their own newline (the autopilot's do), which a label honors.
                            ui.set_max_width((ctx.screen_rect().width() - 48.0).clamp(240.0, 900.0));
                            ui.label(egui::RichText::new(msg).color(ink));
                        });
                });
            ctx.request_repaint(); // keep fading
        } else {
            self.toast = None;
        }
    }

    /// Bookmarks manager — add the current view, jump to / delete saved locations (with thumbnails).
    pub(crate) fn draw_bookmarks_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.bookmarks_open {
            return;
        }
        let mut open = self.dialogs.bookmarks_open;
        let mut jump: Option<usize> = None;
        let mut delete: Option<usize> = None;
        let mut changed = false;
        let mut close = false;
        // Pre-load thumbnail textures (mutable) before the immutable draw loop below.
        let thumb_ids: Vec<String> = self.bookmarks.iter().map(|b| b.thumb.clone()).collect();
        for id in &thumb_ids {
            let _ = self.bookmark_thumb_texture(ctx, id);
        }
        egui::Window::new(tr!(dlg_bookmarks_title))
            .id(egui::Id::new("fractadyne.dlg.bookmarks"))
            .open(&mut open)
            .default_size([440.0, 480.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.bookmark_name)
                            .hint_text(tr!(dlg_bookmarks_name_hint))
                            .desired_width(240.0),
                    );
                    if ui.button(format!("{} {}", crate::icons::BOOKMARK, tr!(dlg_bookmarks_add))).clicked() {
                        let name = self.bookmark_name.clone();
                        self.add_bookmark(&name);
                        self.bookmark_name.clear();
                    }
                });
                ui.separator();
                if self.bookmarks.is_empty() {
                    ui.label(tr!(dlg_bookmarks_empty));
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (i, b) in self.bookmarks.iter().enumerate() {
                        ui.horizontal(|ui| {
                            // Thumbnail preview (fixed 80px wide, aspect-preserving).
                            if let Some(tex) = self.thumb_cache.get(&b.thumb) {
                                let sz = tex.size_vec2();
                                let w = 80.0_f32;
                                ui.add(egui::Image::new(egui::load::SizedTexture::new(
                                    tex.id(),
                                    egui::vec2(w, w * sz.y / sz.x.max(1.0)),
                                )));
                            } else {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(80.0, 56.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    rect,
                                    egui::CornerRadius::same(2),
                                    egui::Color32::from_black_alpha(80),
                                );
                            }
                            ui.vertical(|ui| {
                                ui.label(&b.name);
                                let zoom = meta_get(&b.meta, "zoom");
                                if !zoom.is_empty() {
                                    ui.label(egui::RichText::new(format!("{zoom}×")).weak().small());
                                }
                                ui.horizontal(|ui| {
                                    if crate::theme::confirm_button(ui, &tr!(dlg_go)).clicked() {
                                        jump = Some(i);
                                    }
                                    if ui.button(crate::icons::DELETE).on_hover_text(tr!(dlg_bookmarks_delete_hover)).clicked() {
                                        delete = Some(i);
                                    }
                                });
                            });
                        });
                        ui.separator();
                    }
                });
                ui.separator();
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(dlg_close)).clicked() {
                        close = true;
                    }
                });
            });
        if let Some(i) = jump {
            self.bookmark_jump(i); // restores the view + arms heal-on-jump for a missing thumb
        }
        if let Some(i) = delete {
            // Remove the bookmark, then the thumbnail file + cached texture it named.
            if let Some(id) = crate::take_bookmark(&mut self.bookmarks, i) {
                if let Some(p) = Self::bookmark_thumb_path(&id) {
                    let _ = std::fs::remove_file(p);
                }
                self.thumb_cache.remove(&id);
            }
            changed = true;
        }
        if changed {
            self.save_bookmarks();
        }
        self.dialogs.bookmarks_open = open && !close;
    }

    /// Benchmark configuration dialog — pick current-settings vs standardized (resolution/depth/
    /// burn-in) and start the run.
    pub(crate) fn draw_bench_config_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.bench_dialog_open {
            return;
        }
        let mut open = self.dialogs.bench_dialog_open;
        let mut run_now = false;
        egui::Window::new(tr!(dlg_bench_title))
            .id(egui::Id::new("fractadyne.dlg.bench-config"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(tr!(dlg_bench_mode));
                ui.radio_value(&mut self.bench.cfg.standard, false, tr!(dlg_bench_current))
                    .on_hover_text(tr!(dlg_bench_current_hover));
                ui.radio_value(&mut self.bench.cfg.standard, true, tr!(dlg_bench_standard))
                    .on_hover_text(tr!(dlg_bench_standard_hover));
                ui.add_enabled_ui(self.bench.cfg.standard, |ui| {
                    ui.separator();
                    ui.label(tr!(dlg_bench_resolution));
                    egui::ComboBox::from_id_salt("bench_res")
                        .selected_text(self.bench.cfg.res.label())
                        .show_ui(ui, |ui| {
                            for r in BenchRes::ALL {
                                ui.selectable_value(&mut self.bench.cfg.res, r, r.label());
                            }
                        });
                    ui.add_space(4.0);
                    ui.label(tr!(dlg_bench_depth));
                    egui::ComboBox::from_id_salt("bench_depth")
                        .selected_text(self.bench.cfg.depth.ui_label())
                        .show_ui(ui, |ui| {
                            for d in BenchDepth::ALL {
                                ui.selectable_value(&mut self.bench.cfg.depth, d, d.ui_label());
                            }
                        })
                        .response
                        .on_hover_text(tr!(dlg_bench_depth_hover));
                    ui.add_space(4.0);
                    ui.checkbox(&mut self.bench.cfg.burnin, tr!(dlg_bench_burnin))
                        .on_hover_text(tr!(dlg_bench_burnin_hover));
                    ui.add_enabled_ui(self.bench.cfg.burnin, |ui| {
                        ui.add(egui::Slider::new(&mut self.bench.cfg.passes, 2..=200).text(tr!(dlg_bench_passes)));
                    });
                });
                // ⚠**Above the action row, not below it.** This sentence describes what Run is
                // about to do, so it belongs with the settings it summarizes — and `UI-DESIGN.md`
                // §8.2 puts the actions LAST. It was underneath, which nobody could see while the
                // window was stretching itself to the full height of the app: the buttons floated
                // in the middle and this line sat somewhere below them. Fixing the growth is what
                // made the ordering visible.
                if self.bench.cfg.standard {
                    let (w, h) = self.bench.cfg.res.dims();
                    ui.add_space(2.0);
                    ui.weak(tr!(
                        dlg_bench_std_summary,
                        size = format!("{w}×{h}"),
                        ss = scripting::STD_AA,
                        depth = format!("1e{:.0}", self.bench.cfg.depth.zoom_log10()),
                    ));
                }
                ui.separator();
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(dlg_cancel)).clicked() {
                        self.dialogs.bench_dialog_open = false;
                    }
                    if crate::theme::confirm_button(ui, &tr!(dlg_bench_run)).clicked() {
                        run_now = true;
                    }
                });
            });
        self.dialogs.bench_dialog_open = open;
        if run_now {
            self.dialogs.bench_dialog_open = false;
            if self.bench.cfg.standard {
                let passes = if self.bench.cfg.burnin { self.bench.cfg.passes } else { 1 };
                let run = self.begin_standard_bench(self.bench.cfg.res, passes, self.bench.cfg.depth);
                self.bench.std = Some(run);
                ctx.request_repaint();
            } else {
                self.start_benchmark();
            }
        }
    }

    /// Standardized-benchmark progress window (advances one dive-frame per event-loop tick).
    pub(crate) fn draw_bench_progress_dialog(&mut self, ctx: &egui::Context) {
        let Some((label, done, total, last_fps, (fdone, ftotal))) =
            self.bench.std.as_ref().map(|r| {
                (r.res.label(), r.passes_done, r.passes_total, r.pass_fps.last().copied(), r.frame_progress())
            })
        else {
            return;
        };
        let mut cancel = false;
        egui::Window::new(tr!(dlg_bench_progress_title))
            .id(egui::Id::new("fractadyne.dlg.bench-progress"))
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr!(dlg_bench_progress_mode, resolution = label));
                });
                if total > 1 {
                    ui.label(tr!(dlg_bench_progress_pass, pass = (done + 1).min(total), total = total));
                } else {
                    ui.label(tr!(dlg_bench_progress_dive));
                }
                // Per-pass frame progress so it's visibly advancing (not hung) even mid-pass.
                ui.add(
                    egui::ProgressBar::new(fdone as f32 / ftotal.max(1) as f32)
                        .text(tr!(dlg_bench_progress_frame, done = fdone, total = ftotal)),
                );
                if let Some(f) = last_fps {
                    ui.label(tr!(dlg_bench_progress_last, fps = crate::i18n::decimal(f, 1)));
                }
                ui.add_space(4.0);
                // ⚠**This window has no title-bar ✕** (no `.open()`), by design: dismissing a run
                // is canceling it, and a ✕ that silently abandoned a benchmark mid-dive would be a
                // second, quieter way to do something that deserves saying. Cancel is the only exit,
                // which is exactly why it belongs where every other dialog's actions are.
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(dlg_cancel)).clicked() {
                        cancel = true;
                    }
                });
            });
        if cancel {
            if let Some(run) = self.bench.std.take() {
                let report = (!run.pass_fps.is_empty()).then(|| self.format_std_bench(&run));
                let snap = run.take_snapshot();
                self.restore_from_bench(snap);
                if let Some(r) = report {
                    self.bench.report = Some(r);
                    self.dialogs.bench_open = true;
                }
            }
        }
    }

    /// Generic titled-message dialog (`dialogs.notice`) — a one-off notice with a Copy button and
    /// a Close. Used for errors that warrant a dialog over a fleeting toast (e.g. a script that
    /// fails to load), so the message no longer has to borrow an unrelated window's title.
    pub(crate) fn draw_notice_dialog(&mut self, ctx: &egui::Context) {
        let Some((title, body)) = self.dialogs.notice.clone() else {
            return;
        };
        let mut open = true; // the window's own [x] close button
        let mut close_clicked = false; // the explicit Close button inside the body
        egui::Window::new(&title)
            // Keyed by the title, as before: each notice sizes itself, not the previous one's size.
            .id(egui::Id::new(("fractadyne.notice", &title)))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.monospace(&body);
                ui.add_space(6.0);
                ui.separator();
                // ⚠Added right-to-left: Close first so it lands rightmost, reading "Copy · Close".
                crate::theme::action_row(ui, |ui| {
                    // The notice's only way out, so it carries the same X as every Cancel — it is
                    // the dismiss gesture whatever the word on it says.
                    if crate::theme::cancel_button(ui, &tr!(dlg_close)).clicked() {
                        close_clicked = true;
                    }
                    if ui.button(format!("{} {}", crate::icons::COPY, tr!(dlg_copy))).clicked() {
                        ui.ctx().copy_text(body.clone());
                    }
                });
            });
        if !open || close_clicked {
            self.dialogs.notice = None;
        }
    }

    /// The accelerated build's "MPFR libraries not found" notice. Like [`draw_notice_dialog`] but
    /// with a "Don't show this again" checkbox (persisted via `mpfr_warning_suppressed`) — the one
    /// thing the generic notice cannot carry. The body already names the folder to copy the DLLs
    /// into and lists each download URL on its own line (see `mpfr_missing_message`).
    pub(crate) fn draw_backend_notice_dialog(&mut self, ctx: &egui::Context) {
        let Some(body) = self.dialogs.backend_notice.clone() else {
            return;
        };
        let mut open = true;
        let mut close_clicked = false;
        egui::Window::new(tr!(dlg_backend_title))
            .id(egui::Id::new("fractadyne.dlg.backend-notice"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .default_width(470.0)
            .show(ctx, |ui| {
                // A wrapped label, not monospace: the paths and URLs are long, and monospace with
                // no wrap would run off the window.
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.label(&body);
                ui.add_space(6.0);
                ui.checkbox(&mut self.dialogs.backend_notice_suppress, tr!(dlg_backend_dont_show));
                ui.separator();
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(dlg_close)).clicked() {
                        close_clicked = true;
                    }
                    if ui.button(format!("{} {}", crate::icons::COPY, tr!(dlg_copy))).clicked() {
                        ui.ctx().copy_text(body.clone());
                    }
                });
            });
        if !open || close_clicked {
            // The checkbox is the setting; the autosave persists it (like every other preference).
            self.mpfr_warning_suppressed = self.dialogs.backend_notice_suppress;
            self.dialogs.backend_notice = None;
        }
    }

    /// Benchmark results window — show the report, copy/save it, or reopen the config to run again.
    pub(crate) fn draw_bench_results_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.bench_open {
            return;
        }
        let mut open = self.dialogs.bench_open;
        let mut run_again = false;
        let mut close = false;
        // Captured inside the egui closure (which borrows `self`), surfaced as a toast after it.
        // The saved directory is likewise captured out and folded into the shared dialog memory
        // once the closure's borrow of `self` ends.
        let mut bench_save: Option<std::io::Result<()>> = None;
        let mut bench_save_dir: Option<std::path::PathBuf> = None;
        let start_dir = self.dialog_dir_default();
        egui::Window::new(tr!(dlg_bench_results_title))
            .id(egui::Id::new("fractadyne.dlg.bench-results"))
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                if let Some(r) = self.bench.report.clone() {
                    ui.monospace(&r);
                    ui.add_space(6.0);
                    ui.separator();
                    // ⚠**Added right-to-left, so this reads BACKWARDS**: the first widget lands
                    // rightmost. Visually it comes out Copy · Save… · Run again… · Close — the
                    // dismiss last, the way every other dialog ends (`UI-DESIGN.md` §8.2).
                    crate::theme::action_row(ui, |ui| {
                        if ui.button(format!("{} {}", crate::icons::CLOSE, tr!(dlg_close))).clicked() {
                            close = true;
                        }
                        if ui.button(format!("{} {}", crate::icons::REFRESH, tr!(dlg_bench_results_run_again))).clicked() {
                            run_again = true;
                        }
                        // ⭐SAVE, not CONFIRM: §8.1 gives an established task verb its own glyph.
                        if ui.button(format!("{} {}", crate::icons::SAVE, tr!(dlg_bench_results_save))).clicked() {
                            if let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
                                .add_filter(tr!(dlg_filter_text), &["txt"])
                                .set_directory(&start_dir)
                                .set_file_name("fractadyne_benchmark.txt")
                                .save_file())
                            {
                                bench_save_dir = path.parent().map(|p| p.to_path_buf());
                                bench_save = Some(std::fs::write(path, &r));
                            }
                        }
                        if ui.button(format!("{} {}", crate::icons::COPY, tr!(dlg_copy))).clicked() {
                            ui.ctx().copy_text(r.clone());
                        }
                    });
                } else {
                    ui.label(tr!(dlg_bench_results_none));
                    ui.separator();
                    crate::theme::action_row(ui, |ui| {
                        if ui.button(format!("{} {}", crate::icons::CLOSE, tr!(dlg_close))).clicked() {
                            close = true;
                        }
                    });
                }
            });
        self.dialogs.bench_open = open && !close;
        if let Some(d) = bench_save_dir {
            self.remember_dir(&d);
        }
        if let Some(res) = bench_save {
            self.set_toast(
                match res {
                    Ok(()) => tr!(dlg_bench_results_saved),
                    Err(e) => tr!(dlg_save_failed, error = e.to_string()),
                },
                ctx,
            );
        }
        // Close the results and reopen the benchmark tool to configure another run.
        if run_again {
            self.dialogs.bench_open = false;
            self.dialogs.bench_dialog_open = true;
        }
    }

    /// Gallery browser — scan a folder of exported PNG/EXR images and reopen any view (lazy thumbs).
    pub(crate) fn draw_gallery_dialog(&mut self, ctx: &egui::Context) {
        if !self.gallery.open {
            return;
        }
        let mut open = self.gallery.open;
        let mut to_open: Option<String> = None;
        let mut do_rescan = false;
        let mut close = false;
        egui::Window::new(tr!(dlg_gallery_title))
            .id(egui::Id::new("fractadyne.dlg.gallery"))
            .open(&mut open)
            .default_size([540.0, 620.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(tr!(dlg_gallery_folder)).clicked() {
                        if let Some(d) = crate::diag::modal(|| rfd::FileDialog::new()
                            .set_directory(&self.gallery.dir)
                            .pick_folder())
                        {
                            self.remember_dir(&d);
                            self.gallery.dir = d;
                            do_rescan = true;
                        }
                    }
                    if ui.button(format!("{} {}", crate::icons::REFRESH, tr!(dlg_gallery_refresh))).clicked() {
                        do_rescan = true;
                    }
                    ui.label(
                        egui::RichText::new(self.gallery.dir.display().to_string())
                            .weak()
                            .small(),
                    );
                });
                ui.separator();
                if self.gallery.entries.is_empty() {
                    ui.label(tr!(dlg_gallery_empty));
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for entry in &self.gallery.entries {
                        ui.horizontal(|ui| {
                            match &entry.thumb {
                                Some(t) => {
                                    let s = t.size();
                                    ui.add(egui::Image::new(egui::load::SizedTexture::new(
                                        t.id(),
                                        egui::vec2(s[0] as f32, s[1] as f32),
                                    )));
                                }
                                None => {
                                    ui.add_sized(
                                        [160.0, 100.0],
                                        egui::Label::new(egui::RichText::new("…").weak()),
                                    );
                                }
                            }
                            ui.vertical(|ui| {
                                let title = if entry.fractal.is_empty() {
                                    tr!(dlg_gallery_untitled)
                                } else {
                                    entry.fractal.clone()
                                };
                                ui.strong(title);
                                ui.label(tr!(dlg_gallery_zoom, zoom = &entry.zoom, saved = &entry.saved));
                                if !entry.notes.is_empty() {
                                    ui.label(tr!(dlg_gallery_notes, notes = &entry.notes));
                                }
                                ui.label(egui::RichText::new(&entry.app_version).weak().small());
                                if ui.button(tr!(dlg_gallery_open)).clicked() {
                                    to_open = Some(entry.meta.clone());
                                }
                            });
                        });
                        ui.separator();
                    }
                });
                ui.separator();
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(dlg_close)).clicked() {
                        close = true;
                    }
                });
            });
        self.gallery.open = open && !close;
        if do_rescan {
            self.scan_gallery();
        }
        if let Some(meta) = to_open {
            // Checked, and its report said, like File ▸ Open (review finding 7): this door threw both
            // away. `None` = the checksum did not match and the prompt has it.
            if let Some(report) = self.load_view_checked(&meta, tr!(dlg_gallery_title)) {
                self.export.status = Some(match report.note() {
                    None => tr!(dlg_gallery_loaded),
                    Some(n) => format!("{} {n}", tr!(dlg_gallery_loaded)),
                });
            }
        }
        // Lazily decode one thumbnail per frame so scanning a folder never freezes.
        if let Some(entry) = self.gallery.entries.iter_mut().find(|e| !e.thumb_tried) {
            entry.thumb_tried = true;
            // ⭐A `.fdn` has no pixels of its own — its picture is the base64 PNG it carries.
            // An image file is decoded and downsampled as before.
            let is_view_file = entry
                .path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("fdn"));
            let decoded = if is_view_file {
                crate::export::decode_embedded_thumbnail(&entry.meta)
            } else {
                fractadyne_export::read_thumbnail(&entry.path, 160).ok()
            };
            if let Some((tw, th, rgba)) = decoded {
                let img =
                    egui::ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &rgba);
                let name = format!("thumb:{}", entry.path.display());
                entry.thumb = Some(ctx.load_texture(name, img, egui::TextureOptions::LINEAR));
            }
            ctx.request_repaint();
        }
    }

    /// Export-image dialog — width/aspect/format/HUD/folder options, then Export (auto-named into
    /// the chosen folder) or Save as… `gpu` is needed to dispatch the render.
    pub(crate) fn draw_export_dialog(
        &mut self,
        ctx: &egui::Context,
        gpu: &Option<(eframe::wgpu::Device, eframe::wgpu::Queue)>,
    ) {
        if !self.export.open {
            return;
        }
        let mut open = self.export.open;
        let mut do_export = false;
        let mut do_export_as = false;
        let mut close_export = false;
        egui::Window::new(tr!(dlg_export_title))
            .id(egui::Id::new("fractadyne.dlg.export"))
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                // Size presets. The dialog's underlying model is width + aspect (height is
                // derived), so a preset sets BOTH — `aspect_key_for` guarantees the listed
                // dimensions are reproducible in that model, which is why the table is shared with
                // the tour-render dialog rather than duplicated with different rounding.
                let cur_h = self.export_height();
                let cur_preset = crate::STANDARD_SIZES
                    .iter()
                    .find(|(_, w, h)| *w == self.export.width && *h == cur_h)
                    .map(|(l, _, _)| *l);
                let custom = self.export.custom_size || cur_preset.is_none();
                egui::ComboBox::new("fractadyne.dlg.export.size", tr!(dlg_export_size))
                    .width(210.0)
                    // Tall enough for every preset plus Custom: egui's default popup height
                    // showed only the first ten, which hid the ultrawide/DCI entries AND put
                    // "Custom…" behind a scroll nobody would look for.
                    .height(460.0)
                    .selected_text(if custom {
                        tr!(dlg_export_size_custom_current, size = format!("{}×{}", self.export.width, cur_h))
                    } else {
                        crate::size_preset_label(cur_preset.unwrap_or_default())
                    })
                    .show_ui(ui, |ui| {
                        // Custom FIRST, not last: the preset list is long enough to overflow the
                        // popup and scroll, and a "Custom…" below the fold is one nobody finds.
                        // Ordering it first is robust to the list growing; a taller popup is not.
                        if ui
                            .selectable_label(custom, tr!(dlg_export_size_custom))
                            .on_hover_text(tr!(dlg_export_size_custom_hover))
                            .clicked()
                        {
                            self.export.custom_size = true;
                        }
                        ui.separator();
                        for (label, w, h) in crate::STANDARD_SIZES {
                            let on = !custom && cur_preset == Some(*label);
                            if ui.selectable_label(on, crate::size_preset_label(label)).clicked() {
                                self.export.width = *w;
                                if let Some(k) = crate::aspect_key_for(*w, *h) {
                                    self.export.aspect = k.to_string();
                                }
                                self.export.custom_size = false;
                            }
                        }
                    });
                if custom {
                    ui.horizontal(|ui| {
                        ui.label(tr!(dlg_export_width));
                        ui.add(
                            egui::DragValue::new(&mut self.export.width).range(16..=32768).speed(8),
                        );
                        ui.label(tr!(dlg_export_height_from_aspect, height = cur_h.to_string()));
                    });
                }
                egui::ComboBox::new("fractadyne.dlg.export.ss", tr!(dlg_export_ss))
                    .selected_text(format!("{}×", self.export.ss))
                    .show_ui(ui, |ui| {
                        for s in [1u32, 2, 3, 4] {
                            ui.selectable_value(&mut self.export.ss, s, format!("{s}×"));
                        }
                    });
                egui::ComboBox::new("fractadyne.dlg.export.aspect", tr!(dlg_export_aspect))
                    .selected_text(if self.export.aspect == "window" {
                        tr!(dlg_export_aspect_window)
                    } else {
                        self.export.aspect.clone()
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.export.aspect,
                            "window".to_string(),
                            tr!(dlg_export_aspect_window),
                        );
                        for (k, _) in EXPORT_ASPECTS {
                            ui.selectable_value(&mut self.export.aspect, k.to_string(), k);
                        }
                    });
                ui.horizontal(|ui| {
                    ui.label(tr!(dlg_export_format));
                    for f in ExportFormat::ALL {
                        ui.radio_value(&mut self.export.format, f, f.label());
                    }
                });
                // A JPG's quality, a GIF's palette: indented under the format, with the note that
                // each is lossy (a PNG is the exact copy).
                let note = |ui: &mut egui::Ui, text: String| {
                    ui.horizontal(|ui| {
                        ui.add_space(ui.spacing().indent * 0.5);
                        ui.add(egui::Label::new(egui::RichText::new(text).weak().small()).wrap());
                    });
                };
                match self.export.format {
                    ExportFormat::Jpeg => {
                        ui.horizontal(|ui| {
                            ui.add_space(ui.spacing().indent * 0.5);
                            ui.label(tr!(dlg_export_jpeg_quality));
                            let r = ui.add(egui::Slider::new(&mut self.export.jpeg_quality, 1..=100));
                            if crate::ui::panels::slider_double_clicked(&r) {
                                self.export.jpeg_quality = fractadyne_export::JPEG_QUALITY_DEFAULT;
                            }
                            r.on_hover_text(format!("{}\n\n{}", tr!(dlg_export_jpeg_quality_hover), tr!(panel_double_click_reset)));
                        });
                        note(ui, tr!(dlg_export_jpeg_note));
                    }
                    ExportFormat::Avif => {
                        ui.horizontal(|ui| {
                            ui.add_space(ui.spacing().indent * 0.5);
                            ui.label(tr!(dlg_export_avif_quality));
                            let r = ui.add(egui::Slider::new(&mut self.export.avif_quality, 1..=100));
                            if crate::ui::panels::slider_double_clicked(&r) {
                                self.export.avif_quality = fractadyne_export::AVIF_QUALITY_DEFAULT;
                            }
                            r.on_hover_text(format!("{}\n\n{}", tr!(dlg_export_avif_quality_hover), tr!(panel_double_click_reset)));
                        });
                        note(ui, tr!(dlg_export_avif_note));
                    }
                    ExportFormat::Gif => {
                        ui.horizontal(|ui| {
                            ui.add_space(ui.spacing().indent * 0.5);
                            ui.label(tr!(dlg_export_gif_colors));
                            let r = ui.add(egui::Slider::new(
                                &mut self.export.gif_colors,
                                fractadyne_export::GIF_COLORS_MIN..=fractadyne_export::GIF_COLORS_MAX,
                            ));
                            if crate::ui::panels::slider_double_clicked(&r) {
                                self.export.gif_colors = fractadyne_export::GIF_COLORS_DEFAULT;
                            }
                            r.on_hover_text(format!("{}\n\n{}", tr!(dlg_export_gif_colors_hover), tr!(panel_double_click_reset)));
                            ui.checkbox(&mut self.export.gif_dither, tr!(dlg_export_gif_dither))
                                .on_hover_text(tr!(dlg_export_gif_dither_hover));
                        });
                        note(ui, tr!(dlg_export_gif_note));
                    }
                    ExportFormat::Png | ExportFormat::Exr => {}
                }
                ui.checkbox(&mut self.show_location, tr!(dlg_export_hud))
                    .on_hover_text(tr!(dlg_export_hud_hover));
                // Glitch correction's only home since stage B1 (design/command-palette.md §4.1): an
                // export option. Ctrl+P finds it here.
                let r = ui
                    .checkbox(&mut self.render_cfg.glitch_correct, tr!(dlg_export_glitch))
                    .on_hover_text(tr!(dlg_export_glitch_hover));
                self.reveal_mark(ui, crate::i18n::id::dlg_export_glitch, &r);
                if self.viewport.magnification() >= PERT_FE_THRESHOLD {
                    ui.label(
                        egui::RichText::new(tr!(dlg_export_deep_note))
                            .weak()
                            .small(),
                    );
                }
                if self.dual {
                    egui::ComboBox::new("fractadyne.dlg.export.dual", tr!(dlg_export_dual))
                        .selected_text(match self.export.dual_mode {
                            DualExport::SideBySide => tr!(dlg_export_dual_side),
                            DualExport::Separate => tr!(dlg_export_dual_separate),
                            DualExport::ActiveOnly => tr!(dlg_export_dual_map),
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.export.dual_mode,
                                DualExport::SideBySide,
                                tr!(dlg_export_dual_side),
                            );
                            ui.selectable_value(
                                &mut self.export.dual_mode,
                                DualExport::Separate,
                                tr!(dlg_export_dual_separate),
                            );
                            ui.selectable_value(
                                &mut self.export.dual_mode,
                                DualExport::ActiveOnly,
                                tr!(dlg_export_dual_map),
                            );
                        });
                }
                ui.horizontal(|ui| {
                    ui.label(tr!(dlg_export_notes));
                    let hint = tr!(dlg_export_notes_hint);
                    let (w, fits) = crate::theme::hinted_width(ui, &hint, 220.0);
                    let field = egui::TextEdit::singleline(&mut self.export.notes).char_limit(120).desired_width(w);
                    let resp = if fits {
                        ui.add(field.hint_text(hint))
                    } else {
                        ui.add(field).on_hover_text(hint)
                    };
                    if resp.changed() && self.export.notes.chars().count() > 120 {
                        self.export.notes = self.export.notes.chars().take(120).collect();
                    }
                });
                ui.label(tr!(
                    dlg_export_output,
                    width = self.export.width.to_string(),
                    height = self.export_height().to_string(),
                    left = 120usize.saturating_sub(self.export.notes.chars().count()),
                ));
                // ⭐**Say what a different aspect does to the framing.** The export CONTAINS the
                // window view, so a mismatched aspect always reveals more plane on one axis and
                // never crops — but "you will see more than you composed" is exactly the kind of
                // thing that should not be discovered in Photoshop.
                if let Some((axis, pct)) = self.export_extra_view() {
                    // `axis` is the token "width" or "height" (`export_extra_view`), matched
                    // here so each case is a whole sentence of its own.
                    let percent = format!("{pct:.0}");
                    ui.label(
                        egui::RichText::new(if axis == "width" {
                            tr!(dlg_export_extra_width, percent = percent)
                        } else {
                            tr!(dlg_export_extra_height, percent = percent)
                        })
                        .weak()
                        .small(),
                    );
                }
                ui.label(
                    egui::RichText::new(tr!(dlg_export_tiles_note))
                        .weak()
                        .small(),
                );
                // Target directory: a persistent folder that "Export" saves into (auto name).
                let target_dir = self
                    .export.last_dir
                    .clone()
                    .filter(|d| d.is_dir())
                    .unwrap_or_else(Self::pictures_dir);
                ui.horizontal(|ui| {
                    ui.label(tr!(dlg_export_folder));
                    if ui
                        .button(tr!(dlg_export_choose))
                        .on_hover_text(tr!(dlg_export_choose_hover))
                        .clicked()
                    {
                        if let Some(d) = crate::diag::modal(|| rfd::FileDialog::new().set_directory(&target_dir).pick_folder()) {
                            self.remember_dir(&d);
                            self.export.last_dir = Some(d);
                        }
                    }
                });
                ui.label(
                    egui::RichText::new(target_dir.display().to_string())
                        .weak()
                        .small(),
                );
                ui.checkbox(&mut self.export.open_after, tr!(dlg_export_open_after))
                    .on_hover_text(tr!(dlg_export_open_after_hover));
                // Every graphics card of this machine renders the image (design/multi-gpu.md
                // Phase 2), offered when there are two or more.
                if let Some(n) = self.card_list().map(<[_]>::len).filter(|&n| n >= 2) {
                    ui.checkbox(&mut self.export.all_gpus, tr!(dlg_export_all_gpus, count = n))
                        .on_hover_text(tr!(dlg_export_all_gpus_hover));
                }
                ui.add_space(6.0);
                let busy = self.export.task.is_some() || self.export.prep.is_some();
                let elapsed = self
                    .export.started
                    .map(|t| Self::fmt_export_duration(t.elapsed()));
                if self.export.prep.is_some() {
                    // Deep export: the bignum reference is building off-thread (UI stays live).
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new());
                        ui.label(tr!(dlg_export_preparing));
                    });
                } else if busy {
                    let p = self.export.progress.load(std::sync::atomic::Ordering::Relaxed);
                    if p >= 2000 {
                        // Rendering done; encoding/writing the file (not cancelable).
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new());
                            ui.label(tr!(dlg_export_saving));
                        });
                    } else {
                        ui.label(tr!(dlg_export_rendering));
                        ui.add(egui::ProgressBar::new(p as f32 / 1000.0).show_percentage());
                        if crate::theme::cancel_button(ui, &tr!(dlg_cancel)).clicked() {
                            self.export.cancel
                                .store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                }
                // Live elapsed readout while an export is in flight (updated each frame; the
                // busy pollers above request repaints). The final total is folded into the
                // status line on completion.
                if busy {
                    if let Some(t) = &elapsed {
                        ui.label(egui::RichText::new(tr!(dlg_export_elapsed, time = t)).weak().small());
                    }
                } else {
                    ui.separator();
                    // ⚠Added right-to-left, so this reads BACKWARDS: Cancel first to
                    // land rightmost, giving "Export · Save as… · Cancel".
                    crate::theme::action_row(ui, |ui| {
                        if crate::theme::cancel_button(ui, &tr!(dlg_cancel))
                            .on_hover_text(tr!(dlg_export_cancel_hover))
                            .clicked()
                        {
                            close_export = true;
                        }
                        if ui
                            .button(format!("{} {}", crate::icons::SAVE, tr!(dlg_export_save_as)))
                            .on_hover_text(tr!(dlg_export_save_as_hover))
                            .clicked()
                        {
                            do_export_as = true;
                        }
                        if crate::theme::confirm_button(ui, &tr!(dlg_export_export))
                            .on_hover_text(tr!(dlg_export_export_hover))
                            .clicked()
                        {
                            do_export = true;
                        }
                    });
                }
                if let Some(s) = &self.export.status {
                    ui.add_space(6.0);
                    ui.label(s);
                }
            });
        self.export.open = open && !close_export;
        if do_export {
            if let Some((dev, q)) = gpu {
                // Save straight into the chosen folder with an auto (timestamped) name.
                let dir = self
                    .export.last_dir
                    .clone()
                    .filter(|d| d.is_dir())
                    .unwrap_or_else(Self::pictures_dir);
                let path = dir.join(self.export_default_name());
                self.start_export_to(ctx, dev.clone(), q.clone(), path);
            } else {
                self.export.status = Some(tr!(dlg_gpu_not_available));
            }
        }
        if do_export_as {
            if let Some((dev, q)) = gpu {
                self.start_export(ctx, dev.clone(), q.clone());
            } else {
                self.export.status = Some(tr!(dlg_gpu_not_available));
            }
        }
    }
}
