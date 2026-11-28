//! The turning drag (Ctrl+drag, design/view-rotation.md R4): the picture follows the pointer round
//! the view's center, counterclockwise on screen positive, the short way round, and nothing near the
//! center where the angle means nothing.

use super::drag_turn_degrees;
use egui::{pos2, vec2};

#[test]
fn a_drag_round_the_center_turns_the_view_with_it() {
    let c = pos2(400.0, 300.0);
    // From the right of the center to above it: a quarter turn counterclockwise on screen (y down).
    let t = drag_turn_degrees(c, pos2(400.0, 200.0), pos2(400.0, 200.0) - pos2(500.0, 300.0)).unwrap();
    assert!((t - 90.0).abs() < 1e-9, "{t}");
    // Back again: clockwise, negative.
    let t = drag_turn_degrees(c, pos2(500.0, 300.0), pos2(500.0, 300.0) - pos2(400.0, 200.0)).unwrap();
    assert!((t + 90.0).abs() < 1e-9, "{t}");
    // A small move across the left of the center (from just above to just below the -x axis) is a
    // small turn counterclockwise, not nearly a whole one clockwise.
    let (a, b) = (pos2(300.0, 299.0), pos2(300.0, 301.0));
    let t = drag_turn_degrees(c, b, b - a).unwrap();
    assert!(t > 0.0 && t < 2.0, "{t}");
    // A move straight out from the center turns nothing.
    let t = drag_turn_degrees(c, pos2(600.0, 300.0), vec2(100.0, 0.0)).unwrap();
    assert!(t.abs() < 1e-12, "{t}");
}

#[test]
fn near_the_center_the_drag_does_not_turn() {
    let c = pos2(400.0, 300.0);
    assert_eq!(drag_turn_degrees(c, pos2(403.0, 300.0), vec2(-50.0, 0.0)), None, "ends at the center");
    assert_eq!(drag_turn_degrees(c, pos2(500.0, 300.0), vec2(98.0, 0.0)), None, "starts at the center");
}
