//! The self-test group `script` (`--selftest-filter script`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- tour scripts (format v2) ----
    // The shipped tours are the app's demo reel AND its deep-render regression gauntlet, so a
    // script that no longer resolves is a shipped-content break, not a test-fixture break.
    // They're compiled in, so this checks the files in the repo rather than whatever happens
    // to sit next to an installed binary.
    pub(super) fn group_script(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        const TOURS: &[(&str, &str)] = &[
            ("grand-tour", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tours/grand-tour.toml"))),
            ("deep-minibrot-dive", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tours/deep-minibrot-dive.toml"))),
            ("deep-spiral-dive", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tours/deep-spiral-dive.toml"))),
            ("dive-to-misiurewicz-4-1", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tours/dive-to-misiurewicz-4-1.toml"))),
            ("dive-to-view-3e1216", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tours/dive-to-view-3e1216.toml"))),
            ("julia-and-mandelbrot", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tours/julia-and-mandelbrot.toml"))),
            // The live method tour (coloring plan B1b).
            ("coloring-methods", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tours/coloring-methods.toml"))),
            // The wave trap's phase turning (keyframe `trap_phase`, user 2026-11-25).
            ("trap-phase-cycle", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tours/trap-phase-cycle.toml"))),
        ];
        let mut bad = Vec::new();
        let mut total_s = 0.0;
        for (name, text) in TOURS {
            match crate::scripting::parse_tour_text(text) {
                Ok(pb) if pb.total > 0.0 => total_s += pb.total,
                Ok(_) => bad.push(format!("{name}: zero-length timeline")),
                Err(e) => bad.push(format!("{name}: {}", e.lines().next().unwrap_or(&e))),
            }
        }
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Script",
            name: "shipped tours resolve".into(),
            params: format!("{} scripts", TOURS.len()),
            result: if bad.is_empty() {
                format!("all resolve, {total_s:.0}s of tour")
            } else {
                bad.join("; ")
            },
            threshold: "all resolve",
            pass: bad.is_empty(),
        });

        // Absolute timing + inheritance. The camera must SIT at keyframe 1 through its hold
        // and only then glide — cumulative `secs` timing got this right too, but only
        // absolute `t` keeps it right when a keyframe is inserted above.
        const TIMING: &str = "format_version = 2\n\
                 [[keyframe]]\nid = \"a\"\nt = 0\nre = \"-0.5\"\nim = \"0.0\"\nzoom = 1\n\
                 max_iter = 1000\nhold = 2\nease = \"linear\"\n\
                 [[keyframe]]\nid = \"b\"\nt = 6\nzoom = \"1e12\"\nmax_iter = 1000000\n\
                 ease = \"linear\"\n";
        let (mut when, mut budget) = ("script failed to resolve".to_string(), String::new());
        let mut timing_ok = false;
        if let Ok(pb) = crate::scripting::parse_tour_text(TIMING) {
            let l10 = |t: f64| pb.sample(t).logmag / std::f64::consts::LN_10;
            // t=2 is the end of the hold (still 1×); t=4 is the midpoint of the 2→6s glide.
            let (held, mid, end) = (l10(2.0), l10(4.0), l10(6.0));
            // Iteration budget interpolates geometrically: √(1e3 · 1e6) ≈ 31623 at the middle.
            let mid_iter = pb.sample(4.0).max_iter.unwrap_or(0);
            let end_iter = pb.sample(6.0).max_iter.unwrap_or(0);
            timing_ok = held.abs() < 1.0e-9
                && (mid - 6.0).abs() < 1.0e-6
                && (end - 12.0).abs() < 1.0e-9
                && (mid_iter as f64 - 31_623.0).abs() < 50.0
                && end_iter == 1_000_000
                && (pb.total - 6.0).abs() < 1.0e-9;
            when = format!("hold@2s=1e{held:.1}, mid@4s=1e{mid:.3}, end=1e{end:.1}");
            budget = format!(", iter mid={mid_iter} end={end_iter}");
        }
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Script",
            name: "absolute times + geometric iteration ramp".into(),
            params: "hold 0–2s, glide 2–6s to 1e12×".into(),
            result: format!("{when}{budget}"),
            threshold: "still 1× at 2s, 1e6× at 4s, 31623 iters at 4s",
            pass: timing_ok,
        });

        // Export size presets must be REPRODUCIBLE in the image dialog's model, which stores a
        // width plus an aspect key and derives the height. A preset whose ratio no key
        // expresses would render at a different size than its own label claims — silently, and
        // only for that one entry. Check every row end to end: resolve its aspect, then redo
        // the dialog's own `width / ratio` rounding and demand the stated height back.
        let mut bad_sizes = Vec::new();
        for (label, w, h) in crate::STANDARD_SIZES {
            match crate::aspect_key_for(*w, *h) {
                None => bad_sizes.push(format!("{label}: no aspect key")),
                Some(k) => {
                    let ratio = crate::EXPORT_ASPECTS
                        .iter()
                        .find(|(kk, _)| kk == &k)
                        .map(|(_, r)| *r)
                        .unwrap_or(0.0);
                    let got = ((*w as f64) / ratio).round().max(1.0) as u32;
                    if got != *h {
                        bad_sizes.push(format!("{label}: {k} gives {got}, not {h}"));
                    }
                }
            }
        }
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Script",
            name: "export size presets round-trip through the aspect model".into(),
            params: format!("{} presets", crate::STANDARD_SIZES.len()),
            result: if bad_sizes.is_empty() {
                "all reproduce their stated height".into()
            } else {
                bad_sizes.join("; ")
            },
            threshold: "every preset resolves to an aspect key that regenerates its height",
            pass: bad_sizes.is_empty(),
        });

        // Lookahead HOLD rule. `playback_ref_prefetch` builds references for depths the tour is
        // about to reach; a slot the dive has NOT yet reached must be HELD. Through beta.37 the
        // rule was read from the slot's BLA `dc_max` with the sign inverted, so an early slot
        // looked like a missed one and was dropped the moment its build landed — the queue then
        // rebuilt the same six targets every frame (~400 reference builds a second, measured in
        // a 230 s playback that lost the GPU device). Pin all three outcomes.
        let slots = [(100.5, true), (101.0, true), (101.5, false), (102.0, true)];
        let early = crate::render::prefetch_reached(100.0, &slots);
        let arrived = crate::render::prefetch_reached(100.5, &slots);
        // A dive that crossed three targets in one pump takes the DEEPEST ready one (index 3),
        // not the shallowest, and is not blocked by the still-building slot at 101.5.
        let leapt = crate::render::prefetch_reached(102.0, &slots);
        let hold_ok = early.is_none() && arrived == Some(0) && leapt == Some(3);
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Script",
            name: "lookahead holds slots the dive hasn't reached".into(),
            params: "queue at +0.5/+1.0/+1.5(building)/+2.0 octaves".into(),
            result: format!("at 100.0 → {early:?}, at 100.5 → {arrived:?}, at 102.0 → {leapt:?}"),
            threshold: "none held-back, then slot 0, then deepest ready (slot 3)",
            pass: hold_ok,
        });

        // The INTERACTIVE lookahead's queue length follows the zoom-rate slider: enough
        // `PREFETCH_OCT` slots to cover `PREFETCH_RUNWAY_S` of zoom, floored at the tour's
        // `PREFETCH_SLOTS`, capped at `PREFETCH_SLOTS_MAX` — a 4× dive must not run its queue
        // dry in a second, and a 0.25× one must not hold a dozen orbits resident for nothing.
        let oct = |zr: f64| crate::ZOOM_RATE * zr / std::f64::consts::LN_2;
        let (s1, s2, s4) = (
            crate::render::prefetch_slots_for(oct(1.0)),
            crate::render::prefetch_slots_for(oct(2.0)),
            crate::render::prefetch_slots_for(oct(4.0)),
        );
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Script",
            name: "interactive lookahead queue scales with zoom rate".into(),
            params: format!("zoom rate 1×/2×/4× · runway {}s", crate::PREFETCH_RUNWAY_S),
            result: format!("{s1}/{s2}/{s4} slots"),
            threshold: "6 / 8 / 12",
            pass: s1 == 6 && s2 == 8 && s4 == 12,
        });

        // Zoom strings past f64's ~1e308 ceiling — the reason `zoom` is a string at all.
        const DEEP: &str = "format_version = 2\n\
                 [[keyframe]]\nt = 0\nre = \"-0.5\"\nim = \"0.0\"\nzoom = \"3.0938e1216\"\n";
        let deep_l10 = crate::scripting::parse_tour_text(DEEP)
            .map(|pb| pb.sample(0.0).logmag / std::f64::consts::LN_10)
            .unwrap_or(0.0);
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Script",
            name: "deep zoom string survives f64 range".into(),
            params: "zoom = \"3.0938e1216\"".into(),
            result: format!("log10 mag = {deep_l10:.4}"),
            threshold: "1216.4904 ± 1e-3",
            pass: (deep_l10 - 1216.4904).abs() < 1.0e-3,
        });

        // Malformed scripts must be REJECTED with a diagnosis, never silently mis-played.
        // The v1 case is the sharp one: v1 and v2 share no timing keys, so a v1 file would
        // otherwise default every keyframe to t=0 at 1× and render as one still frame.
        let bad_scripts: &[(&str, &str)] = &[
            ("v1 script", "name = \"old\"\nformat_version = 1\n[[keyframe]]\nsecs = 0\nmag = 1\n"),
            ("no version", "[[keyframe]]\nt = 0\nzoom = 1\n"),
            ("no keyframes", "format_version = 2\n"),
            ("t goes backwards", "format_version = 2\n[[keyframe]]\nt = 5\nhold = 2\n[[keyframe]]\nt = 6\n"),
            ("missing t", "format_version = 2\n[[keyframe]]\nt = 0\n[[keyframe]]\nzoom = 2\n"),
            ("unknown location", "format_version = 2\n[[keyframe]]\nt = 0\nlocation = \"nope\"\n"),
            ("unknown annotation kind", "format_version = 2\n[[keyframe]]\nt = 0\n[[annotation]]\nkind = \"subtitle\"\ntext = \"x\"\n"),
            ("unanchored callout", "format_version = 2\n[[keyframe]]\nt = 0\n[[annotation]]\nkind = \"callout\"\ntext = \"x\"\n"),
            ("unparseable zoom", "format_version = 2\n[[keyframe]]\nt = 0\nzoom = \"deep\"\n"),
            ("unknown pace", "format_version = 2\n[playback]\npace = \"turbo\"\n[[keyframe]]\nt = 0\n"),
            ("half a coordinate", "format_version = 2\n[[keyframe]]\nt = 0\nre = \"-0.5\"\n"),
        ];
        let accepted: Vec<&str> = bad_scripts
            .iter()
            .filter(|(_, s)| crate::scripting::parse_tour_text(s).is_ok())
            .map(|(n, _)| *n)
            .collect();
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Script",
            name: "malformed scripts rejected".into(),
            params: format!("{} scripts", bad_scripts.len()),
            result: if accepted.is_empty() {
                "all rejected".into()
            } else {
                format!("ACCEPTED: {accepted:?}")
            },
            threshold: "all rejected",
            pass: accepted.is_empty(),
        });

        // Live-playback pacing: `settled` is what makes a deep tour show its destination
        // instead of walking past it, so the value has to survive the round trip.
        const PACE: &str = "format_version = 2\n[playback]\npace = \"settled\"\nsettle_timeout = 8\n\
                 [[keyframe]]\nt = 0\nre = \"-0.5\"\nim = \"0.0\"\nzoom = 1\nhold = 2\n\
                 [[keyframe]]\nt = 6\nzoom = 100\n";
        let pace_ok = crate::scripting::parse_tour_text(PACE)
            .map(|pb| {
                // `settled` acts at holds, so the hold windows must be identifiable: inside
                // the first keyframe's hold (0–2s) and at the final keyframe, but NOT during
                // the 2–6s glide between them.
                pb.pace == crate::scripting::Pace::Settled
                    && pb.holding_at(1.0).0
                    && !pb.holding_at(4.0).0
                    && pb.holding_at(6.0).0
            })
            .unwrap_or(false);
        let default_pace = crate::scripting::parse_tour_text(
            "format_version = 2\n[[keyframe]]\nt = 0\nzoom = 1\n",
        )
        .map(|pb| pb.pace == crate::scripting::Pace::Adaptive)
        .unwrap_or(false);
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Script",
            name: "playback pacing".into(),
            params: "pace = settled / default".into(),
            result: format!("settled parsed={pace_ok}, default adaptive={default_pace}"),
            threshold: "settled honored, default adaptive",
            pass: pace_ok && default_pace,
        });

        // Palettes: a keyframe naming one preset must apply that preset verbatim (a static
        // tour has to color exactly as picking the preset would), while a keyframe-to-keyframe
        // change cross-fades the two gradients — the one mechanism behind static palettes,
        // morphs, and cycling.
        const PAL: &str = "format_version = 2\n\
                 [[palette]]\nid = \"black-red\"\nstops = [{ at = 0.0, color = \"#000000\" }, \
                 { at = 1.0, color = \"#ff0000\" }]\n\
                 [[keyframe]]\nt = 0\nre = \"-0.5\"\nim = \"0.0\"\nzoom = 1\npalette = \"black-red\"\n\
                 hold = 1\nease = \"linear\"\n\
                 [[keyframe]]\nt = 3\npalette = \"Ember\"\nease = \"linear\"\n";
        let (pal_ok, pal_desc) = match crate::scripting::parse_tour_text(PAL) {
            Ok(pb) => {
                use crate::scripting::PaletteApply as P;
                let start = pb.sample(0.5).palette;
                let mid = pb.sample(2.0).palette;
                let end = pb.sample(3.0).palette;
                let ember = fractadyne_color::PRESETS
                    .iter()
                    .position(|p| p.name.eq_ignore_ascii_case("Ember"))
                    .unwrap_or(0);
                // Halfway through the morph, the green channel must sit strictly between the
                // two sources at the same gradient position: the black→red ramp has none at
                // all, Ember has plenty. Ember's value is interpolated here independently of
                // the code under test.
                let blended = match &mid {
                    Some(P::Stops(s)) if s.len() == fractadyne_color::MAX_STOPS => {
                        let probe = s[4]; // pos 4/7 ≈ 0.571
                        let (pos, g) = (probe[0], probe[2]);
                        let src = fractadyne_color::PRESETS[ember].stops;
                        let g_ember = src
                            .windows(2)
                            .find(|w| pos <= w[1].0)
                            .map(|w| {
                                let f = ((pos - w[0].0) / (w[1].0 - w[0].0).max(1.0e-6)).clamp(0.0, 1.0);
                                w[0].1[1] + (w[1].1[1] - w[0].1[1]) * f
                            })
                            .unwrap_or(0.0);
                        g > 0.05 && g < g_ember && (g - g_ember * 0.5).abs() < 0.02
                    }
                    _ => false,
                };
                let ok = matches!(&start, Some(P::Stops(s)) if s.len() == 2 && s[1][1] > 0.9)
                    && blended
                    && matches!(end, Some(P::Preset(i)) if i == ember);
                (
                    ok,
                    format!(
                        "start={}, mid={}, end={}",
                        match &start { Some(P::Stops(s)) => format!("{} stops", s.len()), Some(P::Preset(i)) => format!("preset {i}"), None => "none".into() },
                        match &mid { Some(P::Stops(s)) => format!("{} blended stops", s.len()), Some(P::Preset(i)) => format!("preset {i}"), None => "none".into() },
                        match &end { Some(P::Stops(s)) => format!("{} stops", s.len()), Some(P::Preset(i)) => format!("preset {i}"), None => "none".into() },
                    ),
                )
            }
            Err(e) => (false, e.lines().next().unwrap_or("error").to_string()),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Script",
            name: "palette definition + morph".into(),
            params: "custom stops → Ember over 2s".into(),
            result: pal_desc,
            threshold: "stops verbatim, blend at the midpoint, preset verbatim",
            pass: pal_ok,
        });

        // "Script to current view" writes a script the app then has to read back. A generator
        // emitting a shape the reader rejects is invisible until someone tries to play the
        // file, so generate one and resolve it here — at TWO depths, because the writer picks
        // the zoom's format by depth. The 2^-289 case sits in f64 range (~1e85×) and exercises
        // the finite-magnitude branch; a bare `{mag}` there prints an ~85-digit integer that
        // TOML rejects as an i64 overflow (the "zoom too large" bug). The 2^-1200 case is past
        // f64's ceiling and exercises the log10 string branch. Both must round-trip.
        for octaves in [289.0_f64, 1200.0] {
            let saved = (self.viewport.clone(), self.render_cfg.max_iter);
            self.viewport.center_x = fractadyne_core::parse_bf("-0.101096363845622131810062").unwrap();
            self.viewport.center_y = fractadyne_core::parse_bf("0.956286510809141471316047").unwrap();
            self.viewport.units_per_pixel = fractadyne_core::FloatExp::from_f64(1.0).mul_pow2(-octaves);
            self.viewport.precision = fractadyne_core::precision_for_octaves(octaves as u64);
            // The view's own depth is the target: `log2_magnification` folds in the viewport
            // size, so it is NOT simply the octaves in `units_per_pixel = 2^-octaves`.
            let want_l10 = self.viewport.log2_magnification() / std::f64::consts::LOG2_10;
            let text = self.build_dive_script("Zoom to a deep view", 60.0);
            let got = crate::scripting::parse_tour_text(&text)
                .map(|pb| (pb.total, pb.sample(pb.total).logmag / std::f64::consts::LN_10));
            let (ok, desc) = match &got {
                // 1.5s hold + 4s swoop + 0.5s hold + 60s dive + 2s hold = 68s.
                Ok((total, l10)) => (
                    (total - 68.0).abs() < 0.01 && (l10 - want_l10).abs() < 0.01,
                    format!("{total:.1}s, ends 1e{l10:.1}× (view 1e{want_l10:.1}×)"),
                ),
                Err(e) => (false, e.lines().next().unwrap_or("error").to_string()),
            };
            (self.viewport, self.render_cfg.max_iter) = saved;
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Script",
                name: "generated dive script round-trips".into(),
                params: format!("\"Script to current view\" at 2^{octaves}× (1e{want_l10:.0}×)"),
                result: desc,
                threshold: "resolves, 68s, ends at the view's depth",
                pass: ok,
            });
        }

        // A keyframe's center is parsed at the DEEPEST depth the tour reaches, not its own.
        //
        // This only bites EXACT RATIONAL coordinates — a plain decimal literal is parsed from
        // its own digit count, so `1e8× keyframe, 119-digit centre` was never truncated (a
        // hypothesis this check was written to prove and promptly disproved). A rational is
        // different: it is EVALUATED, at whatever precision it is given, so `re = "-1/3"` on a
        // keyframe at 1e8× is worth ~19 digits unless the floor comes from the tour's deepest
        // view. The camera interpolates between keyframes and the lookahead builds references
        // for depths ahead of the current one, so a shallow keyframe's center still has to
        // carry the digits its deep neighbors need.
        const RATIONAL_PREC: &str = concat!(
            "format_version = 2
",
            "[[keyframe]]
id = \"shallow\"
t = 0
re = \"-1/3\"
im = \"1/7\"
zoom = 8
",
            "[[keyframe]]
id = \"deep\"
t = 10
zoom = \"1e94\"
",
        );
        let prec = fractadyne_core::precision_for_octaves(400);
        let want = fractadyne_core::parse_bf_prec("-1/3", prec);
        let (drift, prec_ok) = match (crate::scripting::parse_tour_text(RATIONAL_PREC), want) {
            (Ok(pb), Some(w)) => {
                // Sampled at the SHALLOW keyframe, which is where the naive parse loses digits.
                let d = fractadyne_core::sub_f64(&pb.sample(0.0).cx, &w, prec).abs();
                (d, d < 1.0e-110)
            }
            _ => (1.0, false),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Script",
            name: "shallow keyframe keeps deep-neighbour precision".into(),
            params: "rational center on a 1e8× keyframe, tour reaches 1e94×".into(),
            result: format!("center drift {drift:.2e}"),
            threshold: "< 1e-110 (the 1e94× view span is ~1e-95)",
            pass: prec_ok,
        });

        // `--segment` resolution: chapters close at the next chapter's start, and a name can
        // be given as an id, a unique prefix, or a 1-based index.
        // Asserted against the script's OWN total rather than a literal: the tour's timeline
        // is edited (the deep chapter was slowed once already), and a hardcoded duration turns
        // every such edit into a spurious failure that says nothing about segment lookup.
        let seg = crate::scripting::parse_tour_text(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tours/grand-tour.toml")))
            .ok()
            .map(|pb| {
                let by_id = pb.find_segment("gauntlet").map(|s| (s.start, s.end));
                let by_prefix = pb.find_segment("land").map(|s| s.id.clone());
                let by_index = pb.find_segment("1").map(|s| s.id.clone());
                let missing = pb.find_segment("nope").is_err();
                (by_id, by_prefix, by_index, missing, pb.total)
            });
        let (seg_ok, seg_desc) = match &seg {
            Some((Ok((start, end)), Ok(prefix), Ok(first), true, total)) => (
                // The last chapter runs to the end of the tour; the others are ordered.
                *start > 0.0 && *end == *total && prefix == "landmarks" && first == "whole-set",
                format!("gauntlet {start}–{end}s of {total}s, prefix→{prefix}, #1→{first}"),
            ),
            _ => (false, "segment lookup failed".into()),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Script",
            name: "segment lookup".into(),
            params: "grand-tour chapters".into(),
            result: seg_desc,
            threshold: "id / prefix / index resolve, unknown errors",
            pass: seg_ok,
        });
    }
}
