use super::*;

const P_HP: usize = 512;

/// A small fixed random stream (xorshift), so every run tests the same hops.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
}

fn el(shape: Shape) -> Element {
    Element {
        shape,
        strength: 1.0,
    }
}

fn line() -> Shape {
    Shape::Line {
        ax: -1.05,
        ay: 0.55,
        bx: -0.15,
        by: 0.95,
    }
}
fn lens() -> Shape {
    Shape::Lens {
        ax: -0.7,
        ay: -0.6,
        bx: -0.7,
        by: 0.6,
        focal: 0.5,
    }
}
/// Radius 0.9 round 0, from 180° to 60°, its middle at 120° (the prototype's arc).
fn arc() -> Shape {
    Shape::Arc {
        ax: -0.9,
        ay: 0.0,
        bx: 0.45,
        by: 0.9 * 0.866_025_403_784_438_6,
        bulge: 0.577_350_269_189_625_8,
    }
}
/// Radius 0.9 round −0.4, from 220° to 140° (an 80° bowl opening right).
fn bowl() -> Shape {
    let (c, s) = (0.766_044_443_118_978, 0.642_787_609_686_539_3);
    Shape::Arc {
        ax: -0.4 - 0.9 * c,
        ay: -0.9 * s,
        bx: -0.4 - 0.9 * c,
        by: 0.9 * s,
        bulge: 0.363_970_234_266_202_4,
    }
}
fn parabola() -> Shape {
    Shape::Parabola {
        vx: -1.45,
        vy: 0.0,
        fx: -0.95,
        fy: 0.0,
        half: 0.9,
    }
}

fn optics(shapes: &[Shape], soft: f64) -> Optics {
    Optics::new(shapes.iter().map(|s| el(*s)), soft)
}

fn hp(v: f64) -> BigFloat {
    BigFloat::from_f64(v, P_HP)
}

/// The hop at `P_HP` bits, from f64 places plus small offsets added in that precision.
fn hop_at(
    o: &Optics,
    z: (f64, f64),
    dz: (f64, f64),
    w: (f64, f64),
    dw: (f64, f64),
) -> ((BigFloat, BigFloat), Vec<Stage>) {
    hop_hp_at(o, z, dz, &(hp(w.0), hp(w.1)), dw)
}

/// [`hop_at`] with the hop's end given at `P_HP` bits.
fn hop_hp_at(
    o: &Optics,
    z: (f64, f64),
    dz: (f64, f64),
    w: &(BigFloat, BigFloat),
    dw: (f64, f64),
) -> ((BigFloat, BigFloat), Vec<Stage>) {
    let add = |a: f64, b: f64| hp(a).add(&hp(b), P_HP, RM);
    let addh = |a: &BigFloat, b: f64| a.add(&hp(b), P_HP, RM);
    o.hop_hp(
        &add(z.0, dz.0),
        &add(z.1, dz.1),
        &addh(&w.0, dw.0),
        &addh(&w.1, dw.1),
        P_HP,
    )
}

