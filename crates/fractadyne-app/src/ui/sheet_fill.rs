//! Which thumbnails of a sheet to draw next, and how many at a time: the palette browser's and the
//! method sheet's (`fractadyne_gpu::atlas::draw_cells` draws them).
//!
//! ⭐**A few at a time, the next only once the last are back, those on screen first.** Drawn whole,
//! a sheet was one job that the app's next frames waited behind. 190 thumbnails of a view held at 7
//! or 8 times supersampling took the GPU 0.8 to 1.0 s on an RTX 3070 and 0.9 s on an RTX 3080, and
//! the app stopped for as long (2026-11-30); in the dual view that is two such jobs. A card half as
//! fast could pass the 2 s after which Windows resets the driver. `draw_cells` now draws the same
//! pictures in under a tenth of that, but how long a batch takes still depends on the card. So a
//! round starts with a small batch ([`FIRST_TEXELS`]), and a batch is only ever doubled after one
//! that came back soon ([`GROW_MS`]).
//!
//! ⭐**Only while the view is what it was** ([`SheetFill::changed`]). A batch is drawn from the view
//! as it is then, not as it was when the round began. As an anti-aliased view refines, a cell can
//! come to cost many times as much, so what the batches had grown to no longer says anything.
//!
//! ⛔**Never smaller than a first batch.** The time is from being sent to being seen complete, so it
//! counts waiting behind the views' own work, which is 0.1 s and more for a heavy view: there, a
//! batch that shrank to one cell would draw one cell each time the view's work let it through. Nor
//! should a smaller batch be much quicker, since its cells read what the others in it read: on an
//! RTX 3070 at 7 times supersampling a cell took about 5 ms where each was drawn whole, and 0.4 ms
//! where 190 were drawn in strips (a small batch was not timed by itself).

//!
//! ⛔**A batch's time is mostly not the batch's.** A batch is seen to be back only as a frame starts,
//! and frames can be slow with the card idle: PLUTO's RTX 3070 draws them in threes, two at once and
//! then one that waits about 100 ms, all through a walk, so there 5 ms of work comes back after 100
//! to 210 ms. So what makes a batch smaller ([`SHRINK_MS`]) is not what says that the card is
//! slow ([`LATE_MS`]).
//!
//! ⛔**And one late batch says little**: it can have waited behind the views. The first version drew
//! only the cells on screen for the rest of a round after one first batch over 80 ms. A settled
//! view starts no more rounds, so on that card every thumbnail past the first 24 kept its old
//! picture (2026-11-30). Now those off the screen are tried again after a rest ([`REST`]),
//! [`MAX_LATE`] times in all.

use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Arc;

/// A round's first batch reads at most this many of the view's texels, but always draws a cell.
pub(crate) const FIRST_TEXELS: u64 = 4_000_000;
/// A batch back sooner than this, in ms, lets the next be twice as large. A batch is only seen to be
/// back once a frame, so this is a little over two frames at 60 Hz.
pub(crate) const GROW_MS: f64 = 40.0;
/// A batch back later than this, in ms, makes the next half as large, but no smaller than a first one.
pub(crate) const SHRINK_MS: f64 = 80.0;
/// A batch no larger than a first one that is back later than this, in ms, means that the card is
/// slow, or busy with the views: only the cells on screen are drawn for [`REST`] times as long as it
/// took. Well over what slow frames alone make of one (210 ms, the module doc).
pub(crate) const LATE_MS: f64 = 300.0;
/// See [`LATE_MS`]. At most about a tenth of the time then goes on the cells off the screen.
pub(crate) const REST: u64 = 10;
/// This many late batches in a row that drew cells off the screen, each no larger than a first one:
/// no more of those cells until a batch comes back soon or a new round begins.
pub(crate) const MAX_LATE: u32 = 4;

/// The drawing of one sheet.
#[derive(Default)]
pub(crate) struct SheetFill {
    /// The round under way, from 1: one drawing of every cell. A cell last drawn in an earlier round
    /// is out of date.
    round: u32,
    /// The round each cell was last drawn in. 0: it holds no picture of its own.
    drawn: Vec<u32>,
    /// How many cells a first batch takes, of the view as it is now, and how many the next may take.
    first: usize,
    batch: usize,
    /// The view has changed since the round began: no batch is larger than a first one.
    changed: bool,
    /// Until when only the cells on screen are drawn, in µs ([`REST`]), and how many batches in a row
    /// that drew others were late ([`MAX_LATE`]).
    rest_until: u64,
    late: u32,
    flight: Option<Flight>,
}

/// A batch that was sent.
struct Flight {
    round: u32,
    cells: usize,
    /// It drew cells that were not on screen.
    others: bool,
    /// The µs it took to come back, 0 until it has.
    took: Arc<AtomicU64>,
}

/// How many cells a first batch takes, each reading `texels` of the view's texels.
fn first_batch(texels: u64) -> usize {
    usize::try_from(FIRST_TEXELS / texels.max(1)).unwrap_or(usize::MAX).max(1)
}

impl SheetFill {
    /// Starts a round of `count` cells, each reading `texels` of the view's texels. `keep`: what
    /// each cell holds is still its own picture, to be shown until it is redrawn (the view or its
    /// coloring changed, but not which palette or method a cell shows).
    pub(crate) fn begin(&mut self, count: usize, texels: u64, keep: bool) {
        self.round += 1;
        if !keep || self.drawn.len() != count {
            self.drawn = vec![0; count];
        }
        self.first = first_batch(texels);
        self.batch = self.first;
        self.changed = false;
        self.rest_until = 0;
        self.late = 0;
    }

