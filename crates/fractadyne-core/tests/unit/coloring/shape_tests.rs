//! The orbit-shape statistics (coloring plan F3) on point sequences whose answers are known, the
//! Mandelbrot set's mirror symmetry, and the three orbits the prototype measured
//! (`local/research_notes/Fractal coloring methods/prototype/orbitshape/check.py`, all of it).

use super::*;
use std::f64::consts::{PI, TAU};

/// Each kind's statistic over the points `zs` (the first is `z0`): the mean, Path length's sum.
fn means(zs: &[[f64; 2]]) -> [f64; 7] {
    ShapeKind::ALL.map(|k| {
        let mut s = ShapeSum::new(k, zs[0]);
        for z in &zs[1..] {
            s.step(*z);
        }
        s.stat()
    })
}

fn polar(r: f64, t: f64) -> [f64; 2] {
    [r * t.cos(), r * t.sin()]
}

#[test]
fn a_regular_polygon_turns_by_its_angle_either_way() {
    for m in [3.0, 4.0, 8.0] {
        let ccw: Vec<[f64; 2]> = (0..4000).map(|k| polar(0.9, TAU * k as f64 / m)).collect();
        let [spike, swirl, area, swept, modulus, step, path] = means(&ccw);
        assert!((spike - 2.0 / m).abs() < 1e-9, "{m}-gon spike {spike}");
        assert!((modulus - 0.9).abs() < 1e-9, "{m}-gon modulus {modulus}");
        assert!(
            (swirl - (TAU / m).sin()).abs() < 1e-9,
            "{m}-gon swirl {swirl}"
        );
        let a = 0.81 * (TAU / m).sin() / 2.0;
        assert!((area - a).abs() < 1e-9, "{m}-gon area {area}");
        assert!((swept - a).abs() < 1e-9, "{m}-gon swept {swept}");
        // Each step is a side, the chord 2r sin(π/m); the path is all 3,999 of them.
        let chord = 1.8 * (PI / m).sin();
        assert!((step - chord).abs() < 1e-9, "{m}-gon step {step}");
        assert!((path - 3999.0 * chord).abs() < 1e-6, "{m}-gon path {path}");
        // Clockwise: the turn's size alike, its sign and the area's flipped.
        let cw: Vec<[f64; 2]> = ccw.iter().map(|z| [z[0], -z[1]]).collect();
        let [spike2, swirl2, area2, swept2, modulus2, step2, path2] = means(&cw);
        assert!((spike2 - spike).abs() < 1e-9 && (swept2 - swept).abs() < 1e-9);
        assert!((modulus2 - modulus).abs() < 1e-12);
        assert!((step2 - step).abs() < 1e-12 && (path2 - path).abs() < 1e-9);
        assert!((swirl2 + swirl).abs() < 1e-9 && (area2 + area).abs() < 1e-9);
    }
}

#[test]
fn back_and_forth_on_a_line_is_all_spike_and_no_swirl_or_area() {
    let zs: Vec<[f64; 2]> = (0..1000)
        .map(|k| [if k % 2 == 0 { 0.5 } else { -0.5 }, 0.0])
        .collect();
    let [spike, swirl, area, _, modulus, step, path] = means(&zs);
    assert!((spike - 1.0).abs() < 1e-9, "{spike}");
    assert!(swirl.abs() < 1e-9 && area.abs() < 1e-12, "{swirl} {area}");
    assert!((modulus - 0.5).abs() < 1e-12, "{modulus}");
    // Every step is 1 long, and there are 999.
    assert!((step - 1.0).abs() < 1e-12 && (path - 999.0).abs() < 1e-9, "{step} {path}");
}

#[test]
fn a_spiral_turns_by_its_multipliers_argument_every_step() {
    // z_k = λ^k, λ = 0.9 e^(iπ/4).
    let zs: Vec<[f64; 2]> = (1..3000)
        .map(|k| polar(0.9f64.powi(k), PI / 4.0 * k as f64))
        .collect();
    let [spike, swirl, ..] = means(&zs);
    assert!((spike - 0.25).abs() < 1e-9, "{spike}");
    assert!((swirl - (PI / 4.0).sin()).abs() < 1e-9, "{swirl}");
}

