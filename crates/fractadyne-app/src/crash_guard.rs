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
