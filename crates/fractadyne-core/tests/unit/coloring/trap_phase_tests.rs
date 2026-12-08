//! A phase for every trap shape that turns (user 2026-12-08: "phase rotation like sin"): the waves slide
//! along themselves as before; every other shape that turns is turned by phase x period / 360, folded
//! into its rotation by `TrapPlace::for_shape`.

use super::*;

/// The shapes a phase turns, with the period the table gives them.
fn turned() -> Vec<(TrapType, f32)> {
    TrapType::ALL
        .iter()
        .copied()
        .filter(|t| t.spec().period > 0.0)
        .map(|t| (t, t.spec().period))
        .collect()
}

/// Each period is the shape's own symmetry: the shape turned by it measures every point as unturned,
/// so 360 degrees of phase lands where 0 did and the phase's animation loops without a jump.
#[test]
fn each_period_is_the_shapes_symmetry() {
    for (shape, period) in turned() {
        let place = TrapPlace::DEFAULT.for_shape(shape);
        let turned = TrapPlace {
            rotation: period,
            ..TrapPlace::DEFAULT
        }
        .for_shape(shape);
        for i in 0..21 {
            for j in 0..21 {
                let (x, y) = (-1.7 + 0.17 * f64::from(i), -1.6 + 0.16 * f64::from(j));
                let (a, b) = (place.dist(shape, x, y), turned.dist(shape, x, y));
                assert!(
                    (a - b).abs() <= 1e-5 * (1.0 + a.abs()),
                    "{shape:?} at ({x}, {y}): {a} unturned, {b} turned {period}"
                );
            }
        }
    }
    // The ones that turn and are not waves all have one, and nothing else does.
    for t in TrapType::ALL {
        let s = t.spec();
        assert_eq!(s.period > 0.0, s.turns && !s.phased, "{t:?}");
    }
}

/// A phase turns the shape as its rotation would, by phase x period / 360, the phase itself then 0, so
/// every key and request sees one turn; a phase of 0 leaves the rotation exactly as it was, unwrapped.
#[test]
fn a_phase_turns_the_shape_by_its_period() {
    for (shape, period) in turned() {
        let by_phase = TrapPlace {
            rotation: 10.0,
            phase: 120.0,
            ..TrapPlace::DEFAULT
        }
        .for_shape(shape);
        let by_turn = TrapPlace {
            rotation: wrap_degrees(10.0 + period / 3.0),
            ..TrapPlace::DEFAULT
        }
        .for_shape(shape);
        assert_eq!(by_phase, by_turn, "{shape:?}");
        assert_eq!(by_phase.phase, 0.0, "{shape:?}");
        let full = TrapPlace {
            rotation: 10.0,
            phase: 360.0,
            ..TrapPlace::DEFAULT
        }
        .for_shape(shape);
        assert_eq!(
            full,
            TrapPlace {
                rotation: 10.0,
                ..TrapPlace::DEFAULT
            }
            .for_shape(shape),
            "{shape:?}: 360 is 0"
        );
        let kept = TrapPlace {
            rotation: 250.0,
            phase: 0.0,
            ..TrapPlace::DEFAULT
        }
        .for_shape(shape);
        assert_eq!(
            kept.rotation.to_bits(),
            250.0f32.to_bits(),
            "{shape:?}: a phase of 0 changes nothing"
        );
        assert!(shape.takes_phase());
    }
    // The waves keep sliding: their phase stays a phase and their rotation is untouched.
    for wave in [TrapType::Sine, TrapType::SquareWave] {
        let p = TrapPlace {
            rotation: 10.0,
            phase: 90.0,
            ..TrapPlace::DEFAULT
        }
        .for_shape(wave);
        assert_eq!((p.rotation, p.phase), (10.0, 90.0), "{wave:?}");
        assert!(wave.takes_phase());
    }
    // The point and the circle look the same at every turn: no phase.
    for still in [TrapType::Point, TrapType::Circle] {
        assert!(!still.takes_phase());
        assert!(
            TrapPlace {
                phase: 90.0,
                ..TrapPlace::DEFAULT
            }
            .for_shape(still)
            .is_default(),
            "{still:?}"
        );
    }
}

