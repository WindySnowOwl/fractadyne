//! Masses in a tour (design/masses.md §15, format 7): a keyframe's `masses` and `masses_falloff`,
//! inherited forward, gliding to the next keyframe's where it has as many under the same falloff.

use super::parse_tour_text;
use fractadyne_core::masses::{Falloff, Mass};

fn tour(version: u32, body: &str) -> Result<super::Playback, String> {
    parse_tour_text(&format!("format_version = {version}\nname = \"t\"\n{body}"))
}

fn first(p: &super::Playback, t: f64) -> Option<Mass> {
    p.sample(t).masses.map(|m| m.list()[0])
}

/// A mass placed, moved and turned up along a linear glide; held through a hold; inherited by a
/// keyframe that states none.
#[test]
fn a_mass_glides_and_is_inherited() {
    let p = tour(
        7,
        "[[keyframe]]\nt = 0.0\nre = \"-0.75\"\nim = \"0.1\"\nzoom = 4\nmasses = [[0.0, 0.8, 0.05]]\nhold = 1.0\n\
         [[keyframe]]\nt = 5.0\nmasses = [[0.4, 0.8, 0.1, 0.02, 0.06]]\nease = \"linear\"\nhold = 1.0\n\
         [[keyframe]]\nt = 7.0\nzoom = 8\n",
    )
    .expect("a tour with a mass parses");
    assert_eq!(
        first(&p, 0.5),
        Some(Mass {
            x: 0.0,
            y: 0.8,
            pull: 0.05,
            swirl: 0.0,
            soft: Mass::NEW.soft
        }),
        "the first hold"
    );
    // A quarter of the way along the 4 s glide.
    let m = first(&p, 2.0).expect("gliding");
    for (got, want) in [
        (m.x, 0.1),
        (m.y, 0.8),
        (m.pull, 0.0625),
        (m.swirl, 0.005),
        (m.soft, 0.0525),
    ] {
        assert!((got - want).abs() < 1e-12, "{m:?}");
    }
    let at_b = Mass {
        x: 0.4,
        y: 0.8,
        pull: 0.1,
        swirl: 0.02,
        soft: 0.06,
    };
    assert_eq!(
        first(&p, 5.5),
        Some(at_b),
        "the second hold, exactly its keyframe's"
    );
    assert_eq!(
        first(&p, 7.0),
        Some(at_b),
        "inherited by a keyframe that states none"
    );
    assert_eq!(
        p.sample(0.5).masses.map(|m| m.falloff),
        Some(Falloff::Plane)
    );
}

/// Different counts, or another falloff, step at the keyframe: the first keyframe's all along the
/// glide, the second's from its arrival.
#[test]
fn masses_that_cannot_glide_step_at_the_keyframe() {
    for second in [
        "masses = [[0.4, 0.8, 0.1], [-0.5, 0.0, -0.05]]",
        "masses_falloff = 2",
    ] {
        let p = tour(
            7,
            &format!(
                "[[keyframe]]\nt = 0.0\nzoom = 4\nmasses = [[0.0, 0.8, 0.05]]\n\
                 [[keyframe]]\nt = 4.0\n{second}\nease = \"linear\"\nhold = 1.0\n"
            ),
        )
        .expect("parses");
        let a = p.sample(0.0).masses.expect("a");
        assert_eq!(
            p.sample(2.0).masses.as_ref(),
            Some(&a),
            "{second}: held along the glide"
        );
        let b = p.sample(4.5).masses.expect("b");
        assert_ne!(b, a, "{second}: changed at the keyframe");
    }
}

/// `[]` removes them; a tour that never places any has none.
#[test]
fn an_empty_list_removes_them() {
    let p = tour(
        7,
        "[[keyframe]]\nt = 0.0\nzoom = 4\nmasses = [[0.0, 0.8, 0.05]]\nhold = 1.0\n\
         [[keyframe]]\nt = 3.0\nmasses = []\nhold = 1.0\n",
    )
    .unwrap();
    assert!(p.sample(0.5).masses.is_some());
    assert_eq!(p.sample(3.5).masses, None);
    let plain = tour(
        7,
        "[[keyframe]]\nt = 0.0\nzoom = 2\n[[keyframe]]\nt = 2.0\nzoom = 4\n",
    )
    .unwrap();
    assert_eq!(plain.sample(1.0).masses, None);
}

