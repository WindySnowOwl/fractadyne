//! Progressive on-settle supersampling (accumulation): its helpers, the drive loop and its signatures.

use super::*;

/// Anti-alias supersampling for progressive-settle stage `frame`, ramping 1→2→4→… up to `target`.
/// A settled view refines from an instant coarse frame to full AA over a few frames, rather than
/// blocking on one expensive full-AA frame. `frame` is capped so the shift can't overflow.
pub(crate) fn aa_ramp(frame: u32, target: u32) -> u32 {
    (1u32 << frame.min(5)).min(target.max(1))
}

/// Progressive on-settle supersampling (deep-zoom despeckle) tunables.
/// Only accumulate deeper than `ACCUM_MIN_LOG2` (≈1e10×), where the escape field is undersampled
/// and speckles.
pub(crate) const ACCUM_MIN_LOG2: f64 = 33.0;

/// The accumulation's `begin` / `abandoned` log lines print at most once per this many ms per
/// view (`diag::LineLimiter`). Every begin is still counted, in the frame record's `accum_begins`.
pub(crate) const ACCUM_LINE_GAP_MS: u64 = 5000;

/// How many settled frames in a row supersampling waits for an undecided iteration limit or color
/// range (`accum_inputs_pending`) before it begins anyway, with a warning. The reading both decide
/// on lands a few frames after a walk finishes (the tail is re-sent until it does), so reaching
/// this means the reading is not coming, and waiting longer would leave the view unaveraged.
pub(crate) const ACCUM_DECIDE_WAIT_FRAMES: u32 = 120;

/// What a run that is due still waits for (`accum_inputs_pending`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum AccumWait {
    /// The adaptive iteration limit has no verdict at the budget it is planning: it has not read a
    /// complete frame there, or the reading it read moved it.
    IterationLimit,
    /// No complete reading at this view and limit has reached the color range's decision yet.
    ColourRange,
}

/// May supersampling begin on a settled view whose ordinary settle has finished? `None` = yes;
/// otherwise what it still waits for. Pure, so the test pins it.
///
/// ⭐⭐**Every sample enters the average under the coloring and limit of sample 0, and a run whose
/// inputs move restarts.** Begun while the adaptive limit was still climbing, a run restarted at
/// every raise (each re-decides the color range at the new ask), and begun before the range had
/// its complete reading, every jittered sample's partial reading nudged the range and restarted it
/// again. Measured on a user's 2.3e11× view (2026-10-07): the limit climbed ×1.6 → ×68.7 and fell
/// back to ×16.8 over ~90 s, the range locked 14 s after that, and the view showed unaveraged single
/// samples throughout, restarting dozens of times.
///
/// Only a CHUNKED settle waits (`walked`): its finished walk re-sends its tail until the reading
/// lands. A one-pass settle has no cheap re-send and begins as before. An explicit iteration count
/// (`auto_iter` off) or a latched interior plateau has no climb to wait for.
pub(crate) fn accum_inputs_pending(
    walked: bool,
    auto_iter: bool,
    plateau: bool,
    verdict: Option<u32>,
    planned: u32,
    read_sig: u64,
    submit_sig: u64,
) -> Option<AccumWait> {
    if !walked {
        return None;
    }
    if auto_iter && !plateau && verdict != Some(planned) {
        return Some(AccumWait::IterationLimit);
    }
    if read_sig != submit_sig {
        return Some(AccumWait::ColourRange);
    }
    None
}

/// ` — N more held back …` for a rate-limited line that follows held-back repeats; empty otherwise.
pub(crate) fn held_note(held: u32) -> String {
    if held == 0 {
        String::new()
    } else {
        format!(" — and {held} more since the last line like this (rate-limited; the run keeps restarting)")
    }
}

