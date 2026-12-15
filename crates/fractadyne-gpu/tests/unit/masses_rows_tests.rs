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

// ---- the mirrors and lenses (design/optics.md step 3) ----

use fractadyne_core::optics::{Element, Kind, Optics, Shape};

fn optics(soft: f64) -> Optics {
    Optics::new(
        [
            Element {
                shape: Shape::Line {
                    ax: -1.05,
                    ay: 0.55,
                    bx: -0.15,
                    by: 0.95,
                },
                strength: 1.0,
            },
            Element {
                shape: Shape::Arc {
                    ax: -0.9,
                    ay: 0.0,
                    bx: 0.45,
                    by: 0.779,
                    bulge: 0.577,
                },
                strength: 0.0,
            },
            Element {
                shape: Shape::Lens {
                    ax: -0.7,
                    ay: -0.6,
                    bx: -0.7,
                    by: 0.6,
                    focal: -0.5,
                },
                strength: 0.3,
            },
        ],
        soft,
    )
}

/// Each active element's values go up as df32 pairs (sums within df32's reach of the f64), with its kind
/// and strength; an element of strength 0 is left out; the header says how many and whether hard; the
/// softness row carries 1/s and 2/s.
#[test]
fn the_optic_rows_carry_every_active_element_in_df32() {
    let m = Masses::default().with_optics(optics(0.25));
    let (head, soft, rows) = super::optic_rows(Some(&m));
    assert_eq!(head, [2, 0, 0, 0]);
    let back = |hi: f32, lo: f32| f64::from(hi) + f64::from(lo);
    let close = |got: f64, want: f64| (got - want).abs() <= 1e-14 * want.abs().max(1e-300);
    assert!(close(back(soft[0], soft[1]), 4.0) && close(back(soft[2], soft[3]), 8.0));
    for (k, g) in m.optics().geoms().iter().enumerate() {
        let r = &rows[5 * k..5 * k + 5];
        for (got, want) in [
            (back(r[0][0], r[0][1]), g.a.0),
            (back(r[0][2], r[0][3]), g.a.1),
            (back(r[1][0], r[1][1]), g.u.0),
            (back(r[1][2], r[1][3]), g.u.1),
            (back(r[2][0], r[2][1]), g.len),
            (back(r[2][2], r[2][3]), g.extra),
            (back(r[3][0], r[3][1]), g.mid.0),
            (back(r[3][2], r[3][3]), g.mid.1),
            (back(r[4][1], r[4][2]), g.strength),
        ] {
            assert!(close(got, want), "element {k}: {got} vs {want}");
        }
        let kind = match g.kind {
            Kind::Line => 0.0,
            Kind::Arc => 1.0,
            Kind::Parabola => 2.0,
            Kind::Lens => 3.0,
        };
        assert_eq!(r[4][0], kind);
    }
    assert!(
        rows[10..].iter().all(|r| *r == [0.0; 4]),
        "only two elements' rows are set"
    );
    // Hard: the header says so and the softness row is zeros.
    let hard = Masses::default().with_optics(optics(0.0));
    let (head, soft, _) = super::optic_rows(Some(&hard));
    assert_eq!((head, soft), ([2, 1, 0, 0], [0.0; 4]));
}

/// Without an active element (none, masses only, or strength 0): zeros, so the hop is skipped; and the
/// masses' own rows and price are what they were.
#[test]
fn no_active_element_is_all_zeros() {
    let zero = ([0u32; 4], [0.0f32; 4], [[0.0f32; 4]; super::OPTIC_ROWS]);
    assert_eq!(super::optic_rows(None), zero);
    assert_eq!(super::optic_rows(Some(&two(Falloff::Plane))), zero);
    let weak = Optics::new(
        [Element {
            shape: Shape::Line {
                ax: 0.0,
                ay: 0.0,
                bx: 1.0,
                by: 0.0,
            },
            strength: 0.0,
        }],
        0.25,
    );
    assert_eq!(
        super::optic_rows(Some(&Masses::default().with_optics(weak))),
        zero
    );
    assert_eq!(super::optics_steps(Some(&two(Falloff::Plane))), 0.0);
    // Masses with elements: the masses' rows unchanged by the elements.
    assert_eq!(
        super::mass_rows(Some(&two(Falloff::Plane).with_optics(optics(0.25)))),
        super::mass_rows(Some(&two(Falloff::Plane)))
    );
    // Elements without a mass that pulls: no masses' rows, no masses' price.
    let only = Masses::default().with_optics(optics(0.25));
    assert_eq!(super::mass_rows(Some(&only)).0, [0; 4]);
    assert_eq!(
        super::masses_steps(Some(&only)),
        super::optics_steps(Some(&only))
    );
    // The perturbation modes take no elements yet: an element adds nothing to their price.
    assert_eq!(super::masses_step_weight(0, Some(&only)), 1.0);
    assert_eq!(super::masses_step_weight(2, Some(&only)), 1.0);
}

/// The price: at or above what was measured on the RTX 3080 (design/optics.md step 3): one element
/// up to 2.7 plain steps a step (a line met nearly every step), four met 12.1.
#[test]
fn the_optics_price_is_at_or_above_what_was_measured() {
    let line = |n: usize| {
        Optics::new(
            (0..n).map(|k| Element {
                shape: Shape::Line {
                    ax: -0.3,
                    ay: 0.08 + 0.01 * k as f64,
                    bx: 0.1,
                    by: 0.08,
                },
                strength: 1.0,
            }),
            0.25,
        )
    };
    for (n, measured) in [(1, 2.7), (4, 12.1)] {
        let m = Masses::default().with_optics(line(n));
        assert!(super::optics_steps(Some(&m)) >= measured, "{n} elements");
    }
}
