//! The self-test group `display` (`--selftest-filter display`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- status-bar formatters (pure, depth-aware display) ----
    pub(super) fn group_display(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        // Zoom mantissa is space-grouped in 5s; exponent untouched.
        let zg = crate::group_sci_mantissa("3.38050027227e15");
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Formatting",
            name: "zoom mantissa grouped".into(),
            params: "3.38050027227e15".into(),
            result: zg.clone(),
            threshold: "\"3.38050 02722 7e15\"",
            pass: zg == "3.38050 02722 7e15",
        });
        // Deep coordinate: elides the middle (leading … frontier) and a short coord
        // (`-0.5`) must not panic the 15-digit floor clamp.
        let deep = fractadyne_core::parse_bf(crate::harness::corpus_view::SEAHORSE_RE_36).unwrap();
        let ds = crate::fmt_coord_deep(&deep, 100.0);
        let short = crate::fmt_coord_deep(&fractadyne_core::parse_bf("-0.5").unwrap(), 1.0);
        let ok = ds.contains('…') && ds.starts_with("-0.74364") && short == "-0.5";
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Formatting",
            name: "deep coordinate elides middle".into(),
            params: "32-digit center @ ~1e30×; and -0.5".into(),
            result: format!("{ds}  |  {short}"),
            threshold: "leading … frontier; short coord safe",
            pass: ok,
        });
    }
}