/// A pivot off the center (user 2026-12-08): the shape turns around it, its center going round the
/// pivot by the turn, folded into the center and the rotation, the pivot then 0.
#[test]
fn a_pivot_turns_the_shape_around_it() {
    // A star at the origin turned 90 degrees about the point (1, 0) sits at (1, -1), turned 90.
    let p = TrapPlace {
        rotation: 90.0,
        pivot: [1.0, 0.0],
        ..TrapPlace::DEFAULT
    }
    .for_shape(TrapType::Star);
    assert!(
        (p.center[0] - 1.0).abs() < 1e-6 && (p.center[1] + 1.0).abs() < 1e-6,
        "{p:?}"
    );
    assert_eq!((p.rotation, p.pivot), (90.0, [0.0, 0.0]));
    // Every point measures as the unturned shape at that point turned back about the pivot.
    let (c, o, theta) = ([0.3f32, -0.2f32], [0.8f32, 0.4f32], 35.0f32);
    for shape in [
        TrapType::Star,
        TrapType::Square,
        TrapType::Line,
        TrapType::Point,
        TrapType::Circle,
    ] {
        let placed = TrapPlace {
            center: c,
            rotation: theta,
            pivot: o,
            size: 0.7,
            ..TrapPlace::DEFAULT
        }
        .for_shape(shape);
        let unturned = TrapPlace {
            center: c,
            size: 0.7,
            ..TrapPlace::DEFAULT
        }
        .for_shape(shape);
        let (px, py) = (f64::from(c[0] + o[0]), f64::from(c[1] + o[1]));
        let (s, k) = (-f64::from(theta)).to_radians().sin_cos();
        for i in 0..9 {
            for j in 0..9 {
                let (x, y) = (-1.5 + 0.37 * f64::from(i), -1.4 + 0.33 * f64::from(j));
                let (bx, by) = (
                    px + k * (x - px) - s * (y - py),
                    py + s * (x - px) + k * (y - py),
                );
                let (a, b) = (placed.dist(shape, x, y), unturned.dist(shape, bx, by));
                assert!(
                    (a - b).abs() <= 1e-5 * (1.0 + a.abs()),
                    "{shape:?} at ({x}, {y}): {a} placed, {b} turned back"
                );
            }
        }
    }
}

/// About a pivot every shape takes the rotation and the phase, the phase a whole turn every 360 (so its
/// animation loops with no jump), and the waves' phase still slides them.
#[test]
fn about_a_pivot_the_phase_is_a_whole_turn() {
    let pivot = [1.0, 0.0];
    for shape in [
        TrapType::Point,
        TrapType::Circle,
        TrapType::Star,
        TrapType::Outline,
    ] {
        let raw = TrapPlace {
            pivot,
            ..TrapPlace::DEFAULT
        };
        assert!(raw.turns(shape) && raw.takes_phase(shape), "{shape:?}");
        let by_phase = TrapPlace {
            phase: 90.0,
            pivot,
            ..TrapPlace::DEFAULT
        }
        .for_shape(shape);
        let by_turn = TrapPlace {
            rotation: 90.0,
            pivot,
            ..TrapPlace::DEFAULT
        }
        .for_shape(shape);
        assert_eq!(
            by_phase, by_turn,
            "{shape:?}: 90 of phase is a quarter turn about the pivot"
        );
        assert!(
            (by_phase.center[0] - 1.0).abs() < 1e-6 && (by_phase.center[1] + 1.0).abs() < 1e-6,
            "{shape:?}"
        );
        let full = TrapPlace {
            phase: 360.0,
            pivot,
            ..TrapPlace::DEFAULT
        }
        .for_shape(shape);
        assert_eq!(
            full,
            TrapPlace {
                pivot,
                ..TrapPlace::DEFAULT
            }
            .for_shape(shape),
            "{shape:?}: 360 is 0"
        );
    }
    let wave = TrapPlace {
        rotation: 90.0,
        phase: 30.0,
        pivot,
        ..TrapPlace::DEFAULT
    }
    .for_shape(TrapType::Sine);
    assert_eq!((wave.rotation, wave.phase), (90.0, 30.0));
    assert!(
        (wave.center[0] - 1.0).abs() < 1e-6 && (wave.center[1] + 1.0).abs() < 1e-6,
        "{wave:?}"
    );
    // No pivot, and an unreadable one, is the shape about its own center.
    assert!(!TrapPlace::DEFAULT.has_pivot());
    assert!(!TrapPlace {
        pivot: [f32::NAN, 0.0],
        ..TrapPlace::DEFAULT
    }
    .has_pivot());
    assert!(
        !TrapPlace::DEFAULT.turns(TrapType::Point)
            && !TrapPlace::DEFAULT.takes_phase(TrapType::Circle)
    );
}
