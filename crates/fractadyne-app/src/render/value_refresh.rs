//! Which values of a custom formula a deep live view draws while they change (a slider drag, a
//! tour's gliding values; design/custom-formulas.md 4.10), as far as it is built.
//!
//! Today such a view draws the values that are set, and keeps its old picture until they stop. The
//! frame record says so ([`seen_bits`]), and nothing decides by that. With `VALUE_REFRESH` (off
//! by default), a refresh also stops when its values change ([`must_stop`]).
//!
//! ⛔**A pass on other values than its refresh's would mix two pictures.** A walk that is not pinned
//! restarts when its values change: its identity (`WalkSig`) has them. A PINNED one skips that test
//! (`decide`: "every sig input above is captured"), and the values are not captured, so it would
//! resume one picture's state under another's values. A value's change drops the view's reference,
//! and today that ends such a pin before its next pass. A view that keeps drawing one set of values
//! will not drop it, so [`must_stop`] does not rely on it. [`seen::REFRESH_DIFFERS`] says if a pass
//! could have mixed two.
//!
//! Values are named by their key, `CustomShader::picture`: the text, its values, and its slice with
//! every digit of its anchor. 0 is no custom formula.

/// A view's values as a frame begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Values {
    /// Those set, by the sliders or a tour.
    pub(crate) set: u64,
    /// Those the view draws.
    pub(crate) drawn: u64,
    /// Those of the picture on screen. `None`: not known. There is none yet, or it is the second
    /// graphics card's.
    pub(crate) shown: Option<u64>,
}

/// Whether a refresh must stop before its next pass: `refresh` is what its passes so far drew, and
/// `drawing` is what the next would. ⛔Asked before the pin's verdict, which goes on past a change of
/// reference at the same point (`same_point`), may show a finished walk of the old values, and for
/// a split refresh asks nothing of the reference.
pub(crate) fn must_stop(on: bool, refresh: u64, drawing: u64) -> bool {
    on && refresh != drawing
}

/// The bits of the frame record's `val_bits`. Part of its schema: append, never renumber.
pub(crate) mod seen {
    /// A live perturbation view of a custom formula. Without this one there are no others.
    pub(crate) const TRACKED: u8 = 1;
    /// The values drawn are not those set.
    pub(crate) const SET_DIFFERS: u8 = 2;
    /// The picture on screen is of other values than those drawn.
    pub(crate) const SHOWN_DIFFERS: u8 = 4;
    /// Which values the picture on screen is of is not known.
    pub(crate) const SHOWN_UNKNOWN: u8 = 8;
    /// ⛔A refresh is running, of other values than those drawn. A pass then would mix the two.
    pub(crate) const REFRESH_DIFFERS: u8 = 16;
}

/// What the frame record says of a view's values ([`seen`]). `refresh`: a running refresh's.
pub(crate) fn seen_bits(tracked: bool, v: Values, refresh: Option<u64>) -> u8 {
    if !tracked {
        return 0;
    }
    let bit = |on: bool, bit: u8| if on { bit } else { 0 };
    seen::TRACKED
        | bit(v.drawn != v.set, seen::SET_DIFFERS)
        | bit(v.shown.is_some_and(|s| s != v.drawn), seen::SHOWN_DIFFERS)
        | bit(v.shown.is_none(), seen::SHOWN_UNKNOWN)
        | bit(refresh.is_some_and(|r| r != v.drawn), seen::REFRESH_DIFFERS)
}

#[cfg(test)]
#[path = "../../tests/unit/render/value_refresh/tests.rs"]
mod tests;
