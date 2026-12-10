use super::*;

impl FrameKind {
    /// The record's codes, by name. `scripts/framelog.py`'s `KIND` table must say the same, and a
    /// test holds it to that.
    const NAMES: [(u8, &'static str); 9] = [
        (1, "placeholder"),
        (2, "reproject"),
        (3, "pin-walk"),
        (4, "motion"),
        (5, "hold"),
        (6, "settled-walk"),
        (7, "tile"),
        (8, "accum"),
        (9, "settled"),
    ];
}

fn settled() -> FrameFacts {
    FrameFacts { has_frozen: true, dispatches: true, ..Default::default() }
}

#[test]
fn a_reprojection_with_nothing_behind_it_is_a_placeholder() {
    let f = FrameFacts { reproject: true, has_frozen: false, ..Default::default() };
    assert_eq!(classify(f), FrameKind::Placeholder);
    assert_eq!(classify(FrameFacts { has_frozen: true, ..f }), FrameKind::Reproject);
}

#[test]
fn a_reprojection_wins_over_everything_it_cancels() {
    // The freeze verdict turns a planned pass into a reprojection: nothing iterated, whatever
    // was planned.
    let f = FrameFacts {
        reproject: true,
        has_frozen: true,
        interacting: true,
        pin_pass: true,
        dispatches: true,
        chunked: true,
        ..Default::default()
    };
    assert_eq!(classify(f), FrameKind::Reproject);
}

#[test]
fn moving_frames_are_pins_or_motion() {
    let moving = FrameFacts { interacting: true, ..settled() };
    assert_eq!(classify(moving), FrameKind::Motion);
    assert_eq!(classify(FrameFacts { chunked: true, ..moving }), FrameKind::Motion);
    assert_eq!(classify(FrameFacts { pin_pass: true, chunked: true, ..moving }), FrameKind::PinWalk);
    // A pin's passes keep composing once the user stops: still the pin's.
    assert_eq!(classify(FrameFacts { pin_pass: true, ..settled() }), FrameKind::PinWalk);
}

#[test]
fn settled_frames_split_by_what_they_dispatch() {
    assert_eq!(classify(settled()), FrameKind::Settled);
    assert_eq!(classify(FrameFacts { dispatches: false, ..settled() }), FrameKind::Hold);
    assert_eq!(classify(FrameFacts { tile: true, ..settled() }), FrameKind::Tile);
    assert_eq!(classify(FrameFacts { chunked: true, ..settled() }), FrameKind::SettledWalk);
    assert_eq!(classify(FrameFacts { accum: true, chunked: true, ..settled() }), FrameKind::Accum);
    // A tile that waits its turn dispatches nothing.
    assert_eq!(classify(FrameFacts { tile: true, dispatches: false, ..settled() }), FrameKind::Hold);
}

#[test]
fn every_kind_has_one_name_and_a_distinct_nonzero_code() {
    let mut codes: Vec<u8> = FrameKind::NAMES.iter().map(|&(c, _)| c).collect();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), FrameKind::NAMES.len());
    assert!(!codes.contains(&0), "0 is 'not built this frame'");
    for k in [
        FrameKind::Placeholder,
        FrameKind::Reproject,
        FrameKind::PinWalk,
        FrameKind::Motion,
        FrameKind::Hold,
        FrameKind::SettledWalk,
        FrameKind::Tile,
        FrameKind::Accum,
        FrameKind::Settled,
    ] {
        assert!(FrameKind::NAMES.iter().any(|&(c, _)| c == k.code()), "{k:?} has no name");
    }
}

