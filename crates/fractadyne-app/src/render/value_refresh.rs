//! Which values of a custom formula a deep live view draws while they change (a slider drag, a
//! tour's gliding values; design/custom-formulas.md 4.10), as far as it is built.
//!
//! Today such a view draws the values that are set, and keeps its old picture until they stop. The
//! frame record says so ([`seen_bits`]), and nothing decides by that. With `VALUE_REFRESH` (off
//! by default), as far as it is built:
//!
//! - While it moves, the view draws one set of values until its turn is over, and then takes up
//!   the latest ([`to_draw`]). `build_params` swaps that formula in for the frame it builds and
//!   puts the one set back, so all of the frame is of one set, and nothing outside it (an
//!   export, a rendered tour, the panel) sees any but the one set.
//! - Its reference is kept while the values set change, so a reference knows its values
//!   (`RefCache::ref_values`). It is never installed for other values than the view draws, and
//!   is dropped before a frame that draws others.
//! - A refresh stops when its values change ([`must_stop`]).
//!
//! The reuse hold still keeps the old picture: a value's refresh does not start yet.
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

use crate::custom_formula::CustomFormula;
use crate::FractalKind;
use std::sync::Arc;

/// How many frames a view waits for the picture of the values it draws before it takes up the
/// latest, when no refresh of them is running. A running refresh has its own bound,
/// `PIN_MAX_FRAMES`, and this is the same length: it is for values whose refresh never starts.
pub(crate) const VALUE_WAIT_FRAMES: u64 = crate::tunables::PIN_MAX_FRAMES;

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

/// What else [`to_draw`] depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Progress {
    /// This applies: it is switched on, and this is a live perturbation view of a custom formula.
    pub(crate) applies: bool,
    /// The view is in motion.
    pub(crate) moving: bool,
    /// The values set are drawn by the same module as those drawn: only numbers differ. Another text,
    /// or a slice that tilts something else, is another module, and is never put off.
    pub(crate) same_module: bool,
    /// A pinned refresh of the values drawn is running.
    pub(crate) refreshing: bool,
    /// A refresh of the values drawn ended and its picture was not shown. It was stopped, or nothing in
    /// it escaped (`PinStop::Blank`, which never takes the screen: one end of a slider can make the
    /// whole view inside). Waiting for that picture would keep the view there until the drag ends.
    /// ⛔Only a refresh OF THE VALUES DRAWN NOW. One that [`must_stop`] ended was of the values
    /// before them, and says nothing of these: counted, it would skip their picture.
    pub(crate) ended_unshown: bool,
    /// Frames since the view took up the values it draws.
    pub(crate) waited: u64,
}

/// The values this frame draws.
pub(crate) fn to_draw(v: Values, p: Progress) -> u64 {
    if !p.applies || !p.moving || !p.same_module || v.drawn == 0 {
        return v.set;
    }
    // ⛔Not in the middle of a refresh, whose passes would be of two pictures. But only of the values'
    // FIRST one: when one ends unshown, the next starts IN THE SAME FRAME, of the same values, and
    // if that kept them too the view would draw them for as long as it moved. [`must_stop`] ends
    // it before its next pass.
    if p.refreshing && !p.ended_unshown {
        return v.drawn;
    }
    let done = v.shown == Some(v.drawn) || p.ended_unshown || p.waited >= VALUE_WAIT_FRAMES;
    if done {
        v.set
    } else {
        v.drawn
    }
}

/// Whether a refresh must stop before its next pass: `refresh` is what its passes so far drew, and
/// `drawing` is what the next would. ⛔Asked before the pin's verdict, which goes on past a change of
/// reference at the same point (`same_point`), may show a finished walk of the old values, and for
/// a split refresh asks nothing of the reference.
pub(crate) fn must_stop(on: bool, refresh: u64, drawing: u64) -> bool {
    on && refresh != drawing
}

/// The formula a view draws while that can be other than the one set (`VALUE_REFRESH`).
#[derive(Clone, Default)]
pub(crate) struct DrawnFormula {
    /// `None`: it draws the one set.
    pub(crate) formula: Option<Arc<CustomFormula>>,
    /// The frame it took up these values on.
    pub(crate) since: u64,
    /// [`Progress::ended_unshown`].
    pub(crate) ended_unshown: bool,
}

impl crate::FractadyneApp {
    /// With `VALUE_REFRESH` on, the custom formula this frame of view `v` draws. A moving deep view
    /// keeps one set of values until its turn is over ([`to_draw`]); anything else, the one set.
    pub(crate) fn choose_drawn(
        &mut self,
        fractal: FractalKind,
        julia: bool,
        magnification: f64,
        moving: bool,
        v: usize,
    ) -> Option<Arc<CustomFormula>> {
        let live = fractal == FractalKind::Custom && !self.render_cli.run;
        let deep = live && !self.live_render_mode(fractal, julia, magnification).is_direct();
        let Some(set) = self.custom.clone().filter(|_| deep) else {
            self.drawn[v] = DrawnFormula::default();
            return self.custom.clone();
        };
        let held = self.drawn[v].formula.clone();
        let values = Values {
            set: set.shader.picture,
            drawn: held.as_ref().map_or(0, |f| f.shader.picture),
            shown: self.ref_cache[v].shown_values,
        };
        let progress = Progress {
            applies: true,
            moving,
            same_module: held.as_ref().is_some_and(|f| f.source == set.source && f.shader.key == set.shader.key),
            refreshing: self.perf.pin[v].is_some(),
            ended_unshown: self.drawn[v].ended_unshown,
            waited: self.perf.frame_idx.saturating_sub(self.drawn[v].since),
        };
        match held.filter(|_| to_draw(values, progress) == values.drawn) {
            Some(same) => Some(same),
            None => {
                self.drawn[v] = DrawnFormula { formula: Some(set.clone()), since: self.perf.frame_idx, ended_unshown: false };
                Some(set)
            }
        }
    }

    /// What a reference must have been built for to be view `v`'s: the formula it draws, whether or
    /// not a frame of it is being built.
    pub(crate) fn view_reference_key(&self, v: usize) -> u64 {
        match self.drawn[v].formula.as_ref().filter(|_| self.fractal == FractalKind::Custom) {
            Some(f) if f.shader.perturbation.is_ok() => f.shader.picture,
            Some(_) => 0,
            None => self.custom_reference_key(),
        }
    }

    /// Drop what view `v` has of a reference for other values than the ones this frame draws, parked
    /// builds too. ⛔Asked of the reference itself (`RefCache::ref_values`) before every frame, not
    /// wherever values change: a view can change them while it draws directly, and come back deep.
    pub(crate) fn drop_refs_of_other_values(&mut self, v: usize) {
        let key = self.view_reference_key(v);
        let cache = &mut self.ref_cache[v];
        if cache.ref_pt.is_some() && cache.ref_values != key {
            cache.ref_pt = None;
        }
        for parked in [&mut self.pending_coarse[v], &mut self.pending_install[v]] {
            if parked.as_ref().is_some_and(|r| r.custom_key() != key) {
                *parked = None;
            }
        }
    }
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
