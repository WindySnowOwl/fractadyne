use super::*;

const BUDGET: u32 = 1 << 21;

fn close(a: [f64; 2], b: [f64; 2], tol: f64) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= tol
}

/// The period-2 bulb's cycle in closed form: `z± = (−1 ± √(−3 − 4c)) / 2`, multiplier `4(1 + c)`.
fn bulb2(c: [f64; 2]) -> ([f64; 2], [f64; 2], f64) {
    // √(w) for w = −3 − 4c, principal branch.
    let w = [-3.0 - 4.0 * c[0], -4.0 * c[1]];
    let r = w[0].hypot(w[1]);
    let s = [((r + w[0]) / 2.0).sqrt(), (((r - w[0]) / 2.0).sqrt()).copysign(w[1])];
    let a = [(-1.0 + s[0]) / 2.0, s[1] / 2.0];
    let b = [(-1.0 - s[0]) / 2.0, -s[1] / 2.0];
    let lambda = 4.0 * (1.0 + c[0]).hypot(c[1]);
    if a[0].hypot(a[1]) <= b[0].hypot(b[1]) { (a, b, lambda) } else { (b, a, lambda) }
}

/// The trap-shape study's view U, the edge of the period-2 bulb (multiplier 0.976): the cycle
/// `{z+, z−}` in orbit order from the point nearest 0, as the closed form has it.
#[test]
fn the_period_2_bulb_s_cycle_is_the_closed_form() {
    let c = [-0.9173735445860097, 0.22966943698602013];
    let (zp, zm, lambda) = bulb2(c);
    let cyc = attracting_cycle(c, 2, BUDGET, MAX_PERIOD).expect("an attracting cycle");
    assert_eq!(cyc.period(), 2);
    assert!(close(cyc.points[0], zp, 1e-12) && close(cyc.points[1], zm, 1e-12), "{:?} vs {zp:?} {zm:?}", cyc.points);
    assert!((cyc.log2_multiplier - lambda.log2()).abs() < 1e-9, "{} vs {}", cyc.log2_multiplier, lambda.log2());
}

/// The main cardioid: one point, the attracting fixed point `(1 − √(1 − 4c)) / 2`; the center 0 is
/// superattracting.
#[test]
fn the_main_cardioid_s_fixed_point() {
    let zero = attracting_cycle([0.0, 0.0], 2, BUDGET, MAX_PERIOD).expect("c = 0");
    assert_eq!(zero.points, vec![[0.0, 0.0]]);
    assert_eq!(zero.log2_multiplier, f64::NEG_INFINITY);
    let c = [0.2, 0.1];
    let cyc = attracting_cycle(c, 2, BUDGET, MAX_PERIOD).expect("inside the cardioid");
    assert_eq!(cyc.period(), 1);
    // 1 − 4c = 0.2 − 0.4i; z* = (1 − √(1 − 4c)) / 2.
    let w: [f64; 2] = [0.2, -0.4];
    let r = w[0].hypot(w[1]);
    let s = [((r + w[0]) / 2.0).sqrt(), -((r - w[0]) / 2.0).sqrt()];
    let z = [(1.0 - s[0]) / 2.0, -s[1] / 2.0];
    assert!(close(cyc.points[0], z, 1e-12), "{:?} vs {z:?}", cyc.points[0]);
    assert!(cyc.log2_multiplier < 0.0);
}

/// A period-3 component (the "rabbit", near its nucleus) and a Multibrot 3 fixed point: each point
/// is the image of the one before, and the cycle closes.
#[test]
fn other_periods_and_degrees_close_on_themselves() {
    for (c, d, p) in [([-0.1226, 0.7449], 2u32, 3usize), ([0.1, 0.05], 3, 1), ([-1.7549, 0.0], 2, 3)] {
        let cyc = attracting_cycle(c, d, BUDGET, MAX_PERIOD).unwrap_or_else(|| panic!("c {c:?} d {d}"));
        assert_eq!(cyc.period(), p, "c {c:?} d {d}");
        for k in 0..p {
            let next = step(cyc.points[k], c, d);
            assert!(close(next, cyc.points[(k + 1) % p], 1e-12), "c {c:?}: point {k} does not map to the next");
        }
        assert!(cyc.log2_multiplier < 0.0);
    }
}

