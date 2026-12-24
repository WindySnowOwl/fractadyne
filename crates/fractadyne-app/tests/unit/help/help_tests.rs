use super::*;

/// Checklist step 87, "every Help section renders and is non-empty". The failure it guards is
/// specific and silent: the section list and the bodies used to be a list plus a `match` with
/// a catch-all arm, so a section added to the list and not to the match rendered the ABOUT
/// text under its own heading — wrong content, no error, and only visible to someone who
/// clicked that exact entry and knew what should have been there.
///
/// Readability of the prose stays human; that every entry has its own body does not.
#[test]
fn help_sections_all_render() {
    assert_eq!(
        SECTION_NAMES.len(),
        SECTION_BODIES.len(),
        "a Help section has no body, or a body has no entry in the contents list"
    );
    for (i, n) in SECTION_NAMES.iter().enumerate() {
        assert!(!n.trim().is_empty(), "section {i} has no name");
    }
    // Names are unique — two entries with the same label are indistinguishable in the list.
    let mut sorted: Vec<&str> = SECTION_NAMES.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), SECTION_NAMES.len(), "two Help sections share a name");
    // And no two entries share a BODY, which is the shape the old catch-all produced.
    for i in 0..SECTION_BODIES.len() {
        for j in (i + 1)..SECTION_BODIES.len() {
            assert!(
                !std::ptr::fn_addr_eq(SECTION_BODIES[i], SECTION_BODIES[j]),
                "{:?} and {:?} render the same body",
                SECTION_NAMES[i],
                SECTION_NAMES[j]
            );
        }
    }
    // About is the last entry, which the window relies on when it clamps an out-of-range
    // index — a stale `help_section` from an older session must land somewhere sensible.
    assert_eq!(*SECTION_NAMES.last().unwrap(), "About");
}

/// The Go-to dialog opens Help at the expression reference BY NAME; a rename that missed
/// the constant would silently open Overview instead.
#[test]
fn section_index_finds_every_named_section() {
    let i = section_index(EXPRESSIONS_SECTION);
    assert_eq!(SECTION_NAMES[i], EXPRESSIONS_SECTION);
    assert!(std::ptr::fn_addr_eq(SECTION_BODIES[i], help_expressions as fn(&mut egui::Ui)));
    let i = section_index(OPTIONS_SECTION);
    assert!(std::ptr::fn_addr_eq(SECTION_BODIES[i], help_options as fn(&mut egui::Ui)));
    let i = section_index(ACKNOWLEDGMENTS_SECTION);
    assert!(std::ptr::fn_addr_eq(SECTION_BODIES[i], help_acknowledgments as fn(&mut egui::Ui)));
    assert_eq!(section_index("no such section"), 0, "an unknown name falls back to Overview");
}

/// The coloring page names every coloring method and every inside, each with the picker's own
/// description, and shows all of its text. The page fell two releases behind the app while it had
/// its own list of methods.
#[test]
fn the_coloring_page_describes_every_method_and_inside() {
    use crate::ui::method_list::{inside_description, inside_label, method_description};
    use crate::ColoringLabel;
    let ctx = egui::Context::default();
    // Tall enough for the whole page: a label outside the screen is not painted.
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 20_000.0));
    let mut items = Vec::new();
    for _ in 0..2 {
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, help_options);
            items = crate::harness::text_layout::collect(ctx);
        });
    }
    let shown = |t: &str| items.iter().any(|i| i.text == t);
    for m in crate::ColorMethod::ALL {
        assert!(shown(&m.label()), "{m:?} is not on the page");
        assert!(shown(&method_description(m)), "{m:?} has no description on the page");
    }
    for m in crate::InteriorMode::ALL {
        assert!(shown(&inside_label(m)), "the inside {m:?} is not on the page");
        assert!(shown(&inside_description(m)), "the inside {m:?} has no description on the page");
    }
    let last = items.iter().map(|i| i.rect.max.y).fold(0.0, f32::max);
    assert!(last < screen.max.y, "the page is taller than the test's screen ({last})");
    assert!(items.iter().all(|i| !i.elided), "a text on the page is shortened");
}
