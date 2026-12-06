use super::*;

#[test]
fn a_refresh_stops_before_a_pass_on_other_values() {
    for (own, next) in (0..3).flat_map(|a| (0..3).map(move |b| (a, b))) {
        assert_eq!(must_stop(true, own, next), own != next, "{own} then {next}");
        assert!(!must_stop(false, own, next), "switched off, it is as today");
    }
}

#[test]
fn the_record_says_what_differs() {
    use seen::*;
    let v = |set, drawn, shown| Values { set, drawn, shown };
    assert_eq!(seen_bits(true, v(1, 1, Some(1)), None), TRACKED);
    assert_eq!(seen_bits(true, v(1, 1, Some(1)), Some(1)), TRACKED);
    assert_eq!(seen_bits(true, v(2, 1, Some(1)), None), TRACKED | SET_DIFFERS);
    assert_eq!(seen_bits(true, v(2, 2, Some(1)), None), TRACKED | SHOWN_DIFFERS);
    assert_eq!(seen_bits(true, v(1, 1, None), None), TRACKED | SHOWN_UNKNOWN);
    assert_eq!(seen_bits(true, v(2, 2, Some(2)), Some(1)), TRACKED | REFRESH_DIFFERS);
    assert_eq!(seen_bits(false, v(2, 1, None), Some(9)), 0, "not tracked: nothing else");
    // ⛔What is SET does not matter to the last three: the slider moves on while the view draws. A
    // refresh of the values drawn is right then, and one of the values set is not.
    assert_eq!(seen_bits(true, v(2, 1, Some(1)), Some(1)), TRACKED | SET_DIFFERS);
    assert_eq!(seen_bits(true, v(2, 1, Some(1)), Some(2)), TRACKED | SET_DIFFERS | REFRESH_DIFFERS);
    assert_eq!(seen_bits(true, v(2, 1, Some(2)), None), TRACKED | SET_DIFFERS | SHOWN_DIFFERS);
    let some = [None, Some(0), Some(1), Some(2)];
    for (set, drawn) in (0..3).flat_map(|s| (0..3).map(move |d| (s, d))) {
        for (shown, refresh) in some.into_iter().flat_map(|s| some.into_iter().map(move |r| (s, r))) {
            let bits = seen_bits(true, v(set, drawn, shown), refresh);
            let has = |bit: u8| bits & bit != 0;
            let case = (set, drawn, shown, refresh);
            assert!(has(TRACKED), "{case:?}");
            assert_eq!(has(SET_DIFFERS), set != drawn, "{case:?}");
            assert_eq!(has(SHOWN_DIFFERS), shown.is_some() && shown != Some(drawn), "{case:?}");
            assert_eq!(has(SHOWN_UNKNOWN), shown.is_none(), "{case:?}");
            assert_eq!(has(REFRESH_DIFFERS), refresh.is_some() && refresh != Some(drawn), "{case:?}");
        }
    }
    let all = [TRACKED, SET_DIFFERS, SHOWN_DIFFERS, SHOWN_UNKNOWN, REFRESH_DIFFERS];
    assert_eq!(all.iter().fold(0, |a, b| a | b).count_ones(), 5, "one bit each");
}

const MOVING: Progress =
    Progress { applies: true, moving: true, same_module: true, refreshing: false, ended_unshown: false, waited: 0 };

/// Every case there is, for two values and none.
fn every_case(mut check: impl FnMut(Values, Progress)) -> usize {
    let mut n = 0;
    for (set, drawn) in (0..3).flat_map(|s| (0..3).map(move |d| (s, d))) {
        for shown in [None, Some(0), Some(1), Some(2)] {
            for flags in 0..32u32 {
                for waited in [0, VALUE_WAIT_FRAMES - 1, VALUE_WAIT_FRAMES, u64::MAX] {
                    let on = |k: u32| flags & (1 << k) != 0;
                    let p = Progress {
                        applies: on(0),
                        moving: on(1),
                        same_module: on(2),
                        refreshing: on(3),
                        ended_unshown: on(4),
                        waited,
                    };
                    check(Values { set, drawn, shown }, p);
                    n += 1;
                }
            }
        }
    }
    n
}

#[test]
fn what_is_drawn_in_every_case() {
    let n = every_case(|v, p| {
        let d = to_draw(v, p);
        assert!(d == v.set || d == v.drawn, "neither those set nor those drawn: {v:?} {p:?}");
        if !p.applies || !p.moving || !p.same_module || v.drawn == 0 {
            assert_eq!(d, v.set, "nothing is put off: {v:?} {p:?}");
        } else if p.refreshing && !p.ended_unshown {
            assert_eq!(d, v.drawn, "never in the middle of the values' first refresh: {v:?} {p:?}");
        } else if v.shown == Some(v.drawn) || p.ended_unshown || p.waited >= VALUE_WAIT_FRAMES {
            assert_eq!(d, v.set, "its turn is over: {v:?} {p:?}");
        } else {
            assert_eq!(d, v.drawn, "its picture is not up: {v:?} {p:?}");
        }
    });
    assert_eq!(n, 9 * 4 * 32 * 4);
}

