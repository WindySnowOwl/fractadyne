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

/// The overlay's orbit with masses is the one the pictures are drawn from: step for step the deep
/// reference's, which the renderers iterate along, under both falloffs, with and without momentum, from
/// 0 and from a Julia set's point, on the Mandelbrot set, a Multibrot and Burning Ship. Over 24 steps, or
/// to where it gets away: rounding grows along an orbit, so a long one would tell nothing.
#[test]
fn an_orbit_is_the_references() {
    use crate::formula::{BURNING_SHIP, MANDELBROT, MULTIBROT3};
    let mut whole = 0;
    for falloff in [Falloff::Plane, Falloff::Space] {
        for momentum in [0.0, 0.5] {
            let m = Masses::new(pair(falloff).list().iter().copied(), falloff, momentum);
            for formula in [MANDELBROT, MULTIBROT3, BURNING_SHIP] {
                for (z0, c, julia) in [((0.0, 0.0), (-0.1, 0.05), false), ((0.15, -0.1), (-0.05, 0.1), true)] {
                    let got = m.orbit_points(z0, c, formula, 24, 1.0e8);
                    let (want, len, _) = crate::reference::reference_orbit_masses_t(
                        &bf(z0.0), &bf(z0.1), &bf(c.0), &bf(c.1), formula, &m, 24, P, julia,
                    );
                    let both = got.len().min(len as usize);
                    assert!(both >= 7, "{} and {len}: too short to tell", got.len());
                    whole += usize::from(both >= 24);
                    for (n, (g, w)) in got.iter().zip(&want).take(both).enumerate() {
                        let w = (f64::from(w[0]) + f64::from(w[2]), f64::from(w[1]) + f64::from(w[3]));
                        let off = (g.0 - w.0).hypot(g.1 - w.1) / (1.0 + w.0.hypot(w.1));
                        assert!(off < 1.0e-9, "{falloff:?} momentum {momentum} formula {formula} step {n}: {off}");
                    }
                    let plain = crate::orbit_points(z0, c, formula, 24, 1.0e8);
                    assert!((plain[2].0 - got[2].0).hypot(plain[2].1 - got[2].1) > 1.0e-3, "they bend it");
                }
            }
        }
    }
    assert!(whole >= 12, "only {whole} of 24 orbits stayed for all 24 steps");
}

