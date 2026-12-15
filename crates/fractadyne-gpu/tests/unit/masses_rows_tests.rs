//! The masses' uniform rows and their price (design/masses.md step 3).

use fractadyne_core::masses::{Falloff, Mass, Masses};

fn two(falloff: Falloff) -> Masses {
    Masses::new(
        [
            Mass { x: 0.35, y: -1.0 / 3.0, pull: 0.05, swirl: -0.01, soft: 0.05 },
            Mass { x: -1.2, y: 0.3, pull: -0.03, swirl: 0.02, soft: 0.1 },
        ],
        falloff,
        0.0,
    )
}

/// Each setting goes up as a df32 pair whose sum is the f64 to within df32's reach, so the direct
/// loop iterates the settings the deep reference does (to that reach); the header says how many and
/// the falloff; the rest is zeros.
#[test]
fn the_rows_carry_every_setting_in_df32() {
    let m = two(Falloff::Space);
    let (head, rows) = super::mass_rows(Some(&m));
    assert_eq!(head, [2, 2, 0, 0]);
    let back = |hi: f32, lo: f32| f64::from(hi) + f64::from(lo);
    for (k, mass) in m.list().iter().enumerate() {
        let [p, g, s] = [rows[3 * k], rows[3 * k + 1], rows[3 * k + 2]];
        for (got, want) in [
            (back(p[0], p[1]), mass.x),
            (back(p[2], p[3]), mass.y),
            (back(g[0], g[1]), mass.pull),
            (back(g[2], g[3]), mass.swirl),
            (back(s[0], s[1]), mass.soft * mass.soft),
        ] {
            assert!((got - want).abs() <= 1e-14 * want.abs().max(1e-300), "mass {k}: {got} vs {want}");
        }
        assert_eq!((s[2], s[3]), (0.0, 0.0));
    }
    assert!(rows[6..].iter().all(|r| *r == [0.0; 4]), "only two masses' rows are set");
    assert_eq!(super::mass_rows(Some(&two(Falloff::Plane))).0, [2, 1, 0, 0]);
}

/// No masses, or none that moves an orbit: zeros, and the pipelines without the term.
#[test]
fn no_active_mass_is_all_zeros() {
    let zero = ([0u32; 4], [[0.0f32; 4]; 12]);
    assert_eq!(super::mass_rows(None), zero);
    assert_eq!(super::mass_rows(Some(&Masses::default())), zero);
    let still = Masses::new([Mass { pull: 0.0, swirl: 0.0, ..Mass::NEW }], Falloff::Plane, 0.0);
    assert_eq!(super::mass_rows(Some(&still)), zero);
    assert_eq!(super::masses_steps(Some(&still)), 0.0);
    assert_eq!(super::masses_steps(None), 0.0);
}

/// The price: what each count measured on the RTX 3080 (1.22, 1.71, 2.22, 2.71 plain steps a step
/// under 1/r; 1.32, 1.93, 2.55, 3.14 under 1/r²), priced at or a little above, never below.
#[test]
#[allow(clippy::approx_constant)] // 3.14 is a measured cost, not π
fn the_price_is_at_or_above_what_was_measured() {
    let measured = [(Falloff::Plane, [1.22, 1.71, 2.22, 2.71]), (Falloff::Space, [1.32, 1.93, 2.55, 3.14])];
    for (falloff, steps) in measured {
        let mut last = 0.0;
        for (k, want) in steps.iter().enumerate() {
            let m = Masses::new((0..=k).map(|i| Mass { x: i as f64, ..Mass::NEW }), falloff, 0.0);
            let price = 1.0 + super::masses_steps(Some(&m));
            assert!(price >= *want && price <= want * 1.1, "{falloff:?} {} masses: priced {price}, measured {want}", k + 1);
            assert!(price > last, "{falloff:?}: the price grows with the count");
            last = price;
        }
    }
}

// ---- the mirrors and lenses (design/optics.md step 3) ----

use fractadyne_core::optics::{Element, Kind, Optics, Shape};

fn optics(soft: f64) -> Optics {
    Optics::new(
        [
            Element {
                shape: Shape::Line {
                    ax: -1.05,
                    ay: 0.55,
                    bx: -0.15,
                    by: 0.95,
                },
                strength: 1.0,
                side: fractadyne_core::optics::Side::Both,
                bounce: 0.0,
            },
            Element {
                shape: Shape::Arc {
                    ax: -0.9,
                    ay: 0.0,
                    bx: 0.45,
                    by: 0.779,
                    bulge: 0.577,
                },
                strength: 0.0,
                side: fractadyne_core::optics::Side::Both,
                bounce: 0.0,
            },
            Element {
                shape: Shape::Lens {
                    ax: -0.7,
                    ay: -0.6,
                    bx: -0.7,
                    by: 0.6,
                    focal: -0.5,
                },
                strength: 0.3,
                side: fractadyne_core::optics::Side::Back,
                bounce: 0.0,
            },
        ],
        soft,
    )
}