/// Where an element's two ends are as the arithmetic has them (s = 0 and 1, on the curve), at
/// `P_HP` bits. Not the places it was set with: its unit vectors are `f64`, |u|² = 1 only to about
/// 1e-16, so a curve's ends as [`along`] reads them lie that far from those places, which is no end
/// at all for a 1e-40 difference. With p = α u + β u⊥ from the curve's origin (u⊥ the left turn of
/// u, μ = |u|²): along reads A = αμ (u·p) and B = βμ (cross(u, p)).
fn ends(g: &Geom) -> [(BigFloat, BigFloat); 2] {
    let one = Hp {
        v: hp(1.0),
        p: P_HP,
    };
    let c = |v: (f64, f64)| P {
        x: one.of(v.0),
        y: one.of(v.1),
    };
    let out = |p: P<Hp>| (p.x.v, p.y.v);
    let u = c(g.u);
    let side = P {
        x: one.of(0.0).sub(&u.y),
        y: u.x.clone(),
    };
    let mu = u.abs2();
    let at = |a: &Hp, b: &Hp| {
        out(c(g.a)
            .add(&u.scale(&a.div(&mu)))
            .add(&side.scale(&b.div(&mu))))
    };
    match g.kind {
        Kind::Line | Kind::Lens => [out(c(g.a)), out(c(g.a).add(&u.scale(&one.of(g.len))))],
        Kind::Arc => {
            // On the circle A² + B² = μρ², and at an end B = ±τ (ρ + A), τ = |bulge|:
            // (1 + τ²) A² + 2τ²ρ A + τ²ρ² − μρ² = 0, the root on the arc's side.
            let (tau, rho) = (one.of(g.extra), one.of(g.len));
            let t2 = tau.mul(&tau);
            let qa = one.add(&t2);
            let qb = t2.mul(&rho);
            let qc = t2.mul(&rho).mul(&rho).sub(&mu.mul(&rho).mul(&rho));
            let a = qb.mul(&qb).sub(&qa.mul(&qc)).sqrt().sub(&qb).div(&qa);
            let b = tau.mul(&rho.add(&a));
            [at(&a, &b), at(&a, &one.of(0.0).sub(&b))]
        }
        Kind::Parabola => {
            // B = ±h, and on the curve B² = 4f A.
            let h = one.of(g.extra);
            let a = h.mul(&h).div(&one.of(4.0 * g.len));
            [at(&a, &h), at(&a, &one.of(0.0).sub(&h))]
        }
    }
}

#[test]
fn a_hard_line_mirror_reflects_a_hop_by_hand() {
    let o = optics(
        &[Shape::Line {
            ax: 0.0,
            ay: -1.0,
            bx: 0.0,
            by: 1.0,
        }],
        0.0,
    );
    // Across the middle: it comes back to where it would have gone, mirrored.
    assert_eq!(o.hop((-1.0, 0.0), (1.0, 0.0)), (-1.0, 0.0));
    assert_eq!(o.hop((-1.0, 0.5), (1.0, 0.5)), (-1.0, 0.5));
    // A hop that ends before the mirror, or passes beyond its end, is untouched, bit for bit.
    assert_eq!(o.hop((-1.0, 0.0), (-0.25, 0.1)), (-0.25, 0.1));
    assert_eq!(o.hop((-1.0, 1.5), (1.0, 1.1)), (1.0, 1.1));
    // The same with softness: in the middle of the mirror and of the hop the fade is whole.
    assert_eq!(
        optics(
            &[Shape::Line {
                ax: 0.0,
                ay: -1.0,
                bx: 0.0,
                by: 1.0
            }],
            0.25
        )
        .hop((-1.0, 0.0), (1.0, 0.0)),
        (-1.0, 0.0)
    );
}

#[test]
fn an_element_of_strength_0_or_none_leaves_the_hop_bit_for_bit() {
    let weak = Optics::new(
        [Element {
            shape: line(),
            strength: 0.0,
        }],
        0.25,
    );
    assert!(!weak.active());
    assert_eq!(weak.key(), 0);
    assert!(Optics::default().geoms().is_empty());
    let mut rng = Rng(7);
    for _ in 0..200 {
        let (z, w) = (
            (rng.range(-2.0, 2.0), rng.range(-2.0, 2.0)),
            (rng.range(-2.0, 2.0), rng.range(-2.0, 2.0)),
        );
        let got = weak.hop(z, w);
        assert_eq!(
            (got.0.to_bits(), got.1.to_bits()),
            (w.0.to_bits(), w.1.to_bits())
        );
    }
}

