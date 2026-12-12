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

/// Numbers past the fifth are a newer format's fields (design §9's velocities): ignored, not a problem.
#[test]
fn numbers_past_the_fifth_are_ignored() {
    let read = read(fields("mass1=1,2,0.05,0,0.05,9,9,1\n"));
    assert!(read.problems.is_empty() && read.repaired.is_empty());
    assert_eq!(
        read.masses.expect("the mass").list()[0],
        Mass {
            x: 1.0,
            y: 2.0,
            pull: 0.05,
            swirl: 0.0,
            soft: 0.05
        }
    );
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
