//! The color uniform's words for the angle colorings and the rays (coloring plan D1).

use super::{angle_form_words, angle_lines, color_constants, AngleColoring, GridLines};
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

/// The color pass takes the pipeline with Binary decomposition and the rays compiled in exactly when
/// its words draw one (the shader's own tests: a strength not at or under 0, the rays' bit), and the
/// one without them for everything else, the equipotential lines alone and Angle phase included.
#[test]
fn the_angle_lines_pipeline_is_taken_when_the_words_draw_binary_or_the_rays() {
    let grid = |on, rays, strength| GridLines { on, rays, spacing: 16.0, width: 1.5, strength, color: [0.0; 3] };
    let words = |a: AngleColoring, g: GridLines| angle_lines(a.gpu_binary(), g.gpu_on());
    let off = AngleColoring::default();
    let binary = AngleColoring { phase: 0.0, binary: 0.5 };
    let phase = AngleColoring { phase: 1.0, binary: 0.0 };
    assert!(!words(off, GridLines::default()));
    assert!(!words(phase, GridLines::default()), "Angle phase alone");
    assert!(!words(off, grid(true, false, 0.6)), "the equipotential lines alone");
    assert!(words(binary, GridLines::default()));
    assert!(words(off, grid(false, true, 0.6)));
    assert!(words(off, grid(true, true, 0.6)), "the mesh");
    assert!(!words(off, grid(true, true, 0.0)), "rays at no strength draw nothing");
    assert!(!words(AngleColoring { phase: 0.0, binary: -1.0 }, GridLines::default()));
    // The raw words: the shader draws Binary decomposition for any strength not at or under 0.
    assert!(angle_lines(f32::NAN, 0) && angle_lines(1e-30, 0) && !angle_lines(0.0, 0) && !angle_lines(-0.0, 1));
    assert!(angle_lines(0.0, 2) && angle_lines(0.0, 3) && !angle_lines(0.0, 1));
}

/// Off is the empty map (the shader's default, so the pipelines are those every frame built before);
/// on sets `ANGLE_LINES` and nothing else.
#[test]
fn the_color_constants_set_only_angle_lines() {
    assert!(color_constants(false).is_empty());
    let on = color_constants(true);
    assert_eq!(on.len(), 1);
    assert_eq!(on.get("ANGLE_LINES"), Some(&1.0));
}
