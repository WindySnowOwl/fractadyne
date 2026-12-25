use super::*;
use crate::harness::replay::{fixture_coverage, replay_lines, REPLAY_MIN_DECISIONS};

fn moving() -> MovingInputs {
    MovingInputs {
        px: 1442 * 1102,
        gpu_iter: 10_000,
        budget: 4_000_000_000,
        interacting: true,
        pin_frame: false,
        view: 0,
        is_pert: true,
        panel_px: 1442 * 1102,
        prefer_detail: false,
        tour_playing: false,
        can_chunk: true,
        zoom_oct_s: 2.5,
        frame_ms: 16.7,
        last_dt_ms: 16.7,
        prev_real: true,
        motion_rate: 2.0e7,
        min_motion_res: 0.3,
        pin_frames_last: 0,
        pin_res_last: 0.0,
        motion_res: 0.6,
        motion_res_measured: false,
        visible_res: 1.0,
        motion_pass_steps_last: 0,
        norm_hi: 0.0,
        esc_top: 0.0,
        esc_hist: None,
        tdr_bootstrap_steps: crate::tunables::cost().tdr_bootstrap_steps,
        motion_need_source: 0,
        motion_need_quantile: 1.0,
        pass_fixed_ms: crate::tunables::PASS_FIXED_MS_DEFAULT,
    }
}

/// §7.5's gate, on the CPU alone (so CI runs it): every recording under `validation/replays/`
/// replays to the decisions it recorded, field by field. Anti-vacuity: the directory must hold a
/// recording, and each must carry at least `REPLAY_MIN_DECISIONS` decisions, some of a moving
/// frame. A deliberate change to a lifted decision turns this red, and the fixtures are then
/// re-recorded (`FRACTADYNE_RECORD_DECIDE`, see `validation/replays/README.md`).
#[test]
fn every_recorded_session_replays_to_its_decisions() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../validation/replays");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("validation/replays exists")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "VACUOUS: no recording in {}", dir.display());
    let texts: Vec<String> = files.iter().map(|f| std::fs::read_to_string(f).expect("readable fixture")).collect();
    // §7.5's coverage term (`fixture_coverage`): every branch of every lifted decision replayed.
    for c in fixture_coverage(texts.iter().map(String::as_str)) {
        assert!(c.hits > 0, "VACUOUS: no replayed {} decision where {}", c.stage, c.term);
    }
    // §7.5's regime term: a fixture ENTERED the §6.7 escaped-reference regime — the soak's own
    // predicate over the recordings' regime lines — so the set does not grade the controller only
    // where it is easy (`escaped-ref.jsonl`, the 2026-09-21 crash view under REF_ESCAPE_AT).
    assert!(
        texts.iter().any(|t| replay_lines(t).regime_entered),
        "VACUOUS: no fixture entered the §6.7 escaped-reference regime"
    );
    // …and the field term: the set's recordings come from more than one card (a field capture),
    // so a hidden input that differs between cards turns a replay red here, on the CPU.
    let mut adapters: Vec<String> = texts.iter().flat_map(|t| replay_lines(t).adapters).collect();
    adapters.sort();
    adapters.dedup();
    assert!(adapters.len() >= 2, "VACUOUS: the fixtures name fewer than two adapters: {adapters:?}");
    for (f, text) in files.iter().zip(&texts) {
        let rep = replay_lines(text);
        assert!(
            rep.passed(REPLAY_MIN_DECISIONS),
            "{}: {} decisions ({} moving), {} differ, {} unreadable, schema {:?}\n{}",
            f.display(),
            rep.decisions,
            rep.moving,
            rep.mismatches,
            rep.unreadable,
            rep.wrong_schema,
            rep.first.join("\n")
        );
    }
}

/// The replay's premise, checked where it can break silently: a lifted decision reads ONLY its
/// inputs. A global it reaches — a tunable read in place, the adapter's calibration, a clock —
/// is an input the recording does not carry, so the replay recomputes it in another process
/// (another card, CI with none) and differs, or worse, agrees only on the machine that recorded.
/// The first `--uitest` recording found one: `decide_moving` reached
/// `calibration::pass_fixed_ms()` through `motion_pass_steps`. Every `decide_*` body here and
/// every free function it reaches (transitively, by name, across the render sources and
/// `main.rs`) is scanned for the ways a global is read.
#[test]
fn a_lifted_decision_reads_no_global() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut sources = vec![root.join("render.rs"), root.join("main.rs")];
    // main.rs's free functions, now in the modules split out of it (hygiene stage 7d).
    for m in [
        "startup", "crash_guard", "window_policy", "session", "app_windows", "perf_state", "accum",
        "worker_pump", "coloring_state", "gradient_tools", "gradient_editor", "palette_io",
        "readouts", "locations", "minimap", "export_job", "libraries", "report", "navigation",
        "nav_history", "home_anim", "feature_solve", "ui/central", "share", "app_state",
        "construct", "cli_render", "frame_readings", "perf_hud", "frame_loop",
    ] {
        sources.push(root.join(format!("{m}.rs")));
    }
    for e in std::fs::read_dir(root.join("render")).expect("render/").flatten() {
        if e.path().extension().is_some_and(|x| x == "rs") {
            sources.push(e.path());
        }
    }
    // Free functions (column 0) by name → body, comments stripped.
    let strip = |l: &str| l.split("//").next().unwrap_or("").to_string();
    let mut fns: std::collections::HashMap<String, String> = Default::default();
    for p in &sources {
        let text = std::fs::read_to_string(p).expect("source").replace("\r\n", "\n");
        let lines: Vec<&str> = text.lines().collect();
        let mut k = 0;
        while k < lines.len() {
            let l = lines[k];
            let head = ["pub(crate) fn ", "pub(super) fn ", "pub fn ", "fn "]
                .iter()
                .find_map(|p| l.strip_prefix(p));
            if let Some(name) = head.and_then(|h| h.split(['(', '<']).next()) {
                let start = k;
                while k < lines.len() && lines[k] != "}" {
                    k += 1;
                }
                let body: Vec<String> = lines[start..k.min(lines.len())].iter().map(|l| strip(l)).collect();
                fns.entry(name.to_string()).or_insert_with(|| body.join("\n"));
            }
            k += 1;
        }
    }
    let decide: Vec<String> = fns.keys().filter(|n| n.starts_with("decide_")).cloned().collect();
    assert!(decide.len() >= 3, "VACUOUS: found the lifted decisions {decide:?}");
    let forbidden = [
        "cost()",
        "calibration::",
        "overridden(",
        "app_micros(",
        "Instant::now",
        "SystemTime",
        ".load(",
        "env::var",
        "trace_on(",
    ];
    for d in &decide {
        let mut seen = std::collections::BTreeSet::new();
        let mut todo = vec![d.clone()];
        while let Some(name) = todo.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            let body = &fns[&name];
            for bad in forbidden {
                assert!(
                    !body.contains(bad),
                    "{d} reaches `{name}`, which reads a global (`{bad}`): make it an input"
                );
            }
            // Every identifier called here that is a free function of the scanned sources.
            let bytes = body.as_bytes();
            let mut s = 0;
            for (j, &b) in bytes.iter().enumerate() {
                if !(b.is_ascii_alphanumeric() || b == b'_') {
                    if b == b'(' && j > s {
                        let id = &body[s..j];
                        if fns.contains_key(id) && !seen.contains(id) {
                            todo.push(id.to_string());
                        }
                    }
                    s = j + 1;
                }
            }
        }
        assert!(seen.len() > 1 || d == "decide_present", "VACUOUS: {d} reached no helper");
    }
}

#[test]
fn a_recorded_regime_is_judged_by_the_soaks_predicate() {
    // A storm frame: a short COMPLETE reference (655 against a 4,627 ask), BLA off, and a counter
    // reading with rebases and no BLA skips. Recorded as a regime line, it enters the regime.
    let storm = RegimeFacts {
        frame: 358,
        t_ms: 22_600,
        view: 0,
        has_ref: true,
        ref_partial: false,
        ref_len: 655,
        gpu_iter: 4_627,
        bla_on: false,
        ctr_new: true,
        ctr_rebase: 11_492_892,
        ctr_bla_skip: 0,
        dispatched: true,
        chunked: true,
        fe_budget: 1_779_000_000,
    };
    let line = |f: RegimeFacts| serde_json::json!({"kind": "regime", "facts": f}).to_string();
    let rep = replay_lines(&line(storm));
    assert_eq!((rep.regime_lines, rep.regime_entered, rep.unreadable), (1, true, 0));
    assert!(rep.regime_line.as_deref().is_some_and(|l| l.starts_with("ENTERED")), "{:?}", rep.regime_line);
    // The controls: the shape without a storm reading, and a reference long enough for its ask.
    assert!(!replay_lines(&line(RegimeFacts { ctr_new: false, ..storm })).regime_entered);
    assert!(!replay_lines(&line(RegimeFacts { ref_len: 2_000, ..storm })).regime_entered);
    assert!(!replay_lines(&line(RegimeFacts { bla_on: true, ..storm })).regime_entered);
    // And it is judged by the soak's predicate itself, on the record it came from.
    let mut acc = crate::harness::soak::RegimeAcc::default();
    acc.add(&storm.record());
    assert!(acc.report().entered);
    assert_eq!(RegimeFacts::of(&storm.record()), storm, "the facts round-trip through the record");
}

#[test]
fn a_replay_catches_a_changed_decision() {
    // The control: the gate above can go red. A record whose decision is not what the inputs
    // decide is a mismatch, named by field.
    let i = MovingInputs { norm_hi: 5_000.0, motion_pass_steps_last: 200_000_000, ..moving() };
    let mut d = decide_moving(&i);
    let good = serde_json::json!({"kind": "decision", "frame": 7, "view": 0, "stage": "moving",
        "inputs": i, "decision": d}).to_string();
    let ok = replay_lines(&good);
    assert_eq!((ok.decisions, ok.mismatches, ok.moving), (1, 0, 1));
    d.visible_res *= 0.5;
    let bad = serde_json::json!({"kind": "decision", "frame": 7, "view": 0, "stage": "moving",
        "inputs": i, "decision": d}).to_string();
    let rep = replay_lines(&bad);
    assert_eq!(rep.mismatches, 1);
    assert!(rep.first[0].contains("visible_res"), "{}", rep.first[0]);
    // Another schema is refused, not compared.
    let other = format!("{{\"kind\":\"header\",\"schema\":{}}}\n{good}", DECIDE_SCHEMA + 1);
    assert!(replay_lines(&other).wrong_schema.is_some());
    // Too little to judge is never a pass.
    assert!(!ok.passed(REPLAY_MIN_DECISIONS));
}

#[test]
fn the_same_inputs_give_the_same_decision() {
    let i = moving();
    assert_eq!(decide_moving(&i), decide_moving(&i));
}

#[test]
fn a_settled_frame_is_native_and_touches_no_state() {
    let i = MovingInputs { interacting: false, ..moving() };
    let d = decide_moving(&i);
    assert_eq!((d.motion_scale, d.res_scale), (1.0, 1.0));
    assert_eq!((d.motion_res, d.motion_res_measured, d.visible_res), (i.motion_res, false, i.visible_res));
    assert_eq!(d.vis_sizing, [0.0; 3]);
    assert!(d.rate_cap.is_none() && !d.aimd_stepped);
}

#[test]
fn a_pin_frame_keeps_its_captured_geometry() {
    let d = decide_moving(&MovingInputs { pin_frame: true, ..moving() });
    assert_eq!((d.motion_scale, d.res_scale), (1.0, 1.0));
    assert!(!d.aimd_stepped, "a pin's passes do not step the AIMD");
}

#[test]
fn the_aimd_steps_only_after_a_real_frame() {
    let stepped = decide_moving(&moving());
    assert!(stepped.aimd_stepped && stepped.motion_res_measured);
    let held = decide_moving(&MovingInputs { prev_real: false, ..moving() });
    assert!(!held.aimd_stepped && !held.motion_res_measured);
    assert_eq!(held.motion_res, 0.6);
}

#[test]
fn the_ladder_sizes_a_moving_frame_to_reach_its_escapes() {
    // A pass budget that cannot reach a 5,000-iteration top over the whole panel drops the rung.
    let i = MovingInputs { norm_hi: 5_000.0, motion_pass_steps_last: 200_000_000, ..moving() };
    let d = decide_moving(&i);
    assert!(d.visible_res < 1.0, "rung {}", d.visible_res);
    assert!(d.res_scale <= d.visible_res);
    assert_eq!(d.vis_sizing[0], 5_000.0);
    // The complete walk's top is read only under MOTION_NEED_SOURCE=1.
    let other = decide_moving(&MovingInputs { esc_top: 50.0, ..i.clone() });
    assert_eq!(other, d, "source 0 ignores esc_top");
    let walk = decide_moving(&MovingInputs { esc_top: 50.0, motion_need_source: 1, ..i });
    assert_eq!(walk.vis_sizing[0], 50.0);
}

