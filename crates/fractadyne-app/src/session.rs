//! Session persistence: the saved zoom, the load notice, applying a restored session, the view guard and autosave.

use super::*;

/// A session's saved zoom, validated. `None` means "unusable — open at the default view instead".
///
/// The session restore was an ENTRY POINT WITHOUT A GUARD, the same shape as the tour `zoom` string
/// that once sized a usize::MAX-bit allocation while the `.fdn` reader validated properly. Here
/// `FloatExp::new(mantissa, exp)` was fed straight from the file, so a corrupted session handed the
/// app a NaN zoom (field case 2026-08-18, build 1678: black screen, "iter capped", laggy desktop).
/// `RenderMode::select` then compounded it by mapping NaN to the most expensive mode; that is fixed
/// separately, and this stops the bad value entering at all.
///
/// Rejecting only the zoom, not the center: a garbage magnification with a good center still opens
/// somewhere recognizable, and throwing away a 40-digit center the user may not be able to retype is
/// the more destructive failure.
pub(crate) fn restored_units_per_pixel(mantissa: f64, exp: i32) -> Option<fractadyne_core::FloatExp> {
    if !mantissa.is_finite() || mantissa <= 0.0 {
        return None;
    }
    // ⛔The deepest view a FILE may open (`MAX_LOAD_OCTAVES`, 3.4e7 octaves), not some smaller
    // figure: this was 1,000,000, so a location opened at 2^-2,000,000 came back from a restart as
    // the home view (review 2026-11-16, finding 14). Orders past it are corruption, not ambition.
    if f64::from(exp.unsigned_abs()) > crate::export::MAX_LOAD_OCTAVES + 64.0 {
        return None;
    }
    let upp = fractadyne_core::FloatExp::new(mantissa, exp);
    // The decisive test, and the one the field case would have failed: the magnification this
    // implies has to be a real number.
    let mut probe = Viewport::new(1280.0, 720.0);
    probe.units_per_pixel = upp;
    if !probe.log2_magnification().is_finite() {
        return None;
    }
    Some(upp)
}

#[cfg(test)]
#[path = "../tests/unit/session/session_zoom.rs"]
mod session_zoom;

/// What the user is told on the first frame about a saved session this build did not take in whole
/// (`fractadyne_state::load_for_app`), with where the file as it was is kept. `None` for a session
/// that read cleanly, or none at all.
pub(crate) fn session_load_notice(load: &fractadyne_state::StateLoad, kept: Option<&std::path::Path>) -> Option<String> {
    use fractadyne_state::StateLoad;
    let what = match load {
        StateLoad::Ok | StateLoad::Fresh => return None,
        StateLoad::Newer(v) => tr!(
            app_state_newer,
            saved = v.to_string(),
            handled = fractadyne_state::STATE_FORMAT_VERSION.to_string()
        ),
        StateLoad::Unreadable => tr!(app_state_unreadable),
        StateLoad::Partial(keys) if keys.is_empty() => tr!(app_state_repaired),
        StateLoad::Partial(keys) => tr!(app_state_partial, settings = keys.join(", ")),
    };
    Some(match kept {
        Some(p) => format!("{what} {}", tr!(app_state_kept, path = p.display().to_string())),
        None => what,
    })
}

impl FractadyneApp {
    /// W7 (§5.7): take the previous session's outcome. A setting `session_outcome::quarantine` sets
    /// aside is replaced by the default ask HERE, and only here, together with the notice that says
    /// so — the one path, so a quarantine cannot happen without its notice (`--selftest
    /// settings-quarantine` drives this same method). Returns the quarantine, if any.
    pub(crate) fn apply_session_outcome(
        &mut self,
        outcome: session_outcome::SessionOutcome,
    ) -> Option<session_outcome::Quarantine> {
        let q = session_outcome::quarantine(&outcome, session_outcome::Ask::default_ask())?;
        self.render_cfg.max_iter = q.restored.max_iter;
        self.render_cfg.auto_iter = q.restored.auto_iter;
        self.dialogs.iteration_quarantine = Some(q);
        diag::log_line("start", &q.log_line());
        Some(q)
    }

