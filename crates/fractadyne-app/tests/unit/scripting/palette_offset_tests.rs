//! Color cycling in a tour (user 2026-12-08, the showcase: "would ... color cycling" be
//! interesting): a keyframe's `palette_offset`, palette cycles, unwrapped, interpolated along a
//! glide and put on the coloring wrapped into a mirrored palette's period.

use super::{palette_offset_wrapped, parse_tour_text};

fn tour(version: u32, body: &str) -> Result<super::Playback, String> {
    parse_tour_text(&format!("format_version = {version}\nname = \"t\"\n{body}"))
}

/// Two cycles while the camera stays put: two keyframes at the same place, 0 then 2 over a linear
/// glide. A hold keeps its keyframe's offset; a keyframe that states none inherits it.
#[test]
fn a_glide_cycles_the_colors_and_a_hold_keeps_them() {
    let p = tour(
        6,
        "[[keyframe]]\nt = 0.0\nre = \"-0.75\"\nim = \"0.1\"\nzoom = 4\npalette_offset = 0\nhold = 1.0\n\
         [[keyframe]]\nt = 5.0\npalette_offset = 2\nease = \"linear\"\nhold = 1.0\n\
         [[keyframe]]\nt = 7.0\nzoom = 8\n",
    )
    .expect("a cycling tour parses");
    let at = |t: f64| p.sample(t).palette_offset;
    assert_eq!(at(0.5), Some(0.0), "the first hold");
    // A quarter of the way along the 4 s glide: half a cycle.
    assert!((at(2.0).unwrap() - 0.5).abs() < 1e-9, "{:?}", at(2.0));
    assert!((at(4.0).unwrap() - 1.5).abs() < 1e-9, "{:?}", at(4.0));
    assert_eq!(at(5.5), Some(2.0), "the second hold, unwrapped");
    assert_eq!(
        at(7.0),
        Some(2.0),
        "inherited by a keyframe that states none"
    );
    // The camera did not move while the colors cycled.
    let (a, b) = (p.sample(1.5), p.sample(4.0));
    assert_eq!((a.cx, a.cy, a.logmag), (b.cx, b.cy, b.logmag));
}

/// A tour that states no offset leaves the coloring's alone.
#[test]
fn a_tour_without_an_offset_states_none() {
    let p = tour(
        6,
        "[[keyframe]]\nt = 0.0\nzoom = 2\n[[keyframe]]\nt = 2.0\nzoom = 4\n",
    )
    .unwrap();
    assert_eq!(p.sample(1.0).palette_offset, None);
}

/// Put on the coloring wrapped into [0, 2), keeping the fraction of an offset many cycles long,
/// and running backward as smoothly as forward.
#[test]
fn the_offset_is_put_on_the_coloring_wrapped() {
    assert_eq!(palette_offset_wrapped(0.25), 0.25);
    assert_eq!(
        palette_offset_wrapped(1.25),
        1.25,
        "inside a mirrored palette's period"
    );
    assert_eq!(palette_offset_wrapped(2.25), 0.25);
    assert_eq!(palette_offset_wrapped(-0.25), 1.75);
    assert_eq!(palette_offset_wrapped(900.0 + 0.125), 0.125);
}

/// An offset that is not a number, or more than a thousand cycles, is refused with its keyframe;
/// so is one in a format older than 6, which an older build would play without the cycling.
#[test]
fn a_wild_or_early_offset_is_refused() {
    for v in ["nan", "inf", "1001"] {
        let e = match tour(6, &format!("[[keyframe]]\nt = 0.0\npalette_offset = {v}\n")) {
            Ok(_) => panic!("palette_offset = {v} should be refused"),
            Err(e) => e,
        };
        assert!(e.contains("palette_offset") && e.contains("#1"), "{e}");
    }
    let e = match tour(5, "[[keyframe]]\nt = 0.0\npalette_offset = 1\n") {
        Ok(_) => panic!("format 5 should refuse palette_offset"),
        Err(e) => e,
    };
    assert!(
        e.contains("palette_offset") && e.contains("format_version = 6"),
        "{e}"
    );
}
