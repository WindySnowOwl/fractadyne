//! A slider shown over a value the app set leaves the value as it is (`kept_slider`); egui's default
//! slider rounds it to the decimals shown, every frame, untouched (2026-12-09: a view turned -126.7°
//! held a black frame).

use super::kept_slider;

/// The value after one frame that shows the slider `make` builds over it, no input.
fn after_a_frame(start: f64, make: impl for<'a> Fn(&'a mut f64) -> egui::Slider<'a>) -> f64 {
    let ctx = egui::Context::default();
    let mut v = start;
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add(make(&mut v));
        });
    });
    v
}

#[test]
fn a_slider_shown_leaves_the_value_as_the_app_set_it() {
    let turned = fractadyne_core::wrap_rotation(-126.7);
    assert_ne!(
        turned, -126.7,
        "wrap_rotation's -126.7 is not the decimal's"
    );
    // The bug: egui's default writes the shown rounding back with nobody touching the slider. (If this
    // fails, egui changed, and the comment on `kept_slider` with it.)
    let rounded = after_a_frame(turned, |v| {
        egui::Slider::new(v, -180.0..=180.0).fixed_decimals(1)
    });
    assert_eq!(rounded, -126.7, "egui's default slider rewrote the value");
    // The view's turn kept, and so a trap center placed on a cycle point, past its third decimal.
    assert_eq!(
        after_a_frame(turned, |v| kept_slider(v, -180.0..=180.0, 1)),
        turned
    );
    let cycle_point = 1.324_717_957_244_746;
    assert_eq!(
        after_a_frame(cycle_point, |v| kept_slider(v, -2.0..=2.0, 3)),
        cycle_point
    );
    // A value past the range, as a view file may hold one, kept too (only an edit is clamped).
    assert_eq!(after_a_frame(7.5, |v| kept_slider(v, -2.0..=2.0, 3)), 7.5);
}
