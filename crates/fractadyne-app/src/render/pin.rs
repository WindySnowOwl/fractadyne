//! The pinned refresh: the live iteration budget, seed evidence, `PinnedRefresh`, overtaken builds, the same-reference test, the aux lanes, and the pin's inputs, stop and policy tests.

use super::*;

/// The LIVE pixel iteration count for a frame — THE single source of truth for both the dispatch
/// (`gpu_iter`) and the boost probe's staleness gate (`budget_now`). These used to be two copies
/// of the same formula in one function, and the A1 comment warned that changing one without the
/// other silently discards every maxiter-counter reading as stale (the armed value no longer
/// matches) and freezes the adaptive boost. Now they cannot drift.
///
/// `explicit` (auto-iter OFF) is an instruction, not a request: the user's Iterations box and a
/// tour keyframe's `max_iter` both mean THIS count — no depth cap, no boost multiplier. This was
/// A1's remaining half ("an explicit iteration count is silently overridden": 10,000,000 in the
/// UI rendered as `iter 82,741`). It could not ship before v0.2.40-beta.49/50 because an honored
/// count raises the reference ask past `LIVE_REF_CAP`, where the old freeze guard refused the
/// build and pixels stayed clamped short (the measured 1e61 42.1% → 100% black regression);
/// freeze guard v2 installs long partials, so an explicit ask can actually be served. In auto
/// mode nothing changes: the zoom-appropriate cap × the adaptive boost, exactly as before.
pub(crate) fn live_iter_budget(eff_iter: u32, log2mag: f64, boost: f64, explicit: bool) -> u32 {
    let capped = eff_iter.min(crate::MAX_ITER_LIMIT);
    if explicit {
        return capped;
    }
    capped.min(((zoom_iter_cap(log2mag).max(256) as f64) * boost) as u32)
}

/// Is the view's cached reference evidence for the iteration climb's seed
/// (`decide::IterInputs::ref_escaped`)? Only an INSTALLED reference (`ref_pt`), on a PERTURBATION
/// view, whose orbit ended on its own. `invalidate_refs` drops `ref_pt` when the view is replaced but
/// leaves the orbit's length and tail in the cache, and a direct view renders without a reference at
/// all, so either way the cache describes somewhere else. Measured 2026-10-26: a Home reached from
/// 2^1663 ran at 116,901 iterations (that reference's length) instead of 2,000, and the user's Home,
/// reached from an unusable view at 2^1214, at 6,330 — which the next 100× click carried as ×3.2.
pub(crate) fn seed_evidence(perturbation: bool, installed: bool, partial: bool, escaped: bool) -> bool {
    perturbation && installed && !partial && escaped
}

/// The adaptive-boost value that makes `zoom_iter_cap × boost` reach the reference-orbit length —
/// the per-location budget SEED (see the "seed the boost from the reference" block in
/// `build_params`). `zoom_iter_cap` is a straight line in depth and badly under-budgets hard fields
/// (a minibrot at any depth needs far more than 256/octave, which is the very reason tour keyframes
/// carry explicit budgets); the reference orbit we already built for a settled view is instead a
/// direct estimate of the iterations pixels here need, because no pixel can outrun the orbit.
///
/// Clamped to `[1.0, ITER_BOOST_MAX]`: it is a floor, never lowering the boost the climb has
/// reached, and never past the ceiling the climb itself respects. `ref_len` is in SAMPLES
/// (`iters + 1`); the off-by-one is immaterial to a boost seed. A non-positive or non-finite
/// `zoom_cap` (never produced by `zoom_iter_cap`, which floors at 256) yields no seed.
///
/// ⛔⛔**ONLY AN ESCAPED ORBIT'S LENGTH IS EVIDENCE.** "No pixel can outrun the orbit" holds only
/// when the orbit ENDED ON ITS OWN. A reference whose center never escapes stops at the length we
/// ASKED for — `ref_build_iter = gpu_iter.max(eff_iter) + 32·256` — so its length measures the
/// budget, not the location, and seeding from it is a loop: a big budget builds a long reference,
/// which seeds a big budget. Verified 2026-09-17 on `--uitest` step 30, the canonical Seahorse
/// landmark (a near-Misiurewicz point, so the orbit does NOT escape) at **1e6×**: the budget
/// settled at **1,004,384** against a reference of **1,012,577** — the two agreeing to 1% IS the
/// bug — where **5,000** iterations renders a pixel-identical picture. The live view paid ~140×
/// the work and showed a flat frame while it ground through it (the offline render of that frame
/// takes 139 s at 640×400; at 5,000 it takes 0.2 s).
///
/// ⭐The motivating case is untouched because it escapes: the 6.3e63× spar's reference **escapes at
/// 256,753**, which genuinely is "what pixels here need", and still seeds. A non-escaping deep
/// view simply climbs the ordinary ×2.5 probe instead — two steps from a 48k cap to 256k — under
/// the measured capped-fraction loop that owns termination.
pub(crate) fn boost_seed_from_reference(ref_len: u32, zoom_cap: f64, escaped: bool) -> f64 {
    if !escaped || !(zoom_cap > 0.0) {
        return 1.0;
    }
    (ref_len as f64 / zoom_cap).clamp(1.0, crate::ITER_BOOST_MAX)
}

