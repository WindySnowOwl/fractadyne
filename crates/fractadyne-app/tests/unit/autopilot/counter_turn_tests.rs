//! The counter-rotation of a Misiurewicz dive (design/view-rotation.md R4b): the view turns by
//! `arg λ` for every `log2|λ|` octaves of depth, from the angle it had when the dive locked on, and
//! the autopilot's tracked screen points turn with the content.

use super::*;
use fractadyne_core::{BigFloat, Viewport};

/// `c = i`: 45 degrees every 2.5 octaves (the self-test's Tan Lei check pins the sign).
#[test]
fn the_view_turns_by_the_twist_for_every_repeat() {
    let at = |l2: f64| misi_counter_turn(10.0, 20.0, l2, 2.5, 45.0).unwrap();
    assert_eq!(at(20.0), 10.0, "at the anchor, the anchor's angle");
    assert!((at(22.5) - 55.0).abs() < 1e-12, "one repeat deeper, one twist more: {}", at(22.5));
    assert!((at(21.25) - 32.5).abs() < 1e-12, "half a repeat, half a twist");
    assert!((at(32.5) - (10.0 + 225.0 - 360.0)).abs() < 1e-9, "wrapped into (-180, 180]: {}", at(32.5));
    assert_eq!(misi_counter_turn(0.0, 0.0, 5.0, 0.0, 45.0), None, "no repeat, no turn");
    assert_eq!(misi_counter_turn(0.0, 0.0, 5.0, f64::NAN, 45.0), None);
}

/// A tracked point turns with the content: the plane point under it before the turn is under it
/// after, by the viewport's own mapping.
#[test]
fn a_tracked_point_stays_on_its_content_through_a_turn() {
    let (w, h) = (1600.0, 1000.0);
    let mut vp = Viewport::new(w, h);
    vp.set_center_log2mag(BigFloat::from_f64(-0.1, 128), BigFloat::from_f64(0.9, 128), 12.0);
    vp.rotation = 20.0;
    for x in [(0.5, 0.5), (0.2, 0.7), (0.9, 0.1)] {
        let c = vp.pixel_to_complex(x.0 * w, x.1 * h);
        let mut turned = vp.clone();
        turned.rotation = 20.0 + 33.0;
        let y = after_turn(x, 33.0, w, h);
        let (px, py) = turned.complex_to_pixel(&c.0, &c.1);
        assert!((px - y.0 * w).abs() < 1e-6 && (py - y.1 * h).abs() < 1e-6, "{x:?} went to {y:?}, its content to ({px}, {py})");
    }
}
