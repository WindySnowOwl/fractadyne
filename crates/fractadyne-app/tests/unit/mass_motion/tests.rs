use super::*;
use fractadyne_core::masses::{Falloff, Mass};

/// One mass at the origin.
fn one(pull: f64, swirl: f64, falloff: Falloff) -> Masses {
    Masses::new(
        [Mass {
            x: 0.0,
            y: 0.0,
            pull,
            swirl,
            soft: 0.05,
        }],
        falloff,
        0.0,
    )
}

fn len((x, y): (f64, f64)) -> f64 {
    x.hypot(y)
}

/// Without masses the grid is the plane, bit for bit.
#[test]
fn without_masses_the_grid_is_the_plane() {
    let q = (0.3, -0.2);
    let d = grid_point(&Masses::default(), q, GRID_STRENGTH_MAX);
    assert_eq!(
        (d.0.to_bits(), d.1.to_bits()),
        (q.0.to_bits(), q.1.to_bits())
    );
}

/// A pull draws every point toward its mass and never past it (nearer, on the same ray, at any
/// strength); a push drives it off, at most e^0.35 times farther; a pure swirl turns it round the mass
/// at the same distance.
#[test]
fn a_pull_draws_in_a_push_drives_off_a_swirl_turns() {
    for falloff in [Falloff::Plane, Falloff::Space] {
        for strength in [1.0, 3.0, 10.0, 100.0] {
            for r in [0.001, 0.01, 0.05, 0.2, 1.0, 3.0] {
                for a in [0.3_f64, 2.0, 4.5] {
                    let q = (r * a.cos(), r * a.sin());
                    let p = grid_point(&one(0.05, 0.0, falloff), q, strength);
                    let ray = (p.0 * q.0 + p.1 * q.1) / (len(p) * len(q));
                    assert!(
                        len(p) < len(q) && ray > 1.0 - 1e-9,
                        "pull {falloff:?} G {strength} r {r}: {p:?}"
                    );
                    let s = grid_point(&one(-0.05, 0.0, falloff), q, strength);
                    assert!(
                        len(s) > len(q) && len(s) <= len(q) * 0.35_f64.exp() * (1.0 + 1e-12),
                        "push {falloff:?} G {strength} r {r}: {s:?}"
                    );
                    let w = grid_point(&one(0.0, 0.05, falloff), q, strength);
                    assert!(
                        (len(w) - len(q)).abs() <= 1e-12 * len(q),
                        "swirl {falloff:?}: {w:?}"
                    );
                    assert!(
                        len((w.0 - q.0, w.1 - q.1)) > 0.0,
                        "swirl turned nothing at r {r}"
                    );
                }
            }
        }
    }
}

/// Far from the masses, where their pull is small, the grid moves a point by the strength times the
/// pull an orbit's step takes there (`Masses::force`): the grid draws what the orbits feel.
#[test]
fn far_off_the_grid_is_the_pull_times_the_strength() {
    let masses = Masses::new(
        [
            Mass {
                x: 0.35,
                y: 0.0,
                pull: 0.05,
                swirl: 0.02,
                soft: 0.05,
            },
            Mass {
                x: -0.7,
                y: 0.45,
                pull: -0.04,
                swirl: -0.03,
                soft: 0.02,
            },
        ],
        Falloff::Plane,
        0.0,
    );
    // Far enough that each mass's term is small (its square is what the grid adds); the pull and the
    // push partly cancel, so the sum's relative error is a few times each term's.
    let q = (40.0, 30.0);
    let (fx, fy) = masses.force(q.0, q.1);
    for g in [1.0, 3.0, 10.0] {
        let p = grid_point(&masses, q, g);
        let (dx, dy) = (p.0 - q.0, p.1 - q.1);
        let off = len((dx - g * fx, dy - g * fy)) / len((g * fx, g * fy));
        assert!(
            off < 0.01,
            "G {g}: moved {:?}, the pull times G {:?} ({off:.4} apart)",
            (dx, dy),
            (g * fx, g * fy)
        );
    }
}

/// One mass never folds the grid: along a ray out from it, its points stay in order, for the
/// strongest pulls and pushes the sliders reach at the greatest strength, under either falloff.
#[test]
fn one_mass_never_folds_the_grid() {
    for falloff in [Falloff::Plane, Falloff::Space] {
        for pull in [0.05, -0.05, 0.2, -0.2] {
            let m = one(pull, 0.0, falloff);
            let mut last = 0.0;
            for i in 0..2000 {
                let r = 1e-4 * (3.0e4_f64).powf(i as f64 / 1999.0);
                let d = len(grid_point(&m, (r, 0.0), GRID_STRENGTH_MAX));
                assert!(
                    d > last,
                    "{falloff:?} pull {pull}: folds at r {r} ({d} after {last})"
                );
                last = d;
            }
        }
    }
}
