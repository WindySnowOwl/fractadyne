//! The self-test group `ref-overlap` (`--selftest-filter ref-overlap`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ⭐**The overlapped pick + build equals the sequential one** (render.rs `pick_and_build`):
    // the center's build and series walk run beside the pick, and the pick's center rescue
    // reads its score off that build. Every fresh reference goes through it — export and live
    // cold starts alike — so a mismatch here is a wrong picture everywhere. Each view is built
    // both ways and compared field by field; the overlap must also have ENGAGED somewhere
    // (center build used AND the series skip taken from the parallel walk), or the identity
    // compared the sequential path with itself.
    pub(super) fn group_ref_overlap(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        // (label, center x, center y, log2 magnification, max_iter)
        let views: [(&str, &str, &str, f64, u32); 3] = [
            (
                // The bench 4.6e1105 center, truncated, at 2^150: the pick is the center and
                // its reference is a short escaper (9,736 of 250k), so SA runs — the view
                // that exercises the whole overlap (center build AND parallel series skip).
                "bench-10 center @2^150 (center, short escaper)",
                "2.88551201093059871274071303800151400053376951368725797081040550949502145160849912266356e-1",
                "1.22837636274455449095906129335365068997904564092657092682711609329657475248504117230298e-2",
                150.0,
                250_000,
            ),
            (
                "bench 6.6e43 (short escaper)",
                "-6.70209187903253724099340233845986400901890228472988919658169553187602139279518e-1",
                "4.58060975296945872909213676106313996238241655922637652387687460587764642477807e-1",
                145.9911716006,
                60_000,
            ),
            (
                "corpus07 1e30 (survivor)",
                crate::harness::corpus_view::SEAHORSE_RE_36,
                crate::harness::corpus_view::SEAHORSE_IM,
                30.0 * std::f64::consts::LOG2_10,
                200_000,
            ),
        ];
        let mut engaged = false;
        let mut centre_taken = false;
        for (label, x, y, log2mag, iter) in views {
            let mag = 2f64.powf(log2mag);
            let mut vp = Viewport::new(N as f64, N as f64);
            vp.center_x = fractadyne_core::parse_bf(x).unwrap();
            vp.center_y = fractadyne_core::parse_bf(y).unwrap();
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * mag));
            vp.precision = fractadyne_core::precision_for_magnification(mag);
            let (pass, result) = match self.selfcheck_ref_overlap(&vp, iter) {
                Ok((spec, sa_from, from_build, summary)) => {
                    engaged |= spec == "centre" && sa_from == "overlap";
                    centre_taken |= from_build;
                    (true, summary)
                }
                Err(e) => (false, e),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "RefOverlap",
                name: format!("overlapped pick + build is byte-identical: {label}"),
                params: format!("{iter} iter, sequential vs overlapped fresh build"),
                result,
                threshold: "point, orbit, series skip, BLA, precision, tail all identical",
                pass,
            });
        }
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "RefOverlap",
            name: "the overlap engaged (centre build + parallel series skip used)".into(),
            params: "across the views above".into(),
            result: format!("engaged={engaged}"),
            threshold: "at least one view took both from the overlap",
            pass: engaged,
        });
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "RefOverlap",
            name: "the pick took its walk of the centre from the centre build".into(),
            params: "across the views above".into(),
            result: format!("taken={centre_taken}"),
            threshold: "at least one view's phase 2 read the center (and its samples) off the build",
            pass: centre_taken,
        });
    }
}
