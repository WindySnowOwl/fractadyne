//! Session persistence: the saved zoom, the load notice, applying a restored session, the view guard and autosave.

use super::*;

/// A session's saved zoom, validated. `None` means "unusable — open at the default view instead".
///
/// The session restore was an ENTRY POINT WITHOUT A GUARD, the same shape as the tour `zoom` string
/// that once sized a usize::MAX-bit allocation while the `.fdn` reader validated properly. Here
/// `FloatExp::new(mantissa, exp)` was fed straight from the file, so a corrupted session handed the
/// app a NaN zoom (field case 2026-08-18, build 1678: black screen, "iter capped", laggy desktop).
/// `RenderMode::select` then compounded it by mapping NaN to the most expensive mode; that is fixed
/// separately, and this stops the bad value entering at all.
///
/// Rejecting only the zoom, not the center: a garbage magnification with a good center still opens
/// somewhere recognizable, and throwing away a 40-digit center the user may not be able to retype is
/// the more destructive failure.
pub(crate) fn restored_units_per_pixel(mantissa: f64, exp: i32) -> Option<fractadyne_core::FloatExp> {
    if !mantissa.is_finite() || mantissa <= 0.0 {
        return None;
    }
    // ⛔The deepest view a FILE may open (`MAX_LOAD_OCTAVES`, 3.4e7 octaves), not some smaller
    // figure: this was 1,000,000, so a location opened at 2^-2,000,000 came back from a restart as
    // the home view (review 2026-11-16, finding 14). Orders past it are corruption, not ambition.
    if f64::from(exp.unsigned_abs()) > crate::export::MAX_LOAD_OCTAVES + 64.0 {
        return None;
    }
    let upp = fractadyne_core::FloatExp::new(mantissa, exp);
    // The decisive test, and the one the field case would have failed: the magnification this
    // implies has to be a real number.
    let mut probe = Viewport::new(1280.0, 720.0);
    probe.units_per_pixel = upp;
    if !probe.log2_magnification().is_finite() {
        return None;
    }
    Some(upp)
}

#[cfg(test)]
#[path = "../tests/unit/session/session_zoom.rs"]
mod session_zoom;

/// What the user is told on the first frame about a saved session this build did not take in whole
/// (`fractadyne_state::load_for_app`), with where the file as it was is kept. `None` for a session
/// that read cleanly, or none at all.
pub(crate) fn session_load_notice(load: &fractadyne_state::StateLoad, kept: Option<&std::path::Path>) -> Option<String> {
    use fractadyne_state::StateLoad;
    let what = match load {
        StateLoad::Ok | StateLoad::Fresh => return None,
        StateLoad::Newer(v) => tr!(
            app_state_newer,
            saved = v.to_string(),
            handled = fractadyne_state::STATE_FORMAT_VERSION.to_string()
        ),
        StateLoad::Unreadable => tr!(app_state_unreadable),
        StateLoad::Partial(keys) if keys.is_empty() => tr!(app_state_repaired),
        StateLoad::Partial(keys) => tr!(app_state_partial, settings = keys.join(", ")),
    };
    Some(match kept {
        Some(p) => format!("{what} {}", tr!(app_state_kept, path = p.display().to_string())),
        None => what,
    })
}