/// §7.4's exit criterion, as a test rather than a grep someone has to remember to run: outside
/// this module and the pure `decide` it calls (W5: the scale is DECIDED in `decide`, applied
/// here), nothing WRITES a frame's scale — no `let res_scale` / `let budget_res_scale` computed in
/// place, no assignment to `perf.visible_res[..]` or `perf.motion_res[..]` — and a frame's
/// `Resolution` is made in exactly one place. A binding of a `frame_plan` function's result is
/// not a writer. Scans every source file of the crate at test time.
#[test]
fn nothing_outside_frame_plan_writes_a_frames_scale_or_makes_its_resolution() {
    fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).expect("src dir").flatten() {
            let p = e.path();
            if p.is_dir() {
                files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut all = Vec::new();
    files(&src, &mut all);
    assert!(all.len() > 20, "the scan must see the crate (found {} files)", all.len());
    // `src/` holds no test file (the tests, which make their own, live under `tests/unit/`).
    let texts: Vec<(std::path::PathBuf, String)> =
        all.iter().map(|p| (p.clone(), std::fs::read_to_string(p).expect("readable source"))).collect();
    let mut writers = Vec::new();
    let mut panel_makers = 0;
    for (p, text) in &texts {
        if p.file_name().is_some_and(|n| n == "frame_plan.rs" || n == "decide.rs") {
            continue;
        }
        for (i, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            let binds = ["let res_scale =", "let budget_res_scale ="].iter().any(|k| code.contains(k));
            let assigns = ["perf.visible_res[", "perf.motion_res["].iter().any(|k| {
                code.find(k).is_some_and(|at| {
                    let rest = &code[at..];
                    rest.find(']').is_some_and(|e| {
                        let after = rest[e + 1..].trim_start();
                        after.starts_with('=') && !after.starts_with("==")
                    })
                })
            });
            if (binds || assigns) && !code.contains("frame_plan::") {
                writers.push(format!("{}:{}: {}", p.display(), i + 1, line.trim()));
            }
            if code.contains("Resolution::panel(") {
                panel_makers += 1;
            }
        }
    }
    assert!(writers.is_empty(), "scale writers outside frame_plan:\n{}", writers.join("\n"));
    // `render.rs` makes the frame's resolution once (top of `build_params`); tests make their own.
    assert_eq!(panel_makers, 1, "a frame's Resolution must be made in exactly one place outside tests");
}

#[test]
fn framelog_names_the_kinds_as_the_code_does() {
    // The reader decodes the record by these names; a kind added here and not there would
    // print as "?" in every summary.
    let script = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/framelog.py"));
    for (code, name) in FrameKind::NAMES {
        assert!(
            script.contains(&format!("{code}: \"{name}\"")),
            "scripts/framelog.py KIND lacks {code}: {name:?}"
        );
    }
}

#[test]
fn the_jitter_free_sig_is_the_view_and_a_sample_differs_only_there() {
    let view = WalkSig::of(0xABCD, 0, 10_000, Resolution::panel([551, 870]), 1);
    let sample = WalkSig::of(0xABCD, 0x55, 10_000, Resolution::panel([551, 870]), 1);
    assert_ne!(view, sample);
    assert_eq!((view.ask(), view.res(), view.ss()), (sample.ask(), sample.res(), sample.ss()));
    // The historical fold, so the sig is the same value it was as a tuple.
    assert_eq!(sample.view, 0xABCD ^ 0x55u64.rotate_left(7));
}

#[test]
fn two_walks_differing_only_in_resolution_never_share_a_sig() {
    // §7.4: a resolution change restarts the walk — the walk-restart class is about the cost of
    // that, never about skipping it. Property over a spread of sizes.
    for w in [16_u32, 145, 551, 1452, 3840] {
        for h in [16_u32, 110, 870, 1102, 2160] {
            let a = WalkSig::of(0x1234, 0, 50_000, Resolution::panel([w, h]), 1);
            for (dw, dh) in [(1, 0), (0, 1), (w / 2, h / 2)] {
                if dw == 0 && dh == 0 {
                    continue;
                }
                let b = WalkSig::of(0x1234, 0, 50_000, Resolution::panel([w + dw, h + dh]), 1);
                assert_ne!(a, b);
                assert_ne!(a.word(), b.word(), "{w}x{h} vs {}x{}", w + dw, h + dh);
            }
            let ss2 = WalkSig::of(0x1234, 0, 50_000, Resolution::panel([w, h]), 2);
            assert_ne!(a.word(), ss2.word());
        }
    }
}

#[test]
fn the_record_word_is_zero_only_for_no_walk() {
    assert_eq!(WalkSig::NONE.word(), 0);
    assert_eq!(WalkSig::default(), WalkSig::NONE);
    assert_ne!(WalkSig::of(0, 0, 1, Resolution::panel([16, 16]), 1).word(), 0);
}

#[test]
fn only_a_walk_part_way_through_is_lost_by_a_restart() {
    assert!(!walk_restart_discards(0, 10_000), "a motion preview never commits its cursor");
    assert!(walk_restart_discards(256, 10_000));
    assert!(walk_restart_discards(9_999, 10_000));
    assert!(!walk_restart_discards(10_000, 10_000), "a completed walk has nothing left to lose");
    assert!(!walk_restart_discards(0, 0), "no walk");
}

#[test]
fn continuous_motion_never_reads_as_a_jump() {
    // U39: the auto-zoom, the wheel, the Home glide and tours used to take the jump floor
    // because only Space wrote a zoom velocity. A zoom that ramps is motion at any speed.
    // The Space glide / auto-zoom: eased, at most ~0.27 octaves a frame.
    let mut prev = f64::NAN;
    for step in [0.01, 0.05, 0.12, 0.2, 0.27, 0.27, 0.27] {
        assert!(!is_jump_in(step, prev), "a {step}-octave glide step");
        prev = step;
    }
    // A smoothstep dive from rest at 60 fps, fast enough to move hundreds of octaves a frame
    // at its peak (the Home glide's curve, run in): never a jump.
    let total = 99_658.0_f64; // octaves, 1e30000
    let n = 9 * 60;
    let ease = |u: f64| u * u * (3.0 - 2.0 * u);
    let mut prev = f64::NAN;
    let mut jumps = 0;
    for i in 1..=n {
        let d = total * (ease(i as f64 / n as f64) - ease((i - 1) as f64 / n as f64));
        jumps += is_jump_in(d, prev) as u32;
        prev = d;
    }
    // Its peak is ~277 octaves a frame, and its first frame from rest ~1.02 — under the jump
    // threshold, and every later step under four times the one before.
    assert_eq!(jumps, 0, "an eased curve never reads as a jump, at any depth");
    // From 1e31 the first frame moves ~0.001 octaves.
    let first = 103.0 * ease(1.0 / n as f64);
    assert!(first < 0.01 && !is_jump_in(first, f64::NAN));
    // Zooming OUT is never a jump in, however far.
    assert!(!is_jump_in(-6.64, 0.0));
    assert!(!is_jump_in(-1.0e4, 0.0));
    // A view's first frame has nothing to compare against.
    assert!(!is_jump_in(f64::NAN, f64::NAN));
}

#[test]
fn a_click_from_rest_is_a_jump_and_holds_until_a_new_frame_is_latched() {
    // The 100× click (6.64 octaves) of the black-patch report, from a still view.
    assert!(is_jump_in(6.64, 0.0));
    assert!(is_jump_in(6.64, f64::NAN));
    // 4× (2 octaves) from rest too; 2× is under the floor's reach on its own.
    assert!(is_jump_in(2.0, 0.0));
    assert!(!is_jump_in(1.0, 0.0));
    // A click during a glide is sudden against the glide's step.
    assert!(is_jump_in(6.64, 0.27));
    let mut j = hold_jump_next(false, true, false);
    assert!(j);
    // The view sits still while the reference builds: the held frame still stands across it.
    for _ in 0..8 {
        j = hold_jump_next(j, false, false);
        assert!(j);
    }
    // A real frame at the new view replaces the held one: no jump between them any more.
    j = hold_jump_next(j, false, true);
    assert!(!j);
    // A jump and a latch on the same frame: the latched frame is at the new view.
    assert!(!hold_jump_next(false, true, true));
}

#[test]
fn the_hold_floor_code_says_whether_the_jump_bound_moved_the_picture() {
    // A dive keeps its true scale and says so — and says when that is past the jump floor.
    let (s, c) = hold_scale(-1.0, false);
    assert_eq!((s, c), (0.5, hold_floor::DIVE));
    let (s, c) = hold_scale(-6.64, false);
    assert_eq!(c, hold_floor::DIVE_DEEP);
    assert!((s - (-6.64_f32).exp2()).abs() < 1.0e-6);
    // A jump within the bound is shown at its true scale.
    let (s, c) = hold_scale(-1.0, true);
    assert_eq!((s, c), (0.5, hold_floor::JUMP));
    // A jump past it is clamped, and the code says the screen shows the wrong scale.
    let (s, c) = hold_scale(-6.64, true);
    assert_eq!(c, hold_floor::JUMP_BOUND);
    assert_eq!(s, super::super::hold_scale_floor(true));
    // Zooming out is never floored.
    assert_eq!(hold_scale(2.0, true), (4.0, hold_floor::JUMP));
}

#[test]
fn a_stepped_homes_held_frame_is_never_shrunk() {
    // A stop 2,000 octaves out: at its true scale (the hold's 2^40 cap) the held picture is a speck
    // in its average color; during a stepped Home it stays at full size.
    let (shrunk, _) = hold_scale(2000.0, false);
    assert!(shrunk > 1.0e12, "{shrunk}");
    assert_eq!(home_step_hold_scale(shrunk, true), 1.0);
    // Otherwise untouched, and a zoom in (scale below 1) is never touched.
    assert_eq!(home_step_hold_scale(shrunk, false), shrunk);
    assert_eq!(home_step_hold_scale(0.25, true), 0.25);
    assert_eq!(home_step_hold_scale(1.0, true), 1.0);
    // ...and centered: a stop's offset from the held picture places nothing at that scale.
    assert_eq!(home_step_hold_shift(4.0, true), 0.0);
    assert_eq!(home_step_hold_shift(4.0, false), 4.0);
}

#[test]
fn a_direct_view_keeps_a_far_deeper_picture_at_full_size() {
    // Home after a view at 1e30: at its true scale, a speck in its average color.
    assert!(direct_hold_full_size(100.0));
    assert!(direct_hold_full_size(60_000.0));
    // Up to the jump bound it is where it was drawn, 8 times smaller at most; and so is every
    // picture from further out, which only magnifies.
    for gap in [3.0, 1.0, 0.0, -3.0, -100.0] {
        assert!(!direct_hold_full_size(gap), "gap {gap}");
    }
}

#[test]
fn a_held_pictures_offset_is_at_its_true_scale_however_far_the_jump() {
    // Within 40 octaves nothing is taken off: every glide, dive and click keeps its bits.
    for gap in [40.0, 0.0, -0.5, -6.64, -39.9, -40.0] {
        assert_eq!(offset_octaves_past_floor(gap), (0, 0.0), "gap {gap}");
    }
    // Past them, what is taken off and the transform's own scale make the true one.
    for gap in [-40.25, -80.0, -99.657, -500.5] {
        let (octaves, part) = offset_octaves_past_floor(gap);
        assert!((0.0..1.0).contains(&part), "gap {gap}: {part}");
        // A point 0.3 of the held frame's width right of its center and 0.1 of its height up.
        let spans = gap.abs().exp2();
        let cut = (-(f64::from(octaves) + part)).exp2();
        let (t, code) = hold_transform(gap, true, false, (0.3 * spans * cut, 0.1 * spans * cut));
        assert_eq!(code, hold_floor::JUMP_BOUND);
        let (cx, cy) = held_uv(t, (0.5, 0.5));
        assert!((cx - 0.8).abs() < 1.0e-5 && (cy - 0.4).abs() < 1.0e-5, "gap {gap}: the center shows ({cx}, {cy})");
    }
    assert_eq!(offset_octaves_past_floor(-60_040.0), (60_000, 0.0));
}

/// Where `fs_color` samples the held frame for screen point `uv` (x right, y down, 0..1), the
/// reprojection's own formula with an aspect fit of 1.
fn held_uv(t: [f32; 3], uv: (f32, f32)) -> (f32, f32) {
    ((uv.0 - 0.5) * t[2] + 0.5 - t[0], (uv.1 - 0.5) * t[2] + 0.5 - t[1])
}

/// A click `(fx, fy)` of the old view's width and height off its center (x right, y up), by
/// `factor`: the octaves since the held frame and the new center's offset in spans of the new view.
fn click(factor: f64, fx: f64, fy: f64) -> (f64, (f64, f64)) {
    (-factor.log2(), (fx * factor, fy * factor))
}

#[test]
fn a_clicks_held_frame_is_magnified_about_the_clicked_point() {
    // The user's 100× click (2026-10-31: "rather than going to a solid color screen while
    // computing, magnify the image around where it will be zoomed"), 0.3 of the width right of the
    // center and 0.1 of the height up: the screen's center shows the clicked point of the held frame…
    let (gap, off) = click(100.0, 0.3, 0.1);
    let (t, code) = hold_transform(gap, true, false, off);
    let (cx, cy) = held_uv(t, (0.5, 0.5));
    assert!((cx - 0.8).abs() < 1.0e-5 && (cy - 0.4).abs() < 1.0e-5, "the center shows ({cx}, {cy})");
    // …magnified by the jump's bound, not 100× (a 14-pixel patch is a flat field).
    assert_eq!(code, hold_floor::JUMP_BOUND);
    assert_eq!(t[2], super::super::hold_scale_floor(true));
    // ⛔The regression: the offset taken at the BOUNDED scale put the center at 0.5 + 0.3 × 100 / 8
    // = 4.25, far off the held frame, and the whole screen showed the frame's average color.
    for (fx, fy) in [(0.3, 0.1), (-0.43, 0.43), (0.05, -0.2), (0.0, 0.0)] {
        let (gap, off) = click(100.0, fx, fy);
        let (t, _) = hold_transform(gap, true, false, off);
        for corner in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5)] {
            let (u, v) = held_uv(t, corner);
            assert!(
                (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v),
                "a click at ({fx}, {fy}): screen {corner:?} samples ({u}, {v}), outside the held frame"
            );
        }
    }
}

