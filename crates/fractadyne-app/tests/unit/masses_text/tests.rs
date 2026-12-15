use super::*;
use fractadyne_core::masses::SOFT_MIN;

/// The fields of `text`'s `key=value` lines, as a view file's reader hands them over.
fn fields(text: &str) -> impl Fn(&str) -> Option<String> + '_ {
    move |key: &str| {
        text.lines()
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.to_string())
    }
}

fn bits(m: &Mass) -> [u64; 5] {
    [
        m.x.to_bits(),
        m.y.to_bits(),
        m.pull.to_bits(),
        m.swirl.to_bits(),
        m.soft.to_bits(),
    ]
}

/// ⛔Every bit of every setting comes back (design/masses.md §3 rule 6): values with no short decimal,
/// one at the edge of the subnormals, and a negative zero.
#[test]
fn the_lines_read_back_bit_for_bit() {
    let list = [
        Mass {
            x: 0.1 + 0.2,
            y: -1.0 / 3.0,
            pull: 0.05,
            swirl: -0.0,
            soft: 0.05,
        },
        Mass {
            x: 2.2250738585072014e-308,
            y: 1e-300,
            pull: -0.04,
            swirl: 0.030000000000000002,
            soft: 0.2,
        },
        Mass {
            x: -0.7,
            y: 0.45,
            pull: std::f64::consts::PI / 100.0,
            swirl: 1e-17,
            soft: SOFT_MIN,
        },
    ];
    let masses = Masses::new(list, Falloff::Space, 0.0);
    let text = lines(&masses);
    let read = read(fields(&text));
    assert!(
        read.repaired.is_empty() && read.problems.is_empty(),
        "{read:?}"
    );
    let back = read.masses.expect("the masses");
    assert_eq!(back.falloff, Falloff::Space);
    assert_eq!(back.list().len(), 3);
    for (a, b) in masses.list().iter().zip(back.list()) {
        assert_eq!(bits(a), bits(b), "{text}");
    }
}

/// Without masses nothing is written, and a text without mass lines is no masses, whatever its falloff.
#[test]
fn no_masses_is_no_lines_and_no_lines_is_no_masses() {
    assert_eq!(lines(&Masses::default()), "");
    let read = read(fields("masses_falloff=2\n"));
    assert_eq!(read.masses, None);
}

/// 1/r, the default, writes no falloff line, so a view with masses under it says only the masses.
#[test]
fn the_plane_falloff_writes_no_line() {
    let text = lines(&Masses::new([Mass::NEW], Falloff::Plane, 0.0));
    assert_eq!(text, "mass1=0.0,0.8,0.05,0.0,0.05\n");
}

/// The command line's short forms read as `--mass` reads them: no swirl, the new mass's softness.
#[test]
fn three_numbers_read_as_the_command_line_does() {
    let read = read(fields("mass1=0.3,0.1,0.05\nmass2=0.3,0.1,0.05,0.02\n"));
    let m = read.masses.expect("the masses");
    assert_eq!(
        m.list()[0],
        Mass {
            x: 0.3,
            y: 0.1,
            pull: 0.05,
            swirl: 0.0,
            soft: Mass::NEW.soft
        }
    );
    assert_eq!(m.list()[1].swirl, 0.02);
    assert!(read.repaired.is_empty());
}

/// Repaired, not refused: a strength that is not a number is 0, the softness at least the floor, a
/// falloff other than 1 or 2 is 1/r; each said by its key.
#[test]
fn values_the_arithmetic_cannot_take_are_held_and_said() {
    let read = read(fields("mass1=0,0.8,NaN,inf,0.001\nmasses_falloff=3\n"));
    let m = read.masses.expect("the mass");
    assert_eq!(
        m.list()[0],
        Mass {
            x: 0.0,
            y: 0.8,
            pull: 0.0,
            swirl: 0.0,
            soft: SOFT_MIN
        }
    );
    assert_eq!(m.falloff, Falloff::Plane);
    assert_eq!(read.repaired, vec!["mass1", FALLOFF_KEY]);
    assert!(read.problems.is_empty());
}