/// A PINNED REFRESH (option C, design/mode2-chunking.md §10-§11): one refresh of a chunked view,
/// spread across frames at the view captured when the refresh came due, while the display keeps
/// reprojecting the previous COMPLETE frozen texture. Everything a resumed pass depends on is
/// captured here, because the resume contract is absolute: pass k+1 may only ever run against the
/// exact view, ask, geometry and reference that pass k stored its state under.
///
/// The progression's cursor deliberately lives where it always did (`Perf::chunk_cursor` /
/// `chunk_idx`) — the pin only stops the interacting reset from firing, which is the entire
/// mechanical fix for the §9 motion regression.
#[derive(Clone)]
pub(crate) struct PinnedRefresh {
    pub(crate) center_bf: [fractadyne_core::BigFloat; 2],
    pub(crate) center: (f64, f64),
    pub(crate) span: (fractadyne_core::FloatExp, fractadyne_core::FloatExp),
    pub(crate) magnification: f64,
    pub(crate) log2mag: f64,
    /// The view's rotation its passes render at (design/view-rotation.md): a turn stops it
    /// ([`PinStop::Turn`]), and an adopted pin's frame is held at this angle (`RefCache::frozen_rot`).
    pub(crate) rotation: f64,
    /// The custom formula's values its first pass drew. ⛔The walk's identity has the values, but a
    /// pin skips its test, so a pass on others would go on from this one's state
    /// (`value_refresh`). Only recorded so far.
    pub(crate) values: u64,
    /// A VALUE REFRESH (stage 3): started because the picture on screen was not of the values the
    /// view draws (`value_refresh::wants_picture`). Only these are held to stage 3's limits.
    pub(crate) value: bool,
    pub(crate) upp_l2: f64,
    /// The caller's iteration appetite at pin time (substituted as the frame's `eff_iter`).
    pub(crate) eff_iter: u32,
    /// The derived ask every pass targets — completion is `chunk_cursor >= gpu_iter`.
    pub(crate) gpu_iter: u32,
    /// FINAL iterate geometry (post motion-scale), not the panel size — the one every pass of the
    /// pin's walk renders, so its identity does not move (`frame_plan::Resolution`).
    pub(crate) resolution: Resolution,
    /// The panel-size PARAM at pin time: a resize re-scales everything downstream, so it abandons.
    pub(crate) panel: [u32; 2],
    pub(crate) ss: u32,
    /// Reference identity at pin time. Any change (install, extension) abandons: a pass must
    /// never resume `ref_n` against a different orbit than the one that stored it (the §8 hazard).
    pub(crate) orbit_id: u64,
    pub(crate) orbit_len: u32,
    /// The reference POINT at pin time. An install that keeps the point and only EXTENDS the orbit
    /// (or re-installs it with fresh tables) leaves every stored `ref_n` valid — bignum iteration
    /// is deterministic, so the new orbit's prefix IS the old orbit — and such a pin continues
    /// instead of abandoning (`pin_verdict`, `same_point`). A different point is another orbit
    /// and still abandons.
    pub(crate) ref_pt: Option<[fractadyne_core::BigFloat; 2]>,
    /// Its reference was truncated short of its ask when it started (`ref_clamps`): its pixels
    /// stop at the reference's end, so an interior pixel may be the cut-off rather than the set.
    pub(crate) clamped: bool,
    pub(crate) started_frame: u64,
    /// ⭐A SPLIT live refresh (`LiveRefresh::Split`, 0.3.0-beta.3) when > 1: this many checkerboard
    /// passes of the WHOLE ask, one per frame (`MandelbrotParams::split`), each an even share of the
    /// frame's cost; 0 = a chunked walk, as before. Its progress is `split_next` passes dispatched —
    /// not the chunk cursor — and it is complete by construction when every set has run: each pixel
    /// ran the full ask in its pass, exactly as in a single live pass.
    pub(crate) split: u32,
    pub(crate) split_next: u32,
}

