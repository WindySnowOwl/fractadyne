//! The accelerated-download, help and update windows, the toasts and the MPFR recovery check.

use super::*;

/// Direct download URL for the accelerated package matching `version`.
///
/// Version-MATCHED on purpose. The two builds share settings, saved session and locations, so a
/// user can move between them freely -- which is exactly why handing them a "latest" link would be
/// the one way to cause confusion here: they would be running two different feature sets against
/// one shared session without being told.
///
/// `version` is `sysinfo::version_string()`, which carries a "(build N)" suffix that is not part
/// of the tag. Pinned by test against the names `scripts/build-accelerated.ps1` and
/// `scripts/build-accelerated.sh` actually produce: if either side is renamed, the link dies
/// silently, and a dead download link in a menu is worse than no menu entry.
///
/// ⚠**Platform-matched as well as version-matched.** Handing a Linux user the Windows `.zip` is
/// the same class of failure as handing them the wrong version — the link resolves, the download
/// works, and the file is useless. The two packages are built by the `windows-accelerated` and
/// `linux-accelerated` jobs in `release.yml`, which the publish step both waits on, so a
/// published release always has the asset this returns.
pub(crate) fn accelerated_asset_url(version: &str) -> String {
    let tag = format!("v{}", version.split_whitespace().next().unwrap_or(version));
    // Only these two are built. Anything else (macOS, a BSD) has no accelerated package at all,
    // and the dialog says so rather than offering a link that 404s — see `accelerated_window`.
    let suffix = if cfg!(target_os = "windows") {
        "windows-x64-accelerated.zip"
    } else {
        "linux-x64-accelerated.tar.gz"
    };
    format!("https://github.com/WindySnowOwl/fractadyne/releases/download/{tag}/fractadyne-{tag}-{suffix}")
}

/// Is there an accelerated package for the platform this build is running on? Only Windows and
/// Linux x64 are built (`release.yml`), so on anything else the "Faster deep zoom" dialog must
/// not offer a download link.
pub(crate) fn accelerated_package_exists_for_platform() -> bool {
    cfg!(any(target_os = "windows", target_os = "linux"))
}

#[cfg(test)]
#[path = "../tests/unit/app_windows/accelerated_link.rs"]
mod accelerated_link;

