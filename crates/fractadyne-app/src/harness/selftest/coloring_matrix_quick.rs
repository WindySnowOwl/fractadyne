//! The self-test group `coloring-matrix-quick` (`--selftest-filter coloring-matrix-quick`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- appearance: the image actually CHANGES when a control changes ----
    // Enforces the "Coloring" block of the manual checklist (steps 48-57, 60-62): every color
    // method and palette must produce a coherent image, and must not produce the SAME image as
    // its neighbors. A method silently falling back to another one looks perfectly fine in a
    // screenshot and is invisible to the goldens, which only ever render one method each.
    // ---- coloring-matrix-quick: every coloring method on the quick views (coloring plan B1) ----
    // `--coloring-matrix --quick` as one check: Mandelbrot, Multibrot 3 and Burning Ship at their
    // overview, one df32 and one floatexp view, every method and variant, each cell's picture,
    // accelerators against the plain render, determinism and supersampling. A red cell its view
    // set lists under [[known]] is understood and does not fail it. Its JSON and summary land in
    // logs/coloring-matrix-<stamp>/ (no contact sheets: they need the window's fonts).
    pub(super) fn group_coloring_matrix_quick(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let saved = self.coloring_matrix_saved();
        let cli = super::super::coloring_matrix::Cli {
            quick: true,
            only: None,
            views: anchored(super::super::coloring_matrix::VIEWS_FILE),
            out: None,
            bless: false,
            done: true,
        };
        let v = self.run_coloring_matrix(None, device, queue, &cli);
        self.coloring_matrix_restore(saved);
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "appearance",
            name: "coloring matrix --quick: no new red cell".into(),
            params: format!("{} (quick views)", super::super::coloring_matrix::VIEWS_FILE),
            result: if v.red.is_empty() {
                format!("{} cells, {} known red, {} n/a", v.cells, v.known, v.not_offered)
            } else {
                format!("{} cells, {} red: {}", v.cells, v.red.len(), v.red.join("; "))
            },
            threshold: "no red cell outside [[known]]",
            pass: v.code == 0,
        });
    }
}