/// Refused with their keyframe: masses in a format older than 7 (an older build would play the
/// plain set), more than four, a wrong count of numbers, one that is not finite, a softness below the
/// floor, a falloff other than 1 or 2, and masses on a family that takes none.
#[test]
fn bad_masses_are_refused() {
    let one = "[[keyframe]]\nt = 0.0\nzoom = 4\n";
    let cases = [
        (
            6,
            format!("{one}masses = [[0.0, 0.8, 0.05]]\n"),
            "format_version = 7",
        ),
        (
            6,
            format!("{one}masses_falloff = 2\n"),
            "format_version = 7",
        ),
        (
            7,
            format!("{one}masses = [[0,0,0.1],[0,0,0.1],[0,0,0.1],[0,0,0.1],[0,0,0.1]]\n"),
            "at most 4",
        ),
        (7, format!("{one}masses = [[0.0, 0.8]]\n"), "not 2 numbers"),
        (
            7,
            format!("{one}masses = [[0.0, 0.8, nan]]\n"),
            "not a finite number",
        ),
        (
            7,
            format!("{one}masses = [[0.0, 0.8, 0.05, 0.0, 0.001]]\n"),
            "below",
        ),
        (7, format!("{one}masses_falloff = 3\n"), "1 for 1/r"),
        (
            7,
            "[[keyframe]]\nt = 0.0\nzoom = 4\nfractal = \"Tricorn\"\nmasses = [[0.0, 0.8, 0.05]]\n"
                .to_string(),
            "not Tricorn",
        ),
        // The momentum (format 8, design/masses.md §17): refused in format 7, and past 0..=0.95.
        (
            7,
            format!("{one}masses = [[0.0, 0.8, 0.05]]\nmasses_momentum = 0.5\n"),
            "format_version = 8",
        ),
        (
            8,
            format!("{one}masses = [[0.0, 0.8, 0.05]]\nmasses_momentum = 1.5\n"),
            "from 0 to",
        ),
    ];
    for (version, body, says) in cases {
        match tour(version, &body) {
            Ok(_) => panic!("should be refused:\n{body}"),
            Err(e) => assert!(e.contains(says), "{body}\n=> {e}"),
        }
    }
}

/// The momentum (format 8, design/masses.md §17) glides as the masses do, and is inherited forward:
/// a keyframe that states masses without it keeps the momentum in force.
#[test]
fn the_momentum_glides_and_is_inherited() {
    let p = tour(
        8,
        "[[keyframe]]\nt = 0.0\nre = \"-0.75\"\nim = \"0.1\"\nzoom = 4\nmasses = [[0.0, 0.8, 0.05]]\nmasses_momentum = 0.2\n\
         [[keyframe]]\nt = 4.0\nmasses_momentum = 0.6\nease = \"linear\"\n\
         [[keyframe]]\nt = 6.0\nmasses = [[0.1, 0.8, 0.05]]\n",
    )
    .expect("a tour with momentum parses");
    let mu = |t: f64| p.sample(t).masses.map(|m| m.momentum());
    assert_eq!(mu(0.0), Some(0.2));
    let half = mu(2.0).expect("masses at t = 2");
    assert!(
        (half - 0.4).abs() < 1e-12,
        "halfway between 0.2 and 0.6: {half}"
    );
    assert_eq!(
        mu(5.9).map(|m| (m * 1e12).round()),
        Some((0.6 * 1e12_f64).round()),
        "kept past its keyframe"
    );
}

