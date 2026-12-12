//! The derivative rewrite (design/custom-formulas.md §12 item 3): against central finite differences
//! of the formula's own `f64` orbit, its refusals, the unchanged primal orbit, and the settled
//! distance estimate against a brute-force distance to the nearest point of another basin.

use super::*;
use crate::ir::{parse::parse, settle_f64, OrbitEnd};

const H: f64 = 1.0e-6;

fn f(src: &str) -> Formula {
    parse(src).unwrap_or_else(|e| panic!("{src}: {e:?}"))
}

/// `z` after exactly `n` steps of `formula`, from the pixel `p` (as `c`, or as `z₀` in a Julia view
/// at the constant `jc`); `None` if the orbit stopped before `n`.
fn z_after(
    formula: &Formula,
    julia: Option<(f64, f64)>,
    p: (f64, f64),
    n: u32,
    params: &[(f64, f64)],
) -> Option<(f64, f64)> {
    let (z0, c) = match julia {
        Some(jc) => (p, jc),
        None => ((0.0, 0.0), p),
    };
    let s = settle_f64(formula, z0, c, params, n, f64::INFINITY).unwrap();
    (s.end == OrbitEnd::Limit && s.steps == n).then_some(s.z)
}

/// The derivative after `n` steps, as the derived formula carries it, and the central finite
/// difference of the original's orbit along the real axis.
fn both(
    src: &str,
    julia: Option<(f64, f64)>,
    p: (f64, f64),
    n: u32,
    params: &[(f64, f64)],
) -> ((f64, f64), (f64, f64)) {
    let orig = f(src);
    let derived = with_derivative(&orig, julia.is_some()).unwrap_or_else(|e| panic!("{src}: {e}"));
    let (z0, c) = match julia {
        Some(jc) => (p, jc),
        None => ((0.0, 0.0), p),
    };
    let s = settle_f64(&derived, z0, c, params, n, f64::INFINITY).unwrap();
    assert_eq!(
        (s.end, s.steps),
        (OrbitEnd::Limit, n),
        "{src}: the derived orbit ran {n} steps"
    );
    let dz = s.vars[usize::from(dz_var(&orig))];
    let plus = z_after(&orig, julia, (p.0 + H, p.1), n, params).expect("ran n steps");
    let minus = z_after(&orig, julia, (p.0 - H, p.1), n, params).expect("ran n steps");
    let fd = (
        (plus.0 - minus.0) / (2.0 * H),
        (plus.1 - minus.1) / (2.0 * H),
    );
    (dz, fd)
}

fn close(a: (f64, f64), b: (f64, f64)) -> bool {
    let d = (a.0 - b.0).hypot(a.1 - b.1);
    d <= 1.0e-5 * (1.0 + b.0.hypot(b.1))
}

/// (source, the Julia constant in a Julia view, the pixel, steps, parameters)
type Case = (
    &'static str,
    Option<(f64, f64)>,
    (f64, f64),
    u32,
    Vec<(f64, f64)>,
);

#[test]
fn the_derivative_is_the_finite_difference() {
    let plane: Option<(f64, f64)> = None;
    let cases: Vec<Case> = vec![
        ("z^2 + c", plane, (-0.5, 0.3), 8, vec![]),
        ("z^3 - p1*z + c", plane, (0.2, 0.4), 6, vec![(0.5, -0.25)]),
        ("z^7 + c", plane, (0.3, 0.5), 4, vec![]),
        ("sin(z) + c", plane, (0.8, 0.3), 6, vec![]),
        ("exp(z)*c", plane, (0.4, 0.2), 5, vec![]),
        ("cos(z)*c + z", plane, (0.4, 0.7), 5, vec![]),
        ("sinh(z) + cosh(z)*c", plane, (0.3, 0.2), 5, vec![]),
        ("tan(z) + tanh(z)*c", plane, (0.2, 0.3), 5, vec![]),
        ("sqrt(z + 2) + log(z + 3)*c", plane, (0.3, 0.2), 6, vec![]),
        ("z^2.5 + c", plane, (0.3, 0.4), 4, vec![]),
        ("z^z + c", plane, (0.5, 0.3), 4, vec![]),
        ("(z^2 + c - 1)/(2*z + c - 2)", plane, (1.3, 0.2), 6, vec![]),
        ("z^2 + c", Some((-0.75, 0.1)), (0.2, 0.3), 8, vec![]),
        // Newton's method in its own plane, Nova from its critical point 1, Magnet I.
        (
            "w = z\nz = z - (z^3 - 1)/(3*z^2)\n|z - w| > 0.000000001",
            Some((0.0, 0.0)),
            (0.7, 0.4),
            4,
            vec![],
        ),
        (
            "z = 1:\nw = z\nz = z - (z^3 - 1)/(3*z^2) + c\n|z - w| > 0.000000001",
            plane,
            (-0.5, 0.1),
            5,
            vec![],
        ),
        (
            "z = sqr((z^2 + c - 1)/(2*z + c - 2))\n|z| <= 100 && |z - 1| > 0.000001",
            plane,
            (1.6, 0.5),
            4,
            vec![],
        ),
        // An if block, each branch at its own point.
        (
            "if (real(z) > 0)\nz = z^2 + c\nelse\nz = z^2 - c\nendif",
            plane,
            (0.3, 0.2),
            5,
            vec![],
        ),
        (
            "if (real(z) > 0)\nz = z^2 + c\nelse\nz = z^2 - c\nendif",
            plane,
            (-0.3, 0.6),
            5,
            vec![],
        ),
        // A variable the iterate reads, set from c in the init section and from z each step.
        (
            "z = 0, k = c:\nz = z^2 + k\nk = k*0.9 + z*0.1",
            plane,
            (-0.4, 0.2),
            6,
            vec![],
        ),
        // The library's Phoenix: the step before's z through two variables, in its Julia view.
        (
            "t = z\nz = z*z + c + p1*y\ny = t",
            Some((0.56667, 0.0)),
            (0.3, 0.1),
            6,
            vec![(-0.5, 0.0)],
        ),
    ];
    for (src, julia, p, n, params) in cases {
        let (dz, fd) = both(src, julia, p, n, &params);
        assert!(
            close(dz, fd),
            "{src} at {p:?}: dz {dz:?}, finite difference {fd:?}"
        );
    }
}

