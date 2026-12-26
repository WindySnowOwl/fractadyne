use super::{
    inside_fit_map, trap_dist_feed, trap_window_feed, value_window_feed, ReadingRank, ValueReading, INSIDE_FIT_CYCLES, TRAP_WINDOW_BREAK,
    TRAP_WINDOW_HOLD,
};

const STILL: ValueReading = ValueReading { at_rest: true, whole: true, rank: ReadingRank::Ordinary };

/// ⭐A view come to rest takes its first whole reading as it is, however near the window it moved with:
/// kept within the 5%, one view had other colors by each way there (2026-12-25, the measured pair).
#[test]
fn a_view_come_to_rest_takes_its_own_window() {
    let (moved, own) = ((47.7384, 48.8092), (47.7227, 48.8395));
    assert_eq!(trap_window_feed(Some(moved), own, false), moved, "the pair is within the 5%");
    assert_eq!(value_window_feed(Some(moved), own, false, STILL), own);
    // Moving, or part-way through its walk, it lags as before.
    assert_eq!(value_window_feed(Some(moved), own, false, ValueReading { at_rest: false, ..STILL }), moved);
    assert_eq!(value_window_feed(Some(moved), own, false, ValueReading { whole: false, ..STILL }), moved);
    // Taken at rest on this view, the window holds through supersampling's wobble.
    assert_eq!(value_window_feed(Some(own), moved, true, STILL), own);
}

/// A finished picture's reading is taken however the window was held, and no later one moves it, not even
/// past the 25%; a window of another view gives way.
#[test]
fn a_finished_picture_decides_the_window_once() {
    let (rough, own, wide) = ((27.6603, 37.1522), (27.2947, 37.1138), (20.0, 60.0));
    let decides = ValueReading { rank: ReadingRank::Decides, ..STILL };
    let decided = ValueReading { rank: ReadingRank::Decided, ..STILL };
    assert_eq!(value_window_feed(Some(rough), own, true, decides), own);
    assert_eq!(value_window_feed(Some(own), wide, true, decided), own);
    assert_eq!(value_window_feed(Some(own), wide, true, STILL), wide, "without it, past the 25%");
    assert_eq!(value_window_feed(Some(rough), own, false, decided), own);
    assert_eq!(value_window_feed(None, own, true, decided), own);
}

/// The first reading is taken as it is, held or not.
#[test]
fn the_first_reading_is_the_window() {
    assert_eq!(trap_window_feed(None, (0.83, 4.88), false), (0.83, 4.88));
    assert_eq!(trap_window_feed(None, (0.83, 4.88), true), (0.83, 4.88));
}

/// ⭐A view at rest: supersampling moves the samples, the quantiles wobble by a bucket (1/16) or
/// two, and the window must not follow, or every frame would be a new palette map and the average
/// would restart for ever.
#[test]
fn a_wobble_of_a_bucket_or_two_keeps_the_window() {
    let held = (0.83, 4.88);
    for new in [(0.83 + 1.0 / 16.0, 4.88), (0.83, 4.88 - 2.0 / 16.0), (0.80, 4.95)] {
        assert_eq!(trap_window_feed(Some(held), new, false), held, "{new:?}");
        assert_eq!(trap_window_feed(Some(held), new, true), held, "{new:?}");
    }
}

/// ⭐⭐The reading that never let the spinner stop (2026-11-07): a Multibrot 8 view at 2^79 read
/// its window's top as 14.58 and 14.89 by turns, 6.5% of the window, past the 5% hold. At rest on
/// that view the window holds through the flip, both ways.
#[test]
fn at_rest_a_tail_quantile_flipping_between_two_buckets_keeps_the_window() {
    let a = (10.000356, 14.58);
    let b = (10.000357, 14.8925);
    // Not held (moving), the flip is a move of the view as far as the 5% rule can tell.
    assert_eq!(trap_window_feed(Some(a), b, false), b);
    // Held, it is the same picture.
    assert_eq!(trap_window_feed(Some(a), b, true), a);
    assert_eq!(trap_window_feed(Some(b), a, true), b);
}