    /// Snapshot current state and save it ~1 s after the last change (or on close).
    /// ⭐⭐**A VIEW THAT CANNOT BE RENDERED IS CAUGHT THE FRAME IT APPEARS, NAMED, AND PUT BACK.**
    /// Three field sessions (2026-08-18, and 2026-10-04 and 2026-10-06 on beta.17, both near
    /// 2^16,600 where the autopilot's dive target was set) reached a NaN scale with no line naming
    /// what set it. The only witness was `autosave`'s refusal below, written when SAVING — 900 to
    /// 1,100 times — while the view stayed unusable (`arithmetic mode 2 → 1 … (mag 2^NaN)`) until
    /// the user went somewhere else. `update` calls this after each stage that can move a view,
    /// `stage` naming it: the first call to find a pane's view unusable says which stage and what
    /// the frame knew, stops the motion that may carry the poison, and restores the last view that
    /// passed. With `save`, a view that passes becomes that view.
    pub(crate) fn view_guard(&mut self, ctx: &egui::Context, stage: &str, save: bool) {
        for pane in 0..2 {
            let vp = if pane == 0 { &self.viewport } else { &self.julia_viewport };
            if vp.is_usable() {
                let same = self.last_good_view[pane].as_ref().is_some_and(|g| {
                    g.units_per_pixel == vp.units_per_pixel
                        && g.width_px == vp.width_px
                        && g.height_px == vp.height_px
                        && g.precision == vp.precision
                        && g.center_x == vp.center_x
                        && g.center_y == vp.center_y
                });
                if save && !same {
                    self.last_good_view[pane] = Some(vp.clone());
                }
                continue;
            }
            self.view_guard_trips = self.view_guard_trips.saturating_add(1);
            let (dt, screen, focused, minimized) =
                ctx.input(|i| (i.stable_dt, i.screen_rect(), i.focused, i.viewport().minimized));
            let a = &self.autopilot;
            let restored = self.last_good_view[pane].clone();
            if let Some(held) = self.view_guard_line.admit(diag::elapsed_ms(), 5000) {
                diag::log_line(
                    "view",
                    &format!(
                        concat!(
                            "⚠UNUSABLE VIEW after {stage}: pane {pane} scale m={} e={}, center finite {}/{}, {:.0}x{:.0} px",
                            " — frame {}, dt {dt:.3} s, window {:.0}x{:.0} pt focused={focused} minimized={minimized:?};",
                            " zoom_vel {:.4}, autopilot active={} stepping={} speed={:.4} goal={:?} aim={:?} lead={:?},",
                            " playback={}, tour={}; {}{}",
                        ),
                        vp.units_per_pixel.m,
                        vp.units_per_pixel.e,
                        !vp.center_x.is_nan() && !vp.center_x.is_inf(),
                        !vp.center_y.is_nan() && !vp.center_y.is_inf(),
                        vp.width_px,
                        vp.height_px,
                        self.perf.frame_idx,
                        screen.width(),
                        screen.height(),
                        self.pointer.zoom_vel,
                        a.active,
                        a.stepping,
                        a.speed,
                        a.goal,
                        a.aim,
                        a.lead,
                        self.playback.is_some(),
                        self.tour_playing(),
                        match &restored {
                            Some(g) => format!("restored the last usable view (2^{:.2})", g.log2_magnification()),
                            None => "no usable view yet: reset to the default view".to_string(),
                        },
                        held_note(held),
                        stage = stage,
                        pane = pane,
                        dt = dt,
                        focused = focused,
                        minimized = minimized,
                    ),
                );
            }
            let vp = if pane == 0 { &mut self.viewport } else { &mut self.julia_viewport };
            match restored {
                Some(g) => *vp = g,
                None => vp.reset(),
            }
            // Motion that produced the poison would produce it again next frame.
            self.pointer.zoom_vel = 0.0;
            if self.autopilot.active {
                self.autopilot.active = false;
                self.autopilot.stepping = false;
                self.set_toast(tr!(app_toast_autopilot_view_restored), ctx);
            }
            self.schedule_repaint(ctx);
        }
    }
}

