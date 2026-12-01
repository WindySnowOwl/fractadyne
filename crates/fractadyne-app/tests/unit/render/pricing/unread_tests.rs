//! `view_shown`, `unread_since` and `unread_too_long`: what the check for lost GPU readings waits for.

use super::*;

/// The frames the wall-clock fallback waits before it turns on.
const LIMIT: u64 = 30;

/// Plays frames 1 to `end` of one view: in frame f it is drawn if `drawn(f)`, the GPU ran the pass
/// `pass(f)` in it, and a reading came if `read(f)`. The check runs at each frame's start, on what the
/// frame before drew, as `update` does. Returns the frames at which it found a reading overdue.
fn play(end: u64, drawn: impl Fn(u64) -> bool, pass: impl Fn(u64) -> bool, read: impl Fn(u64) -> bool) -> Vec<u64> {
    let (mut last_drawn, mut ran, mut reading, mut shown, mut since) = (0, None, 0, None::<u64>, None);
    let mut overdue = Vec::new();
    for now in 1..=end {
        // What frame `now` did, seen at the start of the next one, whose `frame_idx` is still `now`.
        if drawn(now) {
            last_drawn = now;
            if pass(now) {
                ran = Some(now);
            }
        }
        shown = view_shown(last_drawn, now).then(|| shown.unwrap_or(now));
        since = unread_since(since, ran, reading, shown);
        if read(now) {
            (reading, since) = (now, None);
        }
        if unread_too_long(since, now, LIMIT) {
            overdue.push(now);
        }
    }
    overdue
}

#[test]
fn a_view_on_screen_whose_reading_never_comes_is_overdue_after_the_limit() {
    // One pass at frame 10, nothing read: overdue from frame 40 on.
    let o = play(60, |_| true, |f| f == 10, |_| false);
    assert_eq!((o.first(), o.len()), (Some(&40), 21), "{o:?}");
}

#[test]
fn a_view_whose_readings_come_is_never_overdue() {
    // A pass every frame, read three frames later: a settling view's shape.
    assert_eq!(play(200, |_| true, |_| true, |f| f > 3), Vec::<u64>::new());
    // A pass every 25 frames, and its reading after 20: within the limit each time.
    assert_eq!(play(200, |_| true, |f| f % 25 == 1, |f| f % 25 == 21), Vec::<u64>::new());
}

#[test]
fn an_idle_view_is_never_overdue() {
    assert_eq!(play(500, |_| true, |f| f == 1, |f| f == 4), Vec::<u64>::new());
    assert_eq!(play(500, |_| true, |_| false, |_| false), Vec::<u64>::new());
}

#[test]
fn a_view_hidden_with_its_pass_out_waits_for_nothing() {
    // Drawn to frame 10, whose pass was never read (a closed dual view's second pane).
    assert_eq!(play(500, |f| f <= 10, |f| f == 10, |_| false), Vec::<u64>::new());
    // ⭐The rule it replaces: counting from that pass, hidden or not, it was overdue from frame 40 on.
    let old = (1..=500u64).filter(|&f| unread_too_long((f >= 10).then_some(10), f, LIMIT)).count();
    assert_eq!(old, 461);
}

#[test]
fn a_view_back_on_screen_counts_from_its_return() {
    // Hidden from frame 11 to 100 with frame 10's pass out. Its reading comes 3 frames after it is
    // back: never overdue, though the pass itself is 93 frames old by then.
    assert_eq!(play(200, |f| f <= 10 || f > 100, |f| f == 10, |f| f == 104), Vec::<u64>::new());
    // It never comes: overdue, 30 frames after the return (frame 101).
    let o = play(200, |f| f <= 10 || f > 100, |f| f == 10, |_| false);
    assert_eq!(o.first(), Some(&131), "{o:?}");
}

#[test]
fn a_few_frames_undrawn_do_not_hide_a_view() {
    // Two in three frames drawn: a reading that never comes is still overdue.
    let o = play(60, |f| f % 3 != 0, |f| f == 10, |_| false);
    assert_eq!(o.first(), Some(&40), "{o:?}");
    assert!(view_shown(10, 12) && !view_shown(10, 13));
    assert!(!view_shown(0, 1), "never drawn");
}

#[test]
fn only_a_pass_after_the_last_reading_is_waited_for() {
    assert_eq!(unread_since(None, Some(20), 20, Some(1)), None);
    assert_eq!(unread_since(None, Some(21), 20, Some(1)), Some(21));
    // A pass that iterated nothing (`None` here) has no reading to wait for.
    assert_eq!(unread_since(None, None, 20, Some(1)), None);
    // The first one out stays the one counted from.
    assert_eq!(unread_since(Some(21), Some(40), 20, Some(1)), Some(21));
}