/// While this applies, no frame of the values' first refresh gives others, so nothing has to stop it.
/// What stops one: the motion ends, the formula changes, or it is another refresh of values whose
/// first one ended unshown.
#[test]
fn a_refresh_is_never_given_other_values_but_by_what_must_stop_it() {
    every_case(|v, p| {
        if p.applies && p.refreshing && v.drawn != 0 {
            let stops = must_stop(p.applies, v.drawn, to_draw(v, p));
            let may_stop = !p.moving || !p.same_module || p.ended_unshown;
            assert_eq!(stops, may_stop && v.set != v.drawn, "{v:?} {p:?}");
        }
    });
    assert!(must_stop(true, 1, 2) && !must_stop(true, 1, 1));
    assert!(!must_stop(false, 1, 2), "switched off, it is as today");
}

// ---- a drag, frame by frame ----

/// Frames from a view taking up new values to its first pass: the reference is built (1), and the
/// frame it arrives in holds (`hold_unreferenced`).
const REFERENCE: u64 = 2;

/// A drag, and how the app takes it.
#[derive(Clone, Copy)]
struct How {
    frames: u64,
    /// A new value every this many frames.
    every: u64,
    /// The frames a refresh takes.
    passes: u64,
    /// The values whose refresh ends without being shown.
    blank: fn(u64) -> bool,
    /// The values a refresh can start for.
    starts: fn(u64) -> bool,
    draw: fn(Values, Progress) -> u64,
    /// Whether [`must_stop`] is asked.
    stop: bool,
    /// The mistake of taking a stopped refresh for one of the new values.
    stopped_counts: bool,
}

const HOW: How = How {
    frames: 600,
    every: 1,
    passes: 4,
    blank: |_| false,
    starts: |_| true,
    draw: to_draw,
    stop: true,
    stopped_counts: false,
};

#[derive(Debug, Default)]
struct Drag {
    /// The values whose pictures were shown, in order, each with its frame.
    shown: Vec<(u64, u64)>,
    /// How many values the view took up, and the most frames it kept to one.
    taken_up: usize,
    longest: u64,
    started: usize,
    /// Refreshes stopped because their values changed, and passes on other values than their
    /// refresh's: with nothing to stop them, what a change in the middle would do.
    stopped: usize,
    mixed: usize,
    /// The values drawn, and those set, once the motion has ended.
    end: (u64, u64),
}

/// A drag. ⛔In the app's own order, and the order matters: a frame's values are chosen; a refresh of
/// others stops; a finished one is shown, or not; and THEN, IN THE SAME FRAME, another may start, of
/// the same values if the last was not shown. The first version of this started it a frame later,
/// and missed a view that never took up another value (found 2026-12-01 by `value-drawn`).
fn drag(h: How) -> Drag {
    let mut out = Drag::default();
    // The view starts on 1, its picture up. The drag sets 2, 3, ...
    let mut v = Values { set: 1, drawn: 1, shown: Some(1) };
    let mut p = MOVING;
    let (mut ready, mut since) = (0, 0);
    // The running refresh: its values, and how many passes it has left.
    let mut refresh: Option<(u64, u64)> = None;
    for f in 1..=h.frames {
        v.set = 2 + (f - 1) / h.every;
        p.refreshing = refresh.is_some();
        let drawing = (h.draw)(v, p);
        if drawing != v.drawn {
            v.drawn = drawing;
            ready = f + REFERENCE;
            (p.waited, p.ended_unshown) = (0, false);
            out.taken_up += 1;
            out.longest = out.longest.max(f - since);
            since = f;
        } else {
            p.waited += 1;
        }
        if h.stop && refresh.is_some_and(|(own, _)| must_stop(true, own, v.drawn)) {
            refresh = None;
            out.stopped += 1;
            p.ended_unshown = h.stopped_counts;
        }
        if let Some((own, 0)) = refresh {
            refresh = None;
            if !(h.blank)(own) {
                v.shown = Some(own);
                out.shown.push((own, f));
            } else if own == v.drawn {
                p.ended_unshown = true;
            }
        }
        if refresh.is_none() && f >= ready && (h.starts)(v.drawn) && v.shown != Some(v.drawn) {
            refresh = Some((v.drawn, h.passes));
            out.started += 1;
        }
        if let Some((own, left)) = refresh.as_mut().filter(|(_, left)| *left > 0) {
            out.mixed += usize::from(*own != v.drawn);
            *left -= 1;
        }
    }
    out.longest = out.longest.max(h.frames - since);
    p.moving = false;
    p.refreshing = refresh.is_some();
    out.end = ((h.draw)(v, p), v.set);
    out
}