/// A settled view at 2^200 (zoom cap 2,000 + 200 × 256 = 53,200) under auto-iterations, with
/// the full 10M appetite, nothing climbed yet.
fn climb() -> IterInputs {
    IterInputs {
        interacting: false,
        auto_iter: true,
        eff_iter: crate::MAX_ITER_LIMIT,
        log2mag: 200.0,
        iter_cap: crate::MAX_ITER_LIMIT,
        reading: None,
        ref_len: 0,
        ref_escaped: false,
        recompute_in_flight: false,
        state: IterState {
            boost: 1.0,
            probe: None,
            plateau: false,
            stall: 0,
            stall_base: 1.0,
            exhausted: false,
            repicked: false,
            verdict: None,
            capped_frac: None,
            budget_measured: 0,
            budget_maxed: false,
        },
    }
}

/// A MAXITER reading: this capped fraction, measured by a pass armed at `armed` iterations.
fn capped(frac: f32, armed: u32) -> Option<u64> {
    Some(((frac.to_bits() as u64) << 32) | armed as u64)
}

/// The next frame of the same settled view, its reading measured at the budget the last one planned.
fn next(i: &IterInputs, d: &IterDecision, frac: f32) -> IterInputs {
    IterInputs { reading: capped(frac, d.planned), state: d.state, ..i.clone() }
}

#[test]
fn a_raise_that_helps_climbs_and_a_resolved_reading_is_the_verdict() {
    let i = IterInputs { reading: capped(0.5, 53_200), ..climb() };
    let d = decide_iter(&i);
    assert_eq!(d.budget_now, 53_200);
    assert_eq!(d.events, vec![IterEvent::Raised { frac: 0.5, from: 1.0, to: 1.6, flat: None }]);
    assert_eq!((d.state.probe, d.state.capped_frac, d.state.budget_measured), (Some((1.0, 0.5)), Some(0.5), 53_200));
    assert_eq!(d.state.verdict, None, "a raise is no verdict");
    assert_eq!((d.planned, d.gpu_iter), (85_120, 85_120));
    // Resolved at the raised budget: the boost stays, and that budget is the verdict.
    let d2 = decide_iter(&next(&i, &d, 0.0001));
    assert!(d2.events.is_empty());
    assert_eq!(d2.state.boost, 1.6);
    assert_eq!(d2.state.verdict, Some(85_120));
}

#[test]
fn three_fruitless_raises_on_a_partly_capped_frame_are_interior() {
    let mut i = IterInputs { reading: capped(0.5, 53_200), ..climb() };
    let mut d = decide_iter(&i);
    let mut steps = vec![];
    for _ in 0..3 {
        i = next(&i, &d, 0.5);
        d = decide_iter(&i);
        steps.extend(d.events.iter().copied());
    }
    let flats: Vec<_> = steps
        .iter()
        .map(|e| match e {
            IterEvent::Raised { flat, .. } => *flat,
            _ => None,
        })
        .collect();
    assert_eq!(flats, vec![Some(1), Some(2), None]);
    assert_eq!(steps[2], IterEvent::Plateau { to: 1.0 });
    assert!(d.state.plateau);
    assert_eq!(d.state.boost, 1.0, "back to where the fruitless run began");
    // A latched plateau stops the climb: the same reading again changes nothing.
    let after = decide_iter(&next(&i, &d, 0.5));
    assert!(after.events.is_empty());
    assert_eq!(after.state.boost, 1.0);
}

#[test]
fn a_fully_capped_frame_keeps_climbing_through_flat_steps() {
    // 100% capped looks the same at every budget short of the need, so flat steps there prove
    // nothing (the 6.5e94× view needed ~121×): no plateau, the climb goes on in 2.5× steps.
    let mut i = IterInputs { reading: capped(1.0, 53_200), ..climb() };
    let mut d = decide_iter(&i);
    for _ in 0..4 {
        i = next(&i, &d, 1.0);
        d = decide_iter(&i);
    }
    assert!(!d.state.plateau);
    assert_eq!(d.state.boost, 2.5f64.powi(5));
}

#[test]
fn motion_ends_a_fruitless_run_where_it_began() {
    let i = IterInputs {
        interacting: true,
        reading: capped(0.5, 218_009),
        state: IterState {
            boost: 4.096,
            probe: Some((2.56, 0.5)),
            stall: 2,
            stall_base: 1.0,
            verdict: Some(53_200),
            capped_frac: Some(0.5),
            ..climb().state
        },
        ..climb()
    };
    let d = decide_iter(&i);
    assert_eq!(d.events, vec![IterEvent::FlatRunEnded { stall: 2, from: 4.096, to: 1.0 }]);
    assert_eq!((d.state.boost, d.state.probe, d.state.stall), (1.0, None, 0));
    assert_eq!((d.state.verdict, d.state.capped_frac), (None, None), "a moving frame judges nothing");
    // A run that had not stalled keeps its boost through motion.
    let kept = decide_iter(&IterInputs { state: IterState { stall: 0, ..i.state }, ..i.clone() });
    assert_eq!(kept.state.boost, 4.096);
}

#[test]
fn the_seed_needs_an_orbit_that_escaped() {
    let i = IterInputs { ref_len: 20 * 53_200, ref_escaped: true, ..climb() };
    let d = decide_iter(&i);
    assert_eq!(d.events, vec![IterEvent::Seeded { from: 1.0, to: 20.0, ref_len: 20 * 53_200 }]);
    assert_eq!((d.budget_now, d.planned), (20 * 53_200, 20 * 53_200));
    // An orbit that stopped at the length we asked for measures the ask, not the location.
    assert!(decide_iter(&IterInputs { ref_escaped: false, ..i.clone() }).events.is_empty());
    // Nor past a latched plateau, nor while moving, nor under an explicit count.
    let plateau = IterState { plateau: true, ..i.state };
    assert!(decide_iter(&IterInputs { state: plateau, ..i.clone() }).events.is_empty());
    assert!(decide_iter(&IterInputs { interacting: true, ..i.clone() }).events.is_empty());
    let explicit = decide_iter(&IterInputs { auto_iter: false, eff_iter: 70_000, ..i });
    assert!(explicit.events.is_empty());
    assert_eq!(explicit.planned, 70_000, "an explicit count is honored verbatim");
}

#[test]
fn a_reading_measured_at_another_budget_is_discarded() {
    // The readback lands frames late: a pre-raise "still capped" must not read as "the raise
    // did not help".
    let i = IterInputs { reading: capped(1.0, 33_250), ..climb() };
    let d = decide_iter(&i);
    assert!(d.reached_ask && d.stale);
    assert!(d.events.is_empty());
    assert_eq!((d.state.capped_frac, d.state.verdict), (None, None));
}

#[test]
fn all_capped_at_the_full_appetite_repicks_once_then_reverts() {
    // The appetite (53,200) binds at boost 2, and every pixel is still capped there.
    let i = IterInputs {
        eff_iter: 53_200,
        reading: capped(1.0, 53_200),
        state: IterState { boost: 2.0, ..climb().state },
        ..climb()
    };
    let d = decide_iter(&i);
    assert!(d.repick && d.state.repicked);
    assert_eq!(d.events, vec![IterEvent::Repick { frac: 1.0, budget: 53_200 }]);
    assert_eq!(d.state.boost, 2.0, "the boost stays at the appetite while the re-pick builds");
    // Still in flight: wait, decide nothing.
    let wait = decide_iter(&IterInputs { recompute_in_flight: true, ..next(&i, &d, 1.0) });
    assert!(!wait.repick && wait.events.is_empty());
    assert_eq!(wait.state.boost, 2.0);
    // Landed and still all-capped: interior; the cheap budget paints the same flat frame.
    let done = decide_iter(&next(&i, &wait, 1.0));
    assert_eq!(done.events, vec![IterEvent::Exhausted { frac: 1.0, budget: 53_200, from: 2.0 }]);
    assert!(done.state.plateau && done.state.exhausted && !done.repick);
    assert_eq!(done.state.boost, 1.0);
}

#[test]
fn a_recorded_climb_round_trips() {
    let i = IterInputs { reading: capped(0.37, 53_200), ref_len: 9_999, ..climb() };
    let d = decide_iter(&i);
    let line = serde_json::json!({"kind": "decision", "frame": 1, "view": 0, "stage": "iter",
        "inputs": i, "decision": d}).to_string();
    let rep = replay_lines(&line);
    assert_eq!((rep.decisions, rep.mismatches, rep.unreadable), (1, 0, 0));
}

/// A settled view whose budget has not converged, nothing else dispatching, the last real
/// dispatch 10 frames ago, the bootstrap budget (4e8) in force, and a frame of 8e8 nominal steps.
/// A settled prefer-detail view whose chunked walk composes this frame, nothing held yet.
fn composing() -> PresentInputs {
    PresentInputs {
        direct: false,
        chunk_over: true,
        chunk_range: Some([0, 4_096]),
        probe_fired: false,
        tile_work: false,
        grid_composing: false,
        res_scale: 1.0,
        interacting: false,
        offscreen: false,
        will_reproject: false,
        key_changed: false,
        gpu_iter: 50_000,
        ss: 1,
        spx: 1_000_000,
        prefer_detail: true,
        tour_playing: false,
        aa: 1,
        hold_active: false,
        pin_active: false,
        chunk_dirty: false,
        live_verified: true,
        aa_unmeasured: false,
        frame: 100,
        await_map: false,
        tiles_live: false,
    }
}

#[test]
fn tiles_land_on_screen_over_a_mosaic_and_under_a_sharp_picture() {
    // The maintainer's start-up view, 2026-12-25: 1544 px wide, a held picture 36 px across, short grids
    // of 36 and 144 px before the last one.
    assert!(tiles_show_live(Some(36), 36, 144));
    assert!(tiles_show_live(Some(36), 144, 1544));
    // Shown live, no snapshot is up; the answer must not change for that in mid-grid.
    assert!(tiles_show_live(None, 36, 144) && tiles_show_live(None, 144, 1544));
    // ⭐The maintainer's window made full screen, the same day: 76 px held over 75, for 2,240 tiles.
    assert!(tiles_show_live(Some(76), 75, 3492));
    // A held picture a little sharper than what the grid draws over: the tiles gain 7 times over.
    assert!(tiles_show_live(Some(233), 195, 1614));
    // The finished picture of the view before, at the grid's own size or half of it: held, for the
    // screen between the tiles would get far coarser than the tiles are sharper.
    assert!(!tiles_show_live(Some(1544), 50, 1544));
    assert!(!tiles_show_live(Some(1455), 75, 3492));
    // The two sides of that line, at 4 times each.
    assert!(tiles_show_live(Some(400), 100, 1600) && !tiles_show_live(Some(401), 100, 1600));
    // A finished picture getting its next supersampling stage, or a little more resolution: held.
    assert!(!tiles_show_live(None, 1544, 1544) && !tiles_show_live(Some(1360), 1360, 1614));
    // At exactly half, live; past it, held.
    assert!(tiles_show_live(Some(800), 800, 1600) && !tiles_show_live(Some(801), 801, 1600));

    let grid = PresentInputs { chunk_over: false, chunk_range: None, tile_work: true, grid_composing: true, ..composing() };
    for hold_active in [false, true] {
        let d = decide_present(&PresentInputs { hold_active, ..grid.clone() });
        assert!(d.display_hold && d.hold_active, "{d:?}");
        let d = decide_present(&PresentInputs { hold_active, tiles_live: true, ..grid.clone() });
        assert!(!d.display_hold && !d.hold_copy && !d.hold_active, "{d:?}");
    }
}

#[test]
fn a_held_jump_picture_waits_for_the_new_views_palette_window() {
    // A 100× click: the held picture's compose has just finished (`[ask, ask]`). Revealed now, the
    // new picture is drawn under the OLD view's window — one pale color (2026-10-31). Waiting, the
    // held picture stays up, and no new snapshot is taken over the finished compose.
    let done = PresentInputs { chunk_range: Some([50_000, 50_000]), hold_active: true, ..composing() };
    let d = decide_present(&PresentInputs { await_map: true, ..done.clone() });
    assert!(d.display_hold && d.hold_active && d.awaiting_map, "{d:?}");
    assert!(!d.hold_copy && !d.pin_gate);
    // The window adopted (or the wait over): revealed.
    let d = decide_present(&done);
    assert!(!d.display_hold && !d.awaiting_map);
    // It only keeps a hold that is up — it never starts one…
    let d = decide_present(&PresentInputs { await_map: true, hold_active: false, ..done.clone() });
    assert!(!d.display_hold && !d.awaiting_map && !d.hold_copy);
    // …and a moving view is never gated by it.
    let d = decide_present(&PresentInputs { await_map: true, interacting: true, ..done.clone() });
    assert!(!d.awaiting_map && !d.display_hold);
    // While the compose still runs, the wait adds nothing.
    let d = decide_present(&PresentInputs { await_map: true, hold_active: true, ..composing() });
    assert!(d.display_hold && !d.awaiting_map);
}