/// How many sub-pixel samples to fold once the view settles. Each is a full deep re-render, so this
/// trades convergence quality against how long the view keeps the GPU busy while idle — a real
/// consideration on hardware prone to sustained-load device loss. Default 24 (a good de-speckle in
/// ~10–15 s at a typical deep view, but ~2 minutes at 4–6 s a sample: the time cap, `accum_time_capped`,
/// ends such a run sooner); `FRACTADYNE_ACCUM_TARGET` overrides (clamped 2..=256), or `FRACTADYNE_NO_ACCUM`
/// disables accumulation entirely.
pub(crate) fn accum_target() -> u32 {
    crate::tunables::env_parse::<u32>("FRACTADYNE_ACCUM_TARGET", 24).clamp(2, 256)
}

/// Does the time cap end a supersampling run that has folded `count` samples in `elapsed_ms`?
/// (`ACCUM_TIME_CAP_MS`; `cap_ms` 0 = never.) Only once it holds `ACCUM_MIN_SAMPLES`, so a costly view
/// still gets some de-speckle. Asked where the next sample would be handed out, so the run ends on
/// a folded sample, never with one half-walked.
pub(crate) fn accum_time_capped(count: u32, elapsed_ms: u64, cap_ms: u64) -> bool {
    cap_ms > 0 && elapsed_ms >= cap_ms && count >= tunables::ACCUM_MIN_SAMPLES
}

/// Van der Corput radical inverse of `i` in `base` (a low-discrepancy value in `[0, 1)`).
fn radical_inverse(mut i: u32, base: u32) -> f32 {
    let mut f = 1.0f32;
    let mut r = 0.0f32;
    while i > 0 {
        f /= base as f32;
        r += f * (i % base) as f32;
        i /= base;
    }
    r
}

/// Whether the frame `build_params` just built may be folded into the running average — the rule
/// `accum_confirm` applies, pure so the test pins it: only a REAL frame (no reprojection, no held or
/// pinned display), with no settle grid, chunk progression or reference build in flight, at the
/// supersampling factor sample 0 was taken at. `reproject != 0` on sample 0 is the 2026-09-15
/// ghost: the held reprojection of the previous view, folded as if it were this one.
pub(crate) fn accum_fold_clean(
    reproject: u32,
    display_hold: bool,
    hold_copy: bool,
    tile_pending: bool,
    chunk_pending: bool,
    building: bool,
    count: u32,
    ss: u32,
    ss0: u32,
) -> bool {
    reproject == 0
        && !display_hold
        && !hold_copy
        && !tile_pending
        && !chunk_pending
        && !building
        && (count == 0 || ss == ss0)
}

/// The supersampling factor a view's frame is built at while a supersampling run holds samples:
/// sample 0's (`run_ss`), because `accum_fold_clean` folds only at the run's ss. Without this, a
/// learned budget that grew during a run raised `ss` under it and every later fold was withheld for
/// good: `--shot` of a 1e12× view (2026-11-14) folded sample 0 at ss=1, the budget went 1.49e9 →
/// 2.24e9 after the second sample, every frame after was built at ss=2, and 1,497 folds were
/// withheld in 28 s while the view repainted without end. The jittered samples already supersample,
/// so the ramp's next stage would add cost, not quality. Only the watchdog's bound (`max_ss_tdr`)
/// outranks the run: past it the budget's `ss` stands and `accum_confirm` restarts the run.
pub(crate) fn accum_run_ss(ss: u32, run_ss: Option<u32>, max_ss_tdr: u32) -> u32 {
    match run_ss {
        Some(s0) if s0 >= 1 && s0 <= max_ss_tdr.max(1) => s0,
        _ => ss,
    }
}

#[cfg(test)]
#[path = "../tests/unit/accum/accum_fold_tests.rs"]
mod accum_fold_tests;

/// Sub-pixel jitter for accumulation sample `i` — a 2D Halton (base 2, 3) sequence mapped to
/// `[-0.5, 0.5]`. Sample 0 is the pixel center `(0, 0)`, so the first accumulated frame equals
/// today's settled frame exactly (a seamless hand-off from the ordinary settle into accumulation).
pub(crate) fn accum_jitter_seq(i: u32) -> [f32; 2] {
    if i == 0 {
        return [0.0, 0.0];
    }
    [radical_inverse(i, 2) - 0.5, radical_inverse(i, 3) - 0.5]
}
