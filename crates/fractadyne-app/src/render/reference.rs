//! Building the reference: the stripe and trap lanes, the orbit-length cap, the recompute worker and its pick-and-build pipeline (cache lookup, waits, the orbit builds, the series pre-step, the finish), reuse, the export reference worker, and the live reference fields with their BLA and series methods.

use super::*;

/// An export reference build on a worker thread ([`FractadyneApp::spawn_export_reference`]).
pub(crate) fn spawn_reference_build(inputs: RecomputeInputs) -> std::sync::mpsc::Receiver<RecomputeResult> {
    let (tx, rx) = std::sync::mpsc::channel();
    // Fire-and-forget deep-export reference build (see the live-path note above): if the caller
    // drops the returned `rx` (export canceled) the worker finishes and its send is discarded —
    // bounded, self-terminating, not a leak. NOTE for a future `fractadyne-render` extraction:
    // this raw `Receiver` + the `pub` `ExportPrep.rx` should be wrapped behind a method API
    // before crossing a crate boundary.
    spawn_named("fd-ref-export", move || {
        let _busy = crate::blinken::registry::busy(crate::blinken::registry::Role::Export);
        let origin = inputs.origin;
        let tag = inputs.blinken;
        let res = recompute_worker(inputs);
        let cost = res.ref_ms + res.series_ms + res.bla_ms;
        if tx.send(res).is_err() {
            refwaste_log(origin, "DROPPED-prefetch", cost);
            if tag.0 != bl::NO_PANEL_ROLE {
                bl::emit(0, bl::Kind::RefDropped, tag.0, tag.1, 0.0);
            }
        }
    });
    rx
}
