use super::*;

/// Every coloring's key names it back, unknown keys are refused, and the shader ids are 0..5 in order.
#[test]
fn keys_round_trip_and_ids_are_in_order() {
    for (i, c) in LifeColoring::ALL.into_iter().enumerate() {
        assert_eq!(LifeColoring::from_key(c.key()), Some(c));
        assert_eq!(c.shader_id(), i as u32);
    }
    assert_eq!(LifeColoring::from_key(" trail "), Some(LifeColoring::Trail));
    assert_eq!(LifeColoring::from_key("Age"), None);
    assert_eq!(LifeColoring::from_key("smooth"), None);
    assert_eq!(LifeColoring::default(), LifeColoring::State);
}

/// Age, Trail and Birth read the counters; the rest do not.
#[test]
fn only_the_counter_colorings_read_counters() {
    let reads: Vec<&str> = LifeColoring::ALL
        .into_iter()
        .filter(|c| c.reads_counters())
        .map(|c| c.key())
        .collect();
    assert_eq!(reads, ["age", "trail", "birth"]);
}

/// A setting is clamped to its range, a non-number becomes the default, and a coloring without a
/// setting holds 0.
#[test]
fn settings_are_kept_in_range() {
    for c in LifeColoring::ALL {
        match (c.setting_range(), c.default_setting()) {
            (Some((lo, hi)), Some(d)) => {
                assert!(lo <= d && d <= hi, "{c:?}");
                assert_eq!(c.clamp_setting(lo / 2.0), lo);
                assert_eq!(c.clamp_setting(hi * 2.0), hi);
                assert_eq!(c.clamp_setting(f32::NAN), d);
                assert_eq!(c.clamp_setting(d), d);
            }
            (None, None) => assert_eq!(c.clamp_setting(5.0), 0.0),
            other => panic!("{c:?}: range and default disagree: {other:?}"),
        }
    }
}

fn value(c: LifeColoring, state: u8, counter: u16) -> f32 {
    c.cell_value(
        c.default_setting().unwrap_or(0.0),
        state,
        counter,
        3,
        0.5,
        10.0,
        2,
    )
}

/// Every coloring but Trail leaves a dead cell to the interior; Trail colors a recent death and
/// leaves an old one and a cell never alive to it.
#[test]
fn dead_cells_are_the_interior_but_a_recent_trail() {
    for c in LifeColoring::ALL {
        let t = value(c, 0, 5);
        if c == LifeColoring::Trail {
            assert!(
                t > 0.0 && t < 1.0,
                "a cell 5 generations dead is on the trail: {t}"
            );
        } else {
            assert_eq!(t, 0.0, "{c:?}");
        }
        assert_eq!(value(c, 0, COUNTER_MAX), 0.0, "{c:?}: never alive");
    }
    assert_eq!(
        value(LifeColoring::Trail, 0, 48),
        0.0,
        "the trail ends at its length"
    );
}

/// The values the design gives (design/automata.md §12): live cells in [0.3, 1] (Trail's at 1,
/// State's 1), the trail fading from 0.8 to 0.05 over its length.
#[test]
fn values_follow_the_design() {
    use LifeColoring::*;
    // Age: lifted log2(1 + age) / log2(1 + span), capped.
    assert_eq!(Age.cell_value(1000.0, 1, 0, 0, 0.0, 0.0, 2), LIFT);
    let a = Age.cell_value(1000.0, 1, 100, 0, 0.0, 0.0, 2);
    assert!((a - (LIFT + (1.0 - LIFT) * 101f32.log2() / 1001f32.log2())).abs() < 1e-6);
    assert_eq!(Age.cell_value(1000.0, 1, 5000, 0, 0.0, 0.0, 2), 1.0);
    // Trail: alive 1; dead 0.8 at death, falling by 0.75 over the length.
    assert_eq!(Trail.cell_value(48.0, 1, 7, 0, 0.0, 0.0, 2), 1.0);
    assert_eq!(Trail.cell_value(48.0, 0, 0, 0, 0.0, 0.0, 2), 0.8);
    assert!((Trail.cell_value(48.0, 0, 24, 0, 0.0, 0.0, 2) - 0.425).abs() < 1e-6);
    // A Generations dying state is not alive: on the trail, not aged.
    assert!(Trail.cell_value(48.0, 2, 1, 0, 0.0, 0.0, 4) < 0.8);
    assert_eq!(Age.cell_value(1000.0, 2, 1, 0, 0.0, 0.0, 4), 0.0);
    // Birth: the phase of generation − age in the cycle; born before the counters, the start.
    assert_eq!(Birth.cell_value(64.0, 1, 10, 0, 0.0, 10.0, 2), LIFT);
    assert!((Birth.cell_value(64.0, 1, 0, 0, 0.0, 32.0, 2) - (LIFT + 0.35)).abs() < 1e-6);
    assert!(
        (Birth.cell_value(64.0, 1, 40, 0, 0.0, 8.0, 2) - (LIFT + 0.7 * 32.0 / 64.0)).abs() < 1e-6,
        "wraps below 0"
    );
    assert_eq!(Birth.cell_value(64.0, 1, COUNTER_MAX, 0, 0.0, 8.0, 2), LIFT);
    // Neighbors: n / 8, lifted.
    assert_eq!(Neighbors.cell_value(0.0, 1, 0, 0, 0.0, 0.0, 2), LIFT);
    assert_eq!(Neighbors.cell_value(0.0, 1, 0, 8, 0.0, 0.0, 2), 1.0);
    // Distance: in RMS radii over the scale, capped.
    assert!((Distance.cell_value(2.5, 1, 0, 0, 1.25, 0.0, 2) - (LIFT + 0.35)).abs() < 1e-6);
    assert_eq!(Distance.cell_value(2.5, 1, 0, 0, 9.0, 0.0, 2), 1.0);
    // State: today's intensities.
    assert_eq!(State.cell_value(0.0, 1, 0, 0, 0.0, 0.0, 2), 1.0);
    assert!((State.cell_value(0.0, 3, 0, 0, 0.0, 0.0, 4) - 0.4).abs() < 1e-6);
}

/// Every live value is in (0, 1]: never the interior, never past the palette.
#[test]
fn live_values_stay_in_the_palette() {
    for c in LifeColoring::ALL {
        let s = c.default_setting().unwrap_or(0.0);
        for counter in [0u16, 1, 2, 63, 64, 999, 1000, 1001, 65534, COUNTER_MAX] {
            for n in 0..=8 {
                for d in [0.0f32, 0.3, 2.5, 100.0] {
                    for phase in [0.0f32, 1.0, 63.5] {
                        let t = c.cell_value(s, 1, counter, n, d, phase, 2);
                        assert!(
                            t > 0.0 && t <= 1.0,
                            "{c:?} counter {counter} n {n} d {d} phase {phase}: {t}"
                        );
                    }
                }
            }
        }
    }
}
