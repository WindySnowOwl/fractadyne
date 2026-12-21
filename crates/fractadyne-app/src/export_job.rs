//! Export setup: sizes and aspects, formats, file names and building an export job.

use super::*;

/// Ask for the next redraw while the window waits on a background export: after
/// `EXPORT_POLL_MS` (see `tunables::EXPORT_POLL_MS_DEFAULT` for why not every frame), or every
/// frame when it is 0.
pub(crate) fn request_export_poll(ctx: &egui::Context) {
    match crate::tunables::cost().export_poll_ms {
        0 => ctx.request_repaint(),
        ms => crate::diag::repaint_after(ctx, std::time::Duration::from_millis(ms)),
    }
}
