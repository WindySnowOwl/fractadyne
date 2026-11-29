use super::*;

/// z^p + c from z = 0 until |z| > `r`: the escape iteration N, z_N and dz_N/dc; `None` for a point
/// that stays.
fn escape(c: (f64, f64), p: u32, r: f64) -> Option<(u32, (f64, f64), (f64, f64))> {
    let mul = |a: (f64, f64), b: (f64, f64)| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
    let (mut z, mut dz) = ((0.0, 0.0), (0.0, 0.0));
    for n in 0..10_000 {
        if z.0 * z.0 + z.1 * z.1 > r * r {
            return Some((n, z, dz));
        }
        let mut pow = (1.0, 0.0);
        for _ in 1..p {
            pow = mul(pow, z);
        }
        dz = mul((p as f64 * pow.0, p as f64 * pow.1), dz);
        dz.0 += 1.0;
        z = mul(pow, z);
        z = (z.0 + c.0, z.1 + c.1);
    }
    None
}

fn turn_of(z: (f64, f64)) -> f64 {
    (z.1.atan2(z.0) / std::f64::consts::TAU).rem_euclid(1.0)
}

/// Every degree the shader has with its escape radius: 2 to 8, and Multibrot 8's 128.
const FORMS: [(u32, f64); 5] = [(2, 256.0), (3, 256.0), (4, 256.0), (7, 256.0), (8, 128.0)];

/// A point outside a set as the shader has it: its nu, its smooth count, its distance and its angle.
struct Texel {
    c: (f64, f64),
    nu: f64,
    mu: f64,
    d: f64,
    turn: f64,
}

/// Points on a 9x9 grid over the plane that escape, at least 0.001 from the degree-`p` set (nearer, a
/// step small against the distance is lost in an f64 coordinate): enough to have every fraction.
fn texels(p: u32, r: f64) -> Vec<Texel> {
    let mut out = Vec::new();
    for j in 0..9 {
        for i in 0..9 {
            let c = (-2.1 + 0.37 * i as f64, -1.4 + 0.341 * j as f64);
            let Some((n, z, dz)) = escape(c, p, r) else { continue };
            let zm = z.0.hypot(z.1);
            let nu = zm.log2().ln() / (p as f64).ln();
            let d = zm * zm.ln() / dz.0.hypot(dz.1);
            if d > 1e-3 {
                out.push(Texel { c, nu, mu: n as f64 + 1.0 - nu, d, turn: turn_of(z) });
            }
        }
    }
    assert!(out.len() >= 30, "degree {p}: {} points", out.len());
    out
}

/// The angle lane to turns: 0 is the positive real axis, a quarter the positive imaginary one, and
/// a lane of exactly 0 is a frame without the angle.
#[test]
fn the_lane_gives_the_turn_and_zero_is_no_angle() {
    for (z, turn) in [((1.0, 0.0), 0.0), ((0.0, 2.0), 0.25), ((-3.0, 0.0), 0.5), ((0.0, -1.0), 0.75)] {
        let z: (f64, f64) = z;
        let lane = z.1.atan2(z.0) / std::f64::consts::TAU + 0.5;
        let got = angle_turn(lane).expect("an angle");
        assert!((got - turn).abs() < 1e-12, "{z:?}: {got}");
    }
    assert_eq!(angle_turn(0.0), None);
}

/// nu comes back from the count's fraction, whatever whole number is added (the frame's base) and at
/// every degree and escape radius the shader has.
#[test]
fn nu_comes_back_from_the_counts_fraction() {
    for (p, r) in FORMS {
        let form = AngleForm::new(p, r);
        let mut seen = 0;
        for x in texels(p, r) {
            // Every nu is within one of the floor (the reading rests on it), but for a hair at each
            // end: c moves |z_N| off |z_{N-1}|^p, and the first iterates are not yet at it.
            let k = x.nu - form.nu_floor;
            assert!((-1e-9..1.0 + 1e-3).contains(&k), "degree {p}, {:?}: nu {} from {}", x.c, x.nu, form.nu_floor);
            if k > 1.0 - 1e-3 {
                continue;
            }
            for base in [0.0, 65536.0, -131072.0] {
                let got = form.nu(x.mu - base);
                assert!((got - x.nu).abs() < 1e-6, "degree {p}, {:?}, base {base}: {got} for {}", x.c, x.nu);
            }
            // The control: degree 2's floor reads most of them wrong at another degree.
            let two = AngleForm { nu_floor: 3.0, ..form };
            seen += usize::from((two.nu(x.mu) - x.nu).abs() > 1e-6);
        }
        assert!(p == 2 || seen > 5, "degree {p}: the floor does not matter at these points ({seen})");
    }
}

