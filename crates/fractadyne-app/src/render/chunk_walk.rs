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

/// Wall-clock step factor for a settled chunk pass — the fraction of one dispatch budget the
/// NEXT pass may spend, derived from what the LAST pass actually cost in wall time.
///
/// WHY WALL TIME (crash-1787183917/-930, the settled-minibrot kill): the iterate timestamps only
/// arm when nothing is in flight, so a saturated walk starves them — and the readings that do
/// land come from the CHEAP slices of the ask, growing a scalar budget that the hot slices then
/// blow as single ~1 s submissions (the Event-153 band). The cost of `[cur, cur+step)` varies
/// enormously within ONE progression (interior-heavy ranges skip nothing; escaped-early ranges
/// are nearly free), so no single converged number can size every pass. The frame interval after
/// a dispatch IS that pass's wall price — available every frame, unstarveable — and pricing the
/// next pass from it makes the walk self-regulate around the target the way the AIMD motion
/// controller does (`motion_res_step`, same philosophy, same signal).
///
/// Clamped to [1/16, 1]: never grows the pass past the budget's own sizing (growth is the
/// budget's job, on its own evidence), never shrinks below a sixteenth (the 256-iteration step
/// floor is the real lower bound; a pass 16× too hot has the retreat and the pacer behind this).
/// `pass_dt_ms <= 0` (no dispatch measured yet — fresh progression) is 1.0: the opening pass
/// runs at the budget's size, and the first interval reprices from there.
pub(crate) fn chunk_step_factor(pass_dt_ms: f64, target_ms: f64) -> f64 {
    if pass_dt_ms <= 0.0 || !pass_dt_ms.is_finite() || target_ms <= 0.0 {
        return 1.0;
    }
    (target_ms / pass_dt_ms).clamp(1.0 / 16.0, 1.0)
}

#[cfg(test)]
#[path = "../../tests/unit/render/chunk_walk/chunk_pace.rs"]
mod chunk_pace;

/// Nominal steps ONE motion / pinned-refresh chunk pass may spend so its GPU time lands near
/// `target_ms` (`MOTION_PASS_MS`), from the mode's measured `rate_steps_per_ms`
/// (`Perf::motion_rate`). With no measurement yet the opening guess `fallback_steps` (the
/// rate-derived `bootstrap_steps`, ≤ 4e8) applies — never the full budget: a fresh progression's
/// opening pass used to run "at the budget's size", which after a jump or a mode switch is the
/// 400 ms TDR target itself. `tdr_steps` stays the ceiling, so nothing here can size a dispatch
/// the safety controller would not have allowed.
pub(crate) fn motion_pass_steps(
    rate_steps_per_ms: f64,
    target_ms: f64,
    tdr_steps: u64,
    fallback_steps: u64,
) -> u64 {
    motion_pass_steps_fixed(
        rate_steps_per_ms,
        target_ms,
        crate::calibration::pass_fixed_ms(),
        tdr_steps,
        fallback_steps,
    )
}

/// [`motion_pass_steps`] with the per-pass fixed cost explicit (`PASS_FIXED_MS`): the rate is of
/// the VARIABLE part of a pass (`variable_pass_ms`), so only `target_ms` less the fixed part is
/// there to spend on steps. `fixed_ms` 0 is exactly the proportional sizing. Bounded as the rate is:
/// at most three quarters of the target is ever set aside, so a fixed term set too high cannot
/// shrink the pass to nothing, and cannot grow it past the 4× the rate clamp allows.
pub(crate) fn motion_pass_steps_fixed(
    rate_steps_per_ms: f64,
    target_ms: f64,
    fixed_ms: f64,
    tdr_steps: u64,
    fallback_steps: u64,
) -> u64 {
    let steps = if rate_steps_per_ms.is_finite() && rate_steps_per_ms > 0.0 && target_ms > 0.0 {
        (rate_steps_per_ms * variable_pass_ms(target_ms, fixed_ms)).clamp(1.0, u64::MAX as f64) as u64
    } else {
        fallback_steps
    };
    steps.min(tdr_steps).max(1)
}

/// The smooth-iteration count by which fraction `q` of a view's escaped pixels had escaped, from
/// its log₂ escape histogram (`fractadyne_gpu::CTR_ESC_HIST`: bucket `b` = `[2^b, 2^(b+1))`),
/// interpolated log-linearly inside the bucket it falls in. `None` for an empty histogram or a `q`
/// outside `(0, 1]`.
pub(crate) fn escape_quantile(hist: &[u32], q: f64) -> Option<f64> {
    if !(q > 0.0 && q <= 1.0) {
        return None;
    }
    let total: u64 = hist.iter().map(|&c| c as u64).sum();
    if total == 0 {
        return None;
    }
    let want = q * total as f64;
    let mut cum = 0.0;
    for (b, &c) in hist.iter().enumerate() {
        let next = cum + c as f64;
        if c > 0 && next >= want {
            let frac = ((want - cum) / c as f64).clamp(0.0, 1.0);
            return Some((b as f64 + frac).exp2());
        }
        cum = next;
    }
    Some((hist.len() as f64).exp2())
}

/// How far a moving frame's one-pass walk must reach: `hi`, the top of the view's escape range —
/// or, with `q` (`MOTION_NEED_QUANTILE`) below 1 and a histogram in hand, the iteration by which
/// that fraction of the view's last complete walk had escaped, never above `hi`. `q` >= 1, no
/// histogram, or no range: `hi`, exactly the shipped sizing.
pub(crate) fn motion_need(hi: f64, hist: Option<&[u32]>, q: f64) -> f64 {
    if !(q < 1.0) || !(hi > 0.0) {
        return hi;
    }
    match hist.and_then(|h| escape_quantile(h, q)) {
        Some(x) => x.min(hi),
        None => hi,
    }
}

/// The part of a pass's `ms` that scales with its steps: `ms` less the per-pass fixed cost, never
/// less than a quarter of `ms` (§5.2's clamp: a fixed term can at most quadruple a rate). A
/// non-positive or non-finite `fixed_ms` is no fixed term.
pub(crate) fn variable_pass_ms(ms: f64, fixed_ms: f64) -> f64 {
    if !(fixed_ms > 0.0) || !fixed_ms.is_finite() {
        return ms;
    }
    (ms - fixed_ms).max(ms * 0.25)
}

/// How many `MOTION_PASS_MS` passes a refresh may take: the held frame must not magnify past
/// `held_max_oct` at the observed `oct_per_s`, and the refresh must land within `refresh_max_s`
/// regardless (a slow zoom would otherwise be allowed multi-second pins). This is the zoom-rate
/// awareness of the refresh sizing: 4.0× (2.67 oct/s) gets 11 passes at 60 Hz, 1.0× and below
/// get the 15 the time cap allows. Bounded by `PIN_MAX_FRAMES` like every pin.
pub(crate) fn refresh_passes_allowed(
    oct_per_s: f64,
    held_max_oct: f64,
    refresh_max_s: f64,
    frame_s: f64,
) -> u32 {
    let frame_s = if frame_s.is_finite() && frame_s > 0.0 { frame_s } else { 1.0 / 60.0 };
    let secs = if oct_per_s.is_finite() && oct_per_s > 1e-6 {
        (held_max_oct / oct_per_s).min(refresh_max_s)
    } else {
        refresh_max_s
    };
    ((secs / frame_s).floor() as u32).clamp(1, crate::tunables::PIN_MAX_FRAMES as u32)
}