/// Each active element's values go up as df32 pairs (sums within df32's reach of the f64), with its kind,
/// strength and side (0 both, 2 the back alone); an element of strength 0 is left out; the header says
/// how many and whether hard; the softness row carries 1/s and 2/s.
#[test]
fn the_optic_rows_carry_every_active_element_in_df32() {
    let m = Masses::default().with_optics(optics(0.25));
    let (head, soft, rows) = super::optic_rows(Some(&m), 0);
    assert_eq!(head, [2, 0, 0, 0]);
    // The record follows the orbit, and with the momentum as many V samples (`masses_after_orbit`).
    assert_eq!(super::optic_rows(Some(&m), 300).0, [2, 0, 300, 0]);
    let moving = Masses::new(two(Falloff::Plane).list().to_vec(), Falloff::Plane, 0.5)
        .with_optics(optics(0.25));
    assert_eq!(super::optic_rows(Some(&moving), 300).0, [2, 0, 600, 0]);
    let back = |hi: f32, lo: f32| f64::from(hi) + f64::from(lo);
    let close = |got: f64, want: f64| (got - want).abs() <= 1e-14 * want.abs().max(1e-300);
    assert!(close(back(soft[0], soft[1]), 4.0) && close(back(soft[2], soft[3]), 8.0));
    for (k, g) in m.optics().geoms().iter().enumerate() {
        let r = &rows[5 * k..5 * k + 5];
        for (got, want) in [
            (back(r[0][0], r[0][1]), g.a.0),
            (back(r[0][2], r[0][3]), g.a.1),
            (back(r[1][0], r[1][1]), g.u.0),
            (back(r[1][2], r[1][3]), g.u.1),
            (back(r[2][0], r[2][1]), g.len),
            (back(r[2][2], r[2][3]), g.extra),
            (back(r[3][0], r[3][1]), g.mid.0),
            (back(r[3][2], r[3][3]), g.mid.1),
            (back(r[4][1], r[4][2]), g.strength),
        ] {
            assert!(close(got, want), "element {k}: {got} vs {want}");
        }
        let kind = match g.kind {
            Kind::Line => 0.0,
            Kind::Arc => 1.0,
            Kind::Parabola => 2.0,
            Kind::Lens => 3.0,
        };
        assert_eq!(r[4][0], kind);
        assert_eq!(r[4][3], [0.0, 2.0][k], "element {k}'s side");
    }
    assert!(
        rows[10..].iter().all(|r| *r == [0.0; 4]),
        "only two elements' rows are set"
    );
    // Hard: the header says so and the softness row is zeros.
    let hard = Masses::default().with_optics(optics(0.0));
    let (head, soft, _) = super::optic_rows(Some(&hard), 0);
    assert_eq!((head, soft), ([2, 1, 0, 0], [0.0; 4]));
}

/// Without an active element (none, masses only, or strength 0): zeros, so the hop is skipped; and the
/// masses' own rows and price are what they were.
#[test]
fn no_active_element_is_all_zeros() {
    let zero = ([0u32; 4], [0.0f32; 4], [[0.0f32; 4]; super::OPTIC_ROWS]);
    assert_eq!(super::optic_rows(None, 0), zero);
    assert_eq!(super::optic_rows(None, 300), zero);
    assert_eq!(super::optic_rows(Some(&two(Falloff::Plane)), 300), zero);
    let weak = Optics::new(
        [Element {
            shape: Shape::Line {
                ax: 0.0,
                ay: 0.0,
                bx: 1.0,
                by: 0.0,
            },
            strength: 0.0,
            side: fractadyne_core::optics::Side::Both,
            bounce: 0.0,
        }],
        0.25,
    );
    assert_eq!(
        super::optic_rows(Some(&Masses::default().with_optics(weak)), 300),
        zero
    );
    assert_eq!(super::optics_steps(Some(&two(Falloff::Plane))), 0.0);
    // Masses with elements: the masses' rows unchanged by the elements.
    assert_eq!(
        super::mass_rows(Some(&two(Falloff::Plane).with_optics(optics(0.25)))),
        super::mass_rows(Some(&two(Falloff::Plane)))
    );
    // Elements without a mass that pulls: no masses' rows, no masses' price.
    let only = Masses::default().with_optics(optics(0.25));
    assert_eq!(super::mass_rows(Some(&only)).0, [0; 4]);
    assert_eq!(
        super::masses_steps(Some(&only)),
        super::optics_steps(Some(&only))
    );
    // The perturbation modes: the plain step and the elements' part, and the masses' on top.
    for mode in [0, 2] {
        assert_eq!(
            super::masses_step_weight(mode, Some(&only)),
            1.0 + super::optics_deep_steps(mode, Some(&only))
        );
        let both = two(Falloff::Plane).with_optics(optics(0.25));
        assert_eq!(
            super::masses_step_weight(mode, Some(&both)),
            super::masses_step_weight(mode, Some(&two(Falloff::Plane)))
                + super::optics_deep_steps(mode, Some(&only))
        );
    }
    assert_eq!(super::optics_deep_steps(0, Some(&two(Falloff::Plane))), 0.0);
}