#[test]
fn settings_are_held_to_what_the_arithmetic_takes() {
    let nan = Element {
        shape: Shape::Line {
            ax: f64::NAN,
            ay: 0.0,
            bx: 1.0,
            by: 0.0,
        },
        strength: 1.0,
    };
    assert_eq!(nan.held(), None);
    assert_eq!(
        el(Shape::Line {
            ax: 0.5,
            ay: 0.5,
            bx: 0.5,
            by: 0.5
        })
        .held(),
        None
    );
    let flat = el(Shape::Arc {
        ax: 0.0,
        ay: 0.0,
        bx: 1.0,
        by: 0.0,
        bulge: 0.0,
    })
    .held()
    .unwrap();
    assert!(matches!(flat.shape, Shape::Arc { bulge, .. } if bulge == BULGE_MIN));
    let round = el(Shape::Arc {
        ax: 0.0,
        ay: 0.0,
        bx: 1.0,
        by: 0.0,
        bulge: -1e9,
    })
    .held()
    .unwrap();
    assert!(matches!(round.shape, Shape::Arc { bulge, .. } if bulge == -BULGE_MAX));
    let sharp = el(Shape::Lens {
        ax: 0.0,
        ay: 0.0,
        bx: 1.0,
        by: 0.0,
        focal: -0.0,
    })
    .held()
    .unwrap();
    assert!(matches!(sharp.shape, Shape::Lens { focal, .. } if focal == LENGTH_MIN));
    let weak = Element {
        strength: f64::INFINITY,
        ..el(line())
    }
    .held()
    .unwrap();
    assert_eq!(weak.strength, 0.0);
    assert_eq!(
        Optics::new(vec![el(line()); 6], 0.25).list().len(),
        ELEMENTS_MAX
    );
    assert_eq!(
        Optics::new([el(line())], f64::NAN).softness(),
        SOFTNESS_DEFAULT
    );
    assert_eq!(Optics::new([el(line())], 7.0).softness(), SOFTNESS_MAX);
}

#[test]
fn the_key_changes_with_every_setting() {
    let base = optics(&[line(), parabola()], 0.25);
    let k = base.key();
    assert_ne!(k, 0);
    let nudge = |v: f64| f64::from_bits(v.to_bits() + 1);
    let mut others = vec![
        optics(&[line(), parabola()], nudge(0.25)),
        optics(&[parabola(), line()], 0.25),
    ];
    if let Shape::Parabola {
        vx,
        vy,
        fx,
        fy,
        half,
    } = parabola()
    {
        others.push(optics(
            &[
                line(),
                Shape::Parabola {
                    vx,
                    vy,
                    fx,
                    fy,
                    half: nudge(half),
                },
            ],
            0.25,
        ));
    }
    others.push(Optics::new(
        [
            el(line()),
            Element {
                strength: 0.5,
                ..el(parabola())
            },
        ],
        0.25,
    ));
    for o in others {
        assert_ne!(o.key(), k);
    }
}

#[test]
fn an_arc_from_its_ends_and_bulge() {
    let g = el(Shape::Arc {
        ax: -1.0,
        ay: 0.0,
        bx: 1.0,
        by: 0.0,
        bulge: 1.0,
    })
    .geom();
    // A half circle round the chord's middle, bulging left of the way from a to b (up).
    assert_eq!((g.a, g.len, g.u), ((0.0, 0.0), 1.0, (0.0, 1.0)));
    let at = |x: f64, y: f64| along(&g, &P::new(x, y));
    assert_eq!(at(0.0, 1.0), 0.5);
    let (sa, sb) = (at(-1.0, 0.0), at(1.0, 0.0));
    assert!((sa.min(sb), sa.max(sb)) == (0.0, 1.0), "{sa} {sb}");
    // The prototype's arc: radius 0.9 round 0, its middle at 120°.
    let g = el(arc()).geom();
    assert!(
        g.a.0.abs() < 1e-15 && g.a.1.abs() < 1e-15 && (g.len - 0.9).abs() < 1e-15,
        "{g:?}"
    );
    assert!(
        (g.u.0 + 0.5).abs() < 1e-15 && (g.u.1 - 0.866_025_403_784_438_6).abs() < 1e-15,
        "{g:?}"
    );
}

