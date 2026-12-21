//! The state `FractadyneApp` stores: the app struct and its field types, grouped by domain.

use super::*;

/// Cache key for the interactive orbit (recompute only when these change).
#[derive(Clone, PartialEq)]
pub(crate) struct OrbitKey {
    pub(crate) px: f64,
    pub(crate) py: f64,
    pub(crate) cx: f64,
    pub(crate) cy: f64,
    pub(crate) upp: f64,
    /// The view's rotation: the cursor's pixel is another plane point on a turned view.
    pub(crate) rot: f64,
    pub(crate) julia: bool,
    pub(crate) formula: u32,
    /// The custom formula's key (0 for a built-in): every custom formula is `formula` 1000.
    pub(crate) custom: u64,
    pub(crate) jcx: f64,
    pub(crate) jcy: f64,
    /// The masses the orbit is bent by (`Masses::key`; 0 for none).
    pub(crate) masses: u64,
}

pub(crate) struct OrbitCacheEntry {
    pub(crate) key: OrbitKey,
    pub(crate) pts: Vec<(f64, f64)>,
    /// Each step's corners, where mirrors and lenses turned it (design/optics.md step 7; none without them,
    /// and none for a deep orbit, which the arbitrary-precision reference gives without them).
    pub(crate) corners: Vec<Vec<(f64, f64)>>,
}
