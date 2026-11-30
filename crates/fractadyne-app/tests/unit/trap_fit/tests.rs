use super::*;

const W: usize = 75;
const H: usize = 48;

/// A picture's pixels, left to right and down: each a value drawn (`-log2` of the distance) and an
/// escape count.
fn picture(value: impl Fn(f64, f64) -> f64, count: impl Fn(f64, f64) -> f64) -> (Vec<f32>, Vec<f32>) {
    let at = |i: usize| ((i % W) as f64, (i / W) as f64);
    let trap = (0..W * H).map(|i| (-value(at(i).0, at(i).1)).exp2() as f32).collect();
    (trap, (0..W * H).map(|i| count(at(i).0, at(i).1) as f32).collect())
}

fn score_of(value: impl Fn(f64, f64) -> f64, count: impl Fn(f64, f64) -> f64) -> f64 {
    let (trap, count) = picture(value, count);
    score(&trap, &count, W)
}

/// What the trap draws here: waves.
fn shape(x: f64, y: f64) -> f64 {
    3.0 + 1.5 * (x * 0.3).sin() * (y * 0.2).cos()
}

/// The escape count: a slope of them, six pixels or fewer to each.
fn counts(x: f64, y: f64) -> f64 {
    1000.25 + ((x + 2.0 * y) / 6.0).floor()
}

/// -0.5 to 0.5, different for every pixel.
fn noise(x: f64, y: f64) -> f64 {
    let v = (x * 12.9898 + y * 78.233).sin() * 43758.5453;
    v - v.floor() - 0.5
}

/// The scores that the study's Python gave the same pictures (2026-11-30).
#[test]
fn the_score_is_the_studys() {
    let close = |got: f64, want: f64| assert!((got - want).abs() < 1.0e-5, "{got}, not {want}");
    close(score_of(shape, counts), 2.932_606_988);
    close(score_of(|x, y| shape(x, y) + 2.0 * noise(x, y), counts), 2.580_241_969);
    close(score_of(|x, y| 10.0 + 8.0 * noise(x, y), counts), 0.007_319_533);
    let (trap, mut count) = picture(shape, counts);
    count[..10 * W].fill(-1.0);
    close(score(&trap, &count, W), 2.910_341_314);
}

/// A value that follows the escape count, as a tail too long for the view gives, adds nothing: a
/// picture of nothing else scores 0, and the trap's shape on top of it scores what it does alone.
/// Where each pixel has a count of its own, there is no mean to take away, so nothing to judge.
#[test]
fn the_escape_count_scores_nothing() {
    let ramp = |x: f64, y: f64| 0.4 * (counts(x, y).floor() - 1000.0);
    assert!(score_of(|x, y| 5.0 + ramp(x, y), counts) < 1.0e-9);
    let alone = score_of(shape, counts);
    let on_it = score_of(|x, y| shape(x, y) + ramp(x, y), counts);
    assert!((alone - on_it).abs() < 1.0e-5, "{alone} alone, {on_it} on the count");
    assert_eq!(score_of(shape, |x, y| 1000.25 + x + W as f64 * y), 0.0);
    // The fraction of a count is not the count.
    assert!((score_of(shape, |x, y| counts(x, y) + 0.5 * noise(x, y).abs()) - alone).abs() < 1.0e-9);
}

/// Noise shows nothing, so a picture that ranges twice as far by noise alone is not chosen.
#[test]
fn noise_alone_is_not_the_trap() {
    let noisy = score_of(|x, y| 10.0 + 8.0 * noise(x, y), counts);
    assert!(noisy < MIN_SCORE, "{noisy}");
}

/// Only pixels outside the set that have a distance are judged, and there must be enough of them.
#[test]
fn the_inside_and_pixels_with_no_distance_are_left_out() {
    let (mut trap, mut count) = picture(shape, counts);
    let all = score(&trap, &count, W);
    // The left half goes inside, or has no distance: what is there must not matter.
    for (i, (t, c)) in trap.iter_mut().zip(&mut count).enumerate().filter(|(i, _)| i % W < W / 2) {
        (*t, *c) = if i % 2 == 0 { (1.0e-9, -1.0) } else { (1.0e30, *c) };
    }
    let half = score(&trap, &count, W);
    assert!(half > 0.5 * all && half < 1.5 * all, "{half} from half of the picture, {all} from all of it");
    // A count of exactly 0 is outside. (The lane is less its base, so it can be.)
    let (trap, count) = picture(shape, |x, y| counts(x, y).floor() - 1000.0);
    assert!((score(&trap, &count, W) - all).abs() < 1.0e-9);
    // All inside, under 200 pixels, or none at all.
    assert_eq!(score(&trap, &vec![-1.0; trap.len()], W), 0.0);
    assert_eq!(score(&trap[..190], &vec![7.0; 190], 19), 0.0);
    assert_eq!(score(&[], &[], 0), 0.0);
    // Every distance 0: one value, which is nothing.
    assert_eq!(score(&vec![0.0; trap.len()], &count, W), 0.0);
}