/// Linear resolution scale at which a refresh of `ask` iterations over `panel_px` pixels fits in
/// `passes` passes of `pass_steps` nominal steps — 1.0 when it already fits, else the square root
/// of the shortfall (cost ∝ res²), never below the user's `floor` (`min_motion_res`). Resolution
/// is the actuator a fast zoom spends: the ask is untouched (the device-loss lesson — capping the
/// iteration count starves deep views), the pass length is fixed by `MOTION_PASS_MS`, and the
/// pass COUNT is fixed by the zoom rate, so pixels are what is left.
pub(crate) fn refresh_res_cap(
    pass_steps: u64,
    passes: u32,
    ask: u32,
    panel_px: u64,
    floor: f64,
) -> f64 {
    // No pass budget or no pass count is "no opinion", not "no pixels": the caller's other
    // controllers keep their scale.
    if pass_steps == 0 || passes == 0 {
        return 1.0;
    }
    let have = pass_steps as f64 * passes as f64;
    let want = panel_px.max(1) as f64 * ask.max(1) as f64;
    let floor = if floor.is_finite() { floor.clamp(0.0, 1.0) } else { 0.0 };
    if have >= want {
        1.0
    } else {
        (have / want).sqrt().max(floor).min(1.0)
    }
}

/// Smallest linear scale [`visible_res_step`] will fall to. Below this the preview is too coarse to
/// steer by, and a frame that still cannot reach its first escape here is one the hold must cover.
pub(crate) const VISIBLE_RES_MIN: f64 = 0.10;

/// Largest linear resolution at which a MOVING frame can still walk far enough for this view's
/// first pixel to escape: `sqrt(pass_steps / (panel_px · first_escape))`, since a pass covers
/// `pass_steps / pixels` iterations and cost is proportional to pixels. `1.0` = no opinion.
///
/// ⭐⭐**FED BY ITERATIONS, NEVER BY FRAME TIME.** Every other resolution control in this file is
/// timed, and none can tell a frame that finished from one that committed no pixel — because the
/// blank one is the FASTER of the two, so they read it as headroom and sharpen, and the next frame
/// is even less able to finish. See `Perf::visible_res` for the dive this was measured on.
///
/// ⚠**Computed ABSOLUTELY, never as a feedback step.** The first version multiplied the scale in
/// force by `sqrt(walked / first_escape)` every pass. That is a control loop whose actuator has an
/// unmodelled slew limit — `budget_step` may only double per pass — so the cap ran down faster than
/// the step could answer and wound up on its floor: measured at 2^800, 146×110 for 1760 consecutive
/// frames while the step sat at 833. An absolute target cannot wind up. It simply holds the same
/// value while the step climbs to meet it, which takes about three passes from a standing start.
/// The scales [`visible_res_hold`] is allowed to pick, each halving the PIXELS of the one above.
/// A short ladder on purpose — see that function for why the count matters more than the fit.
/// ⚠These eight-digit rungs are the values themselves, not an approximation of 1/√2 and its halves
/// to be replaced by the exact constants: every recorded session in `validation/replays` pins them
/// (`res_scale: 0.35355339`, which `decide`'s replay test compares exactly), and the exact values
/// move each by one part in a billion, which is enough to differ there.
#[allow(clippy::approx_constant)]
const VISIBLE_RES_LADDER: [f64; 7] =
    [1.0, 0.707_106_78, 0.5, 0.353_553_39, 0.25, 0.176_776_70, 0.125];

/// The scale actually used, given the raw `target` and the one currently `held`: the coarsest rung
/// of [`VISIBLE_RES_LADDER`] that still meets the target, dropped to immediately and given up only
/// when the target has cleared the rung above by half again.
///
/// ⭐⭐**THE RESOLUTION IS PART OF THE WALK'S SIGNATURE, SO CHANGING IT THROWS THE WALK AWAY.** This
/// is what defeated the two previous attempts, and it is not visible in any per-pass measurement:
/// both of them made motion walks reach *further* (1% → 26% of walks reaching an escape) while
/// making the SCREEN worse (8% → 36% of captured frames blank), because a continuously-varying
/// target re-signed the walk 128–216 times per dive against the baseline's **one**, and every
/// re-sign restarts the iteration cursor at zero. A frame that restarts is blank no matter how far
/// it could have walked. So the ladder is coarse and sticky: few rungs, immediate on the way down
/// (a blank frame is urgent), reluctant on the way up (hysteresis, so a target hovering near a rung
/// boundary cannot oscillate). What matters here is the NUMBER OF CHANGES, not the fit.
pub(crate) fn visible_res_hold(held: f64, target: f64, reaches: bool) -> f64 {
    let held = if held.is_finite() { held.clamp(VISIBLE_RES_MIN, 1.0) } else { 1.0 };
    let target = if target.is_finite() { target.clamp(VISIBLE_RES_MIN, 1.0) } else { 1.0 };
    // The coarsest rung that still meets the target (the ladder descends).
    let rung = VISIBLE_RES_LADDER
        .iter()
        .copied()
        .find(|&r| r <= target)
        .unwrap_or(VISIBLE_RES_MIN)
        .max(VISIBLE_RES_MIN);
    // ⚠Two different questions, deliberately. `target` carries `VISIBLE_HEADROOM`, so it is
    // more cautious than the bare "does the frame at the held scale still reach the band?" —
    // and dropping on the cautious one is what made the rung follow every wobble of the budget.
    // The frame is abandoned only when it genuinely cannot show anything; the margin is spent
    // when CHOOSING a rung, not when deciding whether to leave one.
    // The frame cannot show anything (drop now), or the target is comfortably clear of where we
    // are (let it sharpen): either way the new rung.
    if (!reaches && rung < held) || target >= (held * 1.5).min(1.0) {
        rung
    } else {
        held // inside the band: hold, and keep the walk's signature stable
    }
}

/// Can a moving frame at linear scale `scale` walk to `need_iters` on `pass_steps`? The bare
/// question, without headroom — the one that decides whether a held rung is ABANDONED.
pub(crate) fn visible_frame_reaches(pass_steps: u64, panel_px: u64, scale: f64, need_iters: f64) -> bool {
    if pass_steps == 0 || panel_px == 0 || !(need_iters > 0.0) || !need_iters.is_finite() {
        return true; // nothing measured: nothing to abandon it for
    }
    let scale = if scale.is_finite() { scale.clamp(VISIBLE_RES_MIN, 1.0) } else { 1.0 };
    pass_steps as f64 >= panel_px as f64 * scale * scale * need_iters
}

/// Fraction of a motion pass's budget the visible frame is sized to spend.
///
/// ⭐⭐**A FRAME SIZED TO EXACTLY ITS BUDGET IS SIZED TO THE EDGE OF A CLIFF.** The pass budget is
/// the rate model's estimate of what fits `MOTION_PASS_MS`; a frame that costs all of it lands ON
/// the time target, so ordinary noise puts it over, the rate estimator cuts the budget (measured
/// 2.45× at worst: 1.35e9 → 5.5e8), and the next frame — sized against the budget before the cut —
/// walks half as far and is blank. Then the cheap blank frame lifts the budget back and the cycle
/// repeats: 62 rung changes and 11% blank frames in an 18 s capture at 2^800. Spending 40% instead
/// means a frame still reaches the band through a 2.45× cut, and — because it runs well inside the
/// pass time — it never provokes the cut at all, so the budget holds still and so does the rung.
const VISIBLE_HEADROOM: f64 = 0.4;

pub(crate) fn visible_res_target(pass_steps: u64, panel_px: u64, need_iters: f64) -> f64 {
    // No measured pass budget, no pixels, or no measured escape range for this view yet: no
    // opinion. In particular a view whose range has not been read must never shrink on a guess.
    if pass_steps == 0 || panel_px == 0 || !(need_iters > 0.0) || !need_iters.is_finite() {
        return 1.0;
    }
    let have = pass_steps as f64 * VISIBLE_HEADROOM;
    let want = panel_px as f64 * need_iters;
    if have >= want {
        return 1.0;
    }
    (have / want).sqrt().clamp(VISIBLE_RES_MIN, 1.0)
}

