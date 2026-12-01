use super::*;
use crate::ir::parse::parse;
use crate::ir::{orbit_points, perturb::perturbed_formula, reference_orbit_at, reference_orbit_in, step_f64, step_perturbed_f64, Builder};
use crate::{bf_add, bf_sub, BackendChoice};
use astro_float::BigFloat;

const P: usize = 256;

fn bf(v: f64) -> BigFloat {
    BigFloat::from_f64(v, P)
}

fn lcg(state: &mut u64) -> f64 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*state >> 11) as f64) / ((1u64 << 53) as f64)
}

/// A point of the square from -1.5 to 1.5.
fn point(state: &mut u64) -> (f64, f64) {
    (3.0 * lcg(state) - 1.5, 3.0 * lcg(state) - 1.5)
}

fn mul(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

fn add(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 + b.0, a.1 + b.1)
}

/// The formula's own parameters, then a slice's slope and offset.
fn rows(own: &[(f64, f64)], slope: (f64, f64), offset: (f64, f64)) -> Vec<(f64, f64)> {
    let mut v = own.to_vec();
    v.resize(MAX_PARAMS, (0.0, 0.0));
    v.extend([slope, offset]);
    v
}

const SLOPE_AT: (f64, f64) = (0.125, 0.25);
const OFFSET_AT: (f64, f64) = (0.4, -0.1);

#[test]
fn the_slice_rows_follow_the_parameters_a_text_can_name() {
    assert_eq!((SLOPE, OFFSET, ROWS), (5, 6, 7));
    assert!(parse("z^2 + c + p6").is_err(), "a text cannot name the slope");
}

/// A tilted parameter is the formula with that parameter written as an affine function of c,
/// bit for bit: the collection's "Cubic family, tilted plane" (p1 + p2*c).
#[test]
fn a_tilted_parameter_is_the_text_that_writes_it_out() {
    let sliced = slice(&parse("z^3 + 3*p1*z^2 + c").unwrap(), Axis::Param(0)).unwrap();
    let written = parse("z^3 + 3*(p1 + p2*c)*z^2 + c").unwrap();
    let values = rows(&[], SLOPE_AT, OFFSET_AT);
    let mut s = 1;
    let mut compared = 0;
    for _ in 0..200 {
        let c = point(&mut s);
        let a = orbit_points(&sliced, (0.0, 0.0), c, &values, 60, 1e4).unwrap();
        let b = orbit_points(&written, (0.0, 0.0), c, &[OFFSET_AT, SLOPE_AT], 60, 1e4).unwrap();
        assert_eq!(a, b, "at {c:?}");
        compared += a.len();
    }
    assert!(compared > 1000, "the orbits were long enough to tell: {compared}");
}

/// The value in the formula's own parameter is not read: the offset holds it.
#[test]
fn a_tilted_parameters_own_value_is_not_read() {
    let sliced = slice(&parse("z^2 + p1*z + c + p2").unwrap(), Axis::Param(0)).unwrap();
    let reads: Vec<u16> = sliced.phases()[0].insts().iter().filter_map(|op| if let Op::Param(k) = op { Some(*k) } else { None }).collect();
    assert!(!reads.contains(&0) && reads.contains(&1) && reads.contains(&SLOPE) && reads.contains(&OFFSET), "{reads:?}");
}

/// With slope 0 a slice is the formula itself, bit for bit, in both kinds.
#[test]
fn slope_0_is_the_formula_itself() {
    let f = parse("z = z^2 + p1*conj(z) + c").unwrap();
    let tilted = slice(&f, Axis::Param(0)).unwrap();
    let start = slice(&f, Axis::Start).unwrap();
    let own = (0.3, -0.2);
    let mut s = 2;
    for _ in 0..100 {
        let c = point(&mut s);
        let plain = orbit_points(&f, (0.0, 0.0), c, &[own], 40, 1e4).unwrap();
        assert_eq!(orbit_points(&tilted, (0.0, 0.0), c, &rows(&[], (0.0, 0.0), own), 40, 1e4).unwrap(), plain);
        assert_eq!(orbit_points(&start, (0.0, 0.0), c, &rows(&[own], (0.0, 0.0), (0.0, 0.0)), 40, 1e4).unwrap(), plain);
    }
}