/// What the drag is for: a new value on EVERY frame, and refreshes of many lengths. Pictures keep
/// coming, each one later than the last, none of two values, and the view ends on the last value.
#[test]
fn a_drag_that_changes_on_every_frame_keeps_showing_pictures() {
    for passes in [1, 2, 4, 13, 60] {
        for every in [1, 2, 3, 7, 50] {
            let d = drag(How { every, passes, ..HOW });
            // One value's turn: its reference, its passes, and a frame to take up the next. With
            // slower changes the view also waits for the next value.
            let turn = (REFERENCE + passes + 1).max(every + 1) as usize;
            let least = HOW.frames as usize / turn - 1;
            assert!(d.shown.len() >= least, "{passes} passes, every {every}: {} pictures, at least {least}", d.shown.len());
            assert!(d.shown.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1), "each is a later value's, and later");
            assert_eq!((d.stopped, d.mixed), (0, 0), "{passes} passes, every {every}");
            assert_eq!(d.end.0, d.end.1, "once the motion ends, the view draws what is set");
        }
    }
}

/// The control: a view that takes up every value shows nothing, as it does today. And one that
/// changes its values in the middle of a refresh mixes two pictures, unless `must_stop` is asked.
#[test]
fn a_view_that_follows_every_value_shows_nothing_or_mixes_two() {
    let follow = How { draw: |v, _| v.set, ..HOW };
    let d = drag(follow);
    assert_eq!((d.shown.len(), d.mixed, d.started), (0, 0, 0), "{:?}", d.shown);
    // Values kept long enough for a refresh to start, and not to finish.
    let slow = How { every: 4, passes: 13, ..follow };
    assert_eq!(drag(How { stop: false, ..slow }).mixed, 491, "with nothing to stop them");
    let d = drag(slow);
    // Each of the 150 values starts a refresh, and the next value stops it: all but the last.
    assert_eq!((d.mixed, d.started, d.stopped), (0, 150, 149), "asking must_stop");
}

/// Values whose picture never takes the screen do not hold the view: not when all are so, not when
/// some are, and not when a refresh never starts. (The numbers are a separate model's.)
#[test]
fn values_that_are_never_shown_do_not_hold_the_view() {
    let all = drag(How { blank: |_| true, ..HOW });
    assert_eq!((all.shown.len(), all.taken_up, all.longest, all.mixed), (0, 86, 7, 0));
    let third = drag(How { blank: |v| v % 3 == 0, ..HOW });
    assert_eq!((third.shown.len(), third.longest, third.mixed), (57, 7, 0));
    assert!(third.shown.iter().all(|(v, _)| v % 3 != 0));
    // The drag goes into values that are all inside, 100 to 199, and comes back out.
    let end = drag(How { blank: |v| (100..200).contains(&v), ..HOW });
    assert_eq!((end.shown.len(), end.longest, end.mixed), (70, 7, 0));
    assert!(end.shown.iter().any(|(v, _)| *v < 100) && end.shown.iter().any(|(v, _)| *v >= 200));
    // The first values it takes up never start a refresh: after the wait it takes up the latest.
    let first = drag(How { frames: 3 * VALUE_WAIT_FRAMES, starts: |v| v > 2, ..HOW });
    let (value, frame) = *first.shown.first().expect("it was not stuck");
    assert!(value > VALUE_WAIT_FRAMES && frame <= VALUE_WAIT_FRAMES + 20, "value {value} at frame {frame}");
}

/// The control for that: with every refresh keeping its values, and not only their first, such a drag
/// sticks, as each one that ends unshown is followed by another of the same values. The simulation has
/// to show it, or it would say nothing of the rule.
#[test]
fn a_view_where_every_refresh_keeps_its_values_sticks() {
    let every_one = How { draw: |v, p| if p.refreshing { v.drawn } else { to_draw(v, p) }, ..HOW };
    let all = drag(How { blank: |_| true, ..every_one });
    assert_eq!((all.taken_up, all.longest), (1, 599));
    assert_eq!(drag(How { blank: |v| v % 3 == 0, ..every_one }).longest, 592);
    assert_eq!(drag(How { blank: |v| (100..200).contains(&v), ..every_one }).longest, 501);
}

