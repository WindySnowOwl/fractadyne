//! The self-test group `settings-quarantine` (`--selftest-filter settings-quarantine`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ⭐design/live-render-robustness.md §7.7 (W7): a relaunch after a session that did not end
    // cleanly never comes back with the iteration setting it died at, and never changes the
    // setting without the notice that says so. Driven through `apply_session_outcome`, the one
    // path a launch takes. RED if the setting moved without the notice (or the notice is up with
    // the setting unmoved), if a heavy setting comes back, or if a clean or light one is touched.
    pub(super) fn group_settings_quarantine(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use crate::session_outcome::{Ask, SessionEnd, SessionOutcome};
        let saved = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.dialogs.iteration_quarantine.take());
        let run = |app: &mut Self, end: SessionEnd, l2: f64, ask: Ask| -> (Ask, bool) {
            app.dialogs.iteration_quarantine = None;
            (app.render_cfg.max_iter, app.render_cfg.auto_iter) = (ask.max_iter, ask.auto_iter);
            let _ = app.apply_session_outcome(SessionOutcome {
                end,
                at_log2mag: l2,
                ask,
                admitted_budget: Some(400_000_000),
                mode_rate: None,
            });
            (
                Ask { max_iter: app.render_cfg.max_iter, auto_iter: app.render_cfg.auto_iter },
                app.dialogs.iteration_quarantine.is_some(),
            )
        };
        let heavy = Ask { max_iter: 10_000_000, auto_iter: true };
        let light = Ask { max_iter: 4_627, auto_iter: false };
        let cases = [
            ("device lost, auto from 10,000,000 at 2^269", SessionEnd::DeviceLost, 269.0, heavy, true),
            ("unclean, an explicit 10,000,000 at Home", SessionEnd::Unclean, 0.0, Ask { max_iter: 10_000_000, auto_iter: false }, true),
            ("clean, auto from 10,000,000 at 2^269", SessionEnd::Clean, 269.0, heavy, false),
            ("device lost, an explicit 4,627 at 1.76e6x", SessionEnd::DeviceLost, 1.76e6f64.log2(), light, false),
        ];
        let mut results = Vec::new();
        let mut pass = true;
        for (name, end, l2, ask, set_aside) in cases {
            let (now, notice) = run(self, end, l2, ask);
            let moved = now != ask;
            let ok = moved == notice && moved == set_aside && (!moved || now == Ask::default_ask());
            pass &= ok;
            results.push(format!("{name}: {} {}", if moved { "set aside" } else { "kept" }, if notice { "(notice)" } else { "" }));
        }
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.dialogs.iteration_quarantine) = saved;
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Settings",
            name: "a relaunch sets a lethal iteration setting aside, and says so".into(),
            params: "four previous-session outcomes, through apply_session_outcome".into(),
            result: results.join("; "),
            threshold: "the two heavy settings after an unclean end set aside to the default WITH the notice; \
                            the clean and the light one kept, with no notice",
            pass,
        });
    }
}