/// A tilted start's orbit is the formula's from z0 = s, moved by -s: until either escapes, over
/// formulas that fold, conjugate and read a parameter.
#[test]
fn a_tilted_start_is_the_orbit_from_there_moved_by_it() {
    for text in ["z^2 + c", "abs(z)^2 + c", "z = z^3 + p1*conj(z) + c", "z = sin(z)*p1 + c"] {
        let f = parse(text).unwrap();
        let sliced = slice(&f, Axis::Start).unwrap();
        let own = (0.3, -0.2);
        let (mut state, mut compared) = (3, 0);
        for _ in 0..100 {
            let c = point(&mut state);
            let s = add(OFFSET_AT, mul(SLOPE_AT, c));
            let z = orbit_points(&f, s, c, &[own], 12, 100.0).unwrap();
            let w = orbit_points(&sliced, (0.0, 0.0), c, &rows(&[own], SLOPE_AT, OFFSET_AT), 12, 100.0).unwrap();
            for (n, (z, w)) in z.iter().zip(&w).enumerate().take_while(|(_, (z, _))| z.0.hypot(z.1) < 5.0) {
                let at = add(*w, s);
                let off = (at.0 - z.0).hypot(at.1 - z.1);
                assert!(off < 1e-6, "{text} at {c:?}, step {n}: {at:?} against {z:?}");
                compared += 1;
            }
        }
        assert!(compared > 200, "{text}: {compared} compared");
    }
}

/// The iterate before the first step is where the orbit starts, as z is.
#[test]
fn a_tilted_starts_previous_iterate_is_its_start() {
    // z' = z^2 + c + 0.5*(the iterate before).
    let mut b = Builder::new();
    let z = b.push(Op::Z);
    let sq = b.push(Op::Sqr(z));
    let c = b.push(Op::C);
    let zp = b.push(Op::ZPrev);
    let half = b.push(Op::Scale(zp, 0.5));
    let sum = b.push(Op::Add(sq, c));
    let out = b.push(Op::Add(sum, half));
    let f = Formula::single(b.finish(out).unwrap());
    let sliced = slice(&f, Axis::Start).unwrap();
    let c = (-0.3, 0.2);
    let s = add(OFFSET_AT, mul(SLOPE_AT, c));
    let w = orbit_points(&sliced, (0.0, 0.0), c, &rows(&[], SLOPE_AT, OFFSET_AT), 10, 1e4).unwrap();
    let (mut z, mut before) = (s, s);
    for (n, w) in w.iter().enumerate() {
        let at = add(*w, s);
        assert!((at.0 - z.0).hypot(at.1 - z.1) < 1e-9, "step {n}: {at:?} against {z:?}");
        let next = add(add(mul(z, z), c), (0.5 * before.0, 0.5 * before.1));
        (before, z) = (z, next);
    }
    assert_eq!(w.len(), 11);
}

