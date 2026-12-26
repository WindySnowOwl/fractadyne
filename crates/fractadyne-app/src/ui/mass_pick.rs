//! One mass or mirror open at a time (design/command-palette.md §4.8, stage B8). Each mass and each
//! mirror or lens shows one header row: its name, its pin or its sides, its delete button and, while it
//! is folded, a line saying where it is. The one selected shows its rows. A click on its name or its
//! fold arrow selects it, or folds it again; so does a click on its marker in the picture (a press with
//! no drag), which also opens the section and brings the header into view. Its marker is in the accent
//! color, and Delete removes it ([`crate::FractadyneApp::delete_selected`]). The selection is not saved.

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

impl crate::FractadyneApp {
    /// The selected mass, mirror or lens while it can be seen to be selected: its rows open in the
    /// Controls panel, or its marker on a pane.
    pub(crate) fn selection_shown(&self) -> Option<Pick> {
        if !self.fractal.takes_masses() {
            return None;
        }
        let masses = self.masses.as_ref().map_or(0, |m| m.list().len());
        let p = in_range(self.masses_selected, masses, self.optics_now().list().len())?;
        let rows = !self.fullscreen && self.dialogs.right_panel_open && self.perf.layout.masses_rows == Some(p);
        let marker = |julia_pane| match p {
            Pick::Mass(i) => self.mass_marker_in_view(i, julia_pane),
            Pick::Element(i) => self.element_marker_in_view(i, julia_pane),
        };
        (rows || marker(false) || (self.dual && marker(true))).then_some(p)
    }

    /// Delete: remove the selected mass, mirror or lens, as its row's button does. ⛔Only one that shows
    /// as selected ([`Self::selection_shown`]): nothing brings it back, and the selection outlives the
    /// panel and a pan. Nothing while one is dragged, which is held by its number.
    pub(crate) fn delete_selected(&mut self) {
        if self.pointer.mass_drag.is_some() || self.pointer.element_drag.is_some() {
            return;
        }
        let Some(p) = self.selection_shown() else { return };
        match p {
            Pick::Mass(i) => self.remove_mass(i),
            Pick::Element(i) => self.remove_element(i),
        }
        self.masses_selected = after_remove(self.masses_selected, p);
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ui/mass_pick/tests.rs"]
mod tests;
