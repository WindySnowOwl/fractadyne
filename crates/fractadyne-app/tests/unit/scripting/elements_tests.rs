//! Mirrors and lenses in a tour (design/optics.md step 5, format 11): a keyframe's `elements` and
//! `elements_softness`, inherited forward, gliding to the next keyframe's where it has as many of the
//! same kinds and sides; riding on the masses, with or without any.

use super::parse_tour_text;
use fractadyne_core::optics::{Element, Shape, Side};

fn tour(version: u32, body: &str) -> Result<super::Playback, String> {
    parse_tour_text(&format!("format_version = {version}\nname = \"t\"\n{body}"))
}

fn elements(p: &super::Playback, t: f64) -> Vec<Element> {
    p.sample(t)
        .masses
        .map(|m| m.optics().list().to_vec())
        .unwrap_or_default()
}

fn softness(p: &super::Playback, t: f64) -> Option<f64> {
    p.sample(t).masses.map(|m| m.optics().softness())
}

/// A line mirror moved and weakened and a one-way lens's power turned down along a linear glide, the
/// softness with them; exactly the keyframe's in its hold; inherited by a keyframe that states none.
#[test]
fn elements_glide_and_are_inherited() {
    let p = tour(
        11,
        "[[keyframe]]\nt = 0.0\nre = \"-0.75\"\nim = \"0.1\"\nzoom = 4\n\
         elements = [\"line,-1,0.5,0,0.9\", \"lens,-0.7,-0.6,-0.7,0.6,0.5,1,front\"]\nhold = 1.0\n\
         [[keyframe]]\nt = 5.0\n\
         elements = [\"line,-0.6,0.5,0.4,0.9,0.5,2\", \"LENS,-0.7,-0.6,-0.7,0.6,2,1,Front\"]\n\
         elements_softness = 0.5\nease = \"linear\"\nhold = 1.0\n\
         [[keyframe]]\nt = 7.0\nzoom = 8\n",
    )
    .expect("a tour with mirrors and lenses parses");
    let first = elements(&p, 0.5);
    assert_eq!(first.len(), 2);
    assert_eq!(
        first[0],
        Element {
            shape: Shape::Line {
                ax: -1.0,
                ay: 0.5,
                bx: 0.0,
                by: 0.9
            },
            strength: 1.0,
            side: Side::Both,
            bounce: 0.0,
        }
    );
    assert_eq!(first[1].side, Side::Front);
    assert_eq!(softness(&p, 0.5), Some(0.25), "the default softness");
    assert_eq!(
        p.sample(0.5).masses.map(|m| m.list().len()),
        Some(0),
        "elements without masses ride on masses of an empty list"
    );
    // A quarter of the way along the 4 s glide: the places, the strength and the bounce straight, the lens's
    // power (2 to 0.5) straight, so its focal length is 1/1.625.
    let mid = elements(&p, 2.0);
    let Shape::Line { ax, bx, .. } = mid[0].shape else {
        panic!("{mid:?}")
    };
    let Shape::Lens { focal, .. } = mid[1].shape else {
        panic!("{mid:?}")
    };
    for (got, want) in [
        (ax, -0.9),
        (bx, 0.1),
        (mid[0].strength, 0.875),
        (mid[0].bounce, 0.5),
        (focal, 1.0 / 1.625),
        (softness(&p, 2.0).unwrap(), 0.3125),
    ] {
        assert!((got - want).abs() < 1e-12, "{got} against {want}: {mid:?}");
    }
    let at_b = elements(&p, 5.5);
    assert_eq!(
        at_b[0],
        Element {
            shape: Shape::Line {
                ax: -0.6,
                ay: 0.5,
                bx: 0.4,
                by: 0.9
            },
            strength: 0.5,
            side: Side::Both,
            bounce: 2.0,
        },
        "the second hold, exactly its keyframe's"
    );
    assert_eq!(
        at_b[1].shape,
        Shape::Lens {
            ax: -0.7,
            ay: -0.6,
            bx: -0.7,
            by: 0.6,
            focal: 2.0
        }
    );
    assert_eq!(
        elements(&p, 7.0),
        at_b,
        "inherited by a keyframe that states none"
    );
    assert_eq!(softness(&p, 7.0), Some(0.5));
}

/// A different count, another kind or another side steps at the keyframe: the first keyframe's all
/// along the glide, the second's from its arrival.
#[test]
fn elements_that_cannot_glide_step_at_the_keyframe() {
    for second in [
        "elements = [\"line,-0.6,0.5,0.4,0.9\", \"lens,0,0,0,1,0.5\"]",
        "elements = [\"lens,-0.6,0.5,0.4,0.9,0.5\"]",
        "elements = [\"line,-0.6,0.5,0.4,0.9,1,back\"]",
    ] {
        let p = tour(
            11,
            &format!(
                "[[keyframe]]\nt = 0.0\nzoom = 4\nelements = [\"line,-1,0.5,0,0.9\"]\n\
                 [[keyframe]]\nt = 4.0\n{second}\nease = \"linear\"\nhold = 1.0\n"
            ),
        )
        .expect("parses");
        let a = elements(&p, 0.0);
        assert_eq!(elements(&p, 2.0), a, "{second}: held along the glide");
        assert_ne!(elements(&p, 4.5), a, "{second}: changed at the keyframe");
    }
}