#[test]
fn a_mirror_turned_twice_gives_the_hop_back() {
    let mut rng = Rng(11);
    for shape in [line(), arc(), parabola()] {
        let g = el(shape).geom();
        for _ in 0..100 {
            // A point ON the element, where a meeting is (off a curve its tangent is no unit).
            let k = rng.range(-1.0, 1.0);
            let q = match g.kind {
                Kind::Arc => P::new(
                    g.a.0 + g.len * (3.0 * k).cos(),
                    g.a.1 + g.len * (3.0 * k).sin(),
                ),
                Kind::Parabola => {
                    let (y, x) = (k * g.extra, k * k * g.extra * g.extra / (4.0 * g.len));
                    P::new(g.a.0 + g.u.0 * x - g.u.1 * y, g.a.1 + g.u.1 * x + g.u.0 * y)
                }
                _ => P::new(g.a.0 + g.u.0 * k, g.a.1 + g.u.1 * k),
            };
            let r = P::new(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0));
            let back = turn(&g, &q, &turn(&g, &q, &r));
            assert!(
                (back.x - r.x).abs() < 1e-12 && (back.y - r.y).abs() < 1e-12,
                "{shape:?}"
            );
        }
    }
}

#[test]
fn a_parabola_sends_rays_along_its_axis_through_its_focus() {
    let o = optics(
        &[Shape::Parabola {
            vx: 0.0,
            vy: 0.0,
            fx: 0.5,
            fy: 0.0,
            half: 2.0,
        }],
        0.0,
    );
    let g = &o.geoms()[0];
    for k in -10..=10 {
        let y = 0.15 * f64::from(k);
        if y == 0.0 {
            continue;
        }
        let q = P::new(y * y / 2.0, y);
        let r = turn(g, &q, &P::new(-1.0, 0.0));
        let to_focus = P::new(0.5 - q.x, -q.y);
        assert!(
            r.cross(&to_focus).abs() < 1e-12 && r.dot(&to_focus) > 0.0,
            "y {y}: {r:?}"
        );
        // Through the whole hop: a short one ends on the way to the focus.
        let mut rec = Vec::new();
        hop(
            &o.geoms(),
            0.0,
            &P::new(q.x + 0.5, y),
            &P::new(q.x - 0.1, y),
            Some(&mut rec),
        );
        assert_eq!(rec[0].hit.map(|h| h.2), Some(0));
    }
}

#[test]
fn an_arc_sends_a_ray_along_its_axis_straight_back() {
    // The arc's middle faces its center: a ray heading into it there comes back the way it came,
    // and one off the middle turns toward the axis (a concave mirror), from either side.
    for shape in [
        arc(),
        bowl(),
        Shape::Arc {
            ax: 1.0,
            ay: 0.0,
            bx: -1.0,
            by: 0.0,
            bulge: -0.3,
        },
    ] {
        let g = el(shape).geom();
        let mid = P::new(g.a.0 + g.u.0 * g.len, g.a.1 + g.u.1 * g.len);
        let back = turn(&g, &mid, &P::new(g.u.0, g.u.1));
        assert!(
            (back.x + g.u.0).abs() < 1e-12 && (back.y + g.u.1).abs() < 1e-12,
            "{shape:?}: {back:?}"
        );
        let side = P::new(-g.u.1, g.u.0);
        for k in [-0.2, 0.2] {
            let (c, s) = ((1.0 - k * k).sqrt(), k);
            let q = P::new(
                g.a.0 + g.len * (g.u.0 * c + side.x * s),
                g.a.1 + g.len * (g.u.1 * c + side.y * s),
            );
            let out = turn(&g, &q, &P::new(g.u.0, g.u.1));
            // Back toward the center's side of the axis: the turned ray's across-axis part has the
            // other sign from where it hit.
            assert!(
                out.dot(&side) * k < 0.0 && out.dot(&P::new(g.u.0, g.u.1)) < 0.0,
                "{shape:?} at {k}: {out:?}"
            );
        }
    }
}

