//! Live refreshes: `LiveRefresh`, split passes, the live ask and verdict, hopeless prices, the split helpers, and the bounded price drop.

use super::*;

impl LiveRefresh {
    /// Passes this verdict renders the frame in (0 = it does not render one).
    pub(crate) fn passes(self) -> u32 {
        match self {
            LiveRefresh::Priced | LiveRefresh::Probe => 1,
            LiveRefresh::Split(k) | LiveRefresh::Reprobe(k) => k,
            LiveRefresh::No => 0,
        }
    }
}

/// Split passes that bring a refresh predicted at `pred_ms` to one displayed frame's share
/// (`LIVE_REFRESH_MS`) each: at least 1. Pure.
pub(crate) fn split_passes(pred_ms: f64) -> u32 {
    let k = (pred_ms / crate::tunables::LIVE_REFRESH_MS).ceil();
    if k.is_finite() && k >= 1.0 { k.min(u32::MAX as f64) as u32 } else { 1 }
}

/// Everything [`live_refresh_verdict`] reads about the frame being built.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LiveAsk {
    /// The view the frame renders — what a price must be about.
    pub(crate) now: crate::PriceView,
    /// Its nominal steps at the size it would render (already fitted under the dispatch ceiling).
    pub(crate) steps: u64,
    pub(crate) frame: u64,
    /// No probe before this frame (`u64::MAX`: none at all — no GPU timestamps to price it with).
    pub(crate) probe_after: u64,
    /// The nominal steps a probe is shrunk to fit — it has no price, so a bound the calibration
    /// vouches for instead. A probe that would shrink past `LIVE_PROBE_MIN_SCALE` measures nothing
    /// useful, so none runs.
    pub(crate) probe_cap: u64,
    /// The linear scale the ceiling fit already applied to `steps` (1.0 = none): any further
    /// shrink for smoothness must keep the product at or above `LIVE_MIN_SCALE`.
    pub(crate) fit: f64,
    /// "Prefer detail while zooming": a refresh dearer than one displayed frame's share renders at
    /// FULL size in split passes, the hold reprojecting the last complete frame meanwhile (the
    /// setting's own contract). Off, it renders every frame, shrunk to the share while that stays
    /// above `LIVE_MIN_SCALE` — a new picture every frame, a little softer.
    pub(crate) prefer_detail: bool,
    /// There is a complete frame to hold while split passes compose (a frozen frame of this view).
    pub(crate) can_split: bool,
    /// The adapter's occupancy knee, px (`calibration::knee_px`, 0 = none known): no split set and
    /// no shrunk frame goes below it (`finest_split`).
    pub(crate) knee_px: u64,
}