impl FractadyneApp {
    pub(crate) fn autosave(&mut self, ctx: &egui::Context) {
        // After a state reset the user chose not to persist this session — don't recreate the
        // file we just deleted (on the idle timer or on close).
        if self.suppress_autosave {
            return;
        }
        let cur = fractadyne_state::SessionState {
            state_version: fractadyne_state::STATE_FORMAT_VERSION,
            center_x: fractadyne_core::to_f64(&self.viewport.center_x),
            center_y: fractadyne_core::to_f64(&self.viewport.center_y),
            center_x_str: fractadyne_core::to_decimal_string(&self.viewport.center_x),
            center_y_str: fractadyne_core::to_decimal_string(&self.viewport.center_y),
            // The center's expression, as a view carries it, so a restart keeps a deeper zoom exact.
            center_expr: self.center_expr_metadata_for(&self.viewport),
            // ⚠NEVER PERSIST A NON-FINITE ZOOM, and shout when we nearly did. This is the other half
            // of `restored_units_per_pixel`: that guard stops a poisoned session from being LOADED,
            // this one stops it being WRITTEN, so a single bad frame cannot outlive the process.
            //
            // It is also the diagnostic. The 2026-08-18 field case (a NaN zoom that opened to a
            // black screen and selected the most expensive arithmetic mode) is unreproduced, and its
            // poisoned session was overwritten before it could be read — so the origin is still
            // unknown. `FloatExp::norm` passes a non-finite mantissa straight through, so once a NaN
            // exists anywhere it flows silently through every FloatExp operation and the first place
            // anyone notices is a black screen next launch. This logs at the moment of creation
            // instead, which is what will actually identify the source.
            units_per_pixel: if self.viewport.units_per_pixel.m.is_finite()
                && self.viewport.units_per_pixel.m != 0.0
            {
                self.viewport.units_per_pixel.m
            } else {
                diag::log_line(
                    "start",
                    &format!(
                        "REFUSING to persist a non-finite zoom (mantissa={}, exp={}) — saving the default view instead. This is a live bug: the viewport held an unusable magnification.",
                        self.viewport.units_per_pixel.m, self.viewport.units_per_pixel.e
                    ),
                );
                Viewport::new(1280.0, 720.0).units_per_pixel.m
            },
            units_per_pixel_e: if self.viewport.units_per_pixel.m.is_finite()
                && self.viewport.units_per_pixel.m != 0.0
            {
                self.viewport.units_per_pixel.e
            } else {
                Viewport::new(1280.0, 720.0).units_per_pixel.e
            },
            rotation: fractadyne_core::wrap_rotation(self.viewport.rotation),
            max_iter: self.render_cfg.max_iter,
            auto_iter: self.render_cfg.auto_iter,
            coloring: self.coloring_spec(),
            coloring_hook_path: self.coloring.hook.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
            zoom_rate: self.render_cfg.zoom_rate,
            snap_zoom: self.render_cfg.snap_zoom,
            click_zoom: self.click_zoom,
            click_zoom_snap: self.click_zoom_snap,
            click_zoom_factor: self.render_cfg.click_zoom_factor,
            autopilot_dive_log2: self.autopilot.dive_log2,
            autopilot_priority: self.autopilot.priority.as_str().to_string(),
            autopilot_target: self.autopilot.target.as_str().to_string(),
            work_budget_scale: self.render_cfg.work_budget_scale,
            min_motion_res: self.render_cfg.min_motion_res,
            prefer_detail: self.render_cfg.prefer_detail,
            live_worker_gpu: self.render_cfg.worker_gpu.clone(),
            show_timestamp: self.render_cfg.show_timestamp,
            show_zoom_target: self.render_cfg.show_zoom_target,
            live_panel: self.blinken.size.name().to_owned(),
            live_panel_corner: self.blinken.corner.name().to_owned(),
            live_panel_opacity: self.blinken.opacity,
            finish_sound: self.render_cfg.finish_sound,
            aa: self.render_cfg.aa,
            fps_cap: self.fps_cap.unwrap_or(0.0), // None (uncapped) → 0, so it round-trips
            orbit_cache_mb: self.orbit_cache_mb,
            export_width: self.export.width,
            export_ss: self.export.ss,
            export_format: self.export.format.ext().to_string(),
            export_jpeg_quality: self.export.jpeg_quality,
            export_avif_quality: self.export.avif_quality,
            export_gif_colors: self.export.gif_colors,
            export_gif_dither: self.export.gif_dither,
            export_dir: self
                .export.last_dir
                .as_ref()
                .map(|p| p.display().to_string()),
            last_dir: self.last_dir.as_ref().map(|p| p.display().to_string()),
            last_script: self.last_script.as_ref().map(|p| p.display().to_string()),
            welcome_seen: !self.dialogs.welcome_open,
            export_dual_mode: match self.export.dual_mode {
                DualExport::SideBySide => "side".to_string(),
                DualExport::Separate => "separate".to_string(),
                DualExport::ActiveOnly => "active".to_string(),
            },
            export_aspect: self.export.aspect.clone(),
            export_open_after: self.export.open_after,
            export_all_gpus: self.export.all_gpus,
            share_include_thumb: self.share.include_thumb,
            show_location: self.show_location,
            palette_anim: self.anim.palette_anim.key().to_string(),
            palette_anim_speed: self.anim.palette_anim_speed,
            light_anim: self.effects.light_anim,
            trap_phase_anim: self.coloring.trap_phase_anim,
            de_anim: self.effects.de_anim,
            light_spin_speed: Some(self.anim.light_spin_speed),
            glow_flow_speed: Some(self.anim.glow_flow_speed),
            trap_phase_speed: Some(self.anim.trap_phase_speed),
            minimap: self.dialogs.minimap,
            right_panel_open: self.dialogs.right_panel_open,
            perf_panel: self.perf.enabled,
            palette_recent: self.cmd_palette.recent.clone(),
            panel_sections: self.panel_sections.open.clone(),
            fractal: self.fractal.name().to_string(),
            custom_formula: self.custom.as_ref().map(|c| c.source.clone()).unwrap_or_default(),
            custom_params: self
                .custom
                .as_ref()
                .map(|c| c.params[..c.params_used()].iter().map(|p| [p.0, p.1]).collect())
                .unwrap_or_default(),
            custom_slice: self.custom.as_ref().map(|c| c.slice_line()).unwrap_or_default(),
            formula_textbook: self.formula_dialog.textbook,
            life: self.life_lines(),
            lsystem: self.lsystem_lines(),
            // Whichever family is shown, as the panel keeps them (design/masses.md §15).
            masses: self
                .masses
                .as_ref()
                .map(masses_text::lines)
                .unwrap_or_default(),
            julia_mode: self.julia_mode,
            // Never a non-finite constant: it would come back on every launch (review finding 6).
            julia_c_re: if self.julia_c.0.is_finite() && self.julia_c.1.is_finite() { self.julia_c.0 } else { -0.8 },
            julia_c_im: if self.julia_c.0.is_finite() && self.julia_c.1.is_finite() { self.julia_c.1 } else { 0.156 },
            dual: self.dual,
            dual_split: self.dual_split,
            // The dual view's Julia pane camera (review finding 8): its own center and scale.
            julia_view_center_re: fractadyne_core::to_decimal_string(&self.julia_viewport.center_x),
            julia_view_center_im: fractadyne_core::to_decimal_string(&self.julia_viewport.center_y),
            julia_view_upp_log2: Some(self.julia_viewport.units_per_pixel.log2()).filter(|l| l.is_finite()),
            julia_view_rotation: fractadyne_core::wrap_rotation(self.julia_viewport.rotation),
            series_approx: self.render_cfg.series_approx,
            glitch_correct: self.render_cfg.glitch_correct,
            use_bla: self.render_cfg.use_bla,
            watermark: self.watermark,
            ui_scale: self.ui_scale,
            theme: self.theme.key().to_string(),
            update_track: self.update_track.as_str().to_string(),
            snapshot_mode: self.snapshot_mode.as_str().to_string(),
            mpfr_warning_suppressed: self.mpfr_warning_suppressed,
            mpfr_present_last: self.mpfr_present_last,
            update_check_on_launch: self.update_check_on_launch,
            language: self.language.saved.clone(),
            language_system_seen: self.language.system_seen.clone(),
            decimal_mark: self.language.decimal_mark.key().to_string(),
            // The same one switch under the Welcome window's old key, so an older build reads it too.
            show_watermark: self.watermark,
            crash_prompt_disabled: self.crash_prompt_disabled,
            show_orbits: self.anim.show_orbits,
            orbit_normalize: self.anim.orbit_normalize,
            orbit_anim: self.anim.orbit_anim,
            orbit_anim_speed: self.anim.orbit_anim_speed,
        };
        let now = ctx.input(|i| i.time);
        if cur != self.last_state {
            self.last_state = cur;
            // Mark dirty on the FIRST change only — don't keep pushing the timer
            // forward on every frame, or a continuously-changing field (e.g. the
            // animated palette offset) would prevent the 1 s idle save from ever
            // firing (it would only save on close). This way it saves ~every 1 s.
            self.dirty_since.get_or_insert(now);
        }
        let closing = ctx.input(|i| i.viewport().close_requested());
        if let Some(t) = self.dirty_since {
            if closing || now - t > 1.0 {
                // Logged once per distinct error: a session that silently stops saving is a lost
                // setting nobody can explain, but a full disk must not fill the log once a second.
                match fractadyne_state::save(&self.last_state) {
                    Ok(()) => self.session_save_error = None,
                    Err(e) => {
                        let e = e.to_string();
                        if self.session_save_error.as_deref() != Some(e.as_str()) {
                            diag::log_line("start", &format!("session NOT saved: {e}"));
                            self.session_save_error = Some(e);
                        }
                    }
                }
                self.dirty_since = None;
            }
        }
        // (The deep-zoom reference is no longer persisted from here on a debounce: every build
        // that is worth keeping is written by the worker that built it — `refcache_persist`.)
        if closing {
            // Let a write the last deep build started finish before the process goes away, so the
            // cache never holds a half entry (temp-then-rename makes that impossible on disk, but
            // an abandoned temp file is still litter).
            refcache_persist::drain();
        }
    }
}