/// Outside the set the orbit escapes: no cycle.
#[test]
fn no_cycle_outside_the_set() {
    for c in [[0.3, 0.0], [1.0, 0.0], [-2.1, 0.0], [0.0, 1.5], [0.5, 0.5]] {
        assert_eq!(attracting_cycle(c, 2, BUDGET, MAX_PERIOD), None, "c {c:?}");
    }
    // A cycle that does not attract is refused even when an orbit sits on it: the repelling fixed
    // point of c = 0.2 + 0.1i, (1 + √(1 − 4c)) / 2, where |f'| = |2z| is about 1.6.
    let w: [f64; 2] = [0.2, -0.4];
    let r = w[0].hypot(w[1]);
    let s = [((r + w[0]) / 2.0).sqrt(), -((r - w[0]) / 2.0).sqrt()];
    let rep = [(1.0 + s[0]) / 2.0, s[1] / 2.0];
    assert!(close(step(rep, [0.2, 0.1], 2), rep, 1e-12), "the fixed point");
    assert_eq!(cycle_of_orbit(&[rep, rep, rep, rep], None, 2, MAX_PERIOD), None);
}

/// Near a component's edge the orbit settles slowly (the multiplier near 1). At 0.999 the search
/// finds the cycle: successive periods repeat before the orbit arrives, and Newton finishes the way.
/// At 0.999999 the 2-cycle sits 0.0005 either side of the repelling fixed point it budded from, and
/// Newton from an orbit that has not settled can land there; whatever the search returns, it is
/// never a wrong cycle (2026-11-24: it took the fixed point for the cycle before `true_cycle`).
#[test]
fn near_an_edge_the_cycle_is_found_or_none_never_a_wrong_one() {
    for lambda in [0.999, 0.999_999] {
        let c = [-1.0 + lambda / 4.0, 0.0];
        let found = attracting_cycle(c, 2, BUDGET, MAX_PERIOD);
        if lambda == 0.999 {
            assert!(found.is_some(), "multiplier 0.999 settles within the budget");
        }
        if let Some(cyc) = found {
            assert_eq!(cyc.period(), 2, "multiplier {lambda}");
            let (zp, zm, l) = bulb2(c);
            assert!(close(cyc.points[0], zp, 1e-9) && close(cyc.points[1], zm, 1e-9), "multiplier {lambda}: {:?}", cyc.points);
            assert!((cyc.log2_multiplier - l.log2()).abs() < 1e-6);
        }
    }
}

/// A reference orbit's samples give the same cycle: one that settled (read off its last points,
/// repeated twice) and one built to its nucleus (closed at its period, superattracting).
#[test]
fn a_reference_orbit_gives_its_cycle() {
    let c = [-0.9173735445860097, 0.22966943698602013];
    let mut z = vec![[0.0f64, 0.0]];
    for _ in 0..5000 {
        let w = *z.last().unwrap();
        z.push(step(w, c, 2));
    }
    let from_orbit = cycle_of_orbit(&z, None, 2, MAX_PERIOD).expect("settled");
    let direct = attracting_cycle(c, 2, BUDGET, MAX_PERIOD).unwrap();
    assert_eq!(from_orbit.period(), 2);
    for k in 0..2 {
        assert!(close(from_orbit.points[k], direct.points[k], 1e-9), "{k}");
    }
    // The period-3 nucleus orbit: Z_0 = 0, Z_1 = c, Z_2, Z_3 ≈ 0 (the build stops there).
    let n3 = [-0.12256116687665361, 0.7448617666197442];
    let mut orbit = vec![[0.0f64, 0.0]];
    for _ in 0..3 {
        let w = *orbit.last().unwrap();
        orbit.push(step(w, n3, 2));
    }
    let nucleus = cycle_of_orbit(&orbit, Some(3), 2, MAX_PERIOD).expect("closed");
    assert_eq!(nucleus.points.len(), 3);
    assert_eq!(nucleus.points[0], [0.0, 0.0]);
    assert_eq!(nucleus.log2_multiplier, f64::NEG_INFINITY);
    // An escaping orbit, and one that has not settled, give none.
    let mut out = vec![[0.0f64, 0.0]];
    for _ in 0..20 {
        let w = *out.last().unwrap();
        out.push(step(w, [0.5, 0.0], 2));
        if out.last().unwrap()[0].abs() > 1e3 {
            break;
        }
    }
    assert_eq!(cycle_of_orbit(&out, None, 2, MAX_PERIOD), None);
    assert_eq!(cycle_of_orbit(&z[..40], None, 2, MAX_PERIOD), None, "40 steps at multiplier 0.976 have not settled");
}

