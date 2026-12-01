//! Two ways of drawing the same picture, timed in rounds, for a check that one is faster.
//!
//! A card's speed drifts while it is timed. With all of one's passes before all of the other's, a
//! drift between them counts in full. Here each round times both, the two swap places from one round
//! to the next, and the check judges the median of the rounds' own ratios.

/// Odd, so one round is the middle one.
pub(super) const ROUNDS: usize = 5;
const _: () = assert!(ROUNDS % 2 == 1);

/// Which of the two (0 or 1) a round times first and which second.
pub(super) fn order(round: usize) -> [usize; 2] {
    [round % 2, 1 - round % 2]
}

/// How many times as long `slow` takes as `fast`, reading `k` of each from round `k`: the median of
/// the rounds' ratios. NaN, which passes no limit, if a reading is missing or is not a time.
pub(super) fn median_ratio(slow: &[f64], fast: &[f64]) -> f64 {
    let a_time = |ms: &f64| ms.is_finite() && *ms > 0.0;
    if slow.is_empty() || slow.len() != fast.len() || !slow.iter().chain(fast).all(a_time) {
        return f64::NAN;
    }
    let mut ratios: Vec<f64> = slow.iter().zip(fast).map(|(s, f)| s / f).collect();
    ratios.sort_by(f64::total_cmp);
    ratios[ratios.len() / 2]
}

#[cfg(test)]
#[path = "../../../tests/unit/harness/selftest/speed_rounds/speed_rounds_tests.rs"]
mod speed_rounds_tests;