/// Is `res` the reference already installed in `vc` — same point, same length and completeness,
/// same tables, and no more precise than what is there? Installing it would change nothing the
/// shader reads and would still bump `orbit_id` (abandoning any pinned refresh) and re-upload the
/// orbit. `bla_dc_max_log2` compares `-inf` to `-inf` as equal (no tree on either side); a NaN
/// never compares equal, which errs toward installing.
/// ⭐A REACTIVE BUILD OVERTAKEN WHILE IT RAN (2026-10-17): the stale-clobber guard's same-length
/// case (`install_recompute_now` drops an older result only when it is also SHORTER). In a deep
/// 4× glide the reactive build is spawned as the BLA's lag passes 1.1, sized for the view at that
/// moment, and runs ~0.3 s at 2^280 while the view moves ~0.75 octaves; meanwhile the lookahead
/// installs a slot at lag ~0.9. The reactive result then landed on top of it at lag ~1.86, past
/// `DEEP_LAG_HOLD`: every frame froze, the running pin was abandoned (`Froze`), and the lag spawned
/// the next such build — measured on the (49,3) spiral at 2^277–2^280, 16–18 frozen frames after
/// each install, the picture on screen up to 1.9 octaves behind the view.
///
/// Dropped when it is OLDER than the installed reference (`older`: spawned before it was installed),
/// of the same point and tables, carries nothing the installed one lacks (`carries_more`: a longer
/// or more precise orbit, or a complete one where the installed is partial), and the installed BLA
/// fits the view NOW better: a fresh BLA sits at lag 1 (built with one octave of headroom), so the
/// one nearer 1 serves the view. Measured against the view, not "deeper is better", so a zoom-out's
/// shallower build still lands.
pub(crate) fn reactive_build_overtaken(
    older: bool,
    same_point: bool,
    carries_more: bool,
    installed_lag: f64,
    arriving_lag: f64,
) -> bool {
    older
        && same_point
        && !carries_more
        && installed_lag.is_finite()
        && arriving_lag.is_finite()
        && (installed_lag - 1.0).abs() < (arriving_lag - 1.0).abs()
}

#[cfg(test)]
#[path = "../../tests/unit/render/pin/overtaken_tests.rs"]
mod overtaken_tests;

pub(crate) fn same_reference(vc: &crate::RefCache, res: &RecomputeResult, orbit_stats: crate::StatSet) -> bool {
    vc.ref_pt.as_ref() == Some(&res.rp)
        // ⛔A custom formula's values are another orbit, though they leave the point and often the
        // length as they were. Until `VALUE_REFRESH` a change of them always dropped the reference
        // first.
        && vc.ref_values == res.custom
        && vc.orbit_len == res.orbit_len
        && vc.partial == res.partial
        && vc.orbit_prec >= res.prec
        && vc.bla_dc_max_log2 == res.bla_dc_max_log2
        && same_aux_lanes(
            orbit_stats,
            (vc.bla_stripe_freq, vc.bla_stripe_tail),
            vc.bla_trap,
            (res.bla_stripe_freq, res.bla_stripe_tail),
            res.bla_trap,
        )
}

/// Whether two BLA trees' aggregate lanes agree for a frame that accumulates `orbit_stats`: the
/// stripe frequency each was built with while the stripe is accumulated, the trap shape while the
/// trap is. A lane nothing reads cannot make two trees differ (B2; the triangle-inequality lane is the
/// reference's own and never differs).
pub(crate) fn same_aux_lanes(
    orbit_stats: crate::StatSet,
    a_stripe: (f64, f64),
    a_trap: Option<crate::Trap>,
    b_stripe: (f64, f64),
    b_trap: crate::Trap,
) -> bool {
    // The stripe's lanes carry the orbit's shape's sums when it is accumulated (F3).
    let lane = orbit_stats.has(crate::Stat::Stripe) || orbit_stats.has(crate::Stat::Shape);
    (!lane || a_stripe == b_stripe)
        && (!orbit_stats.has(crate::Stat::Trap) || a_trap == Some(b_trap))
}

/// The coloring's part of what an iteration's output depends on (`settings_hash`): the set it
/// accumulates and the parameters of the statistics in it, as the GPU `IterKey` keys them. Not the
/// method on screen, which only the color pass reads.
pub(crate) fn iter_coloring_hash(
    orbit_stats: crate::StatSet,
    stripe_freq: f32,
    stripe_tail: bool,
    stripe_tail_len: u32,
    trap: crate::Trap,
    h: &mut impl std::hash::Hasher,
) {
    use std::hash::Hash;
    orbit_stats.hash(h);
    // The stripe's parameters, or the orbit's shape's on the same lane (F3: its kind as the lane
    // parameter, `bla_lane_freq`, and its tail).
    if orbit_stats.has(crate::Stat::Stripe) || orbit_stats.has(crate::Stat::Shape) {
        stripe_freq.to_bits().hash(h);
        stripe_tail.hash(h);
        stripe_tail_len.hash(h);
    }
    if orbit_stats.has(crate::Stat::Trap) {
        trap.key_bits().hash(h);
    }
}

