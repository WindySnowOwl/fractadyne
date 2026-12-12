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
