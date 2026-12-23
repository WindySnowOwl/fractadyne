//! Series approximation on the live path: the usable skip, short escapers, the partial reference cap, the shader series, the series share, fit and collapse, and the skip rescue.


pub(crate) fn usable_sa_skip(skip: u32, max_iter: u32) -> u32 {
    if skip >= max_iter { 0 } else { skip }
}

/// A SHORT ESCAPER: a reference that escaped (`!partial`, checked by the callers) well short of the
/// iteration ask it was built for — under half of it. A BLA view runs the series for one anyway
/// (see `sa_short_escaper`).
pub(crate) fn short_escaper_ask(orbit_len: u32, ask: u32) -> bool {
    (orbit_len as u64).saturating_mul(2) < ask.max(1) as u64
}

/// The iteration count a render may run against its reference: the ask, or for a PARTIAL reference
/// (it neither escaped nor repeats: stopped by its build's length cap, the graphics card's orbit
/// limit or `--set ORBIT_LEN_CAP`, or a progressive cold start's first stage) its last sample,
/// `orbit_len - 1`. One rule for the live dispatch (`shader_series`), the borrowed live reference
/// (`live_ref_fields`) and every export (`build_export_request`).
///
/// ⛔Never iterate past a partial reference's end. The shader rebases there, and a pixel that
/// tracked the reference all the way then carries its own O(1) value as δ: its offset from the
/// reference is lost to rounding, and it can escape where it should not. Exports had no cap
/// until 2026-11-03: the deeper Cerebral Spin (bench scene 63, 6.7e152x) at 7.5M iterations on the
/// RTX 3080 (orbit limit 7,452,444) drew an ESCAPED ellipse of 1,828 px inside its central
/// minibrot; with the orbit cut to 1M at a 2M ask, the false escapes came at iteration 1,000,087.
/// An escaped reference's end is sound to rebase at, and a periodic one wraps exactly.
pub(crate) fn partial_ref_cap(partial: bool, ask: u32, orbit_len: u32) -> u32 {
    if partial {
        ask.min(orbit_len.saturating_sub(1))
    } else {
        ask
    }
}

/// The iteration a frame's shader runs to and the series skip it applies, from the view's reference
/// state: `(base, shader_iter, skip)`, `base` being the count before the inversion rescue. One rule
/// for the dispatch (`bp_finish_params`) and the series-collapse check that has to predict it
/// (`build_params`), so the two cannot disagree.
pub(crate) fn shader_series(direct: bool, has_ref: bool, partial: bool, gpu_iter: u32, orbit_len: u32, sa_skip: u32) -> (u32, u32, u32) {
    // Never submit a full-length perturbation iterate without a reference. During the async
    // cold-start (`ref_pt` None) a FRESH view can't reproject the placeholder — there is no
    // frozen frame to reproject — so the shader falls through to a real iterate, but with an
    // empty orbit every pixel runs to `max_iter` against a null reference. At deep zoom with a
    // large `max_iter` (e.g. 500k) that single GPU frame overruns the Windows GPU-watchdog (TDR)
    // timeout → the device is lost → wgpu treats it as fatal and the process aborts. Cap the
    // placeholder to a trivially cheap iterate (a flat interior fill) until the reference lands.
    // Direct mode has no reference by design, so it keeps its full iteration count.
    const PLACEHOLDER_ITER_CAP: u32 = 256;
    let base = if direct {
        gpu_iter
    } else if !has_ref {
        gpu_iter.min(PLACEHOLDER_ITER_CAP) // no reference yet → cheap flat placeholder (TDR-safe)
    } else if partial {
        // Coarse (truncated) reference from a progressive cold start: cap at orbit_len-1 so the
        // shader never rebases past the short reference into df32-inaccurate territory (which
        // speckles at extreme depth) — a clean partial image (fast escapers correct, the rest
        // interior) until the full reference lands and refines it. (Do NOT cap escaped-short
        // references: those pixels ESCAPE, they don't rebase-glitch — the deep-exterior "tiles"
        // were the BLA/SA issue, fixed in `finish_reference`. Capping an escaped-short reference
        // instead collapses every late-escaping BOUNDARY pixel to interior → a hard black border
        // with no filament detail around a deep minibrot.)
        partial_ref_cap(true, gpu_iter, orbit_len)
    } else {
        gpu_iter
    };
    // ⭐Rescue the SA-skip INVERSION (device loss crash-1789092955, 2026-09-11): if the throttle
    // sized this dispatch's budget below the reference's SA skip, `usable_sa_skip` would refuse it
    // and the shader would grind from iteration ZERO — the lethal frame. `sa_skip_rescue` raises
    // the budget above the skip so it stays applied, but only when that is the cheaper path (an
    // ordinary small-skip frame is untouched). Self-correcting: the cheap frame lets the throttle
    // grow the budget past the skip, after which normal skip-applied rendering resumes.
    let shader_iter = if !direct && has_ref { sa_skip_rescue(base, sa_skip, orbit_len) } else { base };
    (base, shader_iter, usable_sa_skip(sa_skip, shader_iter))
}

