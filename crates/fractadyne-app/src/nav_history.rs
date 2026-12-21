//! View history: snapshots, undo and redo.

use super::*;

/// A navigation history entry (location only) for undo/redo.
#[derive(Clone)]
pub(crate) struct ViewSnapshot {
    pub(crate) cx: fractadyne_core::BigFloat,
    pub(crate) cy: fractadyne_core::BigFloat,
    pub(crate) upp: fractadyne_core::FloatExp,
    pub(crate) prec: usize,
    /// The view's rotation (design/view-rotation.md): undo turns the picture back too.
    pub(crate) rot: f64,
}

/// Navigation history for undo/redo of view changes (transient).
///
/// The stack arithmetic lives here rather than on the app, so checklist step 21 ("undo steps back
/// through the previous views; redo returns forward") can be pinned without a window or a GPU.
/// The app keeps what needs a viewport: taking a snapshot and applying one.
#[derive(Default)]
pub(crate) struct NavHistory {
    pub(crate) undo: Vec<ViewSnapshot>,
    pub(crate) redo: Vec<ViewSnapshot>,
    pub(crate) was_interacting: bool,
}

impl NavHistory {
    /// Deepest history. Snapshots hold a full-precision center, so an unbounded stack at extreme
    /// depth is a slow memory leak; 256 locations is far more than anyone backs out through.
    pub(crate) const LIMIT: usize = 256;

    /// Record a location, deduped against the top of the stack, and drop the redo branch.
    ///
    /// Deduping matters because this is called on every settle: without it, sitting still would
    /// fill the stack with copies of one view and Backspace would appear to do nothing. Returns
    /// whether the location was actually new.
    pub(crate) fn record(&mut self, snap: ViewSnapshot) -> bool {
        let dup = self
            .undo
            .last()
            .is_some_and(|t| t.upp == snap.upp && t.cx == snap.cx && t.cy == snap.cy && t.rot == snap.rot);
        if dup {
            return false;
        }
        self.undo.push(snap);
        if self.undo.len() > Self::LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }

    /// Step back one location. The CURRENT view is the top of the undo stack, so stepping back
    /// needs two entries and returns the one beneath — with one entry there is nowhere to go.
    pub(crate) fn undo(&mut self) -> Option<ViewSnapshot> {
        if self.undo.len() < 2 {
            return None;
        }
        let cur = self.undo.pop()?;
        self.redo.push(cur);
        self.undo.last().cloned()
    }

    /// Step forward into the branch `undo` set aside.
    pub(crate) fn redo(&mut self) -> Option<ViewSnapshot> {
        let s = self.redo.pop()?;
        self.undo.push(s.clone());
        Some(s)
    }
}

impl FractadyneApp {
    /// Snapshot the current location for navigation history.
    pub(crate) fn snapshot_view(&self) -> ViewSnapshot {
        ViewSnapshot {
            cx: self.viewport.center_x.clone(),
            cy: self.viewport.center_y.clone(),
            upp: self.viewport.units_per_pixel,
            prec: self.viewport.precision,
            rot: self.viewport.rotation,
        }
    }

    /// Restore a navigation snapshot (location only).
    fn apply_snapshot(&mut self, s: &ViewSnapshot) {
        self.viewport.center_x = s.cx.clone();
        self.viewport.center_y = s.cy.clone();
        self.viewport.units_per_pixel = s.upp;
        self.viewport.precision = s.prec;
        self.viewport.rotation = s.rot;
        // Undo/redo restores the center as a fixed value; drop any live expression anchor (the
        // history records the decimal center, not the expression it may have come from).
        self.center_expr = None;
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
    }

    /// Record the current location onto the undo history (deduped vs. the top), and
    /// clear the redo stack. Called when the view settles and after discrete jumps.
    pub(crate) fn record_nav(&mut self) {
        let snap = self.snapshot_view();
        self.nav.record(snap);
        // Every DELIBERATE jump goes through here — click-zoom, box-zoom, a bookmark, Go-to, the
        // minimap, a minibrot solve. The jump tripwire skips the frame after one, so the thing it
        // reports is only ever a move the user did not ask for.
        self.perf.nav_epoch = self.perf.nav_epoch.wrapping_add(1);
    }