/// A refresh that stopped because the values changed was of the values before, and says nothing of the
/// new ones. Taken for one of theirs, they lose their turn: with every second value blank, the
/// others' pictures are never shown.
#[test]
fn a_stopped_refresh_is_not_one_of_the_new_values() {
    let half = How { blank: |v| v % 2 == 0, ..HOW };
    let right = drag(half);
    assert_eq!((right.shown.len(), right.stopped, right.mixed), (42, 43, 0));
    assert_eq!(drag(How { stopped_counts: true, ..half }).shown.len(), 0, "the mistake");
}

// ---- stage 3 (`VALUE_REFRESH` 2) ----

#[test]
fn a_moving_view_wants_a_picture_of_the_values_it_draws() {
    assert!(wants_picture(true, true, true, Some(1), 2));
    assert!(wants_picture(true, true, true, None, 2), "not known whose: not of them");
    assert!(!wants_picture(true, true, true, Some(2), 2), "its own picture is up");
    assert!(!wants_picture(false, true, true, Some(1), 2), "switched off");
    assert!(!wants_picture(true, false, true, Some(1), 2), "not a live deep view of a custom formula");
    assert!(!wants_picture(true, true, false, Some(1), 2), "not moving (or a pin's frame, or a live refresh's)");
    assert!(!wants_picture(true, true, true, Some(1), 0), "no custom formula");
}

#[test]
fn a_value_refresh_starts_only_with_nothing_in_flight_and_nothing_cut_out() {
    let mut l = Limits::default();
    assert!(l.may_start(0));
    assert!(!l.may_start(1), "a pass of the view is in flight");
    l.cut_out = true;
    assert!(!l.may_start(0), "cut out");
    l.still();
    assert!(l.may_start(0), "the view was still");
    l.late = true;
    assert!(!l.may_start(0), "a late pass runs");
    l.finished(5);
    assert!(l.may_start(0), "it has finished");
}

#[test]
fn a_cap_grows_only_by_a_gpu_reading_within_the_target() {
    let s = 1_000_000;
    let t10 = PASS_TARGET_MS;
    assert_eq!(t10, 10.0, "the moving target these numbers are for");
    // Within the target, a GPU reading: to what fits, never past twice the pass.
    assert_eq!(next_cap(s, s, PassTime::Gpu(5.0), t10), 2 * s);
    assert_eq!(next_cap(s, s, PassTime::Gpu(1.0), t10), 2 * s, "fits ten times as many, but only twice");
    assert_eq!(next_cap(s, s, PassTime::Gpu(8.0), t10), s * 10 / 8);
    assert_eq!(next_cap(3 * s, s, PassTime::Gpu(5.0), t10), 3 * s, "a fast pass never lowers it");
    // A completion within the target: nothing (limit 4).
    assert_eq!(next_cap(s, s, PassTime::Completion(1.0), t10), s);
    assert_eq!(next_cap(s, s, PassTime::Completion(0.0), t10), s);
    // Over the target, whatever the time came from: to what would have fit.
    assert_eq!(next_cap(s, s, PassTime::Gpu(20.0), t10), s / 2);
    assert_eq!(next_cap(s, s, PassTime::Completion(40.0), t10), s / 4);
    assert_eq!(next_cap(s / 10, s, PassTime::Gpu(20.0), t10), s / 10, "never above what it was");
    assert_eq!(next_cap(s, s, PassTime::Gpu(1.0e9), t10), 1, "at least one step");
    // Nothing to go on: a 0, NaN, a negative or an endless time, a pass of no steps.
    for t in [PassTime::Gpu(0.0), PassTime::Gpu(f64::NAN), PassTime::Gpu(-1.0), PassTime::Completion(f64::INFINITY)] {
        assert_eq!(next_cap(s, s, t, t10), s, "{t:?}");
    }
    assert_eq!(next_cap(s, 0, PassTime::Gpu(5.0), t10), s);
}

#[test]
fn without_calibration_a_value_pass_never_grows_past_the_start_up_budget() {
    // Step 4 case 6 (RTX 3080, floatexp): a refresh opened at the start-up budget, and each GPU reading
    // of 0.1 ms (its pixels escaped early) doubled its cap, to 4.17e9 against 4e8.
    let startup = 400_000_000;
    let mut l = Limits::default();
    l.begin(10, startup, 0, 0);
    let mut sent = startup;
    for frame in 11..15 {
        l.sent(frame, sent, 0, 0);
        assert_eq!(l.timed(frame, PassTime::Gpu(0.1)), None);
        sent = pass_cap(l.cap, false, startup);
        assert_eq!(sent, startup, "no calibration: held, frame {frame}");
    }
    assert_eq!(l.cap, 2 * startup, "the cap the readings earned; each pass grows only from the one before");
    assert_eq!(pass_cap(l.cap, true, startup), 2 * startup, "calibrated: the readings size it");
    // A slow pass still makes it smaller, below the start-up budget (limit 4).
    l.sent(20, startup, 0, 0);
    assert_eq!(l.timed(20, PassTime::Gpu(20.0)), None);
    assert_eq!(pass_cap(l.cap, false, startup), startup / 2);
    assert_eq!(pass_cap(l.cap, true, startup), startup / 2);
    // A smaller start-up budget (the rate-derived guess fell) binds at once.
    assert_eq!(pass_cap(2 * startup, false, startup / 4), startup / 4);
}

