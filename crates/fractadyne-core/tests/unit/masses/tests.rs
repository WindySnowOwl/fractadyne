use super::*;
use crate::to_f64;

const P: usize = 2048;

fn bf(v: f64) -> BigFloat {
    BigFloat::from_f64(v, P)
}

fn one(m: Mass, falloff: Falloff) -> Masses {
    Masses::new([m], falloff, 0.0)
}

/// A mass with a pull and a swirl, and one pushing, for the arithmetic tests.
fn pair(falloff: Falloff) -> Masses {
    Masses::new(
        [
            Mass { x: 0.35, y: 0.0, pull: 0.05, swirl: 0.02, soft: 0.05 },
            Mass { x: -0.7, y: 0.45, pull: -0.04, swirl: -0.03, soft: 0.02 },
        ],
        falloff,
        0.0,
    )
}

#[test]
fn still_masses_move_nothing() {
    assert!(!Masses::default().active());
    let still = Masses::new([Mass { pull: 0.0, swirl: 0.0, ..Mass::NEW }], Falloff::Plane, 0.0);
    assert!(!still.active());
    // Bit for bit zero, not a small number: a still mass adds nothing at all.
    for (zx, zy) in [(0.0, 0.0), (0.3, -0.2), (-1.5, 0.9)] {
        let (fx, fy) = still.force(zx, zy);
        assert_eq!((fx.to_bits(), fy.to_bits()), (0.0f64.to_bits(), 0.0f64.to_bits()));
    }
    assert!(Masses::new([Mass::NEW], Falloff::Plane, 0.0).active());
    assert!(Masses::new([Mass { pull: 0.0, swirl: 0.01, ..Mass::NEW }], Falloff::Plane, 0.0).active());
}

/// The caches' key: 0 without a mass that moves an orbit, the same for the same settings, another
/// for any setting a bit apart (at depth a bit changes the picture).
#[test]
fn the_key_tells_every_bit_apart() {
    assert_eq!(Masses::default().key(), 0);
    assert_eq!(Masses::new([Mass { pull: 0.0, swirl: 0.0, ..Mass::NEW }], Falloff::Space, 0.5).key(), 0);
    let base = pair(Falloff::Plane);
    assert_ne!(base.key(), 0);
    assert_eq!(base.key(), pair(Falloff::Plane).key());
    let next = |v: f64| f64::from_bits(v.to_bits() + 1);
    let m = base.list()[1];
    let variants = [
        Mass { x: next(m.x), ..m },
        Mass { y: next(m.y), ..m },
        Mass { pull: next(m.pull), ..m },
        Mass { swirl: next(m.swirl), ..m },
        Mass { soft: next(m.soft), ..m },
    ];
    for v in variants {
        let ms = Masses::new([base.list()[0], v], Falloff::Plane, 0.0);
        assert_ne!(ms.key(), base.key(), "{v:?}");
    }
    assert_ne!(pair(Falloff::Space).key(), base.key());
    assert_ne!(Masses::new(base.list().iter().copied(), Falloff::Plane, 0.25).key(), base.key());
    assert_ne!(Masses::new([base.list()[0]], Falloff::Plane, 0.0).key(), base.key());
}

#[test]
fn the_settings_are_held_to_what_the_arithmetic_takes() {
    // At most four; a mass whose position is not finite is left out.
    let many = Masses::new(
        (0..6).map(|k| Mass { x: k as f64 * 0.1, ..Mass::NEW }).chain([Mass { x: f64::NAN, ..Mass::NEW }]),
        Falloff::Plane,
        0.0,
    );
    assert_eq!(many.list().len(), MASSES_MAX);
    assert_eq!(many.list()[3].x, 0.30000000000000004);
    assert!(Mass { y: f64::INFINITY, ..Mass::NEW }.held().is_none());
    // The softness's floor, and a strength that is not a number is none.
    let m = Mass { soft: 0.0, pull: f64::NAN, swirl: f64::INFINITY, ..Mass::NEW }.held().unwrap();
    assert_eq!((m.soft, m.pull, m.swirl), (SOFT_MIN, 0.0, 0.0));
    assert_eq!(Mass { soft: f64::NAN, ..Mass::NEW }.held().unwrap().soft, SOFT_MIN);
    assert_eq!(Mass { soft: 0.3, ..Mass::NEW }.held().unwrap().soft, 0.3);
    // The momentum.
    assert_eq!(Masses::new([], Falloff::Plane, 2.0).momentum(), MOMENTUM_MAX);
    assert_eq!(Masses::new([], Falloff::Plane, -1.0).momentum(), 0.0);
    assert_eq!(Masses::new([], Falloff::Plane, f64::NAN).momentum(), 0.0);
    assert_eq!(Masses::new([], Falloff::Plane, 0.5).momentum(), 0.5);
    // The falloff's power.
    for f in [Falloff::Plane, Falloff::Space] {
        assert_eq!(Falloff::from_power(f.power()), Some(f));
    }
    assert_eq!(Falloff::from_power(3), None);
}

