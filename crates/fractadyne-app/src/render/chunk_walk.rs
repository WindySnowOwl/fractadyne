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

/// The cost a step-bounded walk's opening pass is sized at, ns per pixel-step: the export's
/// unobserved prior (`STEP_PRIOR_NS`), above the worst the RTX 3080 has shown. ⛔Never a cost learned
/// from an earlier opening pass: its wall over every pixel × its cap UNDERSTATES a step wherever
/// pixels finish inside the cap. Learned so at the 2^704 view (most pixels escape early) it read
/// 0.011 ns, ~20× under, and the next walk opened at 32,768 steps over 3.1M pixels: 2.2 s
/// (2026-10-30).
pub(crate) const STEP_WALK_PRIOR_NS: f64 = 1.5;
/// A step-bounded pass never asks fewer steps of a pixel: a bounded pass count. (On a card measured
/// too slow for it, fewer: [`walk_min_cap`].)
pub(crate) const STEP_WALK_MIN_CAP: u32 = 16;
/// The most a least-cap pass may cost on a card the speed check measured ([`walk_min_cap`]), ms.
pub(crate) const STEP_WALK_FLOOR_MS: f64 = 200.0;

/// ⭐A step-bounded pass's least cap: [`STEP_WALK_MIN_CAP`], unless the card's measured floatexp cost
/// (`card_ms_per_step`, ms a step; 0 = unmeasured) says that many steps over the `charged_px` pixels
/// would take more than [`STEP_WALK_FLOOR_MS`] — then what takes that long, at least 1 (2026-11-10).
/// On Venus (GeForce GT 650M, OpenGL, 1.17e-4 ms a floatexp step) 16 steps over the knee's 524,288
/// pixels charged were 8.4e6 steps against a 4e6 budget, ~1.2 s a pass, and an opening pass over the
/// whole 1971x1470 frame 4.6e7, up to 1,993 ms: the floor, not the budget, sized them. Every other
/// card measured keeps 16 (Eris's floatexp, 1.18e-5, affords 32 over the knee).
pub(crate) fn walk_min_cap(card_ms_per_step: f64, charged_px: u64) -> u32 {
    if !(card_ms_per_step.is_finite() && card_ms_per_step > 0.0) {
        return STEP_WALK_MIN_CAP;
    }
    let affordable = STEP_WALK_FLOOR_MS / (card_ms_per_step * charged_px.max(1) as f64);
    (affordable as u32).clamp(1, STEP_WALK_MIN_CAP)
}
/// …nor more than this: a thin tail is one chain of dependent steps at 2–7 µs a step whatever its
/// pixel count (the export's `STEP_MAX_FOLLOW_CAP`; ~230 ms at the slowest chain measured).
pub(crate) const STEP_WALK_MAX_CAP: u32 = 32_768;
/// A step-bounded walk still running after this many passes is counting wrong (every pass moves a
/// running pixel at least `walk_min_cap` steps, and caps double): it is ended, not left spinning.
pub(crate) const STEP_WALK_MAX_PASSES: u32 = 4_096;

/// The step cap of a step-bounded settled walk's next pass (`WALK_STEPS`). The opening pass
/// (`fresh`) runs every one of `all_px` pixels, sized for `target_ms` at [`STEP_WALK_PRIOR_NS`].
/// Every later pass FOLLOWS the last one priced (`last`: its cap and wall, ms): `cap × target /
/// wall`, at most doubling. The pixels still running ran that whole cap, so following it does at
/// most twice their work, whatever the BLA does (`LiveTwin::walk_steps`, the export's
/// `StepPricer::cap_for`). A wall of 0 is the cheapest pass there is (it completed before a frame's
/// interval was added to it: only a harness that drives frames with no time between them prices
/// one so), so it doubles.
pub(crate) fn walk_step_cap(fresh: bool, all_px: u64, last: (u32, f64), target_ms: f64) -> u32 {
    let (lo, hi) = (f64::from(STEP_WALK_MIN_CAP), f64::from(STEP_WALK_MAX_CAP));
    let target = if target_ms.is_finite() && target_ms > 0.0 { target_ms } else { 1.0 };
    let (cap, wall) = last;
    if !fresh && cap > 0 && wall.is_finite() && wall >= 0.0 {
        let grow = if wall > 0.0 { (target / wall).min(2.0) } else { 2.0 };
        return (f64::from(cap) * grow).clamp(lo, hi) as u32;
    }
    (target * 1.0e6 / STEP_WALK_PRIOR_NS / all_px.max(1) as f64).clamp(lo, hi) as u32
}