/// A reference as the app stores it (packed samples, the build's tail), built by the reference
/// builder at the view's precision: inside the period-2 bulb it settles on the closed form's cycle;
/// outside the set it escapes and has none.
#[test]
fn a_stored_reference_gives_its_cycle() {
    let bf = |s: &str| crate::parse_bf_prec(s, 128).expect("a number");
    let (zero, prec) = (bf("0"), 128usize);
    let c = [-0.9173735445860097, 0.22966943698602013];
    let (orbit, len, tail) = crate::reference_orbit_t(&zero, &zero, &bf("-0.9173735445860097"), &bf("0.22966943698602013"), 0, 20_000, prec);
    assert!(!tail.escaped);
    let cyc = cycle_of_reference(&orbit, len, Some(&tail), 2).expect("settled on its cycle");
    let (zp, zm, _) = bulb2(c);
    assert_eq!(cyc.period(), 2);
    assert!(close(cyc.points[0], zp, 1e-9) && close(cyc.points[1], zm, 1e-9), "{:?}", cyc.points);
    let (orbit, len, tail) = crate::reference_orbit_t(&zero, &zero, &bf("0.3"), &bf("0"), 0, 20_000, prec);
    assert!(tail.escaped);
    assert_eq!(cycle_of_reference(&orbit, len, Some(&tail), 2), None);
}

/// The period-2 bulb's multiplier is `4(1 + c)`, complex: the cycle's [`Cycle::multiplier`].
#[test]
fn a_cycle_s_multiplier_is_complex_and_its_modulus_the_log2_one() {
    for c in [
        [-0.9173735445860097, 0.22966943698602013],
        [-1.1, 0.1],
        [-0.8, -0.05],
    ] {
        let cyc = attracting_cycle(c, 2, BUDGET, MAX_PERIOD).expect("an attracting cycle");
        let m = cyc.multiplier(2);
        let want = [4.0 * (1.0 + c[0]), 4.0 * c[1]];
        assert!(close(m, want, 1e-9), "{m:?} vs {want:?} at {c:?}");
        assert!((m[0].hypot(m[1]).log2() - cyc.log2_multiplier).abs() < 1e-9);
    }
}

/// `√w`, principal branch.
fn csqrt(w: [f64; 2]) -> [f64; 2] {
    let r = w[0].hypot(w[1]);
    [
        ((r + w[0]) / 2.0).sqrt(),
        (((r - w[0]) / 2.0).sqrt()).copysign(w[1]),
    ]
}

/// The exact count read off the orbit of `z^d + c` from 0, about its attracting fixed point `a`:
/// `n + 1 + (ln|z_n − a| − ln ε)/(−ln|λ|)` at the first step past `1e-9·|λ|` from it, where the map
/// is linear (what the prototype's R reads, in f64).
fn orbit_count(c: [f64; 2], a: [f64; 2], lambda: [f64; 2], d: u32) -> f64 {
    let ll = lambda[0].hypot(lambda[1]).ln();
    let mut z = [0.0f64, 0.0];
    for n in 0..10_000_000u64 {
        let e = (z[0] - a[0]).hypot(z[1] - a[1]);
        if e < 1e-9 * (-ll).exp() {
            return n as f64 + 1.0 + (e.ln() - BASIN_EPS.ln()) / -ll;
        }
        let mut w = z;
        for _ in 1..d {
            w = [w[0] * z[0] - w[1] * z[1], w[0] * z[1] + w[1] * z[0]];
        }
        z = [w[0] + c[0], w[1] + c[1]];
    }
    panic!("the orbit did not settle at {c:?}");
}