    /// What the cells are drawn from has changed since the round began, and the next round is still
    /// to come: a cell now reads `texels`. Call it each frame until then.
    pub(crate) fn changed(&mut self, texels: u64) {
        self.first = first_batch(texels);
        self.changed = true;
    }

    /// Whether a batch was sent that has not been taken in by [`Self::waiting`].
    pub(crate) fn is_out(&self) -> bool {
        self.flight.is_some()
    }

    /// Whether the batch that was sent is still out at `now` (µs, `crate::app_micros`). Once it is
    /// back, its time sizes the next one, unless it was an earlier round's, whose cells may have
    /// cost something else.
    pub(crate) fn waiting(&mut self, now: u64) -> bool {
        let Some(f) = &self.flight else { return false };
        let us = f.took.load(SeqCst);
        if us == 0 {
            return true;
        }
        let (ms, cells, others) = (us as f64 / 1000.0, f.cells, f.others);
        if f.round == self.round {
            if ms < GROW_MS {
                // Twice the batch that was quick, which may have been a part of what was allowed.
                self.batch = self.batch.max(cells.saturating_mul(2));
                self.rest_until = 0;
                self.late = 0;
            } else if ms > SHRINK_MS {
                if ms > LATE_MS && cells <= self.first {
                    self.rest_until = now.saturating_add(us.saturating_mul(REST));
                    self.late += u32::from(others);
                }
                self.batch = (cells / 2).max(self.first);
            }
        }
        self.flight = None;
        false
    }

    fn stale(&self, k: usize) -> bool {
        self.drawn.get(k).is_some_and(|r| *r != self.round)
    }

    /// Whether cell `k` was drawn this round.
    pub(crate) fn current(&self, k: usize) -> bool {
        self.drawn.get(k).is_some_and(|r| *r == self.round)
    }

    /// How long until the cells off the screen are drawn again, in µs: 0 now, `None` not this round
    /// unless a batch comes back soon.
    pub(crate) fn rest(&self, now: u64) -> Option<u64> {
        (self.late < MAX_LATE).then(|| self.rest_until.saturating_sub(now))
    }

    /// Whether any cell of `on_screen` is out of date.
    pub(crate) fn wants(&self, on_screen: &[usize]) -> bool {
        on_screen.iter().any(|k| self.stale(*k))
    }

    /// The cells of the next batch at `now`: the ones of `on_screen` that are out of date, then,
    /// unless they are to wait ([`Self::rest`]), the others. Empty when there is none to draw now.
    pub(crate) fn next(&self, on_screen: &[usize], now: u64) -> Vec<usize> {
        let most = if self.changed { self.first } else { self.batch };
        let mut cells: Vec<usize> = on_screen.iter().copied().filter(|k| self.stale(*k)).take(most).collect();
        if self.rest(now) == Some(0) {
            let room = most - cells.len();
            cells.extend((0..self.drawn.len()).filter(|k| self.stale(*k) && !on_screen.contains(k)).take(room));
        }
        cells
    }

    /// `cells` have just been submitted, at `now`, with `on_screen` on screen. Call what this
    /// returns, with the time, once the queue has finished them (`Queue::on_submitted_work_done`,
    /// asked for at once).
    pub(crate) fn sent(&mut self, cells: &[usize], on_screen: &[usize], now: u64) -> impl FnOnce(u64) + Send + 'static {
        for k in cells {
            if let Some(r) = self.drawn.get_mut(*k) {
                *r = self.round;
            }
        }
        let took = Arc::new(AtomicU64::new(0));
        let others = cells.iter().any(|k| !on_screen.contains(k));
        self.flight = Some(Flight { round: self.round, cells: cells.len(), others, took: took.clone() });
        move |at: u64| took.store(at.saturating_sub(now).max(1), SeqCst)
    }

    /// Whether cell `k` holds its own picture, if an out-of-date one.
    pub(crate) fn shows(&self, k: usize) -> bool {
        self.drawn.get(k).is_some_and(|r| *r > 0)
    }

    /// Whether a batch is out or there are cells left to draw, now or after a rest.
    pub(crate) fn busy(&self, on_screen: &[usize]) -> bool {
        let others = self.late < MAX_LATE && (0..self.drawn.len()).any(|k| self.stale(k));
        self.is_out() || self.wants(on_screen) || others
    }

    /// Asks `ctx` for the frame that has something to do here, if any: the next one, or the one
    /// after the rest.
    pub(crate) fn keep_going(&self, on_screen: &[usize], now: u64, ctx: &egui::Context) {
        if self.is_out() || !self.next(on_screen, now).is_empty() {
            ctx.request_repaint();
        } else if let (true, Some(us)) = (self.busy(on_screen), self.rest(now)) {
            crate::diag::repaint_after(ctx, std::time::Duration::from_micros(us));
        }
    }
}

impl crate::FractadyneApp {
    /// Whether a batch of thumbnails, either window's, is still out: there is one at a time.
    pub(crate) fn thumbnails_out(&mut self, device: &eframe::wgpu::Device) -> bool {
        let fills = || self.palette_browser.fill.iter().chain([&self.method_sheet.fill]);
        if !fills().any(SheetFill::is_out) {
            return false;
        }
        // Hear of one that is back now, not at the end of this frame. This doesn't wait.
        let _ = device.poll(eframe::wgpu::Maintain::Poll);
        let now = crate::app_micros();
        let mut out = false;
        for fill in self.palette_browser.fill.iter_mut().chain([&mut self.method_sheet.fill]) {
            out |= fill.waiting(now);
        }
        out
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ui/sheet_fill/tests.rs"]
mod tests;
