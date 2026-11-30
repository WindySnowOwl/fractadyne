//! The app's own GPU work that is no view's: the thumbnails of the palette browser and the method
//! sheet, drawn a batch at a time (`ui::sheet_fill`), each batch one submission on the views' own
//! queue, so a view's next frame waits behind it.
//!
//! ⭐**Why it is counted.** A view's wall-clock cap (`render::wall_cap_step`) is priced by how long
//! its work takes to come back, which is the one clock that cannot be fooled (design/
//! live-render-robustness.md, 2026-10-12: the RX 6800 XT's GPU timestamps were not to be trusted), and
//! it counts the wait. On 33 of 34 full UI walks on PLUTO's RTX 3070 (2026-11-25 to 2026-11-29; the RX
//! 6800 XT's 30: none), as the palette browser opened over the dual view, both views' caps went to
//! the 4e6 floor or near it. In the two records that cover it their 7.9e6-step passes, 0.04 to
//! 0.06 ms by the GPU's own timer, came back after 0.9 and 1.0 s. On another RTX 3070 the app stopped
//! for 0.65 s there too, just after the browser had sent two sheets of 191 thumbnails, one of them
//! from a 5730x6612 texture (2026-11-29). A sheet was then a single submission. Timed by themselves,
//! those of views held at 7 and 8 times supersampling took the GPU 0.8 to 1.0 s each, on that card
//! and on an RTX 3080 (2026-11-30). In batches none has come back after more than 111 ms in those
//! steps, but how long one takes is still the card's to say, so it still counts.
//!
//! What is known here is only that such work was still unfinished when a view's frame was sent;
//! `render::wall_price` says what that may excuse, which is little: small work that comes back late is
//! also what a collapse of the per-step cost looks like (`render::budget_step`), the shape of both
//! 2026 field losses.

use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Arc;

/// A job back later than this, in ms, is said so in the log.
pub(crate) const LONG_MS: f64 = 250.0;

/// How long after it began a stretch of such work may excuse a view's jobs, in µs: the GPU's watchdog
/// limit. Sheets sent on top of one another for longer than this say nothing about a job's wait.
pub(crate) const STRETCH_US: u64 = 2_000_000;

/// Jobs sent, and what is known of them.
#[derive(Default)]
pub(crate) struct OtherWork {
    sent: u64,
    /// The STRETCH they are in, and when it began: from a job sent with none of them unfinished to
    /// the last one's end. Batches go one at a time, so each is usually a stretch of its own.
    stretch: u64,
    began: u64,
    /// The newest job known to be complete, when that was seen, and how long it took to come back
    /// (both µs, `app_micros`). Jobs complete in the order they were sent.
    done: Arc<[AtomicU64; 3]>,
    /// The longest any job took to come back since [`Self::take_worst_ms`], in µs.
    worst: Arc<AtomicU64>,
    reported: u64,
}

impl OtherWork {
    /// A job has been submitted at `now`. Call what this returns, with the time, once the queue has
    /// finished everything submitted so far (`Queue::on_submitted_work_done`, asked for at once).
    pub(crate) fn send(&mut self, now: u64) -> impl FnOnce(u64) + Send + 'static {
        if self.sent == self.done[0].load(SeqCst) {
            self.stretch += 1;
            self.began = now;
        }
        self.sent += 1;
        let (seq, done, worst) = (self.sent, self.done.clone(), self.worst.clone());
        move |at: u64| {
            let took = at.saturating_sub(now);
            worst.fetch_max(took, SeqCst);
            done[1].store(at, SeqCst);
            done[2].store(took, SeqCst);
            done[0].fetch_max(seq, SeqCst);
        }
    }

    /// The stretch of it that was unfinished when a view's frame was sent at `at`, or 0: none was, or
    /// the stretch had begun over [`STRETCH_US`] before. Everything sent so far was sent before that
    /// frame: ask before anything else is sent. A job is finished when it was SEEN to be, which can
    /// be late, so this errs towards a stretch; `render::wall_price` asks for more than it.
    pub(crate) fn ahead_of(&self, at: u64) -> u64 {
        let unfinished = self.sent > self.done[0].load(SeqCst) || (self.sent > 0 && self.done[1].load(SeqCst) >= at);
        if unfinished && at <= self.began + STRETCH_US { self.stretch } else { 0 }
    }

    /// The longest any job has taken from being sent to being seen complete, in ms, since this was
    /// last asked (the UI test's check that no thumbnails hold the GPU).
    pub(crate) fn take_worst_ms(&self) -> f64 {
        self.worst.swap(0, SeqCst) as f64 / 1000.0
    }

    /// The newest job's milliseconds from being sent to being seen complete, once for each.
    pub(crate) fn finished(&mut self) -> Option<f64> {
        let seq = self.done[0].load(SeqCst);
        (seq > self.reported).then(|| {
            self.reported = seq;
            self.done[2].load(SeqCst) as f64 / 1000.0
        })
    }
}

impl crate::FractadyneApp {
    /// A batch of thumbnails has just been submitted to `queue`, the views' own.
    pub(crate) fn note_other_work(&mut self, queue: &eframe::wgpu::Queue) {
        let finish = self.perf.other_work.send(crate::app_micros());
        queue.on_submitted_work_done(move || finish(crate::app_micros()));
    }

    /// Says in the log that a batch took long to come back ([`LONG_MS`]), every few seconds at most.
    pub(crate) fn report_other_work(&mut self) {
        if let Some(ms) = self.perf.other_work.finished().filter(|&ms| ms >= LONG_MS) {
            if let Some(held) = self.perf.other_work_line.admit(crate::diag::elapsed_ms(), 5_000) {
                let more = if held > 0 { format!(" (+{held} held back)") } else { String::new() };
                crate::diag::log_line("render", &format!("thumbnails came back {ms:.0} ms after they were sent{more}"));
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/other_work/other_work_tests.rs"]
mod other_work_tests;