#[test]
fn points_past_four_add_nothing() {
    let mut zs: Vec<[f64; 2]> = (0..400).map(|k| polar(0.9, TAU * k as f64 / 4.0)).collect();
    zs.extend((0..50).map(|k| polar(10.0, k as f64)));
    assert!((means(&zs)[0] - 0.5).abs() < 1e-9);
    // The modulus too: the points at 10 weigh 0, so the mean stays the square's radius.
    assert!((means(&zs)[4] - 0.9).abs() < 1e-9);
    // The steps too, the one out to 10 included (it lands past 4): the square's side, 399 of them.
    let side = 0.9 * 2f64.sqrt();
    assert!((means(&zs)[5] - side).abs() < 1e-9, "{}", means(&zs)[5]);
    assert!((means(&zs)[6] - 399.0 * side).abs() < 1e-6, "{}", means(&zs)[6]);
    assert_eq!((shape_window(16.0), shape_window(4.0)), (0.0, 1.0));
}

/// A Mandelbrot orbit's sums from `c`, `max_iter` points at most or until `|z| > 1e10`.
fn orbit(kind: ShapeKind, c: [f64; 2], max_iter: u32) -> ShapeSum {
    let mut s = ShapeSum::new(kind, [0.0, 0.0]);
    let mut z = c;
    for _ in 0..max_iter {
        s.step(z);
        if z[0] * z[0] + z[1] * z[1] > 1e20 {
            break;
        }
        z = [z[0] * z[0] - z[1] * z[1] + c[0], 2.0 * z[0] * z[1] + c[1]];
    }
    s
}

#[test]
fn the_mirror_image_keeps_the_unsigned_kinds_and_negates_the_signed() {
    let mut worst: f64 = 0.0;
    for i in 0..40 {
        for j in 0..25 {
            let c = [
                -0.5 + 3.2 * (i as f64 + 0.5 - 20.0) / 40.0,
                2.0 * (j as f64 + 0.5 - 12.5) / 25.0,
            ];
            for k in ShapeKind::ALL {
                let a = orbit(k, c, 1000).stat();
                let b = orbit(k, [c[0], -c[1]], 1000).stat();
                let b = if k.signed() { -b } else { b };
                worst = worst.max((a - b).abs());
            }
        }
    }
    assert!(worst < 1e-6, "{worst}");
}

/// The turns of the prototype's three orbits (`check.py`, to its printed digits; within 0.006: the
/// prototype counted a converging spiral's turns down to a step of 1e-10, here they stop at 1e-5 of
/// `|z|`, so the third reads 0.2545 for 0.256 and 0.714 for 0.719, its limit being 0.258 and 0.7245). Their areas are not compared: the prototype counted
/// every step down to 1e-13, each at weight 1, so an inside orbit's areas hung on where it stopped;
/// here a settled orbit stops counting ([`shape_step_ramp`]), the next test's property.
#[test]
fn the_prototypes_three_orbits_turn_as_it_measured() {
    for (c, want) in [
        ([-0.542966188390211, -0.025723685504813], [0.988, -0.037]),
        ([0.370288277417832, 0.269740994609553], [0.366, 0.897]),
        ([0.325520765023739, 0.122008654552370], [0.256, 0.719]),
    ] {
        for (k, w) in [ShapeKind::Spike, ShapeKind::Swirl].into_iter().zip(want) {
            let got = orbit(k, c, 2000).mean();
            assert!((got - w).abs() <= 0.006, "{c:?} {k:?}: {got} for {w}");
        }
    }
}

/// An orbit that settles on a fixed point (in the main cardioid) reads the same at any iteration
/// limit once settled: every kind at 2,000 and at 20,000 iterations, at two of the prototype's
/// orbits. In a bulb the orbit hops around its cycle and its steps never shrink, so the mean keeps
/// closing on the cycle's own as the first steps' share falls: within 0.001 there (the period-2 bulb
/// 0.9999918 against 0.9999992 for spike).
#[test]
fn a_settled_orbit_reads_the_same_at_any_iteration_limit() {
    for c in [
        [-0.542966188390211, -0.025723685504813],
        [0.325520765023739, 0.122008654552370],
    ] {
        for k in ShapeKind::ALL {
            let (a, b) = (orbit(k, c, 2000).mean(), orbit(k, c, 20000).mean());
            assert!(
                (a - b).abs() <= 1e-9 * a.abs().max(1e-6),
                "{c:?} {k:?}: {a} at 2,000, {b} at 20,000"
            );
        }
    }
    for c in [[-1.0, 0.05], [-0.12, 0.75]] {
        for k in ShapeKind::ALL {
            let (a, b) = (orbit(k, c, 2000).mean(), orbit(k, c, 20000).mean());
            assert!(
                (a - b).abs() <= 1e-3,
                "{c:?} {k:?}: {a} at 2,000, {b} at 20,000"
            );
        }
    }
}

