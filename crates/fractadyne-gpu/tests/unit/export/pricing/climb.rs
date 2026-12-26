//! `climb_ask`: how far a tile that runs whole may step up from a pass that left points over.

use super::*;

/// One mirror's price for one iteration along one chain in df32, with its margin of four.
const SERIAL: f64 = 0.09;
const OPEN: u32 = 4_444;

/// What a chain costs that nears no mirror for its first `ask` iterations and meets one at every step
/// after them: the pass `next` asks for, in ms, on a card `slow` times the RTX 3080.
fn worst(ask: u32, next: u32, ms: f64, slow: f64) -> f64 {
    let met = (ms / f64::from(ask) * CLIMB_RISE).min(SERIAL / 4.0 * slow).max(ms / f64::from(ask));
    ms + f64::from(next - ask) * met
}

/// Every pass of a climb to `full` at `per` ms an iteration: its counts.
fn climb(per: f64, full: u32) -> Vec<u32> {
    let mut at = vec![OPEN];
    while let Some(n) = climb_ask(*at.last().unwrap(), full, per * f64::from(*at.last().unwrap()), SERIAL) {
        assert!(n > *at.last().unwrap() && n <= full, "{at:?} then {n}");
        at.push(n);
        assert!(at.len() < 20, "a climb that never ends: {at:?}");
    }
    at
}

#[test]
fn a_view_whose_points_are_cheap_reaches_its_whole_count() {
    // The RTX 3070 at a stripes view with one mirror (2026-12-25): 16 ms for 4,400 iterations.
    let at = climb(16.0 / 4_400.0, 100_000);
    assert_eq!(at.last(), Some(&100_000), "{at:?}");
    assert!(at.len() <= 5, "in a few passes: {at:?}");
}

#[test]
fn no_pass_nears_the_watchdog_even_if_every_later_step_meets_the_mirror() {
    for slow in [0.5, 1.0, 2.0, 4.0] {
        for per in [0.0005, 0.0036, 0.01, 0.0226].map(|p| p * slow) {
            let at = climb(per, 1_000_000);
            for w in at.windows(2) {
                let ms = worst(w[0], w[1], per * f64::from(w[0]), slow);
                assert!(ms <= CLIMB_WORST_MS + 1.0, "{ms:.0} ms from {w:?} at {per} ms, {slow}x");
                assert!(per * f64::from(w[1]) <= CHUNK_HOT_MS + 1.0, "{w:?} at {per} ms");
            }
        }
    }
}

#[test]
fn a_chain_at_the_mirrors_own_price_stops_where_one_pass_is_full() {
    // Every step meets the mirror: about 17,700 iterations are 400 ms, and there it ends.
    let at = climb(0.0226, 100_000);
    assert!((12_000..=17_700).contains(at.last().unwrap()), "{at:?}");
    // Already at the bound, or at the count asked for: no step.
    assert_eq!(climb_ask(OPEN, 100_000, 400.0, SERIAL), None);
    assert_eq!(climb_ask(100_000, 100_000, 1.0, SERIAL), None);
    // The last step to the count asked for may be a small one.
    assert_eq!(climb_ask(99_000, 100_000, 99.0, SERIAL), Some(100_000));
}

#[test]
fn a_pass_the_clock_missed_is_priced_as_the_request_is() {
    for ms in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(climb_ask(OPEN, 100_000, ms, SERIAL), None, "{ms}: at the full price it is full already");
    }
}