/// Whether view cache `vc`'s BLA tree was built for other parameters than the live ones of a
/// statistic the frame accumulates (the stripe frequency, the trap shape): then its aggregate lanes
/// must be patched or the tree withheld.
pub(crate) fn aux_lanes_stale(
    orbit_stats: crate::StatSet,
    stripe_freq: f32,
    stripe_tail_alpha: f64,
    trap: crate::Trap,
    vc: &crate::RefCache,
) -> bool {
    ((orbit_stats.has(crate::Stat::Stripe) || orbit_stats.has(crate::Stat::Shape))
        && ((stripe_freq as f64 - vc.bla_stripe_freq).abs() > 1.0e-9 || stripe_tail_alpha != vc.bla_stripe_tail))
        || (orbit_stats.has(crate::Stat::Trap) && Some(trap) != vc.bla_trap)
}

/// The per-frame inputs `pin_verdict` decides on — plain copyable data so the decision table is a
/// pure function with its own tests (`mod pin_policy`), not an untested inline comparison.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PinInputs {
    pub(crate) interacting: bool,
    /// The caller passed a pan-reprojection this frame — the frame will not iterate.
    pub(crate) caller_reproject: bool,
    /// |live log2mag − pin log2mag|, octaves.
    pub(crate) drift_oct: f64,
    /// |live center − pin center| in live view-spans (max over the two axes).
    pub(crate) pan_spans: f64,
    pub(crate) orbit_id: u64,
    pub(crate) orbit_len: u32,
    /// The installed reference is at the pin's reference POINT (see `PinnedRefresh::ref_pt`).
    pub(crate) same_point: bool,
    pub(crate) panel: [u32; 2],
    pub(crate) frame_idx: u64,
    /// The view's chunk cursor (the pin's progress lives in the ordinary cursor slot).
    pub(crate) cursor: u32,
    /// When the picture may replace the screen (see `RefreshPolicy`).
    pub(crate) policy: RefreshPolicy,
    /// Does a reading of THIS pin's render show detail? `None` = none has arrived yet.
    pub(crate) detail: Option<bool>,
    /// The latest reading of this pin covers its completing pass (cursor ≥ ask).
    pub(crate) reading_final: bool,
    /// The escaped count stopped growing between the last two readings of this pin.
    pub(crate) converged: bool,
    /// The walk passed the view's last known escape-range top, with margin.
    pub(crate) past_range_top: bool,
    /// How far the live view has turned from the pin's angle, degrees, `[0, 180]`: its passes run
    /// at the pin's own angle, and past `PIN_ABANDON_DEGREES` the turned frame leaves too much of
    /// the screen uncovered.
    pub(crate) turn_deg: f64,
}

/// Why a pinned refresh stopped without adopting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PinStop {
    /// Interaction ended with the progression incomplete — the settled path recomposes from
    /// scratch, and its progressive partials are the accepted settled UX.
    Settled,
    /// The reference changed (install or extension) — resume state is for another orbit.
    Orbit,
    /// The custom formula's values are no longer the pin's (`VALUE_REFRESH`,
    /// `value_refresh::must_stop`). Not one of [`pin_verdict`]'s: decided before it is asked.
    Values,
    /// A VALUE REFRESH's pass ran past the pin gate's wait, or value refreshes are cut out (stage 3,
    /// `value_refresh` limits 1 and 3). Not one of [`pin_verdict`]'s either.
    Limit,
    /// The live view zoomed past `PIN_ABANDON_OCTAVES` — re-pin at the live view instead.
    Drift,
    /// The live view panned the pinned content out of the picture.
    Pan,
    /// The panel resized.
    Panel,
    /// `PIN_MAX_FRAMES` without completing — measurements stopped resolving; re-pin.
    Age,
    /// The caller supplied a pan-reprojection: this frame will not dispatch a pass.
    CallerReproject,
    /// The walk completed and its own reading says NOT ONE pixel escaped: the picture at this
    /// ask is a flat interior color. The hold stays; adopting it would put that color on screen.
    Blank,
    /// A frame from the second GPU on screen shows the live view at least as well as the pin's
    /// could (`motion_worker::frame_quality`): the pin's work could never reach the screen.
    Superseded,
    /// The view turned past `PIN_ABANDON_DEGREES` from the pin's angle (design/view-rotation.md
    /// R4b): the pin's passes run at its own angle and the display turns its frame, but so far
    /// turned it leaves much of the screen uncovered. A finished walk still adopts, held turned.
    Turn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PinVerdict {
    /// The progression completed: latch the PIN's view as the frozen frame and drop the gate —
    /// the reveal is the ordinary reproject of the now-complete texture. Checked before every
    /// abandon reason on purpose: a finished progression adopts even at the settle edge or past
    /// the drift threshold (the work is done; discarding it buys nothing).
    Adopt,
    /// The walk is short of its ask but the PICTURE is done (`RefreshPolicy::Converged`): its
    /// escaped count stopped growing between two readings, or it passed the view's known escape
    /// range — and a reading proves it has detail. Latched exactly like `Adopt`; counted apart.
    AdoptConverged,
    Continue,
    Stop(PinStop),
}