#[test]
fn a_settled_compose_snapshots_a_verified_texture() {
    let d = decide_present(&composing());
    assert!(d.display_hold && !d.pin_gate);
    assert!(d.hold_copy);
    assert_eq!(d.hold_verified, Some(true));
}

#[test]
fn a_direct_views_chunked_walk_holds_but_its_tiles_show_live() {
    // The climb raising the ask on a settled direct view restarts its walk; shown from its first
    // pass, the screen was empty for a frame. The walk holds, as a perturbation view's does…
    let d = decide_present(&PresentInputs { direct: true, prefer_detail: false, ..composing() });
    assert!(d.display_hold && d.hold_copy && !d.pin_gate);
    // …while a direct view's prefer-detail tiles keep their live, sharpening display.
    let tiles = PresentInputs {
        direct: true,
        chunk_over: false,
        chunk_range: None,
        tile_work: true,
        ..composing()
    };
    let d = decide_present(&tiles);
    assert!(!d.display_hold && !d.hold_copy);
    // …and a walk that finished (`[iter, iter]`) composes nothing, so the frame reveals whole.
    let done = decide_present(&PresentInputs { direct: true, chunk_range: Some([50_000, 50_000]), ..composing() });
    assert!(!done.display_hold);
}

#[test]
fn a_settled_compose_never_snapshots_an_unverified_texture() {
    // U42: it took the snapshot of whatever the texture held and served it for the whole
    // compose. Now it takes none — the display shows the compose live — and says nothing new
    // about the hold (the frame that dropped the last one already called it unverified).
    let d = decide_present(&PresentInputs { live_verified: false, ..composing() });
    assert!(d.display_hold && !d.pin_gate, "still gated: the GPU shows live for want of a snapshot");
    assert!(!d.hold_copy);
    assert_eq!(d.hold_verified, None);
    assert!(d.hold_active, "and not retaken mid-compose, over the composing texture");
    // …and a compose already under way keeps the snapshot it took, verified or not.
    let d = decide_present(&PresentInputs { live_verified: false, hold_active: true, ..composing() });
    assert!(!d.hold_copy && d.display_hold);
}

fn probe() -> ProbeInputs {
    ProbeInputs {
        interacting: false,
        offscreen: false,
        will_reproject: false,
        tour_playing: false,
        key_changed: false,
        tile: false,
        chunk_range: None,
        budget_ok: false,
        frame: 100,
        dispatch_frame: 90,
        spx: 1000 * 800,
        ss: 1,
        gpu_iter: 1000,
        fe_budget: 0,
        bootstrap_steps: 400_000_000,
        explicit_dispatch_cap: crate::tunables::EXPLICIT_DISPATCH_CAP_DEFAULT,
        tdr_min_steps: crate::tunables::TDR_MIN_STEPS_DEFAULT,
        tdr_steps_ceil: crate::tunables::TDR_STEPS_CEIL_DEFAULT,
    }
}

#[test]
fn the_probe_re_measures_an_unconverged_idle_view() {
    let d = decide_probe(&probe());
    assert!(d.fired);
    assert_eq!(d.steps, 800_000_000, "the forced pass's nominal steps, for its measurement");
    // Anything else dispatching this frame, any motion, or a converged budget: no probe.
    for (what, i) in [
        ("moving", ProbeInputs { interacting: true, ..probe() }),
        ("a changed key", ProbeInputs { key_changed: true, ..probe() }),
        ("a settle tile", ProbeInputs { tile: true, ..probe() }),
        ("a chunk range", ProbeInputs { chunk_range: Some([0, 256]), ..probe() }),
        ("a converged budget", ProbeInputs { budget_ok: true, ..probe() }),
        ("a reprojection", ProbeInputs { will_reproject: true, ..probe() }),
        ("offscreen", ProbeInputs { offscreen: true, ..probe() }),
        ("a playing tour", ProbeInputs { tour_playing: true, ..probe() }),
    ] {
        assert_eq!(decide_probe(&i), ProbeDecision { fired: false, steps: 0 }, "{what}");
    }
}

#[test]
fn the_probe_is_paced_three_frames_apart() {
    assert!(!decide_probe(&ProbeInputs { dispatch_frame: 98, ..probe() }).fired);
    assert!(decide_probe(&ProbeInputs { dispatch_frame: 97, ..probe() }).fired);
}

#[test]
fn the_probe_fires_only_for_a_reading_the_pricing_rule_keeps() {
    // The boundary is `PRICE_REPRESENTATIVE_FRAC` of the budget, read from the constant (the
    // rule that discards a reading and the rule that spends a dispatch on one cannot split).
    let at = (400_000_000f64 * super::super::PRICE_REPRESENTATIVE_FRAC).ceil() as u64;
    let spx = at / 1000;
    assert_eq!(spx * 1000, at, "the boundary lands on a whole pixel count");
    assert!(decide_probe(&ProbeInputs { spx, ..probe() }).fired);
    assert!(!decide_probe(&ProbeInputs { spx: spx - 1, ..probe() }).fired);
}

#[test]
fn the_probe_stops_at_the_explicit_dispatch_ceiling() {
    // A measured budget at the ceiling: the next ×1.5 step was the lethal one (beta.48).
    let cap = crate::tunables::EXPLICIT_DISPATCH_CAP_DEFAULT;
    let big = ProbeInputs { fe_budget: cap, spx: cap / 1000, ..probe() };
    assert!(!decide_probe(&big).fired);
    assert!(decide_probe(&ProbeInputs { fe_budget: cap - 1, ..big.clone() }).fired);
    // The budget is clamped to the tunable bounds first, and those are inputs.
    assert!(!decide_probe(&ProbeInputs { fe_budget: cap - 1, tdr_min_steps: cap, ..big }).fired);
}

/// A settled chunk walk on a 1000×800 panel at ss 1, a measured budget, stock tunables, and one
/// 1,024-iteration pass in band 3 in flight for 50 ms.
fn walk() -> WalkPriceInputs {
    let c = crate::tunables::cost();
    WalkPriceInputs {
        interacting: false,
        pin_frame: false,
        auto_iter: true,
        spx: 1000 * 800,
        ss: 1,
        tdr_steps: 4_000_000_000,
        gpu_iter: 100_000,
        budget_measured: true,
        worst_rate: Some(2.0e7),
        motion_rate: 2.0e7,
        frame_rate: 0.0,
        last_dt_ms: 16.7,
        frame_period_ms: 16.7,
        present_throttle: 0,
        frame: 500,
        pin_pass_gpu_ms: -1.0,
        pin_pass_frame: 0,
        pin_inflight: 0,
        pin_done_at: 0,
        pin_dispatch_at: 0,
        late_readings: Vec::new(),
        pin_inflight_max: 1,
        value_px: 0,
        no_timestamps: false,
        growth_in_work: false,
        knee_px: 0,
        pin_growth_lane: false,
        span_priced: false,
        orbit_len: 0,
        walk_done: None,
        inflight_lo: 0,
        inflight_px: 0,
        onset_start: 0,
        ledger: WalkLedger {
            inflight: Some((1024, 3, 50.0, false)),
            bands: [0; crate::tunables::CHUNK_BANDS],
            pass_dt: 0.0,
            motion_step_last: 0,
            motion_work_last: 0,
            late: [None; LATE_MAX],
            band_ms: [0.0; crate::tunables::CHUNK_BANDS],
            band_ms_iters: [0; crate::tunables::CHUNK_BANDS],
            band_ms_len: [0; crate::tunables::CHUNK_BANDS],
            band_ms_px: [0; crate::tunables::CHUNK_BANDS],
            late_px: [0; LATE_MAX],
            late_value_px: [0; LATE_MAX],
            onset_work: 0,
            band_px: [0; crate::tunables::CHUNK_BANDS],
            step_cap_last: 0,
            step_wall_last: 0.0,
        },
        tdr_budget_ms: c.tdr_budget_ms,
        tdr_explicit_budget_ms: c.tdr_explicit_budget_ms,
        tdr_lethal_ms: c.tdr_lethal_ms,
        tdr_bootstrap_steps: c.tdr_bootstrap_steps,
        admission: c.admission,
        pass_fixed_ms: crate::tunables::PASS_FIXED_MS_DEFAULT,
    }
}

#[test]
fn a_quick_frame_prices_the_pass_in_flight() {
    // The rule before `WALK_SERIALIZE` (and every recording made before it, `walk_done: None`): a
    // quick present was taken as proof the queue drained, and the pass priced at the wall it
    // accumulated (50 + this frame's 16.7 ms), its band earning a license, the next released.
    let d = decide_walk_price(&walk());
    assert_eq!(d.ledger.inflight, None);
    assert!((d.ledger.pass_dt - 66.7).abs() < 1e-9, "{}", d.ledger.pass_dt);
    assert_eq!(d.ledger.bands[3], 2048, "well under half the target: the fast lane doubles the license");
    assert!(d.events.is_empty() && d.retreat.is_none());
    assert_eq!(d.ledger.onset_work, 0, "nothing earned past an onset");
}

/// The settled pass of `walk()` over all 800,000 pixels, released (or not) by its completion, in an
/// escape-onset region from 850, at 1,024 where it started.
fn completed(done: bool) -> WalkPriceInputs {
    WalkPriceInputs { walk_done: Some(done), inflight_lo: 1024, inflight_px: 800_000, onset_start: 850, ..walk() }
}

#[test]
fn a_settled_pass_waits_for_its_completion_not_a_quick_frame() {
    // The 2^704 view (2026-10-20): the frame after a pass read ~10 ms while the pass was still in
    // the queue, and four of them stacked. Not complete: it stays in flight, its wall growing.
    let d = decide_walk_price(&completed(false));
    let (size, band, acc, shed) = d.ledger.inflight.expect("still in flight");
    assert_eq!((size, band, shed), (1024, 3, false));
    assert!((acc - 66.7).abs() < 1e-9, "{acc}");
    assert_eq!((d.ledger.bands[3], d.ledger.onset_work), (0, 0), "nothing priced");
    // Complete: priced at all the wall it accumulated, and released.
    let e = decide_walk_price(&WalkPriceInputs { ledger: d.ledger, last_dt_ms: 300.0, ..completed(true) });
    assert_eq!(e.ledger.inflight, None);
    assert!((e.ledger.pass_dt - 366.7).abs() < 1e-9, "{}", e.ledger.pass_dt);
    assert_eq!(e.ledger.bands[3], 1024 + 256, "near the target: the license grows by a quarter");
}

#[test]
fn a_completed_pass_past_the_onset_earns_the_onset_licence_in_work() {
    // Cheap (66.7 ms against 400): the onset license takes the fast lane with its band's, as work.
    let d = decide_walk_price(&completed(true));
    assert_eq!((d.ledger.bands[3], d.ledger.onset_work), (2048, 2048 * 800_000));
    // 150 ms: under half the 400 ms target, the band's license doubles; the onset region's, priced
    // against half the target (`WALK_ONSET_TARGET_SHARE`: its cost still varies ~2× inside it),
    // grows by a quarter.
    let mid = WalkLedger { inflight: Some((1024, 3, 133.3, false)), ..walk().ledger };
    let m = decide_walk_price(&WalkPriceInputs { ledger: mid, ..completed(true) });
    assert_eq!((m.ledger.bands[3], m.ledger.onset_work), (2048, 1280 * 800_000));
    // A cliff (900 ms): both are quartered.
    let led = WalkLedger { inflight: Some((1024, 3, 883.3, false)), ..d.ledger };
    let e = decide_walk_price(&WalkPriceInputs { ledger: led, ..completed(true) });
    assert_eq!((e.ledger.bands[3], e.ledger.onset_work), (256, 256 * 800_000));
    // In the tail a few pixels run, and a cheap pass there carries many iterations. At the 2^704
    // view a tail pixel-iteration cost ~28x a cliff one (0.12 against 0.0042 ms per iteration per
    // million pixels), so the cliff's license is the larger work: 12,000 iterations over all
    // 800,000 pixels, against a cheap tail pass of 20,000 over 100,000 (doubled, 4e9). It raises
    // nothing. In iterations the tail would have taken it to 40,000 — and the next sample's first
    // dear pass with it.
    let tail = WalkLedger { inflight: Some((20_000, 11, 50.0, false)), onset_work: 12_000 * 800_000, ..e.ledger };
    let t = decide_walk_price(&WalkPriceInputs { inflight_lo: 270_000, inflight_px: 100_000, ledger: tail, ..completed(true) });
    assert_eq!(t.ledger.onset_work, 12_000 * 800_000);
    // A pass that started short of the region (at 800 < 850) earns its band only.
    let f = decide_walk_price(&WalkPriceInputs { inflight_lo: 800, ..completed(true) });
    assert_eq!((f.ledger.bands[3], f.ledger.onset_work), (2048, 0));
    // No onset known (or `WALK_ONSET` 0), its pixels unknown, or a quick frame's price: nothing.
    for i in [
        WalkPriceInputs { onset_start: 0, ..completed(true) },
        WalkPriceInputs { inflight_px: 0, ..completed(true) },
        WalkPriceInputs { walk_done: None, ..completed(true) },
    ] {
        assert_eq!(decide_walk_price(&i).ledger.onset_work, 0);
    }
}

