//! The crash and device-loss guard: the stashed view, blind-view notes and the relaunch decision.

use super::*;

/// The main view, stashed each frame so the device-lost handler can write it as a loadable `.fdn`
/// beside the crash report — the coordinates the manifest OMITS, which is what makes a field device
/// loss reproducible (`--deviceloss-repro --center …`, or File ▸ Open). Raw values (no formatting)
/// so the per-frame cost is a couple of `BigFloat` clones; the crash handler formats once, off the
/// hot path — a device loss must not itself do expensive work to record its own cause.
pub(crate) struct CrashView {
    pub(crate) fractal: FractalKind,
    /// The custom formula, for a Custom view (an `Arc` clone per frame; formatted only on a crash).
    pub(crate) custom: Option<std::sync::Arc<custom_formula::CustomFormula>>,
    pub(crate) julia: bool,
    pub(crate) julia_c: (f64, f64),
    pub(crate) cx: fractadyne_core::BigFloat,
    pub(crate) cy: fractadyne_core::BigFloat,
    pub(crate) upp_log2: f64,
    pub(crate) log2mag: f64,
    /// The view's rotation, written only when it is turned (design/view-rotation.md).
    pub(crate) rotation: f64,
    pub(crate) max_iter: u32,
    pub(crate) auto_iter: bool,
    /// The masses the frame drew (`masses_now`, design/masses.md §15), written only when there are.
    pub(crate) masses: Option<fractadyne_core::masses::Masses>,
}

/// Process-global so the wgpu device-lost callback (a different thread, no `&self`) can reach it,
/// the same way the crash report reads the manifest global.
pub(crate) static CRASH_VIEW: std::sync::Mutex<Option<CrashView>> = std::sync::Mutex::new(None);

/// Format the last-stashed view as a minimal, loadable `.fdn`. Called by the crash / device-lost
/// handler (`diag::write_crash_report_at`). `None` before the first frame stashed one.
pub(crate) fn crash_view_fdn() -> Option<String> {
    let g = CRASH_VIEW.lock().ok()?;
    let v = g.as_ref()?;
    Some(format!(
        "app=Fractadyne\nfractal={}\njulia={}\njulia_c_re={:.17e}\njulia_c_im={:.17e}\n\
         center_re={}\ncenter_im={}\nupp_log2={:.17e}\nzoom={}\n{}max_iter={}\nauto_iter={}\n{}{}",
        v.fractal.name(),
        v.julia as u32,
        v.julia_c.0,
        v.julia_c.1,
        fractadyne_core::to_decimal_string(&v.cx),
        fractadyne_core::to_decimal_string(&v.cy),
        v.upp_log2,
        fmt_zoom_field(v.log2mag),
        if v.rotation != 0.0 && v.rotation.is_finite() { format!("rotation={:?}\n", v.rotation) } else { String::new() },
        v.max_iter,
        v.auto_iter as u32,
        v.custom
            .as_ref()
            .map(|c| c.view_lines())
            .unwrap_or_default(),
        v.masses
            .as_ref()
            .map(masses_text::lines)
            .unwrap_or_default(),
    ))
}

/// The most views a session writes for blind frames ([`save_blind_view`]).
const BLIND_VIEWS_MAX: u32 = 3;
static BLIND_VIEWS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The `notes=` line of a blind frame's view file: the frame, and the live reference's length and
/// point (`ref_pt`, to its own precision). Pure, so its form is tested.
pub(crate) fn blind_view_notes(
    frame: u64,
    ref_len: u32,
    ref_pt: Option<&[fractadyne_core::BigFloat; 2]>,
) -> String {
    let at = match ref_pt {
        Some([x, y]) => format!(
            "{}, {}",
            fractadyne_core::to_decimal_string(x),
            fractadyne_core::to_decimal_string(y)
        ),
        None => "(none recorded)".to_string(),
    };
    format!("notes=frame budget blind at frame {frame}; live reference len {ref_len} at {at}\n")
}