/// A line that is not numbers, too few of them, or a position that is not a number: that mass is left
/// out and said; the others read.
#[test]
fn a_line_that_does_not_read_is_left_out_and_said() {
    let read = read(fields(
        "mass1=a,b,c\nmass2=0.1,0.2\nmass3=NaN,0,0.05\nmass4=0.5,0.5,0.05\n",
    ));
    assert_eq!(read.problems.len(), 3, "{:?}", read.problems);
    let m = read.masses.expect("the fourth");
    assert_eq!(
        m.list(),
        &[Mass {
            x: 0.5,
            y: 0.5,
            pull: 0.05,
            swirl: 0.0,
            soft: Mass::NEW.soft
        }]
    );
}

/// The sixth to eighth numbers are a mass's start velocity and pin (design §18); numbers past the
/// eighth are a newer format's fields: ignored, not a problem.
#[test]
fn the_velocity_and_pin_read_and_numbers_past_the_eighth_are_ignored() {
    let read = read(fields(
        "mass1=1,2,0.05,0,0.05,0.25,-0.5,1,7,7\nmass2=0,0,0.05,0,0.05,0.1\n",
    ));
    assert!(
        read.problems.is_empty() && read.repaired.is_empty(),
        "{read:?}"
    );
    let m = read.masses.expect("the masses");
    assert_eq!(
        m.list()[0],
        Mass {
            x: 1.0,
            y: 2.0,
            pull: 0.05,
            swirl: 0.0,
            soft: 0.05
        }
    );
    let b = m.motion().bodies;
    assert_eq!((b[0].vx, b[0].vy, b[0].pinned), (0.25, -0.5, true));
    assert_eq!((b[1].vx, b[1].vy, b[1].pinned), (0.1, 0.0, false));
    assert_eq!(m.motion().t, 0.0);
}

/// ⛔A motion comes back bit for bit (design §18: a start a bit apart is another path): every body's
/// velocity and pin, the time; and the masses at that time are the same masses.
#[test]
fn a_motion_reads_back_bit_for_bit() {
    use fractadyne_core::masses::motion::{Preset, T_MAX};
    let eight = Preset::Eight.setup();
    let masses = eight.clone().with_motion(Motion {
        t: 0.1 + 0.2,
        ..*eight.motion()
    });
    let text = lines(&masses);
    assert!(
        text.contains(&format!("{TIME_KEY}=0.30000000000000004")),
        "{text}"
    );
    let back = read_text(&text);
    assert!(
        back.repaired.is_empty() && back.problems.is_empty(),
        "{back:?}"
    );
    let back = back.masses.expect("the masses");
    assert_eq!(back.key(), masses.key());
    assert_eq!(back, masses);
    assert_eq!(back.moved(), masses.moved());
    // A pinned mass's pin, and a planet's pin, come back.
    let planet = Preset::Planet.setup();
    assert_eq!(read_text(&lines(&planet)).masses, Some(planet));
    // Standing masses write no motion; a time past the end is held there and said.
    assert!(!lines(&eight.at_rest()).contains(TIME_KEY));
    assert_eq!(
        lines(&eight.at_rest())
            .lines()
            .next()
            .map(|l| l.matches(',').count()),
        Some(4)
    );
    let held = read_text("mass1=0,0.8,0.05\nmasses_time=5000\n");
    assert_eq!(held.masses.map(|m| m.motion().t), Some(T_MAX));
    assert_eq!(held.repaired, vec![TIME_KEY]);
    let bad = read_text("mass1=0,0.8,0.05,0,0.05,NaN,0,2\n");
    assert_eq!(bad.repaired, vec!["mass1"]);
    let b = bad.masses.expect("the mass").motion().bodies[0];
    assert_eq!((b.vx, b.pinned), (0.0, true));
}

/// A gap in the keys keeps the order of those present.
#[test]
fn a_gap_in_the_keys_keeps_the_order() {
    let read = read(fields("mass3=3,0,0.05\nmass1=1,0,0.05\n"));
    let xs: Vec<f64> = read
        .masses
        .expect("the masses")
        .list()
        .iter()
        .map(|m| m.x)
        .collect();
    assert_eq!(xs, vec![1.0, 3.0]);
}