#[test]
fn a_settled_price_remembers_the_pixels_its_band_licence_was_earned_over() {
    let d = decide_walk_price(&completed(true));
    assert_eq!((d.ledger.bands[3], d.ledger.band_px[3]), (2048, 800_000));
    // A quick frame's price (`walk_done: None`) does not know them.
    let e = decide_walk_price(&WalkPriceInputs { walk_done: None, ..completed(true) });
    assert_eq!(e.ledger.band_px[3], 0);
    // A pin's price over a band forgets them: its pixels are not a settled pass's.
    let mut px = [0; crate::tunables::CHUNK_BANDS];
    px[0] = 800_000;
    let p = decide_walk_price(&WalkPriceInputs {
        ledger: WalkLedger { band_px: px, ..released_pin_pass().ledger },
        no_timestamps: true,
        ..released_pin_pass()
    });
    assert_eq!(p.ledger.band_px[0], 0);
}

#[test]
fn the_lethal_shed_sheds_the_onset_licence_with_the_bands() {
    let led = WalkLedger {
        inflight: Some((1024, 3, 950.0, false)),
        bands: [4096; crate::tunables::CHUNK_BANDS],
        onset_work: 8192 * 800_000,
        ..walk().ledger
    };
    let d = decide_walk_price(&WalkPriceInputs { ledger: led, ..completed(false) });
    assert!(matches!(d.events[..], [WalkPriceEvent::LethalShed { .. }]), "{:?}", d.events);
    assert_eq!((d.ledger.bands, d.ledger.onset_work), ([0; crate::tunables::CHUNK_BANDS], 0));
}

#[test]
fn a_walk_recorded_before_completion_pricing_replays_as_recorded() {
    // A recording made before `walk_done`, the window and the onset: none of their keys.
    let i = walk();
    let mut v: serde_json::Value = serde_json::to_value(&i).unwrap();
    let o = v.as_object_mut().unwrap();
    for k in ["walk_done", "inflight_lo", "inflight_px", "onset_start"] {
        assert!(o.remove(k).is_some(), "{k} is recorded");
    }
    assert!(o["ledger"].get("onset_work").is_none(), "an unvisited onset license is left out");
    let back: WalkPriceInputs = serde_json::from_value(v).unwrap();
    assert_eq!(back, i);
    assert_eq!(decide_walk_price(&back), decide_walk_price(&i));
    let j = dispatch();
    let mut v: serde_json::Value = serde_json::to_value(&j).unwrap();
    let o = v.as_object_mut().unwrap();
    o.remove("onset_start");
    o.remove("onset_work");
    assert!(o["state"].get("inflight_lo").is_none() && o["state"].get("inflight_px").is_none(), "a zero is left out");
    let back: WalkDispatchInputs = serde_json::from_value(v).unwrap();
    assert_eq!(decide_walk_dispatch(&back), decide_walk_dispatch(&j));
    // …and with no onset known the dispatch leaves it out of its decision too.
    let d = serde_json::to_value(decide_walk_dispatch(&j)).unwrap();
    assert!(d["state"].get("inflight_lo").is_none() && d["state"].get("inflight_px").is_none());
}

/// The RTX 3080 trace at 1x on the (49,3) spiral (2026-10-14): a 545-iteration pin opening
/// dispatched at frame 498, its completion seen at 500 (35 ms of wall at 17.5 ms frames, so the
/// stand-in reads 0.0), its reading (12.5 ms) landing at 501.
fn released_pin_pass() -> WalkPriceInputs {
    WalkPriceInputs {
        interacting: true,
        pin_frame: true,
        frame: 500,
        frame_period_ms: 17.5,
        pin_pass_frame: 498,
        pin_inflight: 0,
        pin_dispatch_at: 1_000_000,
        pin_done_at: 1_035_000,
        ledger: WalkLedger { inflight: Some((545, 0, 6.7, false)), ..walk().ledger },
        ..walk()
    }
}

#[test]
fn a_pin_pass_released_before_its_reading_is_priced_by_that_reading() {
    let d = decide_walk_price(&released_pin_pass());
    assert_eq!(d.ledger.inflight, None, "released at its completion");
    assert_eq!(d.ledger.bands[0], 0, "not priced by a stand-in floored to 0.0");
    assert_eq!(d.ledger.late[0], Some((545, 0, 498, 0.0)));
    assert!(matches!(d.events[..], [WalkPriceEvent::PinDeferred { size: 545, .. }]), "{:?}", d.events);
    // The reading lands: 12.5 ms against the 20 ms target holds the license near the pass
    // (×1.25), where the stand-in took the ×16 lane to 8,720.
    let next = WalkPriceInputs { frame: 501, late_readings: vec![(498, 12.5)], ledger: d.ledger, ..released_pin_pass() };
    let e = decide_walk_price(&WalkPriceInputs { ledger: WalkLedger { inflight: None, ..next.ledger }, ..next });
    assert_eq!(e.ledger.bands[0], 545 + 545 / 4);
    assert_eq!(e.ledger.late, [None; LATE_MAX]);
    assert!((e.ledger.pass_dt - 12.5).abs() < 1e-9);
}

/// A VALUE refresh's pass remembers its pixels with the licenses it earns (`band_px`), whether its
/// price is fed at once or parked and fed in the first frame of the walk that follows; an ordinary
/// pin's does not. Unremembered, the walk at rest after a stage 3 stop took the refresh's licenses,
/// earned at a quarter of its pixels, over all of them: a 132.9 ms pass (step 4 case 2, RTX 3080,
/// 2026-12-05).
#[test]
fn a_value_refreshs_licenses_hold_at_its_own_pixels() {
    // Its reading in hand: priced at once.
    let at_once = |value_px| decide_walk_price(&WalkPriceInputs { pin_pass_gpu_ms: 12.5, value_px, ..released_pin_pass() });
    let v = at_once(200_000);
    assert_eq!((v.ledger.bands[0], v.ledger.late), (545 + 545 / 4, [None; LATE_MAX]), "priced at once");
    assert_eq!(v.ledger.band_px[0], 200_000);
    assert_eq!(at_once(0).ledger.band_px[0], 0, "an ordinary pin's pixels are not remembered");
    // Parked for its reading, which lands in the first frame of the walk at rest.
    let d = decide_walk_price(&WalkPriceInputs { value_px: 200_000, ..released_pin_pass() });
    assert_eq!((d.ledger.late[0].map(|l| l.0), d.ledger.late_value_px[0]), (Some(545), 200_000));
    let rest = WalkPriceInputs {
        interacting: false,
        pin_frame: false,
        value_px: 0,
        frame: 501,
        late_readings: vec![(498, 12.5)],
        ledger: WalkLedger { inflight: None, ..d.ledger },
        ..released_pin_pass()
    };
    let e = decide_walk_price(&rest);
    assert_eq!((e.ledger.bands[0], e.ledger.band_px[0]), (545 + 545 / 4, 200_000), "at its own pixels");
    assert_eq!(e.ledger.late_value_px, [0; LATE_MAX], "the slot empties with its price");
}

#[test]
fn without_timestamps_the_stand_in_is_the_price_at_once() {
    let d = decide_walk_price(&WalkPriceInputs { no_timestamps: true, ..released_pin_pass() });
    assert_eq!(d.ledger.late, [None; LATE_MAX]);
    assert_eq!(d.ledger.bands[0], 545 * 16, "the completion stand-in is all such a device has");
}

#[test]
fn a_spanned_pin_pass_charges_its_whole_price_to_every_band_it_ran_in() {
    // Bands 1–5 in one pass (7,936 iterations), its reading in: each band is fed its own iterations
    // at the pass's whole price. 2 ms against the 20 ms target is the ×5 lane.
    let span = crate::render::span_band_code(1, 5);
    let pass = |gpu_ms, bands| WalkPriceInputs {
        pin_pass_gpu_ms: gpu_ms,
        ledger: WalkLedger { inflight: Some((7_936, span, 0.0, false)), bands, ..released_pin_pass().ledger },
        ..released_pin_pass()
    };
    let d = decide_walk_price(&pass(2.0, [0; crate::tunables::CHUNK_BANDS]));
    assert_eq!(d.ledger.inflight, None);
    assert_eq!(d.ledger.bands[1..=5], [1_280, 2_560, 5_120, 10_240, 20_480]);
    assert_eq!((d.ledger.bands[0], d.ledger.bands[6]), (0, 0), "no band it did not run in");
    assert!(matches!(d.events[..], [WalkPriceEvent::PinPriced { size: 7_936, .. }]), "{:?}", d.events);
    // Over the target (30 ms): every band it may have come from drifts down to half its own share.
    let mut grown = [0; crate::tunables::CHUNK_BANDS];
    grown[1..=5].copy_from_slice(&[4_096, 8_192, 16_384, 32_768, 65_536]);
    let e = decide_walk_price(&pass(30.0, grown));
    assert_eq!(e.ledger.bands[1..=5], [128, 256, 512, 1_024, 2_048]);
}

#[test]
fn a_pin_pass_spans_priced_bands_only_when_asked() {
    // A pin at band 1's edge, the growth limiter at 512, the cheap bands priced at 16× their width
    // and band 6 at 10,240 (`pin_span_tests`): the pass runs to band 6's edge.
    let mut bands = [0; crate::tunables::CHUNK_BANDS];
    bands[1..=6].copy_from_slice(&[4_096, 8_192, 16_384, 32_768, 65_536, 10_240]);
    let i = WalkDispatchInputs {
        pin_frame: true,
        interacting: true,
        cur: 256,
        walk_end: 42_237,
        gpu_iter: 42_237,
        budget_step: 512,
        pass_steps: 20_000_000_000,
        bands,
        pin_span_share: 1.0,
        ..dispatch()
    };
    let d = decide_walk_dispatch(&i);
    assert_eq!(d.chunk_range, Some([256, 8_192]));
    assert_eq!(d.state.inflight, Some((7_936, crate::render::span_band_code(1, 5), 0.0, false)));
    assert_eq!(d.state.pin_pass_steps, 800_000 * 7_936);
    // Off (and every recording made before it): the pass stops at its band's end.
    let off = decide_walk_dispatch(&WalkDispatchInputs { pin_span_share: 0.0, ..i.clone() });
    assert_eq!((off.chunk_range, off.state.inflight), (Some([256, 512]), Some((256, 1, 0.0, false))));
    // The rate model's pass size bounds it: 4e9 steps over 800,000 px is 5,000 iterations.
    let small = decide_walk_dispatch(&WalkDispatchInputs { pass_steps: 4_000_000_000, ..i });
    assert_eq!(small.chunk_range, Some([256, 4_096]));
}

#[test]
fn a_reading_that_never_comes_leaves_the_stand_in_standing() {
    let d = decide_walk_price(&released_pin_pass());
    let wait = crate::tunables::PIN_PRICE_WAIT_FRAMES;
    let quiet = |frame| WalkPriceInputs {
        frame,
        ledger: WalkLedger { inflight: None, ..d.ledger },
        ..released_pin_pass()
    };
    assert_eq!(decide_walk_price(&quiet(498 + wait - 1)).ledger.late, d.ledger.late, "still waiting");
    let e = decide_walk_price(&quiet(498 + wait));
    assert_eq!(e.ledger.late, [None; LATE_MAX]);
    assert_eq!(e.ledger.bands[0], 545 * 16);
}

#[test]
fn at_two_in_flight_every_pass_is_priced_by_its_own_reading() {
    // The RTX 3080 motiontest at two in flight priced 26 pin passes across 70 pins: each new
    // pass rewrote the in-flight record of the one before it. Frame 499: the pass sent at 498 is
    // still running (one completion owed), and the next goes out now.
    let i = WalkPriceInputs { frame: 499, pin_inflight: 1, pin_inflight_max: 2, ..released_pin_pass() };
    let d = decide_walk_price(&i);
    assert_eq!(d.ledger.inflight, None, "parked, not rewritten");
    assert_eq!(d.ledger.late[0], Some((545, 0, 498, -1.0)));
    // Its own reading lands two frames later and prices it.
    let e = decide_walk_price(&WalkPriceInputs { frame: 501, late_readings: vec![(498, 12.5)], ledger: d.ledger, ..i.clone() });
    assert_eq!(e.ledger.late, [None; LATE_MAX]);
    assert_eq!(e.ledger.bands[0], 545 + 545 / 4);
    // One that never gets a reading, and has no stand-in, goes unpriced after twice the wait.
    let wait = crate::tunables::PIN_PRICE_WAIT_FRAMES;
    let quiet = WalkPriceInputs { frame: 498 + 2 * wait, ledger: d.ledger, ..i.clone() };
    let f = decide_walk_price(&quiet);
    assert_eq!(f.ledger.late, [None; LATE_MAX]);
    assert_eq!(f.ledger.bands[0], 0);
    assert!(f.events.iter().any(|e| matches!(e, WalkPriceEvent::PinUnpriced { size: 545, .. })));
    // At one in flight the same frame holds the pass unpriced, as before.
    let g = decide_walk_price(&WalkPriceInputs { pin_inflight_max: 1, ..i.clone() });
    assert_eq!(g.ledger.inflight.map(|p| p.0), Some(545));
    assert_eq!(g.ledger.late, [None; LATE_MAX]);
}