/// When a pinned refresh may replace the picture on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RefreshPolicy {
    /// Only a walk that reached its full ask — every pixel decided (the autopilot's Quality
    /// priority, and every manual glide).
    Full,
    /// As soon as the walk's picture has stopped changing (the autopilot's Speed priority). At a
    /// user's 2^584 dive the view's escapes all lie below ~4,400 iterations and the ask is 155k:
    /// the last 150k only confirm interior pixels, at 35× the cost of the picture.
    Converged,
}

/// Does a frame's escaped-pixel reading amount to a picture? The blank frame this guards
/// against has ZERO escaped pixels (a walk that never reached the view's first escape resolves
/// every pixel to the interior color); the threshold above zero is noise margin for a
/// subsampled/clipped frame, low enough that a single thin filament in an otherwise interior
/// view still counts as detail.
///
/// ⚠`escaped` arrives SAMPLED on a 4×4 grid and scaled back up by
/// `fractadyne_gpu::ESC_COUNT_SUBSAMPLE`, so its resolution is 16 pixels, not one. Both questions
/// asked here survive that: an empty frame has nothing on the grid either, and the 0.1% floor on
/// a 1676×1295 ss=2 frame is 8,680 pixels, of which ~542 land on the grid. A frame carrying fewer
/// than 16 escaped pixels in total now reads as blank, which is the correct answer for a picture.
pub(crate) fn content_has_detail(escaped: u32, px: u32) -> bool {
    px > 0 && escaped as f64 >= (px as f64 * CONTENT_MIN_ESCAPED).max(1.0)
}

/// Does a render against this reference stop short of its ask? A `partial` reference ends at
/// `orbit_len - 1` iterations (`live_ref_fields` clamps the count there), and a pixel still running
/// at its end is drawn as interior.
pub(crate) fn ref_clamps(partial: bool, orbit_len: u32, ask: u32) -> bool {
    partial && orbit_len.saturating_sub(1) < ask
}

/// The least share of a frame's pixels that must escape for a frame its cut-off reference clamped
/// to count as a picture while the autopilot dives (`clamped_blackout`). Under a cut-off reference
/// an interior pixel may be real or the cut-off, and nothing tells which: at 0.5 a frame about half
/// black passed, and the stepped dive's next jump magnified its black center for 0.6 s (a
/// Misiurewicz dive at 2^1512, 2026-11-01). Holding it back costs a short hold for the reference.
pub(crate) const CLAMPED_MIN_ESCAPED_SHARE: f64 = 0.9;

/// A frame rendered against a reference cut off short of its ask (`clamped`, `ref_clamps`) in which
/// most pixels did not escape: its black is as likely the cut-off as the set. The autopilot holds
/// its last valid frame instead (the user, 2026-11-01: "hold on the last valid frame before
/// drawing a mostly black frame"). The case: a 145-px refresh at 2^1034, 39% escaped, adopted, and
/// the stepped dive's next jump magnified its interior center into a black screen for ~0.3 s. A
/// mostly interior frame whose reference reaches its ask is a real view (a minibrot) and shows.
pub(crate) fn clamped_blackout(clamped: bool, escaped: u32, px: u32) -> bool {
    clamped && px > 0 && (escaped as f64) < px as f64 * CLAMPED_MIN_ESCAPED_SHARE
}

/// Is a render COMPLETE by construction — verified as a picture before its reading lands? Not a
/// pin's pass or its start (`pinned`), not a walk short of its ask, not a placeholder without a
/// reference (`has_ref`; direct mode needs none) — and, W6 (U19), not a render the shader ran to a
/// CAP short of the ask (`shader_iter < gpu_iter`: a partial reference stops at `orbit_len - 1`).
/// "Complete" used to mean complete for whatever count the shader ran, so a capped, all-interior
/// frame was a verified picture. A render complete at its true ask that shows nothing escaped is
/// an honest picture of an interior view, and stays verified: refusing it would refuse the
/// reuse-hold at every interior view, the costliest frames there are, and widen
/// `CONTENT_MIN_ESCAPED`'s reach (U57) for no picture gained.
pub(crate) fn complete_by_construction(
    pinned: bool,
    chunk_range: Option<[u32; 2]>,
    gpu_iter: u32,
    shader_iter: u32,
    has_ref: bool,
) -> bool {
    !pinned && chunk_range.is_none_or(|[s, e]| s == e || e >= gpu_iter) && has_ref && shader_iter >= gpu_iter
}

/// May the reuse-hold reproject the live texture (W6, U20)? Only a verified picture
/// ([`ContentTrack::live_verified`]) of the view the app believes it is
/// ([`ContentTrack::live_pixels_ok`] against the GPU's `reported` stamp).
pub(crate) fn reuse_source_ok(ct: &ContentTrack, reported: u64) -> bool {
    ct.live_verified() && ct.live_pixels_ok(reported)
}