#[test]
fn at_the_stop_a_value_pass_is_sized_for_any_pins_target() {
    let s = 1_000_000;
    const { assert!(STOP_PASS_TARGET_MS > PASS_TARGET_MS, "the stop's target is the larger") };
    let at_stop = |ms: f64| (s as f64 * STOP_PASS_TARGET_MS / ms) as u64;
    // A 12 ms pass: over the moving target, within the stop's.
    assert_eq!(next_cap(s, s, PassTime::Gpu(12.0), PASS_TARGET_MS), s * 10 / 12);
    assert_eq!(next_cap(s, s, PassTime::Gpu(12.0), STOP_PASS_TARGET_MS), at_stop(12.0));
    // A completion still cannot grow it there (limit 4), and twice the pass is still the most.
    assert_eq!(next_cap(s, s, PassTime::Completion(12.0), STOP_PASS_TARGET_MS), s);
    assert_eq!(next_cap(s, s, PassTime::Gpu(1.0), STOP_PASS_TARGET_MS), 2 * s);
    // The view's refreshes: moving, the moving target; at the stop, the stop's; once its picture is up,
    // the moving one again.
    let ms = |t: f64| (t * 1000.0) as u64;
    let mut l = Limits::default();
    assert!(!l.settling(true, true, Some(1), 9, ms(0.0)));
    l.begin(10, s, 0, 0);
    assert_eq!(l.timed(10, PassTime::Gpu(12.0)), None);
    assert_eq!(l.cap, s * 10 / 12, "moving");
    assert!(l.settling(true, false, Some(1), 9, ms(10.0)));
    l.begin(20, s, 0, 0);
    assert_eq!(l.timed(20, PassTime::Gpu(12.0)), None);
    assert_eq!(l.cap, at_stop(12.0), "at the stop");
    assert!(!l.settling(true, false, Some(9), 9, ms(20.0)));
    l.begin(30, s, 0, 0);
    assert_eq!(l.timed(30, PassTime::Gpu(12.0)), None);
    assert_eq!(l.cap, s * 10 / 12, "its picture up");
}

#[test]
fn the_drags_readings_fit_by_steps_and_by_iterations_whichever_is_smaller() {
    let mut d = DragReadings::default();
    assert_eq!(d.fit(7_081, 20.0), 0, "no reading");
    // Nothing to go on: a time of 0 (the RX 6800 XT's), an unusable one, no steps, unknown samples.
    d.add(3_852_064, 7_081, 0.0);
    d.add(3_852_064, 7_081, f64::NAN);
    d.add(0, 7_081, 2.0);
    d.add(3_852_064, 0, 2.0);
    assert_eq!(d, DragReadings::default());
    // Two passes of 2e6 steps at 1,000 samples (2,000 iterations each) in 10 ms.
    d.add(2_000_000, 1_000, 4.0);
    d.add(2_000_000, 1_000, 6.0);
    assert_eq!((d.steps, d.iters, d.ms), (4.0e6, 4_000.0, 10.0));
    assert_eq!(
        d.fit(1_000, 20.0),
        8_000_000,
        "at their own samples both agree"
    );
    // A pass of few samples runs at its iterations' pace: 8,000 iterations at 100 samples.
    assert_eq!(d.fit(100, 20.0), 800_000);
    // One of many is held to their steps a ms.
    assert_eq!(d.fit(1_000_000, 20.0), 8_000_000);
    assert_eq!(d.fit(0, 20.0), 0, "no samples");
}

