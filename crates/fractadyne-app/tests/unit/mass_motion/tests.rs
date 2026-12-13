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

/// Several masses, as a tour and the window show them: a pull, a push and a swirl, a pair, and the figure
/// eight at moments its masses are near each other and far apart.
fn several() -> Vec<Masses> {
    use fractadyne_core::masses::motion::{Motion, Preset};
    let at = |x: f64, y: f64, pull: f64, swirl: f64| Mass {
        x,
        y,
        pull,
        swirl,
        soft: 0.05,
    };
    let three = [
        at(0.0, 0.8, 0.05, 0.0),
        at(-1.25, -0.35, -0.04, 0.0),
        at(0.25, -0.6, 0.0, 0.05),
    ];
    let mut all = vec![
        Masses::new(three, Falloff::Plane, 0.0),
        Masses::new(three, Falloff::Space, 0.0),
        Preset::Binary.setup().at_rest(),
    ];
    let eight = Preset::Eight.setup();
    all.extend([3.8, 7.3, 12.3, 22.725].map(|t| {
        let motion = Motion {
            t,
            ..*eight.motion()
        };
        eight.clone().with_motion(motion).moved()
    }));
    all
}

/// Every mass stays where it is under the others' pulls, so each pinch, bulge and twist is at its mass (and
/// under its marker); added plainly they were off by up to a sixth of the picture.
#[test]
fn the_grid_stays_put_at_every_mass() {
    for masses in several() {
        for m in masses.list() {
            let d = grid_point(&masses, (m.x, m.y), GRID_STRENGTH_MAX);
            let off = len((d.0 - m.x, d.1 - m.y));
            assert!(off < 1.0e-12, "{off} at ({}, {})", m.x, m.y);
        }
    }
}

/// Between several masses the grid does not fold at the strength it comes with: the share of the plane
/// round them where it turns over is under a half a percent (added plainly: up to 30%).
#[test]
fn the_grid_between_masses_does_not_fold() {
    for masses in several() {
        let (mut over, mut n) = (0, 0);
        let e = 1.0e-6;
        for i in 0..300 {
            for j in 0..200 {
                let q = (-2.0 + f64::from(i) * 0.01, -1.0 + f64::from(j) * 0.01);
                let at = |x: f64, y: f64| grid_point(&masses, (x, y), GRID_STRENGTH_DEFAULT);
                let (o, a, b) = (at(q.0, q.1), at(q.0 + e, q.1), at(q.0, q.1 + e));
                let area = (a.0 - o.0) * (b.1 - o.1) - (b.0 - o.0) * (a.1 - o.1);
                n += 1;
                over += usize::from(area < 0.0);
            }
        }
        assert!(over * 200 < n, "{over} of {n} turned over: {masses:?}");
    }
}