/// The previous iterate as the IR's own leaf (the language reaches it only through variables):
/// `z² + c + p₁·z_prev`, its derivative the step before's dz.
#[test]
fn the_previous_iterate_takes_the_step_befores_derivative() {
    let mut b = Builder::new();
    let z = b.push(Op::Z);
    let z2 = b.push(Op::Sqr(z));
    let c = b.push(Op::C);
    let s = b.push(Op::Add(z2, c));
    let zp = b.push(Op::ZPrev);
    let p1 = b.push(Op::Param(0));
    let t = b.push(Op::Mul(p1, zp));
    let out = b.push(Op::Add(s, t));
    let orig = Formula::single(b.finish(out).unwrap());
    let params = [(-0.5, 0.0)];
    let derived = with_derivative(&orig, false).unwrap();
    let p = (0.3, 0.1);
    let n = 6;
    let s = settle_f64(&derived, (0.0, 0.0), p, &params, n, f64::INFINITY).unwrap();
    let dz = s.vars[usize::from(dz_var(&orig))];
    let plus = z_after(&orig, None, (p.0 + H, p.1), n, &params).unwrap();
    let minus = z_after(&orig, None, (p.0 - H, p.1), n, &params).unwrap();
    let fd = (
        (plus.0 - minus.0) / (2.0 * H),
        (plus.1 - minus.1) / (2.0 * H),
    );
    assert!(close(dz, fd), "dz {dz:?}, finite difference {fd:?}");
}

#[test]
fn a_non_holomorphic_iterate_has_none() {
    for (src, why) in [
        ("conj(z)^2 + c", "conj"),
        ("abs(z)^2 + c", "abs fold"),
        ("z*z + |z|*c*0.1 + c", "|z|"),
        ("real(z)*z + c", "real or imaginary"),
    ] {
        let e = with_derivative(&f(src), false).expect_err(src);
        assert!(e.to_string().contains(why), "{src}: {e}");
    }
}

/// A test or a variable that reads `|z|`, `re` or an abs fold costs nothing while the iterate does
/// not read it.
#[test]
fn a_test_or_variable_that_reads_the_modulus_is_free() {
    for src in [
        "z = sqr((z^2 + c - 1)/(2*z + c - 2))\n|z| <= 100 && |z - 1| > 0.000001",
        "r = |z|\nz = z^2 + c\nr < 4",
        "q = real(z)\nz = z^2 + c\n|z| < 4",
    ] {
        assert!(with_derivative(&f(src), false).is_ok(), "{src}");
    }
    // ...but a variable the iterate reads, computed from |z|, has none.
    let e = with_derivative(&f("r = |z|\nz = z^2 + r*c\nr < 4"), false).expect_err("r feeds z");
    assert!(e.to_string().contains("|z|"), "{e}");
}

