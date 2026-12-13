use super::*;

/// The largest distance between two states' places and velocities, over the first `n` masses.
fn apart(a: &State, b: &State, n: usize) -> f64 {
    let d = |p: (f64, f64), q: (f64, f64)| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
    (0..n)
        .map(|j| d(a.p[j], b.p[j]).max(d(a.v[j], b.v[j])))
        .fold(0.0, f64::max)
}

fn bits(s: &State) -> Vec<u64> {
    s.p.iter()
        .chain(&s.v)
        .flat_map(|&(x, y)| [x.to_bits(), y.to_bits()])
        .collect()
}

/// `masses` with their motion at time `t`.
fn at_time(masses: &Masses, t: f64) -> Masses {
    masses.clone().with_motion(Motion {
        t,
        ..*masses.motion()
    })
}

/// The step: a power of two from the quickest turn (the least softness, the strongest pull), at least
/// `DT_MIN`; the free step when nothing pulls.
#[test]
fn the_step_is_a_power_of_two_from_the_quickest_turn() {
    let binary = Preset::Binary.setup();
    let dt = step_for(&binary);
    assert_eq!(
        dt,
        1.0 / 256.0,
        "binary: τ = 0.05·√(2/0.05) = 0.316, over 64, down to 2⁻⁸"
    );
    assert_eq!(
        step_for(&Preset::Eight.setup()),
        1.0 / 512.0,
        "eight: τ² = 2.598·0.05³/0.012"
    );
    // A softer or stronger mass asks for a finer step; never finer than DT_MIN.
    let soft = Masses::new(
        [
            Mass {
                soft: 0.01,
                ..binary.list()[0]
            },
            binary.list()[1],
        ],
        Falloff::Plane,
        0.0,
    );
    assert!(step_for(&soft) < dt);
    let wild = Masses::new(
        [Mass {
            pull: 1e6,
            soft: 0.01,
            ..Mass::NEW
        }],
        Falloff::Space,
        0.0,
    );
    assert_eq!(step_for(&wild), DT_MIN);
    let still = Masses::new(
        [Mass {
            pull: 0.0,
            swirl: 0.0,
            ..Mass::NEW
        }],
        Falloff::Plane,
        0.0,
    );
    assert_eq!(step_for(&still), 1.0 / 64.0);
    // A swirl counts as a pull of its size.
    let swirl = Masses::new(
        [Mass {
            pull: 0.0,
            swirl: 0.05,
            ..binary.list()[0]
        }],
        Falloff::Plane,
        0.0,
    );
    assert_eq!(step_for(&swirl), dt);
}

/// The binary's period against its formula (design §9 item 9): two equal pulls 2r apart circle their
/// middle at v = √(r·a), a the pull each feels; after 2πr/v both are back where they started.
#[test]
fn the_binary_comes_back_after_its_period() {
    let masses = Preset::Binary.setup();
    let period = Preset::Binary.period().unwrap();
    let mut track = Track::new(&masses);
    let start = track.state_at(0.0);
    let back = track.state_at(period);
    assert!(
        apart(&start, &back, 2) < 1e-6,
        "{}",
        apart(&start, &back, 2)
    );
    // Half way round, each is where the other started.
    let half = track.state_at(period / 2.0);
    let d = |a: (f64, f64), b: (f64, f64)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
    assert!(d(half.p[0], start.p[1]) < 1e-6 && d(half.p[1], start.p[0]) < 1e-6);
}

