//! The `--uitest` screens of one family: the dual view, the minimap, the pan drag, the turned view and the Misiurewicz dives (`uitest_open_screen`'s arms,
//! lifted out in hygiene stage 7f, HRN-02).

use super::*;

impl crate::FractadyneApp {
    pub(super) fn open_views(&mut self, ctx: &egui::Context, s: Screen) {
        match s {
            // Dual view, first formula. `set_fractal` resets the view to that formula's own
            // default center, which is the state a user is in after picking from the dropdown.
            Screen::DualFormulaA => {
                // The REPORTER'S SETTINGS, not the defaults. This matters: the settle grid arms
                // far more eagerly under an EXPLICIT iteration count ("an explicit count arms
                // whenever the view is settled, converged or not"), and a completed grid is the
                // precondition for a pane that holds instead of redrawing. Auto-iter — the
                // harness default — waits for budget convergence and so may never be sitting in
                // the state the report describes.
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 30_000;
                self.render_cfg.aa = 2;
                self.coloring.normalize_live = true;
                self.coloring.transfer = fractadyne_core::coloring::Transfer::Log;
                self.set_fractal(crate::FractalKind::BurningShip);
                self.set_show_mode(crate::ShowMode::Both);
                // Regression probe (field report 2026-09-01): a bookmark added IN DUAL VIEW must
                // still capture a real thumbnail. The dual path used to return before writing
                // `central_rect_px`, so a dual-since-launch session cropped every thumbnail to a
                // 1x1 chrome pixel. The capture rides this step's ordinary frames; the verdict
                // (file exists, decodes, is not degenerate) and the cleanup happen at finish.
                self.add_bookmark("uitest-thumb-probe");
            }
            // ...and now switch the formula WITHOUT touching the canvas. Nothing else changes:
            // still dual, still settled. This is the reported gesture exactly.
            Screen::DualFormulaB => self.set_fractal(crate::FractalKind::Celtic),
            // Both panes at home at `dual-formula-a`'s iterations and anti-aliasing: the second has
            // passes to run. (`uitest_frame` closes it, on the frame after one ran.)
            Screen::DualCloseMidPass => {
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 30_000;
                self.render_cfg.aa = 2;
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.set_show_mode(crate::ShowMode::Both);
                self.perf.view_gen = [self.perf.frame_idx + 1, self.perf.frame_idx + 1];
            }
            Screen::DualReopen => {
                self.set_show_mode(crate::ShowMode::Both);
                self.perf.view_gen = [self.perf.frame_idx + 1, self.perf.frame_idx + 1];
            }
            // A detailed single view, reached the ordinary way, and left to settle completely —
            // a COMPLETED tile grid is the precondition for the bug.
            Screen::MinimapBase => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Buffalo);
                // ⚠⚠A TILED SETTLE IS THE PRECONDITION, and forcing it took two attempts.
                // The default budget rendered the frame in one cheap dispatch — `tiling=false,
                // geo=None` under FRACTADYNE_TRACE=tile — so no grid existed to go stale and the
                // check passed at meanD 0.0 while proving nothing. Raising the budget under
                // AUTO-iter did not help either: the live cap held the dispatch at gpu_iter=3173,
                // and an auto-budgeted view only arms a grid once its budget has CONVERGED.
                // An EXPLICIT count arms whenever the view is settled, which is the state the
                // report was in. `tiled` below asserts it actually happened.
                // ⚠What arms the grid is the EXPLICIT count, not a large one: `!auto_iter` arms
                // whenever the view is settled. The reporter's 400,000 made the settle so long it
                // could not finish inside the step's cap, so the capture raced it and the check
                // read 2.8, 3.1, 6.6 and 14.6 across runs of one build. 50,000 still tiles (the
                // `tiled` assertion proves it) and settles with room to spare.
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 50_000;
                self.render_cfg.aa = 2;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(-0.139_634_789_365_238, 64),
                    fractadyne_core::BigFloat::from_f64(0.450_279_899_250_188, 64),
                    24.0,
                );
                self.pointer.settle_t = [-1.0e9, -1.0e9]; // settled, not interacting
            }
            // EXACTLY what the minimap's drag does, and nothing else: move the center, cancel the
            // glide. No settle_t, no invalidate — that omission IS the bug under test.
            Screen::MinimapPan => {
                // THE REAL ACTION, not a copy of it: `minimap_pan` is what a drag on the overview
                // map calls. Re-implementing the gesture here would have tested the harness.
                let (cw, _) = self.viewport.complex_span();
                // ⚠The SAME clock `settle_t` is compared against — `ctx.input().time`, seconds
                // since start. A frame counter would read as an interaction that never ends.
                let now = ctx.input(|i| i.time);
                self.minimap_pan(cw * 0.35, 0.0, now);
            }
            // Same viewport, but now say the view was touched, which forces an honest full
            // re-render. Whatever this draws is what the step before it SHOULD have drawn.
            Screen::MinimapPanVerify => {
                self.perf.view_gen = [self.perf.frame_idx + 1, self.perf.frame_idx + 1];
            }
            // The maintainer's settings, but Stripe where the maintainer had Decomposition (orbit
            // statistics: no chunked walk; Decomposition walks since coloring plan B8, and then the
            // settle needs no grid and the step tests nothing), AUTO
            // iterations; 8× AA where the maintainer had 4×. ⚠Auto, as the maintainer's were: an explicit count bounds every
            // dispatch by its own ceiling (`EXPLICIT_STEPS_CEIL`), the held texture's too, and a
            // build with the defect passed under it. ⚠Seahorse valley at the period-2 cusp, not the
            // maintainer's spot: there the auto count settled near 3,300, the budget reached the
            // dispatch ceiling (7.48e10 on the RTX 3080) in the full walk, the 16-sample settle fit
            // one dispatch, the grid stepped aside, and the check had nothing to test. Here the
            // cusp's slow pixels take the count to ~8,100, and at 64 samples a pixel the settle
            // (~1.9e11) stays past the ceiling whatever the budget learned (at 16 it was ~4.6e10).
            // A drag frame takes one sample, so the AA costs the drag nothing. The check asserts the
            // grid at the press.
            // ⚠The grid must STILL be in force at the drag: the held texture's budget is unbounded
            // only while the settled frame exceeds the budget. At 2× AA the budget grew to cover
            // the whole frame, the grid stepped aside, and a build with the defect passed. The
            // maintainer's 4× keeps the settle (16 samples a pixel) far past the explicit ceiling;
            // a drag frame takes one sample, so even the defect's unbounded drag passes stay small.
            // ⚠IN THE DUAL VIEW, as the maintainer's was: a single view's first drag frame is not yet
            // a reprojection (its `interacting` is the frame before's), so it renders, and its
            // finite admission replaces the grid's unbounded `frozen_budget` before any drag frame
            // reads it; the dual view's drag reprojects from its first frame (`nav_and_draw`).
            Screen::PanDragBase => {
                self.set_show_mode(crate::ShowMode::Both);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.render_cfg.auto_iter = true;
                self.render_cfg.max_iter = 20_000;
                self.render_cfg.aa = 8;
                self.coloring.color_method = crate::ColorMethod::Stripe;
                // `palette-aa` left its map fixed (the default is live).
                self.coloring.normalize_live = true;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(-0.75, 64),
                    fractadyne_core::BigFloat::from_f64(0.02, 64),
                    30.0,
                );
                self.pointer.settle_t = [-1.0e9, -1.0e9];
            }
            // A drag across the set's pane (the dual view's left) through egui's input, one event a
            // frame: down, 30 moves left and down (the maintainer's dx -52, dy 138 a frame, scaled),
            // up.
            Screen::PanDrag => {
                use crate::UiPointer::{ViewMove, ViewPress, ViewRelease};
                let at = |k: usize| (0.25 - 0.004 * k as f32, 0.35 + 0.01 * k as f32);
                let mut q = std::collections::VecDeque::new();
                q.push_back(ViewMove(0.25, 0.35));
                q.push_back(ViewPress(0.25, 0.35));
                for k in 1..=30 {
                    let (x, y) = at(k);
                    q.push_back(ViewMove(x, y));
                }
                let (x, y) = at(30);
                q.push_back(ViewRelease(x, y));
                self.harness.uitest_pointer = q;
            }
            // A right-drag box (hygiene stage 8, UI-14) through egui's input, one event a frame:
            // the secondary button down, twelve moves, up. In the single view a fifth of its
            // width; in the dual view three tenths of the set's pane (the left half).
            Screen::RightBoxSingle | Screen::RightBoxDual => {
                use crate::UiPointer::{ViewMove, ViewSecondaryPress, ViewSecondaryRelease};
                let dual = matches!(s, Screen::RightBoxDual);
                self.set_show_mode(if dual { crate::ShowMode::Both } else { crate::ShowMode::Set });
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(-0.75, 64),
                    fractadyne_core::BigFloat::from_f64(0.0, 64),
                    1.0,
                );
                let ((x0, y0), (x1, y1)) = if dual { ((0.15, 0.35), (0.30, 0.55)) } else { ((0.40, 0.40), (0.60, 0.60)) };
                let mut q = std::collections::VecDeque::new();
                q.push_back(ViewMove(x0, y0));
                q.push_back(ViewSecondaryPress(x0, y0));
                for k in 1..=12 {
                    let t = k as f32 / 12.0;
                    q.push_back(ViewMove(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t));
                }
                q.push_back(ViewSecondaryRelease(x1, y1));
                // ⚠Then back where the pan drag left the pointer, so the steps after these start as
                // they did before them: the method sheet previews the cell the pointer rests on, and
                // right-box-dual's end sat on the Stripe cell, so `method-sheet-deep-triangle` read
                // the view as Stripe ("too alike to tell", both walks of the first try).
                q.push_back(ViewMove(0.13, 0.65));
                self.harness.uitest_pointer = q;
            }
            Screen::TurnedLiveBase | Screen::TurnedLive => {
                self.set_show_mode(crate::ShowMode::Set);
                self.set_fractal(crate::FractalKind::Mandelbrot);
                // One sample a pixel, a fixed count, Smooth on the fixed map, no light: the live
                // frame and an export of it then differ only by how each is drawn.
                self.render_cfg.aa = 1;
                self.render_cfg.auto_iter = false;
                self.render_cfg.max_iter = 2_000;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.coloring.normalize_live = false;
                self.effects.light = false;
                self.dialogs.minimap = false;
                self.click_zoom = false;
                self.viewport.set_center_mag(
                    fractadyne_core::BigFloat::from_f64(-0.743_643_887_037_158_7, 64),
                    fractadyne_core::BigFloat::from_f64(0.131_825_904_205_311_9, 64),
                    300.0,
                );
                self.viewport.rotation = if matches!(s, Screen::TurnedLive) { TURNED_DEG } else { 0.0 };
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
            }
            Screen::TurnedDrag => {
                use crate::UiPointer::{ViewMove, ViewPress, ViewRelease};
                let ((x0, y0), (x1, y1)) = TURNED_DRAG;
                let mut q = std::collections::VecDeque::new();
                q.push_back(ViewMove(x0, y0));
                q.push_back(ViewPress(x0, y0));
                for k in 1..=15 {
                    let f = k as f32 / 15.0;
                    q.push_back(ViewMove(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f));
                }
                q.push_back(ViewRelease(x1, y1));
                self.harness.uitest_pointer = q;
            }
            Screen::TurnedClick => {
                use crate::UiPointer::{ViewMove, ViewPress, ViewRelease};
                self.click_zoom = true;
                self.click_zoom_snap = false;
                self.render_cfg.snap_zoom = false;
                self.render_cfg.click_zoom_factor = TURNED_CLICK_FACTOR;
                let (x, y) = TURNED_CLICK;
                self.harness.uitest_pointer = [ViewMove(x, y), ViewPress(x, y), ViewRelease(x, y)].into_iter().collect();
            }
            Screen::TurnedDial | Screen::TurnedDialReset => {
                use crate::UiPointer::{ViewDialMove as M, ViewDialPress as P, ViewDialRelease as R};
                self.dialogs.right_panel_open = true;
                self.dialogs.uitest_navigate_scroll = true;
                self.dialogs.minimap = false;
                let mut q = Vec::new();
                if matches!(s, Screen::TurnedDial) {
                    self.viewport.rotation = 0.0;
                    q.extend([M(0.02, 0.5); 6]);
                    q.extend([P(0.02, 0.5), R(0.02, 0.5)]);
                } else {
                    q.extend([M(0.9, 0.5); 6]);
                    q.extend([P(0.9, 0.5), R(0.9, 0.5), P(0.9, 0.5), R(0.9, 0.5)]);
                }
                self.harness.uitest_pointer = q.into_iter().collect();
                self.harness.uitest_dial_seen = None;
                self.harness.uitest_dial_waits = 0;
            }
            Screen::TurnedCtrlDrag => {
                use crate::UiPointer::{ViewMove, ViewPress, ViewRelease};
                self.harness.uitest_modifiers = egui::Modifiers::COMMAND;
                let ((x0, y0), (x1, y1)) = TURNED_CTRL_DRAG;
                let mut q = std::collections::VecDeque::new();
                q.push_back(ViewMove(x0, y0));
                q.push_back(ViewPress(x0, y0));
                for k in 1..=20 {
                    let f = k as f32 / 20.0;
                    q.push_back(ViewMove(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f));
                }
                q.push_back(ViewRelease(x1, y1));
                self.harness.uitest_pointer = q;
            }
            Screen::MisiDiveA => {
                self.set_show_mode(crate::ShowMode::Set);
                self.dialogs.minimap = false;
                self.render_cfg.auto_iter = true;
                self.viewport.rotation = 0.0;
                self.viewport.set_center_mag(fractadyne_core::BigFloat::from_f64(0.004, 64), fractadyne_core::BigFloat::from_f64(1.003, 64), 64.0);
                self.invalidate_refs();
                self.autopilot.target = crate::autopilot::AutopilotTarget::Misiurewicz;
                if !self.autopilot.active {
                    self.toggle_autopilot(ctx);
                }
            }
            // The dive goes on.
            Screen::MisiDiveB => {}
            Screen::TurnedKeys => {
                use crate::UiPointer::Key;
                self.viewport.rotation = 0.0;
                let (none, shift) = (egui::Modifiers::NONE, egui::Modifiers::SHIFT);
                self.harness.uitest_pointer =
                    [Key(egui::Key::OpenBracket, none), Key(egui::Key::OpenBracket, none), Key(egui::Key::CloseBracket, shift)].into_iter().collect();
            }
            Screen::TurnedMinimap => {
                self.click_zoom = false;
                self.dialogs.minimap = true;
                // Shallow enough that the minimap draws the view's frame (a turned quad), not the
                // deep view's crosshair.
                self.viewport.set_center_mag(fractadyne_core::BigFloat::from_f64(-0.75, 64), fractadyne_core::BigFloat::from_f64(0.1, 64), 4.0);
                self.invalidate_refs();
                self.pointer.settle_t = [-1.0e9, -1.0e9];
            }
            Screen::AutopilotDualTooltip => {
                self.set_fractal(crate::FractalKind::Mandelbrot);
                self.set_show_mode(crate::ShowMode::Both);
                self.reset_view();
                self.render_cfg.auto_iter = true;
                self.dialogs.uitest_autopilot_tooltip = true;
            }
            _ => unreachable!("{s:?} is not one of the views screens"),
        }
    }
}
