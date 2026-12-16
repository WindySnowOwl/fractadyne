//! Format 12 in a tour: the dual view's Julia pane framed by a keyframe (`julia_view_*`), gliding as the
//! camera does, and the masses' trails (`mass_trails` and how they look, design/masses.md §21),
//! inherited forward, their fade and width gliding.

use super::parse_tour_text;
use crate::mass_motion::{TrailColors, TrailLook};

fn tour(version: u32, body: &str) -> Result<super::Playback, String> {
    parse_tour_text(&format!("format_version = {version}\nname = \"t\"\n{body}"))
}

const LN2: f64 = std::f64::consts::LN_2;

/// The Julia pane's framing exactly the keyframe's in its hold; halfway along a linear glide, its zoom
/// halfway in log space and its turn halfway, its center (unmoved) exactly the keyframe's; inherited by
/// a keyframe that states none.
#[test]
fn the_julia_pane_glides_and_is_inherited() {
    let p = tour(
        12,
        "[[keyframe]]\nt = 0.0\ndual = true\njulia_view_re = \"-0.5\"\njulia_view_im = \"0.25\"\n\
         julia_view_zoom = 2\nhold = 1.0\n\
         [[keyframe]]\nt = 5.0\njulia_view_zoom = 8\njulia_view_rotate = 90\nease = \"linear\"\nhold = 1.0\n\
         [[keyframe]]\nt = 7.0\nzoom = 4\n",
    )
    .expect("a tour that frames the Julia pane parses");
    let start = p
        .sample(0.5)
        .julia_view
        .expect("framed from the first keyframe");
    assert!(
        (start.logmag - LN2).abs() < 1e-12,
        "zoom 2: {}",
        start.logmag
    );
    assert_eq!(start.rotate, 0.0);
    assert_eq!(fractadyne_core::to_f64(&start.cx), -0.5);
    assert_eq!(fractadyne_core::to_f64(&start.cy), 0.25);
    let mid = p.sample(3.0).julia_view.expect("framed on the glide");
    assert!(
        (mid.logmag - 2.0 * LN2).abs() < 1e-9,
        "halfway from 2x to 8x is 4x: {}",
        mid.logmag
    );
    assert!(
        (mid.rotate - 45.0).abs() < 1e-9,
        "halfway to 90 degrees: {}",
        mid.rotate
    );
    assert_eq!(
        (mid.cx.clone(), mid.cy.clone()),
        (start.cx.clone(), start.cy.clone()),
        "an unmoved center is exact"
    );
    let later = p.sample(7.5).julia_view.expect("inherited");
    assert!(
        (later.logmag - 3.0 * LN2).abs() < 1e-12,
        "8x inherited: {}",
        later.logmag
    );
    assert_eq!(later.rotate, 90.0);
    // Framed onto a viewport: four units tall at 1x, so a quarter of that at 4x.
    let mut vp = fractadyne_core::Viewport::new(640.0, 400.0);
    mid.frame(&mut vp);
    assert!(
        (vp.complex_span().1 - 1.0).abs() < 1e-9,
        "4x frames one unit: {:?}",
        vp.complex_span()
    );
    assert!((vp.rotation - 45.0).abs() < 1e-9);
}

/// A tour that never frames the Julia pane leaves it unframed (the renderer's own framing, the window's
/// pane where it is).
#[test]
fn an_unframed_julia_pane_stays_unframed() {
    let p = tour(
        12,
        "[[keyframe]]\nt = 0.0\ndual = true\nhold = 1.0\n[[keyframe]]\nt = 2.0\nzoom = 4\n",
    )
    .expect("parses");
    assert!(p.sample(0.5).julia_view.is_none());
    assert!(p.sample(2.5).julia_view.is_none());
}

