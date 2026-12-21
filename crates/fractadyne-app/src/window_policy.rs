//! Window and device policy: the texture size asked of a device, DPI settling and the wgpu error policy.

use super::*;

/// The `max_texture_dimension_2d` to ask a device for, given what the adapter reports.
///
/// ⭐**Ask for what the hardware has.** This was a flat `8192`, and that number is what refused the
/// windows the monitor-drag growth produced — 9374 and 11441 px — on an adapter that reports 16384.
/// The ceiling was ours, not the GPU's.
///
/// ⚠⚠**Never more than the adapter offers.** `request_device` FAILS outright if any required limit
/// exceeds the adapter's, so the old hard-coded 8192 would have refused to start at all on an
/// adapter that only does 4096. Taking the adapter's own figure cannot do that, and on every device
/// that used to work it is ≥ what we asked for before.
pub(crate) fn requested_texture_dim(adapter_max: u32) -> u32 {
    adapter_max
}

/// How long the scale factor must hold still before the size correction is applied.
///
/// ⚠**Every bound is measured, and the first two guesses were too short.** It must exceed the
/// *second, spurious* application of the scale (**76–220 ms** after the change) or there is nothing
/// to correct yet. And it must ride out the boundary flip-flop, where Windows re-assigns the monitor
/// every **40–110 ms** while the window straddles the edge — but those bursts contain *gaps of up to
/// ~500 ms*, so 0.35 s still fired mid-bounce. A full second clears the longest observed gap and
/// lands the single correction after the window has been dropped.
pub(crate) const DPI_SETTLE_SECS: f64 = 1.0;

/// Give up on an anchor this old. A burst that never settles has outlived its usefulness, and
/// restoring a size from a minute ago would be its own surprise.
pub(crate) const DPI_ANCHOR_MAX_SECS: f64 = 20.0;

/// How much growth counts as the doubled scale rather than a user drag.
///
/// ⚠The smallest ratio observed was **1.20** (a 1.5× / 1.25× pair). This trips well below that so
/// the correction still fires on a closer pair — 1.5 / 1.25 is the tightest common Windows
/// combination, but 1.25 / 1.0 would be 1.25 and 2.0 / 1.75 only 1.14 — while staying far enough
/// above zero that ordinary layout jitter never reaches it.
pub(crate) const DPI_GROWTH_TRIP: f32 = 1.06;

#[cfg(test)]
#[path = "../tests/unit/window_policy/wgpu_error_policy.rs"]
mod wgpu_error_policy;
