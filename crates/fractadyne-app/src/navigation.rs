//! Navigation: layout geometry, show modes, click zoom, view turns, resets, go-to and random locations.

use super::*;

/// The `[` and `]` keys' turn, degrees (design/view-rotation.md R4), and with Shift.
pub(crate) const VIEW_TURN_STEP: f64 = 15.0;
pub(crate) const VIEW_TURN_FINE: f64 = 1.0;