#[test]
fn a_thin_lens_sends_rays_along_its_axis_through_its_focal_point() {
    let g = el(Shape::Lens {
        ax: 0.0,
        ay: -1.0,
        bx: 0.0,
        by: 1.0,
        focal: 0.5,
    })
    .geom();
    for k in -9..=9 {
        let h = 0.1 * f64::from(k);
        let r = turn(&g, &P::new(0.0, h), &P::new(1.0, 0.0));
        // The turned ray crosses the axis (y = 0) a focal length behind the lens, and is as long.
        let x = if h == 0.0 { 0.5 } else { -h / r.y * r.x };
        assert!(
            (x - 0.5).abs() < 1e-12 && (r.abs2() - 1.0).abs() < 1e-12,
            "h {h}: {r:?}"
        );
    }
}

#[test]
fn the_hop_at_high_precision_is_the_f64_one() {
    let mut rng = Rng(19);
    let o = optics(&[line(), lens(), bowl(), parabola()], SOFTNESS_DEFAULT);
    for _ in 0..300 {
        let (z, w) = (
            (rng.range(-1.6, 1.6), rng.range(-1.6, 1.6)),
            (rng.range(-1.6, 1.6), rng.range(-1.6, 1.6)),
        );
        let (end, _) = hop_at(&o, z, (0.0, 0.0), w, (0.0, 0.0));
        let f = o.hop(z, w);
        let (ex, ey) = (crate::to_f64(&end.0), crate::to_f64(&end.1));
        assert!(
            (ex - f.0).abs() < 1e-11 && (ey - f.1).abs() < 1e-11,
            "{z:?} {w:?}: {ex} {ey} against {f:?}"
        );
    }
}

/// The difference step against the hop at high precision: random hops and hops aimed at an
/// element's end (so pixel and reference meet different elements), differences from 2 to 1e-40.
#[test]
fn the_difference_step_matches_the_high_precision_hop() {
    let cases: [(&str, Vec<Shape>); 6] = [
        ("line", vec![line()]),
        ("lens", vec![lens()]),
        ("arc", vec![arc()]),
        ("bowl", vec![bowl()]),
        ("parabola", vec![parabola()]),
        (
            "lens and parabola",
            vec![
                Shape::Lens {
                    ax: -0.7,
                    ay: -0.6,
                    bx: -0.7,
                    by: 0.6,
                    focal: 0.6,
                },
                parabola(),
            ],
        ),
    ];
    for (name, shapes) in cases {
        let o = optics(&shapes, SOFTNESS_DEFAULT);
        let gs = o.geoms();
        for size in [2.0, 0.1, 1e-3, 1e-12, 1e-40] {
            let mut rng = Rng(23);
            let (mut n, mut other, mut worst) = (0, 0, 0.0f64);
            for trial in 0..240 {
                let z = (rng.range(-1.6, 1.6), rng.range(-1.6, 1.6));
                let w0 = (rng.range(-1.6, 1.6), rng.range(-1.6, 1.6));
                let mut w = (hp(w0.0), hp(w0.1));
                if trial >= 120 {
                    // Aimed at an end at P_HP bits: in f64 the ray would miss it by 1e-16 and pixel
                    // and reference would never disagree at the small sizes.
                    let i = trial % shapes.len();
                    let [e0, e1] = ends(&gs[i]);
                    let end = if trial / 2 % 2 == 0 { e0 } else { e1 };
                    let k = hp(rng.range(1.05, 3.0));
                    let aim = |z: f64, e: &BigFloat| {
                        hp(z).add(&e.sub(&hp(z), P_HP, RM).mul(&k, P_HP, RM), P_HP, RM)
                    };
                    w = (aim(z.0, &end.0), aim(z.1, &end.1));
                }
                let dz = (rng.range(-1.0, 1.0) * size, rng.range(-1.0, 1.0) * size);
                let dw = (rng.range(-1.0, 1.0) * size, rng.range(-1.0, 1.0) * size);
                let (a, ra) = hop_hp_at(&o, z, (0.0, 0.0), &w, (0.0, 0.0));
                let (b, rb) = hop_hp_at(&o, z, dz, &w, dw);
                if ra[0].hit.is_none() && rb[0].hit.is_none() {
                    continue;
                }
                n += 1;
                let met = |r: &[Stage]| {
                    r.iter()
                        .filter_map(|s| s.hit.map(|h| (h.2, h.3)))
                        .collect::<Vec<_>>()
                };
                other += usize::from(met(&ra) != met(&rb));
                let truth = (
                    crate::to_f64(&b.0.sub(&a.0, P_HP, RM)),
                    crate::to_f64(&b.1.sub(&a.1, P_HP, RM)),
                );
                let got = o.delta_hop(&ra, dz, dw);
                let err =
                    (got.0 - truth.0).hypot(got.1 - truth.1) / truth.0.hypot(truth.1).max(size);
                worst = worst.max(err);
                assert!(
                    err < 1e-8,
                    "{name}, size {size}, trial {trial}: {got:?} against {truth:?} ({err:e})"
                );
            }
            assert!(n > 60, "{name}, size {size}: only {n} hops met an element");
            if size <= 1e-3 {
                // The hops aimed at an end must really disagree, or the hard half of the test is idle.
                assert!(
                    other > 20,
                    "{name}, size {size}: only {other} hops met other elements than the reference"
                );
            }
        }
    }
}