/// ⭐For the main cardioid the model IS the map (`p = 1`): the count from the multiplier alone is the
/// count read off each orbit, at the cardioid's center, partway out and near its edge.
#[test]
fn the_model_count_is_the_main_cardioid_s_count_read_off_its_orbits() {
    for c in [
        [0.0, 0.0001],
        [0.2, 0.1],
        [-0.3, 0.4],
        [-0.6, 0.2],
        [0.24, 0.0],
    ] {
        // The attracting fixed point a = (1 − √(1 − 4c))/2, λ = 2a.
        let s = csqrt([1.0 - 4.0 * c[0], -4.0 * c[1]]);
        let a = [(1.0 - s[0]) / 2.0, -s[1] / 2.0];
        let lambda = [2.0 * a[0], 2.0 * a[1]];
        assert!(
            lambda[0].hypot(lambda[1]) < 1.0,
            "{c:?} is not in the main cardioid"
        );
        let got = basin_model_count(lambda, 2).expect("a count");
        let want = orbit_count(c, a, lambda, 2);
        assert!(
            (got - want).abs() < 1e-4 * want.abs().max(1.0),
            "{got} vs {want} at {c:?}"
        );
    }
}

/// The same for Multibrot 3's main component: `c = a − a³` for the fixed point `a`, `λ = 3a²`.
#[test]
fn the_model_count_is_multibrot_3_s_count_read_off_its_orbits() {
    for a in [[0.3f64, 0.2], [-0.1, 0.45], [0.05, -0.02]] {
        let a3 = [
            a[0] * a[0] * a[0] - 3.0 * a[0] * a[1] * a[1],
            3.0 * a[0] * a[0] * a[1] - a[1] * a[1] * a[1],
        ];
        let c = [a[0] - a3[0], a[1] - a3[1]];
        let lambda = [3.0 * (a[0] * a[0] - a[1] * a[1]), 6.0 * a[0] * a[1]];
        assert!(lambda[0].hypot(lambda[1]) < 1.0);
        let got = basin_model_count(lambda, 3).expect("a count");
        let want = orbit_count(c, a, lambda, 3);
        assert!(
            (got - want).abs() < 1e-4 * want.abs().max(1.0),
            "{got} vs {want} at a = {a:?}"
        );
    }
}

/// ⭐The shader stops a million times sooner ([`BASIN_MODEL_STOP_GPU`]): with the first Koenigs term
/// it reads what the deep stop does. ANTI-VACUITY: without the term the same early stop is off by
/// ten times more (4.6e-4 of the count at worst, 2026-12-07), so the term is what makes it good.
#[test]
fn the_shader_s_early_stop_with_the_koenigs_term_reads_what_the_deep_one_does() {
    let (mut worst_with, mut worst_without) = (0.0f64, 0.0f64);
    for d in [2, 3, 5] {
        for (r, th) in [
            (0.05, 0.3),
            (0.4, 1.9),
            (0.7, -2.5),
            (0.9, 0.1),
            (0.97, 3.0),
            (0.6, 0.0),
        ] {
            let lambda = [r * f64::cos(th), r * f64::sin(th)];
            let deep = basin_model_count(lambda, d).unwrap();
            let early = basin_model_count_at(lambda, d, BASIN_MODEL_STOP_GPU, true).unwrap();
            let bare = basin_model_count_at(lambda, d, BASIN_MODEL_STOP_GPU, false).unwrap();
            worst_with = worst_with.max((early - deep).abs() / deep.abs().max(1.0));
            worst_without = worst_without.max((bare - deep).abs() / deep.abs().max(1.0));
        }
    }
    assert!(
        worst_with < 2e-5,
        "the early stop with the Koenigs term is off by {worst_with} of the count"
    );
    assert!(
        worst_without > 10.0 * worst_with && worst_without > 2e-4,
        "without the Koenigs term: {worst_without}, with: {worst_with}"
    );
}