/// The band ledger's growth factor for a PINNED pass priced at `price_ms` against `target_ms`:
/// proportional to how far under the target the pass came in, bounded to ×4..×16. The ×4 lane
/// alone re-climbs a cold band in four prices, and with a price landing ~4 frames after its
/// dispatch (the GPU timestamp readback) that is 16 frames per band — measured on
/// `--motiontest` (a 1M explicit ask at 1e31×, 3.6 oct/s): passes priced at 0.1–1 ms against a
/// 20 ms target crawled 256 → 1024 → 4096 per band and no pin of 58 reached the ask inside the
/// 2-octave drift window. The grown pass is predicted at no more than HALF the target
/// (`size × 0.5·target/price`), so the bound is the model's own, and the cliff rules in
/// `chunk_band_update_with_lane` still quarter a surprise. An unmeasurably cheap pass (≤ 0)
/// takes the full ×16.
pub(crate) fn pin_fast_lane(price_ms: f64, target_ms: f64) -> u32 {
    const LANE_MIN: u32 = 4;
    const LANE_MAX: u32 = 16;
    if !(price_ms > 0.0) || !(target_ms > 0.0) {
        return LANE_MAX;
    }
    let ratio = (target_ms * 0.5 / price_ms).floor();
    if !ratio.is_finite() {
        return LANE_MAX;
    }
    (ratio.max(LANE_MIN as f64).min(LANE_MAX as f64)) as u32
}

/// A PINNED pass's license for the band at `real_lo`: the band's own earned license when it has
/// one; otherwise — and this is the one place a cold band does NOT open at the floor — HALF the
/// predecessor band's license, but only once the pass starts past `2 × orbit_len`, i.e. beyond
/// the rebase storm of the reference's first wrap. That storm (every pixel rebasing at
/// cur ≈ orbit_len, 10–70× the cold per-iteration cost) is the "band turned hot mid-way" that
/// `chunk_band_license`'s floor rule exists for, and it sits at a KNOWN cursor. Past it the
/// pixels still alive have thinned and the cost along the orbit is the predecessor's kind, so an
/// inherited half-license is a pass predicted at half the predecessor's price. Bands up to the
/// storm keep the floor rule unchanged. Measured need: the settled walk has 400 ms per pass and
/// re-climbs at leisure; a pin has ~36 frames at 3.6 oct/s, and six cold bands between a 16k
/// cursor and a 1M ask cost it 64+ frames of floor openings.
pub(crate) fn pin_band_license(
    bands: &[u32; crate::tunables::CHUNK_BANDS],
    band: usize,
    floor: u32,
    real_lo: u32,
    orbit_len: u32,
) -> u32 {
    let b = band.min(crate::tunables::CHUNK_BANDS - 1);
    if bands[b] > 0 {
        return bands[b].max(floor);
    }
    let past_storm = orbit_len > 0 && real_lo >= orbit_len.saturating_mul(2);
    if past_storm && b > 0 && bands[b - 1] > 0 {
        return (bands[b - 1] / 2).max(floor);
    }
    floor
}

/// Where a PIN pass that covers its whole start band may stop instead of at that band's end: on
/// through the following bands while each has a price of its own (`bands[b] > 0`) and the pass's
/// shares of their licenses sum to no more than `share_max` of a pass (`PIN_BAND_SPAN`; each band's
/// license is the size its prices say fits the pin's target), within `step_cap` iterations in all. Whole bands only, or the walk's
/// end. Returns the end and the pass's band byte (`span_band_code`).
///
/// ⭐Why: a pin pass stopped at the end of the band it started in, and the bands are octaves, so a
/// pin walked one band per frame however cheap the bands were. On the (49,3) spiral at 4× the cheap
/// bands priced at 0.2 ms a pass against a 20 ms target, and a pin took a median of 10 frames for
/// 9 passes while the held picture aged. The clip's protection holds: a band with no price of its
/// own still stops the pass at its edge, so first contact with any band is still that band's floor
/// (the storm the clip was traced on, `decide_walk_dispatch`).
///
/// The span starts only at a band's lower edge, so the pass's iterations per band follow from its
/// size and the two bands it names (`span_band_lengths`); a pin's first pass that starts inside a
/// band (past the series skip) stops at that band's end as before.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pin_span_end(
    bands: &[u32; crate::tunables::CHUNK_BANDS],
    real_lo: u32,
    end: u32,
    licence: u32,
    floor: u32,
    walk_end: u32,
    step_cap: u32,
    orbit_len: u32,
    share_max: f64,
) -> (u32, u8) {
    let first = chunk_band_of(real_lo);
    if real_lo != chunk_band_start(first) || end != chunk_band_end(real_lo) || end >= walk_end || licence == 0 {
        return (end, first as u8);
    }
    let mut share = f64::from(end - real_lo) / f64::from(licence);
    let (mut end, mut last) = (end, first);
    while end < walk_end {
        let b = chunk_band_of(end);
        if b <= last || bands[b] == 0 {
            break;
        }
        let next = chunk_band_end(end).min(walk_end);
        let lic = pin_band_license(bands, b, floor, end, orbit_len).max(1);
        let s = share + f64::from(next - end) / f64::from(lic);
        if s > share_max || next - real_lo > step_cap {
            break;
        }
        (share, end, last) = (s, next, b);
    }
    (end, span_band_code(first, last))
}

/// The band-cost memory a priced span reads (`WalkLedger::band_ms`, `band_ms_iters`, `band_ms_len`,
/// `band_ms_px`), the pixels of the pass it sizes and the adapter's occupancy knee.
pub(crate) struct BandCosts<'a> {
    pub(crate) ms: &'a [f32; crate::tunables::CHUNK_BANDS],
    pub(crate) iters: &'a [u32; crate::tunables::CHUNK_BANDS],
    pub(crate) len: &'a [u32; crate::tunables::CHUNK_BANDS],
    pub(crate) px: &'a [u32; crate::tunables::CHUNK_BANDS],
    pub(crate) px_now: u64,
    pub(crate) knee: u64,
}

impl BandCosts<'_> {
    /// What `len` iterations in band `b` are predicted to cost, ms: the band's measured cost, scaled
    /// up for iterations past those it covered and for pixels past those it ran at, both charged at
    /// no fewer than the occupancy knee (below it a pass costs its iteration window); never scaled
    /// down (at depth a band's cost hardly depends on its length). `None` = no measured cost, or one
    /// with no pixel count.
    pub(crate) fn predict(&self, b: usize, len: u32) -> Option<f64> {
        let b = b.min(crate::tunables::CHUNK_BANDS - 1);
        if !(self.ms[b] > 0.0 && self.iters[b] > 0 && self.px[b] > 0) {
            return None;
        }
        let iters = (f64::from(len) / f64::from(self.iters[b])).max(1.0);
        let at = |p: u64| p.max(self.knee).max(1) as f64;
        let pixels = (at(self.px_now) / at(u64::from(self.px[b]))).max(1.0);
        Some(f64::from(self.ms[b]) * iters * pixels)
    }
}

/// [`pin_span_end`] bounded by what the bands COST (`PIN_SPAN_PRICED`): a PIN pass that covers its
/// whole start band runs on through the following bands while each has a GPU-timed cost of its own
/// and a license (`BandCosts::predict`) and the costs of all the bands it covers sum to no more than
/// `budget_ms`, within `step_cap` iterations. The start band's cost is its own when it has one, else
/// its license's share of the pin target. A band holding the reference's first wrap (cur ≈
/// `orbit_len`, the rebase storm, 10–70× the cold cost) is entered only if its cost was measured
/// against this same length. Returns the end, the band byte (`span_band_code`) and the cost predicted.
///
/// ⭐Why: `pin_span_end` sums its bands' LICENSES, and a license is a price extrapolated ×4–×16; where
/// cost jumps between bands its spans ran 2–3× over their price (design/live-zoom-smoothing.md §7.3).
/// A cost is what the band took, the last time it was walked. At 2^260 on the (49,3) spiral every
/// band's pass cost 1.1–1.7 ms whatever its length, and one band a pass made each pin nine passes and
/// twelve frames (held ~1.1 octaves at 4×).
#[allow(clippy::too_many_arguments)]
pub(crate) fn pin_span_end_priced(
    costs: &BandCosts<'_>,
    bands: &[u32; crate::tunables::CHUNK_BANDS],
    real_lo: u32,
    end: u32,
    licence: u32,
    walk_end: u32,
    step_cap: u32,
    orbit_len: u32,
    budget_ms: f64,
) -> ((u32, u8), f64) {
    let first = chunk_band_of(real_lo);
    if real_lo != chunk_band_start(first) || end != chunk_band_end(real_lo) || end >= walk_end || licence == 0 {
        return ((end, first as u8), 0.0);
    }
    let target = crate::tunables::MOTION_PIN_TARGET_MS;
    let mut cost = costs
        .predict(first, end - real_lo)
        .unwrap_or(target * f64::from(end - real_lo) / f64::from(licence));
    let storm = (orbit_len > 0).then(|| chunk_band_of(orbit_len));
    let (mut end, mut last) = (end, first);
    while end < walk_end {
        let b = chunk_band_of(end);
        if b <= last || bands[b] == 0 || (storm == Some(b) && costs.len[b] != orbit_len) {
            break;
        }
        let next = chunk_band_end(end).min(walk_end);
        let Some(c) = costs.predict(b, next - end) else { break };
        if cost + c > budget_ms || next - real_lo > step_cap {
            break;
        }
        (cost, end, last) = (cost + c, next, b);
    }
    ((end, span_band_code(first, last)), cost)
}

