//! The self-test group `speed-probe` (`--selftest-filter speed-probe`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- the speed probe reads this card's calibration entry (2026-12-08) ----
    // The probe above prices every pass the slow-GPU guard admits, and the report offers its
    // numbers as a calibration entry. From beta.27 to 2026-12-08 it timed passes whose pixels the
    // exact-repeat check stopped after ~24 steps, and read every card 75-150x fast with nothing
    // failing. On a card with its own calibration entry (measured on the live path) the probe's
    // direct and df32 readings are held to it: within 5x for direct (the RX 6800 XT's export path
    // reads 3.75x its derived entry) and 3x for df32 (1.66x there, 1.1x on the RTX 3080).
    pub(super) fn group_speed_probe(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let c = crate::calibration::init(&self.gpu_name);
        let mut lines = Vec::new();
        let mut pass = true;
        for (mode, name, entry, within) in [
            (1u32, "direct", c.costs.direct, 5.0),
            (0u32, "df32", c.costs.df32_pert, 3.0),
        ] {
            match suite.profile.cost(mode) {
                Some(read) if entry > 0.0 && read > 0.0 => {
                    let ratio = read / entry;
                    pass &= ratio <= within && ratio >= 1.0 / within;
                    lines.push(format!("{name} {read:.3e} against the entry's {entry:.3e} ms a step ({ratio:.2}x)"));
                }
                _ => {
                    pass = false;
                    lines.push(format!("{name}: no reading or no entry"));
                }
            }
        }
        if c.own_entry {
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Live budget",
                name: "the speed probe reads this card's calibration entry".into(),
                params: format!("{}: all-interior 1024x768, BLA and series off, the exact-repeat check off", self.gpu_name),
                result: lines.join("; "),
                threshold: "direct within 5x, df32 within 3x, of the card's own entry",
                pass,
            });
        } else {
            eprintln!("[selftest] speed probe not judged: {} has no calibration entry of its own ({})", self.gpu_name, lines.join("; "));
        }
    }
}
