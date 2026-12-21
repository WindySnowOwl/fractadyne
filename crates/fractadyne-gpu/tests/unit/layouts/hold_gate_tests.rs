//! `serves_hold`: the one rule by which the display serves the hold snapshot instead of the live
//! texture (the frame's gate, the kept picture's inputs and `paint`).

use super::*;

#[test]
fn a_verified_snapshot_of_the_named_view_is_served_while_the_app_holds() {
    assert!(serves_hold(true, true, Some(true)));
}

#[test]
fn without_the_hold_the_live_texture_shows() {
    assert!(!serves_hold(false, true, Some(true)));
}

#[test]
fn a_snapshot_the_app_no_longer_verifies_is_not_served() {
    // Stage 3's reveal: the walk at rest has converged, so its coarse value picture gives way to it.
    assert!(!serves_hold(true, false, Some(true)));
}

#[test]
fn a_snapshot_of_another_view_is_not_served() {
    assert!(!serves_hold(true, true, Some(false)));
}

#[test]
fn with_no_snapshot_there_is_nothing_to_serve() {
    assert!(!serves_hold(true, true, None));
    assert!(!serves_hold(true, false, None));
}
