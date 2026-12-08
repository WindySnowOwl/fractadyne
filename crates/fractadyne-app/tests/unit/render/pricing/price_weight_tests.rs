//! `priced_px`, `priced_steps`, `unpriced_steps` and `price_w_jumped`: a trap frame's pixels as the
//! live budget prices them (the live half of the trap windows, 2026-12-08).

use super::*;

/// A frame without a trap is priced exactly as before: every helper is the identity at weight 1,
/// whatever the count, and so at a weight below 1 or one that is not a number.
#[test]
fn weight_one_changes_nothing() {
    for px in [0u64, 1, 7, 2_073_600, 8_294_400, u64::MAX / 3, u64::MAX] {
        for w in [1.0, 0.5, 0.0, -2.0, f64::NAN, f64::INFINITY] {
            assert_eq!(priced_px(px, w), px, "px {px} at w {w}");
            assert_eq!(priced_steps(px, w), px, "steps {px} at w {w}");
            assert_eq!(unpriced_steps(px, w), px, "budget {px} at w {w}");
        }
    }
    assert_eq!(priced_u32(u32::MAX, 1.0), u32::MAX);
}

/// A step that costs `w` plain steps makes each pixel `w` pixels, rounded up (never cheaper than it
/// costs), and a budget buys `1/w` of its steps, rounded down (never more than it pays for).
#[test]
fn a_dear_step_prices_up_and_buys_down() {
    assert_eq!(priced_px(1_000, 97.5), 97_500);
    assert_eq!(priced_px(3, 1.5), 5);
    assert_eq!(unpriced_steps(97_500, 97.5), 1_000);
    assert_eq!(unpriced_steps(10, 3.0), 3);
    // Round trip: a tile sized from the unpriced budget, priced again, never exceeds the budget.
    for (budget, w) in [(4.0e8 as u64, 193.0), (1_234_567, 7.3), (99, 2.5)] {
        assert!(
            priced_steps(unpriced_steps(budget, w), w) <= budget,
            "{budget} at {w}"
        );
    }
    // Saturates rather than wrapping.
    assert_eq!(priced_px(u64::MAX, 2.0), u64::MAX);
    assert_eq!(priced_u32(u32::MAX, 2.0), u32::MAX);
}

/// The budget is marked unmeasured when the price moves by more than a quarter either way, and
/// only then; a weight under 1 counts as 1.
#[test]
fn a_jump_is_a_quarter_either_way() {
    assert!(!price_w_jumped(1.0, 1.0));
    assert!(!price_w_jumped(1.0, 1.25));
    assert!(price_w_jumped(1.0, 1.26));
    assert!(price_w_jumped(97.0, 1.0));
    assert!(price_w_jumped(1.0, 97.0));
    assert!(!price_w_jumped(100.0, 90.0));
    assert!(price_w_jumped(100.0, 79.0));
    assert!(!price_w_jumped(0.5, 1.0));
}