/// The masses' motion (format 9, design/masses.md §18): a preset's masses bit for bit, its time
/// gliding between keyframes (linear: a steady speed), the start kept bit for bit along the glide (so
/// the same track serves every frame), and a keyframe that states only a time keeping the velocities
/// and pins in force.
#[test]
fn the_motion_plays_between_keyframes() {
    use fractadyne_core::masses::motion::Preset;
    let p = tour(
        9,
        "[[keyframe]]\nt = 0.0\nre = \"-0.5\"\nim = \"0\"\nzoom = 1\nmasses_preset = \"eight\"\n\
         [[keyframe]]\nt = 10.0\nmasses_time = 20.0\nease = \"linear\"\n\
         [[keyframe]]\nt = 12.0\nmasses_momentum = 0.3\n",
    )
    .expect("a tour with a motion parses");
    let eight = Preset::Eight.setup();
    let at = |t: f64| p.sample(t).masses.expect("masses");
    assert_eq!(
        at(0.0),
        eight,
        "the preset's masses and motion, bit for bit"
    );
    assert_eq!(Preset::of(&at(0.0)), Some(Preset::Eight));
    let mid = at(2.5);
    assert_eq!(mid.motion().t, 5.0, "a quarter of the way to 20");
    assert_eq!(
        mid.at_rest(),
        eight.at_rest(),
        "the start held exactly along the glide"
    );
    assert_eq!(mid.motion().bodies, eight.motion().bodies);
    // The keyframe that states only a momentum keeps the motion in force.
    let later = at(12.5);
    assert_eq!(later.motion().t, 20.0);
    assert_eq!(later.motion().bodies, eight.motion().bodies);
    assert_eq!(later.momentum(), 0.3);
    // Velocities and a pin written out read back.
    let q = tour(
        9,
        "[[keyframe]]\nt = 0.0\nzoom = 4\nmasses = [[-0.5, 0, 0.08, 0, 0.05, 0, 0, 1], [0.4, 0, 0.03, 0, 0.05, 0, 0.25, 0]]\nmasses_time = 3.5\n",
    )
    .expect("parses");
    let m = q.sample(0.0).masses.expect("masses");
    assert!(m.motion().bodies[0].pinned && !m.motion().bodies[1].pinned);
    assert_eq!(m.motion().bodies[1].vy, 0.25);
    assert_eq!(m.motion().t, 3.5);
}

/// The orbits a keyframe asks for (format 10, §20): the steps and the last point glide, the rest is
/// inherited forward until a keyframe changes it, and a tour that says none has the one path as before.
#[test]
fn the_orbits_look_glides_and_is_inherited() {
    let p = tour(
        10,
        "[[keyframe]]\nt = 0.0\nzoom = 4\norbits = true\norbit_re = 0.1\norbit_im = 0.2\n\
         [[keyframe]]\nt = 2.0\norbit_steps = 1\norbit_count = 3\norbit_to = [0.5, 0.6]\norbit_unbent = true\n\
         [[keyframe]]\nt = 4.0\norbit_steps = 201\norbit_to = [0.7, 0.2]\norbit_style = \"dots\"\nease = \"linear\"\n\
         [[keyframe]]\nt = 6.0\norbit_style = \"path\"\norbit_unbent = false\n",
    )
    .expect("a tour with orbits parses");
    let at = |t: f64| p.sample(t).orbit_look;
    assert!(!at(0.0).is_set() && at(0.0).steps == 96.0);
    let half = at(3.0);
    assert_eq!((half.steps, half.count, half.dots, half.unbent), (101.0, 3, false, true));
    let to = half.to.unwrap();
    assert!((to.0 - 0.6).abs() < 1.0e-12 && (to.1 - 0.4).abs() < 1.0e-12);
    let arrived = at(4.0);
    assert_eq!((arrived.steps, arrived.count, arrived.dots, arrived.unbent), (201.0, 3, true, true));
    assert_eq!((at(7.0).dots, at(7.0).unbent, at(7.0).steps), (false, false, 201.0));
}

/// What a keyframe may not say of its orbits, and the format that may say any of it.
#[test]
fn a_bad_orbit_look_is_refused() {
    let one = "[[keyframe]]\nt = 0.0\nzoom = 4\n";
    for (version, line, why) in [
        (9, "orbit_steps = 10", "format_version = 10"),
        (9, "orbit_count = 2", "format_version = 10"),
        (9, "orbit_to = [0.1, 0.2]", "format_version = 10"),
        (9, "orbit_style = \"dots\"", "format_version = 10"),
        (9, "orbit_unbent = true", "format_version = 10"),
        (10, "orbit_steps = 0", "from 1 to 4000"),
        (10, "orbit_steps = 4001", "from 1 to 4000"),
        (10, "orbit_steps = nan", "from 1 to 4000"),
        (10, "orbit_count = 0", "from 1 to 64"),
        (10, "orbit_count = 65", "from 1 to 64"),
        (10, "orbit_to = [0.1, inf]", "finite"),
        (10, "orbit_style = \"lines\"", "\"path\" or \"dots\""),
    ] {
        match tour(version, &format!("{one}{line}\n")) {
            Err(e) => assert!(e.contains(why), "{line}: {e}"),
            Ok(_) => panic!("format {version}: {line} was taken"),
        }
    }
}