/// ⭐⭐LIVE REFRESH (0.3.0-beta.2). A moving df32 frame used to hold and reproject the last complete
/// frame for up to `REFRESH_OCTAVES` / `REFRESH_MAX_SECS`, then rebuild it as a pinned chunk walk
/// cut at every power-of-two iteration band, each pass waiting for its own timestamp — ~16 frames
/// for a 15k-iteration refresh however cheap. A user's frame record at a shallow df32 zoom
/// (1e10–1e70×, 120 Hz): 0 fresh frames a second while the GPU dispatched 30–60, the screen showing
/// frames stretched 1.6–1.9× on average, where direct mode just shallower rendered all 120.
///
/// The rule: render live when this view's last WHOLE refresh — a complete pass — predicts this
/// frame (its GPU ns per nominal step × this frame's nominal steps) at most `LIVE_REFRESH_MS`, one
/// displayed frame's share. A price is the whole frame's cost, the rebase-storm band included,
/// never a chunk sliver's, which is what once turned "fits in one pass" into 350 ms dispatches
/// (see the forced-chunking note at `chunk_over`). A dearer refresh renders in SPLIT passes of at
/// most the share each, up to `LIVE_SPLIT_MAX` of them (`split_passes`) — or, without "prefer
/// detail", every frame shrunk to the share while that stays above `LIVE_MIN_SCALE`. Both count the
/// adapter's occupancy knee (0.3.0-beta.5), under which a pass costs what one at the knee does: a
/// set is priced with it and must stay within `LIVE_SPLIT_SET_MAX_MS` (`split_sets`), and a shrunk
/// frame may not go below it. (0.3.0-beta.2
/// rendered it as ONE pass every `k`th frame instead; a pass longer than a display refresh holds up
/// the frames behind it, which doubled the frames over 20 ms.) Returns the prediction (0 with no
/// price, for the trace) and the linear scale to render a priced frame at (1.0 = as asked). It
/// never licenses a frame past the dispatch CEILING, whatever it predicts: the caller fits `steps`
/// under it first.
///
/// A FRESH price is about THIS view: from the same render mode and navigation epoch (a click-zoom,
/// go-to or bookmark bumps it and could land anywhere, an all-interior view included), within
/// `LIVE_PRICE_MAX_OCT` of this depth and `LIVE_PRICE_FRESH_FRAMES` of this frame. Between glide
/// frames the view magnifies by ~3 %, so interior cannot appear faster than the price can follow.
/// A STALE one (same mode and epoch, within `LIVE_PRICE_STALE_OCT`), or one measured on a frame
/// under `LIVE_PRICE_SIZE_MIN` of this one's pixels, is only an upper bound: it licenses a frame at
/// the share (which re-prices), a full-size REPROBE in split passes when it predicts at most
/// `LIVE_REPROBE_MS`, past that a probe, and past `LIVE_HOPE_X` × `live_max_ms` nothing — both
/// scaled by how dear a frame this adapter can render live at this size (0.3.0-beta.7), and a price
/// that dear still stands after it lapses (`hopeless_price`, the back-off, 0.3.0-beta.8).
/// With NO price for this mode and epoch (a mode switch,
/// a jump), a PROBE measures it: shrunk to `probe_cap`, spaced by `probe_after` — unless that
/// shrink leaves it too small to measure anything (a 29×22 probe read 0.044 ns a step against the
/// full frame's 0.0002). Pure.
pub(crate) fn live_refresh_verdict(price: Option<crate::RefreshPrice>, a: &LiveAsk) -> (LiveRefresh, f64, f64) {
    use crate::tunables::{LIVE_MIN_SCALE, LIVE_REFRESH_MS};
    let turn = a.frame >= a.probe_after;
    // ⭐No ROOM to split (a frame under twice the occupancy knee, `split_room`): no piece of it can
    // cost less than the whole, so nothing here pays for a measurement — no probe, reprobe or split.
    // A price it already has for free (a settled frame's own pass) still licenses a frame at the
    // share, or shrunk to it. On the RX 6800 XT at 1280×800, with only two probes a glide and no
    // live frame, the walk's passes still ran slower after each probe (p90 frame 22 ms, against
    // 19.6 with live refresh off — which matched 0.3.0-beta.3 exactly); 0.3.0-beta.9.
    let room = split_room(a.now.px, a.knee_px);
    let probe = if room && turn && live_fit(a.steps, a.probe_cap, crate::tunables::LIVE_PROBE_MIN_SCALE).is_some() {
        LiveRefresh::Probe
    } else {
        LiveRefresh::No
    };
    if let Some(p) = usable_price(price, a) {
        let pred = p.ns * a.steps as f64 / 1.0e6;
        // ⭐The adapter's occupancy KNEE: below it a pass costs its iterations over the knee's
        // pixels, whatever its own, so a smaller set or a smaller frame is no cheaper. On the RX
        // 6800 XT (knee 524k px) an eighth of a 1262×724 frame took 6–27 ms against 15–27 for the
        // whole; on the RTX 3080 (262k) at 1457×1102 a set costs its share down to sixths (a
        // quarter: 0.250 of the frame), and sevenths and eighths ~0.19.
        let finest = finest_split(a.now.px, a.knee_px);
        // The smoothness shrink: the scale that brings this frame to one displayed frame's share,
        // if the ceiling fit leaves room for it above the floor — and it stays at or over the knee.
        let shrink = (LIVE_REFRESH_MS / pred).sqrt();
        let shrink_ok = !a.prefer_detail
            && shrink * a.fit >= LIVE_MIN_SCALE
            && a.now.px as f64 * shrink * shrink >= a.knee_px as f64;
        let passes = split_passes(pred);
        let v = if price_is_bound(&p, a) {
            // Only a bound. A frame it prices at one displayed frame's share renders, and its
            // reading re-prices; one it prices not far past that is measured at full size, in
            // split passes. Past that, only a probe — the view's cost moves with its REFERENCE as
            // well as its depth (the first df32 frames of a glide ran an escaped reference's
            // rebase storm at ~5× the per-step cost of the ones a second later), so a dear price
            // must not outlive the reference it measured by octaves.
            // Both re-measurements scale with the dearest frame this adapter could render live at
            // this size (`live_max_ms`): on the RX 6800 XT at 1280×800 that is ~12 ms, and bounds
            // of 35–51 ms re-probed every few dozen frames for nothing — each a 20–35 ms frame.
            let k = passes.min(finest);
            let live_max = live_max_ms(a.now.px, a.knee_px);
            let reach = live_max / (crate::tunables::LIVE_SPLIT_MAX as f64 * LIVE_REFRESH_MS);
            let reprobe_ms = crate::tunables::LIVE_REPROBE_MS * reach;
            if pred <= LIVE_REFRESH_MS {
                LiveRefresh::Priced
            } else if room && pred <= reprobe_ms && turn && a.can_split {
                LiveRefresh::Reprobe(k)
            } else if pred <= crate::tunables::LIVE_HOPE_X * live_max {
                probe
            } else {
                LiveRefresh::No // far too dear to hope for: the walk (`hopeless_price`)
            }
        } else if pred <= LIVE_REFRESH_MS {
            LiveRefresh::Priced
        } else if shrink_ok {
            return (LiveRefresh::Priced, pred, shrink);
        } else if let (Some(k), true) = (split_sets(pred, a.now.px, a.knee_px), a.can_split && room) {
            LiveRefresh::Split(k)
        } else {
            LiveRefresh::No // measured dear, and fresh: the hold/pin path is right here
        };
        return (v, pred, 1.0);
    }
    // No usable price — but one that proved this view hopeless still stands (the BACK-OFF).
    if let Some(pred) = hopeless_price(price, a) {
        return (LiveRefresh::No, pred, 1.0);
    }
    (probe, 0.0, 1.0)
}