/// What no one could see is not judged: waves a ten-thousandth as high, or waves among distances
/// under 1e-20, which the color pass draws alike.
#[test]
fn what_cannot_be_seen_scores_nothing() {
    assert_eq!(score_of(|x, y| 5.0 + 1.0e-4 * shape(x, y), counts), 0.0);
    let deep = |x: f64, y: f64| 70.0 + 10.0 * (shape(x, y) - 1.5);
    let (trap, count) = picture(deep, counts);
    assert!(trap.iter().all(|d| *d > 1.0e-37 && *d < 1.0e-20), "distances that f32 holds, all under the floor");
    assert_eq!(score(&trap, &count, W), 0.0);
}

/// The neighbors are those in the picture: the last pixel of a row is not next to the first of the
/// next. The same pixels read at a wrong width are not a smooth picture.
#[test]
fn the_neighbors_are_the_pictures() {
    let one = |_: f64, _: f64| 5.0;
    // A step down every row: smooth along the rows, each row end against the next row's start a jump.
    let (trap, count) = picture(|x, _| 3.0 + 10.0 * (x / W as f64), one);
    let rows = score(&trap, &count, W);
    assert!((rows / 9.8 - 1.0).abs() < 0.02, "{rows}: the whole range, nearly all of it smooth");
    let waves = picture(|x, y| 3.0 + (x * 0.9).sin() + (y * 0.9).sin(), one);
    let (right, wrong) = (score(&waves.0, &waves.1, W), score(&waves.0, &waves.1, W - 3));
    assert!(wrong < 0.8 * right, "{right} at its width, {wrong} at another");
}

#[test]
fn the_best_length_is_chosen_if_any_shows_the_trap() {
    let with = |k: usize, s: f64| {
        let mut v = [0.0; TAILS.len()];
        v[k] = s;
        v
    };
    for (k, tail) in TAILS.iter().enumerate() {
        assert_eq!(choose(&with(k, 1.0)), Some(*tail));
        assert_eq!(choose(&with(k, MIN_SCORE)), Some(*tail));
        assert_eq!(choose(&with(k, MIN_SCORE - 1.0e-9)), None, "under {MIN_SCORE}, none");
    }
    assert_eq!(choose(&[0.1; TAILS.len()]), None);
    assert_eq!(choose(&[2.0; TAILS.len()]), Some(0), "of equals, the first: off");
    // A Burning Ship 3 view's, with the cross, and a seahorse view's (2026-11-30).
    assert_eq!(choose(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.49, 6.13, 3.81]), Some(8));
    assert_eq!(choose(&[2.61, 2.60, 2.59, 2.56, 2.50, 2.39, 2.21, 1.94, 1.72, 1.28, 0.75]), Some(0));
}

/// Off, then ten lengths, each half the one before or less, that the panel's slider can show and a
/// request takes as they are.
#[test]
fn the_lengths_are_ones_the_panel_can_show() {
    assert_eq!(TAILS[0], 0);
    assert!(TAILS[1..].windows(2).all(|w| w[1] * 2 <= w[0]));
    for tail in &TAILS[1..] {
        assert!(crate::slider_range::TRAP_TAIL_PANEL.contains(tail), "{tail}");
        let trap = Trap::new(crate::TrapType::Point, crate::TrapPlace::DEFAULT).with_tail(*tail);
        assert_eq!(trap.tail, *tail);
    }
    assert!(TAILS.contains(&fractadyne_core::coloring::TRAP_TAIL_DEFAULT));
}

#[test]
fn a_fits_pictures_are_about_3600_pixels_in_the_views_shape() {
    assert_eq!(fit_size(1.5625), [75, 48]);
    assert_eq!(fit_size(16.0 / 9.0), [80, 45]);
    assert_eq!(fit_size(0.6), [46, 77]);
    for aspect in [0.0, 0.01, 0.2, 0.7, 1.0, 3.0, 5.0, 900.0, f64::INFINITY, f64::NAN] {
        let [w, h] = fit_size(aspect);
        assert!(w >= 20 && h >= 20 && (3_400..=3_800).contains(&(w * h)), "{w}x{h} for {aspect}");
    }
    assert_eq!(STEPS.map(|by| [75 * by, 48 * by]), [[75, 48], [300, 192]]);
}

/// Stopping a fit tells its thread and leaves nothing under way.
#[test]
fn a_stopped_fit_tells_its_thread() {
    let mut fit = TrapFit::default();
    assert!(!fit.busy() && fit.progress().is_none());
    fit.key = Some(1);
    assert!(fit.busy() && fit.progress().is_none(), "waiting for the view");
    let (tx, rx) = mpsc::channel();
    let shared = Arc::new(Shared::default());
    fit.running = Some(Running { source: 0, shared: shared.clone(), rx });
    shared.tried.store(3, Relaxed);
    shared.step.store(1, Relaxed);
    assert_eq!(fit.progress(), Some((1, 3)));
    fit.stop();
    assert!(shared.cancel.load(Relaxed), "the thread is told");
    assert!(!fit.busy() && fit.progress().is_none());
    assert!(tx.send(Ok(Vec::new())).is_err(), "and nobody waits for its answer");
}
