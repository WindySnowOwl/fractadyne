//! One reading of a whole picture that was drawn in tiles.
//!
//! The palette's windows (the escape range, the trap's and the shape's values, the inside's, the
//! layer's) come from histograms the iterate counts, and a reading of them was taken only from a pass
//! over the whole frame. A view settled in tiles has none: its windows were taken from the rough
//! preview its grid began over and held, so the same view settled in different colors from one opening
//! to the next, with the size that preview happened to have (2026-12-25: a mirror over Orbit shape,
//! windows from previews 18 to 127 pixels wide).
//!
//! ⭐**The tiles count what the whole pass would.** They run the same shader over their own pixels, on
//! a sampling grid fixed to the texture, so the counters left to run from a grid's first piece to its
//! last hold exactly what one pass over the frame would have counted. Nothing in the shader changes.

use crate::StatHistRange;

/// A tile's place in its settle grid, for the reading of the whole picture
/// ([`MandelbrotParams::grid_tally`](crate::MandelbrotParams::grid_tally)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridTally {
    /// The grid, never 0 and never used twice for a view: handed back with its reading.
    pub grid: u64,
    /// This piece's place among those the grid has sent, from 0.
    pub piece: u32,
    /// The grid's last piece: the picture is whole once it is drawn.
    pub last: bool,
}

/// What the histograms are binned from, and what the reading is handed back with.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct TallyBins {
    pub norm_sig: u64,
    pub norm_base: f32,
    pub stat_hist: StatHistRange,
}

/// A grid's count so far, in the view's counters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tally {
    pub grid: u64,
    /// The piece it needs next.
    next: u32,
    /// Every piece is in: ready to be read.
    pub whole: bool,
    /// ⚠The first piece's, for every piece: the app moves the bins as readings land, and a grid's
    /// first tiles are drawn while its preview's reading is still on its way.
    pub bins: TallyBins,
}

/// The count after a pass, and whether the pass adds to the counters as they stand (else they are
/// cleared for it). `piece`: the pass's place in its grid, `None` for any other pass, which ends the
/// count. A piece out of turn (an earlier one was never drawn) ends it too: a reading short of a tile
/// would pass for the picture's.
pub(crate) fn tally_step(held: Option<Tally>, piece: Option<GridTally>, bins: TallyBins) -> (Option<Tally>, bool) {
    let Some(p) = piece else { return (None, false) };
    if p.piece == 0 {
        return (Some(Tally { grid: p.grid, next: 1, whole: p.last, bins }), false);
    }
    match held {
        Some(t) if t.grid == p.grid && t.next == p.piece && !t.whole => {
            (Some(Tally { next: t.next + 1, whole: p.last, ..t }), true)
        }
        _ => (None, false),
    }
}

#[cfg(test)]
#[path = "../tests/unit/grid_tally/tests.rs"]
mod tests;
