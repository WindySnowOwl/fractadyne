//! The basins' uniform rows (coloring plan D4): off, asked for with no cycle, and the two forms of
//! the smooth count, read back through the shader's own arithmetic (`basin_check`).

use super::{basin_rows, Basin, BASIN_EPS, BASIN_EPS_SUPER, BASIN_SUPER_LAMBDA};

/// `basin_check`'s fraction for an orbit point `d` from the cycle point, in f64 from the rows.
fn frac_of(k: [f32; 4], d: f64) -> f64 {
    let ld = d.ln();
    if k[3] == 2.0 {
        1.0 - (ld / f64::from(k[1])).ln() * f64::from(k[2])
    } else {
        (ld - f64::from(k[1])) * f64::from(k[2])
    }
}

fn basin(period: u32, log2_multiplier: f64) -> Basin {
    Basin {
        point: [-0.1, 0.72],
        period,
        log2_multiplier,
        degree: 2,
        plane: false,
    }
}

/// The parameter plane (D4 point 4): the switch at 2, `ln ε` and the degree, whatever else it holds;
/// the shader's model count reads those.
#[test]
fn the_plane_switches_to_two_with_the_gauge_and_the_degree() {
    for d in [2, 3, 8] {
        let (a, k) = basin_rows(Some(&Basin::plane(d)));
        assert_eq!(a, [0.0, 0.0, 0.0, 2.0]);
        assert_eq!(k, [0.0, BASIN_EPS.ln() as f32, 0.0, d as f32]);
    }
    let (a, _) = basin_rows(Some(&Basin {
        period: 3,
        log2_multiplier: -1.0,
        ..Basin::plane(2)
    }));
    assert_eq!(
        a[3], 2.0,
        "a plane is the plane, whatever cycle it was given"
    );
}

/// Not asked for: both rows zero, the shader's switch (`a.w`) off.
#[test]
fn off_is_all_zeros() {
    assert_eq!(basin_rows(None), ([0.0; 4], [0.0; 4]));
}

/// Asked for with no cycle to settle onto (period 0, a repelling or neutral multiplier, a point
/// that is not finite): the switch at -1, which the shader reads as "every interior pixel -1".
#[test]
fn no_cycle_switches_to_minus_one() {
    for b in [
        basin(0, -1.0),
        basin(3, 0.0),
        basin(3, 0.5),
        basin(3, f64::NAN),
        Basin { point: [f64::NAN, 0.0], ..basin(3, -1.0) },
        Basin { point: [0.0, f64::INFINITY], ..basin(3, -1.0) },
    ] {
        let (a, k) = basin_rows(Some(&b));
        assert_eq!(a, [0.0, 0.0, 0.0, -1.0], "{b:?}");
        assert_eq!(k, [0.0; 4], "{b:?}");
    }
}

/// A cycle that attracts linearly: the disk ε, the fraction 1 at its rim and 0 at its image a period
/// later (ε|λ|), and the count the same whichever visit reads it: a period on, the point sits |λ|
/// times nearer, `n/p` gains 1 and the fraction loses exactly 1.
#[test]
fn the_linear_count_is_the_same_at_every_visit() {
    for (p, l2) in [(3u32, -0.38), (5, -2.0), (1, -0.05), (7, -6.5)] {
        let b = basin(p, l2);
        let (a, k) = basin_rows(Some(&b));
        assert_eq!(a, [-0.1f32, 0.72, (BASIN_EPS * BASIN_EPS) as f32, 1.0]);
        assert_eq!(k[3], 1.0, "{p} {l2}: the linear form");
        assert!((f64::from(k[0]) - 1.0 / f64::from(p)).abs() < 1e-7);
        let lam = l2.exp2();
        assert!((frac_of(k, BASIN_EPS) - 1.0).abs() < 1e-5, "{p} {l2}: {}", frac_of(k, BASIN_EPS));
        assert!(frac_of(k, BASIN_EPS * lam).abs() < 1e-5, "{p} {l2}");
        let mut d = BASIN_EPS * 0.93;
        while d > BASIN_EPS * lam * lam * lam {
            let drop = frac_of(k, d) - frac_of(k, d * lam);
            assert!((drop - 1.0).abs() < 1e-4, "{p} {l2} at {d:e}: {drop}");
            d *= 0.71;
        }
    }
}

/// A cycle nearer superattracting than `BASIN_SUPER_LAMBDA` (and -inf, the exact center): the
/// wider disk, the double-log form, the fraction 1 at the rim, and a period on (the distance
/// raised to the degree) the fraction loses exactly 1.
#[test]
fn the_superattracting_count_is_the_same_at_every_visit() {
    let edge = BASIN_SUPER_LAMBDA.log2();
    for (deg, l2) in [(2u32, f64::NEG_INFINITY), (2, edge - 0.01), (3, -40.0), (8, -12.0)] {
        let b = Basin { degree: deg, ..basin(3, l2) };
        let (a, k) = basin_rows(Some(&b));
        assert_eq!(a, [-0.1f32, 0.72, (BASIN_EPS_SUPER * BASIN_EPS_SUPER) as f32, 1.0]);
        assert_eq!(k[3], 2.0, "{deg} {l2}: the superattracting form");
        assert!((frac_of(k, BASIN_EPS_SUPER) - 1.0).abs() < 1e-6);
        let mut d = BASIN_EPS_SUPER * 0.9;
        while d > 1e-30 {
            let next = d.powi(deg as i32);
            if next < 1e-300 {
                break;
            }
            let drop = frac_of(k, d) - frac_of(k, next);
            assert!((drop - 1.0).abs() < 1e-5, "{deg} {l2} at {d:e}: {drop}");
            d *= 0.37;
        }
    }
    // Just on the linear side of the edge the linear form holds.
    assert_eq!(basin_rows(Some(&basin(3, edge + 0.01))).1[3], 1.0);
}