/// The prediction of the view's last price, however far the zoom has gone since, when it proves
/// the view cannot render live on this adapter at this size: same render mode and navigation epoch,
/// and over `LIVE_HOPE_X` × `live_max_ms`. Such a view earns no probe until one of those changes or
/// the prediction falls under that. Pure.
pub(crate) fn hopeless_price(price: Option<crate::RefreshPrice>, a: &LiveAsk) -> Option<f64> {
    let p = price.filter(|p| p.ns > 0.0 && p.ns.is_finite() && p.at.mode == a.now.mode && p.at.nav == a.now.nav)?;
    let pred = p.ns * a.steps as f64 / 1.0e6;
    (pred > crate::tunables::LIVE_HOPE_X * live_max_ms(a.now.px, a.knee_px)).then_some(pred)
}

/// Room to split a `px`-pixel frame: at least two sets at or over the adapter's occupancy knee
/// (`knee_px`; none known = always). Without it every piece costs about what the whole frame does.
/// The RX 6800 XT (knee 524,288) at 1280×800 has none; the RTX 3080 (262,144) there has 3.6
/// knees' worth. Pure.
pub(crate) fn split_room(px: u64, knee_px: u64) -> bool {
    knee_px == 0 || px >= knee_px.saturating_mul(2)
}