/// Path length's statistic is the sum ([`ShapeKind::totals`]): once a main-cardioid orbit has
/// settled it stops growing, the same at 2,000 and 20,000 iterations; in a bulb the steps around
/// the cycle never shrink, so it grows with the limit, about tenfold for ten times the iterations
/// (the prototype's "flat in the bulbs": the limit sets it). Its mean is Mean step's.
#[test]
fn path_length_is_the_sum_settled_in_the_cardioid_and_the_limits_in_a_bulb() {
    assert!(ShapeKind::Path.totals() && ShapeKind::ALL.iter().filter(|k| k.totals()).count() == 1);
    let c = [-0.542966188390211, -0.025723685504813];
    let (a, b) = (orbit(ShapeKind::Path, c, 2000).stat(), orbit(ShapeKind::Path, c, 20000).stat());
    assert!(a > 0.1 && (a - b).abs() <= 1e-9 * a, "cardioid: {a} at 2,000, {b} at 20,000");
    let c = [-1.0, 0.05];
    let (a, b) = (orbit(ShapeKind::Path, c, 2000).stat(), orbit(ShapeKind::Path, c, 20000).stat());
    assert!((b / a - 10.0).abs() < 0.05, "bulb: {a} at 2,000, {b} at 20,000");
    let s = orbit(ShapeKind::Path, c, 2000);
    assert_eq!(s.mean(), orbit(ShapeKind::Step, c, 2000).mean());
    assert_eq!(s.stat(), s.sum);
}

/// The inside by the orbit's shape (§15) is the Orbit shape method's alone: under it the shape's
/// own shading; under any other method one color, never the stripe's lane taken from the outside.
#[test]
fn the_inside_by_the_shape_is_the_orbit_shape_methods_alone() {
    assert_eq!(InteriorMode::parse_key("shape"), Some(InteriorMode::Shape));
    assert_eq!(InteriorMode::Shape.key(), "shape");
    assert_eq!(InteriorMode::Shape.reads(), Some(Stat::Shape));
    assert!(InteriorMode::Shape.paletted() && !InteriorMode::Shape.walks());
    for m in ColorMethod::ALL {
        for own in [false, true] {
            let s = InteriorShading::for_view(InteriorMode::Shape, m, own, PeriodShade::Multiplier);
            let want = if m == ColorMethod::OrbitShape { InteriorShading::Shape } else { InteriorShading::Solid };
            assert_eq!(s, want, "{m:?} own colors {own}");
        }
    }
    assert!(!InteriorShading::Shape.walks());
}

#[test]
fn the_kinds_keys_round_trip_and_the_shape_shares_the_stripes_lane() {
    for k in ShapeKind::ALL {
        assert_eq!(ShapeKind::parse_key(k.key()), Some(k));
    }
    assert_eq!(ShapeKind::parse_key("curvature"), None);
    let both = StatSet::of(Stat::Shape).with(Stat::Stripe).with(Stat::Trap);
    assert_eq!(
        both.lanes_resolved(),
        StatSet::of(Stat::Shape).with(Stat::Trap)
    );
    assert_eq!(
        StatSet::of(Stat::Stripe).lanes_resolved(),
        StatSet::of(Stat::Stripe)
    );
    // The deep G-buffer bundle, which holds the stripe, leaves the shape out.
    assert!(!StatSet::GBUFFER.has(Stat::Shape) && StatSet::GBUFFER.has(Stat::Stripe));
    assert_eq!(ColorMethod::OrbitShape.reads(), Some(Stat::Shape));
}