/// The framing needs format 12, both parts of a center, and a sane zoom.
#[test]
fn the_julia_pane_framing_is_refused_where_it_cannot_be_played() {
    let old = tour(11, "[[keyframe]]\nt = 0.0\njulia_view_zoom = 2\n")
        .err()
        .unwrap_or_default();
    assert!(old.contains("needs format_version = 12"), "{old}");
    let half = tour(12, "[[keyframe]]\nt = 0.0\njulia_view_re = \"0.1\"\n")
        .err()
        .unwrap_or_default();
    assert!(half.contains("must be given together"), "{half}");
    let far = tour(12, "[[keyframe]]\nt = 0.0\njulia_view_zoom = \"1e-9\"\n")
        .err()
        .unwrap_or_default();
    assert!(far.contains("farther out"), "{far}");
    let bad = tour(12, "[[keyframe]]\nt = 0.0\njulia_view_zoom = \"two\"\n")
        .err()
        .unwrap_or_default();
    assert!(bad.contains("julia_view_zoom"), "{bad}");
}

/// The trails: the look stated, held in the hold; the fade and width halfway along a linear glide, the
/// colors and the comet as the keyframe left them; gone where a keyframe turns them off. Turned on
/// alone, they are the window's: white, unfaded, one point wide, no comet.
#[test]
fn trails_glide_and_are_inherited() {
    let ember = fractadyne_color::preset_by_spec("ember").expect("a palette called ember");
    let p = tour(
        12,
        "[[keyframe]]\nt = 0.0\nmass_trails = true\nmass_trail_colors = \"Ember\"\nmass_trail_width = 2\n\
         mass_trail_comet = true\nhold = 1.0\n\
         [[keyframe]]\nt = 5.0\nmass_trail_fade = 1\nmass_trail_width = 6\nease = \"linear\"\nhold = 1.0\n\
         [[keyframe]]\nt = 7.0\nmass_trails = false\n",
    )
    .expect("a tour with trails parses");
    let start = TrailLook {
        colors: TrailColors::Preset(ember),
        fade: 0.0,
        width: 2.0,
        comet: true,
    };
    assert_eq!(p.sample(0.5).mass_trails, Some(start));
    let mid = p.sample(3.0).mass_trails.expect("on along the glide");
    assert!(
        (mid.fade - 0.5).abs() < 1e-9 && (mid.width - 4.0).abs() < 1e-9,
        "{mid:?}"
    );
    assert_eq!((mid.colors, mid.comet), (start.colors, true));
    assert_eq!(p.sample(7.5).mass_trails, None, "turned off");
    let plain = tour(12, "[[keyframe]]\nt = 0.0\nmass_trails = true\n").expect("parses");
    assert_eq!(plain.sample(0.0).mass_trails, Some(TrailLook::default()));
    let picture = tour(
        12,
        "[[keyframe]]\nt = 0.0\nmass_trails = true\nmass_trail_colors = \"picture\"\n",
    )
    .expect("parses");
    assert_eq!(
        picture.sample(0.0).mass_trails.map(|l| l.colors),
        Some(TrailColors::Picture)
    );
    let off = tour(12, "[[keyframe]]\nt = 0.0\nmass_trail_comet = true\n").expect("parses");
    assert_eq!(
        off.sample(0.0).mass_trails,
        None,
        "a look without mass_trails shows none"
    );
}

/// The trails need format 12, a palette that exists, and a fade and width in their ranges.
#[test]
fn trails_are_refused_where_they_cannot_be_drawn() {
    let refused = |version: u32, line: &str| {
        tour(version, &format!("[[keyframe]]\nt = 0.0\n{line}\n"))
            .err()
            .unwrap_or_default()
    };
    assert!(refused(11, "mass_trails = true").contains("needs format_version = 12"));
    assert!(refused(12, "mass_trail_colors = \"no such palette\"").contains("mass_trail_colors"));
    assert!(refused(12, "mass_trail_fade = 1.5").contains("mass_trail_fade"));
    assert!(refused(12, "mass_trail_width = 20").contains("mass_trail_width"));
    assert!(refused(12, "mass_trail_width = 0.1").contains("mass_trail_width"));
}
