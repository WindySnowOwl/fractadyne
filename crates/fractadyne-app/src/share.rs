//! Location exchange: share text and files, `.kfr` and Imagina imports.

use super::*;

/// State of the "Share location" (`.fdn`) dialog (transient).
#[derive(Default)]
pub(crate) struct ShareDialog {
    pub(crate) open: bool,
    pub(crate) text: String,
    pub(crate) msg: Option<String>,
    /// Embed a thumbnail of the view. ⭐ON by default: the whole reason to want one is a folder
    /// of deep locations you cannot tell apart, and that is the default situation, not an
    /// advanced one. Off is for someone who wants a small file or a pasteable-in-a-chat one.
    pub(crate) include_thumb: bool,
}