/// Masses that move nothing leave the orbit as it is, bit for bit, and one far out ends where it left.
#[test]
fn an_orbit_without_a_pull_is_the_plain_one() {
    let c = (-0.75, 0.11);
    let plain = crate::orbit_points((0.0, 0.0), c, 0, 400, 16.0);
    let still = Masses::new([Mass { pull: 0.0, ..Mass::NEW }], Falloff::Plane, 0.5);
    for m in [Masses::default(), still] {
        assert_eq!(m.orbit_points((0.0, 0.0), c, 0, 400, 16.0), plain);
    }
    let out = one(Mass::NEW, Falloff::Plane).orbit_points((0.0, 0.0), (1.0, 1.0), 0, 400, 16.0);
    assert!(out.len() < 10 && out.iter().rev().skip(1).all(|z| z.0 * z.0 + z.1 * z.1 <= 16.0));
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

/// The BLA's linear part (`linear_part`, design §16): what J·δ leaves out of ΔF, against 2048 bits,
/// is within b·|δ|² for every δ up to `cap`, from `cap` itself down to a millionth of it (where it
/// says J is ΔF's first order: a wrong J would leave |J_err|·|δ| ≫ b·|δ|²). Both falloffs, a pull
/// with a swirl and a push, z far from the masses, near them and on each.
#[test]
fn the_linear_part_bounds_what_it_leaves_out() {
    let mul = |a: f64, b: f64| bf(a).mul(&bf(b), P, RM);
    for falloff in [Falloff::Plane, Falloff::Space] {
        let ms = pair(falloff);
        let mut worst: f64 = 0.0;
        for (zx, zy) in [
            (0.0, 0.0),
            (0.33, 0.04),
            (0.35, 0.0),
            (-0.7, 0.45),
            (-0.69, 0.46),
            (1.2, -0.8),
            (0.1, 0.3),
        ] {
            let (j, b, cap) = ms.linear_part(zx, zy);
            assert!(
                b > 0.0 && cap > 0.0 && cap.is_finite(),
                "{falloff:?} ({zx}, {zy}): b {b}, cap {cap}"
            );
            let (f0x, f0y) = ms.force_bf(&bf(zx), &bf(zy), P);
            for t in [1.0, 0.5, 0.1, 1e-2, 1e-4, 1e-6] {
                for (ux, uy) in [
                    (0.6, 0.8),
                    (-0.28, 0.96),
                    (1.0, 0.0),
                    (0.0, -1.0),
                    (-0.8, -0.6),
                ] {
                    let (dx, dy) = (ux * cap * t, uy * cap * t);
                    let (f1x, f1y) =
                        ms.force_bf(&bf(zx).add(&bf(dx), P, RM), &bf(zy).add(&bf(dy), P, RM), P);
                    let jx = mul(j[0], dx).add(&mul(j[1], dy), P, RM);
                    let jy = mul(j[2], dx).add(&mul(j[3], dy), P, RM);
                    let rx = to_f64(&f1x.sub(&f0x, P, RM).sub(&jx, P, RM));
                    let ry = to_f64(&f1y.sub(&f0y, P, RM).sub(&jy, P, RM));
                    let (r, d2) = (rx.hypot(ry), dx * dx + dy * dy);
                    assert!(
                        r <= b * d2,
                        "{falloff:?} at ({zx}, {zy}), δ = {t}·cap ({ux}, {uy}): left out {r:e} > b·|δ|² = {:e}",
                        b * d2
                    );
                    worst = worst.max(r / (b * d2));
                }
            }
        }
        // Not idle either: a bound a thousand times loose would shrink every skip as much.
        assert!(
            worst > 1e-3,
            "{falloff:?}: the bound is {:.0} times what it leaves out at worst",
            1.0 / worst
        );
    }
}

/// An orbit iterated here, independently of the reference builder: `Z_{n+1} = f(Z_n) + c + Σ F(Z_n)`
/// in `p` bits, for Mandelbrot and Burning Ship, as `f64` values to compare with a build's samples.
fn orbit_by_hand(
    z0: (f64, f64),
    c: (f64, f64),
    formula: u32,
    ms: &Masses,
    steps: usize,
    p: usize,
) -> Vec<(f64, f64)> {
    let b = |v: f64| BigFloat::from_f64(v, p);
    let (mut x, mut y) = (b(z0.0), b(z0.1));
    let (cx, cy) = (b(c.0), b(c.1));
    let mut out = vec![z0];
    for _ in 0..steps {
        let xx = x.mul(&x, p, RM);
        let yy = y.mul(&y, p, RM);
        let mut xy2 = x.mul(&y, p, RM).mul(&b(2.0), p, RM);
        if formula == crate::formula::BURNING_SHIP {
            xy2 = xy2.abs();
        }
        let (fx, fy) = ms.force_bf(&x, &y, p);
        let nx = xx.sub(&yy, p, RM).add(&cx, p, RM).add(&fx, p, RM);
        let ny = xy2.add(&cy, p, RM).add(&fy, p, RM);
        x = nx;
        y = ny;
        let (vx, vy) = (to_f64(&x), to_f64(&y));
        out.push((vx, vy));
        if vx * vx + vy * vy > 1e6 {
            break;
        }
    }
    out
}

/// ⭐The deep reference adds the masses' pull at Z_n after each step (design/masses.md step 4), in
/// the c plane and in a Julia view, for Mandelbrot and Burning Ship, under both falloffs: its
/// samples follow an orbit iterated here by hand to `f64`'s reach. (Adding the pull at Z_{n+1}
/// instead, or not at all, parts from it by the pull's own size within a step.)
#[test]
fn the_reference_orbit_adds_the_pull_at_each_step() {
    const PREC: usize = 256;
    for falloff in [Falloff::Plane, Falloff::Space] {
        // Gentler than `pair` and away from where these orbits settle, so they run the whole 60
        // steps (`pair` flings most orbits out within 20 under 1/r²).
        let ms = Masses::new(
            [
                Mass {
                    x: 0.6,
                    y: 0.5,
                    pull: 0.03,
                    swirl: 0.01,
                    soft: 0.1,
                },
                Mass {
                    x: -0.8,
                    y: -0.4,
                    pull: -0.02,
                    swirl: 0.0,
                    soft: 0.08,
                },
            ],
            falloff,
            0.0,
        );
        for formula in [crate::formula::MANDELBROT, crate::formula::BURNING_SHIP] {
            for (julia, z0, c) in [
                (false, (0.0, 0.0), (-0.2, 0.1)),
                (true, (-0.15, 0.05), (-0.2, 0.1)),
            ] {
                let b = |v: f64| BigFloat::from_f64(v, PREC);
                let (orbit, len, tail) = crate::reference_orbit_masses_t(
                    &b(z0.0),
                    &b(z0.1),
                    &b(c.0),
                    &b(c.1),
                    formula,
                    &ms,
                    60,
                    PREC,
                    julia,
                );
                let hand = orbit_by_hand(z0, c, formula, &ms, 60, PREC);
                // Neither escapes: every sample is compared.
                assert!(
                    len == 61 && hand.len() == 61,
                    "{falloff:?} formula {formula} julia {julia}: {len} and {} samples",
                    hand.len()
                );
                assert_eq!(tail.masses.as_ref(), Some(&ms));
                for (n, (s, h)) in orbit.iter().zip(&hand).enumerate() {
                    let (sx, sy) = crate::sample_xy(s);
                    let tol = 1e-13 * h.0.hypot(h.1).max(1.0);
                    assert!(
                        (sx - h.0).abs() <= tol && (sy - h.1).abs() <= tol,
                        "{falloff:?} formula {formula} julia {julia} step {n}: built ({sx}, {sy}) vs by hand ({}, {})",
                        h.0,
                        h.1
                    );
                }
            }
        }
    }
}

/// An orbit's samples, (re, im) each.
type Samples = Vec<(f64, f64)>;

/// [`orbit_by_hand`] with the masses' momentum μ (design/masses.md §17): `v ← μ·v + Σ F(Z_n)`,
/// `Z_{n+1} = f(Z_n) + c + v`, from `v = 0`; the samples of Z and of v.
fn orbit_by_hand_momentum(
    z0: (f64, f64),
    c: (f64, f64),
    formula: u32,
    ms: &Masses,
    steps: usize,
    p: usize,
) -> (Samples, Samples) {
    let b = |v: f64| BigFloat::from_f64(v, p);
    let (mut x, mut y) = (b(z0.0), b(z0.1));
    let (mut vx, mut vy) = (b(0.0), b(0.0));
    let (cx, cy, mu) = (b(c.0), b(c.1), b(ms.momentum()));
    let (mut zs, mut vs) = (vec![z0], vec![(0.0, 0.0)]);
    for _ in 0..steps {
        let xx = x.mul(&x, p, RM);
        let yy = y.mul(&y, p, RM);
        let mut xy2 = x.mul(&y, p, RM).mul(&b(2.0), p, RM);
        if formula == crate::formula::BURNING_SHIP {
            xy2 = xy2.abs();
        }
        let (fx, fy) = ms.force_bf(&x, &y, p);
        vx = vx.mul(&mu, p, RM).add(&fx, p, RM);
        vy = vy.mul(&mu, p, RM).add(&fy, p, RM);
        x = xx.sub(&yy, p, RM).add(&cx, p, RM).add(&vx, p, RM);
        y = xy2.add(&cy, p, RM).add(&vy, p, RM);
        let (zf, vf) = ((to_f64(&x), to_f64(&y)), (to_f64(&vx), to_f64(&vy)));
        zs.push(zf);
        vs.push(vf);
        if zf.0 * zf.0 + zf.1 * zf.1 > 1e6 {
            break;
        }
    }
    (zs, vs)
}

/// ⭐With momentum (design/masses.md §17) the reference carries the velocity: its Z samples follow an
/// orbit iterated here by hand with v ← μ·v + Σ F, and so do its V samples (V_0 = 0, one beside each
/// Z), in the c plane and a Julia view, Mandelbrot and Burning Ship, both falloffs. Without momentum
/// it records no V, and its Z is `reference_orbit_masses_t`'s bit for bit.
#[test]
fn the_reference_carries_the_momentum() {
    const PREC: usize = 256;
    for falloff in [Falloff::Plane, Falloff::Space] {
        let list = [
            Mass {
                x: 0.6,
                y: 0.5,
                pull: 0.03,
                swirl: 0.01,
                soft: 0.1,
            },
            Mass {
                x: -0.8,
                y: -0.4,
                pull: -0.02,
                swirl: 0.0,
                soft: 0.08,
            },
        ];
        let ms = Masses::new(list, falloff, 0.6);
        for formula in [crate::formula::MANDELBROT, crate::formula::BURNING_SHIP] {
            for (julia, z0, c) in [
                (false, (0.0, 0.0), (-0.2, 0.1)),
                (true, (-0.15, 0.05), (-0.2, 0.1)),
            ] {
                let b = |v: f64| BigFloat::from_f64(v, PREC);
                let (orbit, len, tail, v) = crate::reference_orbit_masses_vt(
                    &b(z0.0),
                    &b(z0.1),
                    &b(c.0),
                    &b(c.1),
                    formula,
                    &ms,
                    60,
                    PREC,
                    julia,
                );
                let (hz, hv) = orbit_by_hand_momentum(z0, c, formula, &ms, 60, PREC);
                let at = format!("{falloff:?} formula {formula} julia {julia}");
                assert!(
                    len == 61 && hz.len() == 61,
                    "{at}: {len} and {} samples",
                    hz.len()
                );
                assert_eq!(v.len(), orbit.len(), "{at}: a V sample beside each Z");
                assert_eq!(tail.masses.as_ref(), Some(&ms));
                for (n, ((s, w), (h, hw))) in
                    orbit.iter().zip(&v).zip(hz.iter().zip(&hv)).enumerate()
                {
                    let ((sx, sy), (wx, wy)) = (crate::sample_xy(s), crate::sample_xy(w));
                    let tol = 1e-13 * h.0.hypot(h.1).max(1.0);
                    assert!(
                        (sx - h.0).abs() <= tol && (sy - h.1).abs() <= tol,
                        "{at} step {n}: Z built ({sx}, {sy}) vs by hand ({}, {})",
                        h.0,
                        h.1
                    );
                    assert!(
                        (wx - hw.0).abs() <= tol && (wy - hw.1).abs() <= tol,
                        "{at} step {n}: V built ({wx}, {wy}) vs by hand ({}, {})",
                        hw.0,
                        hw.1
                    );
                }
                // Without momentum: no V, and the masses' own orbit bit for bit.
                let still = Masses::new(list, falloff, 0.0);
                let (o0, _, _, v0) = crate::reference_orbit_masses_vt(
                    &b(z0.0),
                    &b(z0.1),
                    &b(c.0),
                    &b(c.1),
                    formula,
                    &still,
                    60,
                    PREC,
                    julia,
                );
                let (o1, _, _) = crate::reference_orbit_masses_t(
                    &b(z0.0),
                    &b(z0.1),
                    &b(c.0),
                    &b(c.1),
                    formula,
                    &still,
                    60,
                    PREC,
                    julia,
                );
                assert!(v0.is_empty(), "{at}: V recorded without momentum");
                assert_eq!(o0, o1, "{at}: no momentum is the masses' orbit");
                // And the momentum moves the orbit: not the masses' orbit within the steps compared.
                assert!(
                    orbit.iter().zip(&o0).any(|(a, b)| a != b),
                    "{at}: the momentum moved nothing"
                );
            }
        }
    }
}

/// An orbit built with masses and extended later is the orbit built at once, sample for sample, and
/// masses that move no orbit build the fractal's own orbit, bit for bit.
#[test]
fn a_masses_orbit_extends_as_it_builds_and_still_masses_build_the_plain_one() {
    const PREC: usize = 256;
    let b = |v: f64| BigFloat::from_f64(v, PREC);
    let (zero, cx, cy) = (b(0.0), b(-0.1), b(0.65));
    let ms = pair(Falloff::Space);
    let mn = crate::formula::MANDELBROT;
    let (whole, whole_len, _) =
        crate::reference_orbit_masses_t(&zero, &zero, &cx, &cy, mn, &ms, 120, PREC, false);
    let (part, _, tail) =
        crate::reference_orbit_masses_t(&zero, &zero, &cx, &cy, mn, &ms, 40, PREC, false);
    let (ext, ext_len, _) = crate::extend_reference_orbit(&part, &tail, &cx, &cy, mn, 120, PREC);
    assert_eq!(ext_len, whole_len);
    let bits = |o: &[[f32; 4]]| {
        o.iter()
            .flat_map(|s| s.map(f32::to_bits))
            .collect::<Vec<_>>()
    };
    assert_eq!(bits(&ext), bits(&whole), "extended vs built at once");

    let still = Masses::new(
        [Mass {
            pull: 0.0,
            swirl: 0.0,
            ..Mass::NEW
        }],
        Falloff::Plane,
        0.0,
    );
    let (with, _, t) =
        crate::reference_orbit_masses_t(&zero, &zero, &cx, &cy, mn, &still, 120, PREC, false);
    let (plain, _, _) = crate::reference_orbit_t(&zero, &zero, &cx, &cy, mn, 120, PREC);
    assert_eq!(bits(&with), bits(&plain), "still masses vs the plain orbit");
    assert!(t.masses.is_none());
}