#[test]
fn the_frame_rate_bounds_a_whole_moving_frame_but_not_a_pin() {
    // The RX 6800 XT's frame: 905×519 against a 13,761-iteration ask, motion_rate inflated by pin
    // readings (1.7e10 steps/ms) against whole moving frames' 6.2e7 (counted at the knee).
    let moving = WalkPriceInputs {
        interacting: true,
        spx: 905 * 519,
        gpu_iter: 13_761,
        tdr_steps: 6_000_000_000,
        motion_rate: 1.7e10,
        // A growth limiter far above the ask, so only the frame rate can bound the pass.
        ledger: WalkLedger { inflight: None, motion_step_last: 10_000, ..walk().ledger },
        ..walk()
    };
    let free = decide_walk_price(&moving);
    let bound = decide_walk_price(&WalkPriceInputs { frame_rate: 6.2e7, ..moving.clone() });
    assert!(bound.budget_step < free.budget_step, "{} vs {}", bound.budget_step, free.budget_step);
    assert!(bound.budget_step < 13_761, "the first pass stops short of the ask: a walk");
    // The pass size the ladder reads is unchanged.
    assert_eq!(bound.pass_steps, free.pass_steps);
    // A pin is untouched, and so is a card with no frame rate.
    let pin = WalkPriceInputs { pin_frame: true, ..moving.clone() };
    assert_eq!(
        decide_walk_price(&WalkPriceInputs { frame_rate: 6.2e7, ..pin.clone() }).budget_step,
        decide_walk_price(&pin).budget_step
    );
}

#[test]
fn a_slow_frame_holds_the_pass_unpriced() {
    // A frame past CHUNK_DRAIN_DT_MS proves nothing (the queue may still hold the pass): keep
    // accumulating, release nothing.
    let d = decide_walk_price(&WalkPriceInputs { last_dt_ms: 150.0, ..walk() });
    assert_eq!(d.ledger.inflight, Some((1024, 3, 200.0, false)));
    assert_eq!(d.ledger.bands, [0; crate::tunables::CHUNK_BANDS]);
}

#[test]
fn a_pass_in_the_lethal_band_sheds_the_licences_once() {
    let i = walk();
    let lethal = WalkPriceInputs {
        last_dt_ms: 150.0,
        ledger: WalkLedger {
            inflight: Some((1024, 3, i.tdr_lethal_ms, false)),
            bands: [4096; crate::tunables::CHUNK_BANDS],
            ..i.ledger
        },
        ..i
    };
    let d = decide_walk_price(&lethal);
    assert!(matches!(d.events[..], [WalkPriceEvent::LethalShed { size: 1024, band: 3, .. }]), "{:?}", d.events);
    assert!(d.retreat.is_some());
    assert_eq!(d.ledger.bands, [0; crate::tunables::CHUNK_BANDS], "every license back to the floor");
    // Shed, not released: the pass stays in flight, latched, and the next frame sheds nothing more.
    assert!(matches!(d.ledger.inflight, Some((1024, 3, _, true))));
    let next = decide_walk_price(&WalkPriceInputs { ledger: d.ledger, ..lethal });
    assert!(next.events.is_empty() && next.retreat.is_none());
}

#[test]
fn motion_abandons_the_pass_in_flight_and_grows_its_step_gently() {
    let d = decide_walk_price(&WalkPriceInputs { interacting: true, ..walk() });
    assert_eq!(d.ledger.inflight, None, "a moving frame restarts the walk; the record goes too");
    assert_eq!(d.ledger.motion_step_last, d.budget_step);
    assert!(d.budget_step <= crate::tunables::MOTION_STEP_OPEN, "the opening step: {}", d.budget_step);
    // Never more than double the previous moving step (nor below the floor).
    let grown = decide_walk_price(&WalkPriceInputs {
        interacting: true,
        ledger: WalkLedger { motion_step_last: 300, ..walk().ledger },
        ..walk()
    });
    assert!((grown.floor..=600).contains(&grown.budget_step), "{}", grown.budget_step);
}

/// A pin at the pixels the 2^93 trace recorded (25,208), after a moving frame of 1,627,654 px that
/// left 120 iterations; a rate and a dispatch budget large enough that only the limiter binds.
fn pin_after_frame(growth_in_work: bool) -> WalkPriceInputs {
    WalkPriceInputs {
        interacting: true,
        pin_frame: true,
        spx: 25_208,
        motion_rate: 1.0e9,
        growth_in_work,
        ledger: WalkLedger {
            inflight: None,
            motion_step_last: 120,
            motion_work_last: 120 * 1_627_654,
            ..walk().ledger
        },
        ..walk()
    }
}

#[test]
fn the_growth_limiter_counts_work_not_iterations() {
    // Twice the frame's WORK at the pin's pixels — not twice its iteration count.
    let by_work = decide_walk_price(&pin_after_frame(true));
    assert_eq!(by_work.budget_step, (2 * 120 * 1_627_654 / 25_208) as u32);
    assert_eq!(by_work.ledger.motion_work_last, u64::from(by_work.budget_step) * 25_208);
    let by_iterations = decide_walk_price(&pin_after_frame(false));
    assert_eq!(by_iterations.budget_step, 240_u32.max(by_iterations.floor), "the old rule restarted the pin at 1/32 of the frame's work");
    assert_eq!(by_iterations.ledger.motion_work_last, 120 * 1_627_654, "and leaves the work memory alone");
    // The other way round it is the stricter rule: a full-resolution frame after a small pin may not
    // take twice the pin's iterations at 65× its pixels.
    let frame = WalkPriceInputs {
        pin_frame: false,
        spx: 1_627_654,
        ledger: WalkLedger { motion_step_last: 12_106, motion_work_last: 12_106 * 25_208, ..pin_after_frame(true).ledger },
        ..pin_after_frame(true)
    };
    let d = decide_walk_price(&frame);
    assert_eq!(d.budget_step, ((2 * 12_106 * 25_208 / 1_627_654) as u32).max(d.floor));
    assert!(d.budget_step < 24_212);
    // A cleared memory (a mode switch) opens at MOTION_STEP_OPEN, as before.
    let open = WalkPriceInputs { ledger: WalkLedger { motion_work_last: 0, ..pin_after_frame(true).ledger }, ..pin_after_frame(true) };
    assert_eq!(decide_walk_price(&open).budget_step, crate::tunables::MOTION_STEP_OPEN);
}

/// Below the occupancy knee a pass costs its iteration window, so work is charged at the knee: the
/// 25,208-px pin after the 1,627,654-px frame, on the RTX 3080's 262,144-px knee.
#[test]
fn work_is_charged_at_the_occupancy_knee() {
    let knee = 262_144u64;
    let pin = WalkPriceInputs { knee_px: knee, ..pin_after_frame(true) };
    let d = decide_walk_price(&pin);
    assert_eq!(d.budget_step, (2 * 120 * 1_627_654 / knee) as u32, "not the 15,496 raw pixels allow");
    assert_eq!(d.ledger.motion_work_last, u64::from(d.budget_step) * knee);
    // Above the knee the charge is the pixels themselves.
    let big = WalkPriceInputs { spx: 1_000_000, knee_px: knee, ..pin_after_frame(true) };
    assert_eq!(decide_walk_price(&big).budget_step, (2 * 120 * 1_627_654 / 1_000_000) as u32);
}

/// The first floatexp pin's in-flight pass, read back by the GPU at 0.16 ms (the trace's): 545
/// iterations, the limiter's memory at 263.
fn cheap_reading(lane: bool) -> WalkPriceInputs {
    WalkPriceInputs {
        spx: 25_208,
        motion_rate: 1.0e9,
        pin_pass_gpu_ms: 0.16,
        pin_growth_lane: lane,
        ledger: WalkLedger { motion_step_last: 263, ..released_pin_pass().ledger },
        ..released_pin_pass()
    }
}

#[test]
fn a_pin_pass_timed_far_under_its_target_lets_the_next_grow_by_the_lane() {
    // 0.16 ms against 20: the ×16 lane, 545 × 16 = 8,720 — not 263 × 2.
    let d = decide_walk_price(&cheap_reading(true));
    assert!(matches!(d.events[..], [WalkPriceEvent::PinPriced { size: 545, .. }]), "{:?}", d.events);
    assert_eq!(d.budget_step, 545 * 16);
    assert_eq!(decide_walk_price(&cheap_reading(false)).budget_step, 526, "off: ×2 a frame");
    // A price past an eighth of the target vouches for nothing more than doubling.
    assert_eq!(decide_walk_price(&WalkPriceInputs { pin_pass_gpu_ms: 3.0, ..cheap_reading(true) }).budget_step, 526);
    // Nor does a completion stand-in (no GPU reading): one read 0.0 ms for a 12.5 ms pass (W8).
    let stand_in = WalkPriceInputs { pin_pass_gpu_ms: -1.0, no_timestamps: true, ..cheap_reading(true) };
    assert_eq!(decide_walk_price(&stand_in).budget_step, 526);
    // A moving frame takes no lane.
    let moving = WalkPriceInputs { pin_frame: false, ..cheap_reading(true) };
    assert!(decide_walk_price(&moving).budget_step <= 526);
}

#[test]
fn an_unmeasured_walk_opens_at_any_floor() {
    // No measurement yet: the floor is 1, so the bootstrap bound sizes the opening pass at any
    // panel size (the 256 floor is earned by a measured budget).
    assert_eq!(decide_walk_price(&WalkPriceInputs { budget_measured: false, ..walk() }).floor, 1);
    assert_eq!(decide_walk_price(&walk()).floor, 256);
}

/// A settled view mid-walk (cursor 3,000 of 20,000) whose signature is already this frame's, with an
/// SA-seeded complete reference of 50,000 samples.
fn walk_id() -> WalkIdInputs {
    let mut i = WalkIdInputs {
        interacting: false,
        pin_frame: false,
        fe_walk: true,
        center: [-0.75, 0.1],
        magnification: 1.0e30,
        pos_sig: 0x1234_5678,
        settings_hash: 0xabcd,
        series_seed: 0x5eed,
        jitter_bits: [0, 0],
        gpu_iter: 20_000,
        resolution: super::super::Resolution::panel([1000, 800]),
        ss: 1,
        pass_steps: 4_000_000_000,
        has_ref: true,
        orbit_len: 50_000,
        sa_skip: 5_000,
        partial: false,
        chunk_charge: 1,
        step_walk: false,
        state_gone: false,
        state: WalkState {
            sig: super::super::WalkSig::NONE,
            walk_view: super::super::WalkSig::NONE,
            epoch: 7,
            running: None,
            tail_retries: 0,
            cursor: 3_000,
            idx: 4,
            last_range: Some([2_000, 3_000]),
            walk_end: 20_000,
            restarts: 0,
            restart_pending: false,
            count_walk: 0,
            motion_pass_steps_last: 0,
            motion_frames: 0,
        },
    };
    // Already this view's walk: its signatures are the ones this frame makes.
    let d = decide_walk_id(&WalkIdInputs { pin_frame: true, ..i.clone() });
    i.state.sig = d.sig;
    i.state.walk_view = decide_walk_id(&WalkIdInputs { pin_frame: true, jitter_bits: [0, 0], ..i.clone() }).sig;
    i
}

#[test]
fn the_same_view_resumes_its_walk() {
    let i = walk_id();
    let d = decide_walk_id(&i);
    assert!(!d.restarted && !d.clear_ledger && d.restart_lost.is_none());
    assert_eq!((d.cur, d.state.cursor, d.state.idx, d.state.epoch), (3_000, 3_000, 4, 7));
    assert_eq!(d.state.count_walk, 7, "a settled mode-2 walk counts its running pixels");
}

#[test]
fn every_input_the_signature_folds_restarts_the_walk() {
    // The composition, pinned: each input on its own moves the signature.
    let i = walk_id();
    let base = decide_walk_id(&i).sig;
    for (what, j) in [
        ("the center's re", WalkIdInputs { center: [-0.7500001, 0.1], ..i.clone() }),
        ("the center's im", WalkIdInputs { center: [-0.75, 0.1000001], ..i.clone() }),
        ("the magnification", WalkIdInputs { magnification: 1.1e30, ..i.clone() }),
        ("the reference length", WalkIdInputs { orbit_len: 50_001, ..i.clone() }),
        ("the exact position", WalkIdInputs { pos_sig: 0x1234_5679, ..i.clone() }),
        ("the settings", WalkIdInputs { settings_hash: 0xabce, ..i.clone() }),
        ("the series seed", WalkIdInputs { series_seed: 0x5eee, ..i.clone() }),
        ("the jitter", WalkIdInputs { jitter_bits: [1, 0], ..i.clone() }),
        ("the ask", WalkIdInputs { gpu_iter: 20_001, ..i.clone() }),
        ("the texture", WalkIdInputs { resolution: super::super::Resolution::panel([1000, 801]), ..i.clone() }),
        ("the ss", WalkIdInputs { ss: 2, ..i.clone() }),
    ] {
        let d = decide_walk_id(&j);
        assert_ne!(d.sig, base, "{what}");
        assert!(d.restarted && d.cur == 0, "{what}");
        assert_eq!(d.restart_lost, Some((3_000, 20_000, base)), "{what}: a part-way walk is counted lost");
        assert_eq!((d.state.restarts, d.state.epoch), (1, 8), "{what}");
    }
}