impl FractadyneApp {
    /// The "Faster deep zoom" dialog: what the accelerated build is, and where to get it.
    ///
    /// Two states, because the honest thing to show depends on which binary is running, and that
    /// is taken from `fractadyne_core::available_backends()` -- a compile-time fact of THIS binary
    /// rather than a flag or a setting that could disagree with it.
    pub(crate) fn accelerated_window(&mut self, ctx: &egui::Context) {
        if !self.dialogs.accelerated_open {
            return;
        }
        // `have_build` is the compile-time fact that this binary CONTAINS the MPFR backend;
        // `mpfr_active` is whether it is actually being used, which is false when the accelerated
        // build fell back to astro-float because its DLLs were missing. The old dialog only knew
        // `have_build`, so after a fallback it wrongly claimed MPFR was in use.
        let have_build = fractadyne_core::available_backends().len() > 1;
        let mpfr_active = fractadyne_core::selected_backend().name() == "rug";
        let ver = crate::sysinfo::version_string();
        let asset = accelerated_asset_url(&ver);
        let releases = "https://github.com/WindySnowOwl/fractadyne/releases";

        let mut open = self.dialogs.accelerated_open;
        let mut close = false;
        // The startup MPFR-missing warning can be silenced with "don't show again"; captured here
        // so the fell-back branch can offer to un-silence it, and applied after the closure.
        let warning_suppressed = self.mpfr_warning_suppressed;
        let mut unsuppress_warning = false;
        egui::Window::new(tr!(app_accel_title))
            .id(egui::Id::new("fractadyne.accelerated_build"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                if have_build && mpfr_active {
                    ui.heading(tr!(app_accel_active_heading));
                    ui.label(tr!(app_accel_active_body));
                    ui.label(
                        egui::RichText::new(tr!(
                            app_accel_in_use,
                            status = fractadyne_core::backend_status_line()
                        ))
                        .monospace()
                        .small(),
                    );
                } else if have_build {
                    // Accelerated binary, but the MPFR libraries were not found at startup, so it
                    // fell back to the built-in arithmetic. Say so plainly and where to fix it.
                    ui.heading(tr!(app_accel_fallback_heading));
                    ui.label(tr!(app_accel_fallback_body));
                    if let Some(dir) = std::env::current_exe()
                        .ok()
                        .and_then(|p| p.parent().map(|d| d.display().to_string()))
                    {
                        ui.label(tr!(app_accel_fallback_dlls));
                        ui.label(egui::RichText::new(dir).monospace().small());
                    }
                    ui.label(
                        egui::RichText::new(tr!(
                            app_accel_in_use,
                            status = fractadyne_core::backend_status_line()
                        ))
                        .monospace()
                        .small(),
                    );
                    if warning_suppressed {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(tr!(app_accel_warning_hidden))
                                    .small()
                                    .weak(),
                            );
                            if ui.small_button(tr!(app_accel_show_again)).clicked() {
                                unsuppress_warning = true;
                            }
                        });
                    }
                } else {
                    ui.heading(tr!(app_accel_offer_heading));
                    ui.label(tr!(app_accel_offer_body));
                    ui.separator();
                    ui.label(tr!(app_accel_offer_identical));
                    ui.label(tr!(app_accel_offer_shared));
                    // The REASON it is separate differs by platform, and only one half travels:
                    // the toolchain obstacle is Windows-only (MSVC cannot build MPFR), while the
                    // license difference applies everywhere. Saying "the compiler the standard
                    // Windows build uses" to a Linux user is simply false there.
                    ui.label(
                        egui::RichText::new(if cfg!(target_os = "windows") {
                            tr!(app_accel_separate_windows)
                        } else {
                            tr!(app_accel_separate)
                        })
                        .small(),
                    );
                    ui.separator();
                    ui.horizontal(|ui| {
                        // No package is built for other platforms, so offering the button there
                        // would hand the user a link that 404s by construction.
                        if accelerated_package_exists_for_platform()
                            && ui
                                .button(tr!(app_accel_download))
                                .on_hover_text(&asset)
                                .clicked()
                        {
                            ctx.open_url(egui::OpenUrl::new_tab(&asset));
                        }
                        if ui
                            .button(tr!(app_accel_all_releases))
                            .on_hover_text(tr!(app_accel_all_releases_hover))
                            .clicked()
                        {
                            ctx.open_url(egui::OpenUrl::new_tab(releases));
                        }
                    });
                    ui.label(
                        egui::RichText::new(if cfg!(target_os = "windows") {
                            tr!(app_accel_install_windows)
                        } else if cfg!(target_os = "linux") {
                            tr!(app_accel_install_linux)
                        } else {
                            tr!(app_accel_install_other)
                        })
                        .small(),
                    );
                }
                ui.add_space(6.0);
                ui.separator();
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(app_close)).clicked() {
                        close = true;
                    }
                });
            });
        if unsuppress_warning {
            // Re-enable the startup MPFR-missing warning; the autosave persists it.
            self.mpfr_warning_suppressed = false;
        }
        self.dialogs.accelerated_open = open && !close;
    }

    /// The Help window: a left-hand table of contents + a scrollable content pane.
    pub(crate) fn help_window(&mut self, ctx: &egui::Context) {
        if !self.dialogs.help_open {
            return;
        }
        const SECTIONS: [&str; help::SECTION_NAMES.len()] = help::SECTION_NAMES;
        let mut open = self.dialogs.help_open;
        // Cap the size to the screen so the content ScrollArea scrolls (rather than the window
        // growing to fit) and the window can't be resized past the screen edge (which pushed
        // the title-bar close button off-screen).
        let max_h = (ctx.screen_rect().height() - 80.0).max(360.0);
        let max_w = (ctx.screen_rect().width() - 40.0).max(480.0);
        let mut close = false;
        egui::Window::new(tr!(app_help_title))
            .id(egui::Id::new("fractadyne.help"))
            .open(&mut open)
            .default_size([800.0, 560.0])
            .min_width(480.0) // keep room for the content beside the fixed-width contents list
            .min_height(300.0)
            .max_width(max_w)
            .max_height(max_h)
            .constrain(true) // keep the whole window on-screen
            .resizable(true)
            .show(ctx, |ui| {
                // Manual two-column split (fixed contents list + scrollable content pane).
                // Explicit widths make the content both wrap AND fill the window, so the
                // window's resize grip stays at the true bottom-right — nested SidePanel/
                // CentralPanel mis-reported the width and stranded the grip beside the list.
                let toc_w = 165.0_f32;
                let avail = ui.available_size();
                ui.horizontal_top(|ui| {
                    // Contents list (fixed width).
                    ui.allocate_ui_with_layout(
                        egui::vec2(toc_w, avail.y),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_min_width(toc_w);
                            ui.set_max_width(toc_w);
                            ui.add_space(4.0);
                            for i in 0..SECTIONS.len() {
                                ui.selectable_value(
                                    &mut self.dialogs.help_section,
                                    i,
                                    help::section_title(i),
                                );
                            }
                        },
                    );
                    ui.separator();
                    ui.add_space(8.0); // left inset so the separator doesn't touch the text
                    let content_w = ui.available_width().max(240.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(content_w, avail.y),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_min_width(content_w);
                            ui.set_max_width(content_w);
                            // Solid, only-when-needed scrollbar (not floating/hover-only).
                            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                                )
                                .show(ui, |ui| {
                                    ui.set_max_width(content_w - 18.0); // leave room for the bar
                                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                                    // Indexed, not matched: the old `_ => help_about(ui)` arm
                                    // meant a section added to the list without a body silently
                                    // rendered About under its own name. The name and the body
                                    // are now one table entry, checked by a test.
                                    let i = self.dialogs.help_section.min(SECTIONS.len() - 1);
                                    help::SECTION_BODIES[i](ui);
                                    if self.dialogs.help_scroll_to_end {
                                        ui.scroll_to_cursor(Some(egui::Align::Max));
                                    }
                                });
                        },
                    );
                });
                // ⚠OUTSIDE the two-column split, so it stays put while the content pane scrolls —
                // the same reason the gradient editor's OK/Cancel sit outside its ScrollArea.
                ui.separator();
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(app_close)).clicked() {
                        close = true;
                    }
                });
            });
        self.dialogs.help_open = open && !close;
        if !self.dialogs.help_open {
            self.dialogs.help_scroll_to_end = false;
        }
    }

    /// Set a transient status toast (auto-fades after a few seconds).
    pub(crate) fn set_toast(&mut self, msg: impl Into<String>, ctx: &egui::Context) {
        self.toast = Some((msg.into(), ctx.input(|i| i.time)));
    }

    /// Queue a toast from a context without an `egui::Context`, after any already queued: both are
    /// shown. (`pending_toast = Some(..)` replaced the first, and `get_or_insert` dropped the second —
    /// a formula-library notice was lost behind a GPU-recovery one that way.)
    pub(crate) fn queue_toast(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        self.pending_toast = Some(match self.pending_toast.take() {
            Some(q) => format!("{q}\n{msg}"),
            None => msg,
        });
    }

    /// Accelerated build only: if MPFR was missing at startup and we fell back to astro-float, keep
    /// checking (throttled, and only until it happens once) whether the DLLs have since appeared —
    /// the user dropping them in beside the exe. When they do, say so; the choice is fixed for the
    /// process, so it takes effect on the next launch (`mpfr_found_message`). `mpfr_recovery` is
    /// `None` whenever we started on MPFR or this is not the accelerated build, so this is a cheap
    /// early return in the common case.
    pub(crate) fn poll_mpfr_recovery(&mut self, ctx: &egui::Context) {
        let announce = match &mut self.mpfr_recovery {
            Some(rec) if !rec.announced && std::time::Instant::now() >= rec.next_probe => {
                if fractadyne_core::mpfr_runtime_available() {
                    rec.announced = true;
                    true
                } else {
                    rec.next_probe = std::time::Instant::now() + std::time::Duration::from_secs(3);
                    false
                }
            }
            _ => false,
        };
        if announce {
            crate::diag::log_line("start", "bignum: MPFR libraries appeared — will be used on next launch");
            // Persist that MPFR is now present, so the next launch (which will actually use it) does
            // not ALSO announce the change as new.
            self.mpfr_present_last = Some(true);
            self.set_toast(fractadyne_core::mpfr_found_message(), ctx);
        } else if matches!(&self.mpfr_recovery, Some(rec) if !rec.announced) {
            // Keep the loop alive at an idle window so the probe still fires without user input.
            crate::diag::repaint_after(ctx, std::time::Duration::from_secs(3));
        }
    }

    /// "Zoom to center": find the nearby minibrot's exact nucleus (Newton-Raphson in
    /// arbitrary precision) and snap the view center to it, keeping the current zoom.
    /// Reports the period. Holomorphic families only (Mandelbrot / Multibrot).
    /// Kick off an update check on a background thread (non-blocking). `manual` = user-initiated
    /// (toast every outcome); the launch check passes `false` (toast only when an update exists).
    /// No-op if a check is already running.
    pub(crate) fn start_update_check(&mut self, manual: bool) {
        if self.update_rx.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let track = self.update_track;
        let cur = update::running_version();
        std::thread::spawn(move || {
            let _ = tx.send(update::check(track, &cur));
        });
        self.update_rx = Some(rx);
        self.update_status = None;
        self.update_manual = manual;
    }

    /// Poll the in-flight update check; on completion keep the status (for the Help menu) and toast
    /// the outcome — a manual check reports all outcomes, the silent launch check only an update.
    pub(crate) fn poll_update_check(&mut self, ctx: &egui::Context) {
        let done = self.update_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(status) = done {
            self.update_rx = None;
            match &status {
                // Surface the download link directly via the update prompt (below), not a
                // dead-end toast that just points at the Help menu.
                update::UpdateStatus::Available { .. } => {
                    self.update_prompt_open = true;
                }
                update::UpdateStatus::UpToDate if self.update_manual => {
                    self.set_toast(tr!(app_toast_up_to_date), ctx);
                }
                update::UpdateStatus::Error(e) if self.update_manual => {
                    self.set_toast(tr!(app_toast_update_failed, error = e.to_string()), ctx);
                }
                _ => {}
            }
            self.update_status = Some(status);
        }
    }

    /// The "Update available" prompt: shows the new version + a direct **Download from GitHub**
    /// link (opens the release page). Dismissable ("Remind me later"); the Help menu keeps the
    /// same link afterwards. No auto-install.
    pub(crate) fn draw_update_dialog(&mut self, ctx: &egui::Context) {
        if !self.update_prompt_open {
            return;
        }
        // Only meaningful while an update is actually pending.
        let Some(update::UpdateStatus::Available { version, url, prerelease }) = &self.update_status
        else {
            self.update_prompt_open = false;
            return;
        };
        let (version, url, prerelease) = (version.clone(), url.clone(), *prerelease);
        let channel = update::channel_word(prerelease);
        let track = self.update_track.label();
        let current = update::running_version();
        let green = egui::Color32::from_rgb(0x5C, 0xC0, 0x6C);
        let mut open = true;
        let (mut download, mut later) = (false, false);
        egui::Window::new(tr!(app_update_title))
            .id(egui::Id::new("fractadyne.update_available"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(430.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("\u{2B06}").size(22.0).color(green));
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(tr!(
                                app_update_version,
                                version = version.as_str(),
                                channel = channel
                            ))
                            .strong(),
                        );
                        ui.label(
                            egui::RichText::new(tr!(
                                app_update_running,
                                current = current.as_str(),
                                track = track.as_str()
                            ))
                            .weak()
                            .small(),
                        );
                    });
                });
                ui.add_space(10.0);
                ui.label(tr!(app_update_download_intro));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(format!("\u{2B07}  {}", tr!(app_update_download)))
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(green),
                        )
                        .clicked()
                    {
                        download = true;
                    }
                });
                ui.add_space(6.0);
                ui.hyperlink_to(
                    egui::RichText::new(format!("{url} \u{2197}")).small(),
                    &url,
                );
                // ⚠The link belongs with the description it elaborates; the window's own actions
                // are the row below, where every other dialog puts them.
                ui.add_space(6.0);
                ui.separator();
                crate::theme::action_row(ui, |ui| {
                    if ui.button(tr!(app_update_later)).clicked() {
                        later = true;
                    }
                });
            });
        if download {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
        if download || later || !open {
            self.update_prompt_open = false;
        }
    }
}