/// Fold one counter reading into the walk's running bound (`Perf::chunk_running`). Only a reading
/// of the CURRENT walk (`reading_walk == walk`, nonzero: the pass counted) moves it; within a walk
/// the bound keeps the smallest count at the furthest cursor, whatever order readings land in.
pub(crate) fn walk_running_feed(
    cur: Option<(u64, u32, u32)>,
    walk: u64,
    reading_walk: u64,
    reading_cursor: u32,
    reading_running: u32,
) -> Option<(u64, u32, u32)> {
    if reading_walk == 0 || reading_walk != walk {
        // Not counted, or another walk's: keep the bound only if it is this walk's.
        return cur.filter(|&(w, _, _)| w == walk);
    }
    Some(match cur {
        Some((w, at, n)) if w == walk => (w, at.max(reading_cursor), n.min(reading_running)),
        _ => (walk, reading_cursor, reading_running),
    })
}

/// Re-sends a finished settled walk may spend on its complete reading (`tail_read_retry`). The
/// counter readback arms only when idle, so about every other pass goes out unarmed; one empty tail a
/// frame lands the reading within a few frames. Past this the reading is not coming, and
/// supersampling's own wait gives up too (`ACCUM_DECIDE_WAIT_FRAMES`).
pub(crate) const TAIL_READ_RETRIES: u32 = 30;

/// Does a finished settled walk re-send its EMPTY tail pass this frame (under a fresh probe nonce,
/// as a finished pin does)? Only while its complete reading has not landed — `read_sig` (the last
/// complete reading's signature) is not this frame's `submit_sig` — and not once a supersampling run
/// is under way: its samples are walks of the same view and need no reading of their own.
pub(crate) fn tail_read_retry(
    interacting: bool,
    accumulating: bool,
    read_sig: u64,
    submit_sig: u64,
    retries: u32,
) -> bool {
    !interacting && !accumulating && read_sig != submit_sig && retries < TAIL_READ_RETRIES
}

/// Does restarting the chunk walk CLEAR the band ledger? `prev_*` are the walk being replaced:
/// its `chunk_sig` and its jitter-free `chunk_walk_view`.
///
/// Only a settled restart into ANOTHER VIEW clears it ("its prices describe another walk").
/// - Not during interaction: pinned refreshes of a glide are the same orbit (see the call site).
/// - ⭐Not when only the supersampling JITTER moved: a new sample is the same view at a sub-pixel
///   offset, so the bands are the same orbit's bands. Clearing there made every one of a settle's
///   24 samples re-climb every band from the floor (~90 of ~158 frames a sample at 9.3e78×,
///   2026-10-07).
/// - A walk that never ran (`prev_sig` zeroed — fresh state, or a harness forcing a restart)
///   clears as before: a zero sig says nothing about the view.
pub(crate) fn chunk_restart_clears_ledger(
    prev_sig: WalkSig,
    prev_view: WalkSig,
    sig: WalkSig,
    view: WalkSig,
    interacting: bool,
) -> bool {
    let jitter_only = prev_view == view && prev_sig != WalkSig::NONE;
    prev_sig != sig && !interacting && !jitter_only
}

#[cfg(test)]
#[path = "../../tests/unit/render/chunk_walk/chunk_bands.rs"]
mod chunk_bands;
#[cfg(test)]
#[path = "../../tests/unit/render/chunk_walk/wall_shed.rs"]
mod wall_shed;

/// Reference-length COLLAPSE: the new orbit is short-and-COMPLETE (`!partial` — the rebase
/// machinery is live and pixels run their full budget through it) at under 1/1.5 of the old
/// length. Such an install invalidates the measured cost model wholesale — per-step cost explodes
/// when a 90-sample escaped orbit serves a millions-deep pixel ask (crash-1786506241) — so
/// `install_recompute` derates the budget to at most the bootstrap. Smooth zoom-out re-picks
/// shrink ~×0.85 per install and stay under the margin; a shrinking PARTIAL lowers the pixel
/// clamp (cost scales down with it) and is exempt. Pure so the unit checks below can pin it —
/// the interactive wheel-jump that trips it has no scripted repro.
pub(crate) fn install_collapse(old_len: u32, new_len: u32, new_partial: bool) -> bool {
    old_len > 0 && !new_partial && (new_len as u64) * 3 < (old_len as u64) * 2
}

#[cfg(test)]
#[path = "../../tests/unit/render/chunk_walk/install_derate_tests.rs"]
mod install_derate_tests;

/// Which discontinuity a reference install is (`install_recompute`'s three triggers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DerateTrigger {
    /// A partial orbit replaced by a longer COMPLETE one: the pixel clamp lifts.
    ClampLifted,
    /// A ×1.5 length jump that is not pure partial growth.
    LengthJump,
    /// [`install_collapse`].
    LengthCollapse,
}