#[test]
fn a_held_frame_no_bound_binds_keeps_the_transform_it_had() {
    // Every glide and dive, and a jump within the bound: the scale is the true one, and the offset
    // is the offset times it — exactly the transform before the bound and the offset were split.
    for (gap, jumped) in [(-0.4, false), (-6.64, false), (-13.0, false), (-2.5, true), (1.5, true), (3.0, false)] {
        let off = (3.25, -1.5);
        let (t, _) = hold_transform(gap, jumped, false, off);
        let s = (gap as f32).exp2();
        assert_eq!(t, [-3.25 * s, -1.5 * s, s], "gap {gap} jumped {jumped}");
    }
    // A stepped Home: full size at most, and centered.
    let (t, _) = hold_transform(2000.0, false, true, (40.0, 7.0));
    assert_eq!(t, [0.0, 0.0, 1.0]);
}

#[test]
fn a_stepped_homes_stop_renders_small_and_nothing_else_does() {
    // A still stop: a quarter of the panel's width, or less if the frame was smaller already.
    assert_eq!(home_stop_res_scale(1.0, false, true), HOME_STOP_RES_SCALE);
    assert_eq!(home_stop_res_scale(0.1, false, true), 0.1);
    // Moving (the glide after the stops), or no stepped Home: the frame's own scale.
    assert_eq!(home_stop_res_scale(1.0, true, true), 1.0);
    assert_eq!(home_stop_res_scale(1.0, false, false), 1.0);
}