/// The most split passes that still make each set of a `px`-pixel frame cheaper: `LIVE_SPLIT_MAX`,
/// and no more than bring a set down to the occupancy knee (`knee_px`, 0 = none known) — a finer set
/// costs what one at the knee does. At least 1. Pure.
pub(crate) fn finest_split(px: u64, knee_px: u64) -> u32 {
    let cap = crate::tunables::LIVE_SPLIT_MAX;
    match px.checked_add(knee_px.saturating_sub(1)).and_then(|n| n.checked_div(knee_px)) {
        None => cap,
        Some(k) => k.clamp(1, cap as u64) as u32,
    }
}

/// The dearest refresh (ms) a `px`-pixel frame can still render live at, split or whole, on an
/// adapter with occupancy knee `knee_px`: `LIVE_SPLIT_MAX` × `LIVE_REFRESH_MS` (36 ms) with no knee
/// in the way, down to the share itself when not even halves help — exactly the largest price
/// `split_sets` accepts. RTX 3080 at 1457×1102: 36 ms; RX 6800 XT at 1262×724: ~11.8. Pure.
pub(crate) fn live_max_ms(px: u64, knee_px: u64) -> f64 {
    use crate::tunables::{LIVE_REFRESH_MS, LIVE_SPLIT_MAX, LIVE_SPLIT_SET_MAX_MS};
    let finest = finest_split(px, knee_px);
    if finest < 2 {
        return LIVE_REFRESH_MS;
    }
    let floor = if px == 0 { 1.0 } else { (knee_px as f64 / px as f64).min(1.0) };
    (LIVE_SPLIT_MAX as f64 * LIVE_REFRESH_MS).min(LIVE_SPLIT_SET_MAX_MS / (1.0 / finest as f64).max(floor))
}

/// The split a fresh price of `pred_ms` for a `px`-pixel frame renders in, if any: `k` =
/// ⌈pred / `LIVE_REFRESH_MS`⌉ sets (at most `LIVE_SPLIT_MAX`), no finer than `finest_split`, each
/// predicted at pred × max(1/k, knee/px) — the knee's floor — and at most `LIVE_SPLIT_SET_MAX_MS`.
/// `None` for a frame that needs no split, cannot split usefully, or is too dear. Pure.
pub(crate) fn split_sets(pred_ms: f64, px: u64, knee_px: u64) -> Option<u32> {
    let passes = split_passes(pred_ms);
    if !(2..=crate::tunables::LIVE_SPLIT_MAX).contains(&passes) {
        return None;
    }
    let k = passes.min(finest_split(px, knee_px));
    let floor = if px == 0 { 1.0 } else { (knee_px as f64 / px as f64).min(1.0) };
    let set_ms = pred_ms * (1.0 / k as f64).max(floor);
    (k >= 2 && set_ms <= crate::tunables::LIVE_SPLIT_SET_MAX_MS).then_some(k)
}

/// The price a reading of `read_ns` per nominal step sets for a pass at `at`, against the view's
/// current price `old`: at most `LIVE_PRICE_DROP_MAX` cheaper than an `old` about the same view
/// (same mode and navigation epoch, within `LIVE_PRICE_STALE_OCT`), any amount dearer, and as read
/// for any other view. Pure.
pub(crate) fn bounded_price_drop(old: Option<crate::RefreshPrice>, read_ns: f64, at: crate::PriceView) -> f64 {
    match old {
        Some(p)
            if p.ns > 0.0
                && p.ns.is_finite()
                && p.at.mode == at.mode
                && p.at.nav == at.nav
                && (p.at.l2 - at.l2).abs() <= crate::tunables::LIVE_PRICE_STALE_OCT =>
        {
            read_ns.max(p.ns / crate::tunables::LIVE_PRICE_DROP_MAX)
        }
        _ => read_ns,
    }
}

