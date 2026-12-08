//! Outlines from text in a font (coloring plan F4, part 4): every font the app carries draws a word,
//! a space only advances, and what a font cannot draw is refused by name.
use super::*;

fn carried(i: usize) -> LoadedFont {
    load_font(&FontChoice::Builtin(i)).expect("a carried font")
}

/// The horizontal extent of laid-out contours, in font units.
fn width(subs: &[Sub]) -> f64 {
    let xs = subs.iter().flat_map(|s| {
        std::iter::once(s.start[0]).chain(s.pieces.iter().map(|p| match p {
            Piece::Line(e) | Piece::Cubic(_, _, e) => e[0],
        }))
    });
    let (lo, hi) = xs.fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    hi - lo
}

#[test]
fn every_carried_font_draws_a_word() {
    for (i, f) in BUILTIN_FONTS.iter().enumerate() {
        let o = text_outline("Fd", &carried(i)).unwrap_or_else(|e| panic!("{}: {e}", f.name));
        assert!(
            o.segment_count() >= 20,
            "{}: {} segments",
            f.name,
            o.segment_count()
        );
        // In the unit frame, as every outline: centered, the farthest point 1 from the center.
        let far = o
            .segments()
            .iter()
            .flat_map(|s| [s[0].hypot(s[1]), s[2].hypot(s[3])])
            .fold(0.0, f64::max);
        assert!((far - 1.0).abs() < 1e-4, "{}: farthest point {far}", f.name);
        // A point on the outline is on it; the center of the word is not.
        let s = o.segments()[0];
        assert!(o.dist(s[0], s[1]) < 1e-9, "{}", f.name);
    }
}

#[test]
fn every_letter_draws_and_a_space_advances() {
    let f = carried(0);
    // Closed contours: "o" has two (outside and counter), "I" one.
    assert_eq!(glyph_subs("o", &f).unwrap().len(), 2);
    assert!(glyph_subs("I", &f).unwrap().iter().all(|s| s.closed));
    let tight = width(&glyph_subs("II", &f).unwrap());
    let spaced = width(&glyph_subs("I I", &f).unwrap());
    assert!(
        spaced > tight * 1.2,
        "a space widens the text: {spaced} against {tight}"
    );
    // The ends' spaces only move the text: trimmed.
    assert_eq!(
        text_outline("  Fd ", &f).unwrap().text(),
        text_outline("Fd", &f).unwrap().text()
    );
}

#[test]
fn what_a_font_cannot_draw_is_refused_by_name() {
    let f = carried(0);
    assert_eq!(text_outline("", &f).unwrap_err(), "there is no text");
    assert_eq!(text_outline("   ", &f).unwrap_err(), "there is no text");
    let why = text_outline("A\u{4f60}", &f).unwrap_err();
    assert!(
        why.contains("Spline Sans") && why.contains('\u{4f60}'),
        "{why}"
    );
    assert!(text_outline("a\tb", &f)
        .unwrap_err()
        .contains("control character"));
    let long: String = std::iter::repeat_n('x', MAX_TEXT_CHARS + 1).collect();
    assert!(text_outline(&long, &f).unwrap_err().contains("at most 64"));
    assert!(text_outline(&long[..MAX_TEXT_CHARS], &f).is_ok());
}

/// A symbol font draws a typed character through its symbol map (Wingdings' "J", a smiling face),
/// on a machine that has the font (Windows; elsewhere the test has nothing to read and passes).
#[test]
fn a_symbol_font_draws_through_its_symbol_map() {
    let path = PathBuf::from("C:/Windows/Fonts/wingding.ttf");
    if !path.is_file() {
        return;
    }
    let f = load_font(&FontChoice::File(path)).expect("Wingdings reads");
    let o = text_outline("J", &f).unwrap_or_else(|e| panic!("{e}"));
    assert!(o.segment_count() > 20, "{} segments", o.segment_count());
}

#[test]
fn fonts_are_named_by_key_or_file() {
    assert_eq!(FontChoice::parse("routed-gothic"), FontChoice::Builtin(3));
    assert_eq!(FontChoice::parse("spline-sans"), FontChoice::default());
    assert_eq!(
        FontChoice::parse("C:/Windows/Fonts/wingding.ttf"),
        FontChoice::File(PathBuf::from("C:/Windows/Fonts/wingding.ttf"))
    );
    // A file that is not there is refused, not read.
    assert!(load_font(&FontChoice::File(PathBuf::from("no/such/font.ttf"))).is_err());
    assert!(BUILTIN_FONTS
        .iter()
        .all(|f| !f.key.is_empty() && f.key.chars().all(|c| c.is_ascii_lowercase() || c == '-')));
}

#[test]
fn the_name_is_the_text_and_the_font() {
    assert_eq!(
        text_outline_name(" Fd ", "Spline Sans"),
        "\u{201c}Fd\u{201d} (Spline Sans)"
    );
    let (o, name) = text_outline_in("Hi", &FontChoice::parse("share-tech-mono")).unwrap();
    assert_eq!(name, "\u{201c}Hi\u{201d} (Share Tech Mono)");
    assert!(o.segment_count() > 0);
}