/// The price: at or above what was measured on the RTX 3080 (design/optics.md step 3): one element
/// up to 2.7 plain steps a step (a line met nearly every step), four met 12.1.
#[test]
fn the_optics_price_is_at_or_above_what_was_measured() {
    let line = |n: usize| {
        Optics::new(
            (0..n).map(|k| Element {
                shape: Shape::Line {
                    ax: -0.3,
                    ay: 0.08 + 0.01 * k as f64,
                    bx: 0.1,
                    by: 0.08,
                },
                strength: 1.0,
                side: fractadyne_core::optics::Side::Both,
                bounce: 0.0,
            }),
            0.25,
        )
    };
    for (n, measured) in [(1, 2.7), (4, 12.1)] {
        let m = Masses::default().with_optics(line(n));
        assert!(super::optics_steps(Some(&m)) >= measured, "{n} elements");
    }
    // Deep (design/optics.md §13): one and four met, in each mode's plain steps.
    for (n, df32, floatexp) in [(1, 53.0, 28.0), (4, 88.0, 59.0)] {
        let m = Masses::default().with_optics(line(n));
        assert!(
            super::optics_deep_steps(0, Some(&m)) >= df32,
            "{n} elements, df32"
        );
        assert!(
            super::optics_deep_steps(2, Some(&m)) >= floatexp,
            "{n} elements, floatexp"
        );
    }
}