/// The price, if it is about this view at all: same render mode and navigation epoch, within
/// `LIVE_PRICE_STALE_OCT` of this depth (see [`live_refresh_verdict`]). Pure.
fn usable_price(price: Option<crate::RefreshPrice>, a: &LiveAsk) -> Option<crate::RefreshPrice> {
    price.filter(|p| {
        p.ns > 0.0
            && p.ns.is_finite()
            && p.at.mode == a.now.mode
            && p.at.nav == a.now.nav
            && (p.at.l2 - a.now.l2).abs() <= crate::tunables::LIVE_PRICE_STALE_OCT
    })
}

/// A usable price that only BOUNDS this frame: stale (past `LIVE_PRICE_MAX_OCT` or
/// `LIVE_PRICE_FRESH_FRAMES`), or measured on a much smaller frame, which is dearer per step than
/// this one will be (a 0.4-scale probe priced a glide's frames at 33 ms that ran at 7 ms full size).
/// Pure.
fn price_is_bound(p: &crate::RefreshPrice, a: &LiveAsk) -> bool {
    let fresh = (p.at.l2 - a.now.l2).abs() <= crate::tunables::LIVE_PRICE_MAX_OCT
        && a.frame.saturating_sub(p.frame) <= crate::tunables::LIVE_PRICE_FRESH_FRAMES;
    let small = (p.at.px as f64) < a.now.px as f64 * crate::tunables::LIVE_PRICE_SIZE_MIN;
    !fresh || small
}

/// Why a moving df32 frame did not render live — `FRACTADYNE_TRACE=live` prints each once when it
/// starts to apply (`Perf::live_no`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum LiveNo {
    /// The frame does not fit the dispatch ceiling above `LIVE_MIN_SCALE`.
    OverCeiling = 1,
    /// No price, and no GPU timestamps to price a probe with.
    NoTiming,
    /// No price; the next probe waits for its frame (`probe_after`).
    ProbeWaits,
    /// No price, and a probe under its bound (`probe_cap`) would shrink past `LIVE_PROBE_MIN_SCALE`.
    ProbeTooSmall,
    /// Only a bound, predicting too much for a frame, and a reprobe not due or past `LIVE_REPROBE_MS`.
    BoundTooDear,
    /// Measured, fresh, and dearer than `LIVE_SPLIT_MAX` passes (or no complete frame to hold).
    MeasuredDear,
    /// Measured and fresh, within `LIVE_SPLIT_MAX` passes, but the occupancy knee keeps its sets
    /// dearer than `LIVE_SPLIT_SET_MAX_MS` (`split_sets`).
    UnderKnee,
    /// No usable price, but a lapsed one proved the view hopeless (`hopeless_price`): no probe.
    BackedOff,
    /// The frame is under twice the occupancy knee (`split_room`): no probe, reprobe or split —
    /// only a price it already has may license a frame at the share.
    NoSplitRoom,
}

/// Why [`live_refresh_verdict`] said `No` to `a`. Pure.
pub(crate) fn live_no_reason(price: Option<crate::RefreshPrice>, a: &LiveAsk) -> LiveNo {
    if !split_room(a.now.px, a.knee_px) {
        return LiveNo::NoSplitRoom;
    }
    match usable_price(price, a) {
        Some(p) if price_is_bound(&p, a) => LiveNo::BoundTooDear,
        Some(p) => {
            let pred = p.ns * a.steps as f64 / 1.0e6;
            if split_passes(pred) <= crate::tunables::LIVE_SPLIT_MAX
                && split_sets(pred, a.now.px, a.knee_px).is_none()
            {
                LiveNo::UnderKnee
            } else {
                LiveNo::MeasuredDear
            }
        }
        None if hopeless_price(price, a).is_some() => LiveNo::BackedOff,
        None if a.probe_after == u64::MAX => LiveNo::NoTiming,
        None if a.frame < a.probe_after => LiveNo::ProbeWaits,
        None => LiveNo::ProbeTooSmall,
    }
}

