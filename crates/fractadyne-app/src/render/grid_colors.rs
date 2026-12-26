//! The colors of a view drawn in tiles: decided on the finished picture, not on the preview its grid
//! began over.
//!
//! Every window that colors a view (the escape range, the trap's or the shape's values, the inside's,
//! the layer's) is decided once at rest and then held, so that supersampling cannot move it
//! (`norm_feed_decision`, `trap_window_feed`). A view settled in tiles decided on the coarse frame the
//! grid is armed on, whose size is whatever the budget afforded at that moment: the same view settled
//! in colors of its own at each opening (2026-12-25; a mirror over Orbit shape, 42 to 68 levels apart
//! on average, its windows taken from previews 18 to 127 pixels wide).
//!
//! ⭐A grid's tiles now count into one reading of the whole picture (`fractadyne_gpu::GridTally`), and
//! that reading decides, once: the colors settle with the last tile, on the same windows every time.
//! Only a picture that says more than the one the windows were read from decides again
//! ([`picture_decides`]), and any other reading at rest leaves them as they are.

use super::GridKey;
use crate::FractadyneApp;
use std::sync::atomic::Ordering::SeqCst;

/// Frames a view waits for a finished grid's reading before its supersampling begins without it. The
/// reading lands two or three frames after the last tile is done; begun before it, the average starts
/// over when it lands, and with it perhaps a grid of its next sample.
pub(crate) const GRID_READING_WAIT_FRAMES: u64 = 120;

/// A finished grid's picture, as far as its colors go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GridPicture {
    /// What it is of: the view, the reference, the iterations and all that changes the iterate, and not
    /// how often the view has moved and come back to rest ([`FractadyneApp::grid_picture_key`]).
    pub key: u64,
    /// Its size in pixels.
    pub px: u64,
    /// It is as large as the panel.
    pub full: bool,
}

/// A finished grid whose reading is on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GridDue {
    pub grid: u64,
    pub picture: GridPicture,
    /// The frame that sent the last tile.
    pub since: u64,
}

/// What a reading may do to the windows of the view it is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadingRank {
    /// The windows' own rules.
    Ordinary,
    /// A finished picture's: the windows are taken from it as they are.
    Decides,
    /// A reading at rest after a finished picture has decided: a window that is held stays.
    Decided,
}

/// Whether the finished picture `new` decides the view's windows, read last from `held`: another
/// picture always; the same one again only where it is worth another change of the colors, at twice the
/// pixels or at the panel's own size for the first time. (On a slow card a view settles through several
/// grids, each finer than the last.)
pub(crate) fn picture_decides(held: Option<GridPicture>, new: GridPicture) -> bool {
    match held {
        Some(h) if h.key == new.key => new.px >= h.px.saturating_mul(2) || (new.full && !h.full),
        _ => true,
    }
}

impl FractadyneApp {
    /// [`GridPicture::key`] of the grid `key` in view `vb`.
    pub(crate) fn grid_picture_key(&self, vb: usize, key: &GridKey) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        let (orbit, iter, _moves, _panel, settings) = key;
        (orbit, iter, settings, self.perf.norm_sig_submit[vb]).hash(&mut h);
        h.finish()
    }

    /// The rank of the reading view `vb` drains this frame. `current`: it is of the view on screen.
    /// While the view moves nothing is decided, and what was is forgotten: its windows follow it.
    pub(crate) fn grid_reading_rank(&mut self, vb: usize, current: bool, moving: bool) -> ReadingRank {
        let grid = self.perf.grid_read_sink[vb].swap(0, SeqCst);
        if moving {
            self.forget_grid_colors(vb);
            return ReadingRank::Ordinary;
        }
        if let Some(due) = self.perf.grid_due[vb].filter(|d| grid != 0 && d.grid == grid) {
            self.perf.grid_due[vb] = None;
            if current && picture_decides(self.perf.grid_read[vb], due.picture) {
                self.perf.grid_read[vb] = Some(due.picture);
                if crate::diag::trace_on("accum") {
                    crate::diag::trace(
                        "accum",
                        format!(
                            "grid reading v={vb} f={}: {} px{} decides the colors",
                            self.perf.frame_idx,
                            due.picture.px,
                            if due.picture.full { ", the panel's size," } else { "" }
                        ),
                    );
                }
                return ReadingRank::Decides;
            }
        }
        if self.perf.grid_read[vb].is_some() { ReadingRank::Decided } else { ReadingRank::Ordinary }
    }

    /// View `vb` is another picture from here on, or moving: no grid has decided its colors.
    pub(crate) fn forget_grid_colors(&mut self, vb: usize) {
        self.perf.grid_read[vb] = None;
        self.perf.grid_due[vb] = None;
    }

    /// A finished grid's reading is on its way to view `v`: its colors may still change, so its frames go
    /// on and its supersampling waits.
    pub(crate) fn grid_reading_due(&self, v: usize) -> bool {
        self.perf.grid_due[v].is_some_and(|d| self.perf.frame_idx.saturating_sub(d.since) < GRID_READING_WAIT_FRAMES)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/render/grid_colors/tests.rs"]
mod tests;
