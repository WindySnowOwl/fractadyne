//! Navigation: layout geometry, show modes, click zoom, view turns, resets, go-to and random locations.

use super::*;

/// The `[` and `]` keys' turn, degrees (design/view-rotation.md R4), and with Shift.
pub(crate) const VIEW_TURN_STEP: f64 = 15.0;
pub(crate) const VIEW_TURN_FINE: f64 = 1.0;

/// A deep jump only warns from here down (~1e150): above it, a low explicit count is an
/// ordinary artistic choice (fast escapes dominate), not the flat-frame trap.
const DEEP_JUMP_WARN_FROM_OCTAVES: f64 = 500.0;
/// The resolving line in iterations per octave, from the measured anchors ("the solver now
/// reaches depths the renderer does not", 2026-08-30): the e500 hero resolves at 200,000
/// (120/octave) while ~1e2000 is solid BLACK at 200,000 (30/octave) and resolves at
/// 1,000,000 (150/octave). 100/octave sits between the anchors: everything measured black
/// is flagged, everything measured to resolve is not.
const DEEP_JUMP_ITER_PER_OCTAVE: f64 = 100.0;

/// The iteration shortfall a deep feature jump would land with: `Some((have, typical))` when
/// a FIXED (auto-iter OFF) count is below the resolving line for the target depth, `None`
/// when the view will resolve. With auto-iterations ON the budget follows the jump exactly
/// as it follows a hand zoom (`zoom_iter_cap` of the new depth × the adaptive boost), so
/// only an explicit count can be starved — and per the beta.53 rule it is honored
/// verbatim, so the app WARNS rather than silently raising it. `typical` is
/// [`zoom_iter_cap`] at the target — the count auto-iteration would run, a known-good
/// suggestion rather than the bare minimum.
pub(crate) fn deep_jump_iter_shortfall(
    target_l2: f64,
    max_iter: u32,
    auto_iter: bool,
) -> Option<(u32, u32)> {
    if auto_iter || !target_l2.is_finite() || target_l2 < DEEP_JUMP_WARN_FROM_OCTAVES {
        return None;
    }
    ((max_iter as f64) < target_l2 * DEEP_JUMP_ITER_PER_OCTAVE)
        .then(|| (max_iter, zoom_iter_cap(target_l2)))
}

#[cfg(test)]
#[path = "../tests/unit/navigation/deep_jump_warning.rs"]
mod deep_jump_warning;