/// Every looping preset closes within its tolerance after its period; the figure eight (the softened
/// system's own periodic start, found over this very step) within 1e-9, after one period and after
/// five. The rosette has no period.
#[test]
fn every_looping_preset_closes() {
    for (p, tol) in [
        (Preset::Binary, 1e-6),
        (Preset::Planet, 1e-6),
        (Preset::Triangle, 1e-6),
        (Preset::Eight, 1e-9),
    ] {
        let masses = p.setup();
        let n = masses.list().len();
        let period = p.period().unwrap();
        let mut track = Track::new(&masses);
        let start = track.state_at(0.0);
        let one = track.state_at(period);
        assert!(
            apart(&start, &one, n) < tol,
            "{p:?}: {}",
            apart(&start, &one, n)
        );
        if p == Preset::Eight {
            // Five periods: under T_MAX, from one track (checkpoints and the latest step).
            let five = track.state_at(5.0 * period);
            assert!(
                apart(&start, &five, n) < 1e-8,
                "{p:?} ×5: {}",
                apart(&start, &five, n)
            );
        }
    }
    assert_eq!(Preset::Rosette.period(), None);
    // The rosette turns: after the planet's circle period it is not back.
    let mut track = Track::new(&Preset::Rosette.setup());
    let start = track.state_at(0.0);
    assert!(apart(&start, &track.state_at(Preset::Planet.period().unwrap()), 2) > 0.05);
}

/// Energy stays bounded (design §9 item 9: equal pulls under 1/r², 10⁴ steps). With equal pulls the
/// forces are equal and opposite, from the potential −g/√(r² + s²) a pair; leapfrog's energy error
/// oscillates instead of drifting.
#[test]
fn energy_stays_bounded_for_equal_pulls() {
    let masses = Preset::Eight.setup();
    let g = masses.list()[0].pull;
    let s = masses.list()[0].soft;
    let energy = |st: &State| {
        let mut e: f64 = (0..3)
            .map(|j| 0.5 * (st.v[j].0.powi(2) + st.v[j].1.powi(2)))
            .sum();
        for i in 0..3 {
            for j in i + 1..3 {
                let (dx, dy) = (st.p[i].0 - st.p[j].0, st.p[i].1 - st.p[j].1);
                e -= g / (dx * dx + dy * dy + s * s).sqrt();
            }
        }
        e
    };
    let mut track = Track::new(&masses);
    let dt = track.dt();
    let e0 = energy(&track.state_at(0.0));
    let worst = (1..=100)
        .map(|k| ((energy(&track.state_at(k as f64 * 100.0 * dt)) - e0) / e0).abs())
        .fold(0.0, f64::max);
    assert!(worst < 1e-6, "relative energy error {worst:e}");
}

/// The same time gives the same bytes however it is reached (design §9 item 2): from the start, from
/// the latest step going on, from a checkpoint going back, from a fresh track; and a time between steps
/// too.
#[test]
fn the_same_time_gives_the_same_bytes() {
    let masses = Preset::Eight.setup();
    let dt = step_for(&masses);
    // Times either side of the first checkpoints (4096 steps), one between steps.
    let times = [
        5.0,
        9.0,
        20.0,
        3.3,
        8.0 + dt * 0.37,
        4096.0 * dt,
        8192.0 * dt + dt,
    ];
    let fresh: Vec<Vec<u64>> = times
        .iter()
        .map(|&t| bits(&Track::new(&masses).state_at(t)))
        .collect();
    let mut one = Track::new(&masses);
    for (t, want) in times.iter().zip(&fresh) {
        assert_eq!(&bits(&one.state_at(*t)), want, "t = {t}");
    }
    // Again, in the other order.
    let mut back = Track::new(&masses);
    for (t, want) in times.iter().zip(&fresh).rev() {
        assert_eq!(&bits(&back.state_at(*t)), want, "t = {t} (backwards)");
    }
    // And `Masses::moved` agrees with the track, and has no motion of its own.
    let m = at_time(&masses, 9.0).moved();
    assert!(!m.moving());
    let s = Track::new(&masses).state_at(9.0);
    for (j, mass) in m.list().iter().enumerate() {
        assert_eq!(
            (mass.x.to_bits(), mass.y.to_bits()),
            (s.p[j].0.to_bits(), s.p[j].1.to_bits())
        );
    }
}