/// W6 (design/live-render-robustness.md §7.6, gate 1): what the provenance gate counts, per view.
/// Every count but `checked` and `settled_discards` is held to zero — by `--motiontest` A7 over the
/// session, and by logcheck, since each is also an always-on log line.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ProvTally {
    /// GPU budget readings applied, and those whose provenance named a frame at which the GPU ran
    /// no pass for this view (`fractadyne_gpu::MandelbrotParams::ran_out`): a reading attributed to
    /// work that never ran (U14).
    pub(crate) checked: u64,
    pub(crate) unran: u64,
    /// Holds the GPU's display gate served although the app had not verified them (U59; impossible
    /// while the gate requires `hold_verified` — this is the check that it still does).
    pub(crate) unverified_served: u64,
    /// MAXITER readings the climb JUDGED although the shader ran to a count other than the ask (U54).
    pub(crate) judged_capped: u64,
    /// Settled MAXITER readings discarded in a row, now; and the times such a run reached
    /// [`CLIMB_STARVE_READS`] — a probe whose every reading another rule discards never terminates
    /// (P13), and a gate counting only the readings it applied would be green exactly then.
    pub(crate) settled_discards: u32,
    pub(crate) climb_starved: u64,
}

/// Settled MAXITER readings discarded in a row that count as a starved climb ([`ProvTally`]). A
/// settled hold discards ONE after each raise (the reading of the old ask, already in flight; RTX
/// 3080, the 9.3e78 minibrot zoomtest, W6); a glide discards dozens, but motion resets the climb and
/// the run with it.
pub(crate) const CLIMB_STARVE_READS: u32 = 8;

/// Has a chunked walk's picture stopped changing between two readings of the SAME render? The
/// later reading must come from a pass well past the earlier one (`CONVERGE_CURSOR_GROWTH`, and
/// at least a floor pass further — one more pass at a tiny license proves nothing) and add no
/// more than `CONVERGE_TOLERANCE` of the escaped pixels seen so far (plus a per-frame allowance
/// for the odd straggler). Escapes are monotonic through a walk, so this is a one-sided test.
pub(crate) fn content_converged(prev: &ContentReading, last: &ContentReading) -> bool {
    if prev.tag != last.tag || last.cursor <= prev.cursor {
        return false;
    }
    let far_enough = last.cursor as f64
        >= (prev.cursor as f64 * CONVERGE_CURSOR_GROWTH).max(prev.cursor as f64 + 256.0);
    let grew = last.escaped as f64 - prev.escaped as f64;
    let allowed = prev.escaped as f64 * CONVERGE_TOLERANCE + last.px as f64 * CONVERGE_TOLERANCE_PX;
    far_enough && grew <= allowed
}

/// What the app knows about the CONTENT of one view's textures — the live iteration G-buffer and
/// the hold snapshot — from the escaped-pixel readings the GPU sends back.
///
/// ⭐⭐**A frame is shown, or snapshotted, only when it is known to carry a picture.** Nothing in
/// the pipeline used to check: the display served whatever the last dispatch resolved, and the
/// hold copied whatever the texture held at the moment a pin started. Lined up against a user's
/// recording (2026-09-20, an autopilot dive from 2^584 at 4×): 35% of the frames were one flat
/// color — black where a walk had not reached the view's first escape, a palette color where
/// the previous frame's center had been magnified 30–80× — and the "flashing" was the
/// alternation between those and the occasional crisp frame. The readings land 2–3 frames after
/// their render, like every readback, so the verdict is attached to the RENDER (`ContentReading::tag`)
/// and compared with what the texture holds NOW (`live_tag`), never assumed for the frame in
/// flight.
#[derive(Clone, Debug, Default)]
pub(crate) struct ContentTrack {
    /// Tag of the render whose pixels the LIVE texture holds (stamped at every dispatch).
    pub(crate) live_tag: u64,
    /// That render was COMPLETE for its ask by construction (an unchunked frame, or a walk's
    /// completing pass) with a real reference behind it — verified without waiting for a reading.
    /// ⭐Complete at the ASK, not at a cap ([`complete_by_construction`], U19).
    pub(crate) live_complete: bool,
    /// W6: the view the live texture's pixels are, as the app believes: the `pos_sig` of the render
    /// that set `live_tag`, or the stamp an adopted worker frame was named with. Held against the
    /// GPU's own account (`MandelbrotParams::pixels_stamp_out`) by [`Self::live_pixels_ok`].
    pub(crate) live_stamp: u64,
    /// The latest reading, whatever render it describes.
    pub(crate) last: Option<ContentReading>,
    /// The reading before `last`, if it described the same render (the convergence pair).
    pub(crate) prev_same: Option<ContentReading>,
    /// Width in base px of the picture in the live texture, and of the one in the hold snapshot (what
    /// `live_w` was when it was taken, or a worker frame's own).
    pub(crate) live_w: u32,
    pub(crate) hold_w: u32,
    /// The hold snapshot was taken from a verified live texture.
    pub(crate) hold_verified: bool,
    /// Pinned walks that completed blank, in a row (the autopilot's dead-end signal).
    pub(crate) blank_walks: u32,
    /// `app_micros()` of the last adoption, and the EMA of the seconds between adoptions — what
    /// the autopilot's Quality priority paces the zoom against.
    pub(crate) adopt_at_us: u64,
    pub(crate) refresh_period_s: f64,
}