/// The mirrors' and lenses' record (`optics_record`), read back as the shader's `op_entry` and
/// `optics_delta` read it: one entry or clearance a step, a step for each sample after the first; each
/// meeting's element, root and root's t, s, 1 − t and 1 − s, and each fix, back to df32's reach; the
/// step's end before the hop where it met something; a clearance only where the step met nothing and
/// came near no boundary, and never more than half the segment's distance from an element (found by
/// brute force). Behind the V samples, made as many as the orbit's, with the momentum.
#[test]
fn the_optics_record_reads_back_as_the_shader_reads_it() {
    use fractadyne_core::BigFloat;
    let o = Optics::new(
        [
            Element {
                shape: Shape::Line {
                    ax: -0.5,
                    ay: 0.2,
                    bx: -0.2,
                    by: 0.4,
                },
                strength: 0.8,
                side: fractadyne_core::optics::Side::Both,
                bounce: 0.0,
            },
            Element {
                shape: Shape::Parabola {
                    vx: -0.2,
                    vy: 0.3,
                    fx: -0.2,
                    fy: 0.5,
                    half: 0.15,
                },
                strength: 0.5,
                side: fractadyne_core::optics::Side::Both,
                bounce: 0.0,
            },
        ],
        0.25,
    );
    let p = 128;
    let bf = |v: f64| BigFloat::from_f64(v, p);
    for momentum in [0.0, 0.4] {
        let m = Masses::new(
            two(Falloff::Plane).list().to_vec(),
            Falloff::Plane,
            momentum,
        )
        .with_optics(o.clone());
        let (orbit, _, _, v, trace) = fractadyne_core::reference_orbit_masses_ovt(
            &bf(0.0),
            &bf(0.0),
            &bf(-0.12),
            &bf(0.75),
            0,
            &m,
            3000,
            p,
            false,
        );
        let rec = super::optics_record(&orbit, &trace, &o);
        let steps = rec[0][0] as usize * 65536 + rec[0][1] as usize;
        assert_eq!(steps, trace.steps());
        assert_eq!(
            steps + 1,
            orbit.len(),
            "a step for each sample after the first"
        );
        let back = |hi: f32, lo: f32| f64::from(hi) + f64::from(lo);
        // A value below f32's range (a root a hair from the place just met, ~2^-128 at 128 bits) is
        // there to f32's denormals: the card reads it as about 0, as it is.
        let close = |got: f64, want: f64| (got - want).abs() <= 1e-13 * want.abs() + 1e-37;
        let (mut met, mut fixed, mut cleared, mut ends) = (0, 0, 0, trace.ends.iter());
        for n in 0..steps {
            let row = rec[1 + n / 2];
            let (a, b) = if n % 2 == 1 {
                (row[2], row[3])
            } else {
                (row[0], row[1])
            };
            let (ms, fs) = trace.step(n);
            if b < 0.0 {
                assert!(
                    ms.is_empty() && fs.is_empty(),
                    "step {n}: a clearance where it met something"
                );
                if a > 0.0 {
                    cleared += 1;
                }
                if a > 0.0 && n % 5 == 0 {
                    // Brute force: the least distance between points along the segment and along each element.
                    let xy = |s: &[f32; 4]| {
                        (
                            f64::from(s[0]) + f64::from(s[2]),
                            f64::from(s[1]) + f64::from(s[3]),
                        )
                    };
                    let (z, w) = (xy(&orbit[n]), xy(&orbit[n + 1]));
                    let mut least = f64::INFINITY;
                    for i in 0..=64 {
                        let t = f64::from(i) / 64.0;
                        let q = (z.0 + (w.0 - z.0) * t, z.1 + (w.1 - z.1) * t);
                        for j in 0..=400 {
                            let s = f64::from(j) / 400.0;
                            for e in [(-0.5 + 0.3 * s, 0.2 + 0.2 * s), {
                                let x = -0.15 + 0.3 * s;
                                (-0.2 + x, 0.3 + x * x / 0.8)
                            }] {
                                least =
                                    least.min(((q.0 - e.0).powi(2) + (q.1 - e.1).powi(2)).sqrt());
                            }
                        }
                    }
                    assert!(
                        2.0 * f64::from(a) <= least * (1.0 + 1e-6) + 1e-9,
                        "step {n}: clearance {a} against {least}"
                    );
                }
                continue;
            }
            let at = a as usize * 65536 + b as usize;
            assert_eq!(
                (rec[at][0] as usize, rec[at][1] as usize),
                (ms.len(), fs.len()),
                "step {n}"
            );
            let mut r = at + 1;
            if !ms.is_empty() {
                let (wx, wy) = *ends
                    .next()
                    .expect("an end for each step that met something");
                assert!(
                    close(back(rec[r][0], rec[r][2]), wx) && close(back(rec[r][1], rec[r][3]), wy),
                    "step {n}: its end"
                );
                r += 1;
            }
            for mt in ms {
                assert_eq!(
                    (rec[r][0], rec[r][1]),
                    (f32::from(mt.elem), f32::from(mt.root))
                );
                let (ts, tcs) = (rec[r + 1], rec[r + 2]);
                for (got, want) in [
                    (back(ts[0], ts[1]), mt.r.t),
                    (back(ts[2], ts[3]), mt.r.s),
                    (back(tcs[0], tcs[1]), mt.r.tc),
                    (back(tcs[2], tcs[3]), mt.r.sc),
                ] {
                    assert!(close(got, want), "step {n}: {got} against {want}");
                }
                r += 3;
                met += 1;
            }
            for f in fs {
                assert_eq!(
                    (rec[r][0], rec[r][1], rec[r][2]),
                    (f32::from(f.stage), f32::from(f.elem), f32::from(f.root))
                );
                if f.root == 2 {
                    assert!(close(back(rec[r + 1][0], rec[r + 1][1]), f.disc));
                } else {
                    assert!(
                        close(back(rec[r + 1][0], rec[r + 1][1]), f.r.t)
                            && close(back(rec[r + 2][0], rec[r + 2][1]), f.r.tc)
                    );
                }
                r += 3;
                fixed += 1;
            }
        }
        assert!(ends.next().is_none(), "no end left over");
        assert!(
            met > 50 && fixed > 0 && cleared > 50,
            "a record worth reading: {met} meetings, {fixed} fixes, {cleared} clearances"
        );
        // After the orbit: the V samples, as many as the orbit's, then the record; whole, and not
        // once cut (as the reference build once cut it, to the orbit's length).
        let after = super::masses_after_orbit(&orbit, v.clone(), &m, &trace);
        assert!(super::optics_record_whole(&after, orbit.len(), Some(&m)));
        assert!(!super::optics_record_whole(
            &after[..after.len() - 1],
            orbit.len(),
            Some(&m)
        ));
        assert!(!super::optics_record_whole(
            &after[..after.len() / 2],
            orbit.len(),
            Some(&m)
        ));
        let vs = if momentum != 0.0 { orbit.len() } else { 0 };
        assert_eq!(after.len(), vs + rec.len());
        assert_eq!(&after[vs..], rec.as_slice());
        assert_eq!(&after[..vs.min(v.len())], &v[..vs.min(v.len())]);
        assert_eq!(
            super::optic_rows(Some(&m), orbit.len()).0[2] as usize,
            orbit.len() + vs
        );
    }
}
