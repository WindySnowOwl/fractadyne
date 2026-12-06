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
