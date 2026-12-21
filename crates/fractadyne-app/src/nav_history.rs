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
