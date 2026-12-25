//! The `--uitest` screens of one family: the windows, menus, notices and dialogs, and the plain home (`uitest_open_screen`'s arms,
//! lifted out in hygiene stage 7f, HRN-02).

use super::*;

impl crate::FractadyneApp {
    pub(super) fn open_windows(&mut self, ctx: &egui::Context, s: Screen) {
        match s {
            Screen::Home => {
                // Reset to the full set — a fresh, recognizable home. Without this, a step after a
                // deep live dive would inherit that (often black) camera instead of the fractal.
                self.reset_view();
                self.render_cfg.auto_iter = true;
                self.dialogs.right_panel_open = false;
                self.dialogs.minimap = false;
            }
            Screen::RightPanel => self.dialogs.right_panel_open = true,
            Screen::Settings => {
                self.dialogs.settings_open = true;
                let other = "AMD Radeon RX 6800 XT".to_string();
                self.worker_cards = Some(vec![(1, self.gpu_name.clone()), (2, other.clone())]);
                self.worker_cards_rx = None;
                // The same-card choice (the one every one-card machine can take), as the setting shows it in use.
                self.render_cfg.worker_gpu = crate::gpu_worker::SAME_CARD.into();
                self.worker_state =
                    crate::gpu_worker::WorkerState::Running(tr!(app_worker_same_card, name = format!("{} · Vulkan", self.gpu_name)));
            }
            Screen::Minimap => self.dialogs.minimap = true,
            Screen::LivePanelStrip | Screen::LivePanel | Screen::LivePanelFull | Screen::LivePanelHelp | Screen::LivePanelLanguage => {
                self.uitest_set_live(ctx, 30.0);
                self.blinken.size = match s {
                    Screen::LivePanelStrip => crate::blinken::Size::Strip,
                    Screen::LivePanel | Screen::LivePanelHelp => crate::blinken::Size::Panel,
                    _ => crate::blinken::Size::Full,
                };
                if matches!(s, Screen::LivePanelHelp) {
                    // The longest card (1,478 characters in English, 1,838 in German): the one that
                    // could run off the screen in some language, which the text check would catch.
                    self.blinken.pinned_help = Some("tiles");
                }
            }
            Screen::Help => self.dialogs.help_open = true,
            // The command palette, driven by its keys (design/command-palette.md §6): Ctrl+P, a
            // frame for the field to take the focus, then what is typed, then Enter where the step
            // runs one. Empty batches keep the window counted as focused between them.
            Screen::PaletteOpen
            | Screen::PaletteFind
            | Screen::PaletteRun
            | Screen::PaletteUnavailable
            | Screen::PaletteLanguage
            | Screen::PaletteEnglish
            | Screen::PaletteReveal
            | Screen::PaletteRevealInstead
            | Screen::PaletteFlip
            | Screen::PaletteRevealAutozoom
            | Screen::PaletteRevealSettings
            | Screen::PaletteRevealExport
            | Screen::PaletteRevealOverlay
            | Screen::PaletteRevealSpeed => {
                let key = |k: egui::Key, modifiers: egui::Modifiers| egui::Event::Key {
                    key: k,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                };
                let typed = match s {
                    Screen::PaletteFind => "minibrot",
                    Screen::PaletteRun => "export im",
                    Screen::PaletteUnavailable => "auto-zoom",
                    Screen::PaletteLanguage => "galerie",
                    Screen::PaletteEnglish => "gallery",
                    Screen::PaletteReveal => "relief lighting",
                    Screen::PaletteRevealInstead => "trap shape",
                    Screen::PaletteFlip => "sound when",
                    Screen::PaletteRevealAutozoom => "dive limit",
                    Screen::PaletteRevealSettings => "series approx",
                    Screen::PaletteRevealExport => "glitch",
                    Screen::PaletteRevealOverlay => "opacity",
                    // Its switch's name and its own: three other rows say "Speed" too.
                    Screen::PaletteRevealSpeed => "glow speed",
                    _ => "",
                };
                if matches!(
                    s,
                    Screen::PaletteReveal
                        | Screen::PaletteRevealInstead
                        | Screen::PaletteRevealAutozoom
                        | Screen::PaletteRevealOverlay
                        | Screen::PaletteRevealSpeed
                ) {
                    // The sections as they are, put back once the step is done (`uitest_close_all`).
                    self.harness.uitest_sections = Some(self.panel_sections.open.clone());
                    self.dialogs.right_panel_open = true;
                }
                if let Screen::PaletteRevealAutozoom | Screen::PaletteRevealOverlay | Screen::PaletteRevealSpeed = s {
                    // The section the row now lives in closed, applied at the panel's next
                    // drawing, so the reveal has to open it.
                    use crate::ui::command_palette::Section;
                    let sec = match s {
                        Screen::PaletteRevealAutozoom => Section::Navigate,
                        Screen::PaletteRevealOverlay => Section::Overlays,
                        _ => Section::Effects,
                    };
                    self.panel_sections.open.insert(sec.key().to_string(), false);
                    self.panel_sections.applied = false;
                }
                if matches!(s, Screen::PaletteFlip) {
                    self.harness.uitest_finish_sound = Some(self.render_cfg.finish_sound);
                }
                if matches!(s, Screen::PaletteOpen) {
                    // Two recent entries, so the screen shows the list an empty field opens on.
                    self.cmd_palette.recent =
                        vec!["file.export".into(), "tools.find-minibrot".into()];
                }
                if matches!(s, Screen::PaletteUnavailable) {
                    // Auto-zoom steers one view: in the dual view it cannot run, and says why.
                    self.set_show_mode(crate::ShowMode::Both);
                }
                let q = &mut self.harness.uitest_keys;
                q.push_back(vec![key(egui::Key::P, egui::Modifiers::COMMAND)]);
                q.push_back(Vec::new());
                q.push_back(Vec::new());
                if !typed.is_empty() {
                    q.push_back(vec![egui::Event::Text(typed.into())]);
                    q.push_back(Vec::new());
                }
                if matches!(
                    s,
                    Screen::PaletteRun
                        | Screen::PaletteUnavailable
                        | Screen::PaletteReveal
                        | Screen::PaletteRevealInstead
                        | Screen::PaletteRevealAutozoom
                        | Screen::PaletteRevealSettings
                        | Screen::PaletteRevealExport
                        | Screen::PaletteRevealOverlay
                        | Screen::PaletteRevealSpeed
                ) {
                    q.push_back(vec![key(egui::Key::Enter, egui::Modifiers::NONE)]);
                    q.push_back(Vec::new());
                }
                if matches!(s, Screen::PaletteFlip) {
                    q.push_back(vec![key(egui::Key::Enter, egui::Modifiers::COMMAND)]);
                    q.push_back(Vec::new());
                }
                q.push_back(Vec::new());
            }
            // Three animations at once, each at its own speed (stage B5): the relief light turning at
            // 0.04 turns a second, the glow's bands flowing at 0.02 cycles, the palette at 0.01, each
            // from 0 so what each has run reads back whole. Effects open on their Speed rows.
            Screen::AnimationSpeeds => {
                self.harness.uitest_animations.get_or_insert(crate::harness::modes::HeldAnimations {
                    palette: (self.anim.palette_anim, self.anim.palette_anim_speed, self.coloring.offset),
                    light: (
                        self.effects.light,
                        self.effects.light_anim,
                        self.effects.light_angle,
                        self.anim.light_spin_speed,
                    ),
                    glow: (self.effects.de, self.effects.de_anim, self.effects.de_phase, self.anim.glow_flow_speed),
                    orbit: None,
                    trap: None,
                });
                self.dialogs.right_panel_open = true;
                self.dialogs.uitest_effects_open = Some(true);
                self.dialogs.uitest_effects_scroll = true;
                (self.anim.palette_anim, self.anim.palette_anim_speed, self.coloring.offset) =
                    (crate::PaletteAnim::Forward, 0.01, 0.0);
                (self.effects.light, self.effects.light_anim, self.effects.light_angle, self.anim.light_spin_speed) =
                    (true, true, 0.0, 0.04);
                (self.effects.de, self.effects.de_anim, self.effects.de_phase, self.anim.glow_flow_speed) =
                    (true, true, 0.0, 0.02);
            }
            // Pause all (stage B10, design/command-palette.md §4.10): animations running a moment, P,
            // held for the rest of the step (`animating-pause`), or for 30 frames and then P again
            // (the others). One key batch a frame, as the palette steps feed theirs.
            Screen::AnimatingPause | Screen::AnimatingResume | Screen::AnimatingMasses | Screen::AnimatingLife => {
                self.harness.uitest_held_clocks = None;
                self.anim.held = crate::animating::Held::default();
                match s {
                    Screen::AnimatingMasses => {
                        // The figure eight playing on the home view, as `mass-motion-play` has it.
                        use fractadyne_core::masses::motion::{Motion, Preset};
                        self.set_show_mode(crate::ShowMode::Set);
                        self.set_fractal(crate::FractalKind::Mandelbrot);
                        let eight = Preset::Eight.setup();
                        let motion = Motion { t: MASS_MOTION_T, ..*eight.motion() };
                        self.masses = Some(eight.with_motion(motion));
                        self.mass_play.speed = crate::mass_motion::SPEED_DEFAULT;
                        self.play_masses(true);
                        self.invalidate_refs();
                    }
                    Screen::AnimatingLife => {
                        self.life_open_library("Gosper glider gun");
                        self.life.playing = true;
                    }
                    _ => {
                        // Five at once, from 0: the palette, the light, the glow, the orbit's dot, and
                        // the sine wave trap's phase under the Orbit trap method.
                        self.harness.uitest_animations.get_or_insert(crate::harness::modes::HeldAnimations {
                            palette: (self.anim.palette_anim, self.anim.palette_anim_speed, self.coloring.offset),
                            light: (
                                self.effects.light,
                                self.effects.light_anim,
                                self.effects.light_angle,
                                self.anim.light_spin_speed,
                            ),
                            glow: (self.effects.de, self.effects.de_anim, self.effects.de_phase, self.anim.glow_flow_speed),
                            orbit: Some((self.anim.show_orbits, self.anim.orbit_anim)),
                            trap: Some((
                                self.coloring.color_method,
                                self.coloring.trap_type,
                                self.coloring.trap_place,
                                self.coloring.trap_phase_anim,
                                self.anim.trap_phase_speed,
                            )),
                        });
                        (self.anim.palette_anim, self.anim.palette_anim_speed, self.coloring.offset) =
                            (crate::PaletteAnim::Forward, 0.15, 0.0);
                        (self.effects.light, self.effects.light_anim, self.effects.light_angle, self.anim.light_spin_speed) =
                            (true, true, 0.0, 0.15);
                        (self.effects.de, self.effects.de_anim, self.effects.de_phase, self.anim.glow_flow_speed) =
                            (true, true, 0.0, 0.15);
                        (self.anim.show_orbits, self.anim.orbit_anim, self.anim.orbit_phase) = (true, true, 0.0);
                        self.coloring.color_method = crate::ColorMethod::OrbitTrap;
                        self.coloring.trap_type = crate::TrapType::Sine;
                        self.coloring.trap_place = crate::TrapPlace::DEFAULT;
                        (self.coloring.trap_phase_anim, self.anim.trap_phase_speed) = (true, 0.15);
                    }
                }
                self.dialogs.right_panel_open = true;
                // The status bar's list open on the paused step, so its screenshot shows it.
                if matches!(s, Screen::AnimatingPause) {
                    ctx.memory_mut(|m| m.open_popup(egui::Id::new("fractadyne.animating")));
                }
                let p = || {
                    vec![egui::Event::Key {
                        key: egui::Key::P,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }]
                };
                let q = &mut self.harness.uitest_keys;
                q.extend(std::iter::repeat_with(Vec::new).take(15));
                q.push_back(p());
                if !matches!(s, Screen::AnimatingPause) {
                    q.extend(std::iter::repeat_with(Vec::new).take(30));
                    q.push_back(p());
                }
                q.push_back(Vec::new());
            }
            // Turn off extras (stage B11, design/command-palette.md §4.11).
            Screen::ExtrasPlain
            | Screen::ExtrasOn
            | Screen::ExtrasOff
            | Screen::ExtrasBackOn
            | Screen::ExtrasAnimations
            | Screen::ExtrasLife
            | Screen::ExtrasDropped
            | Screen::ExtrasPalette => self.uitest_extras_setup(s),
            // A menu of the bar, opened by a click on its title once the bar has been drawn (stage
            // A3): the title's place is the last frame's, and an event aimed at one not drawn yet is
            // dropped.
            Screen::Menu(_) | Screen::MenuSwitch | Screen::MenuCommand => {
                use crate::life_view::PanelSpot::{MenuItem, MenuTitle};
                use crate::ui::command_palette::Cmd;
                use crate::UiPointer::{Gone, SpotMove, SpotPress, SpotRelease};
                self.uitest_open_screen(ctx, Screen::Home);
                let (title, item) = match s {
                    Screen::Menu(i) => (i, None),
                    Screen::MenuSwitch => (2, Some(Cmd::Minimap)),
                    _ => (6, Some(Cmd::Diagnostics)),
                };
                self.dialogs.minimap = false;
                self.harness.uitest_menu_target = item;
                self.perf.layout.menu_item = None;
                let mut q: std::collections::VecDeque<_> = std::iter::repeat_n(Gone, 10).collect();
                q.extend([SpotMove(MenuTitle(title)), SpotPress(MenuTitle(title)), SpotRelease(MenuTitle(title))]);
                if item.is_some() {
                    // Once the menu has drawn the item where the click goes.
                    q.extend(std::iter::repeat_n(Gone, 10));
                    q.extend([SpotMove(MenuItem), SpotPress(MenuItem), SpotRelease(MenuItem)]);
                }
                self.harness.uitest_pointer = q;
            }
            // A section the session kept closed: as at start-up, the panel's first drawing applies
            // it (design/command-palette.md §4.7). Navigate is open before the step.
            Screen::PanelSectionsKept => {
                self.harness.uitest_sections = Some(self.panel_sections.open.clone());
                self.dialogs.right_panel_open = true;
                self.panel_sections.open.insert(
                    crate::ui::command_palette::Section::Navigate
                        .key()
                        .to_string(),
                    false,
                );
                self.panel_sections.applied = false;
            }
            Screen::HelpExpressions => {
                self.dialogs.help_section =
                    crate::help::section_index(crate::help::EXPRESSIONS_SECTION);
                self.dialogs.help_open = true;
            }
            Screen::HelpColoring | Screen::HelpColoringEnd => {
                self.dialogs.help_section =
                    crate::help::section_index(crate::help::OPTIONS_SECTION);
                self.dialogs.help_scroll_to_end = matches!(s, Screen::HelpColoringEnd);
                self.dialogs.help_open = true;
            }
            Screen::HelpMasses => {
                self.dialogs.help_section =
                    crate::help::section_index(crate::help::FRACTALS_SECTION);
                self.dialogs.help_scroll_to_end = true;
                self.dialogs.help_open = true;
            }
            Screen::HelpAcknowledgments => {
                self.dialogs.help_section =
                    crate::help::section_index(crate::help::ACKNOWLEDGMENTS_SECTION);
                self.dialogs.help_scroll_to_end = true;
                self.dialogs.help_open = true;
            }
            Screen::Welcome => self.dialogs.welcome_open = true,
            Screen::SecondDevicePrompt => {
                self.dialogs.second_device_prompt = Some(tr!(app_worker_same_card, name = format!("{} · Vulkan", self.gpu_name)));
            }
            Screen::IterationQuarantine => {
                // The 2026-09-10 shape: auto-iterations from a base of 10,000,000 at a deep minibrot.
                // Through the one path a launch takes, then the walk's own setting put back.
                let saved = (self.render_cfg.max_iter, self.render_cfg.auto_iter);
                let _ = self.apply_session_outcome(crate::session_outcome::SessionOutcome {
                    end: crate::session_outcome::SessionEnd::DeviceLost,
                    at_log2mag: 269.0,
                    ask: crate::session_outcome::Ask { max_iter: 10_000_000, auto_iter: true },
                    admitted_budget: Some(400_000_000),
                    mode_rate: None,
                });
                (self.render_cfg.max_iter, self.render_cfg.auto_iter) = saved;
            }
            Screen::Bookmarks => self.dialogs.bookmarks_open = true,
            Screen::BenchConfig => self.dialogs.bench_dialog_open = true,
            Screen::BenchResults => {
                // Synthetic fixture so the populated results layout (Copy/Save/Run-again) renders.
                self.bench.report = Some(
                    "Fractadyne benchmark (synthetic UI-test fixture)\n\
                     iterate  12.3 ms   color  1.1 ms   1920x1080 ss1\n\
                     (values are placeholder — this screen validates layout, not perf)"
                        .to_string(),
                );
                self.dialogs.bench_open = true;
            }
            Screen::Gallery => {
                // ⚠**Opening the window is not opening the gallery.** `scan_gallery` runs from the
                // menu item, the toolbar button and Refresh — every real way in — but not from
                // setting `open`, so this step screenshotted an empty pane reading "No Fractadyne
                // images in this folder" even on a machine with a folder full of them. It could
                // not have caught a regression in the entry list, the thumbnails, the sort or the
                // metadata filter: the only state it ever rendered was the empty one.
                self.gallery.open = true;
                self.scan_gallery();
            }
            Screen::Goto => {
                self.goto.open = true;
                // Show the POLAR entry mode — the newer, busier half of the dialog (mode toggle +
                // offset/radius/angle fields + unit selector); the plain x/y mode is trivial.
                self.goto.polar = true;
                self.goto.polar_x0 = "-0.5".into();
                self.goto.polar_r = "0.25".into();
                self.goto.polar_theta = "45".into();
            }
            Screen::GotoError => {
                self.goto.open = true;
                self.goto.polar = false;
                self.goto.x = "\u{2212}0.5 + 0,25\u{d7}cos(pi/4)".into(); // − and , and ×
                self.goto.y = "0.25i".into();
                self.goto.zoom = "abc".into();
                self.apply_goto(); // fails, and leaves its verdict in the dialog
            }
            Screen::SnapshotChoice => self.dialogs.snapshot_choice_open = true,
            Screen::BackendNotice => {
                let dir = std::path::Path::new("C:\\Users\\you\\Downloads\\fractadyne-accelerated");
                self.dialogs.backend_notice = Some(fractadyne_core::mpfr_missing_message(Some(dir)));
                self.dialogs.backend_notice_suppress = false;
            }
            Screen::SnapshotScreen => {
                let dir = std::env::temp_dir().join("fractadyne-uitest-snapshots");
                let _ = std::fs::create_dir_all(&dir);
                self.export.last_dir = Some(dir);
                self.quick_screenshot();
            }
            Screen::MisiurewiczExplorer => self.open_misiurewicz_explorer(),
            Screen::MisiurewiczJump => {
                self.open_misiurewicz_explorer();
                self.misi.uitest_jump = true;
            }
            // ⚠⚠**Through `open_share`, not by flipping the flag.** Setting `share.open`
            // directly opened the window with an EMPTY text box, so every walk since this step
            // existed has photographed the chrome around a control carrying no data — the one
            // failure a screenshot gate is least able to notice, because the window IS there.
            Screen::Share => self.open_share(),
            Screen::Report => self.report.open = true,
            // Opened only — the walk must NOT start a test. A self-test child inside the UI walk
            // would contend for the same GPU the walk is rendering with, and turn a UI check into
            // a flaky performance test.
            Screen::Diagnostics => self.diagnostics.open = true,
            Screen::ResetConfirm => self.dialogs.reset_confirm_open = true,
            Screen::TxtChoice => self.dialogs.pending_txt = Some(txt_seed(true)),
            Screen::TxtUnreadable => self.dialogs.pending_txt = Some(txt_seed(false)),
            Screen::Languages => self.language.window_open = true,
            Screen::OrbitCache => {
                // The walk runs as a task invocation, so the cache is OFF and empty. Point it at
                // a scratch directory holding one real (shallow) orbit for the duration, so the
                // window photographs the populated layout. `uitest_close_all` restores nothing
                // here on purpose: the walk's config dir is a throwaway, and the store is put
                // back when the process ends.
                let scratch = std::env::temp_dir().join("fractadyne-uitest-orbits");
                let _ = std::fs::remove_dir_all(&scratch);
                crate::refcache_persist::set_dir_override(Some(scratch));
                crate::refcache_persist::set_enabled(true);
                let mut vp = fractadyne_core::Viewport::new(256.0, 256.0);
                vp.set_center_log2mag(
                    fractadyne_core::parse_bf(crate::harness::corpus_view::SEAHORSE_RE_37).unwrap(),
                    fractadyne_core::parse_bf(crate::harness::corpus_view::SEAHORSE_IM).unwrap(),
                    100.0,
                );
                if let Some(inp) = self.export_reference_inputs_for(
                    &vp,
                    false,
                    crate::render::IterBudget { max_iter: 20_000, auto_iter: false },
                ) {
                    crate::render::selfcheck::seed_orbit_cache_for_uitest(inp);
                }
                self.dialogs.orbit_cache_open = true;
            }
            Screen::Notice => {
                self.dialogs.notice = Some((
                    "UI-test notice".to_string(),
                    "This is the generic titled-message dialog, shown by the UI walk.".to_string(),
                ));
            }
            Screen::SpeedNotice => {
                self.dialogs.speed_notice = Some(crate::render::speed_probe::SpeedNotice::Checking);
            }
            Screen::ExportNotice => {
                self.dialogs.export_notice = true;
            }
            _ => unreachable!("{s:?} is not one of the windows screens"),
        }
    }
}