#[test]
fn a_walk_whose_state_the_gpu_freed_starts_again_with_its_ledger() {
    // The same view (its signature unchanged) after another calculation: the per-pixel state it
    // would resume from is gone, its bands' prices are still its own.
    let i = WalkIdInputs { state_gone: true, ..walk_id() };
    let d = decide_walk_id(&i);
    assert!(d.restarted && !d.clear_ledger);
    assert_eq!((d.cur, d.state.cursor, d.state.idx, d.state.epoch), (0, 0, 0, 8));
    assert_eq!((d.state.last_range, d.state.running), (None, None), "nothing of the old walk is sent again");
    assert_eq!(d.state.sig, i.state.sig, "it is still this view's walk");
    assert_eq!(d.restart_lost, Some((3_000, 20_000, i.state.sig)), "a part-way walk is counted lost");
}

#[test]
fn a_finished_walk_whose_state_the_gpu_freed_starts_again_too() {
    // The black picture of 2026-11-29: its empty tail was sent instead, and ran on a blank state.
    let mut i = WalkIdInputs { state_gone: true, ..walk_id() };
    (i.state.cursor, i.state.last_range) = (20_000, Some([20_000, 20_000]));
    let d = decide_walk_id(&i);
    assert!(d.restarted && d.restart_lost.is_none(), "a finished walk has no progress to lose");
    assert_eq!((d.cur, d.state.cursor), (0, 0));
    // Nothing freed it: the finished walk stays finished.
    let kept = decide_walk_id(&WalkIdInputs { state_gone: false, ..i });
    assert!(!kept.restarted);
    assert_eq!(kept.cur, 20_000);
}

#[test]
fn a_freed_walk_of_another_view_still_clears_the_ledger_and_a_pin_goes_on() {
    let i = WalkIdInputs { state_gone: true, ..walk_id() };
    let moved = decide_walk_id(&WalkIdInputs { magnification: 2.0e30, ..i.clone() });
    assert!(moved.restarted && moved.clear_ledger);
    // A pin sends nothing but its own walk's passes while it lives.
    let pin = decide_walk_id(&WalkIdInputs { pin_frame: true, interacting: true, ..i });
    assert!(!pin.restarted);
    assert_eq!(pin.cur, 3_000);
}

#[test]
fn a_new_supersampling_sample_keeps_the_band_ledger() {
    // The same view at a new jitter restarts the walk but keeps the ORBIT's prices; another view
    // clears them.
    let i = walk_id();
    let sample = decide_walk_id(&WalkIdInputs { jitter_bits: [0x3e9e_b852, 0xbe61_47ae], ..i.clone() });
    assert!(sample.restarted && !sample.clear_ledger);
    let other = decide_walk_id(&WalkIdInputs { magnification: 2.0e30, ..i });
    assert!(other.restarted && other.clear_ledger);
}

#[test]
fn motion_restarts_every_frame_and_a_pin_never_does() {
    let i = walk_id();
    let moving = decide_walk_id(&WalkIdInputs { interacting: true, ..i.clone() });
    assert!(moving.restarted && !moving.clear_ledger, "the ledger survives the pins of a glide");
    assert_eq!((moving.walk_floor, moving.walk_end), (0, 20_000), "motion walks [0, ask)");
    assert_eq!(moving.state.motion_pass_steps_last, 4_000_000_000);
    assert_eq!(moving.state.motion_frames, 1);
    // A pin owns its progression: a moved signature does not restart it.
    let pin = decide_walk_id(&WalkIdInputs { pin_frame: true, interacting: true, magnification: 2.0e30, ..i });
    assert!(!pin.restarted);
    assert_eq!(pin.cur, 3_000);
}

#[test]
fn a_settled_walk_covers_only_its_live_range() {
    let i = walk_id();
    let d = decide_walk_id(&i);
    let we = super::super::sa_skip_rescue(20_000, 5_000, 50_000);
    assert_eq!((d.walk_floor, d.walk_end), (super::super::usable_sa_skip(5_000, we), we));
    assert_eq!(d.state.walk_end, d.walk_end);
    // A partial reference caps the walk at the orbit it holds.
    let partial = decide_walk_id(&WalkIdInputs { partial: true, orbit_len: 12_000, ..i.clone() });
    assert!(partial.walk_end <= 11_999, "{}", partial.walk_end);
    // No reference yet: the whole ask from 0.
    let none = decide_walk_id(&WalkIdInputs { has_ref: false, ..i });
    assert_eq!((none.walk_floor, none.walk_end), (0, 20_000));
}

/// A settled walk at cursor 3,000 of [0, 20,000), its last pass priced (nothing in flight), every
/// band still cold, a 1000×800 panel at ss 1.
fn dispatch() -> WalkDispatchInputs {
    WalkDispatchInputs {
        interacting: false,
        pin_frame: false,
        fe_walk: false,
        cur: 3_000,
        walk_floor: 0,
        walk_end: 20_000,
        floor: 256,
        pass_steps: 4_000_000_000,
        budget_step: 5_000,
        gpu_iter: 20_000,
        spx: 1000 * 800,
        ss: 1,
        frame: 500,
        now_us: 1_000_000,
        last_dt_ms: 16.7,
        worst_rate: Some(2.0e7),
        bands: [0; crate::tunables::CHUNK_BANDS],
        orbit_len: 50_000,
        epoch: 7,
        running: None,
        knee_px: 0,
        accum_active: false,
        walk_read_sig: 0,
        norm_sig_submit: 0,
        pin_inflight_max: 1,
        pin_span_share: 0.0,
        pin_span_priced: false,
        band_ms: [0.0; crate::tunables::CHUNK_BANDS],
        band_ms_iters: [0; crate::tunables::CHUNK_BANDS],
        band_ms_len: [0; crate::tunables::CHUNK_BANDS],
        band_ms_px: [0; crate::tunables::CHUNK_BANDS],
        onset_start: 0,
        onset_work: 0,
        band_px: [0; crate::tunables::CHUNK_BANDS],
        pin_timeout_scaled: 1,
        chunk_charge: 1,
        chunk_shuffle: 0,
        step_walk: false,
        step_target_ms: 0.0,
        step_cap_last: 0,
        step_wall_last: 0.0,
        card_ms_per_step: 0.0,
        no_escape: false,
        value_cap_iters: 0,
        state: DispatchState {
            pin_inflight: 0,
            pin_reg_pending: 0,
            pin_dispatch_at: 0,
            pin_escapes: 0,
            pin_pass_steps: 0,
            pin_pass_frame: 0,
            pin_pass_gpu_ms: -1.0,
            last_range: Some([2_000, 3_000]),
            inflight: None,
            idx: 4,
            cursor: 3_000,
            pending: false,
            charged_px: 0,
            fe_steps_last: 0,
            tail_retries: 0,
            probe_nonce: 0,
            norm_complete_submit: true,
            inflight_lo: 0,
            inflight_px: 0,
            step_cap: 0,
            step_sum: 0,
        },
    }
}

#[test]
fn a_settled_pass_goes_out_at_its_band_licence_and_waits_to_be_priced() {
    let d = decide_walk_dispatch(&dispatch());
    // A cold band licenses the floor: one floor-sized pass meets a cost cliff, not a budget-sized one.
    assert_eq!(d.chunk_range, Some([3_000, 3_256]));
    assert_eq!((d.chunk_idx, d.pass), (4, true));
    assert_eq!((d.state.cursor, d.state.idx, d.state.pending), (3_256, 5, true));
    assert_eq!(d.state.inflight, Some((256, 4, 0.0, false)), "in flight, unpriced, in band 4");
    assert_eq!(d.state.last_range, d.chunk_range);
    assert_eq!(d.state.fe_steps_last, 800_000 * 256, "the measurement pairs with the work done");
    assert!(!d.state.norm_complete_submit, "a part of the walk is not the picture");
}

#[test]
fn a_settled_pass_enters_the_escape_onset_region_under_its_own_licence() {
    // Licensed to 10,000 in bands 4 and 5, the budget's step 5,000: [3,000, 8,000) with no onset known.
    let mut i = dispatch();
    i.bands[4] = 10_000;
    i.bands[5] = 10_000;
    assert_eq!(decide_walk_dispatch(&i).chunk_range, Some([3_000, 8_000]));
    // The region starts at 4,250: the pass stops there.
    i.onset_start = 4_250;
    let d = decide_walk_dispatch(&i);
    assert_eq!(d.chunk_range, Some([3_000, 4_250]));
    assert_eq!((d.state.inflight_lo, d.state.inflight_px), (3_000, 800_000), "its price will know where it started, over what");
    // From inside the region, unvisited: the floor; earned: its license, under the band's.
    let inside = WalkDispatchInputs { cur: 4_250, ..i.clone() };
    assert_eq!(decide_walk_dispatch(&inside).chunk_range, Some([4_250, 4_506]));
    // Earned as work: 2,000 iterations over these 800,000 pixels.
    let earned = WalkDispatchInputs { onset_work: 2_000 * 800_000, ..inside.clone() };
    assert_eq!(decide_walk_dispatch(&earned).chunk_range, Some([4_250, 6_250]));
    let big = WalkDispatchInputs { onset_work: 50_000 * 800_000, ..inside };
    assert_eq!(decide_walk_dispatch(&big).chunk_range, Some([4_250, 9_250]), "the band's license and budget still bound it");
    // A moving frame is not a settled pass.
    let moving = decide_walk_dispatch(&WalkDispatchInputs { interacting: true, ..i });
    assert_eq!(moving.chunk_range, Some([3_000, 8_000]));
}

#[test]
fn a_band_licence_earned_over_fewer_pixels_is_scaled_down_to_the_same_work() {
    // Band 4 licensed to 10,000 iterations by a pass over 200,000 pixels; this pass is charged for
    // all 800,000: the same work is 2,500 iterations.
    let mut i = dispatch();
    i.bands[4] = 10_000;
    i.band_px[4] = 200_000;
    assert_eq!(decide_walk_dispatch(&i).chunk_range, Some([3_000, 5_500]));
    // Earned over MORE pixels than this pass's: never scaled up.
    i.band_px[4] = 1_600_000;
    assert_eq!(decide_walk_dispatch(&i).chunk_range, Some([3_000, 8_000]));
    // Not below the floor; and not for a moving frame or a pin, whose passes the ledger does not
    // price in pixels.
    i.band_px[4] = 1_000;
    assert_eq!(decide_walk_dispatch(&i).chunk_range, Some([3_000, 3_256]));
    let moving = decide_walk_dispatch(&WalkDispatchInputs { interacting: true, ..i });
    assert_eq!(moving.chunk_range, Some([3_000, 8_000]));
}

/// ⭐A settled walk whose escape onset is not known yet still earns its band licenses. Found
/// 2026-10-30 on the user's dive at 2^70 (df32 band, their session's 165k ask): the pass's pixels were
/// recorded only once an onset was known, so its price wrote the pixels LEFT BY AN EARLIER PASS (a
/// pin's, a fraction of the panel) into `band_px`, and the next pass scaled its doubled license by
/// that fraction straight back to the 256 floor: 278 passes of 256 iterations, 9.5 s to settle a view
/// whose passes each cost 12 ms on the GPU. Driven through both halves as the app drives them.
#[test]
fn a_settled_walk_earns_its_licence_before_the_escape_onset_is_known() {
    let mut di = dispatch();
    di.state.inflight_px = 25_000; // left by a pin pass at a fraction of the 800,000-pixel panel
    let mut sizes = Vec::new();
    for _ in 0..4 {
        let d = decide_walk_dispatch(&di);
        let [lo, hi] = d.chunk_range.expect("a pass");
        sizes.push(hi - lo);
        // It completes in 30 ms, well under half the 400 ms target.
        let (size, band, _, shed) = d.state.inflight.expect("in flight");
        let p = decide_walk_price(&WalkPriceInputs {
            walk_done: Some(true),
            inflight_lo: d.state.inflight_lo,
            inflight_px: d.state.inflight_px,
            onset_start: 0,
            last_dt_ms: 30.0,
            ledger: WalkLedger { inflight: Some((size, band, 0.0, shed)), bands: di.bands, band_px: di.band_px, ..walk().ledger },
            ..walk()
        });
        assert_eq!(p.ledger.inflight, None, "priced and released");
        di.bands = p.ledger.bands;
        di.band_px = p.ledger.band_px;
        // Back to the same cursor, so every pass is in band 4.
        di.state = DispatchState { inflight: None, cursor: 3_000, ..d.state };
    }
    assert_eq!(sizes, [256, 512, 1024, 2048], "each cheap price doubles the band's license");
    assert_eq!(di.band_px[4], 0, "its pixels unknown, not the pin's: nothing scales it down");
    // Once the onset is known a pass's own pixels are recorded, whatever an earlier one left.
    let onset = decide_walk_dispatch(&WalkDispatchInputs { onset_start: 20_000, ..di });
    assert_eq!((onset.state.inflight_lo, onset.state.inflight_px), (3_000, 800_000));
}

