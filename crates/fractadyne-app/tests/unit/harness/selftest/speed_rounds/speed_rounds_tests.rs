use super::*;

#[test]
fn each_round_times_both_and_they_take_turns_going_first() {
    let orders: Vec<[usize; 2]> = (0..4).map(order).collect();
    assert_eq!(orders, [[0, 1], [1, 0], [0, 1], [1, 0]]);
}

/// The middle round's ratio, whichever rounds were odd; not the ratio of the two medians, which can
/// come from different rounds.
#[test]
fn the_ratio_is_the_median_rounds() {
    assert_eq!(median_ratio(&[40.0, 20.0, 50.0, 30.0, 10.0], &[10.0; 5]), 3.0);
    // One slow reading, on either side, moves it to a neighbor at most.
    assert_eq!(median_ratio(&[41.0, 42.0, 900.0, 43.0, 44.0], &[10.0; 5]), 4.3);
    assert_eq!(median_ratio(&[41.0, 42.0, 40.0, 43.0, 44.0], &[10.0, 10.0, 900.0, 10.0, 10.0]), 4.2);
    // The card slows to half its speed for the last two rounds: every ratio is the same.
    assert_eq!(median_ratio(&[50.0, 50.0, 50.0, 100.0, 100.0], &[10.0, 10.0, 10.0, 20.0, 20.0]), 5.0);
    // Ratios 1, 2 and 10: the medians' own ratio would be 3.
    assert_eq!(median_ratio(&[30.0, 2.0, 100.0], &[30.0, 1.0, 10.0]), 2.0);
}

/// A failed render reads NaN. One among good rounds must fail the check, not be outvoted.
#[test]
fn a_reading_that_is_not_a_time_passes_no_limit() {
    let good = [50.0; 5];
    for bad in [f64::NAN, f64::INFINITY, 0.0, -1.0] {
        let mut one = good;
        one[2] = bad;
        for ratio in [median_ratio(&one, &good), median_ratio(&good, &one)] {
            assert!(ratio.is_nan() && !(ratio > 0.0), "{bad}: {ratio}");
        }
    }
    assert!(median_ratio(&[], &[]).is_nan());
    assert!(median_ratio(&good, &good[..4]).is_nan());
}