/// The count a frame's pixels really run to for an ask of `ask` ([`shader_series`]'s first, which no
/// series skip moves): the ask, the end of a truncated reference, or the placeholder's few without
/// a reference. It is part of what makes two frames of a view the same picture (`norm_signature`).
pub(crate) fn pixels_run_to(direct: bool, has_ref: bool, partial: bool, ask: u32, orbit_len: u32) -> u32 {
    shader_series(direct, has_ref, partial, ask, orbit_len, 0).0
}

/// The share of a frame's nominal iterations its pixels can really run past the series skip: the
/// span from the skip to the end of the reference (or of the shader's count, if that is sooner),
/// over the shader's count. Near 1 without a skip; tiny when the skip lands just short of an
/// escaped reference's end, where every pixel escapes within a few iterations of it.
pub(crate) fn series_share(shader_iter: u32, orbit_len: u32, skip: u32) -> f32 {
    let reach = shader_iter.min(orbit_len.max(1));
    reach.saturating_sub(skip) as f32 / shader_iter.max(1) as f32
}

/// Octaves past the radius its build validated a series for that a view may still apply it
/// ([`series_fits`]): the BLA tree's own zoom-out headroom (it is built at twice the `dc_max` the
/// view needs). The build keeps a skip while |C|·|δc|² < 2^`SA_EPS_LOG2` (−16) · |A|, so one octave
/// out costs two of those sixteen bits.
pub(crate) const SERIES_RADIUS_SLACK_LOG2: f64 = 1.0;

/// Whether a series validated out to |δc| = 2^`built_log2_dc` may seed the pixels of a view that
/// asks 2^`view_log2_dc` of it ([`series_log2_dc`]). A series is valid inside its radius, so any
/// zoom in or nearby pan keeps it; a view wider by more than [`SERIES_RADIUS_SLACK_LOG2`] — or
/// either side not a number, or no radius recorded (`NEG_INFINITY`) — is refused it.
pub(crate) fn series_fits(built_log2_dc: f64, view_log2_dc: f64) -> bool {
    view_log2_dc <= built_log2_dc + SERIES_RADIUS_SLACK_LOG2
}

/// Added to twice the last share before a rise counts as a [`series_collapse`] (a share, 0..1).
pub(crate) const SERIES_COLLAPSE_SLACK: f32 = 0.02;

/// A SERIES COLLAPSE: this frame's [`series_share`] is more than twice the last real frame's (plus
/// [`SERIES_COLLAPSE_SLACK`]), so its pixels iterate many times more of the reference than the
/// frames the budget was measured on — a cost the budget cannot see, being NOMINAL (pixels × the
/// iteration range, the skip's region included). crash-1792627197 (2026-10-21): a Home glide from
/// 2^248 rendered with a 298,404-iteration skip on a 298,416-sample escaped reference (share
/// 2e-5): every pixel escaped ~70 iterations later, readings said 0.2 ms for 2e11 steps, and the
/// budget sat at its 3e11 ceiling. The skip then went (share 0.61) and one 1.5e11-step pass sized
/// on that budget lost the device. `prev` is the last real frame's share and the skip it applied
/// (`None`: none to compare).
///
/// ⭐**NO SKIP ON THE MEASURED FRAMES, NO COLLAPSE.** Without a skip the share is only the escaped
/// reference's length over the ask (`min(ask, len) / ask`), and a pixel runs to its own escape
/// whatever the length, rebasing past the end, so a longer short reference costs no more per
/// nominal step. The shallow references of a zoom or of the dual view's Julia panel change length
/// from frame to frame (200 → 483 at a 5,000 ask: 4% → 11%), and each such "collapse" reset a
/// converged budget to the bootstrap and held a frame: 14 of the 55 in the user's log were "skip
/// 0 → 0" (2026-11-18).
pub(crate) fn series_collapse(prev: Option<(f32, u32)>, now: f32) -> bool {
    prev.is_some_and(|(p, skip)| skip > 0 && now > 2.0 * p + SERIES_COLLAPSE_SLACK)
}

