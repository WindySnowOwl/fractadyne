//! The masses' uniform rows and their price (design/masses.md step 3).

use fractadyne_core::masses::{Falloff, Mass, Masses};

fn two(falloff: Falloff) -> Masses {
    Masses::new(
        [
            Mass { x: 0.35, y: -1.0 / 3.0, pull: 0.05, swirl: -0.01, soft: 0.05 },
            Mass { x: -1.2, y: 0.3, pull: -0.03, swirl: 0.02, soft: 0.1 },
        ],
        falloff,
        0.0,
    )
}

/// Each setting goes up as a df32 pair whose sum is the f64 to within df32's reach, so the direct
/// loop iterates the settings the deep reference does (to that reach); the header says how many and
/// the falloff; the rest is zeros.
#[test]
fn the_rows_carry_every_setting_in_df32() {
    let m = two(Falloff::Space);
    let (head, rows) = super::mass_rows(Some(&m));
    assert_eq!(head, [2, 2, 0, 0]);
    let back = |hi: f32, lo: f32| f64::from(hi) + f64::from(lo);
    for (k, mass) in m.list().iter().enumerate() {
        let [p, g, s] = [rows[3 * k], rows[3 * k + 1], rows[3 * k + 2]];
        for (got, want) in [
            (back(p[0], p[1]), mass.x),
            (back(p[2], p[3]), mass.y),
            (back(g[0], g[1]), mass.pull),
            (back(g[2], g[3]), mass.swirl),
            (back(s[0], s[1]), mass.soft * mass.soft),
        ] {
            assert!((got - want).abs() <= 1e-14 * want.abs().max(1e-300), "mass {k}: {got} vs {want}");
        }
        assert_eq!((s[2], s[3]), (0.0, 0.0));
    }
    assert!(rows[6..].iter().all(|r| *r == [0.0; 4]), "only two masses' rows are set");
    assert_eq!(super::mass_rows(Some(&two(Falloff::Plane))).0, [2, 1, 0, 0]);
}

/// No masses, or none that moves an orbit: zeros, and the pipelines without the term.
#[test]
fn no_active_mass_is_all_zeros() {
    let zero = ([0u32; 4], [[0.0f32; 4]; 12]);
    assert_eq!(super::mass_rows(None), zero);
    assert_eq!(super::mass_rows(Some(&Masses::default())), zero);
    let still = Masses::new([Mass { pull: 0.0, swirl: 0.0, ..Mass::NEW }], Falloff::Plane, 0.0);
    assert_eq!(super::mass_rows(Some(&still)), zero);
    assert_eq!(super::masses_steps(Some(&still)), 0.0);
    assert_eq!(super::masses_steps(None), 0.0);
}

/// The price: what each count measured on the RTX 3080 (1.22, 1.71, 2.22, 2.71 plain steps a step
/// under 1/r; 1.32, 1.93, 2.55, 3.14 under 1/r²), priced at or a little above, never below.
#[test]
#[allow(clippy::approx_constant)] // 3.14 is a measured cost, not π
fn the_price_is_at_or_above_what_was_measured() {
    let measured = [(Falloff::Plane, [1.22, 1.71, 2.22, 2.71]), (Falloff::Space, [1.32, 1.93, 2.55, 3.14])];
    for (falloff, steps) in measured {
        let mut last = 0.0;
        for (k, want) in steps.iter().enumerate() {
            let m = Masses::new((0..=k).map(|i| Mass { x: i as f64, ..Mass::NEW }), falloff, 0.0);
            let price = 1.0 + super::masses_steps(Some(&m));
            assert!(price >= *want && price <= want * 1.1, "{falloff:?} {} masses: priced {price}, measured {want}", k + 1);
            assert!(price > last, "{falloff:?}: the price grows with the count");
            last = price;
        }
    }
}