    /// ⭐**The view moved further in one frame than anything driving it could account for.**
    /// Always on, and rate-limited to one line per episode: the 2026-09-17 field report was "on
    /// zoom the center seems to sometimes drift or jump", which is not reproducible to order and
    /// which no existing trace would have caught. A glide is bounded — the timestep is clamped to
    /// 100 ms and the rate to the zoom-speed slider, so the most one frame can do is about 0.27
    /// octaves — and every deliberate jump bumps `nav_epoch`. What is left is what we are looking
    /// for, and this prints its own evidence: how far, in what, and what else was happening.
    ///
    /// Depth limit, stated rather than hidden: the center delta comes back through `sub_f64`, so
    /// past ~1e300× it underflows to zero and this reports nothing. That is the safe direction —
    /// silence rather than a false alarm — and the magnification half keeps working at any depth.
    pub(crate) fn track_view_jump(&mut self, view: usize, ctx: &egui::Context) {
        // ⛔**Do not enumerate the gestures that may legitimately move the view — invert it.**
        // The first draft suppressed only `record_nav`, and `minimap_pan` does not call it, so a
        // minimap drag would have reported itself as a mystery jump every frame. A rule that has
        // to list every way a user can move a view is a rule that will miss one. While a pointer
        // button is down the user IS moving it, whichever widget they grabbed, so say nothing.
        if ctx.input(|i| i.pointer.any_down()) {
            self.perf.view_jump_logged[view] = false;
            self.perf.view_prev[view] = None; // resync on release rather than report the whole drag
            return;
        }
        let vp = if view == 1 { &self.julia_viewport } else { &self.viewport };
        let l2 = vp.log2_magnification();
        let (cx, cy) = (vp.center_x.clone(), vp.center_y.clone());
        let upp_l2 = vp.units_per_pixel.log2();
        let nav = self.perf.nav_epoch;
        let prev = self.perf.view_prev[view].take();
        self.perf.view_prev[view] = Some((l2, cx.clone(), cy.clone(), nav));
        let Some((pl2, pcx, pcy, pnav)) = prev else { return };
        if pnav != nav {
            return; // a deliberate navigation landed this frame; it is allowed to jump
        }
        // What a glide could have done: the rate slider times the clamped timestep, plus slack.
        const MAX_GLIDE_OCTAVES: f64 = 0.27;
        let d_oct = (l2 - pl2).abs();
        let prec = fractadyne_core::precision_for_octaves(l2.max(0.0).ceil() as u64) + 32;
        let dx = fractadyne_core::sub_f64(&cx, &pcx, prec);
        let dy = fractadyne_core::sub_f64(&cy, &pcy, prec);
        let dist = (dx * dx + dy * dy).sqrt();
        // Distance in PIXELS of the view it moved in, which is the unit the eye actually judges.
        let px = if dist > 0.0 { (dist.log2() - upp_l2).exp2() } else { 0.0 };
        let big_zoom = d_oct > MAX_GLIDE_OCTAVES * 3.0;
        let big_pan = px.is_finite() && px > 200.0;
        if !big_zoom && !big_pan {
            self.perf.view_jump_logged[view] = false; // quiet again: re-arm the next episode's line
            return;
        }
        if self.perf.view_jump_logged[view] {
            return;
        }
        self.perf.view_jump_logged[view] = true;
        crate::diag::log_line(
            "view",
            &format!(
                "⚠JUMP view {view}: 2^{pl2:.4} → 2^{l2:.4} ({d_oct:.4} octaves) and the center \
                 moved {px:.0} px in one frame — reproject={} tile={} chunk={} building={} \
                 zoom_vel={:.4} interacting_t={:.3} ref_len={}",
                self.perf.prev_real.get(view.min(1)).map(|r| !r).unwrap_or(false),
                self.perf.tile_pending[view],
                self.perf.chunk_pending[view],
                self.recompute_rx[view].is_some(),
                self.pointer.zoom_vel,
                self.pointer.settle_t[view.min(1)],
                self.ref_cache[view].orbit_len,
            ),
        );
    }

    /// A stable identity for the Mandelbrot view on screen — fractal family, Julia mode, zoom, and
    /// the full-precision center. Used by the ambient period readout to tell whether a solved
    /// minibrot period still describes what is displayed: it changes only when the user moves the
    /// view (settling re-renders the same center and zoom, so the readout doesn't flicker), and it
    /// carries the family so a period never bleeds across a fractal or Julia switch.
    pub(crate) fn view_key(&self) -> String {
        format!(
            "{}/{:x}:{}|{}|{}|{}",
            self.fractal.formula_id(),
            self.values_key_now(),
            self.julia_mode as u8,
            fmt_zoom_field(self.viewport.log2_magnification()),
            fractadyne_core::to_decimal_string(&self.viewport.center_x),
            fractadyne_core::to_decimal_string(&self.viewport.center_y),
        )
    }

    /// Step back / forward through visited locations.
    pub(crate) fn undo_view(&mut self) {
        if let Some(prev) = self.nav.undo() {
            self.apply_snapshot(&prev);
            self.nav.was_interacting = false;
        }
    }

    pub(crate) fn redo_view(&mut self) {
        if let Some(s) = self.nav.redo() {
            self.apply_snapshot(&s);
            self.nav.was_interacting = false;
        }
    }

    /// Shared tail of a navigation jump: stop any glide, drop cached references, push history.
    pub(crate) fn finish_nav_jump(&mut self) {
        // A feature jump (minibrot snap/solve) lands on a solved coordinate, not an expression.
        self.center_expr = None;
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
        self.record_nav();
    }
}