#[cfg(test)]
#[path = "../../tests/unit/render/series/series_collapse_tests.rs"]
mod series_collapse_tests;

/// Rescue a dispatch from the SA-skip INVERSION that lost the device on 2026-09-11
/// (`crash-1789092955-0`, a beta.96 parabolic bulb-root exact point). A non-escaping view pins its
/// reference at the cap, so SA computes a skip covering nearly the whole orbit; when the frame-cost
/// throttle then sizes a dispatch's budget BELOW that skip, [`usable_sa_skip`] refuses it and the
/// shader grinds from iteration ZERO across the whole budget — the 1.86e10-step, 33-second frame that
/// tripped the watchdog.
///
/// ⭐The escape: when the skip is that large, APPLYING it and rendering only the window between the
/// skip and the reference's usable end (`orbit_len − 1`) is far cheaper than the from-zero grind, so
/// raise the budget just above the skip to keep it applied. Returns the (possibly raised)
/// `shader_iter`.
///
/// ⚠**Fires ONLY when applying the skip is genuinely the cheaper path** (`post-skip window <
/// from-zero grind`), so an ordinary small-skip deep frame — where the throttle's window bound IS the
/// right actuator — is returned untouched. Also a no-op when the skip reaches the reference's end
/// (no window past it) or was not going to be refused at all. Pinned by `render::sa_skip_budget`.
pub(crate) fn sa_skip_rescue(shader_iter: u32, sa_skip: u32, orbit_len: u32) -> u32 {
    let post_skip_cap = orbit_len.saturating_sub(1);
    // ⚠`>=`: `usable_sa_skip` refuses a skip that REACHES the count, not only one past it. With `>`
    // a moving ask that fell exactly onto the skip (298,406 = 298,406 at the 2026-10-21 Home glide
    // repro's first frame) was refused unrescued and iterated from zero.
    let inverted = sa_skip >= shader_iter // the budget is at or below the skip ⇒ refusal
        && post_skip_cap > sa_skip // there is a window past the skip inside the reference
        && post_skip_cap - sa_skip < shader_iter; // and applying the skip is the cheaper path
    if inverted { post_skip_cap } else { shader_iter }
}

#[cfg(test)]
#[path = "../../tests/unit/render/series/sa_skip_budget.rs"]
mod sa_skip_budget;

/// The series approximation a walk's first pass seeds from, as bits for the walk's identity: the
/// skip and every coefficient (FNV-1a over their bit patterns). Two seeds that differ in any bit
/// seed different pixels, so they are different walks.
pub(crate) fn series_seed_bits(sa: &fractadyne_core::SeriesSkip) -> u64 {
    let words = std::iter::once(sa.skip)
        .chain(sa.a.iter().map(|v| v.to_bits()))
        .chain([sa.a_exp as u32])
        .chain(sa.b.iter().map(|v| v.to_bits()))
        .chain([sa.b_exp as u32])
        .chain(sa.c.iter().map(|v| v.to_bits()))
        .chain([sa.c_exp as u32]);
    words.fold(0xcbf2_9ce4_8422_2325u64, |h, w| (h ^ u64::from(w)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Texels a settled mode-2 walk pass starting at `start` is CHARGED for: `max(running, knee)`
/// from this walk's own count, never more than the frame's `all_px`. The whole frame when the bound
/// does not apply: no reading of walk `walk` yet (`bound` is another walk's, or none), a pass that
/// starts BEFORE the reading's cursor (only later passes are bounded — a pixel never restarts
/// within a walk, so the count can only fall), or no occupancy knee for this adapter.
///
/// ⚠Charging the KNEE below it is what keeps the worst case where it was: a dispatch narrower
/// than the knee does not get cheaper per step, it gets latency-bound (the calibration ceiling's
/// own `min(1, px / knee)` term). So `max(running, knee) × window ≤ budget` bounds a pass exactly
/// as `all_px × window ≤ budget` did, for the frames where `running` is honest — which the walk
/// number and the cursor make it.
pub(crate) fn walk_charged_px(
    all_px: u64,
    knee: u64,
    walk: u64,
    start: u32,
    bound: Option<(u64, u32, u32)>,
) -> u64 {
    match bound {
        Some((w, at, running)) if knee > 0 && walk != 0 && w == walk && start >= at => {
            (running as u64).max(knee).min(all_px)
        }
        _ => all_px,
    }
}
