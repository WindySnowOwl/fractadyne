//! The main view's rect in a screenshot (`main_view_rect_px`, stage 3 step 4 case 4): the whole canvas, or in the
//! dual view the set's pane, so the walk holds the set's pane, not both, against an export of the set's view.

use super::*;

#[test]
fn a_single_view_is_the_whole_canvas() {
    let canvas = [312, 40, 1600, 1100];
    assert_eq!(main_view_rect_px(canvas, false, [800.0, 1100.0]), canvas);
}

#[test]
fn the_dual_view_takes_the_set_pane_at_the_canvas_top_left() {
    let canvas = [312, 40, 1600, 1100];
    // The pane's viewport is sized from its logical rect times the scale, so not always whole.
    assert_eq!(
        main_view_rect_px(canvas, true, [795.5, 1100.0]),
        [312, 40, 796, 1100]
    );
    assert_eq!(
        main_view_rect_px(canvas, true, [795.4, 1099.6]),
        [312, 40, 795, 1100]
    );
}

#[test]
fn the_pane_never_reaches_past_the_canvas() {
    let canvas = [0, 0, 640, 480];
    assert_eq!(
        main_view_rect_px(canvas, true, [700.0, 500.0]),
        [0, 0, 640, 480]
    );
    assert_eq!(main_view_rect_px(canvas, true, [-3.0, 0.0]), [0, 0, 0, 0]);
}