/// Held, a reading that moves an end by more than a quarter of the window is another picture (a
/// window taken before the reference arrived), and replaces it.
#[test]
fn at_rest_a_different_picture_still_replaces_the_window() {
    let held = (10.0, 14.6);
    let past = 1.2 * TRAP_WINDOW_BREAK * (held.1 - held.0);
    assert_eq!(trap_window_feed(Some(held), (held.0, held.1 + past), true), (held.0, held.1 + past));
    assert_eq!(trap_window_feed(Some(held), (2.0, 9.0), true), (2.0, 9.0));
}

/// A real change of view moves an end by more than the hold, and the window follows it.
#[test]
fn a_change_of_view_moves_the_window() {
    let held = (0.83, 4.88);
    let span = held.1 - held.0;
    let past = 1.5 * TRAP_WINDOW_HOLD * span;
    assert_eq!(trap_window_feed(Some(held), (held.0 + past, held.1), false), (held.0 + past, held.1));
    assert_eq!(trap_window_feed(Some(held), (-7.9, 1.75), false), (-7.9, 1.75));
}

/// A window narrower than a bucket still lets a reading through once it moves a bucket's share.
#[test]
fn a_narrow_window_is_held_against_a_bucket_not_against_nothing() {
    let held = (1.0, 1.01);
    assert_eq!(trap_window_feed(Some(held), (1.001, 1.01), false), held);
    assert_eq!(trap_window_feed(Some(held), (1.5, 2.0), false), (1.5, 2.0));
}

/// C4: the inside's fitted map puts the window's floor at the palette's offset and its top
/// `INSIDE_FIT_CYCLES` sweeps later, whatever the window.
#[test]
fn the_inside_fit_spans_its_window_in_one_and_a_half_sweeps() {
    for (lo, hi, offset) in [(1.54_f32, 5.64_f32, 0.1_f32), (0.11, 9.52, 0.0), (-3.0, -1.0, 0.7)] {
        let (cycle, off) = inside_fit_map(lo, hi, offset);
        assert!((lo * cycle + off - offset).abs() < 1e-5, "the floor at the offset: ({lo}, {hi})");
        assert!((hi * cycle + off - (offset + INSIDE_FIT_CYCLES)).abs() < 1e-4, "the top 1.5 sweeps on: ({lo}, {hi})");
    }
    // A window narrower than a histogram bucket is taken as one bucket: no division by ~0.
    let (cycle, _) = inside_fit_map(2.0, 2.0, 0.0);
    assert!(cycle.is_finite() && (cycle - INSIDE_FIT_CYCLES * 16.0).abs() < 1e-3);
}

/// The trap's distribution for Equalize colors (coloring plan C6c) follows its window: taken with a
/// window taken, kept with a window kept, the first taken whatever; a reading without one changes
/// nothing.
#[test]
fn the_trap_distribution_is_taken_with_its_window() {
    use fractadyne_core::coloring::{Quantiles, EQ_QUANTILES};
    let q = |base: f32| -> Quantiles {
        let mut k = [0.0f32; EQ_QUANTILES + 1];
        for (i, x) in k.iter_mut().enumerate() {
            *x = base + i as f32 * 0.01;
        }
        k
    };
    let first = trap_dist_feed(None, Some(q(1.0)), false);
    assert_eq!(first.as_deref(), Some(&q(1.0)), "the first is taken whatever the window did");
    let kept = trap_dist_feed(first.clone(), Some(q(2.0)), false);
    assert_eq!(kept.as_deref(), Some(&q(1.0)), "a window kept keeps its distribution");
    let taken = trap_dist_feed(first.clone(), Some(q(2.0)), true);
    assert_eq!(taken.as_deref(), Some(&q(2.0)), "a window taken takes the reading's");
    assert_eq!(trap_dist_feed(first.clone(), None, true).as_deref(), Some(&q(1.0)), "no distribution: nothing changes");
    assert_eq!(trap_dist_feed(None, None, true), None);
}