#[test]
fn at_the_stop_a_value_refresh_starts_at_what_the_drags_readings_fit() {
    // As on PLUTO's RX 6800 XT (step 4 case 2), where the stop's refresh began at 3.85M steps and its
    // drag's readings fitted 6e7.
    let ms = |t: f64| (t * 1000.0) as u64;
    let px = 1_000;
    let mut l = Limits::default();
    assert!(!l.settling(true, true, Some(1), 9, ms(0.0)));
    l.begin(10, 1_000_000, px, 0);
    l.sent(11, 2_000_000, px, 0);
    // Moving, a reading grows the cap from its first pass, at most twice that pass (limit 4).
    assert_eq!(l.timed(10, PassTime::Gpu(2.0)), None);
    assert_eq!(l.cap, 2_000_000, "moving: from its own pass");
    assert_eq!(l.timed(11, PassTime::Gpu(3.0)), None);
    assert_eq!(l.cap, 4_000_000);
    let fit = l.drag.fit(px, STOP_PASS_TARGET_MS);
    assert_eq!(
        fit, 12_000_000,
        "3e6 steps in 5 ms at the drag's samples: 1.2e7 in 20"
    );
    // At the stop the refresh of the values stopped at starts at what they fit, not at its small
    // first pass.
    assert!(l.settling(true, false, Some(1), 9, ms(10.0)));
    l.begin(20, 3_852_064, px, 0);
    assert_eq!(l.cap, fit);
    // A reading within the stop's target keeps it there at least; one over it still shrinks it.
    l.sent(21, fit, px, 0);
    assert_eq!(l.timed(20, PassTime::Gpu(1.0)), None);
    assert!(l.cap >= fit);
    let before = l.cap;
    assert_eq!(l.timed(21, PassTime::Gpu(40.0)), None);
    assert!(l.cap < before && l.cap <= fit, "{} after {before}", l.cap);
    // A first pass larger than the fit keeps its own size.
    l.begin(30, 10 * fit, px, 0);
    assert_eq!(l.cap, 10 * fit);
}

#[test]
fn a_moving_refresh_starts_at_its_first_pass_and_a_new_motion_forgets_old_readings() {
    let ms = |t: f64| (t * 1000.0) as u64;
    let px = 7_081;
    let mut l = Limits::default();
    assert!(!l.settling(true, true, Some(1), 9, ms(0.0)));
    l.begin(10, 1_000_000, px, 0);
    assert_eq!(l.timed(10, PassTime::Gpu(1.0)), None);
    assert!(l.drag.ms > 0.0);
    l.begin(20, 1_000_000, px, 0);
    assert_eq!(l.cap, 1_000_000, "while moving, limit 2 as before");
    // Completions are no readings.
    l.sent(21, 1_000_000, px, 0);
    let had = l.drag;
    assert_eq!(l.timed(21, PassTime::Completion(1.0)), None);
    assert_eq!(l.drag, had);
    // Still, then moving again: the new motion's stop is sized by its own readings only.
    assert!(l.settling(true, false, Some(1), 9, ms(10.0)));
    assert!(l.drag.ms > 0.0, "the stop keeps the drag's");
    assert!(!l.settling(true, true, Some(1), 8, ms(20.0)));
    assert_eq!(l.drag, DragReadings::default(), "a new motion");
    assert!(l.settling(true, false, Some(1), 8, ms(30.0)));
    l.begin(40, 1_000_000, px, 0);
    assert_eq!(l.cap, 1_000_000, "no reading of its own: its first pass");
    // Stage 3 not applying forgets them too.
    l.drag.add(1_000_000, px, 1.0);
    assert!(!l.settling(false, true, Some(1), 8, ms(40.0)));
    assert_eq!(l.drag, DragReadings::default());
}

#[test]
fn a_value_refresh_that_ends_blank_at_the_stop_ends_the_stop() {
    let ms = |t: f64| (t * 1000.0) as u64;
    let mut l = Limits::default();
    assert!(!l.settling(true, true, Some(1), 9, ms(0.0)));
    // While moving, a blank is no stop's: nothing changes.
    l.ended_blank(9);
    assert!(!l.blank_stop && l.may_start(0));
    // At the stop, a blank of other values than those stopped at, or of none, changes nothing either.
    assert!(l.settling(true, false, Some(1), 9, ms(10.0)));
    l.ended_blank(8);
    l.ended_blank(0);
    assert!(l.settling(true, false, Some(1), 9, ms(20.0)));
    assert!(l.may_start(0));
    // Of the values stopped at: the stop is over, and no value refresh starts, in the frame it ended in
    // too (that frame was planned as a moving one).
    l.ended_blank(9);
    assert!(!l.may_start(0), "not in the frame it ended in");
    assert!(!l.settling(true, false, Some(1), 9, ms(30.0)), "the walk at rest draws them");
    assert!(!l.may_start(0), "nor after");
    // Until the view moves again; its next stop is planned as a moving one again.
    assert!(!l.settling(true, true, Some(1), 7, ms(40.0)));
    assert!(l.may_start(0));
    assert!(l.settling(true, false, Some(1), 7, ms(50.0)));
}