#[test]
fn a_stepped_homes_stop_asks_only_what_its_depth_wants() {
    // e4000 (auto iterations off, 2,008,192): the 2^12 stop asks ~4.6k, the 2^98 one ~23.6k.
    let fixed = 2_008_192;
    let at12 = home_stop_iter(fixed, 12.0, false, true);
    assert_eq!(at12, HOME_STOP_ITER_BASE + 12 * 220);
    assert_eq!(home_stop_iter(fixed, 98.3, false, true), HOME_STOP_ITER_BASE + (98.3 * 220.0) as u32);
    // A deep stop's own ask is already below what its depth wants: untouched.
    assert_eq!(home_stop_iter(256_000, 6592.0, false, true), 256_000);
    // Moving, or no stepped Home: the frame's ask.
    assert_eq!(home_stop_iter(fixed, 12.0, true, true), fixed);
    assert_eq!(home_stop_iter(fixed, 12.0, false, false), fixed);
}

/// The maintainer's log, 2026-11-13: a pan drag in a DIRECT view was sized as a frame that iterates
/// nothing (native resolution, the tiled settle's unbounded `frozen_budget`) and then iterated,
/// because the transform drops a caller's reprojection in direct mode. The sizing must ask what the
/// transform does.
#[test]
fn a_direct_views_pan_is_sized_as_a_frame_that_iterates() {
    // (caller, reuse_hold, is_pert, has_ref)
    assert!(!will_reproject(true, false, false, false), "direct, a pan drag: it iterates");
    assert!(!honors_caller_reprojection(false, false));
    // The control: a perturbation view with its reference re-samples the held texture for a pan.
    assert!(will_reproject(true, false, true, true));
    assert!(honors_caller_reprojection(true, true));
    // A perturbation view without its reference holds whatever the caller asked (it cannot iterate).
    assert!(will_reproject(false, false, true, false));
    assert!(will_reproject(true, false, true, false));
    // The reuse hold is the frame's own decision, honored in every mode that makes it.
    assert!(will_reproject(false, true, false, false));
    // Nothing asked: a direct view iterates.
    assert!(!will_reproject(false, false, false, false));
}

