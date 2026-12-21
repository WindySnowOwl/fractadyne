//! The GPU worker pump: dispatching samples and settings to the worker cards and releasing their jobs.

use super::*;

/// `--render … --gpus SPEC` on this command line (`FractadyneApp::open_export_cards`).
pub(crate) fn args_have_render_gpus() -> bool {
    // The EXPANDED arguments (`effective_args`): `--gpus` in an `@file` was ignored without a word.
    let args = effective_args();
    args.iter().any(|a| a == "--render") && args.iter().any(|a| a == crate::farm::local::FLAG)
}
