//! Bookmarks, saved gradients, thumbnails, the gallery and the remembered dialog folders.

use super::*;

/// The embedded view thumbnail. 4:3 at 128×96 — big enough to recognize a place, small enough
/// that a `.fdn` stays a file you can open in a text editor.
///
/// ⚠**Deep fractals are close to incompressible**: measured at 1e30×, a clean 128×96 PNG is
/// ~35 KB and base64 adds a third on top. That is the real cost of this feature and it is why
/// the size is not larger.
pub(crate) const VIEW_THUMB_W: u32 = 128;
pub(crate) const VIEW_THUMB_H: u32 = 96;
/// Refuse to embed a thumbnail past this; a pathological view should not produce a file nobody
/// can paste. Generous against the ~35 KB measurement, so it only ever catches the pathological.
pub(crate) const VIEW_THUMB_MAX_BYTES: usize = 128 * 1024;