impl ContentTrack {
    pub(crate) fn feed(&mut self, r: ContentReading) {
        self.prev_same = self.last.filter(|l| l.tag == r.tag);
        self.last = Some(r);
    }

    /// Are the live texture's pixels the view the app believes they are? `reported` is the GPU's
    /// account after the last frame (`u64::MAX` = blank, or mixed views). The other half of every
    /// presenter's question ([`Self::live_verified`] is the content half): a snapshot or reprojection
    /// of pixels that are another view, or none, is displayed under a transform that is not theirs.
    pub(crate) fn live_pixels_ok(&self, reported: u64) -> bool {
        self.live_stamp != 0 && reported != u64::MAX && reported == self.live_stamp
    }

    /// Does the live texture hold a picture — by construction, or by a reading of the very
    /// render it holds?
    pub(crate) fn live_verified(&self) -> bool {
        self.live_complete
            || self
                .last
                .is_some_and(|r| r.tag == self.live_tag && content_has_detail(r.escaped, r.px))
    }

    /// The latest reading of the render tagged `tag`, if one has arrived.
    pub(crate) fn reading_for(&self, tag: u64) -> Option<ContentReading> {
        self.last.filter(|r| r.tag == tag)
    }

    /// The reading verdict for the render tagged `tag`: `None` = no reading of it has arrived.
    /// Escapes only accumulate through a walk, so the latest reading is the most complete one.
    pub(crate) fn detail_for(&self, tag: u64) -> Option<bool> {
        self.last.filter(|r| r.tag == tag).map(|r| content_has_detail(r.escaped, r.px))
    }

    /// The latest reading of `tag` covers a pass that reached `ask`.
    pub(crate) fn reading_final_for(&self, tag: u64, ask: u32) -> bool {
        self.last.is_some_and(|r| r.tag == tag && r.cursor >= ask)
    }

    pub(crate) fn converged_for(&self, tag: u64) -> bool {
        match (self.prev_same, self.last) {
            (Some(p), Some(l)) if l.tag == tag => content_converged(&p, &l),
            _ => false,
        }
    }

    /// Record an adoption for the refresh-period estimate (`now_us` = `app_micros()`).
    pub(crate) fn note_adopt(&mut self, now_us: u64) {
        if self.adopt_at_us > 0 && now_us > self.adopt_at_us {
            let s = (now_us - self.adopt_at_us) as f64 / 1.0e6;
            self.refresh_period_s = if self.refresh_period_s > 0.0 {
                self.refresh_period_s + 0.3 * (s - self.refresh_period_s)
            } else {
                s
            };
        }
        self.adopt_at_us = now_us;
        self.blank_walks = 0;
    }

    /// Seconds a refresh is currently taking: the EMA, or the time since the last adoption when
    /// that is already longer (a governor that only remembers past periods cannot see a stall).
    pub(crate) fn refresh_period_now(&self, now_us: u64) -> f64 {
        let since = if self.adopt_at_us > 0 && now_us > self.adopt_at_us {
            (now_us - self.adopt_at_us) as f64 / 1.0e6
        } else {
            0.0
        };
        self.refresh_period_s.max(since)
    }
}

