//! The standing-wave shapes' settings (coloring plan §12): `TrapWaves` on the trap's placement.

use super::*;

/// Settings far from the defaults in every field.
fn odd_waves() -> TrapWaves {
    TrapWaves {
        wave: RingWave::Running,
        lobes: 11,
        amplitude: 0.7,
        rings: 9,
        drum: DrumShape::Square,
        mode: [5, 1],
        mode2: Some([2, 3]),
        sides: 4,
        edge_mode: 3,
        edges: EdgeMotion::InTurn,
    }
}

#[test]
fn a_shape_that_reads_no_wave_settings_keeps_them_at_their_defaults_and_its_words_are_zeros() {
    // Step 2 of the plan: the settings exist and travel, and no picture or key of a shape that does
    // not read them changes. Carried from another shape, they are reset, so they never iterate a frame
    // again or move a bit.
    let mut seen = 0;
    for t in TrapType::ALL.into_iter().filter(|t| !t.reads_waves()) {
        let place = TrapPlace {
            waves: odd_waves(),
            ..TrapPlace::DEFAULT
        }
        .for_shape(t);
        assert_eq!(place, TrapPlace::DEFAULT.for_shape(t), "{t:?}");
        assert_eq!(odd_waves().words(t), [0; 4], "{t:?}");
        assert_eq!(place.bits(t)[7..], [0; 4], "{t:?}");
        seen += 1;
    }
    assert!(seen >= 12, "the shapes before the plan's: {seen}");
}