/// The early stop's radius (D4 point 3) for the rabbit, a period-5 bulb's Julia set and one near the
/// main cardioid's edge: found, and every orbit started anywhere in the disk (a grid over it, edge
/// included) settles onto the cycle point and never escapes, which is all the stop relies on.
#[test]
fn every_orbit_in_the_stop_disk_settles_onto_the_cycle() {
    for c in [
        [-0.12256116687665, 0.74486176661974],
        [-0.495309, 0.550322],
        [0.2, 0.52],
    ] {
        let cyc = attracting_cycle(c, 2, BUDGET, MAX_PERIOD).expect("an attracting cycle");
        let r = stop_radius(&cyc, c, 2, 1e-2).expect("a stop radius");
        assert!(r > 1e-6, "{c:?}: radius {r}");
        let a = cyc.points[0];
        let p = cyc.period();
        for i in -10..=10 {
            for j in -10..=10 {
                let (u, v) = (f64::from(i) / 10.0, f64::from(j) / 10.0);
                if u * u + v * v > 1.0 {
                    continue;
                }
                let mut z = [a[0] + r * u, a[1] + r * v];
                let mut worst = 0.0f64;
                for _ in 0..3000 {
                    for _ in 0..p {
                        z = [z[0] * z[0] - z[1] * z[1] + c[0], 2.0 * z[0] * z[1] + c[1]];
                        assert!(
                            z[0].hypot(z[1]) < 4.0,
                            "{c:?}: an orbit from the disk escaped"
                        );
                    }
                    worst = worst.max((z[0] - a[0]).hypot(z[1] - a[1]));
                }
                assert!(worst <= r, "{c:?}: a period on, an orbit from the disk was {worst} from the point, past {r}");
                assert!(
                    (z[0] - a[0]).hypot(z[1] - a[1]) < 1e-6,
                    "{c:?}: it did not settle"
                );
            }
        }
    }
    assert_eq!(
        stop_radius(
            &Cycle {
                points: vec![],
                log2_multiplier: -1.0
            },
            [0.0, 0.0],
            2,
            1e-2
        ),
        None
    );
}

/// No jump where the first step is read in closed form, a count that grows toward the edge, and no
/// count for a cycle that does not attract.
#[test]
fn the_model_count_is_continuous_grows_outward_and_needs_an_attracting_cycle() {
    for d in [2, 3, 5] {
        let lo = basin_model_count([BASIN_MODEL_CLOSED * (1.0 - 1e-9), 0.0], d).unwrap();
        let hi = basin_model_count([BASIN_MODEL_CLOSED * (1.0 + 1e-9), 0.0], d).unwrap();
        assert!(
            (lo - hi).abs() < 1e-6,
            "degree {d}: {lo} vs {hi} across the closed form"
        );
    }
    let counts: Vec<f64> = [0.01, 0.3, 0.7, 0.95, 0.995]
        .iter()
        .map(|r| basin_model_count([*r * 0.6, *r * 0.8], 2).unwrap())
        .collect();
    assert!(counts.windows(2).all(|w| w[0] < w[1]), "{counts:?}");
    assert_eq!(basin_model_count([0.0, 0.0], 2), Some(0.0));
    assert_eq!(basin_model_count([0.6, 0.8], 2), None);
    assert_eq!(basin_model_count([1.2, 0.0], 2), None);
    assert_eq!(basin_model_count([f64::NAN, 0.0], 2), None);
}

