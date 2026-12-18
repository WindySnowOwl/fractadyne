//! One mass or mirror open at a time (design/command-palette.md §4.8, stage B8). Each mass and each
//! mirror or lens shows one header row: its name, its pin or its sides, its delete button and, while it
//! is folded, a line saying where it is. The one selected shows its rows. A click on its name or its
//! fold arrow selects it, or folds it again; so does a click on its marker in the picture (a press with
//! no drag), which also opens the section and brings the header into view. The selection is not
//! saved.

/// The mass or the mirror or lens whose rows show.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Pick {
    Mass(usize),
    Element(usize),
}

/// The selection once `removed` is gone: none if it was the one selected, one down if it came after
/// it in the same list.
pub(crate) fn after_remove(sel: Option<Pick>, removed: Pick) -> Option<Pick> {
    match (sel?, removed) {
        (s, r) if s == r => None,
        (Pick::Mass(s), Pick::Mass(r)) if s > r => Some(Pick::Mass(s - 1)),
        (Pick::Element(s), Pick::Element(r)) if s > r => Some(Pick::Element(s - 1)),
        (s, _) => Some(s),
    }
}

/// The selection as it applies to `masses` masses and `elements` elements: none when it names one
/// that is not there (a view opened, a preset chosen).
pub(crate) fn in_range(sel: Option<Pick>, masses: usize, elements: usize) -> Option<Pick> {
    sel.filter(|p| match *p {
        Pick::Mass(i) => i < masses,
        Pick::Element(i) => i < elements,
    })
}

/// A click on `p`'s header: open it, or fold it when it is the one open.
pub(crate) fn toggled(sel: Option<Pick>, p: Pick) -> Option<Pick> {
    (sel != Some(p)).then_some(p)
}

/// A number for a header's line: three decimals at most, the zeros after the last digit left out.
pub(crate) fn short(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s == "-0" { "0".into() } else { s.into() }
}

/// The fold arrow and the name of a header row, both a click to open or fold. Returns whether one
/// was clicked, and the name's response (the reveal's ring and the walk aim at it).
pub(crate) fn fold_head(ui: &mut egui::Ui, open: bool, name: &str) -> (bool, egui::Response) {
    // Square, as a collapsing header's own arrow is.
    let size = egui::Vec2::splat(ui.spacing().icon_width);
    let (_, arrow) = ui.allocate_exact_size(size, egui::Sense::click());
    egui::collapsing_header::paint_default_icon(ui, if open { 1.0 } else { 0.0 }, &arrow);
    let label = ui.add(egui::Label::new(egui::RichText::new(name).strong()).sense(egui::Sense::click()));
    let hover = tr!(masses_fold_hover);
    let arrow = arrow.on_hover_text(&hover);
    let label = label.on_hover_text(&hover);
    if arrow.hovered() || label.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (arrow.clicked() || label.clicked(), label)
}

/// A folded header's line, last in its row: never wrapped, so one that does not fit beside the name
/// and the buttons goes whole to the next line (wrapped, its text ran on under the name).
pub(crate) fn summary_label(ui: &mut egui::Ui, text: String) {
    ui.add(egui::Label::new(egui::RichText::new(text).small().weak()).wrap_mode(egui::TextWrapMode::Extend));
}

#[cfg(test)]
#[path = "../../tests/unit/ui/mass_pick/tests.rs"]
mod tests;