/// The nominal steps a live PROBE may carry under `bound`, the per-dispatch bound this view's own
/// passes already run at: all of it when a probe that size stays at or over the occupancy knee
/// (`knee_px`, 0 = none), else nothing. Below the knee a dispatch costs its iterations over the
/// knee's pixels, whatever its own (`calibration`), so a probe of `iter` iterations carries at least
/// `knee_px × iter` steps' worth of worst case, and shrinking it further buys nothing. Pure.
pub(crate) fn probe_walk_bound(bound: u64, iter: u32, knee_px: u64) -> u64 {
    if bound >= knee_px.saturating_mul(iter.max(1) as u64) {
        bound
    } else {
        0
    }
}

/// Nominal steps of one pass over the whole ask: every one of `spx`·ss² texels, or one of `split`
/// checkerboard sets of them (`split` ≤ 1 = all). The ONE formula for both the count a pass carries
/// to the GPU (and gets back with its timing) and the one the price ring records it under — they
/// must agree exactly for a reading to price anything. Pure.
pub(crate) fn full_pass_steps(spx: u64, ss: u32, iter: u32, split: u32) -> u64 {
    spx.saturating_mul((ss as u64).saturating_mul(ss as u64)).saturating_mul(iter.max(1) as u64)
        / split.max(1) as u64
}

/// Fit a live frame's nominal `steps` under `cap`: the linear scale to render at (1.0 when it
/// fits), or `None` when fitting would shrink it past `floor` (`LIVE_MIN_SCALE` for a priced frame
/// — a stretched fresh frame no sharper than the held one; `LIVE_PROBE_MIN_SCALE` for a probe).
/// Pure.
pub(crate) fn live_fit(steps: u64, cap: u64, floor: f64) -> Option<f64> {
    if steps <= cap {
        return Some(1.0);
    }
    let s = (cap as f64 / steps as f64).sqrt();
    (s >= floor).then_some(s)
}

#[cfg(test)]
#[path = "../../tests/unit/render/live_refresh/live_refresh_tests.rs"]
mod live_refresh_tests;

/// Fold one drained escape-range reading into the auto-normalization state. Chunked frames
/// report the escape range OF ONE PASS's iteration band, not of the whole frame — feeding those
/// straight into the EMA made the palette window follow the LAST few bands of a settled walk:
/// when the tail bands contained escapes the window collapsed onto the top of the range and the
/// whole exterior rendered FLAT; when they did not, an earlier wider window survived and the
/// same view rendered its true noise. (Field report: "near this minibrot it sometimes resolves
/// to noise or a flat coloring" — same neighborhood, nondeterministic by escape distribution.)
/// So: readings ACCUMULATE (min-min/max-max) while a progression is mid-flight, and the EMA is
/// fed once, with the whole-ask range, when it completes — which is also exactly one feed per
/// settled frame in the un-chunked case, the pre-walk behavior.
/// What a live-normalization reading may do to the mapping, given where the view stands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NormFeed {
    /// Motion: chase the reading with the EMA, exactly the pre-hold behavior — a dive's
    /// mapping glides instead of snapping per frame.
    Chase,
    /// First settled reading of this view signature: adopt the whole-frame reading OUTRIGHT
    /// and lock. One α=0.3 feed would leave the mapping 70% at the previous view's range;
    /// the first settled full-res reading is exactly what the offline anchors measure.
    Adopt,
    /// Same signature, already decided: the mapping is HELD — the reading is discarded, so
    /// ss-ramp stages, settle tiles and chunked-walk refreshes stop re-mapping the picture
    /// under the user ("re-mapped, not sharpened" — the user report this closes).
    Hold,
}