const _: () = assert!(crate::tunables::CHUNK_BANDS <= 16, "a band index must fit in four bits");

/// A pin pass's band byte (`WalkLedger::inflight`, `late`): the band index for a pass in one band;
/// for a pass across several (`pin_span_end`) the first band in the low four bits and the last in
/// the high four. A one-band pass keeps the high bits zero, so a ledger recorded before spans reads
/// the same.
pub(crate) fn span_band_code(first: usize, last: usize) -> u8 {
    let (first, last) = (first.min(15) as u8, last.min(15) as u8);
    if last > first { first | (last << 4) } else { first }
}

/// The first and last bands a band byte names (`span_band_code`).
pub(crate) fn span_band_decode(code: u8) -> (usize, usize) {
    let (first, last) = ((code & 0x0f) as usize, (code >> 4) as usize);
    (first, last.max(first))
}

/// Each band a pass of `size` iterations ran in, with its iterations there: the whole of every band
/// but the last, the rest in the last (`pin_span_end` starts a span at a band's edge).
pub(crate) fn span_band_lengths(code: u8, size: u32) -> impl Iterator<Item = (usize, u32)> {
    let (first, last) = span_band_decode(code);
    let mut left = size;
    (first..=last).map(move |b| {
        let width = chunk_band_end(chunk_band_start(b)).saturating_sub(chunk_band_start(b));
        let len = if b == last { left } else { width.min(left) };
        left -= len;
        (b, len)
    })
}

