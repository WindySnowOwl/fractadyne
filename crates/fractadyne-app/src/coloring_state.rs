//! Coloring state: `ColoringConfig`, the method and trap helpers, the session mapping, palettes, LUTs and palette animation.

use super::*;

/// Palette cycles a period of the basins' count (coloring plan D4): the prototype's rate, a few
/// bands of the inside palette across each pool.
pub(crate) const BASIN_CYCLE: f32 = 0.35;
/// Palette cycles per doubling of the inside's distance to its edge (coloring plan G1, §13): one
/// sweep of the inside palette over 8 doublings, from a component's edge (about 1 pixel) toward its
/// middle (2^7 pixels in the cardioid at the overview), as the prototype's log ramp.
pub(crate) const DISTANCE_CYCLE: f32 = 0.125;
/// The early stop's cycle point and radius (coloring plan D4 point 3) for the Julia constant and
/// degree it was found for (`FractadyneApp::cycle_stop_cache`).
pub(crate) type CycleStopEntry = ((u64, u64, u32), Option<[f64; 3]>);