/// The pin's per-frame decision. Runs at the TOP of `build_params`, before anything reads the
/// view: `Adopt` must land before `reuse_hold` reads `frozen_l2`, and `Continue` is what licenses
/// shadowing the view parameters for the rest of the frame.
pub(crate) fn pin_verdict(pin: &PinnedRefresh, i: &PinInputs) -> PinVerdict {
    if pin.split > 1 {
        return split_verdict(pin, i);
    }
    if i.cursor >= pin.gpu_iter {
        // ⭐⭐The walk is done, and the ANSWER is in its reading, not in the cursor. A reading
        // with detail adopts (escapes only accumulate, so any reading of this render that shows
        // a picture describes the finished texture too); the completing pass's reading with none
        // is the blank frame this whole mechanism exists to keep off the screen. Until the
        // reading lands the pin waits — the tail keeps arming readbacks — and nothing short of
        // the settle edge or the age backstop may take a finished walk away from it: an install
        // arriving in that window used to discard a second of work three frames from its reveal.
        match i.detail {
            Some(true) => return PinVerdict::Adopt,
            Some(false) if i.reading_final => return PinVerdict::Stop(PinStop::Blank),
            _ => {}
        }
        if !i.interacting {
            return PinVerdict::Stop(PinStop::Settled);
        }
        if i.frame_idx.saturating_sub(pin.started_frame) > crate::tunables::PIN_MAX_FRAMES {
            return PinVerdict::Stop(PinStop::Age);
        }
        return PinVerdict::Continue;
    }
    if i.policy == RefreshPolicy::Converged
        && i.detail == Some(true)
        && (i.converged || i.past_range_top)
    {
        return PinVerdict::AdoptConverged;
    }
    if !i.interacting {
        return PinVerdict::Stop(PinStop::Settled);
    }
    if i.turn_deg > crate::tunables::PIN_ABANDON_DEGREES {
        return PinVerdict::Stop(PinStop::Turn);
    }
    if i.orbit_id != pin.orbit_id || i.orbit_len != pin.orbit_len {
        // A same-point orbit that is at least as long is the pinned orbit with more (or fresher)
        // samples: the stored per-pixel state resumes against an identical prefix, so the pin
        // survives the install (design/live-zoom-smoothing.md P-B.2 — at 4.0× the lookahead
        // installs every ~0.2 s and abandoned 8 of 14 pins at the floatexp hand-over). A shorter
        // same-point orbit (a collapse / re-pick) or any other point is a different orbit.
        if !(i.same_point && i.orbit_len >= pin.orbit_len) {
            return PinVerdict::Stop(PinStop::Orbit);
        }
    }
    if i.panel != pin.panel {
        return PinVerdict::Stop(PinStop::Panel);
    }
    if i.caller_reproject {
        return PinVerdict::Stop(PinStop::CallerReproject);
    }
    if i.drift_oct > crate::tunables::PIN_ABANDON_OCTAVES && !drift_finishes_sooner(i.cursor as u64, pin.gpu_iter as u64) {
        return PinVerdict::Stop(PinStop::Drift);
    }
    if i.pan_spans > crate::tunables::PIN_ABANDON_SPANS {
        return PinVerdict::Stop(PinStop::Pan);
    }
    if i.frame_idx.saturating_sub(pin.started_frame) > crate::tunables::PIN_MAX_FRAMES {
        return PinVerdict::Stop(PinStop::Age);
    }
    PinVerdict::Continue
}

/// May a pin the live view has zoomed past (`PIN_ABANDON_OCTAVES`) FINISH, rather than be abandoned
/// for one at the live view? Yes once it has done at least half its work (`done` of `total`).
///
/// ⭐Abandoning buys freshness only if the new pin lands first, and past halfway it never does: the
/// rest of this one is less work than all of the next. Meanwhile the screen holds the older snapshot
/// either way — an abandoned pin's successor does not retake it — so a drift abandon past halfway
/// only makes the held picture older. Found by W8's zoomtest gate (2026-10-14): a 4x glide toward
/// the e4000 Misiurewicz point, in the escaped-reference regime, abandoned 40 of 44 pins for drift
/// at 62–88% done; each new one opened smaller, and the screen held one picture for ~30 s while
/// the view went 80 octaves deeper. The age backstop (`PIN_MAX_FRAMES`) still ends a pin that stalls.
pub(crate) fn drift_finishes_sooner(done: u64, total: u64) -> bool {
    total > 0 && done.saturating_mul(2) >= total
}

/// A SPLIT pin's decision (`PinnedRefresh::split`). Complete once every set has run — and then
/// it adopts, outranking every abandon as a finished walk does, but with no reading to wait for:
/// each pixel ran the whole ask in its own pass, exactly as in a single live pass, whose frames are
/// verified by construction too. Until then a walk's abandons apply, except the orbit one: a pass
/// keeps no state for the next, so a reference installed between passes only changes which (valid)
/// orbit the later sets are computed against.
fn split_verdict(pin: &PinnedRefresh, i: &PinInputs) -> PinVerdict {
    if pin.split_next >= pin.split {
        return PinVerdict::Adopt;
    }
    if !i.interacting {
        return PinVerdict::Stop(PinStop::Settled);
    }
    if i.turn_deg > crate::tunables::PIN_ABANDON_DEGREES {
        return PinVerdict::Stop(PinStop::Turn);
    }
    if i.panel != pin.panel {
        return PinVerdict::Stop(PinStop::Panel);
    }
    if i.caller_reproject {
        return PinVerdict::Stop(PinStop::CallerReproject);
    }
    if i.drift_oct > crate::tunables::PIN_ABANDON_OCTAVES
        && !drift_finishes_sooner(pin.split_next as u64, pin.split as u64)
    {
        return PinVerdict::Stop(PinStop::Drift);
    }
    if i.pan_spans > crate::tunables::PIN_ABANDON_SPANS {
        return PinVerdict::Stop(PinStop::Pan);
    }
    if i.frame_idx.saturating_sub(pin.started_frame) > crate::tunables::PIN_MAX_FRAMES {
        return PinVerdict::Stop(PinStop::Age);
    }
    PinVerdict::Continue
}

#[cfg(test)]
#[path = "../../tests/unit/render/pin/pin_policy.rs"]
mod pin_policy;
#[cfg(test)]
#[path = "../../tests/unit/render/pin/content_policy.rs"]
mod content_policy;
