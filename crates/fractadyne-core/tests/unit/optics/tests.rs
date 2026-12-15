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
        side: Side::Both,
        bounce: 0.0,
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
            side: Side::Both,
            bounce: 0.0,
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
        side: Side::Both,
        bounce: 0.0,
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
            None,
        );
        assert_eq!(rec[0].hit.map(|h| h.elem), Some(0));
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
                        .filter_map(|s| s.hit.map(|h| (h.elem, h.root)))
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
/// How many places along a path of hops (`at(s)`, s from 0 to 1, in `steps` steps) its end jumps:
/// each step that moves it by more than 0.05 is halved 40 times, and a seam keeps its size (more than
/// 1e-3) where a steep place does not.
fn seam_count(at: impl Fn(f64) -> (f64, f64), steps: u32) -> usize {
    let mut n = 0;
    let mut prev = at(0.0);
    for k in 1..=steps {
        let s1 = f64::from(k) / f64::from(steps);
        let cur = at(s1);
        if (cur.0 - prev.0).hypot(cur.1 - prev.1) > 5e-2 {
            let (mut lo, mut hi, mut flo, mut fhi) = (s1 - 1.0 / f64::from(steps), s1, prev, cur);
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
    n
}

/// The seams along 40 random short paths of hops (design §2).
fn seams(o: &Optics, rng: &mut Rng) -> usize {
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
        n += seam_count(
            |s| {
                o.hop(
                    (z0.0 + s * (z1.0 - z0.0), z0.1 + s * (z1.1 - z0.1)),
                    (w0.0 + s * (w1.0 - w0.0), w0.1 + s * (w1.1 - w0.1)),
                )
            },
            400,
        );
    }
    n
}

#[test]
fn softness_closes_every_seam() {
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

// ---- step 4: the deep reference and the difference step from its record (design §13) ----

use crate::masses::Masses;

/// The orbit with the elements, sample n as f64 (the samples are df32: hi then lo).
fn sample(orbit: &[[f32; 4]], n: usize) -> (f64, f64) {
    let s = orbit[n];
    (
        f64::from(s[0]) + f64::from(s[2]),
        f64::from(s[1]) + f64::from(s[3]),
    )
}

/// The reference with mirrors and lenses follows the orbit iterated by hand, z ← hop(z, z² + c) at the
/// build's bits, and its record holds each step's meetings as the hop met them; elements of strength
/// 0 build the plain orbit bit for bit.
#[test]
fn the_reference_takes_the_hop_and_records_its_meetings() {
    let p = 256;
    let o = optics(&[parabola(), lens()], SOFTNESS_DEFAULT);
    let m = Masses::default().with_optics(o.clone());
    let (cx, cy) = (hp(-1.15), hp(0.45));
    let zero = hp(0.0);
    let (orbit, len, _, _, trace) = crate::reference_orbit_masses_ovt(
        &zero,
        &zero,
        &cx,
        &cy,
        crate::formula::MANDELBROT,
        &m,
        200,
        p,
        false,
    );
    assert!(len > 10, "the orbit escaped at once: {len}");
    let (mut zx, mut zy) = (zero.clone(), zero.clone());
    let (mut met, mut fixed) = (0, 0);
    for n in 0..(len as usize - 1) {
        let wx = zx
            .mul(&zx, p, RM)
            .sub(&zy.mul(&zy, p, RM), p, RM)
            .add(&cx, p, RM);
        let wy = zx.mul(&zy, p, RM).mul(&hp(2.0), p, RM).add(&cy, p, RM);
        let ((nx, ny), stages) = o.hop_hp(&zx, &zy, &wx, &wy, p);
        let want: Vec<Meeting> = stages
            .iter()
            .filter_map(|s| s.hit)
            .map(|h| Meeting::of(&h))
            .collect();
        assert_eq!(trace.step(n).0, &want[..], "step {n}");
        met += want.len();
        // Its fixes too, in the step whose stages they come from (a stage past the first only in a
        // step that met something).
        let mut one = OpticsTrace::default();
        one.push_step(&stages);
        let (got, want_f) = (trace.step(n).1, one.step(0).1);
        assert_eq!(got.len(), want_f.len(), "step {n}: its fixes");
        for (a, b) in got.iter().zip(want_f) {
            assert!(
                (a.stage, a.elem, a.root, a.r) == (b.stage, b.elem, b.root, b.r)
                    && a.disc.to_bits() == b.disc.to_bits(),
                "step {n}: {a:?} against {b:?}"
            );
            assert!(
                usize::from(a.stage) <= want.len(),
                "step {n}: a fix at stage {} of {} meetings",
                a.stage,
                want.len()
            );
        }
        fixed += got.len();
        let (sx, sy) = sample(&orbit, n + 1);
        let (ex, ey) = (crate::to_f64(&nx), crate::to_f64(&ny));
        assert!(
            (sx - ex).abs() <= 1e-13 * ex.abs().max(1.0)
                && (sy - ey).abs() <= 1e-13 * ey.abs().max(1.0),
            "step {n}: {sx} {sy} against {ex} {ey}"
        );
        (zx, zy) = (nx, ny);
    }
    assert!(
        met > 3 && fixed > 3,
        "only {met} meetings and {fixed} fixes: the test is idle"
    );
    assert_eq!(
        (trace.start.len(), trace.fix_start.len()),
        (len as usize, len as usize),
        "one start a step and one more, for the meetings and the fixes"
    );
    assert_eq!(
        trace.ends.len(),
        (0..trace.steps())
            .filter(|&n| !trace.step(n).0.is_empty())
            .count(),
        "an end for each step that met something"
    );
    // Strength 0: no element, the plain orbit bit for bit and no record.
    let weak = Masses::default().with_optics(Optics::new(
        [Element {
            shape: parabola(),
            strength: 0.0,
            side: Side::Both,
            bounce: 0.0,
        }],
        0.25,
    ));
    let plain =
        crate::reference_orbit_t(&zero, &zero, &cx, &cy, crate::formula::MANDELBROT, 200, p);
    let (o2, l2, _, _, t2) = crate::reference_orbit_masses_ovt(
        &zero,
        &zero,
        &cx,
        &cy,
        crate::formula::MANDELBROT,
        &weak,
        200,
        p,
        false,
    );
    assert_eq!((o2, l2), (plain.0, plain.1));
    assert_eq!(t2, OpticsTrace::default());
}

/// The difference step from the stored record alone (`delta_hop_from`, what the card does) against the
/// hop at high precision, as `the_difference_step_matches_the_high_precision_hop` holds `delta_hop` from
/// full stages: the reference's start and end rounded to f64, everything but the meetings and the fixes
/// (the exact roots near a boundary) worked out again. Without the fixes, a hop aimed at an arc's end at
/// 1e-40 came out 1.8e-30 off (the end decided on a rounded place).
#[test]
fn the_difference_step_from_the_record_matches_the_high_precision_hop() {
    for (name, shapes) in [
        ("line", vec![line()]),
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
    ] {
        let o = optics(&shapes, SOFTNESS_DEFAULT);
        let gs = o.geoms();
        for size in [2.0, 1e-3, 1e-12, 1e-40] {
            let mut rng = Rng(29);
            let (mut n, mut other) = (0, 0);
            for trial in 0..300 {
                let z = (rng.range(-1.6, 1.6), rng.range(-1.6, 1.6));
                let w0 = (rng.range(-1.6, 1.6), rng.range(-1.6, 1.6));
                let mut w = (hp(w0.0), hp(w0.1));
                if trial >= 200 {
                    // The hop ENDS on a line or lens (t = 1 exactly), at a place along it, at P_HP bits:
                    // where 1 - t decides whether the pixel meets it.
                    let i = trial % shapes.len();
                    if matches!(gs[i].kind, Kind::Line | Kind::Lens) {
                        let s0 = hp(rng.range(0.1, 0.9)).mul(&hp(gs[i].len), P_HP, RM);
                        w = (
                            hp(gs[i].a.0).add(&hp(gs[i].u.0).mul(&s0, P_HP, RM), P_HP, RM),
                            hp(gs[i].a.1).add(&hp(gs[i].u.1).mul(&s0, P_HP, RM), P_HP, RM),
                        );
                    }
                } else if trial >= 100 {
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
                        .filter_map(|s| s.hit.map(|h| (h.elem, h.root)))
                        .collect::<Vec<_>>()
                };
                other += usize::from(met(&ra) != met(&rb));
                let mut tr = OpticsTrace::default();
                tr.push_step(&ra);
                let wf = (crate::to_f64(&w.0), crate::to_f64(&w.1));
                let truth = (
                    crate::to_f64(&b.0.sub(&a.0, P_HP, RM)),
                    crate::to_f64(&b.1.sub(&a.1, P_HP, RM)),
                );
                let got = o.delta_hop_from(z, wf, tr.step(0), dz, dw);
                let err =
                    (got.0 - truth.0).hypot(got.1 - truth.1) / truth.0.hypot(truth.1).max(size);
                assert!(
                    err < 1e-8,
                    "{name}, size {size}, trial {trial}: {got:?} against {truth:?} ({err:e})"
                );
            }
            assert!(n > 50, "{name}, size {size}: only {n} hops met an element");
            if size <= 1e-3 {
                assert!(
                    other > 10,
                    "{name}, size {size}: only {other} hops met other elements than the reference"
                );
            }
        }
    }
}

/// A whole deep orbit: pixels at 1e20x across the edge of a parabola's shadow, each as an f64 difference
/// from one reference (the plain step's difference, then `delta_hop_from`), against its own orbit at
/// high precision. The view's center is found by halving between two places whose counts differ, so the
/// pixels' counts spread.
#[test]
fn a_deep_orbit_by_differences_matches_the_high_precision_orbit() {
    let p = 256;
    let o = optics(&[parabola()], SOFTNESS_DEFAULT);
    let m = Masses::default().with_optics(o.clone());
    let iters = 400;
    // The escape count of c at high precision.
    let count = |cx: &BigFloat, cy: &BigFloat| -> u32 {
        let (mut zx, mut zy) = (hp(0.0), hp(0.0));
        for n in 1..=iters {
            let wx = zx
                .mul(&zx, p, RM)
                .sub(&zy.mul(&zy, p, RM), p, RM)
                .add(cx, p, RM);
            let wy = zx.mul(&zy, p, RM).mul(&hp(2.0), p, RM).add(cy, p, RM);
            let ((nx, ny), _) = o.hop_hp(&zx, &zy, &wx, &wy, p);
            let (fx, fy) = (crate::to_f64(&nx), crate::to_f64(&ny));
            if fx * fx + fy * fy > 65536.0 {
                return n;
            }
            (zx, zy) = (nx, ny);
        }
        iters + 1
    };
    let at = |v: f64| BigFloat::from_f64(v, p);
    // The lowest and the highest count among points near the parabola's shadow, then halved toward
    // whichever half differs more: a point on the edge of the set as the hops shape it.
    let mut rng = Rng(41);
    let pts: Vec<(f64, f64)> = (0..24)
        .map(|_| {
            (
                -1.15 + rng.range(-0.06, 0.06),
                0.45 + rng.range(-0.06, 0.06),
            )
        })
        .collect();
    let cs: Vec<u32> = pts.iter().map(|&(x, y)| count(&at(x), &at(y))).collect();
    let lo = (0..pts.len()).min_by_key(|&i| cs[i]).unwrap();
    let hi = (0..pts.len()).max_by_key(|&i| cs[i]).unwrap();
    let (mut ax, mut ay, mut bx, mut by) =
        (at(pts[lo].0), at(pts[lo].1), at(pts[hi].0), at(pts[hi].1));
    let (mut na, mut nb) = (cs[lo], cs[hi]);
    let half = at(0.5);
    for _ in 0..70 {
        let mx = ax.add(&bx, p, RM).mul(&half, p, RM);
        let my = ay.add(&by, p, RM).mul(&half, p, RM);
        let nm = count(&mx, &my);
        if nm.abs_diff(na) >= nb.abs_diff(nm) {
            (bx, by, nb) = (mx, my, nm);
        } else {
            (ax, ay, na) = (mx, my, nm);
        }
    }
    let (cx, cy) = (ax, ay);
    let zero = hp(0.0);
    let (orbit, len, _, _, trace) = crate::reference_orbit_masses_ovt(
        &zero,
        &zero,
        &cx,
        &cy,
        crate::formula::MANDELBROT,
        &m,
        iters,
        p,
        false,
    );
    let len = len as usize;
    let r = 1e-20;
    let (mut agree, mut total, mut counts) = (0, 0, std::collections::BTreeSet::new());
    for k in 0..25 {
        let (ox, oy) = (f64::from(k % 5) - 2.0 + 0.31, f64::from(k / 5) - 2.0 + 0.17);
        let dc = (ox * r, oy * r);
        let truth = count(&cx.add(&at(dc.0), p, RM), &cy.add(&at(dc.1), p, RM));
        // The perturbed orbit: dz' = hop difference of (2 Z dz + dz² + dc), rebased where |Z + dz| < |dz|.
        let (mut dz, mut n, mut got) = ((0.0f64, 0.0f64), 0usize, iters + 1);
        for step in 1..=iters {
            if n + 1 >= len {
                let z = sample(&orbit, n);
                dz = (z.0 + dz.0, z.1 + dz.1);
                n = 0;
            }
            let z = sample(&orbit, n);
            let wref = (
                z.0 * z.0 - z.1 * z.1 + crate::to_f64(&cx),
                2.0 * z.0 * z.1 + crate::to_f64(&cy),
            );
            let dw = (
                2.0 * (z.0 * dz.0 - z.1 * dz.1) + dz.0 * dz.0 - dz.1 * dz.1 + dc.0,
                2.0 * (z.0 * dz.1 + z.1 * dz.0) + 2.0 * dz.0 * dz.1 + dc.1,
            );
            dz = o.delta_hop_from(z, wref, trace.step(n), dz, dw);
            n += 1;
            let zn = sample(&orbit, n);
            let full = (zn.0 + dz.0, zn.1 + dz.1);
            if full.0 * full.0 + full.1 * full.1 > 65536.0 {
                got = step;
                break;
            }
            if full.0.hypot(full.1) < dz.0.hypot(dz.1) {
                dz = full;
                n = 0;
            }
        }
        total += 1;
        agree += usize::from(got == truth);
        counts.insert(truth);
    }
    assert!(
        counts.len() >= 4,
        "the pixels' counts barely spread ({counts:?}): the view proves little"
    );
    assert!(
        agree >= 23,
        "{agree} of {total} pixels agree with their own orbits ({counts:?})"
    );
}

/// The clearance (`Optics::clearance`, what lets the card skip the difference step of a step whose
/// reference met nothing): never more than the segment's distance from the element (brute force over
/// points along both); a line's or lens's that distance (to within the sampling); and wherever it is
/// above 0, the hop meets nothing.
#[test]
fn the_clearance_is_a_lower_bound_the_hop_agrees_with() {
    let mut rng = Rng(0x5eed_c1ea);
    for shape in [line(), lens(), arc(), bowl(), parabola()] {
        let o = optics(&[shape], 0.0);
        let g = o.geoms()[0];
        let (a, u, n) = (g.a, g.u, (-g.u.1, g.u.0));
        let along = |s: f64| match g.kind {
            Kind::Line | Kind::Lens => (a.0 + u.0 * g.len * s, a.1 + u.1 * g.len * s),
            Kind::Arc => {
                let phi = (2.0 * s - 1.0) * 2.0 * g.extra.atan();
                let (c, sn) = (phi.cos(), phi.sin());
                (
                    a.0 + g.len * (u.0 * c - u.1 * sn),
                    a.1 + g.len * (u.0 * sn + u.1 * c),
                )
            }
            Kind::Parabola => {
                let x = (2.0 * s - 1.0) * g.extra;
                let y = x * x / (4.0 * g.len);
                (a.0 + u.0 * y + n.0 * x, a.1 + u.1 * y + n.1 * x)
            }
        };
        let pts: Vec<(f64, f64)> = (0..=500).map(|k| along(f64::from(k) / 500.0)).collect();
        let (mut clear, mut far) = (0, 0.0f64);
        for _ in 0..400 {
            let z = (rng.range(-2.2, 1.2), rng.range(-1.4, 1.4));
            let r = 10f64.powf(rng.range(-4.0, 0.3));
            let ang = rng.range(0.0, std::f64::consts::TAU);
            let w = (z.0 + r * ang.cos(), z.1 + r * ang.sin());
            let c = o.clearance(z, w);
            let mut d = f64::INFINITY;
            for i in 0..=100 {
                let t = f64::from(i) / 100.0;
                let q = (z.0 + (w.0 - z.0) * t, z.1 + (w.1 - z.1) * t);
                for p in &pts {
                    d = d.min(((q.0 - p.0).powi(2) + (q.1 - p.1).powi(2)).sqrt());
                }
            }
            assert!(
                c <= d + 1e-12,
                "{shape:?}: a clearance of {c} above the distance {d}"
            );
            if c > 0.0 {
                clear += 1;
                assert_eq!(
                    o.hop(z, w),
                    w,
                    "{shape:?}: a clearance of {c} and the hop met it"
                );
                if matches!(g.kind, Kind::Line | Kind::Lens) {
                    far = far.max(d - c);
                }
            }
        }
        assert!(clear > 100, "{shape:?}: only {clear} of 400 segments clear");
        assert!(
            far < 0.02,
            "{shape:?}: a line's clearance {far} short of its distance"
        );
    }
}

/// An orbit that settles on its point (inside the main cardioid) with elements far off records nothing
/// once settled: a ray of no length grazes no curve (it once kept two fixes a step for the arc and the
/// parabola, and the card ran its whole step every step there); and every step's segment keeps clear.
#[test]
fn a_settled_orbit_records_nothing_for_elements_it_never_nears() {
    let p = 256;
    let far = |shape: Shape| el(shape);
    let o = Optics::new(
        [
            far(Shape::Line {
                ax: 3.0,
                ay: 3.0,
                bx: 4.0,
                by: 3.0,
            }),
            far(Shape::Arc {
                ax: -3.0,
                ay: 3.0,
                bx: -4.0,
                by: 3.0,
                bulge: 0.5,
            }),
            far(Shape::Parabola {
                vx: 3.0,
                vy: -3.0,
                fx: 4.0,
                fy: -3.0,
                half: 0.5,
            }),
            far(Shape::Lens {
                ax: -3.0,
                ay: -3.0,
                bx: -4.0,
                by: -3.0,
                focal: 0.5,
            }),
        ],
        SOFTNESS_DEFAULT,
    );
    let m = Masses::default().with_optics(o.clone());
    let zero = hp(0.0);
    let (orbit, len, _, _, trace) = crate::reference_orbit_masses_ovt(
        &zero,
        &zero,
        &hp(-0.1),
        &hp(0.1),
        crate::formula::MANDELBROT,
        &m,
        2000,
        p,
        false,
    );
    assert_eq!(len, 2001, "inside: it runs every step");
    let settled = (0..trace.steps())
        .filter(|&n| sample(&orbit, n) == sample(&orbit, n + 1))
        .count();
    assert!(settled > 1000, "the orbit settles ({settled} steps)");
    // A hop of no length (an orbit settled at the build's bits exactly, as a 193-bit build of this one
    // does from step 131): A = B = disc = 0 for each curve, which is no grazing.
    for (x, y) in [(-0.0975, 0.0837), (0.0, 0.0), (-3.5, 3.0), (3.0, -3.0)] {
        let (_, stages) = o.hop_hp(&hp(x), &hp(y), &hp(x), &hp(y), p);
        let mut one = OpticsTrace::default();
        one.push_step(&stages);
        assert!(
            one.step(0).1.iter().all(|f| f.root != 2),
            "a hop of no length at ({x}, {y}) grazes"
        );
    }
    for n in 0..trace.steps() {
        let (ms, fs) = trace.step(n);
        assert!(ms.is_empty(), "step {n}: a meeting");
        assert!(
            fs.iter().all(|f| f.root != 2),
            "step {n}: a grazing fix for a ray of length {:?}",
            (sample(&orbit, n), sample(&orbit, n + 1))
        );
        assert!(
            o.clearance(sample(&orbit, n), sample(&orbit, n + 1)) > 1.0,
            "step {n}: not clear"
        );
    }
}

// ---- one-way elements (the user, 2026-12-15: "one side is reflective and the other side is
// transparent, like a 1 way mirror") ----

fn sided(list: &[(Shape, Side)], soft: f64) -> Optics {
    Optics::new(
        list.iter().map(|&(shape, side)| Element {
            shape,
            strength: 1.0,
            side,
            bounce: 0.0,
        }),
        soft,
    )
}

/// A one-way element turns a ray from its acting side and lets one from the other through, hard: a
/// line mirror and a lens (the front: the left of the way from a to b), a parabola and an arc (the
/// front: the hollow). A ray let through still spends a meeting.
#[test]
fn a_one_way_element_turns_rays_from_one_side_only() {
    // On the y axis from (0, -1) to (0, 1): the front is x < 0.
    let wall = Shape::Line {
        ax: 0.0,
        ay: -1.0,
        bx: 0.0,
        by: 1.0,
    };
    let glass = Shape::Lens {
        ax: 0.0,
        ay: -1.0,
        bx: 0.0,
        by: 1.0,
        focal: 0.5,
    };
    let across = [
        (((-0.5, 0.1), (0.5, 0.3)), true),
        (((0.5, 0.1), (-0.5, 0.3)), false),
    ];
    // Out of the hollow through the curve, and the same ray back in (it ends inside, so it meets the
    // curve once): the parabola opens to +x, the bowl too.
    let curve = [
        (((-0.9, 0.2), (-2.2, 0.2)), true),
        (((-2.2, 0.2), (-0.9, 0.2)), false),
    ];
    let mut passed = 0;
    for (shape, rays, name) in [
        (wall, across, "line"),
        (glass, across, "lens"),
        (parabola(), curve, "parabola"),
        (bowl(), curve, "bowl"),
    ] {
        for ((z, w), front) in rays {
            let both = sided(&[(shape, Side::Both)], 0.0).hop(z, w);
            assert!(
                (both.0 - w.0).hypot(both.1 - w.1) > 0.05,
                "{name}: both sides turn it"
            );
            for side in [Side::Front, Side::Back] {
                let o = sided(&[(shape, side)], 0.0);
                let got = o.hop(z, w);
                if front == (side == Side::Front) {
                    assert_eq!(got, both, "{name} {side:?}, from the front: {front}");
                } else {
                    assert_eq!(got, w, "{name} {side:?}, from the front: {front}: through");
                    // Still a meeting: the budget spent as by one that turns (hard: all of one).
                    let (_, st) = hop_at(&o, z, (0.0, 0.0), w, (0.0, 0.0));
                    assert!(st[0].hit.is_some() && st.len() == 2, "{name}: {st:?}");
                    assert_eq!(st[1].left, BUDGET - 1.0, "{name}");
                    passed += 1;
                }
            }
        }
    }
    assert_eq!(passed, 8);
    // The side is in the key, and Both is the default.
    let key = |side| sided(&[(line(), side)], 0.25).key();
    assert!(key(Side::Both) != key(Side::Front) && key(Side::Front) != key(Side::Back));
    assert_eq!(Side::default(), Side::Both);
    for side in [Side::Both, Side::Front, Side::Back] {
        assert_eq!(Side::from_word(&side.word().to_uppercase()), Some(side));
    }
}

/// One-way elements leave no seam either. Random paths of hops, and a ray turned about a point on a
/// one-way mirror through running along it (where its side flips) with a second mirror met just after:
/// the second's share depends on the way flown since the first meeting, so a ray let through must spend
/// its meeting as a turned one does, or the second's turn jumps there.
#[test]
fn one_way_elements_leave_no_seam() {
    for list in [
        vec![(line(), Side::Front)],
        vec![(lens(), Side::Back)],
        vec![(arc(), Side::Front)],
        vec![(parabola(), Side::Back)],
        vec![(line(), Side::Back), (lens(), Side::Front)],
        vec![(bowl(), Side::Front), (line(), Side::Front)],
    ] {
        for soft in [0.1, 0.25, 0.5] {
            assert_eq!(
                seams(&sided(&list, soft), &mut Rng(31)),
                0,
                "{list:?} at softness {soft}"
            );
        }
        assert!(
            seams(&sided(&list, 0.0), &mut Rng(31)) > 0,
            "{list:?} hard: no seam found, the test is idle"
        );
    }
    let wall = Shape::Line {
        ax: 0.0,
        ay: -1.0,
        bx: 0.0,
        by: 1.0,
    };
    let lid = Shape::Line {
        ax: -0.5,
        ay: 0.25,
        bx: 0.5,
        by: 0.25,
    };
    for side in [Side::Both, Side::Front, Side::Back] {
        for soft in [0.1, 0.25, 0.5] {
            let o = sided(&[(wall, side), (lid, Side::Both)], soft);
            // About (0, 0.2), from 80.3 to 100.3 degrees: through 90, along the wall.
            let at = |s: f64| {
                let th = (80.3 + 20.0 * s).to_radians();
                let (c, n) = (th.cos(), th.sin());
                o.hop((-0.3 * c, 0.2 - 0.3 * n), (0.7 * c, 0.2 + 0.7 * n))
            };
            assert_eq!(seam_count(at, 2000), 0, "{side:?} at softness {soft}");
        }
    }
}

/// A hop that crosses a line or lens halfway along it and nearly along it: its start ε to the side
/// (f64), its end at P_HP bits so that d × u = −2 ((a − z) × u) exactly, so t = 1/2 and the side the
/// ray comes from flips for differences of about ε.
fn grazing(g: &Geom, rng: &mut Rng, eps: f64) -> ((f64, f64), (BigFloat, BigFloat)) {
    let n = (-g.u.1, g.u.0);
    let s0 = rng.range(0.25, 0.75) * g.len - 0.3;
    let z = (
        g.a.0 + g.u.0 * s0 + n.0 * eps,
        g.a.1 + g.u.1 * s0 + n.1 * eps,
    );
    let m = |a: &BigFloat, b: &BigFloat| a.mul(b, P_HP, RM);
    let (ax, ay, zx, zy) = (hp(g.a.0), hp(g.a.1), hp(z.0), hp(z.1));
    let (ux, uy) = (hp(g.u.0), hp(g.u.1));
    let (px, py) = (ax.sub(&zx, P_HP, RM), ay.sub(&zy, P_HP, RM));
    let c0 = m(&px, &uy).sub(&m(&py, &ux), P_HP, RM);
    let mu = m(&ux, &ux).add(&m(&uy, &uy), P_HP, RM);
    let eta = c0.mul(&hp(-2.0), P_HP, RM).div(&mu, P_HP, RM);
    let l = hp(0.6);
    let wx = zx.add(&m(&ux, &l), P_HP, RM).sub(&m(&uy, &eta), P_HP, RM);
    let wy = zy.add(&m(&uy, &l), P_HP, RM).add(&m(&ux, &eta), P_HP, RM);
    (z, (wx, wy))
}

/// A hop along a curve's tangent near its middle, ε off it: it meets the curve twice close together,
/// or misses it, and a difference of about ε flips which.
fn tangent(g: &Geom, rng: &mut Rng, eps: f64) -> ((f64, f64), (f64, f64)) {
    let (q, t) = if g.kind == Kind::Arc {
        let phi: f64 = rng.range(-0.3, 0.3);
        let (c, s) = (phi.cos(), phi.sin());
        let r = (g.u.0 * c - g.u.1 * s, g.u.0 * s + g.u.1 * c);
        ((g.a.0 + g.len * r.0, g.a.1 + g.len * r.1), (-r.1, r.0))
    } else {
        let y = rng.range(-0.6, 0.6) * g.extra;
        let x = y * y / (4.0 * g.len);
        let n = (-g.u.1, g.u.0);
        let q = (g.a.0 + g.u.0 * x + n.0 * y, g.a.1 + g.u.1 * x + n.1 * y);
        let (tx, ty) = (y / (2.0 * g.len), 1.0);
        let l = tx.hypot(ty);
        (
            q,
            ((g.u.0 * tx + n.0 * ty) / l, (g.u.1 * tx + n.1 * ty) / l),
        )
    };
    let nrm = (-t.1, t.0);
    (
        (q.0 - 0.4 * t.0 + eps * nrm.0, q.1 - 0.4 * t.1 + eps * nrm.1),
        (q.0 + 0.4 * t.0 + eps * nrm.0, q.1 + 0.4 * t.1 + eps * nrm.1),
    )
}

/// The difference step with one-way elements against the hop at high precision, from full stages and
/// from the record: random hops, hops aimed at an element's end, and (to 1e-6) hops that graze a line
/// or lens (pixel and reference then cross it from different sides) or a curve (one meets it twice,
/// the other not). Elements of both sides are the control.
#[test]
fn a_one_way_element_by_differences_matches_the_high_precision_hop() {
    let cases: [(&str, Vec<(Shape, Side)>); 8] = [
        ("line front", vec![(line(), Side::Front)]),
        ("line back", vec![(line(), Side::Back)]),
        ("lens front", vec![(lens(), Side::Front)]),
        ("lens both", vec![(lens(), Side::Both)]),
        ("bowl front", vec![(bowl(), Side::Front)]),
        ("arc back", vec![(arc(), Side::Back)]),
        ("parabola back", vec![(parabola(), Side::Back)]),
        (
            "line front, parabola front",
            vec![(line(), Side::Front), (parabola(), Side::Front)],
        ),
    ];
    for (name, list) in cases {
        let o = sided(&list, SOFTNESS_DEFAULT);
        let gs = o.geoms();
        for size in [2.0f64, 0.1, 1e-3, 1e-6, 1e-12, 1e-40] {
            let mut rng = Rng(37);
            let (mut n, mut flips, mut through) = (0, 0, 0);
            for trial in 0..300 {
                let i = trial % gs.len();
                let z0 = (rng.range(-1.6, 1.6), rng.range(-1.6, 1.6));
                let w0 = (rng.range(-1.6, 1.6), rng.range(-1.6, 1.6));
                let (z, w) = if trial >= 200 && size >= 1e-6 {
                    let eps = rng.range(-0.5, 0.5) * size.min(0.05);
                    if matches!(gs[i].kind, Kind::Line | Kind::Lens) {
                        grazing(&gs[i], &mut rng, eps)
                    } else {
                        let (z, w) = tangent(&gs[i], &mut rng, eps);
                        (z, (hp(w.0), hp(w.1)))
                    }
                } else if trial >= 100 {
                    let [e0, e1] = ends(&gs[i]);
                    let end = if trial / 2 % 2 == 0 { e0 } else { e1 };
                    let k = hp(rng.range(1.05, 3.0));
                    let aim = |z: f64, e: &BigFloat| {
                        hp(z).add(&e.sub(&hp(z), P_HP, RM).mul(&k, P_HP, RM), P_HP, RM)
                    };
                    (z0, (aim(z0.0, &end.0), aim(z0.1, &end.1)))
                } else {
                    (z0, (hp(w0.0), hp(w0.1)))
                };
                let dz = (rng.range(-1.0, 1.0) * size, rng.range(-1.0, 1.0) * size);
                let dw = (rng.range(-1.0, 1.0) * size, rng.range(-1.0, 1.0) * size);
                let (a, ra) = hop_hp_at(&o, z, (0.0, 0.0), &w, (0.0, 0.0));
                let (b, rb) = hop_hp_at(&o, z, dz, &w, dw);
                if ra[0].hit.is_none() && rb[0].hit.is_none() {
                    continue;
                }
                n += 1;
                if let (Some(ha), Some(hb)) = (ra[0].hit, rb[0].hit) {
                    let e = &gs[ha.elem];
                    if (ha.elem, ha.root) == (hb.elem, hb.root)
                        && matches!(e.kind, Kind::Line | Kind::Lens)
                        && sgn(ra[0].roots[ha.elem].1[0]) != sgn(rb[0].roots[ha.elem].1[0])
                    {
                        flips += 1;
                    }
                }
                through += ra
                    .iter()
                    .filter_map(|st| st.hit.map(|h| (st, h)))
                    .filter(|(st, h)| !acts(&gs[h.elem], h.root, sgn(st.roots[h.elem].1[0])))
                    .count();
                let truth = (
                    crate::to_f64(&b.0.sub(&a.0, P_HP, RM)),
                    crate::to_f64(&b.1.sub(&a.1, P_HP, RM)),
                );
                let mut tr = OpticsTrace::default();
                tr.push_step(&ra);
                let wf = (crate::to_f64(&w.0), crate::to_f64(&w.1));
                for (how, got) in [
                    ("stages", o.delta_hop(&ra, dz, dw)),
                    ("record", o.delta_hop_from(z, wf, tr.step(0), dz, dw)),
                ] {
                    let err =
                        (got.0 - truth.0).hypot(got.1 - truth.1) / truth.0.hypot(truth.1).max(size);
                    // A lens's slope against its axis is large where a ray nearly runs along it, and its
                    // difference loses digits there, with both sides acting too: 1.1e-8 at 1e-6 measured.
                    let bound = if trial >= 200 && gs[i].kind == Kind::Lens {
                        1e-7
                    } else {
                        1e-8
                    };
                    assert!(
                        err < bound,
                        "{name}, size {size}, trial {trial} ({how}): {got:?} against {truth:?} ({err:e})"
                    );
                }
            }
            assert!(n > 50, "{name}, size {size}: only {n} hops met an element");
            if !name.ends_with("both") {
                assert!(
                    through > 10,
                    "{name}, size {size}: only {through} rays let through"
                );
            }
            let lines = gs.iter().any(|g| matches!(g.kind, Kind::Line | Kind::Lens));
            if lines && (1e-6..=1e-3).contains(&size) {
                assert!(
                    flips > 5,
                    "{name}, size {size}: only {flips} hops crossed from the other side than the reference"
                );
            }
        }
    }
}

// ---- step 7: the orbit overlay's corners ----

/// The hop's path turns where it met an element that turned it: a hard mirror's corner on the mirror,
/// its end the hop's; none where it met nothing, nor where a one-way mirror let it through.
#[test]
fn the_hop_path_turns_at_its_meetings() {
    let wall = Shape::Line {
        ax: 0.0,
        ay: -1.0,
        bx: 0.0,
        by: 1.0,
    };
    let (z, w) = ((-0.5, 0.1), (0.5, 0.3));
    let o = sided(&[(wall, Side::Both)], 0.0);
    let (end, corners) = o.hop_path(z, w);
    assert_eq!(end, o.hop(z, w));
    assert_eq!(corners.len(), 1);
    assert!(
        corners[0].0.abs() < 1e-15 && (corners[0].1 - 0.2).abs() < 1e-15,
        "{corners:?}"
    );
    let (end, corners) = o.hop_path((-0.5, 2.1), (0.5, 2.3));
    assert_eq!((end, corners.len()), ((0.5, 2.3), 0), "past its end");
    let through = sided(&[(wall, Side::Back)], 0.0);
    assert_eq!(
        through.hop_path(z, w),
        (w, Vec::new()),
        "let through: straight on"
    );
    // Two parallel mirrors: two corners, in order along the path.
    let o2 = sided(
        &[
            (wall, Side::Both),
            (
                Shape::Line {
                    ax: -1.0,
                    ay: -1.0,
                    bx: -1.0,
                    by: 1.0,
                },
                Side::Both,
            ),
        ],
        0.0,
    );
    let (_, c2) = o2.hop_path((-0.5, 0.0), (1.0, 0.3));
    assert_eq!(c2.len(), 2, "{c2:?}");
    assert!(
        c2[0].0.abs() < 1e-15 && (c2[1].0 + 1.0).abs() < 1e-15,
        "{c2:?}"
    );
}

/// The masses' orbit with its corners: one list a step, each corner on its step's path, and the plain
/// points as `orbit_points` gives them; none without an element.
#[test]
fn the_orbit_path_carries_each_steps_corners() {
    let o = optics(&[parabola(), lens()], SOFTNESS_DEFAULT);
    let m = Masses::default().with_optics(o.clone());
    let c = (-1.15, 0.45);
    let (pts, corners) = m.orbit_path((0.0, 0.0), c, crate::formula::MANDELBROT, 200, 256.0);
    assert_eq!(
        pts,
        m.orbit_points((0.0, 0.0), c, crate::formula::MANDELBROT, 200, 256.0)
    );
    assert_eq!(corners.len(), pts.len() - 1);
    let turned: usize = corners.iter().map(Vec::len).sum();
    assert!(turned > 3, "only {turned} corners: the test is idle");
    for (n, cs) in corners.iter().enumerate() {
        let w = (
            pts[n].0 * pts[n].0 - pts[n].1 * pts[n].1 + c.0,
            2.0 * pts[n].0 * pts[n].1 + c.1,
        );
        assert_eq!(o.hop_path(pts[n], w), (pts[n + 1], cs.clone()), "step {n}");
    }
    let plain = Masses::default().orbit_path((0.0, 0.0), c, crate::formula::MANDELBROT, 50, 256.0);
    assert!(plain.1.is_empty());
}

// ---- a mirror's bounce (the user, 2026-12-15) ----

fn bouncy(list: &[(Shape, f64)], soft: f64) -> Optics {
    Optics::new(
        list.iter().map(|&(shape, bounce)| Element {
            shape,
            strength: 1.0,
            side: Side::Both,
            bounce,
        }),
        soft,
    )
}

/// The bounce scales how hard the rest of a hop leaves a mirror: its part across the mirror comes back
/// 1 + bounce times as fast, its part along the mirror is kept (−1 slides along it); 0 is the mirror's
/// own reflection, bit for bit. A lens has none; a bounce out of reach is held; the key has it.
#[test]
fn a_mirrors_bounce_scales_how_hard_it_leaves() {
    let wall = Shape::Line {
        ax: 0.0,
        ay: -1.0,
        bx: 0.0,
        by: 1.0,
    };
    let (z, w) = ((-0.5, 0.1), (0.5, 0.3));
    // Met at (0, 0.2); the rest (0.5, 0.1) reflects to (-0.5, 0.1).
    for b in [0.0, 1.0, -0.5, -1.0, 3.0] {
        let end = bouncy(&[(wall, b)], 0.0).hop(z, w);
        let want = (-0.5 * (1.0 + b), 0.3);
        assert!(
            (end.0 - want.0).abs() < 1e-15 && (end.1 - want.1).abs() < 1e-15,
            "bounce {b}: {end:?} against {want:?}"
        );
    }
    assert_eq!(
        bouncy(&[(wall, 0.0)], 0.25).hop(z, w),
        sided(&[(wall, Side::Both)], 0.25).hop(z, w),
        "bounce 0: as before, bit for bit"
    );
    // Straight into the bowl's middle along its axis: back along it, 1 + bounce times as far.
    let g = bouncy(&[(bowl(), 0.0)], 0.0).geoms()[0];
    let mid = (g.a.0 + g.len * g.u.0, g.a.1 + g.len * g.u.1);
    let (z, w) = ((mid.0 - 0.3 * g.u.0, mid.1), (mid.0 + 0.2 * g.u.0, mid.1));
    let plain = bouncy(&[(bowl(), 0.0)], 0.0).hop(z, w);
    let more = bouncy(&[(bowl(), 1.0)], 0.0).hop(z, w);
    let (dp, dm) = ((plain.0 - mid.0).abs(), (more.0 - mid.0).abs());
    assert!((dm - 2.0 * dp).abs() < 1e-12, "{dp} {dm}");
    // Held: a lens has none, a bounce out of reach is kept at its end, one not a number is 0.
    let held = |shape, bounce| {
        Element {
            shape,
            strength: 1.0,
            side: Side::Both,
            bounce,
        }
        .held()
        .unwrap()
        .bounce
    };
    assert_eq!(held(lens(), 1.0), 0.0);
    assert_eq!(held(wall, 9.0), BOUNCE_MAX);
    assert_eq!(held(wall, -9.0), BOUNCE_MIN);
    assert_eq!(held(wall, f64::NAN), 0.0);
    let key = |b| bouncy(&[(wall, b)], 0.25).key();
    assert!(key(0.0) != key(0.5) && key(0.5) != key(-0.5));
}

/// A bouncing mirror leaves no seam: only the part across the mirror changes, which is nothing where a
/// ray grazes it (where a curve's meeting comes and goes, or a one-way mirror's side flips).
#[test]
fn a_bouncing_mirror_leaves_no_seam() {
    for list in [
        vec![(line(), 1.0)],
        vec![(arc(), 2.0)],
        vec![(parabola(), -0.6)],
        vec![(bowl(), 1.5), (line(), -1.0)],
    ] {
        for soft in [0.1, 0.25, 0.5] {
            assert_eq!(
                seams(&bouncy(&list, soft), &mut Rng(31)),
                0,
                "{list:?} at softness {soft}"
            );
        }
    }
    // One-way and bouncing: the side flips where the ray grazes, and the bounce adds nothing there.
    let wall = Shape::Line {
        ax: 0.0,
        ay: -1.0,
        bx: 0.0,
        by: 1.0,
    };
    let lid = Shape::Line {
        ax: -0.5,
        ay: 0.25,
        bx: 0.5,
        by: 0.25,
    };
    for soft in [0.1, 0.25] {
        let o = Optics::new(
            [
                Element {
                    shape: wall,
                    strength: 1.0,
                    side: Side::Front,
                    bounce: 2.0,
                },
                Element {
                    shape: lid,
                    strength: 1.0,
                    side: Side::Both,
                    bounce: 0.0,
                },
            ],
            soft,
        );
        let at = |s: f64| {
            let th = (80.3 + 20.0 * s).to_radians();
            let (c, n) = (th.cos(), th.sin());
            o.hop((-0.3 * c, 0.2 - 0.3 * n), (0.7 * c, 0.2 + 0.7 * n))
        };
        assert_eq!(seam_count(at, 2000), 0, "softness {soft}");
    }
}

/// The difference step with bouncing mirrors against the hop at high precision, from full stages and
/// from the record: the bounce rides in the turn's share, which every difference already carries.
#[test]
fn bouncing_mirrors_by_differences_match_the_high_precision_hop() {
    for (name, list) in [
        ("line 1.5", vec![(line(), 1.5)]),
        ("bowl -0.5", vec![(bowl(), -0.5)]),
        (
            "parabola 3, line -1",
            vec![(parabola(), 3.0), (line(), -1.0)],
        ),
    ] {
        let o = bouncy(&list, SOFTNESS_DEFAULT);
        let gs = o.geoms();
        for size in [2.0f64, 1e-3, 1e-12, 1e-40] {
            let mut rng = Rng(41);
            let mut n = 0;
            for trial in 0..200 {
                let z = (rng.range(-1.6, 1.6), rng.range(-1.6, 1.6));
                let w0 = (rng.range(-1.6, 1.6), rng.range(-1.6, 1.6));
                let w = if trial >= 100 {
                    let [e0, e1] = ends(&gs[trial % gs.len()]);
                    let end = if trial / 2 % 2 == 0 { e0 } else { e1 };
                    let k = hp(rng.range(1.05, 3.0));
                    let aim = |z: f64, e: &BigFloat| {
                        hp(z).add(&e.sub(&hp(z), P_HP, RM).mul(&k, P_HP, RM), P_HP, RM)
                    };
                    (aim(z.0, &end.0), aim(z.1, &end.1))
                } else {
                    (hp(w0.0), hp(w0.1))
                };
                let dz = (rng.range(-1.0, 1.0) * size, rng.range(-1.0, 1.0) * size);
                let dw = (rng.range(-1.0, 1.0) * size, rng.range(-1.0, 1.0) * size);
                let (a, ra) = hop_hp_at(&o, z, (0.0, 0.0), &w, (0.0, 0.0));
                let (b, rb) = hop_hp_at(&o, z, dz, &w, dw);
                if ra[0].hit.is_none() && rb[0].hit.is_none() {
                    continue;
                }
                n += 1;
                let truth = (
                    crate::to_f64(&b.0.sub(&a.0, P_HP, RM)),
                    crate::to_f64(&b.1.sub(&a.1, P_HP, RM)),
                );
                let mut tr = OpticsTrace::default();
                tr.push_step(&ra);
                let wf = (crate::to_f64(&w.0), crate::to_f64(&w.1));
                for (how, got) in [
                    ("stages", o.delta_hop(&ra, dz, dw)),
                    ("record", o.delta_hop_from(z, wf, tr.step(0), dz, dw)),
                ] {
                    let err =
                        (got.0 - truth.0).hypot(got.1 - truth.1) / truth.0.hypot(truth.1).max(size);
                    assert!(
                        err < 1e-8,
                        "{name}, size {size}, trial {trial} ({how}): {got:?} against {truth:?} ({err:e})"
                    );
                }
            }
            assert!(n > 40, "{name}, size {size}: only {n} hops met an element");
        }
    }
}

/// The self-test's truth (`escape_hp`): at shallow places the high-precision orbit escapes at the
/// step the f64 twin's does, wherever the twin's count stays put with c moved by 1e-9 (a chaotic c's
/// count is not one number); with no elements, the plain set's count.
#[test]
fn the_high_precision_orbit_escapes_where_the_twin_does() {
    let twin = |o: &Optics, c: (f64, f64)| -> Option<u32> {
        let mut z = (0.0, 0.0);
        for n in 1..=300 {
            let w = (z.0 * z.0 - z.1 * z.1 + c.0, 2.0 * z.0 * z.1 + c.1);
            z = o.hop(z, w);
            if z.0.hypot(z.1) > 256.0 {
                return Some(n);
            }
        }
        None
    };
    let mixed = Optics::new(
        [
            (line(), Side::Back, 0.0),
            (parabola(), Side::Front, 1.0),
            (lens(), Side::Both, 0.0),
            (arc(), Side::Both, -0.5),
        ]
        .map(|(shape, side, bounce)| Element {
            shape,
            strength: 1.0,
            side,
            bounce,
        }),
        SOFTNESS_DEFAULT,
    );
    for (name, o) in [("none", Optics::default()), ("four", mixed)] {
        let (mut steady, mut escaped, mut met) = (0, 0, 0);
        for j in 0..9 {
            for i in 0..12 {
                let c = (
                    -2.1 + 2.8 * (f64::from(i) + 0.5) / 12.0,
                    -1.3 + 2.6 * (f64::from(j) + 0.5) / 9.0,
                );
                let n = twin(&o, c);
                if [(1e-9, 0.0), (-1e-9, 0.0), (0.0, 1e-9), (0.0, -1e-9)]
                    .iter()
                    .any(|d| twin(&o, (c.0 + d.0, c.1 + d.1)) != n)
                {
                    continue;
                }
                steady += 1;
                escaped += usize::from(n.is_some());
                let truth = o.escape_hp(&hp(c.0), &hp(c.1), 300, 256.0, 128);
                assert_eq!(truth, n, "{name} at {c:?}");
                if name == "none" {
                    let mut z = (0.0f64, 0.0f64);
                    let plain = (1..=300).find(|_| {
                        z = (z.0 * z.0 - z.1 * z.1 + c.0, 2.0 * z.0 * z.1 + c.1);
                        z.0.hypot(z.1) > 256.0
                    });
                    assert_eq!(truth, plain, "the plain set at {c:?}");
                } else if twin(&Optics::default(), c) != n {
                    met += 1;
                }
            }
        }
        assert!(
            steady > 80 && escaped > 30,
            "{name}: {steady} steady, {escaped} escaped"
        );
        assert!(
            name == "none" || met > 10,
            "the elements changed {met} counts"
        );
    }
}