/// The interior distance (coloring plan G1) of `c`, its cycle found as the app's twin finds it.
fn inside_distance(c: [f64; 2], d: u32) -> Option<f64> {
    attracting_cycle(c, d, BUDGET, MAX_PERIOD).and_then(|cy| interior_distance(&cy, d))
}

/// The prototype's anchors (`prototype/interior_de`, and TODO.md's from 2026-08-14): the main
/// cardioid's center 0.5, the period-2 bulb's 0.25, a point inside the cardioid 0.563489.
#[test]
fn the_interior_distance_holds_its_anchors() {
    let at = |c: [f64; 2]| inside_distance(c, 2).unwrap();
    assert!((at([0.0, 0.0]) - 0.5).abs() < 1e-12, "{}", at([0.0, 0.0]));
    assert!(
        (at([-1.0, 0.0]) - 0.25).abs() < 1e-12,
        "{}",
        at([-1.0, 0.0])
    );
    assert!(
        (at([-0.1, 0.1]) - 0.563489).abs() < 1e-6,
        "{}",
        at([-0.1, 0.1])
    );
}

/// The main cardioid in closed form: its fixed point has λ = 1 − √(1 − 4c), and one step gives
/// ∂c = 1, ∂z∂z = 2, ∂c∂z = 0, so d = (1 − |λ|²)·|1 − λ| / 2.
#[test]
fn the_main_cardioid_s_distance_is_the_closed_form() {
    for lam in [
        [0.0, 0.0],
        [0.3, 0.1],
        [-0.5, 0.4],
        [0.1, -0.85],
        [0.95, 0.0],
        [-0.7, -0.6],
    ] {
        // c from λ: the fixed point is λ/2, so c = λ/2 − λ²/4.
        let l2 = mul(lam, lam);
        let c = [lam[0] / 2.0 - l2[0] / 4.0, lam[1] / 2.0 - l2[1] / 4.0];
        let mod2 = lam[0] * lam[0] + lam[1] * lam[1];
        let want = (1.0 - mod2) * abs([1.0 - lam[0], -lam[1]]) / 2.0;
        let got = inside_distance(c, 2).unwrap();
        assert!(
            (got - want).abs() <= 1e-9 * want.max(1e-12),
            "λ {lam:?}: {got} vs {want}"
        );
    }
}

/// In the period-2 bulb, whose edge is the circle |c + 1| = 1/4, the estimate is within a factor of 2
/// of the true distance, and goes to 0 at the edge as the distance does.
#[test]
fn the_period_2_bulb_s_distance_is_within_a_factor_of_2_and_vanishes_at_its_edge() {
    let mut last = f64::INFINITY;
    for r in [0.0, 0.05, 0.1, 0.15, 0.2, 0.24, 0.249] {
        for t in [0.0, 1.0, 2.5, 4.0] {
            let c = [-1.0 + r * f64::cos(t), r * f64::sin(t)];
            let truth = 0.25 - r;
            let got = inside_distance(c, 2).unwrap();
            assert!(
                got >= 0.5 * truth && got <= 2.0 * truth,
                "r {r}, t {t}: {got} against {truth}"
            );
            if t == 0.0 {
                assert!(got < last, "r {r}: {got} not below {last}");
                last = got;
            }
        }
    }
}

/// Degrees 3 to 5: an estimate that shrinks toward the edge of the main component along the real axis,
/// and none where the denominator vanishes (c = 0: f'' is 0 on the cycle too) or outside the set.
#[test]
fn other_degrees_shrink_toward_the_edge_and_refuse_what_they_cannot_say() {
    for d in [3, 4, 5] {
        assert_eq!(inside_distance([0.0, 0.0], d), None, "degree {d} at 0");
        let ds: Vec<f64> = [0.05, 0.1, 0.2, 0.3]
            .iter()
            .map(|x| inside_distance([*x, 0.0], d).unwrap())
            .collect();
        assert!(ds.windows(2).all(|w| w[0] > w[1]), "degree {d}: {ds:?}");
        assert_eq!(inside_distance([2.0, 0.0], d), None, "degree {d} outside");
    }
}
