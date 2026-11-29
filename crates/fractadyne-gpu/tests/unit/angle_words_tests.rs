//! The color uniform's words for the angle colorings and the rays (coloring plan D1).

use super::{angle_form_words, AngleColoring, GridLines};
use fractadyne_core::formula;

/// Off by default; a phase either way or a darkened half draws; a value out of range is brought into
/// it, and one that is not a number is off.
#[test]
fn the_angle_colorings_draw_only_when_set() {
    assert!(!AngleColoring::default().draws());
    assert!(AngleColoring { phase: 0.25, binary: 0.0 }.draws());
    assert!(AngleColoring { phase: -1.0, binary: 0.0 }.draws());
    assert!(AngleColoring { phase: 0.0, binary: 0.5 }.draws());
    assert!(!AngleColoring { phase: f32::NAN, binary: f32::NAN }.draws());
    assert!(!AngleColoring { phase: 0.0, binary: -0.5 }.draws());
    let far = AngleColoring { phase: -9.0, binary: 7.0 };
    assert_eq!((far.gpu_phase(), far.gpu_binary()), (-4.0, 1.0));
}

/// The lines' word: the equipotential lines, the rays, both, or neither when nothing would show.
#[test]
fn the_lines_word_says_which_lines() {
    let lines = |on, rays, strength| GridLines { on, rays, spacing: 16.0, width: 1.5, strength, color: [0.0; 3] };
    assert_eq!(GridLines::default().gpu_on(), 0);
    assert_eq!(lines(true, false, 0.6).gpu_on(), 1);
    assert_eq!(lines(false, true, 0.6).gpu_on(), 2);
    assert_eq!(lines(true, true, 0.6).gpu_on(), 3);
    assert_eq!(lines(true, true, 0.0).gpu_on(), 0);
    assert!(lines(false, true, 0.6).draws() && !lines(false, false, 0.6).draws());
}

/// The formula's words: nu's floor 3 and base 2 for the Mandelbrot set (log2 log2 256), Multibrot 8's
/// own radius and its base 2, and nothing for a family without a distance estimate.
#[test]
fn the_form_words_follow_the_formula() {
    assert_eq!(angle_form_words(formula::MANDELBROT), (3.0, 2.0));
    let (floor, base) = angle_form_words(formula::MULTIBROT8);
    assert!((floor - (7.0f32.ln() / 8.0f32.ln())).abs() < 1e-6, "{floor}");
    assert_eq!(base, 2.0);
    assert_eq!(angle_form_words(formula::MULTIBROT3).1, 3.0);
    assert_eq!(angle_form_words(formula::BURNING_SHIP), (0.0, 0.0));
}