/// A band byte for a log line: `6`, or `1..5` for a pass across bands.
pub(crate) fn span_band_label(code: u8) -> String {
    match span_band_decode(code) {
        (a, b) if a == b => a.to_string(),
        (a, b) => format!("{a}..{b}"),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/render/chunk_walk/pin_span_tests.rs"]
mod pin_span_tests;

#[cfg(test)]
#[path = "../../tests/unit/render/chunk_walk/motion_pace.rs"]
mod motion_pace;

/// What a moving perturbation frame may do under the live-refresh rule (see
/// [`live_refresh_verdict`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LiveRefresh {
    /// This view's measured whole-refresh price says the frame fits: render it in one pass, live.
    Priced,
    /// Priced dearer than one displayed frame's share: render it in this many SPLIT passes, one
    /// per frame (a split pin, `PinnedRefresh::split`), each an even share — the hold serving the
    /// last complete frame until the last pass lands.
    Split(u32),
    /// No usable price: render ONE single pass to measure it, shrunk to `probe_cap` (the caller
    /// spaces probes out).
    Probe,
    /// Only an upper bound (a price from a much smaller frame, or a stale one) that is not far
    /// off: the frame at full size in this many split passes, spaced like a probe, whose readings
    /// price the frame itself.
    Reprobe(u32),
    /// Too dear, or nothing safe to go on: the reuse hold and the pinned walk, as before.
    No,
}

impl FractadyneApp {
    /// A still view's frame planned a pass of its walk (`bp_chunk_tiling`), then held the last picture:
    /// the pass was never sent, and the walk's bookkeeping is ahead of the state the GPU holds. The walk
    /// starts again at 0; its bands' prices stay.
    ///
    /// ⛔The hold is decided after the pass is counted. A view held for long (a reference too shallow for
    /// it, as every small window's first one was: built for the window's first, larger layout) counted
    /// pass after pass, its walk "finished", and the first frame after the hold sent an empty tail to a
    /// GPU that had run nothing: `⚠WALK STATE GONE` and a blank frame (2026-12-23). With part of the walk
    /// run before the hold (a tour's render starting) there was no warning, and the part-way picture
    /// passed for the finished one. Self-test `walk-state`.
    ///
    /// `again`: ask for the next frame, which owes the pass. Not under a caller's hold: a tour's render
    /// lasts minutes, and its end draws a frame by itself.
    pub(crate) fn walk_pass_unsent(&mut self, vs: usize, again: bool) {
        self.perf.chunk_cursor[vs] = 0;
        self.perf.chunk_walk_epoch[vs] = self.perf.chunk_walk_epoch[vs].wrapping_add(1).max(1);
        self.perf.chunk_running[vs] = None;
        self.perf.chunk_idx[vs] = 0;
        self.perf.chunk_last_range[vs] = None;
        self.perf.chunk_inflight[vs] = None;
        self.perf.chunk_pending[vs] = again;
    }

    /// `build_params` stage: the iteration-range (chunked) walk — price-serialized pass
    /// sizing, the walk cursor/signature bookkeeping, the every-mode cost trace, and the
    /// budget-climb probe. Body moved verbatim from `build_params`; outs are the dispatch
    /// range/index and whether the probe forced a re-measure ([`ChunkPlan`]).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn bp_chunk_tiling(
        &mut self,
        center: (f64, f64),
        magnification: f64,
        pos_sig: u64,
        interacting: bool,
        resolution: Resolution,
        gpu_iter: u32,
        ss: u32,
        spx: u64,
        tdr_steps: u64,
        tdr_allowed: u64,
        max_tiles: u64,
        chunk_over: bool,
        fe_walk: bool,
        pin_frame: bool,
        key_changed: bool,
        tile: Option<[u32; 4]>,
        will_reproject: bool,
        can_tile: bool,
        tiling: bool,
        fresh_res: Resolution,
        view_key: (u64, u32, u64, [u32; 2], u64),
        offscreen: bool,
        vidx: usize,
        vs: usize,
        // Stage 3: this is a value refresh's frame, and the steps its pass, or the frame that opens
        // one, may carry (0 = no cap; `value_refresh::Limits`).
        value_pin: bool,
        value_cap: u64,
        // What one of the frame's steps costs in plain steps (`priced_px`): `spx` is priced already,
        // and the occupancy knee and the walk's running pixels are priced here to match.
        pw: f64,
    ) -> ChunkPlan {
        // This frame's pass is uncounted and charged for the whole frame until the walk below
        // says otherwise.
        self.perf.chunk_count_walk[vs] = 0;
        self.perf.chunk_charged_px[vs] = 0;
        self.perf.chunk_step_cap_now[vs] = 0;
        // A settled mode-2 walk runs step-bounded passes (`WALK_STEPS`, `decide_walk_dispatch`).
        let step_walk = crate::tunables::cost().walk_steps == 1;
        // ---- iteration-range tiling (direct + df32-perturbation; see `chunk_over` above) ----
        // One bounded resumable pass over [cursor, cursor+step) per frame at FULL resolution; the
        // cursor advances while the view holds still and restarts on any view change or
        // interaction. Escaped pixels appear progressively (a moving frame shows everything that
        // escapes within one step — visually what a capped render would show); a settled view runs
        // the cursor to max_iter and is then EXACT, honoring the explicit count across frames
        // instead of in one watchdog-tripping dispatch.
        let mut chunk_range: Option<[u32; 2]> = None;
        let mut chunk_idx = 0u32;
        // A bounded chunk pass is planned this frame (stamped, if it survives the freeze verdict,
        // in `bp_finish_params`).
        let mut chunk_pass = false;
        // An unchunked pass iterates every pixel to the ask, so its reading covers the whole frame;
        // the chunked block below decides for itself.
        self.perf.norm_complete_submit[vs] = true;
        self.perf.norm_preview_submit[vs] = false;
        self.perf.chunk_pending[vs] = false;
        self.perf.chunk_governed[vs] = chunk_over;
        if chunk_over {
            // The iteration axis owns this compose (see the eligibility above): a settle grid
            // must not stay ARMED underneath it — its tiles can never form (emission requires
            // `!chunk_over`), and an armed-forever grid pins the present gate's `composing` true,
            // which is the beta.103 never-reveals shape through a third door. Caught by the
            // "a completed tiled settle REVEALS" selftest the moment the eligibility widened.
            if !interacting {
                self.perf.tile_state[vidx] = None;
                self.perf.tile_pending[vidx] = false;
            }
            // The escape onset belongs to the VIEW (`WALK_ONSET`, `Perf::walk_onset`): a new center,
            // magnification or settings forgets it. A new resolution, ask or supersampling sample
            // does not — the next sample's pixels escape where the last one's did.
            let onset_key = center.0.to_bits()
                ^ center.1.to_bits().rotate_left(17)
                ^ magnification.to_bits().rotate_left(34)
                ^ view_key.4.rotate_left(29);
            if self.perf.walk_onset_key[vs] != onset_key {
                self.perf.walk_onset_key[vs] = onset_key;
                self.perf.walk_onset[vs] = 0;
                self.perf.walk_onset_from[vs] = self.perf.frame_idx;
            }
            // …and while none has been seen, an ESCAPED reference's length stands in: past it every
            // pixel rebases (the pin floor's "rebase storm at the end of an escaped reference"), and
            // at the 2^704 view the cost cliff (~220k) sat just short of the reference's end
            // (247,533). Before this, a view's first walk met that cliff with an octave band's license
            // earned on the cheap front (one ~900 ms pass a fresh view). A partial reference is still
            // growing, and an un-escaped one has no end short of the ask.
            let onset_start = if crate::tunables::cost().walk_onset == 1 {
                let rc = &self.ref_cache[vidx];
                let ref_end = if rc.ref_pt.is_some() && !rc.partial && rc.orbit_len > 0 && rc.orbit_len < gpu_iter {
                    rc.orbit_len
                } else {
                    0
                };
                walk_onset_start(self.perf.walk_onset[vs], ref_end)
            } else {
                0
            };
            // Has the settled pass in flight COMPLETED (`WALK_SERIALIZE`)? Every registration of this
            // view's work confirmed by its callback (the settle tiles' signal, `settle_tile_waits`), or
            // the completion overdue: a callback that late is a lost device or one that is not coming,
            // and the walk must not wedge on it. ⚠Registrations, not `view_reg_pending`: `update` arms
            // the last frame's before this runs, and a harness that drives `build_params` without an
            // event loop arms none — waiting on its pending flag wedged the self-test's walks after one
            // pass ("a STALE budget chunks inside the admission", "a completed tiled settle REVEALS").
            let walk_done = (crate::tunables::cost().walk_serialize == 1).then(|| {
                let outstanding = self.perf.view_outstanding(vs);
                let age = crate::app_micros().saturating_sub(self.perf.view_reg_at[vs]);
                outstanding == 0 || age > crate::tunables::SETTLE_COMPLETION_TIMEOUT_US
            });
            // The pass's PRICING and SIZING: the pure `decide::decide_walk_price` (its notes moved
            // with it), so a recording replays it exactly.
            let price_in = decide::WalkPriceInputs {
                interacting,
                pin_frame,
                auto_iter: self.render_cfg.auto_iter,
                spx,
                ss,
                tdr_steps,
                gpu_iter,
                budget_measured: self.perf.fe_budget[vidx] != 0,
                worst_rate: self.perf.worst_rate_steps_per_ms(vidx),
                motion_rate: self.perf.motion_rate_now(vidx),
                frame_rate: self.perf.frame_rate_now(vidx),
                last_dt_ms: self.perf.last_dt_ms,
                frame_period_ms: self.perf.frame_period_ms,
                present_throttle: self.perf.present_throttle,
                frame: self.perf.frame_idx,
                pin_pass_gpu_ms: self.perf.pin_pass_gpu_ms[vs],
                pin_pass_frame: self.perf.pin_pass_frame[vs],
                pin_inflight: self.perf.pin_inflight[vs],
                pin_done_at: self.perf.pin_done_at[vs].load(std::sync::atomic::Ordering::Relaxed),
                pin_dispatch_at: self.perf.pin_dispatch_at[vs],
                late_readings: self.perf.late_readings[vs].clone(),
                // One pass at a time for a value refresh (`value_refresh` limit 1).
                pin_inflight_max: if value_pin { 1 } else { crate::tunables::pin_inflight_max(self.perf.ts_supported) },
                // A value refresh's passes record their pixels with the licenses they earn.
                value_px: if value_pin { u32::try_from(spx.saturating_mul(u64::from(ss).pow(2))).unwrap_or(u32::MAX) } else { 0 },
                no_timestamps: !self.perf.ts_supported,
                growth_in_work: crate::tunables::cost().growth_in_work == 1,
                pin_growth_lane: crate::tunables::cost().pin_growth_lane == 1,
                knee_px: priced_px(crate::calibration::knee_px(), pw),
                span_priced: crate::tunables::cost().pin_span_priced == 1,
                orbit_len: self.ref_cache[vidx].orbit_len,
                walk_done,
                inflight_lo: self.perf.chunk_inflight_lo[vs],
                inflight_px: self.perf.chunk_inflight_px[vs],
                onset_start,
                ledger: decide::WalkLedger {
                    inflight: self.perf.chunk_inflight[vs],
                    bands: self.perf.chunk_bands[vs],
                    pass_dt: self.perf.chunk_pass_dt[vs],
                    motion_step_last: self.perf.motion_step_last[vs],
                    motion_work_last: self.perf.motion_work_last[vs],
                    late: self.perf.chunk_late[vs],
                    band_ms: self.perf.chunk_band_ms[vs],
                    band_ms_iters: self.perf.chunk_band_ms_iters[vs],
                    band_ms_len: self.perf.chunk_band_ms_len[vs],
                    band_ms_px: self.perf.chunk_band_ms_px[vs],
                    late_px: self.perf.chunk_late_px[vs],
                    late_value_px: self.perf.chunk_late_value_px[vs],
                    onset_work: self.perf.chunk_onset_work[vs],
                    band_px: self.perf.chunk_band_px[vs],
                    step_cap_last: self.perf.chunk_step_cap_last[vs],
                    step_wall_last: self.perf.chunk_step_wall_last[vs],
                },
                tdr_budget_ms: crate::tunables::cost().tdr_budget_ms,
                tdr_explicit_budget_ms: crate::tunables::cost().tdr_explicit_budget_ms,
                tdr_lethal_ms: crate::tunables::cost().tdr_lethal_ms,
                tdr_bootstrap_steps: crate::tunables::cost().tdr_bootstrap_steps,
                admission: crate::tunables::cost().admission,
                pass_fixed_ms: crate::calibration::pass_fixed_ms(),
            };
            let price = decide::decide_walk_price(&price_in);
            self.perf.chunk_inflight[vs] = price.ledger.inflight;
            self.perf.chunk_bands[vs] = price.ledger.bands;
            self.perf.chunk_pass_dt[vs] = price.ledger.pass_dt;
            self.perf.motion_step_last[vs] = price.ledger.motion_step_last;
            self.perf.motion_work_last[vs] = price.ledger.motion_work_last;
            self.perf.chunk_band_ms[vs] = price.ledger.band_ms;
            self.perf.chunk_band_ms_iters[vs] = price.ledger.band_ms_iters;
            self.perf.chunk_band_ms_len[vs] = price.ledger.band_ms_len;
            self.perf.chunk_band_ms_px[vs] = price.ledger.band_ms_px;
            self.perf.chunk_late_px[vs] = price.ledger.late_px;
            self.perf.chunk_late_value_px[vs] = price.ledger.late_value_px;
            self.perf.chunk_onset_work[vs] = price.ledger.onset_work;
            self.perf.chunk_band_px[vs] = price.ledger.band_px;
            self.perf.chunk_step_cap_last[vs] = price.ledger.step_cap_last;
            self.perf.chunk_step_wall_last[vs] = price.ledger.step_wall_last;
            // Readings keep only while their pass is still parked.
            self.perf.chunk_late[vs] = price.ledger.late;
            let parked = price.ledger.late;
            self.perf.late_readings[vs].retain(|r| parked.iter().flatten().any(|l| l.2 == r.0));
            if let Some(outcome) = price.retreat {
                self.perf.retreat_last[vs] = Some(outcome);
                self.perf.retreat_pending[vs] = self.perf.retreat_pending[vs].max(outcome.code());
            }
            for e in &price.events {
                match *e {
                    decide::WalkPriceEvent::LethalShed { size, band, acc, floor, outcome } => {
                        let band = span_band_label(band);
                        crate::diag::log_line(
                            "render",
                            &format!(
                                "⚠IN-FLIGHT PASS IN THE LETHAL BAND: view={vs} size={size} band={band} acc={acc:.0}ms (band ≥{:.0}ms, no drain yet) — chunk-band licenses shed{}",
                                price_in.tdr_lethal_ms,
                                match outcome {
                                    crate::render::RetreatOutcome::Applied { .. } => String::new(),
                                    crate::render::RetreatOutcome::NoActuatorReachable { .. } => format!(
                                        " — ⚠RETREAT REACHED NOTHING: the pass was {size} iterations and the walk's floor is {floor}"
                                    ),
                                }
                            ),
                        );
                    }
                    decide::WalkPriceEvent::PinDeferred { band, size, stand_in } => {
                        if crate::diag::trace_on("tile") {
                            let band = span_band_label(band);
                            crate::diag::trace(
                                "tile",
                                format!(
                                    "pin-defer v={vs} f={} band={band} size={size} {} (priced by its reading)",
                                    self.perf.frame_idx,
                                    if stand_in >= 0.0 {
                                        format!("released, stand_in={stand_in:.1}ms")
                                    } else {
                                        "still in flight".to_string()
                                    },
                                ),
                            );
                        }
                    }
                    decide::WalkPriceEvent::PinUnpriced { band, size } => {
                        if crate::diag::trace_on("tile") {
                            let band = span_band_label(band);
                            crate::diag::trace(
                                "tile",
                                format!("pin-unpriced v={vs} f={} band={band} size={size} (no reading came)", self.perf.frame_idx),
                            );
                        }
                    }
                    decide::WalkPriceEvent::PinPriced { band, size, price: p, acc } => {
                        if crate::diag::trace_on("tile") {
                            // The license of each band the pass ran in, after its price.
                            let (a, z) = span_band_decode(band);
                            let licence = (a..=z)
                                .map(|k| self.perf.chunk_bands[vs][k.min(crate::tunables::CHUNK_BANDS - 1)].to_string())
                                .collect::<Vec<_>>()
                                .join("/");
                            let band = span_band_label(band);
                            crate::diag::trace(
                                "tile",
                                format!(
                                    "pin-price v={vs} f={} band={band} size={size} price={p:.1}ms acc={acc:.1} licence={licence}",
                                    self.perf.frame_idx,
                                ),
                            );
                        }
                    }
                }
            }
            self.record_decision("walk-price", vs, &price_in, &price);
            let (floor, pass_steps, budget_step) = (price.floor, price.pass_steps, price.budget_step);
            // The walk's IDENTITY: the pure `decide::decide_walk_id` (its notes moved with it), so a
            // recording replays the signature's composition and the restart rule exactly.
            let id_in = decide::WalkIdInputs {
                interacting,
                pin_frame,
                fe_walk,
                center: [center.0, center.1],
                magnification,
                pos_sig,
                settings_hash: view_key.4,
                series_seed: series_seed_bits(&self.ref_cache[vidx].sa),
                jitter_bits: self.perf.accum_cmd[vs.min(1)].jitter.map(f32::to_bits),
                gpu_iter,
                resolution,
                ss,
                pass_steps,
                has_ref: self.ref_cache[vidx].ref_pt.is_some(),
                orbit_len: self.ref_cache[vidx].orbit_len,
                sa_skip: self.ref_cache[vidx].sa.skip,
                partial: self.ref_cache[vidx].partial,
                chunk_charge: crate::tunables::cost().chunk_charge,
                step_walk,
                state_gone: self.perf.walk_state_gone[vs],
                state: decide::WalkState {
                    sig: self.perf.chunk_sig[vs],
                    walk_view: self.perf.chunk_walk_view[vs],
                    epoch: self.perf.chunk_walk_epoch[vs],
                    running: self.perf.chunk_running[vs],
                    tail_retries: self.perf.tail_retries[vs],
                    cursor: self.perf.chunk_cursor[vs],
                    idx: self.perf.chunk_idx[vs],
                    last_range: self.perf.chunk_last_range[vs],
                    walk_end: self.perf.chunk_walk_end[vs],
                    restarts: self.perf.walk_restarts[vs],
                    restart_pending: self.perf.walk_restart_pending[vs],
                    count_walk: self.perf.chunk_count_walk[vs],
                    motion_pass_steps_last: self.perf.motion_pass_steps_last[vs],
                    motion_frames: self.perf.chunk_motion_frames[vs],
                },
            };
            let id = decide::decide_walk_id(&id_in);
            // A4's split: the first walk decision after a superseded pin restarts that pin's walk.
            if std::mem::take(&mut self.perf.pin_superseded_pending[vs]) && id.restart_lost.is_some() {
                self.perf.walk_restarts_superseded[vs] = self.perf.walk_restarts_superseded[vs].wrapping_add(1);
            }
            if let Some((lost, of, from)) = id.restart_lost {
                if crate::diag::trace_on("tile") {
                    crate::diag::trace(
                        "tile",
                        format!(
                            "walk-restart v={vs} f={} lost cur={lost} of {of} interacting={interacting} \
                             sig {:016x} -> {:016x}",
                            self.perf.frame_idx,
                            from.word(),
                            id.sig.word(),
                        ),
                    );
                }
            }
            // The same still view calculating again: it keeps to its walk now (`Perf::walk_again`).
            if id.restarted && !interacting && id_in.state_gone && id_in.state.sig == id.sig {
                self.perf.walk_again[vs] = Some(view_key);
            }
            if id.clear_ledger {
                self.perf.chunk_bands[vs] = [0; crate::tunables::CHUNK_BANDS];
                self.perf.chunk_band_ms[vs] = [0.0; crate::tunables::CHUNK_BANDS];
                self.perf.chunk_pass_dt[vs] = 0.0;
                self.perf.chunk_onset_work[vs] = 0;
                self.perf.chunk_band_px[vs] = [0; crate::tunables::CHUNK_BANDS];
                self.perf.chunk_step_cap_last[vs] = 0;
                self.perf.chunk_step_wall_last[vs] = 0.0;
                // A parked price belongs to the ledger it was earned in.
                self.perf.chunk_late[vs] = [None; decide::LATE_MAX];
                self.perf.chunk_late_px[vs] = [0; decide::LATE_MAX];
                self.perf.chunk_late_value_px[vs] = [0; decide::LATE_MAX];
                self.perf.late_readings[vs].clear();
            }
            if id.restarted {
                self.perf.chunk_inflight[vs] = None;
            }
            {
                let (p, s) = (&mut self.perf, &id.state);
                p.chunk_sig[vs] = s.sig;
                p.chunk_walk_view[vs] = s.walk_view;
                p.chunk_walk_epoch[vs] = s.epoch;
                p.chunk_running[vs] = s.running;
                p.tail_retries[vs] = s.tail_retries;
                p.chunk_cursor[vs] = s.cursor;
                p.chunk_idx[vs] = s.idx;
                p.chunk_last_range[vs] = s.last_range;
                p.chunk_walk_end[vs] = s.walk_end;
                p.walk_restarts[vs] = s.restarts;
                p.walk_restart_pending[vs] = s.restart_pending;
                p.chunk_count_walk[vs] = s.count_walk;
                p.motion_pass_steps_last[vs] = s.motion_pass_steps_last;
                p.chunk_motion_frames[vs] = s.motion_frames;
            }
            self.record_decision("walk-id", vs, &id_in, &id);
            let (sig, cur, walk_floor, walk_end) = (id.sig, id.cur, id.walk_floor, id.walk_end);
            if crate::diag::trace_on("tile") {
                crate::diag::trace(
                    "tile",
                    format!(
                        "chunk f={} vs={vs} cur={cur} step={budget_step} gpu_iter={gpu_iter} \
                         walk=[{walk_floor},{walk_end}) \
                         sig=({:x},{},{}x{},{}) interacting={interacting} pin={pin_frame}",
                        self.perf.frame_idx,
                        sig.word(),
                        sig.ask(),
                        sig.res()[0],
                        sig.res()[1],
                        sig.ss()
                    ),
                );
            }
            // The DISPATCH: the pure `decide::decide_walk_dispatch` (its notes moved with it), so a
            // recording replays the serialized hold, the license and the cursor exactly.
            let dispatch_in = decide::WalkDispatchInputs {
                interacting,
                pin_frame,
                fe_walk,
                cur,
                walk_floor,
                walk_end,
                floor,
                pass_steps,
                budget_step,
                gpu_iter,
                spx,
                ss,
                frame: self.perf.frame_idx,
                now_us: crate::app_micros(),
                last_dt_ms: self.perf.last_dt_ms,
                worst_rate: self.perf.worst_rate_steps_per_ms(vidx),
                bands: self.perf.chunk_bands[vs],
                orbit_len: self.ref_cache[vidx].orbit_len,
                epoch: self.perf.chunk_walk_epoch[vs],
                // The GPU's count of running pixels, priced as `spx` is.
                running: self.perf.chunk_running[vs].map(|(w, at, n)| (w, at, priced_u32(n, pw))),
                knee_px: priced_px(crate::calibration::knee_px(), pw),
                accum_active: self.perf.accum_active[vs],
                walk_read_sig: self.perf.walk_read_sig[vs],
                norm_sig_submit: self.perf.norm_sig_submit[vs],
                pin_inflight_max: if value_pin { 1 } else { crate::tunables::pin_inflight_max(self.perf.ts_supported) },
                pin_span_share: crate::tunables::cost().pin_band_span,
                pin_span_priced: crate::tunables::cost().pin_span_priced == 1,
                band_ms: self.perf.chunk_band_ms[vs],
                band_ms_iters: self.perf.chunk_band_ms_iters[vs],
                band_ms_len: self.perf.chunk_band_ms_len[vs],
                band_ms_px: self.perf.chunk_band_ms_px[vs],
                onset_start,
                onset_work: self.perf.chunk_onset_work[vs],
                band_px: if crate::tunables::cost().walk_onset == 1 { self.perf.chunk_band_px[vs] } else { [0; crate::tunables::CHUNK_BANDS] },
                pin_timeout_scaled: crate::tunables::cost().pin_timeout_scaled,
                chunk_charge: crate::tunables::cost().chunk_charge,
                chunk_shuffle: crate::tunables::cost().chunk_shuffle,
                step_walk,
                step_target_ms: crate::tunables::WALK_STEP_TARGET_SHARE
                    * if self.render_cfg.auto_iter {
                        crate::tunables::cost().tdr_budget_ms
                    } else {
                        crate::tunables::cost().tdr_explicit_budget_ms
                    },
                step_cap_last: self.perf.chunk_step_cap_last[vs],
                step_wall_last: self.perf.chunk_step_wall_last[vs],
                card_ms_per_step: fractadyne_gpu::card_step_ms(RenderMode::Floatexp.to_u32()).unwrap_or(0.0),
                no_escape: value_pin,
                value_cap_iters: value_refresh::cap_iters(value_cap, spx.saturating_mul(u64::from(ss).pow(2))),
                state: decide::DispatchState {
                    pin_inflight: self.perf.pin_inflight[vs],
                    pin_reg_pending: self.perf.pin_reg_pending[vs],
                    pin_dispatch_at: self.perf.pin_dispatch_at[vs],
                    pin_escapes: self.perf.pin_escapes[vs],
                    pin_pass_steps: self.perf.pin_pass_steps[vs],
                    pin_pass_frame: self.perf.pin_pass_frame[vs],
                    pin_pass_gpu_ms: self.perf.pin_pass_gpu_ms[vs],
                    last_range: self.perf.chunk_last_range[vs],
                    inflight: self.perf.chunk_inflight[vs],
                    idx: self.perf.chunk_idx[vs],
                    cursor: self.perf.chunk_cursor[vs],
                    pending: self.perf.chunk_pending[vs],
                    charged_px: self.perf.chunk_charged_px[vs],
                    fe_steps_last: self.perf.fe_steps_last[vs],
                    tail_retries: self.perf.tail_retries[vs],
                    probe_nonce: self.perf.probe_nonce[vs],
                    norm_complete_submit: self.perf.norm_complete_submit[vs],
                    inflight_lo: self.perf.chunk_inflight_lo[vs],
                    inflight_px: self.perf.chunk_inflight_px[vs],
                    step_cap: self.perf.walk_step_cap[vs],
                    step_sum: self.perf.walk_step_sum[vs],
                },
            };
            let dispatch = decide::decide_walk_dispatch(&dispatch_in);
            if dispatch.step_cap > 0 && dispatch.pass && crate::diag::trace_on("tile") {
                crate::diag::trace(
                    "tile",
                    format!(
                        "walk-steps v={vs} f={} {:?} cap={} active={} last=({}, {:.1}ms)",
                        self.perf.frame_idx,
                        dispatch.chunk_range,
                        dispatch.step_cap,
                        dispatch.state.charged_px,
                        dispatch_in.step_cap_last,
                        dispatch_in.step_wall_last,
                    ),
                );
            }
            if let (Some((budget, band, onset, charged)), Some([lo, hi])) = (dispatch.bounds, dispatch.chunk_range) {
                if dispatch.pass && crate::diag::trace_on("tile") {
                    crate::diag::trace(
                        "tile",
                        format!(
                            "walk-bounds v={vs} f={} [{lo},{hi}) step={} budget={budget} band={band} onset={onset} (from {}) charged={charged}",
                            self.perf.frame_idx,
                            hi.saturating_sub(lo.max(dispatch_in.walk_floor)),
                            dispatch_in.onset_start,
                        ),
                    );
                }
            }
            {
                let (p, s) = (&mut self.perf, &dispatch.state);
                p.pin_inflight[vs] = s.pin_inflight;
                p.pin_reg_pending[vs] = s.pin_reg_pending;
                p.pin_escapes[vs] = s.pin_escapes;
                p.pin_pass_steps[vs] = s.pin_pass_steps;
                p.pin_pass_frame[vs] = s.pin_pass_frame;
                p.pin_pass_gpu_ms[vs] = s.pin_pass_gpu_ms;
                p.chunk_last_range[vs] = s.last_range;
                p.chunk_inflight[vs] = s.inflight;
                p.chunk_idx[vs] = s.idx;
                p.chunk_cursor[vs] = s.cursor;
                p.chunk_pending[vs] = s.pending;
                p.chunk_charged_px[vs] = s.charged_px;
                p.fe_steps_last[vs] = s.fe_steps_last;
                p.tail_retries[vs] = s.tail_retries;
                p.probe_nonce[vs] = s.probe_nonce;
                p.norm_complete_submit[vs] = s.norm_complete_submit;
                p.norm_preview_submit[vs] = norm_short_preview(interacting && !pin_frame, dispatch.chunk_range, walk_end);
                p.chunk_inflight_lo[vs] = s.inflight_lo;
                p.chunk_inflight_px[vs] = s.inflight_px;
                p.walk_step_cap[vs] = s.step_cap;
                p.walk_step_sum[vs] = s.step_sum;
                p.chunk_step_cap_now[vs] = dispatch.step_cap;
            }
            // The live panel's radar follows a still view's walk as it does a pin's: the walk's start
            // (the cursor at 0: the settle's walk, or a supersampling sample's) and each pass.
            if dispatch.pass && !interacting && !pin_frame {
                if let Some([_, hi]) = dispatch.chunk_range {
                    if dispatch_in.cur == 0 {
                        let [w, h] = resolution.get();
                        let ssaa = self.perf.accum_cmd[vs.min(1)].jitter != [0.0, 0.0];
                        bl::emit(vs, bl::Kind::WalkStart, dispatch_in.walk_end, bl::pack_res(w, h), if ssaa { 1.0 } else { 0.0 });
                    }
                    let lo = dispatch_in.cur.max(dispatch_in.walk_floor);
                    bl::emit(vs, bl::Kind::WalkPass, lo, hi, crate::tunables::cost().tdr_budget_ms as f32);
                }
            }
            if dispatch.pin_dispatched {
                self.perf.pin_dispatch_at[vs] = crate::app_micros();
                // …and a value refresh's pass is kept until its time comes (`value_refresh::Limits`).
                if value_pin {
                    let (frame, steps, at) = (self.perf.frame_idx, self.perf.pin_pass_steps[vs], self.perf.pin_dispatch_at[vs]);
                    let px = spx.saturating_mul(u64::from(ss).pow(2));
                    self.perf.value_limits[vs.min(1)].sent(frame, steps, px, at);
                }
                if let (Some([_, to]), Some((size, ..))) = (dispatch.chunk_range, dispatch.state.inflight) {
                    bl::emit(vs, bl::Kind::PinPass, to.saturating_sub(size), to, 0.0);
                }
                if crate::diag::trace_on("tile") {
                    if let (Some([_, to]), Some((size, band, _, _))) = (dispatch.chunk_range, dispatch.state.inflight) {
                        // A priced span's predicted cost (`PIN_SPAN_PRICED`), against the price its
                        // `pin-price` line reports when it comes back.
                        let pred = dispatch
                            .events
                            .iter()
                            .find_map(|e| match *e {
                                decide::DispatchEvent::PricedSpan { pred_ms, .. } => Some(format!(" pred={pred_ms:.1}ms")),
                                _ => None,
                            })
                            .unwrap_or_default();
                        crate::diag::trace(
                            "tile",
                            format!(
                                "pin-pass v={vs} f={} to={to} size={size} band={}{pred}",
                                self.perf.frame_idx,
                                span_band_label(band)
                            ),
                        );
                    }
                }
            }
            for e in &dispatch.events {
                match *e {
                    decide::DispatchEvent::PinEscape { age_us, limit_us, registered, n } => {
                        if n == 1 {
                            crate::diag::log_line(
                                "render",
                                &format!(
                                    "pin gate escaped on the wall clock: view={vs} pass in flight {:.0} ms \
                                     (timeout {:.0} ms), completion callback {} — the next pin pass is \
                                     released onto a queue that may still be running it (U3/U47; \
                                     record `pin_escapes` counts every one)",
                                    age_us as f64 / 1000.0,
                                    limit_us as f64 / 1000.0,
                                    if registered { "registered" } else { "never registered" },
                                ),
                            );
                        } else if crate::diag::trace_on("tile") {
                            crate::diag::trace(
                                "tile",
                                format!(
                                    "pin-escape v={vs} f={} age={:.0}ms registered={registered} n={n}",
                                    self.perf.frame_idx,
                                    age_us as f64 / 1000.0,
                                ),
                            );
                        }
                    }
                    decide::DispatchEvent::Charge { running, charged, all_px, from, to } => {
                        if crate::diag::trace_on("tile") {
                            crate::diag::trace(
                                "tile",
                                format!(
                                    "chunk-charge f={} vs={vs} running={running} charged={charged} of {all_px} step {from} -> {to}",
                                    self.perf.frame_idx,
                                ),
                            );
                        }
                    }
                    // A priced span vouches for its size: the growth limiter remembers it.
                    decide::DispatchEvent::PricedSpan { size, work, .. } => {
                        self.perf.motion_step_last[vs] = self.perf.motion_step_last[vs].max(size);
                        self.perf.motion_work_last[vs] = self.perf.motion_work_last[vs].max(work);
                    }
                }
            }
            self.record_decision("walk-dispatch", vs, &dispatch_in, &dispatch);
            (chunk_range, chunk_idx, chunk_pass) = (dispatch.chunk_range, dispatch.chunk_idx, dispatch.pass);
        }
        // Every mode — this trace is how a frame's cost bound is inspected, and the df32 path is
        // now budgeted and tileable too, so hiding it there would hide the case that crashed.
        if crate::diag::trace_on("tile") {
            let steps = spx
                .saturating_mul((ss as u64).saturating_mul(ss as u64))
                .saturating_mul(gpu_iter.max(1) as u64);
            crate::diag::trace(
                "tile",
                format!(
                    "f={} view={vs} res={}x{} ss={ss} gpu_iter={gpu_iter} steps={:.3e} \
                     budget={:.3e} reproj={will_reproject} iterates={key_changed} tile={:?} pending={} \
                     interacting={interacting} can_tile={can_tile} tiling={tiling} \
                     fresh={}x{} geo={:?} max_tiles={max_tiles} ok={} allowed={:.3e} \
                     key={view_key:?} allow={} offs={offscreen}",
                    self.perf.frame_idx,
                    resolution[0],
                    resolution[1],
                    steps as f64,
                    tdr_steps as f64,
                    tile,
                    self.perf.tile_pending[vs],
                    fresh_res[0],
                    fresh_res[1],
                    self.perf.tile_state[vidx].as_ref().and_then(|g| g.geo),
                    self.perf.fe_budget_ok[vidx],
                    tdr_allowed as f64,
                    self.allow_tiled_settle,
                ),
            );
        }
        // Budget-climb probe: the pure `decide::decide_probe` (its notes moved with it), so a
        // recording replays it exactly.
        let probe_in = decide::ProbeInputs {
            interacting,
            offscreen,
            will_reproject,
            tour_playing: self.tour_playing(),
            key_changed,
            tile: tile.is_some(),
            chunk_range,
            budget_ok: self.perf.fe_budget_ok[vidx],
            frame: self.perf.frame_idx,
            dispatch_frame: self.perf.fe_dispatch_frame[vs],
            spx,
            ss,
            gpu_iter,
            fe_budget: self.perf.fe_budget[vidx],
            bootstrap_steps: self.perf.bootstrap_steps(vidx),
            explicit_dispatch_cap: crate::tunables::cost().explicit_dispatch_cap,
            tdr_min_steps: pricing::tdr_min_steps(),
            tdr_steps_ceil: crate::tunables::cost().tdr_steps_ceil,
        };
        let probe = decide::decide_probe(&probe_in);
        if probe.fired {
            self.perf.probe_nonce[vs] = self.perf.probe_nonce[vs].wrapping_add(1);
            self.perf.fe_steps_last[vs] = probe.steps;
            self.perf.fe_iter_frame[vs] = self.perf.frame_idx;
        }
        self.record_decision("probe", vs, &probe_in, &probe);
        let probe_fired = probe.fired;
        ChunkPlan { chunk_range, chunk_idx, probe_fired, pass: chunk_pass || probe_fired }
    }
}