/// The derived formula iterates as the original does, bit for bit: same steps, same `z`, same end.
#[test]
fn the_primal_orbit_is_unchanged() {
    for (src, julia, p) in [
        (
            "z = 1:\nw = z\nz = z - (z^3 - 1)/(3*z^2) + c\n|z - w| > 0.000000001",
            None,
            (-0.5, 0.1),
        ),
        (
            "z = sqr((z^2 + c - 1)/(2*z + c - 2))\n|z| <= 100 && |z - 1| > 0.000001",
            None,
            (1.6, 0.5),
        ),
        (
            "w = z\nz = z - (z^3 - 1)/(3*z^2)\n|z - w| > 0.000000001",
            Some((0.0, 0.0)),
            (0.7, 0.4),
        ),
        ("z^2 + c", None, (0.3, 0.6)),
    ] {
        let orig = f(src);
        let derived = with_derivative(&orig, julia.is_some()).unwrap();
        let (z0, c) = match julia {
            Some(jc) => (p, jc),
            None => ((0.0, 0.0), p),
        };
        let a = settle_f64(&orig, z0, c, &[], 500, 16.0).unwrap();
        let b = settle_f64(&derived, z0, c, &[], 500, 16.0).unwrap();
        assert_eq!((a.end, a.steps), (b.end, b.steps), "{src}");
        assert_eq!(
            (a.z.0.to_bits(), a.z.1.to_bits()),
            (b.z.0.to_bits(), b.z.1.to_bits()),
            "{src}"
        );
        assert_eq!(
            &b.vars[..a.vars.len()],
            &a.vars[..],
            "{src}: the formula's own variables"
        );
        assert_eq!(derived.vars(), 2 * orig.vars() + 2);
    }
}

/// Newton's method for z³ = 1 in its own plane: the root an orbit from `z0` settles on (0, 1, 2 by
/// angle), or `None`.
fn newton_root(z0: (f64, f64)) -> Option<usize> {
    let (mut x, mut y) = z0;
    for _ in 0..200 {
        // z − (z³ − 1)/(3z²)
        let (x2, y2) = (x * x - y * y, 2.0 * x * y);
        let (x3, y3) = (x2 * x - y2 * y, x2 * y + y2 * x);
        let (nx, ny) = (x3 - 1.0, y3);
        let (dx, dy) = (3.0 * x2, 3.0 * y2);
        let den = dx * dx + dy * dy;
        if den == 0.0 {
            return None;
        }
        let (qx, qy) = ((nx * dx + ny * dy) / den, (ny * dx - nx * dy) / den);
        x -= qx;
        y -= qy;
        if qx.hypot(qy) < 1.0e-12 {
            let t = y.atan2(x).rem_euclid(std::f64::consts::TAU);
            return Some(((t / (std::f64::consts::TAU / 3.0)).round() as usize) % 3);
        }
    }
    None
}

/// The distance from `p` to the nearest point that settles on another root: along 256 rays, the
/// first change found by stepping out and bisecting.
fn brute_distance(p: (f64, f64), root: usize) -> f64 {
    let mut best = f64::INFINITY;
    for k in 0..256 {
        let t = std::f64::consts::TAU * f64::from(k) / 256.0;
        let (ux, uy) = (t.cos(), t.sin());
        let at = |r: f64| newton_root((p.0 + r * ux, p.1 + r * uy));
        let mut lo = 0.0;
        let mut hi = 1.0e-6;
        while hi < 2.0 && at(hi) == Some(root) {
            lo = hi;
            hi *= 1.25;
        }
        if hi >= 2.0 {
            continue;
        }
        for _ in 0..40 {
            let m = 0.5 * (lo + hi);
            if at(m) == Some(root) {
                lo = m;
            } else {
                hi = m;
            }
        }
        best = best.min(hi);
    }
    best
}

/// The settled distance estimate against the brute-force distance on Newton's basins for z³ = 1:
/// the ratio is a constant up to the estimate's spread (Koebe's bounds allow a factor of 4 either
/// way for the exterior estimate), at points across the three basins near and far from an edge.
#[test]
fn the_settled_distance_follows_the_basins_edges() {
    let orig = f("w = z\nz = z - (z^3 - 1)/(3*z^2)\n|z - w| > 0.000000001");
    let derived = with_derivative(&orig, true).unwrap();
    let dzv = usize::from(dz_var(&orig));
    let mut ratios = Vec::new();
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    while ratios.len() < 40 {
        let p = (-1.5 + 3.0 * rnd(), -1.5 + 3.0 * rnd());
        let Some(root) = newton_root(p) else { continue };
        let s = settle_f64(&derived, p, (0.0, 0.0), &[], 200, f64::INFINITY).unwrap();
        assert_eq!(s.end, OrbitEnd::Test, "{p:?} settles");
        let step = (s.z.0 - s.z_before.0, s.z.1 - s.z_before.1);
        let (dz, dzp) = (s.vars[dzv], s.vars[dzv + 1]);
        let Some(de) = settled_distance(step, (dz.0 - dzp.0, dz.1 - dzp.1)) else {
            continue;
        };
        let truth = brute_distance(p, root);
        if truth.is_finite() && truth > 1.0e-5 {
            ratios.push(de / truth);
        }
    }
    ratios.sort_by(f64::total_cmp);
    let median = ratios[ratios.len() / 2];
    let (p10, p90) = (ratios[ratios.len() / 10], ratios[ratios.len() * 9 / 10]);
    eprintln!("settled distance / brute force on Newton's basins: p10 {p10:.3}, median {median:.3}, p90 {p90:.3}");
    assert!((0.1..=10.0).contains(&median), "median ratio {median}");
    assert!(p90 / p10 <= 16.0, "spread p90/p10 {}", p90 / p10);
}