#[test]
fn the_onset_region_starts_at_the_first_escape_and_short_of_a_guessed_one() {
    // The 2^704 view (2026-10-21): a pass over [204,279, 220,663) cost 12 ms and one from 220,663
    // cost 508; its lowest escape read ~221,354. From 0.85 of it, the region held a cheap stretch
    // where its license doubled to 24,672 and a pass from 211,281 ran into the cliff for 1 s.
    let seen = super::super::walk_onset_start(221_354, 0);
    assert!(seen > 211_281 && seen <= 220_663, "{seen}");
    // Before any escape is seen, the escaped reference's end (247,533) stands in, further short:
    // the first walk enters the cliff from inside the region.
    let guessed = super::super::walk_onset_start(0, 247_533);
    assert!(guessed < 220_663, "{guessed}");
    // Once an escape is seen the guess steps aside — kept, it would put [210k, 221k) back in the
    // region — unless the reference ends first (past its end every pixel rebases): the earlier
    // of the two, at the measured share. None without either.
    assert_eq!(super::super::walk_onset_start(221_354, 247_533), seen);
    assert_eq!(super::super::walk_onset_start(260_000, 247_533), super::super::walk_onset_start(247_533, 0));
    assert_eq!(super::super::walk_onset_start(0, 0), 0);
}

#[test]
fn one_unpriced_pass_holds_the_settled_walk() {
    // Hold the last dispatched range: the GPU dedupes it and the drain frame prices the pass.
    let mut i = dispatch();
    i.state.inflight = Some((256, 4, 30.0, false));
    let d = decide_walk_dispatch(&i);
    assert_eq!((d.chunk_range, d.chunk_idx, d.pass), (Some([2_000, 3_000]), 4, false));
    assert_eq!((d.state.cursor, d.state.pending), (3_000, true));
}

#[test]
fn a_moving_frame_previews_without_advancing_the_walk() {
    let d = decide_walk_dispatch(&WalkDispatchInputs { interacting: true, ..dispatch() });
    assert!(d.pass && d.chunk_range.is_some_and(|[s, e]| s == 3_000 && e > s));
    assert_eq!((d.state.cursor, d.state.idx, d.state.inflight), (3_000, 4, None));
    assert!(d.state.norm_complete_submit, "a moving frame's one-pass preview IS what is displayed");
}

#[test]
fn a_pin_pass_escapes_a_completion_that_never_comes() {
    // One pin pass in the queue for 500 ms, registered, at a 16.7 ms frame: past the 170 ms gate.
    let mut i = WalkDispatchInputs { pin_frame: true, interacting: true, ..dispatch() };
    i.state.pin_inflight = 1;
    i.state.pin_dispatch_at = 500_000;
    let d = decide_walk_dispatch(&i);
    assert_eq!(
        d.events.first(),
        Some(&DispatchEvent::PinEscape { age_us: 500_000, limit_us: 170_000, registered: true, n: 1 })
    );
    assert!(d.pass && d.pin_dispatched, "released: the next pin pass goes out");
    assert_eq!((d.state.pin_inflight, d.state.pin_reg_pending, d.state.pin_escapes), (1, 1, 1));
    assert_eq!((d.state.pin_pass_frame, d.state.pin_pass_gpu_ms), (500, -1.0));
    assert_eq!(Some(d.state.cursor), d.chunk_range.map(|[_, e]| e), "a pin advances its walk");
    // Inside the gate it holds.
    i.state.pin_dispatch_at = 900_000;
    let held = decide_walk_dispatch(&i);
    assert!(!held.pass && held.events.is_empty() && !held.pin_dispatched);
}

#[test]
fn a_value_refresh_never_escapes_its_gate() {
    // The pass of `a_pin_pass_escapes_a_completion_that_never_comes`, in the queue for 500 ms, but a
    // value refresh's (stage 3): its gate holds, and no escape is counted. The refresh stops before
    // this is asked (`value_refresh::is_late`): this is the belt.
    let mut i = WalkDispatchInputs { pin_frame: true, interacting: true, no_escape: true, ..dispatch() };
    i.state.pin_inflight = 1;
    i.state.pin_dispatch_at = 500_000;
    let d = decide_walk_dispatch(&i);
    assert!(d.events.is_empty() && !d.pass && !d.pin_dispatched, "{:?}", d.events);
    assert_eq!((d.state.pin_inflight, d.state.pin_escapes), (1, 0));
    // Once it has finished, the next goes out.
    i.state.pin_inflight = 0;
    let next = decide_walk_dispatch(&i);
    assert!(next.pass && next.pin_dispatched);
}

#[test]
fn a_value_refresh_pass_carries_no_more_than_its_cap() {
    // A pin pass in cold band 1 goes out at the pin floor, 256 iterations (`pin_band_license`). Capped
    // at 100, it carries 100, after every other bound, and is priced at what it carries.
    let i = WalkDispatchInputs { pin_frame: true, interacting: true, cur: 256, budget_step: 512, ..dispatch() };
    let uncapped = decide_walk_dispatch(&i);
    assert_eq!(uncapped.chunk_range, Some([256, 512]), "the walk's own size");
    let capped = decide_walk_dispatch(&WalkDispatchInputs { value_cap_iters: 100, ..i.clone() });
    assert_eq!(capped.chunk_range, Some([256, 356]));
    assert_eq!(capped.state.pin_pass_steps, 800_000 * 100);
    assert_eq!(capped.state.inflight.map(|f| f.0), Some(100));
    assert_eq!(capped.state.cursor, 356, "the walk goes on from where it stopped");
    // A cap above what the walk sends changes nothing, and none (0) is none.
    for cap in [0, 256, 1_000_000] {
        assert_eq!(decide_walk_dispatch(&WalkDispatchInputs { value_cap_iters: cap, ..i.clone() }), uncapped, "{cap}");
    }
    // At least one iteration.
    let one = decide_walk_dispatch(&WalkDispatchInputs { value_cap_iters: 1, ..i.clone() });
    assert_eq!(one.chunk_range, Some([256, 257]));
    // The moving frame that opens one is capped too.
    let opening = WalkDispatchInputs { interacting: true, cur: 0, budget_step: 512, ..dispatch() };
    assert_eq!(decide_walk_dispatch(&opening).chunk_range, Some([0, 256]));
    assert_eq!(decide_walk_dispatch(&WalkDispatchInputs { value_cap_iters: 50, ..opening }).chunk_range, Some([0, 50]));
    // A still view's walk never is.
    let settled = dispatch();
    assert_eq!(decide_walk_dispatch(&WalkDispatchInputs { value_cap_iters: 1, ..settled.clone() }), decide_walk_dispatch(&settled));
}

#[test]
fn a_finished_walk_resends_its_tail_until_its_reading_lands() {
    let i = WalkDispatchInputs { cur: 20_000, walk_read_sig: 1, norm_sig_submit: 2, ..dispatch() };
    let d = decide_walk_dispatch(&i);
    assert_eq!((d.chunk_range, d.pass), (Some([20_000, 20_000]), false));
    assert_eq!((d.state.probe_nonce, d.state.tail_retries), (1, 1), "a fresh nonce re-sends the tail");
    assert!(d.state.norm_complete_submit);
    // Its reading has landed: nothing more to send.
    let landed = decide_walk_dispatch(&WalkDispatchInputs { walk_read_sig: 2, ..i });
    assert_eq!((landed.state.probe_nonce, landed.state.tail_retries), (0, 0));
}

#[test]
fn a_recorded_decision_round_trips() {
    let i = MovingInputs { esc_hist: Some(vec![0, 3, 7, 0]), ..moving() };
    let d = decide_moving(&i);
    let back_i: MovingInputs = serde_json::from_str(&serde_json::to_string(&i).unwrap()).unwrap();
    let back_d: MovingDecision = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
    assert_eq!(back_i, i);
    assert_eq!(back_d, d);
    assert_eq!(decide_moving(&back_i), d, "a replayed decision is the recorded one");
}

#[test]
fn a_gpu_timed_pin_pass_feeds_the_band_costs_only_when_spans_are_priced() {
    let pass = |gpu_ms, priced| WalkPriceInputs {
        pin_pass_gpu_ms: gpu_ms,
        span_priced: priced,
        orbit_len: 35_138,
        ..released_pin_pass()
    };
    // Off (the default): the ledger is what a recording made before the memory recorded.
    let d = decide_walk_price(&pass(2.0, false));
    assert_eq!(d.ledger.band_ms, [0.0; crate::tunables::CHUNK_BANDS]);
    // On: band 0's cost, the iterations it covered and the reference it was measured against.
    let d = decide_walk_price(&pass(2.0, true));
    assert_eq!((d.ledger.band_ms[0], d.ledger.band_ms_iters[0], d.ledger.band_ms_len[0]), (2.0, 545, 35_138));
    assert_eq!(d.ledger.band_ms_px[0], 800_000, "the pixels the pass ran at (1000×800)");
    // A zero reading (the RX 6800 XT's timestamps lag a dispatch) measures nothing.
    let d = decide_walk_price(&pass(0.0, true));
    assert_eq!(d.ledger.band_ms[0], 0.0);
    // Nor does a completion stand-in: the pass waits for its reading.
    let d = decide_walk_price(&pass(-1.0, true));
    assert_eq!(d.ledger.band_ms[0], 0.0);
}

#[test]
fn a_spanned_pass_shares_its_price_out_by_what_its_bands_cost_before() {
    let span = crate::render::span_band_code(1, 5);
    let mut before = [0.0f32; crate::tunables::CHUNK_BANDS];
    for (b, ms) in [(1, 1.0), (2, 1.0), (3, 2.0), (4, 2.0), (5, 4.0)] {
        before[b] = ms;
    }
    let pass = WalkPriceInputs {
        pin_pass_gpu_ms: 5.0,
        span_priced: true,
        ledger: WalkLedger { inflight: Some((7_936, span, 0.0, false)), band_ms: before, ..released_pin_pass().ledger },
        ..released_pin_pass()
    };
    // 5 ms over a sum of 10: each band at half what it cost before, with its own iterations.
    let d = decide_walk_price(&pass);
    assert_eq!(d.ledger.band_ms[1..=5], [0.5, 0.5, 1.0, 1.0, 2.0]);
    assert_eq!(d.ledger.band_ms_iters[1..=5], [256, 512, 1_024, 2_048, 4_096]);
    // A band with no cost before: each is charged the whole price.
    before[3] = 0.0;
    let d = decide_walk_price(&WalkPriceInputs { ledger: WalkLedger { band_ms: before, ..pass.ledger }, ..pass.clone() });
    assert_eq!(d.ledger.band_ms[1..=5], [5.0; 5]);
}

/// A STEP-BOUNDED settled walk (`WALK_STEPS`): the cursor-3,000 dispatch fixture as a fresh mode-2 walk.
fn step_dispatch() -> WalkDispatchInputs {
    let mut i = dispatch();
    i.fe_walk = true;
    i.step_walk = true;
    i.step_target_ms = 200.0;
    i.cur = 0;
    i.state.cursor = 0;
    i.state.idx = 0;
    i.state.last_range = None;
    i
}

#[test]
fn a_step_walk_opens_over_every_pixel_and_waits_to_be_priced() {
    let d = decide_walk_dispatch(&step_dispatch());
    // 200 ms at the 1.5 ns prior over 800,000 pixels: 166 steps each, over the whole walk.
    let cap = crate::render::walk_step_cap(true, 800_000, (0, 0.0), 200.0);
    assert_eq!(cap, 166);
    assert_eq!((d.chunk_range, d.step_cap, d.pass), (Some([0, 20_000]), cap, true));
    assert_eq!(d.state.inflight, Some((cap, STEP_PASS_BAND, 0.0, false)), "in flight, priced as a step pass");
    assert_eq!((d.state.cursor, d.state.idx, d.state.pending), (1, 1, true), "under way, not done");
    assert_eq!(d.state.fe_steps_last, 800_000 * u64::from(cap), "its work is the most it can execute");
    assert!(!d.state.norm_complete_submit, "a step pass ends at walk_end with pixels still running");
    // Off, or on a moving frame, a pin, or a df32 walk: the window walk, unchanged.
    for i in [
        WalkDispatchInputs { step_walk: false, ..step_dispatch() },
        WalkDispatchInputs { fe_walk: false, ..step_dispatch() },
        WalkDispatchInputs { interacting: true, ..step_dispatch() },
    ] {
        assert_eq!(decide_walk_dispatch(&i).step_cap, 0);
    }
}