/// The session's text (`read_text`, as start-up reads it) brings back what `lines` wrote, bit for bit;
/// empty text is none.
#[test]
fn the_session_text_reads_back() {
    let masses = Masses::new(
        [Mass {
            x: 0.1 + 0.2,
            y: -0.7,
            pull: -0.04,
            swirl: 1e-17,
            soft: 0.06000000000000001,
        }],
        Falloff::Space,
        0.0,
    );
    let back = read_text(&lines(&masses)).masses.expect("the masses");
    assert_eq!(back.falloff, Falloff::Space);
    assert_eq!(bits(&back.list()[0]), bits(&masses.list()[0]));
    assert_eq!(read_text("").masses, None);
}

/// The momentum (design/masses.md §17): `masses_momentum=` only when it is not 0, read back bit for
/// bit; a value past 0..=0.95 is held there and said, one that is not a number is 0 and said.
#[test]
fn the_momentum_reads_back_and_is_held() {
    use fractadyne_core::masses::MOMENTUM_MAX;
    let ms = Masses::new([Mass::NEW], Falloff::Plane, 0.123_456_789_012_345_67);
    let text = lines(&ms);
    assert!(
        text.contains(&format!("{MOMENTUM_KEY}={:?}", ms.momentum())),
        "{text}"
    );
    let back = read_text(&text);
    assert_eq!(
        back.masses.as_ref().map(|m| m.momentum().to_bits()),
        Some(ms.momentum().to_bits())
    );
    assert!(
        back.repaired.is_empty() && back.problems.is_empty(),
        "{back:?}"
    );
    let still = Masses::new([Mass::NEW], Falloff::Plane, 0.0);
    assert!(
        !lines(&still).contains(MOMENTUM_KEY),
        "no momentum writes no line"
    );
    assert_eq!(
        read_text(&lines(&still)).masses.map(|m| m.momentum()),
        Some(0.0)
    );
    let held = read_text("mass1=0,0.8,0.05\nmasses_momentum=1.5\n");
    assert_eq!(held.masses.map(|m| m.momentum()), Some(MOMENTUM_MAX));
    assert_eq!(held.repaired, vec![MOMENTUM_KEY]);
    let bad = read_text("mass1=0,0.8,0.05\nmasses_momentum=fast\n");
    assert_eq!(bad.masses.map(|m| m.momentum()), Some(0.0));
    assert_eq!(bad.repaired, vec![MOMENTUM_KEY]);
}

// ---- the mirrors and lenses (design/optics.md step 5) ----

use fractadyne_core::optics::{Element, Optics, Shape, Side, LENGTH_MIN, SOFTNESS_DEFAULT};

fn four_elements() -> Optics {
    Optics::new(
        [
            Element {
                shape: Shape::Line {
                    ax: 0.1 + 0.2,
                    ay: -0.0,
                    bx: -1.0 / 3.0,
                    by: 2.2250738585072014e-308,
                },
                strength: 0.30000000000000004,
                side: Side::Front,
                bounce: 0.30000000000000004,
            },
            Element {
                shape: Shape::Lens {
                    ax: -0.7,
                    ay: -0.6,
                    bx: -0.7,
                    by: 0.6,
                    focal: -1.0 / 7.0,
                },
                strength: 1.0,
                side: Side::Both,
                bounce: 0.0,
            },
            Element {
                shape: Shape::Arc {
                    ax: -0.9,
                    ay: 0.0,
                    bx: 0.45,
                    by: 0.9 * 0.866_025_403_784_438_6,
                    bulge: -0.577_350_269_189_625_8,
                },
                strength: 1e-17,
                side: Side::Back,
                bounce: 0.0,
            },
            Element {
                shape: Shape::Parabola {
                    vx: -1.45,
                    vy: 0.0,
                    fx: -0.95,
                    fy: 1e-300,
                    half: std::f64::consts::PI / 4.0,
                },
                strength: -0.5,
                side: Side::Front,
                bounce: -1.0,
            },
        ],
        0.30000000000000004,
    )
}

