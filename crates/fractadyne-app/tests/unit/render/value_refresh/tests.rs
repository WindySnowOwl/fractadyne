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