/// At time 0 the masses are the start, bit for bit, without a motion; the time is held to 0..=T_MAX.
#[test]
fn at_time_zero_the_masses_are_the_start() {
    for p in Preset::ALL {
        let masses = p.setup();
        assert!(masses.moving(), "{p:?}");
        assert_eq!(masses.moved(), masses.at_rest(), "{p:?}");
        assert_eq!(masses.moved().list(), masses.list(), "{p:?}");
    }
    let held = |t: f64| {
        Motion {
            t,
            ..Motion::default()
        }
        .held()
        .t
    };
    assert_eq!(held(f64::NAN), 0.0);
    assert_eq!(held(-3.0), 0.0);
    assert_eq!(held(f64::INFINITY), 0.0);
    assert_eq!(held(5e9), T_MAX);
    assert_eq!(held(12.5), 12.5);
    let b = Body {
        vx: f64::NAN,
        vy: f64::NEG_INFINITY,
        pinned: true,
    }
    .held();
    assert_eq!((b.vx, b.vy, b.pinned), (0.0, 0.0, true));
    // `with_motion` holds what it is given.
    let m = Preset::Binary.setup().with_motion(Motion {
        t: f64::NAN,
        ..Motion::default()
    });
    assert_eq!(m.motion().t, 0.0);
}

/// A pinned mass stays put, bit for bit, whatever its velocity and the pulls on it; the others still
/// feel its pull.
#[test]
fn a_pinned_mass_stays_put() {
    let planet = Preset::Planet.setup();
    let mut motion = *planet.motion();
    motion.bodies[0].vx = 0.3;
    let masses = planet.with_motion(motion);
    let sun = masses.list()[0];
    let mut track = Track::new(&masses);
    for t in [1.0, 7.5, 40.0] {
        let s = track.state_at(t);
        assert_eq!(
            (s.p[0].0.to_bits(), s.p[0].1.to_bits()),
            (sun.x.to_bits(), sun.y.to_bits())
        );
        assert_eq!(s.v[0], (0.0, 0.0));
    }
    // The planet goes round it: at a quarter period it is above the sun.
    let quarter = track.state_at(Preset::Planet.period().unwrap() / 4.0);
    assert!((quarter.p[1].0 - sun.x).abs() < 1e-3 && quarter.p[1].1 > 0.85);
}

/// A mass accelerates by the field the other masses make at its place: what `Masses::force` gives an
/// orbit there, bit for bit (the same terms in the same order). With a swirl too.
#[test]
fn a_mass_feels_the_field_the_orbits_feel() {
    let list = [
        Mass {
            x: 0.3,
            y: 0.1,
            pull: 0.05,
            swirl: 0.02,
            soft: 0.05,
        },
        Mass {
            x: -0.6,
            y: 0.4,
            pull: -0.03,
            swirl: 0.04,
            soft: 0.02,
        },
        Mass {
            x: -0.2,
            y: -0.7,
            pull: 0.07,
            swirl: -0.01,
            soft: 0.1,
        },
    ];
    for falloff in [Falloff::Plane, Falloff::Space] {
        let masses = Masses::new(list, falloff, 0.0);
        let track = Track::new(&masses);
        let a = track.accel(&track.checkpoints[0].p);
        for j in 0..3 {
            let others = list
                .iter()
                .enumerate()
                .filter(|&(k, _)| k != j)
                .map(|(_, m)| *m);
            let (fx, fy) = Masses::new(others, falloff, 0.0).force(list[j].x, list[j].y);
            assert_eq!(
                (a[j].0.to_bits(), a[j].1.to_bits()),
                (fx.to_bits(), fy.to_bits()),
                "{falloff:?} mass {j}"
            );
        }
    }
}