/// With masses: both ride together and glide each on its own; `elements = []` keeps the masses,
/// `masses = []` keeps the elements and new masses keep them too; a tour that places neither has none.
#[test]
fn elements_and_masses_ride_together() {
    let p = tour(
        11,
        "[[keyframe]]\nt = 0.0\nzoom = 4\nmasses = [[0.0, 0.8, 0.05]]\n\
         elements = [\"parabola,-1.45,0,-0.95,0,0.9\"]\nhold = 1.0\n\
         [[keyframe]]\nt = 3.0\nmasses = [[0.4, 0.8, 0.05]]\nelements = [\"lens,0,0,0,1,0.5\"]\n\
         ease = \"linear\"\nhold = 1.0\n\
         [[keyframe]]\nt = 5.0\nelements = []\nhold = 1.0\n\
         [[keyframe]]\nt = 7.0\nmasses = []\nelements = [\"line,0,0,1,1\"]\nhold = 1.0\n\
         [[keyframe]]\nt = 9.0\nmasses = [[0.1, 0.8, 0.05]]\nhold = 1.0\n",
    )
    .unwrap();
    let both = p.sample(0.5).masses.expect("both");
    assert_eq!((both.list().len(), both.optics().list().len()), (1, 1));
    // Along the glide the mass moves while the element, another kind, waits for the keyframe.
    let mid = p.sample(2.0).masses.expect("both");
    assert!((mid.list()[0].x - 0.2).abs() < 1e-12, "{mid:?}");
    assert!(matches!(
        mid.optics().list()[0].shape,
        Shape::Parabola { .. }
    ));
    let masses_only = p.sample(5.5).masses.expect("the mass");
    assert_eq!(
        (masses_only.list().len(), masses_only.optics().list().len()),
        (1, 0)
    );
    let elements_only = p.sample(7.5).masses.expect("the line");
    assert_eq!(
        (
            elements_only.list().len(),
            elements_only.optics().list().len()
        ),
        (0, 1)
    );
    let again = p.sample(9.5).masses.expect("the mass and the line");
    assert_eq!((again.list().len(), again.optics().list().len()), (1, 1));
    let plain = tour(
        11,
        "[[keyframe]]\nt = 0.0\nzoom = 2\n[[keyframe]]\nt = 2.0\nzoom = 4\n",
    )
    .unwrap();
    assert_eq!(plain.sample(1.0).masses, None);
}

/// Refused with their keyframe: elements in a format older than 11 (an older build would play the
/// picture without them), more than four, a form that does not read, a value the arithmetic would
/// change, a softness out of 0..=1, and elements on a family that takes none.
#[test]
fn bad_elements_are_refused() {
    let one = "[[keyframe]]\nt = 0.0\nzoom = 4\n";
    let cases = [
        (
            10,
            format!("{one}elements = [\"line,0,0,1,1\"]\n"),
            "format_version = 11",
        ),
        (
            10,
            format!("{one}elements_softness = 0.5\n"),
            "format_version = 11",
        ),
        (
            11,
            format!("{one}elements = [\"line,0,0,1,1\", \"line,0,0,1,1\", \"line,0,0,1,1\", \"line,0,0,1,1\", \"line,0,0,1,1\"]\n"),
            "at most 4",
        ),
        (11, format!("{one}elements = [\"spiral,0,0,1,1\"]\n"), "give line"),
        (11, format!("{one}elements = [\"line,0,0,1\"]\n"), "give line"),
        (11, format!("{one}elements = [\"line,0,x,1,1\"]\n"), "x is not a number"),
        (11, format!("{one}elements = [\"line,0,0,0,0\"]\n"), "more than"),
        (11, format!("{one}elements = [\"line,0,0,1,1,nan\"]\n"), "every number finite"),
        (11, format!("{one}elements = [\"arc,0,0,1,0,50\"]\n"), "a bulge"),
        (11, format!("{one}elements = [\"lens,0,0,0,1,0\"]\n"), "focal length"),
        (
            11,
            format!("{one}elements = [\"line,0,0,1,1\"]\nelements_softness = 2\n"),
            "hard edges",
        ),
        (
            11,
            "[[keyframe]]\nt = 0.0\nzoom = 4\nfractal = \"Tricorn\"\nelements = [\"line,0,0,1,1\"]\n"
                .to_string(),
            "mirrors and lenses apply",
        ),
    ];
    for (version, body, says) in cases {
        match tour(version, &body) {
            Ok(_) => panic!("should be refused:\n{body}"),
            Err(e) => assert!(e.contains(says), "{body}\n=> {e}"),
        }
    }
}