/// When the frame budget goes blind on the main view (`⚠FRAME BUDGET IS BLIND`): write that view,
/// as the crash report's `.fdn` has it ([`crash_view_fdn`]), beside the log as
/// `blind-view-<pid>-f<frame>.fdn`, with [`blind_view_notes`], and say where in the log. At most
/// [`BLIND_VIEWS_MAX`] a session. `None` when nothing was written (no view stashed yet, no log
/// folder, the session's quota spent, or the write failed).
///
/// ⭐**So a blind frame can be opened again.** One in the 0.4.0-beta.1 release row (2026-12-09, a
/// 1.7 s pass at 1e32x) could not be: neither the log nor the frame record held where the view
/// was, and the dive did not repeat.
pub(crate) fn save_blind_view(
    frame: u64,
    ref_len: u32,
    ref_pt: Option<&[fractadyne_core::BigFloat; 2]>,
) -> Option<std::path::PathBuf> {
    use std::sync::atomic::Ordering::Relaxed;
    let fdn = crash_view_fdn()?;
    let dir = diag::logs_dir()?;
    if BLIND_VIEWS.fetch_add(1, Relaxed) >= BLIND_VIEWS_MAX {
        return None;
    }
    let path = dir.join(format!("blind-view-{}-f{frame}.fdn", std::process::id()));
    match std::fs::write(
        &path,
        format!("{fdn}{}", blind_view_notes(frame, ref_len, ref_pt)),
    ) {
        Ok(()) => {
            diag::log_line(
                "render",
                &format!("the blind frame's view is written to {}", path.display()),
            );
            Some(path)
        }
        Err(e) => {
            diag::log_line(
                "render",
                &format!(
                    "the blind frame's view could not be written to {}: {e}",
                    path.display()
                ),
            );
            None
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/crash_guard/blind_view_tests.rs"]
mod blind_view_tests;

/// Whether a lost device may relaunch, and as which generation. `None` means stop.
///
/// Split out as a pure function so the policy is testable: it decides whether the user sees a
/// recovery or a crash, and the previous version of it (`elapsed_s() > 60`) shipped untested and
/// was wrong in the field. See `relaunch_after_device_loss` for the reasoning.
pub(crate) fn relaunch_decision(generation: u32, elapsed_s: f64) -> Option<u32> {
    const MAX_GENERATIONS: u32 = 3;
    // How long a RESTARTED generation must run to count as a genuine recovery rather than another
    // link in a crash loop. A second crash sooner than this is "twice in a row" — stop, do not
    // auto-restart again.
    //
    // ⚠**Raised from 15s after the 2026-09-10 field loop.** A device loss at a deep interior
    // minibrot with `Iterations (base) = 10M` restored the exact same view, spent ~30–200s
    // rebuilding its 7.45M-sample reference (the watchdog logged 100–160s hangs), then died again —
    // comfortably past 15s, so the old "died almost immediately" test never fired and it kept
    // restarting into the identical crash. 600s cleanly clears that rebuild-and-recrash window while
    // still letting a genuinely healthy session that later hits an unrelated transient loss recover.
    // (The companion fix opens a recovery relaunch at Home, not the crashing view — see
    // `FractadyneApp::new` — so in practice generation 1 no longer re-crashes from the same cause;
    // this bound is the backstop for when even that still dies.)
    const HEALTHY_UPTIME_S: f64 = 600.0;
    if generation >= MAX_GENERATIONS {
        return None;
    }
    if generation > 0 && elapsed_s < HEALTHY_UPTIME_S {
        return None;
    }
    Some(generation + 1)
}

#[cfg(test)]
#[path = "../tests/unit/crash_guard/relaunch_policy.rs"]
mod relaunch_policy;

impl FractadyneApp {
    /// Stash the main view for the crash-view `.fdn` (see [`CrashView`]). Cheap — two `BigFloat`
    /// clones and a lock; called every frame so the device-lost handler always has the CURRENT view.
    pub(crate) fn stash_crash_view(&self) {
        if let Ok(mut g) = CRASH_VIEW.lock() {
            *g = Some(CrashView {
                fractal: self.fractal,
                custom: self.custom.clone().filter(|_| self.fractal == FractalKind::Custom),
                julia: self.julia_mode,
                julia_c: self.julia_c,
                cx: self.viewport.center_x.clone(),
                cy: self.viewport.center_y.clone(),
                upp_log2: self.viewport.units_per_pixel.log2(),
                log2mag: self.viewport.log2_magnification(),
                rotation: self.viewport.rotation,
                max_iter: self.render_cfg.max_iter,
                auto_iter: self.render_cfg.auto_iter,
                masses: self.masses_now(),
            });
        }
    }
}