/// Both sites ask the one rule: for every input the sizing reprojects a caller's frame exactly where
/// the transform honors it (a perturbation view without its reference reprojects either way).
#[test]
fn the_sizing_and_the_transform_agree_on_every_caller_reprojection() {
    for is_pert in [false, true] {
        for has_ref in [false, true] {
            let honored = honors_caller_reprojection(is_pert, has_ref);
            let forced = is_pert && !has_ref;
            assert_eq!(will_reproject(true, false, is_pert, has_ref), honored || forced, "pert {is_pert} ref {has_ref}");
        }
    }
}

/// ⭐A frame sized as a reprojection for want of a reference HOLDS when its reference installs in the
/// same frame (2026-11-18: the df32 entry's 5.15e10-step pass, sized by direct's held budget) — and
/// nothing else does: a cold start (no held budget), a frame that had its reference all along (sized
/// by the budget), a direct view, a frame whose reference is still missing (it reprojects anyway),
/// or one that was never planned as a reprojection.
#[test]
fn a_frame_sized_for_want_of_a_reference_holds_when_the_reference_lands() {
    const HELD: u64 = 74_766_355_140;
    // (will_reproject, frozen_budget, is_pert, had_ref, has_ref_now)
    assert!(hold_unreferenced(true, HELD, true, false, true), "the df32 entry: holds");
    assert!(!hold_unreferenced(true, 0, true, false, true), "a cold start iterates as planned");
    assert!(!hold_unreferenced(true, HELD, true, true, true), "it had its reference: sized by the budget");
    assert!(!hold_unreferenced(true, HELD, false, false, true), "a direct view needs no reference");
    assert!(!hold_unreferenced(true, HELD, true, false, false), "still none: it reprojects anyway");
    assert!(!hold_unreferenced(false, HELD, true, false, true), "never planned as a reprojection");
    // Every frame the rule holds is one `will_reproject` sized as a reprojection for want of a reference.
    for caller in [false, true] {
        for reuse in [false, true] {
            let w = will_reproject(caller, reuse, true, false);
            assert_eq!(hold_unreferenced(w, HELD, true, false, true), w);
            assert!(w, "a perturbation view without its reference is always sized as a reprojection");
        }
    }
}