/// `mass_markers` (§19 item 4): off until a keyframe turns it on, from there on until one turns it
/// off, changing at the keyframe's time and not along the glide to it.
#[test]
fn the_markers_are_turned_on_and_off_at_keyframes() {
    let p = tour(
        9,
        "[[keyframe]]\nt = 0.0\nzoom = 1\nmasses_preset = \"binary\"\n\
         [[keyframe]]\nt = 2.0\nmass_markers = true\n\
         [[keyframe]]\nt = 4.0\nzoom = 2\n\
         [[keyframe]]\nt = 6.0\nmass_markers = false\n\
         [[keyframe]]\nt = 8.0\nzoom = 1\n",
    )
    .expect("parses");
    let shown = [0.0, 1.9, 2.0, 3.0, 4.5, 5.9, 6.0, 7.0, 9.0].map(|t| p.sample(t).mass_markers);
    assert_eq!(
        shown,
        [false, false, true, true, true, true, false, false, false]
    );
}

/// `mass_grid` (§19 item 5): none until a keyframe states a strength, gliding to the next one's, held
/// through a hold and kept by a keyframe that says nothing of it.
#[test]
fn the_grid_glides_between_keyframes() {
    let p = tour(
        9,
        "[[keyframe]]\nt = 0.0\nzoom = 1\nmasses_preset = \"binary\"\nhold = 2\n\
         [[keyframe]]\nt = 6.0\nmass_grid = 3\nease = \"linear\"\n\
         [[keyframe]]\nt = 8.0\nzoom = 2\n\
         [[keyframe]]\nt = 10.0\nmass_grid = 0\nease = \"linear\"\n",
    )
    .expect("parses");
    let at = [0.0, 2.0, 4.0, 6.0, 7.0, 8.0, 9.0, 10.0, 12.0].map(|t| p.sample(t).mass_grid);
    assert_eq!(at, [0.0, 0.0, 1.5, 3.0, 3.0, 3.0, 1.5, 0.0, 0.0]);
}

/// Refused with their keyframe: the motion's keys in a format older than 9 (an older build would play
/// the masses standing), a time past 0..=1000, an unknown preset, a preset beside `masses`, a pin other
/// than 0 or 1, and six numbers (a velocity needs both parts).
#[test]
fn bad_motions_are_refused() {
    let one = "[[keyframe]]\nt = 0.0\nzoom = 4\n";
    let cases = [
        (
            8,
            format!("{one}masses = [[0.0, 0.8, 0.05]]\nmasses_time = 2\n"),
            "format_version = 9",
        ),
        (
            8,
            format!("{one}masses_preset = \"binary\"\n"),
            "format_version = 9",
        ),
        (
            8,
            format!("{one}mass_markers = true\n"),
            "format_version = 9",
        ),
        (8, format!("{one}mass_grid = 3\n"), "format_version = 9"),
        (9, format!("{one}mass_grid = 11\n"), "from 0 to 10"),
        (9, format!("{one}mass_grid = -1\n"), "from 0 to 10"),
        (
            8,
            format!("{one}masses = [[0.0, 0.8, 0.05, 0, 0.05, 0.1, 0]]\n"),
            "format_version = 9",
        ),
        (
            9,
            format!("{one}masses = [[0.0, 0.8, 0.05]]\nmasses_time = 2000\n"),
            "from 0 to",
        ),
        (
            9,
            format!("{one}masses_preset = \"comet\"\n"),
            "one of binary",
        ),
        (
            9,
            format!("{one}masses_preset = \"binary\"\nmasses = [[0.0, 0.8, 0.05]]\n"),
            "without masses",
        ),
        (
            9,
            format!("{one}masses = [[0.0, 0.8, 0.05, 0, 0.05, 0.1, 0, 2]]\n"),
            "PIN is 1",
        ),
        (
            9,
            format!("{one}masses = [[0.0, 0.8, 0.05, 0, 0.05, 0.1]]\n"),
            "not 6 numbers",
        ),
    ];
    for (version, body, says) in cases {
        match tour(version, &body) {
            Ok(_) => panic!("should be refused:\n{body}"),
            Err(e) => assert!(e.contains(says), "{body}\n=> {e}"),
        }
    }
}