/// Masses that meet pass through each other (the user, 2026-12-08: "pass through"): two pulls thrown
/// at each other head on come out the other side, every value finite, never merged.
#[test]
fn masses_that_meet_pass_through() {
    for falloff in [Falloff::Plane, Falloff::Space] {
        let mut motion = Motion::default();
        motion.bodies[0] = Body {
            vx: 0.6,
            vy: 0.0,
            pinned: false,
        };
        motion.bodies[1] = Body {
            vx: -0.6,
            vy: 0.0,
            pinned: false,
        };
        let masses = Masses::new(
            [
                Mass {
                    x: -0.5,
                    y: 0.0,
                    ..Mass::NEW
                },
                Mass {
                    x: 0.5,
                    y: 0.0,
                    ..Mass::NEW
                },
            ],
            falloff,
            0.0,
        )
        .with_motion(motion);
        let mut track = Track::new(&masses);
        let mut crossed = false;
        for k in 1..=40 {
            let s = track.state_at(k as f64 * 0.1);
            assert!(
                s.p.iter()
                    .chain(&s.v)
                    .all(|v| v.0.is_finite() && v.1.is_finite()),
                "{falloff:?}"
            );
            crossed |= s.p[0].0 > 0.2 && s.p[1].0 < -0.2;
        }
        assert!(crossed, "{falloff:?}: the masses did not pass through");
    }
}

/// A drag at a time past 0 starts from where the masses are (`rebased`): going on from the new start
/// is going on from the old one, bit for bit when the time is a whole number of steps.
#[test]
fn a_rebased_start_goes_on_as_before() {
    let masses = Preset::Triangle.setup();
    let dt = step_for(&masses);
    let t = 1000.0 * dt;
    let again = rebased(&at_time(&masses, t));
    assert_eq!(again.motion().t, 0.0);
    assert_eq!(step_for(&again), dt);
    let later = Track::new(&masses).state_at(t + 300.0 * dt);
    let from_new = Track::new(&again).state_at(300.0 * dt);
    assert_eq!(bits(&later), bits(&from_new));
}

/// The key tells motions apart (a motion that says anything), and is the standing masses' key without
/// one; `Preset::of` knows a preset's start, and no longer once a setting moves a bit.
#[test]
fn the_key_and_the_preset_follow_the_motion() {
    let eight = Preset::Eight.setup();
    assert_ne!(eight.key(), eight.at_rest().key());
    assert_ne!(at_time(&eight, 1.0).key(), eight.key());
    assert_eq!(
        Masses::new(eight.list().to_vec(), eight.falloff, 0.0).key(),
        eight.at_rest().key()
    );
    for p in Preset::ALL {
        assert_eq!(Preset::of(&p.setup()), Some(p));
        assert_eq!(
            Preset::of(&at_time(&p.setup(), 3.0)),
            Some(p),
            "the time aside"
        );
    }
    let mut list = eight.list().to_vec();
    list[1].pull = f64::from_bits(list[1].pull.to_bits() + 1);
    let nudged = Masses::new(list, eight.falloff, 0.0).with_motion(*eight.motion());
    assert_eq!(Preset::of(&nudged), None);
    assert_eq!(Preset::of(&eight.at_rest()), None);
}

/// ⛔The figure eight at 12.3 is these bytes (`EIGHT_PIN_KEY`): here, and through the self-test on every
/// machine that runs it.
#[test]
fn the_figure_eight_at_its_pin_time_is_these_bytes() {
    let m = at_time(&Preset::Eight.setup(), EIGHT_PIN_T).moved();
    assert_eq!(m.key(), EIGHT_PIN_KEY, "the key is {:#018x}", m.key());
}

/// The motion's bookkeeping: a removed mass's body goes, the rest move down; `is_set` says whether a
/// view file has motion to write.
#[test]
fn the_bodies_follow_the_list() {
    let mut m = Motion::default();
    assert!(!m.is_set(4));
    m.bodies[1] = Body {
        vx: 0.1,
        vy: 0.0,
        pinned: false,
    };
    m.bodies[2] = Body {
        vx: 0.0,
        vy: 0.0,
        pinned: true,
    };
    assert!(m.is_set(2) && !m.is_set(1));
    m.remove(0);
    assert_eq!(m.bodies[0].vx, 0.1);
    assert!(m.bodies[1].pinned);
    assert!(m.bodies[3].is_default());
    assert!(Motion {
        t: 2.0,
        ..Motion::default()
    }
    .is_set(0));
    for p in Preset::ALL {
        assert_eq!(Preset::from_key(p.key()), Some(p));
    }
    assert_eq!(Preset::from_key("comet"), None);
}