/// Perturbation, the deep path, against the exact difference in bignum: for both kinds of slice and
/// offsets from 1e-3 to 1e-30, relative to the change itself.
#[test]
fn the_perturbed_step_of_a_slice_is_the_difference() {
    let cases = [
        ("z^3 + 3*p1*z^2 + c", Axis::Param(0)),
        ("z = z^2 + p1*conj(z) + p2*c", Axis::Param(1)),
        ("z^2 + c", Axis::Start),
        ("z = z^3 + p1*z^2 + c", Axis::Start),
    ];
    for (text, axis) in cases {
        let sliced = slice(&parse(text).unwrap(), axis).unwrap();
        let step = perturbed_formula(&sliced).unwrap_or_else(|e| panic!("{text} {axis:?}: {e:?}"));
        let values = rows(&[(0.3, -0.2), (0.8, 0.1)], SLOPE_AT, OFFSET_AT);
        let exact = |z: (&BigFloat, &BigFloat), c: (&BigFloat, &BigFloat)| {
            let (_, _, tail) = reference_orbit_in(BackendChoice::Astro, &sliced, z.0, z.1, c.0, c.1, &values, 1, P).unwrap();
            (tail.zx, tail.zy)
        };
        let mut s = 4;
        for exponent in [3, 8, 15, 30] {
            for _ in 0..20 {
                let (z, c) = (point(&mut s), point(&mut s));
                let k = 10f64.powi(-exponent);
                let small = |p: (f64, f64)| (p.0 * k, p.1 * k);
                let (dz, dc) = (small(point(&mut s)), small(point(&mut s)));
                let base = exact((&bf(z.0), &bf(z.1)), (&bf(c.0), &bf(c.1)));
                let moved = exact(
                    (&bf_add(&bf(z.0), &bf(dz.0), P), &bf_add(&bf(z.1), &bf(dz.1), P)),
                    (&bf_add(&bf(c.0), &bf(dc.0), P), &bf_add(&bf(c.1), &bf(dc.1), P)),
                );
                let want = (crate::to_f64(&bf_sub(&moved.0, &base.0, P)), crate::to_f64(&bf_sub(&moved.1, &base.1, P)));
                let got = step_perturbed_f64(&step.phases()[0], z, c, dz, dc, &values).unwrap();
                let off = (got.0 - want.0).hypot(got.1 - want.1);
                // The scale of the terms: a difference of two near-equal ones is no test of either.
                assert!(off <= 1e-13 * 100.0 * k, "{text} {axis:?}, 1e-{exponent}: {got:?} against {want:?}");
            }
        }
    }
}

/// Every phase of a hybrid is tilted; one that does not read the parameter is left as it was.
#[test]
fn a_phase_without_the_parameter_is_unchanged() {
    let one = parse("z^2 + p1*z + c").unwrap().phases()[0].clone();
    let other = parse("z^2 + c").unwrap().phases()[0].clone();
    let f = Formula::new(vec![one.clone(), other.clone()]).unwrap();
    let sliced = slice(&f, Axis::Param(0)).unwrap();
    assert_eq!(sliced.phases().len(), 2);
    assert_ne!(sliced.phases()[0], one);
    assert_eq!(sliced.phases()[1], other.without_dead_code());
}

/// An init section's parameter is tilted too, its start stays its own, and so does a bailout.
#[test]
fn sections_are_tilted_and_their_start_refused() {
    let f = parse("z = p1:\nz = z^2 + c\n|z| <= 4").unwrap();
    assert!(f.init().is_some() && f.has_bailout());
    assert_eq!(can_slice(&f, Axis::Start), Err(NotSliceable::OwnStart));
    assert_eq!(slice(&f, Axis::Start), Err(NotSliceable::OwnStart));
    let sliced = slice(&f, Axis::Param(0)).unwrap();
    let mut s = 5;
    for _ in 0..50 {
        let c = point(&mut s);
        let start = add(OFFSET_AT, mul(SLOPE_AT, c));
        let a = orbit_points(&sliced, (0.0, 0.0), c, &rows(&[], SLOPE_AT, OFFSET_AT), 30, 1e4).unwrap();
        let b = orbit_points(&f, (0.0, 0.0), c, &[start], 30, 1e4).unwrap();
        assert_eq!(a[0], start);
        assert_eq!(a, b);
    }
}