/// The slope is how fast the angle turns: against the angle of points a small step away in 64
/// directions, the steepest.
#[test]
fn the_slope_is_how_fast_the_angle_turns() {
    for (p, r) in FORMS {
        let form = AngleForm::new(p, r);
        for x in texels(p, r) {
            let want = form.slope(x.mu, x.d);
            let h = 1e-6 * x.d;
            let steepest = (0..64)
                .filter_map(|k| {
                    let th = std::f64::consts::TAU * k as f64 / 64.0;
                    let (_, z, _) = escape((x.c.0 + h * th.cos(), x.c.1 + h * th.sin()), p, r)?;
                    Some(((turn_of(z) - x.turn + 0.5).rem_euclid(1.0) - 0.5).abs() / h)
                })
                .fold(0.0f64, f64::max);
            assert!((steepest / want - 1.0).abs() < 0.01, "degree {p}, {:?}: {steepest} measured, {want} from the count and distance", x.c);
        }
    }
    assert_eq!(AngleForm::NONE.slope(3.4, 10.0), 0.0, "no degree, no slope");
}

/// The half below the axis: all of it inside, none outside, half on its two edges, the box's exact
/// share between; half of any tap spanning whole turns, and the two ways it is computed meet.
#[test]
fn the_half_below_the_axis_is_box_filtered() {
    assert_eq!(binary_below(0.75, 0.01), 1.0);
    assert_eq!(binary_below(0.25, 0.01), 0.0);
    for edge in [0.0, 0.5, 1.0] {
        assert!((binary_below(edge, 0.01) - 0.5).abs() < 1e-9, "on the edge at {edge}");
    }
    assert!((binary_below(0.502, 0.01) - 0.7).abs() < 1e-9);
    assert!((binary_below(0.998, 0.01) - 0.7).abs() < 1e-9);
    for w in [0.01, 0.2, 0.249, 0.25, 0.3, 0.7, 1.0, 1.6, 3.0] {
        for i in 0..40 {
            let turn = i as f64 / 40.0;
            let n = 20_000;
            let mean = (0..n)
                .filter(|&k| (turn + ((k as f64 + 0.5) / n as f64 - 0.5) * w).rem_euclid(1.0) >= 0.5)
                .count() as f64
                / n as f64;
            let got = binary_below(turn, w);
            assert!((got - mean).abs() < 2e-3, "turn {turn}, {w} turns: {got}, sampled {mean}");
        }
    }
    // An edge of a cell a hundred million pixels wide is still a pixel wide.
    assert!((binary_below(0.5 + 0.25e-8, 1e-8) - 0.75).abs() < 1e-6);
}

/// A ray goes on across every band edge: at the same distance, the lines of band N are the lines of
/// band N + 1, for the same external angles. The control: the angle turned twice as fast in the band
/// further in, as at degree 2, goes on there only.
#[test]
fn the_rays_go_on_across_a_band_edge() {
    for (p, r) in FORMS {
        let form = AngleForm::new(p, r);
        // Either side of the edge between band N (z_N just past R) and N + 1 (z_N just short of it,
        // so the next iterate is at R^p): nu goes from its floor to one above, the angle to p times
        // itself, and the distance stays.
        let (outer, inner) = (-form.nu_floor - 1e-7, -form.nu_floor - 1.0 + 1e-7);
        let (a, b) = (form.nu(outer), form.nu(inner));
        assert!((a - form.nu_floor).abs() < 1e-5 && (b - form.nu_floor - 1.0).abs() < 1e-5, "degree {p}: nu {a} and {b} about {}", form.nu_floor);
        let ray = |t: f64, mu: f64, d: f64| ray_weight(t.rem_euclid(1.0), mu, d, &form, 16.0, 1.5, 1.0, 1.0);
        let (mut apart, mut lines, mut two) = (0.0f64, 0.0f64, 0.0f64);
        // From 130 px, where a turn holds a whole line or more on both sides at every degree.
        for d in [130.0, 310.0, 900.0, 4000.0] {
            assert!(form.slope(inner, d) * 16.0 < 1.0, "degree {p}, {d} px: less than a line a turn");
            for i in 0..2000 {
                let t = (i as f64 + 0.31) / 2000.0;
                let out = ray(t, outer, d);
                lines = lines.max(out);
                apart = apart.max((out - ray(t * p as f64, inner, d)).abs());
                two = two.max((out - ray(t * 2.0, inner, d)).abs());
            }
        }
        assert!(lines > 0.9, "degree {p}: no line in the band");
        assert!(apart < 1e-3, "degree {p}: the two sides of a band edge are {apart} apart");
        assert!(p == 2 || two > 0.5, "degree {p}: the angle doubled goes on as well ({two})");
    }
}