/// Softness closes the seams (design §2): along random short paths of hops the end never jumps.
/// A hard element does jump, which keeps the test honest.
#[test]
fn softness_closes_every_seam() {
    let seams = |o: &Optics, rng: &mut Rng| {
        let mut n = 0;
        for _ in 0..40 {
            let (z0, w0) = (
                (rng.range(-1.6, 1.6), rng.range(-1.6, 1.6)),
                (rng.range(-1.6, 1.6), rng.range(-1.6, 1.6)),
            );
            let (z1, w1) = (
                (z0.0 + rng.range(-0.4, 0.4), z0.1 + rng.range(-0.4, 0.4)),
                (w0.0 + rng.range(-0.4, 0.4), w0.1 + rng.range(-0.4, 0.4)),
            );
            let at = |s: f64| {
                o.hop(
                    (z0.0 + s * (z1.0 - z0.0), z0.1 + s * (z1.1 - z0.1)),
                    (w0.0 + s * (w1.0 - w0.0), w0.1 + s * (w1.1 - w0.1)),
                )
            };
            let steps = 400;
            let mut prev = at(0.0);
            for k in 1..=steps {
                let s1 = f64::from(k) / f64::from(steps);
                let cur = at(s1);
                if (cur.0 - prev.0).hypot(cur.1 - prev.1) > 5e-2 {
                    // Halve the step 40 times: a seam keeps its size, a steep place does not.
                    let (mut lo, mut hi, mut flo, mut fhi) =
                        (s1 - 1.0 / f64::from(steps), s1, prev, cur);
                    for _ in 0..40 {
                        let mid = 0.5 * (lo + hi);
                        let fm = at(mid);
                        if (fm.0 - flo.0).hypot(fm.1 - flo.1) > (fhi.0 - fm.0).hypot(fhi.1 - fm.1) {
                            (hi, fhi) = (mid, fm);
                        } else {
                            (lo, flo) = (mid, fm);
                        }
                    }
                    n += usize::from((fhi.0 - flo.0).hypot(fhi.1 - flo.1) > 1e-3);
                }
                prev = cur;
            }
        }
        n
    };
    for shapes in [
        vec![line()],
        vec![arc()],
        vec![parabola()],
        vec![lens()],
        vec![line(), lens()],
    ] {
        for soft in [0.1, 0.25, 0.5] {
            assert_eq!(
                seams(&optics(&shapes, soft), &mut Rng(31)),
                0,
                "{shapes:?} at softness {soft}"
            );
        }
        assert!(
            seams(&optics(&shapes, 0.0), &mut Rng(31)) > 0,
            "{shapes:?} hard: no seam found, the test is idle"
        );
    }
}