#[test]
fn a_pass_is_timed_by_its_reading_or_after_a_wait_by_its_completion() {
    let w = crate::tunables::PIN_PRICE_WAIT_FRAMES;
    let p = ValuePass {
        frame: 100,
        steps: 1,
        px: 1,
        refresh: 100,
        sent_us: 1_000_000,
        done_us: 0,
    };
    assert_eq!(pass_time(&p, Some(3.0), 101, 16.0), Some(PassTime::Gpu(3.0)), "a reading, at once");
    assert_eq!(pass_time(&p, None, 100 + 10 * w, 16.0), None, "not seen to have finished");
    let done = ValuePass { done_us: 1_080_000, ..p };
    assert_eq!(pass_time(&done, None, 100 + w - 1, 16.0), None, "its reading may still come");
    // 80 ms to its completion, less two 16 ms frames of the pipeline's.
    assert_eq!(pass_time(&done, None, 100 + w, 16.0), Some(PassTime::Completion(48.0)));
    assert_eq!(pass_time(&done, None, 100 + w, 50.0), Some(PassTime::Completion(0.0)), "never below 0");
    assert_eq!(pass_time(&done, Some(f64::NAN), 100 + w, 0.0), Some(PassTime::Completion(80.0)), "an unusable reading is none");
}

#[test]
fn a_refresh_cap_follows_its_own_passes_and_no_others() {
    let mut l = Limits::default();
    l.begin(10, 1_000, 0, 1_000);
    assert_eq!((l.refresh, l.cap), (10, 1_000), "it starts at its first pass");
    l.sent(12, 1_000, 0, 2_000);
    assert_eq!(l.timed(10, PassTime::Gpu(2.0)), None);
    assert_eq!(l.cap, 2_000, "the first pass's reading");
    // Another refresh begins at its own size, and a pass of the one before sizes nothing of it.
    l.begin(20, 500, 0, 3_000);
    assert_eq!(l.cap, 500);
    assert_eq!(l.timed(12, PassTime::Gpu(1.0)), None);
    assert_eq!(l.cap, 500, "a pass of the refresh before");
    assert!(l.untimed.iter().flatten().all(|p| p.frame != 12), "timed once");
    assert_eq!(l.timed(12, PassTime::Gpu(80.0)), None, "and never again");
    assert!(!l.cut_out);
    // A pass of 50 ms or more cuts out, once, and shrinks the cap: 500 x 10 / 50.
    assert_eq!(l.timed(20, PassTime::Completion(50.0)), Some(50.0));
    assert!(l.cut_out && !l.may_start(0));
    assert_eq!(l.cap, 100);
    // Just under it does not.
    let mut m = Limits::default();
    m.begin(30, 1_000, 0, 0);
    assert_eq!(m.timed(30, PassTime::Gpu(49.9)), None);
    assert!(!m.cut_out);
}

#[test]
fn passes_are_seen_to_finish_when_the_queue_is_empty() {
    let mut l = Limits { late: true, ..Default::default() };
    l.begin(10, 1_000, 0, 1_000);
    l.finished(900);
    assert!(!l.late, "a late pass is over");
    assert_eq!(l.untimed[0].map(|p| p.done_us), Some(1_000), "never before it went out");
    l.sent(11, 1_000, 0, 2_000);
    l.finished(5_000);
    let done: Vec<_> = l.untimed.iter().flatten().map(|p| (p.frame, p.done_us)).collect();
    assert_eq!(done, vec![(10, 1_000), (11, 5_000)], "a pass seen to finish keeps its time");
    // Full, the oldest goes.
    for f in 12..20 {
        l.sent(f, 1, 0, 0);
    }
    let frames: Vec<_> = l.untimed.iter().flatten().map(|p| p.frame).collect();
    assert_eq!(frames.len(), UNTIMED_MAX);
    assert!(frames.iter().all(|&f| f >= 20 - UNTIMED_MAX as u64), "{frames:?}");
}

#[test]
fn a_pass_is_late_only_in_the_queue_past_the_gates_wait() {
    assert!(is_late(1, 170_001, 170_000));
    assert!(!is_late(1, 170_000, 170_000));
    assert!(!is_late(0, 1_000_000, 170_000), "finished");
}

#[test]
fn tests_can_make_a_value_refresh_small() {
    use crate::render::frame_plan::value_side_scale as side;
    assert_eq!(side(true, 0.5, [1280, 800], 0), 0.5, "no limit");
    assert_eq!(side(true, 0.5, [1280, 800], 32), 32.0 / 1280.0);
    assert_eq!(side(true, 0.01, [1280, 800], 32), 0.01, "never larger than it would be");
    assert_eq!(side(true, 1.0, [600, 900], 450), 0.5, "by the longest side");
    assert_eq!(side(false, 0.5, [1280, 800], 32), 0.5, "only a frame that opens a value refresh");
    assert_eq!(cap_iters(0, 1_000), 0, "no cap");
    assert_eq!(cap_iters(10_000, 1_000), 10);
    assert_eq!(cap_iters(10, 1_000), 1, "at least one");
    assert_eq!(cap_iters(u64::MAX, 1), u32::MAX);
    assert_eq!(cap_iters(5, 0), 5);
}