/// The softness keeps the pull finite: no NaN at the mass, and never past the bound, |g|/(2s) under
/// 1/r (r/(r² + s²) peaks at r = s) and |g|·2/(3√3 s²) under 1/r² (r/(r² + s²)^(3/2) peaks at
/// r = s/√2).
#[test]
fn the_softness_bounds_the_pull() {
    let m = Mass { x: 0.2, y: -0.1, pull: 0.2, swirl: -0.15, soft: SOFT_MIN };
    let g = m.pull.hypot(m.swirl);
    for (falloff, bound) in [
        (Falloff::Plane, g / (2.0 * m.soft)),
        (Falloff::Space, g * 2.0 / (3.0 * 3f64.sqrt() * m.soft * m.soft)),
    ] {
        let ms = one(m, falloff);
        assert_eq!(ms.force(m.x, m.y), (0.0, 0.0), "{falloff:?}: at the mass itself");
        let mut peak = 0.0f64;
        for k in 0..2000 {
            let r = 10f64.powf(-12.0 + 12.0 * k as f64 / 2000.0);
            let a = k as f64 * 0.7;
            let (fx, fy) = ms.force(m.x + r * a.cos(), m.y + r * a.sin());
            assert!(fx.is_finite() && fy.is_finite(), "{falloff:?} at r {r}");
            peak = peak.max(fx.hypot(fy));
        }
        assert!(peak <= bound * (1.0 + 1e-12), "{falloff:?}: peak {peak} over the bound {bound}");
        assert!(peak >= bound * 0.99, "{falloff:?}: peak {peak}: the sweep missed the bound {bound}");
    }
}

/// A mass on the real axis that only pulls or pushes keeps the picture's mirror symmetry, exactly.
#[test]
fn a_mass_on_the_real_axis_keeps_the_mirror_symmetry() {
    for falloff in [Falloff::Plane, Falloff::Space] {
        let ms = Masses::new(
            [Mass { x: 0.35, y: 0.0, pull: 0.05, swirl: 0.0, soft: 0.05 }, Mass { x: -1.2, y: 0.0, pull: -0.07, swirl: 0.0, soft: 0.03 }],
            falloff,
            0.0,
        );
        for (zx, zy) in [(0.1, 0.3), (-0.8, 0.05), (0.4, -1.1), (-2.0, 1e-9)] {
            let (ax, ay) = ms.force(zx, zy);
            let (bx, by) = ms.force(zx, -zy);
            assert_eq!((ax, ay), (bx, -by), "{falloff:?} at ({zx}, {zy})");
        }
    }
}

/// A swirl alone turns the pull sideways: F is perpendicular to p − z.
#[test]
fn a_swirl_alone_pulls_sideways() {
    let m = Mass { x: 0.1, y: 0.7, pull: 0.0, swirl: 0.08, soft: 0.05 };
    for falloff in [Falloff::Plane, Falloff::Space] {
        for (zx, zy) in [(0.0, 0.0), (0.5, 0.2), (-0.3, 1.4)] {
            let (fx, fy) = one(m, falloff).force(zx, zy);
            let dot = fx * (m.x - zx) + fy * (m.y - zy);
            assert!(dot.abs() <= 1e-15 * fx.hypot(fy) * (m.x - zx).hypot(m.y - zy), "{falloff:?}: {dot}");
        }
    }
}