/// ⭐A frame planned as a reprojection HOLDS when another reference installs in it while its walk
/// resumes (2026-12-09: the 2.37e4000x `--shot`'s `⚠WALK STATE GONE`, a finished walk's empty tail
/// dispatched against the next reference) — and nothing else does: the same reference, a walk that
/// starts at 0, no walk, or a frame that was never planned as a reprojection.
#[test]
fn a_walk_planned_against_another_reference_holds() {
    const END: u32 = 2_008_192;
    // (will_reproject, chunk_range, planned_orbit, orbit_now)
    assert!(
        hold_stale_walk(true, Some([END, END]), 7, 8),
        "the finished walk's empty tail: holds"
    );
    assert!(
        hold_stale_walk(true, Some([1136, 2272]), 7, 8),
        "a walk part way: holds"
    );
    assert!(
        !hold_stale_walk(true, Some([END, END]), 8, 8),
        "the same reference: as planned"
    );
    assert!(
        !hold_stale_walk(true, Some([0, 1136]), 7, 8),
        "a walk that starts at 0 resumes nothing"
    );
    assert!(!hold_stale_walk(true, None, 7, 8), "no walk");
    assert!(
        !hold_stale_walk(false, Some([END, END]), 7, 8),
        "never planned as a reprojection"
    );
}
