use super::*;
use fractadyne_core::coloring::TrapType;

/// Each shape's extra cost a step in direct steps, measured on the RTX 3080 (2026-12-08; the numbers
/// `trap_shape_steps` quotes): (shape, count, measured).
const MEASURED: [(TrapType, u32, f64); 14] = [
    (TrapType::Point, 1, 0.42),
    (TrapType::Circle, 1, 0.39),
    (TrapType::Cross, 1, 0.37),
    (TrapType::Line, 1, 0.42),
    (TrapType::Sine, 1, 0.43),
    (TrapType::Square, 1, 0.50),
    (TrapType::Hexagon, 1, 0.47),
    (TrapType::Star, 1, 0.52),
    (TrapType::SCurve, 1, 0.61),
    (TrapType::Sinc, 1, 0.76),
    (TrapType::SquareWave, 5, 1.38),
    (TrapType::SquareWave, 32, 3.96),
    (TrapType::Sine, 2, 0.95),
    (TrapType::Sine, 32, 4.40),
];

#[test]
fn each_shape_is_priced_at_its_measured_cost_with_a_little_over() {
    for (shape, count, measured) in MEASURED {
        let price = trap_shape_steps(shape, count);
        assert!(
            price >= measured && price <= 1.5 * measured,
            "{shape:?} x{count}: priced {price}, measured {measured}"
        );
    }
}

/// The square plate is priced on its own, one mode and two (coloring plan §12): its settings are the
/// placement's, which the count does not carry.
#[test]
fn the_square_plate_is_priced_apart_from_the_round_drum() {
    use fractadyne_core::coloring::{DrumShape, TrapPlace, TrapWaves};
    let place = |drum, mode2| TrapPlace {
        waves: TrapWaves {
            drum,
            mode2,
            ..TrapWaves::DEFAULT
        },
        ..TrapPlace::DEFAULT
    };
    let round = trap_place_steps(TrapType::Drum, place(DrumShape::Round, None));
    let one = trap_place_steps(TrapType::Drum, place(DrumShape::Square, None));
    let two = trap_place_steps(TrapType::Drum, place(DrumShape::Square, Some([2, 5])));
    assert_eq!(round, trap_shape_steps(TrapType::Drum, 3));
    // Measured on the RTX 3080 (2026-12-10): the round drum 1.38 (2.11 with two modes), the plate 1.41
    // with one mode and 1.63 with two; each priced at its measured cost with a little over.
    let round2 = trap_place_steps(TrapType::Drum, place(DrumShape::Round, Some([1, 3])));
    for (price, measured) in [(round, 1.38), (round2, 2.11), (one, 1.41), (two, 1.63)] {
        assert!(
            price >= measured && price <= 1.5 * measured,
            "{price} for {measured}"
        );
    }
    assert!(one < two);
}

#[test]
fn a_point_trap_with_the_inside_own_is_not_priced_far_above_its_cost() {
    // ⛔dev.65 priced every such shape at the export guard's 8 steps: 17 a step for these two, where the
    // pair measured 1.53 (direct, where a direct step is one direct step whatever the calibration).
    let d = fractadyne_core::coloring::TrapPlace::DEFAULT;
    let w = trap_step_weight(
        1,
        [
            trap_steps(TrapType::Point, d, 0),
            trap_steps(TrapType::Point, d, 0),
        ],
    );
    assert!((1.53..=1.53 * 1.5).contains(&w), "{w}");
}

#[test]
fn an_outline_is_priced_by_its_scan_and_without_a_drawing_as_the_point() {
    let d = fractadyne_core::coloring::TrapPlace::DEFAULT;
    assert_eq!(
        trap_steps(TrapType::Outline, d, 0),
        trap_shape_steps(TrapType::Point, 1)
    );
    assert_eq!(
        trap_steps(TrapType::Outline, d, 100),
        100.0 * TRAP_SEG_STEPS
    );
    assert_eq!(
        trap_step_weight(1, std::iter::empty()),
        1.0,
        "a frame without a trap is plain"
    );
}
