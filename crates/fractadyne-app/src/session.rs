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