/// The deep reference's pull and the CPU twin's agree to `f64`'s rounding.
#[test]
fn the_reference_pull_is_the_twins_to_f64() {
    for falloff in [Falloff::Plane, Falloff::Space] {
        let ms = pair(falloff);
        for (zx, zy) in [(0.0, 0.0), (0.3, 0.01), (-0.69, 0.44), (1.7, -1.3), (0.35, 0.0)] {
            let (fx, fy) = ms.force(zx, zy);
            let (bx, by) = ms.force_bf(&bf(zx), &bf(zy), 200);
            let (bx, by) = (to_f64(&bx), to_f64(&by));
            let scale = fx.hypot(fy).max(1e-300);
            assert!((fx - bx).abs() <= 1e-14 * scale && (fy - by).abs() <= 1e-14 * scale, "{falloff:?} at ({zx}, {zy}): ({fx}, {fy}) vs ({bx}, {by})");
        }
    }
}

/// ΔF in its safe form against F(Z + δ) − F(Z) in 2048 bits, at δ from 1e-3 down to 1e-300: within
/// a few parts in 1e13 of its size everywhere (a direct difference in `f64` would be all rounding
/// noise below δ ≈ 1e-16). Both falloffs, a pull with a swirl and a push, Z near and far from each
/// mass.
#[test]
fn the_safe_delta_matches_the_difference_in_2048_bits() {
    for falloff in [Falloff::Plane, Falloff::Space] {
        let ms = pair(falloff);
        for (zx, zy) in [(0.0, 0.0), (0.33, 0.04), (-0.69, 0.46), (1.2, -0.8)] {
            let (f0x, f0y) = ms.force_bf(&bf(zx), &bf(zy), P);
            for e in [-3, -10, -30, -100, -200, -300] {
                for (ux, uy) in [(0.6, 0.8), (-0.28, 0.96), (1.0, 0.0)] {
                    let (dx, dy) = (ux * 10f64.powi(e), uy * 10f64.powi(e));
                    let (sx, sy) = ms.delta_force(zx, zy, dx, dy);
                    let (f1x, f1y) = ms.force_bf(&bf(zx).add(&bf(dx), P, RM), &bf(zy).add(&bf(dy), P, RM), P);
                    let (tx, ty) = (to_f64(&f1x.sub(&f0x, P, RM)), to_f64(&f1y.sub(&f0y, P, RM)));
                    let size = tx.hypot(ty);
                    assert!(size > 0.0, "{falloff:?} ({zx}, {zy}) 1e{e}: the truth is zero");
                    let err = (sx - tx).hypot(sy - ty) / size;
                    assert!(err < 5e-13, "{falloff:?} at ({zx}, {zy}), δ 1e{e} ({ux}, {uy}): safe ({sx:e}, {sy:e}) vs ({tx:e}, {ty:e}), relative {err:e}");
                }
            }
        }
    }
}

/// For a δ that is not small (a pixel far from its reference, one landing on a mass), the safe form
/// is still F(Z + δ) − F(Z), in 2048 bits, about as closely as the plain `f64` difference is.
#[test]
fn a_large_delta_is_the_plain_difference() {
    for falloff in [Falloff::Plane, Falloff::Space] {
        let ms = pair(falloff);
        for ((zx, zy), (dx, dy)) in [((0.0, 0.0), (0.35, 0.0)), ((0.2, 0.3), (-0.9, 0.15)), ((-0.7, 0.45), (0.01, -0.02))] {
            let (sx, sy) = ms.delta_force(zx, zy, dx, dy);
            let (f0x, f0y) = ms.force_bf(&bf(zx), &bf(zy), P);
            let (f1x, f1y) = ms.force_bf(&bf(zx).add(&bf(dx), P, RM), &bf(zy).add(&bf(dy), P, RM), P);
            let (tx, ty) = (to_f64(&f1x.sub(&f0x, P, RM)), to_f64(&f1y.sub(&f0y, P, RM)));
            let (ax, ay) = ms.force(zx + dx, zy + dy);
            let (bx, by) = ms.force(zx, zy);
            let size = tx.hypot(ty);
            let safe = (sx - tx).hypot(sy - ty) / size;
            let plain = (ax - bx - tx).hypot(ay - by - ty) / size;
            assert!(safe < 1e-11, "{falloff:?} ({zx}, {zy}) + ({dx}, {dy}): safe relative {safe:e}, plain {plain:e}");
        }
    }
}