/// The rays keep their spacing at every distance: along a circle of constant distance they cover
/// between 1/b and 1.25 times width / spacing (they are spacing to b times that apart, b the base of
/// their levels, and the next level's come in before the spacing has doubled), and one ray a turn,
/// the control, does not.
#[test]
fn the_rays_keep_their_spacing_at_every_scale() {
    let (spacing, width) = (16.0, 1.5);
    for (p, r) in [(2u32, 256.0), (3, 256.0), (8, 128.0)] {
        let form = AngleForm::new(p, r);
        let mu = 3.4;
        let mut fixed = Vec::new();
        for k in 0..14 {
            let d = 130.0 * 2f64.powf(k as f64 * 0.83);
            let slope = form.slope(mu, d);
            let n = ((10.0 / slope) as usize).clamp(4000, 4_000_000);
            let (mut sum, mut one) = (0.0, 0.0);
            for i in 0..n {
                let t = (i as f64 + 0.5) / n as f64;
                sum += ray_weight(t, mu, d, &form, spacing, width, 1.0, 1.0);
                one += grid_cover(((t + 0.5).rem_euclid(1.0) - 0.5).abs() / slope, width, 1.0);
            }
            let share = sum / n as f64 / (width / spacing);
            let least = 0.9 / form.ray_base;
            assert!((least..=1.25).contains(&share), "degree {p}, {d:.0} px: the rays cover {share:.3} of width / spacing");
            fixed.push(one / n as f64 / (width / spacing));
        }
        let (lo, hi) = fixed.iter().fold((f64::MAX, 0.0f64), |(a, b), &x| (a.min(x), b.max(x)));
        assert!(hi > 100.0 * lo, "degree {p}, the control: one ray a turn covers {lo:.4} to {hi:.4}");
    }
    // Degrees 4 and 8 step by 2, so their spacing varies no more than degree 2's.
    assert_eq!(AngleForm::new(8, 128.0).ray_base, 2.0);
    assert_eq!(AngleForm::new(4, 256.0).ray_base, 2.0);
    assert_eq!(AngleForm::new(6, 256.0).ray_base, 6.0);
    // Whole powers, one below level 0, and never past 2^24.
    assert_eq!([-3.0, 0.0, 5.0, 24.0, 40.0].map(|k| ray_lines(2.0, k)), [1.0, 1.0, 32.0, RAYS_MAX, RAYS_MAX]);
    assert_eq!([15.0, 16.0, 30.0].map(|k| ray_lines(3.0, k)), [14348907.0; 3]);
}

/// The fades: none within half a pixel of the set, none where the count's or the angle's f32 step
/// reaches a pixel, none without a degree or a strength; the strength scales the line.
#[test]
fn the_rays_fade_near_the_set_and_where_a_step_shows() {
    let form = AngleForm::new(2, 256.0);
    // On the ray at angle 0, which every level draws.
    let on = |mu: f64, d: f64, strength: f64| ray_weight(0.0, mu, d, &form, 16.0, 1.5, strength, 1.0);
    assert!((on(100.4, 400.0, 1.0) - 1.0).abs() < 1e-9);
    assert!((on(100.4, 400.0, 0.6) - 0.6).abs() < 1e-9);
    assert_eq!(on(100.4, 400.0, 0.0), 0.0, "no strength");
    assert_eq!(on(100.4, 0.4, 1.0), 0.0, "within half a pixel of the set");
    assert_eq!(ray_weight(0.0, 100.4, 400.0, &AngleForm::NONE, 16.0, 1.5, 1.0, 1.0), 0.0, "no degree");
    assert_eq!(on(1048576.4, 400.0, 1.0), 0.0, "a coarse count");
    // A hundred million pixels from the set at a low count: the angle's step is more than a pixel.
    assert_eq!(on(1.4, 1.0e8, 1.0), 0.0, "a coarse angle");
}

/// The built-in families' forms: Mandelbrot's and Multibrot 8's own, and none for a family without a
/// distance estimate.
#[test]
fn a_formulas_form_is_its_degree_and_radius() {
    use crate::formula;
    assert_eq!(AngleForm::of(formula::MANDELBROT), AngleForm::new(2, 256.0));
    assert!((AngleForm::of(formula::MANDELBROT).nu_floor - 3.0).abs() < 1e-12);
    assert_eq!(AngleForm::of(formula::MULTIBROT8), AngleForm::new(8, 128.0));
    assert_eq!(AngleForm::of(formula::BURNING_SHIP), AngleForm::NONE);
    assert_eq!(AngleForm::of(formula::NEWTON), AngleForm::NONE);
    assert_eq!(AngleForm::of(formula::CUSTOM), AngleForm::NONE);
}
