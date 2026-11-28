//! The view's rotation dial (design/view-rotation.md R4): its needle is the picture's top, so a press
//! straight above the center is unturned, to the left a quarter turn counterclockwise, below half a
//! turn, to the right a quarter turn clockwise.

use super::view_turn_at;
use egui::pos2;

#[test]
fn the_pointer_on_the_dial_is_where_the_pictures_top_goes() {
    let c = pos2(50.0, 50.0);
    let at = |x: f32, y: f32| view_turn_at(c, pos2(x, y)).unwrap();
    assert!(at(50.0, 40.0).abs() < 1e-4, "above: unturned, {}", at(50.0, 40.0));
    assert!((at(40.0, 50.0) - 90.0).abs() < 1e-4, "left: 90, {}", at(40.0, 50.0));
    assert!((at(60.0, 50.0) + 90.0).abs() < 1e-4, "right: -90, {}", at(60.0, 50.0));
    assert!((at(50.0, 60.0).abs() - 180.0).abs() < 1e-4, "below: half a turn, {}", at(50.0, 60.0));
    assert_eq!(view_turn_at(c, c), None, "the center says nothing");
}
