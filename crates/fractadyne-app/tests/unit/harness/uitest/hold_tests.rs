//! Case 7's holds (`UiHold`, stage 3 step 4): the walk's own holds of the UI thread fall where planned, so a run whose
//! check passes held what it says it held.

use super::*;
use crate::UiPointer::{FormulaTrackMove, FormulaTrackPress, FormulaTrackRelease};

/// The long drag's events as `uitest_queue_long_drag` feeds them, one a frame, then `after` frames with nothing to
/// feed: each frame's hold, ms.
fn drag(h: &mut UiHold, after: usize) -> Vec<u64> {
    let mut fed = vec![FormulaTrackMove(0.6), FormulaTrackPress(0.6)];
    fed.extend((1..=UITEST_LONG_DRAG).map(|_| FormulaTrackMove(0.5)));
    fed.extend([FormulaTrackMove(0.25), FormulaTrackRelease(0.25)]);
    let mut ms: Vec<u64> = fed.into_iter().map(|p| h.frame(Some(p))).collect();
    ms.extend((0..after).map(|_| h.frame(None)));
    ms
}

#[test]
fn the_held_step_holds_a_second_on_every_30th_move_and_on_the_3_frames_after_the_release() {
    let mut h = UiHold::for_step(&StepKind::Screen(Screen::FormulaSliderDeepHeld)).unwrap();
    let ms = drag(&mut h, 10);
    let at: Vec<usize> = ms
        .iter()
        .enumerate()
        .filter(|(_, m)| **m > 0)
        .map(|(i, _)| i)
        .collect();
    // Frame 0 feeds the first move, 1 the press, k + 1 the drag's k-th move; then the last move and the release.
    let release = UITEST_LONG_DRAG + 3;
    assert_eq!(
        at,
        vec![31, 61, 91, 121, 151, release + 1, release + 2, release + 3]
    );
    assert!(ms.iter().all(|m| *m == 0 || *m == UITEST_HOLD_MS), "{ms:?}");
    assert_eq!(
        h.holds as usize,
        UITEST_LONG_DRAG / UITEST_HOLD_EVERY + UITEST_HOLD_AFTER as usize
    );
}

#[test]
fn the_slow_step_holds_every_frame_from_the_press_on_and_none_before() {
    let mut h = UiHold::for_step(&StepKind::Screen(Screen::FormulaSliderDeepSlow)).unwrap();
    let ms = drag(&mut h, 10);
    assert_eq!(ms[0], 0, "before the press");
    assert!(ms[1..].iter().all(|m| *m == UITEST_HOLD_FRAME_MS), "{ms:?}");
    assert_eq!(h.holds as usize, ms.len() - 1);
    // The step's check asks for more holds than the drag has moves.
    assert!(h.holds as usize > UITEST_LONG_DRAG);
}

#[test]
fn other_steps_hold_nothing_and_the_gap_leaves_out_only_what_was_held() {
    assert!(UiHold::for_step(&StepKind::Screen(Screen::FormulaSliderDeepLong)).is_none());
    assert!(UiHold::for_step(&StepKind::Screen(Screen::FormulaSliderDeepFe)).is_none());
    let mut h = UiHold::default();
    h.took(1000.5);
    h.took(2.25);
    assert_eq!(std::mem::take(&mut h.unseen_ms), 1002.75);
    h.took(0.5);
    assert_eq!(h.unseen_ms, 0.5);
    assert_eq!(h.held_ms, 1003.25);
}

#[test]
fn the_held_steps_waits_leave_out_its_holds_and_the_slow_steps_do_not() {
    let t0 = Instant::now();
    let at = |ms: u64| t0 + std::time::Duration::from_millis(ms);
    let mut held = UiHold::for_step(&StepKind::Screen(Screen::FormulaSliderDeepHeld)).unwrap();
    held.took_at(at(1_000), 1_000.0);
    held.took_at(at(2_010), 1_000.0);
    // The holds that ended after a wait began are left out of it; one that ended before, or as it began, is not.
    assert_eq!(held.held_out_of_waits(at(500)), 2_000.0);
    assert_eq!(held.held_out_of_waits(at(1_000)), 1_000.0);
    assert_eq!(held.held_out_of_waits(at(2_010)), 0.0);
    // Quiet since 0.5 s: at 2.6 s that is 2.1 s of wall clock, 0.1 s of it the app's own, so not yet quiet.
    assert!((quiet_ms(at(2_600), at(500), Some(&held)) - 100.0).abs() < 1e-6);
    assert!(quiet_ms(at(2_600), at(500), Some(&held)) < UITEST_QUIET_MS);
    // The slow step's holds are its frames' slowness: they stay in its waits.
    let mut slow = UiHold::for_step(&StepKind::Screen(Screen::FormulaSliderDeepSlow)).unwrap();
    slow.took_at(at(1_000), 30.0);
    assert_eq!(slow.held_out_of_waits(at(500)), 0.0);
    assert!((quiet_ms(at(2_600), at(500), Some(&slow)) - 2_100.0).abs() < 1e-6);
    assert!((quiet_ms(at(2_600), at(500), None) - 2_100.0).abs() < 1e-6);
}

#[test]
fn a_screenshot_reply_is_waited_for_longer_by_the_held_steps_holds_since_it_was_asked_for() {
    let t0 = Instant::now();
    let at = |ms: u64| t0 + std::time::Duration::from_millis(ms);
    // Asked for at 10 s: without holds the reply is waited for until 12 s.
    let deadline = at(10_000 + UITEST_SHOT_REPLY_MS);
    assert_eq!(shot_deadline(deadline, None), deadline);
    let mut held = UiHold::for_step(&StepKind::Screen(Screen::FormulaSliderDeepHeld)).unwrap();
    held.took_at(at(9_000), 1_000.0); // before it was asked for: not left out
    held.took_at(at(11_000), 1_000.0);
    held.took_at(at(12_000), 1_000.0);
    assert_eq!(shot_deadline(deadline, Some(&held)), at(14_000));
    let mut slow = UiHold::for_step(&StepKind::Screen(Screen::FormulaSliderDeepSlow)).unwrap();
    slow.took_at(at(11_000), 30.0);
    assert_eq!(shot_deadline(deadline, Some(&slow)), deadline);
}
