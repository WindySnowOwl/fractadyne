//! The minimap: its view constants, key and image.

use super::*;

// ---- minimap overview ----
/// Fixed complex region the minimap thumbnail covers (center + half-extents), so the
/// "you are here" marker projects consistently regardless of the screen aspect.
pub(crate) const MINIMAP_CX: f64 = -0.5;

pub(crate) const MINIMAP_CY: f64 = 0.0;

pub(crate) const MINIMAP_HX: f64 = 1.6;

pub(crate) const MINIMAP_HY: f64 = 1.2;

/// Thumbnail render resolution (display size is scaled down in the overlay).
pub(crate) const MINIMAP_TW: u32 = 240;

pub(crate) const MINIMAP_TH: u32 = 180;

/// What the overview map was drawn for: the formula id, the custom formula's key (every custom
/// formula is id 1000), the palette (an index or a sentinel), the method, the palette's revision,
/// the inside's coloring (`inside_coloring_sig`), the palette's adjustments, and the whole coloring
/// (`minimap_coloring_sig`). See `FractadyneApp::minimap_key_now`.
pub(crate) type MinimapKey = (u32, u64, usize, u32, u32, u64, u64, u64);
