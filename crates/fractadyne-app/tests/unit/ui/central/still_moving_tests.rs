use super::*;
use std::time::Duration;

/// What a frame that finds a view last changed at `changed` answers at `now`, and how long after it
/// egui will draw the next one. The first passes of a context ask for more on their own.
fn asked(changed: f64, now: f64) -> (bool, Duration) {
    let ctx = egui::Context::default();
    for _ in 0..4 {
        let _ = ctx.run(egui::RawInput::default(), |_| {});
    }
    let mut moving = false;
    let out = ctx.run(egui::RawInput::default(), |ctx| moving = still_moving(ctx, changed, now));
    (moving, out.viewport_output[&egui::ViewportId::ROOT].repaint_delay)
}

/// A view just opened was drawn rough, as moving, and nothing asked for the frame that finds it at
/// rest: it stayed rough until the next input (2026-12-25).
#[test]
fn a_frame_that_finds_a_view_moving_asks_for_the_one_that_will_not() {
    let settle = Duration::from_secs_f64(SETTLE_DELAY);
    let (moving, delay) = asked(10.0, 10.0);
    assert!(moving && delay <= settle, "just changed: {moving}, next frame in {delay:?}");
    let (moving, delay) = asked(10.0, 10.0 + SETTLE_DELAY * 0.75);
    assert!(moving && delay <= settle / 4, "three quarters on: {moving}, next frame in {delay:?}");
}

#[test]
fn a_view_at_rest_asks_for_nothing() {
    for since in [SETTLE_DELAY, 1.0, 1.0e6, f64::INFINITY] {
        let (moving, delay) = asked(-since, 0.0);
        assert!(!moving && delay == Duration::MAX, "{since} s on: {moving}, next frame in {delay:?}");
    }
}

/// A clock behind the change (a step that sets it ahead) neither panics nor sleeps longer than the
/// settle takes.
#[test]
fn a_change_ahead_of_the_clock_waits_one_settle_at_most() {
    let (moving, delay) = asked(1.0e9, 0.0);
    assert!(moving && delay <= Duration::from_secs_f64(SETTLE_DELAY), "{moving}, next frame in {delay:?}");
}

/// Both ways a view is drawn (alone, and as a pane of the dual view) ask through [`still_moving`]:
/// a comparison of their own would bring the sleep back.
#[test]
fn the_views_leave_the_settle_to_still_moving() {
    let src = include_str!("../../../../src/ui/central.rs");
    assert_eq!(src.matches("still_moving(ctx, self.pointer.settle_t[").count(), 2);
    assert_eq!(src.matches("< SETTLE_DELAY").count(), 1, "only still_moving compares with it");
}