/// A bailout of the formula's own is asked of z, not of the shifted iterate.
#[test]
fn a_tilted_starts_bailout_is_asked_of_z() {
    let f = parse("z = z^2 + c\n|z| <= 4").unwrap();
    assert!(f.init().is_none() && f.has_bailout());
    let sliced = slice(&f, Axis::Start).unwrap();
    let mut s = 6;
    let mut escaped = 0;
    for _ in 0..200 {
        let c = point(&mut s);
        let start = add((2.5, 0.0), mul(SLOPE_AT, c));
        let a = orbit_points(&sliced, (0.0, 0.0), c, &rows(&[], SLOPE_AT, (2.5, 0.0)), 6, 1e4).unwrap();
        let b = orbit_points(&f, start, c, &[], 6, 1e4).unwrap();
        assert_eq!(a.len(), b.len(), "at {c:?}");
        escaped += usize::from(a.len() < 7);
    }
    assert!(escaped > 100, "{escaped} of 200 stopped early");
}

#[test]
fn a_parameter_the_formula_does_not_read_cannot_be_tilted() {
    let f = parse("z^2 + p2*c").unwrap();
    assert_eq!(can_slice(&f, Axis::Param(1)), Ok(()));
    for k in [0, 2, 4, SLOPE, OFFSET, 40] {
        assert_eq!(slice(&f, Axis::Param(k)), Err(NotSliceable::Unused), "p{}", k + 1);
    }
    // Nor can a slice be sliced again along its own rows.
    let once = slice(&f, Axis::Param(1)).unwrap();
    assert_eq!(slice(&once, Axis::Param(SLOPE)), Err(NotSliceable::Unused));
}

/// The offset in bignum: at the anchor itself the tilted parameter has its own value exactly, so the
/// orbit is the plain formula's, sample for sample. With the f64 offset (the control) it is 2^-71
/// away, and this chaotic real orbit shows it.
#[test]
fn the_bignum_offset_puts_the_plane_through_the_anchor() {
    let plain = parse("z^2 + c + p1").unwrap();
    let sliced = slice(&plain, Axis::Param(0)).unwrap();
    // -1.9 + 2^-70: no f64 holds it.
    let anchor = bf_add(&bf(-1.9), &bf((-70f64).exp2()), P);
    assert_ne!(anchor, bf(crate::to_f64(&anchor)));
    let zero = bf(0.0);
    // value - slope*anchor, with the value 0 and the slope 1/2 (both products exact).
    let offset = anchor.mul(&bf(-0.5), P, crate::RM);
    let values = rows(&[], (0.5, 0.0), (crate::to_f64(&offset), 0.0));
    let orbit = |f: &Formula, values: &[(f64, f64)], offset: Option<[&BigFloat; 2]>| {
        reference_orbit_at(BackendChoice::Astro, f, &zero, &zero, &anchor, &zero, values, offset, 400, P).unwrap().0
    };
    let want = orbit(&plain, &[(0.0, 0.0)], None);
    assert_eq!(want.len(), 401, "this orbit does not escape");
    assert_eq!(orbit(&sliced, &values, Some([&offset, &zero])), want);
    let rounded = orbit(&sliced, &values, None);
    let apart = want.iter().zip(&rounded).position(|(a, b)| (a[0] - b[0]).abs() > 1e-3);
    assert!(apart.is_some_and(|n| n > 50), "the control: apart from step {apart:?}");
}

/// The same step in f64: nothing in the rewrite depends on the interpreter.
#[test]
fn one_step_of_a_slice() {
    let sliced = slice(&parse("z^2 + p1").unwrap(), Axis::Param(0)).unwrap();
    let (z, c) = ((0.5, -0.25), (0.1, 0.2));
    let got = step_f64(&sliced.phases()[0], z, c, (0.0, 0.0), &rows(&[], SLOPE_AT, OFFSET_AT)).unwrap();
    let want = add(mul(z, z), add(OFFSET_AT, mul(SLOPE_AT, c)));
    assert!((got.0 - want.0).hypot(got.1 - want.1) < 1e-15, "{got:?} against {want:?}");
}
