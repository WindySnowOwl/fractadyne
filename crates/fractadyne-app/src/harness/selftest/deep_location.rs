//! The self-test group `deep-location` (`--selftest-filter deep-location`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ⭐⭐**THE DEEPEST LOCATION WE TRACK — 9.98e60205×, and OPT-IN.**
    //
    // ⛔Not in the default sweep, deliberately. `--selftest` is the gate run constantly;
    // a 60,231-digit center needs a ~200,000-bit reference orbit (measured to a 2,000,000 ask:
    // 8.8 h on 2026-09-08, 1.9 h on 2026-10-24), and paying for that on every run would make the gate something people
    // skip. Run it with `--selftest-filter deep-location` when the deep pipeline is what
    // changed.
    //
    // ⚠⚠**It asserts DETERMINISM and LIVENESS, not a blessed hash.** Deep floatexp output
    // is hardware-dependent (an RTX 3080 renders all-black where a 3070 renders detail —
    // an open bug), so pinning pixels would fail honestly-different GPUs and teach everyone
    // to ignore it. What IS portable: the same GPU must render the same thing twice, and
    // it must render SOMETHING. The all-black failure is exactly the shape a flatness test
    // catches, and it is the one that has actually happened.
    pub(super) fn group_deep_location(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        const DEEP_FDN: &str = "validation/spiral-9.98e60205.fdn";
        let path = anchored(DEEP_FDN);
        let saved_vp = self.viewport.clone();
        let saved_iter = self.render_cfg.max_iter;
        let saved_auto = self.render_cfg.auto_iter;
        let saved_cache = self.ref_cache.clone();
        let mut why: Option<String> = None;
        let mut note = String::new();

        match std::fs::read_to_string(&path) {
            // ⚠LOUD, not skipped: a missing data file must not quietly shrink the suite.
            Err(e) => why = Some(format!("{} unreadable: {e}", path.display())),
            Ok(text) => {
                let report = self.load_view_metadata(&text);
                let l2 = self.viewport.log2_magnification();
                if let Some(n) = report.note() {
                    why = Some(format!("the location did not load cleanly: {n}"));
                } else if !(199_990.0..200_010.0).contains(&l2) {
                    // The depth is the whole point of this fixture; if it did not survive
                    // the load, everything below would be testing a shallower view.
                    why = Some(format!("loaded at log2mag {l2:.1}, expected ~200000"));
                } else {
                    self.render_cfg.max_iter = 2_000_000;
                    self.render_cfg.auto_iter = false;
                    let n = 96u32;
                    // ⭐⭐**Build the orbit ONCE, render from it twice.** A ~200,000-bit
                    // reference at two million iterations is minutes of arbitrary-precision
                    // arithmetic; building it per render doubled the slowest check in the
                    // suite and bought nothing, because what is under test here is whether
                    // the SHADER is deterministic at extreme depth.
                    //
                    // ⚠So this does NOT cover reference-build determinism — real coverage it
                    // does not provide, and not free to add: it would mean paying that build
                    // twice. The F3 corpus and the ref-reuse check cover the orbit at depths
                    // where the cost is bearable.
                    let vp_now = self.viewport.clone();
                    // ⭐⭐**Announce it.** This one step runs for HOURS, and a check that
                    // prints nothing for that long is indistinguishable from a hung one —
                    // which is how people learn to kill a gate instead of waiting for it.
                    //
                    // ⚠The first banner said "30-60+ minutes" — the author's LIVE experience,
                    // where the orbit stops at `LIVE_REF_CAP`. This check builds EXPORT-grade
                    // to the full ask, and that was measured 2026-09-08 (`FRACTADYNE_TRACE=ref`):
                    // candidate scoring 5.77 h (101 survivors) + orbit 3.02 h (escaped at
                    // 1,645,896) + BLA 2 s = **8.8 hours** on the author's machine.
                    eprintln!(
                        "[selftest] deep-location: building a ~200,000-bit reference orbit at \
                             9.98e60205x ({} iterations). EXPECT HOURS (measured on an RTX 3080 \
                             machine: 8.8 h on 2026-09-08, 1.9 h on 2026-10-24).",
                        self.render_cfg.max_iter
                    );
                    let t0 = std::time::Instant::now();
                    // On a thread of its own, waited on alive (`wait_alive`): built on this
                    // thread it stamped nothing for 6,707 s, and the watchdog's lines failed
                    // the run's log check (2026-10-24).
                    let built = self
                        .export_reference_inputs_for(
                            &vp_now,
                            false,
                            crate::render::IterBudget::current(self),
                        )
                        .map(|inputs| {
                            wait_alive(
                                "selftest-deep-reference",
                                move || crate::render::recompute_worker(inputs),
                                fractadyne_core::reference_steps,
                                crate::diag::alive,
                                |s| crate::diag::log_line("ref", &format!("deep-location: the reference build has taken {s} steps")),
                                std::time::Duration::from_millis(500),
                            )
                        });
                    let build_ms = t0.elapsed().as_secs_f64() * 1000.0;
                    let (mut a, mut b) = (None, None);
                    let mut orbit_len = 0u32;
                    match built {
                        None => why = Some("no reference inputs for this view".into()),
                        Some(None) => why = Some("the reference build's thread did not start, or panicked".into()),
                        Some(Some(res)) => {
                            orbit_len = res.orbit_len;
                            self.install_recompute_for_selftest(0, res);
                            // Both renders BORROW that orbit, so the time below is the
                            // shader alone.
                            a = self.selfcheck_deep_render(device, queue, n);
                            b = self.selfcheck_deep_render(device, queue, n);
                        }
                    }
                    match (a, b) {
                        (Some(a), Some(b)) => {
                            let diffs = a
                                .iter()
                                .zip(b.iter())
                                .filter(|(x, y)| x.to_bits() != y.to_bits())
                                .count();
                            // ⚠⚠A uniformly flat frame is what the all-black failure looks
                            // like, and two flat frames agree perfectly. Determinism alone
                            // would pass on it.
                            let flat = a.chunks(4).all(|px| px[..3] == a[..3]);
                            let lo = a.iter().step_by(4).cloned().fold(f32::MAX, f32::min);
                            let hi = a.iter().step_by(4).cloned().fold(f32::MIN, f32::max);
                            if diffs != 0 {
                                why = Some(format!("{diffs} of {} texels differ between two identical renders", a.len()));
                            } else if flat {
                                why = Some(format!("every texel is the same color (red {lo:.3}..{hi:.3}) — a blank render"));
                            } else {
                                note = format!(
                                    "{n}×{n} twice, bit-identical; red spans {lo:.3}..{hi:.3}; \
                                         orbit {orbit_len} built in {:.1}s",
                                    build_ms / 1000.0
                                );
                            }
                        }
                        _ => why = Some("the deep render failed".into()),
                    }
                }
            }
        }

        self.viewport = saved_vp;
        self.render_cfg.max_iter = saved_iter;
        self.render_cfg.auto_iter = saved_auto;
        self.ref_cache = saved_cache;
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Deep location",
            name: "the deepest tracked location renders, twice the same".into(),
            params: format!("{DEEP_FDN}, 9.98e60205×, 2,000,000 iter, 96×96"),
            result: why.clone().unwrap_or(note),
            threshold: "loads clean at ~2^200000; two renders bit-identical; not blank",
            pass: why.is_none(),
        });
    }
}