#[test]
fn the_record_has_three_more_bits_of_its_own() {
    use seen::*;
    assert_eq!(motion_bits(false, false, false), 0);
    assert_eq!(motion_bits(true, false, false), VALUE_PIN);
    assert_eq!(motion_bits(false, true, false), VALUE_HELD);
    assert_eq!(motion_bits(false, false, true), VALUE_CUT);
    let all = [TRACKED, SET_DIFFERS, SHOWN_DIFFERS, SHOWN_UNKNOWN, REFRESH_DIFFERS, VALUE_PIN, VALUE_HELD, VALUE_CUT];
    assert_eq!(all.iter().fold(0u8, |a, b| a | b), u8::MAX, "eight bits, one each");
}

#[test]
fn the_record_names_the_held_pictures_values_while_one_is_shown() {
    // A hold over a snapshot shows the snapshot: its values, whatever the texture under it holds.
    assert_eq!(on_screen(true, true, Some(1), Some(7)), Some(1));
    // Not known whose the snapshot is (a second card's frame): not known.
    assert_eq!(on_screen(true, true, None, Some(7)), None);
    // A hold with no snapshot shows the texture live; no hold shows the texture.
    assert_eq!(on_screen(true, false, Some(1), Some(7)), Some(7));
    assert_eq!(on_screen(false, true, Some(1), Some(7)), Some(7));
    assert_eq!(on_screen(false, false, None, None), None);
}

#[test]
fn a_view_that_stops_is_planned_as_moving_until_a_picture_of_its_values_is_up() {
    let mut l = Limits::default();
    let ms = |t: f64| (t * 1000.0) as u64;
    // Moving: never.
    assert!(!l.settling(true, true, Some(1), 9, ms(0.0)));
    // The first still frame after motion, a picture of other values up: from now on.
    assert!(l.settling(true, false, Some(1), 9, ms(10.0)));
    assert!(l.settling(true, false, Some(1), 9, ms(20.0)));
    // Its picture up: over, and it stays over while the view is still.
    assert!(!l.settling(true, false, Some(9), 9, ms(30.0)));
    assert!(!l.settling(true, false, Some(1), 9, ms(40.0)));
    // Never past `SETTLE_MS`.
    assert!(!l.settling(true, true, Some(1), 9, ms(50.0)));
    assert!(l.settling(true, false, Some(1), 9, ms(60.0)));
    assert!(l.settling(true, false, None, 9, ms(60.0 + SETTLE_MS)));
    assert!(!l.settling(true, false, None, 9, ms(61.0 + SETTLE_MS)));
    // Its picture already up at the stop: not at all.
    let mut m = Limits::default();
    assert!(!m.settling(true, true, Some(9), 9, ms(0.0)));
    assert!(!m.settling(true, false, Some(9), 9, ms(10.0)));
    // A still view that never moved, or one this does not apply to: not at all.
    let mut n = Limits::default();
    assert!(!n.settling(true, false, Some(1), 9, ms(0.0)));
    assert!(!n.settling(false, true, Some(1), 9, ms(10.0)));
    assert!(!n.settling(false, false, Some(1), 9, ms(20.0)));
    assert!(!n.settling(true, true, Some(1), 0, ms(30.0)));
    assert!(!n.settling(true, false, Some(1), 0, ms(40.0)));
}

#[test]
fn a_value_refresh_at_the_stop_ends_once_its_picture_has_converged() {
    use crate::render::RefreshPolicy::{Converged, Full};
    assert_eq!(pin_policy(true, true, Full), Converged);
    // Any other refresh goes by the view's own policy.
    assert_eq!(pin_policy(true, false, Full), Full);
    assert_eq!(pin_policy(false, true, Full), Full);
    assert_eq!(pin_policy(false, false, Converged), Converged);
}

#[test]
fn a_walk_at_rest_shows_itself_over_a_value_picture_once_converged() {
    let top = 3764.0f32.to_bits();
    // PLUTO's RTX 3070 (2026-12-02): every escape by 3,764; past 1.25 times that, it shows itself.
    assert!(walk_converged(1300, 4849, 716_625, 716_625, top, 790));
    assert!(!walk_converged(1300, 4068, 716_625, 716_625, top, 790));
    // Only a reading of a pass sent after the snapshot: the snapshot's own frame and before are not the walk's.
    assert!(!walk_converged(790, 9000, 716_625, 716_625, top, 790));
    // Nothing escaped yet, or no range read: not yet.
    assert!(!walk_converged(1300, 9000, 0, 716_625, 0, 790));
    assert!(!walk_converged(1300, 9000, 5, 716_625, u32::MAX, 790));
    assert!(!walk_converged(1300, 9000, 5, 716_625, f32::NAN.to_bits(), 790));
}
