//! What is known of the app's own GPU work when a view's frame is sent (`other_work`).

use super::{OtherWork, STRETCH_US};

#[test]
fn nothing_is_ahead_until_something_is_sent() {
    let mut w = OtherWork::default();
    assert_eq!(w.ahead_of(0), 0);
    assert_eq!(w.ahead_of(1_000), 0);
    assert_eq!(w.finished(), None);
}

#[test]
fn a_job_is_ahead_of_every_frame_sent_before_it_was_seen_to_finish() {
    let mut w = OtherWork::default();
    let finish = w.send(1_000);
    // Unfinished: ahead of whatever is sent.
    assert_eq!(w.ahead_of(1_200), 1);
    assert_eq!(w.finished(), None);
    finish(900_000);
    // Frames sent before it was seen to finish had waited behind it; a later one had not.
    assert_eq!(w.ahead_of(1_200), 1);
    assert_eq!(w.ahead_of(900_000), 1);
    assert_eq!(w.ahead_of(900_001), 0);
    // It is reported once, as long as it took to come back.
    assert_eq!(w.finished(), Some(899.0));
    assert_eq!(w.finished(), None);
}

#[test]
fn jobs_that_overlap_are_one_stretch_and_the_next_after_a_gap_is_another() {
    let mut w = OtherWork::default();
    let first = w.send(0);
    let second = w.send(10);
    first(500);
    assert_eq!(w.ahead_of(600), 1, "the second is unfinished");
    let third = w.send(700);
    second(800);
    assert_eq!(w.ahead_of(850), 1, "so is the third, sent while the second was");
    third(900);
    assert_eq!(w.ahead_of(860), 1);
    assert_eq!(w.ahead_of(901), 0);
    assert_eq!(w.finished(), Some(0.2));
    // All of it finished: the next job begins a stretch of its own.
    let fourth = w.send(1_000);
    assert_eq!(w.ahead_of(1_001), 2);
    fourth(1_100);
    assert_eq!(w.ahead_of(1_050), 2);
}

#[test]
fn a_stretch_excuses_nothing_sent_long_after_it_began() {
    // Sheets sent on top of one another without end: the watchdog's limit, and no more.
    let mut w = OtherWork::default();
    let mut open = vec![w.send(5)];
    for k in 1..10 {
        open.push(w.send(5 + k * 400_000));
        open.remove(0)(5 + k * 400_000 + 1);
    }
    assert_eq!(w.ahead_of(5 + STRETCH_US), 1);
    assert_eq!(w.ahead_of(6 + STRETCH_US), 0);
}