#[test]
fn a_step_walk_follows_the_last_wall_and_alternates_its_start() {
    let mut i = step_dispatch();
    (i.cur, i.state.cursor, i.state.idx, i.state.last_range) = (1, 1, 3, Some([2, 20_000]));
    i.state.step_sum = 3_000;
    // A 1,000-step pass priced at 100 ms against 200: doubles, no more.
    (i.step_cap_last, i.step_wall_last) = (1_000, 100.0);
    let d = decide_walk_dispatch(&i);
    assert_eq!((d.chunk_range, d.step_cap), (Some([2, 20_000]), 2_000));
    let next = WalkDispatchInputs { state: DispatchState { idx: 4, ..i.state }, ..i.clone() };
    assert_eq!(decide_walk_dispatch(&next).chunk_range, Some([1, 20_000]), "never the same range twice running");
    // Priced at 50 ms: still only doubles. At 400 ms: halves.
    assert_eq!(decide_walk_dispatch(&WalkDispatchInputs { step_wall_last: 50.0, ..i.clone() }).step_cap, 2_000);
    assert_eq!(decide_walk_dispatch(&WalkDispatchInputs { step_wall_last: 400.0, ..i.clone() }).step_cap, 500);
    // The running count of THIS walk charges the pass, never below the occupancy knee; another walk's
    // count does not, and with no knee known the whole frame is charged (`walk_charged_px`).
    let knee = WalkDispatchInputs { knee_px: 100_000, ..i.clone() };
    let counted = WalkDispatchInputs { running: Some((7, 20_000, 400_000)), ..knee.clone() };
    assert_eq!(decide_walk_dispatch(&counted).state.charged_px, 400_000);
    let thin = WalkDispatchInputs { running: Some((7, 20_000, 2)), ..knee.clone() };
    assert_eq!(decide_walk_dispatch(&thin).state.charged_px, 100_000, "a thin tail is charged the knee");
    let other = WalkDispatchInputs { running: Some((6, 20_000, 400_000)), ..knee };
    assert_eq!(decide_walk_dispatch(&other).state.charged_px, 800_000);
    let unknown = WalkDispatchInputs { running: Some((7, 20_000, 400_000)), ..i };
    assert_eq!(decide_walk_dispatch(&unknown).state.charged_px, 800_000, "no knee: the whole frame");
}

#[test]
fn a_step_walk_holds_its_pass_in_flight_and_ends_when_nothing_runs() {
    let mut i = step_dispatch();
    (i.cur, i.state.cursor, i.state.idx) = (1, 1, 5);
    i.state.step_sum = 9_000;
    i.state.last_range = Some([1, 20_000]);
    i.state.step_cap = 3_000;
    i.state.inflight = Some((3_000, STEP_PASS_BAND, 40.0, false));
    let held = decide_walk_dispatch(&i);
    assert_eq!((held.chunk_range, held.step_cap, held.pass), (Some([1, 20_000]), 3_000, false), "re-sent, deduped");
    // A reading of this walk with nothing running ends it: the empty tail, a complete reading.
    let done = WalkDispatchInputs { running: Some((7, 20_000, 0)), ..i.clone() };
    let d = decide_walk_dispatch(&done);
    assert_eq!((d.chunk_range, d.step_cap, d.state.cursor), (Some([20_000, 20_000]), 0, 20_000));
    assert!(d.state.norm_complete_submit);
    // Another walk's zero says nothing.
    assert_eq!(decide_walk_dispatch(&WalkDispatchInputs { running: Some((6, 20_000, 0)), ..i.clone() }).state.cursor, 1);
    // A walk counting wrong ends rather than spins.
    let stuck = WalkDispatchInputs {
        state: DispatchState { idx: crate::render::STEP_WALK_MAX_PASSES + 1, inflight: None, ..i.state },
        ..i
    };
    assert_eq!(decide_walk_dispatch(&stuck).state.cursor, 20_000);
}

#[test]
fn every_step_walk_opens_at_the_prior_whatever_the_last_one_did() {
    // The 2^704 view (2026-10-30): an opening pass learned a step's cost as its wall over every pixel
    // times its cap, ~20x under where most pixels finish inside the cap, and the next walk opened at
    // 32,768 steps over 3.1M pixels (2.2 s). The last walk's passes, cheap or dear, size nothing.
    let cheap = WalkDispatchInputs { step_cap_last: 32_768, step_wall_last: 5.0, ..step_dispatch() };
    let dear = WalkDispatchInputs { step_cap_last: 64, step_wall_last: 900.0, ..step_dispatch() };
    for i in [step_dispatch(), cheap, dear] {
        assert_eq!(decide_walk_dispatch(&i).step_cap, 166);
    }
}

#[test]
fn a_step_pass_feeds_its_own_ledger_and_no_band() {
    let i = WalkPriceInputs {
        walk_done: Some(true),
        ledger: WalkLedger { inflight: Some((2_000, STEP_PASS_BAND, 133.3, false)), ..walk().ledger },
        ..walk()
    };
    let d = decide_walk_price(&i);
    assert_eq!(d.ledger.inflight, None, "priced and released");
    assert_eq!((d.ledger.step_cap_last, d.ledger.step_wall_last), (2_000, 133.3 + 16.7));
    assert_eq!(d.ledger.bands, walk().ledger.bands, "no band learns from a step pass");
}

#[test]
fn a_step_walks_readings_ahead_of_its_cursor_are_its_own() {
    // Every step pass ends at walk_end, so this walk's reading is ahead of its cursor of 1.
    let mut i = walk_id();
    i.state.cursor = 1;
    i.state.running = Some((7, 20_000, 1234));
    i.state.last_range = Some([1, 20_000]);
    i.state.idx = 3;
    let window = decide_walk_id(&i);
    assert_eq!(window.state.running, None, "a window walk drops a reading ahead of it");
    let stepped = decide_walk_id(&WalkIdInputs { step_walk: true, chunk_charge: 0, ..i });
    assert_eq!(stepped.state.running, Some((7, 20_000, 1234)));
    assert_eq!(stepped.state.count_walk, stepped.state.epoch, "and it always counts");
}

#[test]
fn a_step_cap_opens_at_the_prior_and_follows_within_bounds() {
    use crate::render::{walk_step_cap, STEP_WALK_MAX_CAP, STEP_WALK_MIN_CAP};
    // Opening: the target at the prior over every pixel; floored.
    assert_eq!(walk_step_cap(true, 1_000_000, (0, 0.0), 200.0), 133);
    assert_eq!(walk_step_cap(true, 100_000_000, (0, 0.0), 200.0), STEP_WALK_MIN_CAP);
    // Following: at most doubling, down in proportion, never past the cap's ceiling; a fresh walk
    // ignores the last walk's pass; a pass priced at 0 ms is the cheapest (doubles); one with no cap
    // or an unreadable price opens instead.
    assert_eq!(walk_step_cap(false, 1_000_000, (900, 10.0), 200.0), 1_800);
    assert_eq!(walk_step_cap(false, 1_000_000, (900, 600.0), 200.0), 300);
    assert_eq!(walk_step_cap(false, 1_000, (30_000, 1.0), 200.0), STEP_WALK_MAX_CAP);
    assert_eq!(walk_step_cap(true, 1_000_000, (900, 10.0), 200.0), 133);
    assert_eq!(walk_step_cap(false, 1_000_000, (900, 0.0), 200.0), 1_800);
    assert_eq!(walk_step_cap(false, 1_000_000, (0, 50.0), 200.0), 133);
    assert_eq!(walk_step_cap(false, 1_000_000, (900, f64::NAN), 200.0), 133);
}

#[test]
fn a_step_walk_ends_once_its_passes_gave_every_pixel_the_walks_iterations() {
    // No reading comes (an unarmed readback, a harness with no event loop): 20,000 iterations over
    // passes summing 20,000 steps, the last one priced, cannot leave a pixel running.
    let mut i = step_dispatch();
    (i.cur, i.state.cursor, i.state.idx, i.state.last_range) = (1, 1, 6, Some([1, 20_000]));
    i.state.step_sum = 19_999;
    assert_eq!(decide_walk_dispatch(&i).state.cursor, 1, "one step short: a pixel may still run");
    i.state.step_sum = 20_000;
    let d = decide_walk_dispatch(&i);
    assert_eq!((d.chunk_range, d.state.cursor), (Some([20_000, 20_000]), 20_000));
    // Not while that pass is still in flight.
    let flying = WalkDispatchInputs { state: DispatchState { inflight: Some((900, STEP_PASS_BAND, 5.0, false)), ..i.state }, ..i.clone() };
    assert_eq!(decide_walk_dispatch(&flying).state.cursor, 1);
    // The series seed covers [0, walk_floor) at the opening: only the rest needs steps.
    let seeded = WalkDispatchInputs { walk_floor: 5_000, state: DispatchState { step_sum: 15_000, ..i.state }, ..i.clone() };
    assert_eq!(decide_walk_dispatch(&seeded).state.cursor, 20_000);
    // Each pass adds its cap.
    let mut j = step_dispatch();
    (j.cur, j.state.cursor, j.state.idx, j.state.last_range, j.state.step_sum) = (1, 1, 2, Some([2, 20_000]), 500);
    (j.step_cap_last, j.step_wall_last) = (250, 100.0);
    assert_eq!(decide_walk_dispatch(&j).state.step_sum, 1_000);
    assert_eq!(decide_walk_dispatch(&step_dispatch()).state.step_sum, 166, "a fresh walk starts its sum");
}

#[test]
fn a_step_pass_never_outgrows_the_pass_budget_over_the_pixels_still_running() {
    // The budget allows 4e7 steps: over 800,000 pixels 50 steps each, though the prior says 166.
    let tight = WalkDispatchInputs { pass_steps: 40_000_000, ..step_dispatch() };
    assert_eq!(decide_walk_dispatch(&tight).step_cap, 50);
    // Following a cheap pass: doubled to 4,000, but 40,000 pixels charged (the knee) and 8e7 steps
    // allow 2,000.
    let mut i = step_dispatch();
    (i.cur, i.state.cursor, i.state.idx, i.state.last_range, i.state.step_sum) = (1, 1, 3, Some([2, 20_000]), 3_000);
    (i.step_cap_last, i.step_wall_last, i.pass_steps, i.knee_px) = (2_000, 50.0, 80_000_000, 40_000);
    i.running = Some((7, 20_000, 30_000));
    let d = decide_walk_dispatch(&i);
    assert_eq!(d.step_cap, 2_000);
    assert!(d.state.fe_steps_last <= i.pass_steps, "{} steps against a budget of {}", d.state.fe_steps_last, i.pass_steps);
    // Never below the floor, however small the budget.
    let starved = WalkDispatchInputs { pass_steps: 1, ..step_dispatch() };
    assert_eq!(decide_walk_dispatch(&starved).step_cap, crate::render::STEP_WALK_MIN_CAP);
    // …the floor a card measured as slow as Venus (1.17e-4 ms a floatexp step) can afford: under
    // 16 steps, and a pass of about 200 ms at that cost.
    let slow = WalkDispatchInputs { pass_steps: 1, card_ms_per_step: 1.17e-4, ..step_dispatch() };
    let d = decide_walk_dispatch(&slow);
    assert!(d.step_cap < crate::render::STEP_WALK_MIN_CAP, "{}", d.step_cap);
    assert!(
        d.step_cap == 1 || d.state.fe_steps_last as f64 * 1.17e-4 <= crate::render::STEP_WALK_FLOOR_MS * 1.01,
        "{} steps at 1.17e-4 ms",
        d.state.fe_steps_last
    );
    // A card measured fast (the RTX 3070's floatexp, 1.13e-7) keeps the floor.
    let fast = WalkDispatchInputs { pass_steps: 1, card_ms_per_step: 1.13e-7, ..step_dispatch() };
    assert_eq!(decide_walk_dispatch(&fast).step_cap, crate::render::STEP_WALK_MIN_CAP);
}

#[test]
fn the_least_cap_is_16_unless_the_card_is_measured_too_slow_for_it() {
    use crate::render::{walk_min_cap, STEP_WALK_MIN_CAP};
    assert_eq!(walk_min_cap(0.0, 524_288), STEP_WALK_MIN_CAP, "unmeasured");
    assert_eq!(walk_min_cap(f64::NAN, 524_288), STEP_WALK_MIN_CAP);
    assert_eq!(walk_min_cap(1.18e-5, 524_288), STEP_WALK_MIN_CAP, "Eris's floatexp affords 32 over the knee");
    assert_eq!(walk_min_cap(1.17e-4, 524_288), 3, "Venus over the knee");
    assert_eq!(walk_min_cap(1.17e-4, 1971 * 1470), 1, "Venus over its whole frame");
}
