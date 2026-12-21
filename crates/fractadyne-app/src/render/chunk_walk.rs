//! The chunked walk: `bp_chunk_tiling`, the chunk pace, the motion pass steps and resolution ladder, the pin band's license and span, the band costs, the walk's caps and feeds.

use super::*;

/// One AIMD step of the deep-motion resolution scale, from a REAL re-iterate frame's interval.
///
/// Pure so the thresholds can be pinned by test — extracted from `build_params` after an external
/// review pointed out there was no coverage of it at all, and that its two hard-coded bounds encode
/// a 60 Hz assumption. `dt_ms` must already have the deliberate `fps_cap` sleep discounted (see
/// `Perf::cap_sleep_ms`); passing the raw interval is what made a 30 fps cap ratchet this to the
/// floor every session.
///
/// Above 24 ms: cut proportionally toward a ~20 ms interval. Cost goes as res², so scale by
/// `sqrt(target/dt)` — one step, not a hunt. Below 17 ms the frame fit a vsync, so grow gently.
/// Between them, hold: a deadband is what lets it settle instead of oscillating.
///
/// ⚠**Two limits of this signal, both measured on 2026-09-17 and both open** (they bound how
/// well any controller reading the frame INTERVAL can do — see `design/live-zoom-smoothing.md`):
///
/// - The interval is QUANTIZED by vsync: a frame either fits (~17 ms) or misses (~33 ms), so the
///   17..24 ms deadband meant to let this settle is often unreachable and the loop can only find
///   the edge by growing into a miss. A remembered "last miss" ceiling was tried to damp that
///   sawtooth and REJECTED: it cost more sharpness than the late frames were worth, in both the
///   pixel-bound case (0.88 → 0.70 of native) and the case below, where it bought nothing at all.
/// - The interval is not attributable. At a high zoom rate the per-frame cost that is NOT pixels
///   dominates: the same shallow view renders at 17.9 ms at full resolution at 1.0× and costs
///   22–23 ms at a THIRD of the pixels at 4.0× — four times the cost per pixel, with the
///   reference lookahead ruled out by an A/B. Cutting resolution against that cost loses detail
///   and buys nothing, and frames parked in the deadband cannot climb back out.
///
/// The fix for both is the GPU iterate TIMESTAMP, which is unquantized and attributable to
/// pixels; it is the next lever, not a late change to a controller that measures well elsewhere.
pub(crate) fn motion_res_step(cur: f64, dt_ms: f64, floor: f64) -> f64 {
    if dt_ms > 24.0 {
        (cur * (20.0 / dt_ms).sqrt()).max(floor)
    } else if dt_ms < 17.0 {
        (cur + 0.02).min(1.0)
    } else {
        cur
    }
}

#[cfg(test)]
#[path = "../../tests/unit/render/chunk_walk/present_throttle_tests.rs"]
mod present_throttle_tests;

/// The settled repaint beat while the view is not quiescent. Ordinarily 4× the frame EMA held to
/// 250–1000 ms, so a settling view is not redrawn at full rate (the color pass is uncached).
///
/// ⭐⭐**But while a chunk pass is IN FLIGHT the beat must stay UNDER `CHUNK_DRAIN_DT_MS`.** The pass
/// is released only by a QUICK PRESENT (`last_dt_ms < CHUNK_DRAIN_DT_MS` — the proof the queue
/// drained), and a deliberate idle longer than that makes the drain unsatisfiable: every following
/// interval is accumulated as the pass's cost, the ledger sheds at the lethal band on the second
/// frame, and the wall-aware floor — a running MINIMUM — collapses the window and never recovers.
/// 2026-09-11, at a parabolic exact point with beta.97's rescue keeping the GPU idle: `size=2`
/// passes each "costing" ~1 s of pure idle, 243 sheds over ~700 s, the walk crawling at two
/// iterations per release toward a 7.45M-iteration skip. The walk's own comment ("keep repaints
/// coming so the drain frames actually happen") was defeated by this beat three screens later.
/// Under the threshold an idle GPU drains on the next present, while a busy one still blocks the
/// present — so `acc` measures GPU time again, which is the only thing it was ever meant to.
pub(crate) fn walk_repaint_ms(pass_in_flight: bool, frame_ms: f64) -> f64 {
    if pass_in_flight { WALK_REPAINT_MS } else { (frame_ms * 4.0).clamp(250.0, 1000.0) }
}

/// The beat while a pass is in flight: one vsync. Must be below `CHUNK_DRAIN_DT_MS` — pinned by
/// `walk_repaint`, so raising this or lowering the threshold goes red rather than quietly
/// re-creating the crawl.
pub(crate) const WALK_REPAINT_MS: f64 = 16.0;

#[cfg(test)]
#[path = "../../tests/unit/render/chunk_walk/walk_repaint.rs"]
mod walk_repaint;

/// A window's DPI state for one frame: the scale factor and the LOGICAL size egui reports.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct DpiState {
    pub ppp: f32,
    pub logical: [f32; 2],
}

impl DpiState {
    /// Physical pixels — what the swapchain is actually sized to, and the number that grows in
    /// the field report.
    pub fn physical(&self) -> [f32; 2] {
        [self.logical[0] * self.ppp, self.logical[1] * self.ppp]
    }
}