/// Every element's every bit comes back, its kind and its side, and the softness, with masses and
/// without: elements alone ride on masses of an empty list.
#[test]
fn the_elements_read_back_bit_for_bit() {
    let o = four_elements();
    for masses in [
        Masses::new([Mass::NEW], Falloff::Space, 0.0).with_optics(o.clone()),
        Masses::default().with_optics(o.clone()),
    ] {
        let text = lines(&masses);
        assert!(
            text.contains("element4=parabola,") && text.contains(",front\n"),
            "{text}"
        );
        let read = read(fields(&text));
        assert!(
            read.repaired.is_empty() && read.problems.is_empty(),
            "{read:?}"
        );
        let back = read.masses.expect("the masses");
        assert_eq!(back.list(), masses.list());
        assert_eq!(back.optics().softness().to_bits(), o.softness().to_bits());
        for (a, b) in o.list().iter().zip(back.optics().list()) {
            assert_eq!(a, b, "{text}");
            assert_eq!(element_text(a), element_text(b));
        }
        // -0.0 kept as written (== would pass a +0.0).
        assert!(
            text.contains("element1=line,0.30000000000000004,-0.0,"),
            "{text}"
        );
    }
    assert_eq!(lines(&Masses::default()), "", "neither: nothing");
}

/// The command line's short forms read as `--element` reads them: no strength is 1, no side both; the
/// kind and side in any case.
#[test]
fn an_element_reads_as_the_command_line_does() {
    let read = read(fields(
        "element1=line,0,0,1,1\nelement2=LENS,0,0,0,1,0.5,0.3,Front\nelement3=arc,0,0,1,0,1,back\n",
    ));
    assert!(
        read.repaired.is_empty() && read.problems.is_empty(),
        "{read:?}"
    );
    let m = read.masses.expect("the elements");
    let l = m.optics().list();
    assert_eq!((l[0].strength, l[0].side), (1.0, Side::Both));
    assert_eq!((l[1].strength, l[1].side), (0.3, Side::Front));
    assert_eq!((l[2].strength, l[2].side), (1.0, Side::Back));
    assert_eq!(m.optics().softness(), SOFTNESS_DEFAULT);
}

/// Repaired, not refused: a focal length below its floor, a strength that is not a number, a
/// softness out of its reach; each said by its key.
#[test]
fn element_values_the_arithmetic_cannot_take_are_held_and_said() {
    let read = read(fields(
        "element1=lens,0,0,0,1,0\nelement2=line,0,0,1,1,NaN\nelements_softness=7\n",
    ));
    let m = read.masses.expect("the elements");
    let l = m.optics().list();
    assert!(matches!(l[0].shape, Shape::Lens { focal, .. } if focal == LENGTH_MIN));
    assert_eq!(l[1].strength, 0.0);
    assert_eq!(m.optics().softness(), 1.0);
    assert_eq!(read.repaired, vec!["element1", "element2", SOFTNESS_KEY]);
    assert!(read.problems.is_empty());
}

/// A kind it does not know, too few numbers, one that is not a number, a place that is not one, two
/// points together: that element is left out and said; the others read.
#[test]
fn an_element_that_does_not_read_is_left_out_and_said() {
    let read = read(fields(
        "element1=spiral,1,2,3,4\nelement2=line,0,0,1\nelement3=line,a,0,1,1\nelement4=line,NaN,0,1,1\n",
    ));
    assert_eq!(read.problems.len(), 4, "{:?}", read.problems);
    assert_eq!(read.masses, None, "nothing read");
    let read = super::read(fields("element1=line,0,0,0,0\nelement2=line,0,0,1,1\n"));
    assert_eq!(read.problems.len(), 1, "{:?}", read.problems);
    assert_eq!(read.masses.expect("the second").optics().list().len(), 1);
}

/// A mirror's bounce (the user, 2026-12-15) after its strength: read back, a lens's refused as a form it
/// does not have, one out of reach held and said.
#[test]
fn a_mirrors_bounce_reads_and_a_lens_has_none() {
    let read = read(fields(
        "element1=line,0,0,1,1,1,2.5
element2=arc,0,0,1,0,1,1,9,front
",
    ));
    let m = read.masses.expect("the elements");
    let l = m.optics().list();
    assert_eq!((l[0].bounce, l[0].side), (2.5, Side::Both));
    assert_eq!(
        (l[1].bounce, l[1].side),
        (fractadyne_core::optics::BOUNCE_MAX, Side::Front)
    );
    assert_eq!(read.repaired, vec!["element2"]);
    assert!(
        element_text(&l[0]).ends_with(",1.0,2.5"),
        "{}",
        element_text(&l[0])
    );
    assert!(
        parse_element("lens,0,0,0,1,0.5,1,2").is_err(),
        "a lens has no bounce"
    );
    assert_eq!(
        parse_element("lens,0,0,0,1,0.5,1").map(|e| e.bounce),
        Ok(0.0)
    );
}
