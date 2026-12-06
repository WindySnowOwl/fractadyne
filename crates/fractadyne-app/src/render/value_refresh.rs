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
//! At 1 the reuse hold still keeps the old picture. At 2 (stage 3) a moving view keeps it only if
//! it is of the values drawn ([`wants_picture`]), and otherwise starts a new picture, as a zoom's
//! refresh does. A refresh started so is a VALUE REFRESH (`PinnedRefresh::value`), and four limits
//! hold for those only, whatever the card ([`Limits`]):
//!
//! 1. One pass at a time: never another until the last has finished. A pass still running past
//!    the pin gate's wait stops its refresh ([`is_late`]), and none starts until it has finished.
//! 2. Start small: a refresh's first pass is no larger than the start-up budget
//!    (`Perf::bootstrap_steps`), and each after it no larger than its cap, which starts at the
//!    first pass's size. Where the mode has no calibration, no pass is larger than the start-up
//!    budget, whatever its readings say ([`pass_cap`]).
//! 3. A cut-out: a pass that took [`CUT_OUT_MS`] or more stops value refreshes until the view is
//!    still. The old picture stays until then, and at the stop a value refresh draws the values
//!    stopped at first ([`Limits::settling`]).
//! 4. No growth without a reading: only a GPU reading of the refresh's own pass lets its cap grow
//!    ([`next_cap`]). Where the card or the mode has no calibration, a reading that lands on a
//!    frame that only reprojects is dropped (`Perf::paired_reading_prices`), and the pass is then
//!    priced by its completion, which can only shrink the cap. At the stop, the GPU readings of the
//!    motion's value passes size the refresh from its start ([`DragReadings`], the user,
//!    2026-12-06): still readings, not a guess.
//!
//! A value picture that fits one pass is drawn as any moving frame is, and is no refresh.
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

    /// Stage 3, once a frame for view `v` before anything is sized: what has come of its value passes.
    /// With the pin queue empty they have finished, and a late one is over. Their times, as they come,
    /// size the next pass ([`Limits::timed`]) and may cut value refreshes out. A still view ends the
    /// cut-out.
    pub(crate) fn value_times(&mut self, v: usize, moving: bool) {
        if !self.perf.value_motion {
            return;
        }
        let p = &mut self.perf;
        if p.pin_inflight[v] == 0 {
            p.value_limits[v].finished(p.pin_done_at[v].load(std::sync::atomic::Ordering::Relaxed));
        }
        for k in 0..UNTIMED_MAX {
            let Some(pass) = p.value_limits[v].untimed[k] else { continue };
            let gpu = p.late_readings[v].iter().find(|r| r.0 == pass.frame).map(|r| r.1).or_else(|| {
                (p.pin_pass_frame[v] == pass.frame && p.pin_pass_gpu_ms[v] >= 0.0).then_some(p.pin_pass_gpu_ms[v])
            });
            let Some(t) = pass_time(&pass, gpu, p.frame_idx, p.frame_period_ms) else { continue };
            if let Some(ms) = p.value_limits[v].timed(pass.frame, t) {
                crate::diag::log_line(
                    "render",
                    &format!(
                        "value refresh v{v}: a pass took {ms:.1} ms ({}): none starts again until the view is still",
                        if matches!(t, PassTime::Gpu(_)) { "its GPU time" } else { "to its completion, no GPU time came" },
                    ),
                );
            }
        }
        if !moving {
            p.value_limits[v].still();
        }
    }

    /// Stage 3: whether this still frame of view `v` is planned as a moving one ([`Limits::settling`]),
    /// by the picture on screen as the last frame left it.
    pub(crate) fn value_settling(&mut self, v: usize, fractal: FractalKind, julia: bool, magnification: f64, moving: bool) -> bool {
        let applies = self.perf.value_motion
            && fractal == FractalKind::Custom
            && !self.render_cli.run
            && !self.live_render_mode(fractal, julia, magnification).is_direct();
        let shown = on_screen(
            self.perf.hold_active[v],
            self.perf.content[v].hold_verified,
            self.perf.hold_values[v],
            self.ref_cache[v].shown_values,
        );
        let values = self.custom_key_for(fractal);
        self.perf.value_limits[v].settling(applies, moving, shown, values, crate::app_micros())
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
    /// Stage 3: the refresh running is a value refresh (`PinnedRefresh::value`).
    pub(crate) const VALUE_PIN: u8 = 32;
    /// Stage 3: the frame wanted a new picture of its values, and a limit kept the old one.
    pub(crate) const VALUE_HELD: u8 = 64;
    /// Stage 3: value refreshes are cut out until the view is still (a pass took `CUT_OUT_MS` or
    /// more, or ran late).
    pub(crate) const VALUE_CUT: u8 = 128;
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

// ---- Stage 3 (`VALUE_REFRESH` 2): a moving deep view draws the values it is at ----

/// A value pass that took this long or longer, ms, stops value refreshes until the view is still
/// (limit 3): half of what stops a test of them. The default; a test may set another
/// (`VALUE_CUT_OUT_MS`).
pub(crate) const CUT_OUT_MS: f64 = crate::tunables::VALUE_CUT_OUT_MS_DEFAULT;
/// How long, ms, a still view's frames may be planned as a moving view's for a picture of the values
/// it stopped at ([`Limits::settling`]). Past it the view settles as it would have.
pub(crate) const SETTLE_MS: f64 = 3000.0;
/// What a value refresh's passes are sized for, ms: a moving pass's.
pub(crate) const PASS_TARGET_MS: f64 = crate::tunables::MOTION_PASS_MS;
/// …and at the stop ([`Limits::settling`]), ms: any pin pass's (`MOTION_PIN_TARGET_MS`), which bounds a
/// value refresh's pass besides. The view is still, so its passes need not keep a drag smooth. Growth
/// still takes a GPU reading of the pass (limit 4). ⛔Held to the moving target, an all-inside stop on
/// the RTX 3080 ran passes of 0.4e9-0.9e9 steps, ~12 ms each and one a 35 ms frame: ~1.1 s for each
/// picture at 0.71 of the size (2026-12-04, step 4 case 2).
pub(crate) const STOP_PASS_TARGET_MS: f64 = crate::tunables::MOTION_PIN_TARGET_MS;
/// How many of a view's value passes are kept until their times come. One is in flight at a time,
/// and a time comes within `PIN_PRICE_WAIT_FRAMES` of its pass, so a few are plenty.
pub(crate) const UNTIMED_MAX: usize = 4;

/// Whether a frame wants a new picture of the values it draws (stage 3's one rule): a moving frame
/// of a live deep view of a custom formula, whose picture on screen is not of them. `None`, not
/// known whose it is, is not of them.
pub(crate) fn wants_picture(on: bool, tracked: bool, moving: bool, shown: Option<u64>, drawn: u64) -> bool {
    on && tracked && moving && drawn != 0 && shown != Some(drawn)
}

/// One pass of a value refresh, kept until its time comes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ValuePass {
    /// The frame it went out on (its GPU reading names it), and its nominal steps.
    pub(crate) frame: u64,
    pub(crate) steps: u64,
    /// The samples it ran at (0 = not known): its iterations are `steps / px`.
    pub(crate) px: u64,
    /// The refresh it is of: that refresh's first frame.
    pub(crate) refresh: u64,
    /// When it went out, and when it was seen to have finished (µs, `app_micros`; 0 = not yet).
    pub(crate) sent_us: u64,
    pub(crate) done_us: u64,
}

/// What a value pass took.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PassTime {
    /// Its own GPU reading, ms.
    Gpu(f64),
    /// No reading came: the wall time to its completion less the pipeline's, ms, as the walk's
    /// pricing has it (`decide_walk_price`'s stand-in).
    Completion(f64),
}

impl PassTime {
    pub(crate) fn ms(self) -> f64 {
        match self {
            PassTime::Gpu(ms) | PassTime::Completion(ms) => ms,
        }
    }
}

/// The GPU readings of a motion's value passes, summed: steps, iterations and ms. What a value
/// refresh at the stop is sized by from its start ([`DragReadings::fit`]), where growing from its
/// first pass by doubling took most of its passes. ⛔On PLUTO's RX 6800 XT an all-inside stop's
/// refresh at 97x73 began at 3.85M steps and doubled to 6e7 by its eighth pass: 26 passes of two
/// ~45 ms frames each, 2.56 s, its picture up 1.1 s after the walk at rest's with stage 3 off
/// (step 4 case 2, 2026-12-06). Its drag's own readings fitted 6e7 from the start.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct DragReadings {
    pub(crate) steps: f64,
    pub(crate) iters: f64,
    pub(crate) ms: f64,
}

impl DragReadings {
    /// A pass of `steps` at `px` samples took `ms` on the GPU. A time of 0 says nothing (the RX 6800
    /// XT's timestamps read 0.0 for passes that ran), nor does a pass of unknown samples.
    pub(crate) fn add(&mut self, steps: u64, px: u64, ms: f64) {
        if steps == 0 || px == 0 || !ms.is_finite() || ms <= 0.0 {
            return;
        }
        self.steps += steps as f64;
        self.iters += steps as f64 / px as f64;
        self.ms += ms;
    }

    /// The steps a pass at `px` samples may carry to take `target_ms` by these readings: what fits
    /// both their steps a ms (a card kept busy) and their iterations a ms (a pass of few samples runs
    /// at its iterations' pace, whatever its steps). The sums bound each from below, so the smaller
    /// fit is a cautious one. 0: no reading, or no samples.
    pub(crate) fn fit(&self, px: u64, target_ms: f64) -> u64 {
        if self.ms <= 0.0 || px == 0 {
            return 0;
        }
        let by_steps = self.steps / self.ms * target_ms;
        let by_iters = self.iters / self.ms * target_ms * px as f64;
        by_steps.min(by_iters).min(u64::MAX as f64) as u64
    }
}

/// A view's value refreshes, as far as stage 3's limits need to know them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Limits {
    /// The value refresh running, or the last one: its first frame (0 = none yet).
    pub(crate) refresh: u64,
    /// The steps its next pass may carry (limits 2 and 4).
    pub(crate) cap: u64,
    /// Its passes, and those of earlier ones, whose times have not come.
    pub(crate) untimed: [Option<ValuePass>; UNTIMED_MAX],
    /// No value refresh starts until the view is still (limit 3).
    pub(crate) cut_out: bool,
    /// A value pass ran past the pin gate's wait: its refresh was stopped, and none starts until the
    /// view's pin passes have all finished (limit 1).
    pub(crate) late: bool,
    /// The frame on which a value refresh was wanted and a limit held it back (the record's
    /// [`seen::VALUE_HELD`]).
    pub(crate) held_frame: u64,
    /// When the view stopped with no picture of its values up, µs (`app_micros`), while its frames
    /// are planned as a moving view's ([`Limits::settling`]); 0 = not.
    pub(crate) settle_from: u64,
    /// The view moved on its last frame.
    pub(crate) was_moving: bool,
    /// The values the view stopped at, while its frames are planned as a moving view's.
    pub(crate) settle_values: u64,
    /// A value refresh of them ended blank ([`Limits::ended_blank`]): none starts until the view moves.
    pub(crate) blank_stop: bool,
    /// The GPU readings of this motion's value passes: a new motion starts them again.
    pub(crate) drag: DragReadings,
}

impl Limits {
    /// May a value refresh start, with `inflight` of the view's pin passes in the queue? Not while
    /// cut out, nor while a late pass runs, nor while any pass is in flight (limits 1 and 3), nor at a
    /// stop whose values' refresh ended blank ([`Limits::ended_blank`]).
    pub(crate) fn may_start(&self, inflight: u32) -> bool {
        !self.cut_out && !self.late && !self.blank_stop && inflight == 0
    }

    /// A value refresh began on `frame` with a pass of `steps` at `px` samples, sent at `sent_us`:
    /// its cap starts at that pass's size (limit 2), and at the stop at what the motion's readings
    /// fit [`STOP_PASS_TARGET_MS`] at its samples, if that is more ([`DragReadings::fit`]).
    pub(crate) fn begin(&mut self, frame: u64, steps: u64, px: u64, sent_us: u64) {
        self.refresh = frame;
        self.cap = steps.max(1);
        if self.settle_from != 0 {
            self.cap = self.cap.max(self.drag.fit(px, STOP_PASS_TARGET_MS));
        }
        self.sent(frame, steps, px, sent_us);
    }

    /// Another pass of the refresh running went out, of `steps` at `px` samples.
    pub(crate) fn sent(&mut self, frame: u64, steps: u64, px: u64, sent_us: u64) {
        let pass = ValuePass {
            frame,
            steps,
            px,
            refresh: self.refresh,
            sent_us,
            done_us: 0,
        };
        // Full, the oldest goes untimed: it can no longer make a cap grow.
        let k = self.untimed.iter().position(Option::is_none).unwrap_or_else(|| {
            (0..UNTIMED_MAX).min_by_key(|&k| self.untimed[k].map_or(0, |p| p.frame)).unwrap_or(0)
        });
        self.untimed[k] = Some(pass);
    }

    /// None of the view's pin passes is in the queue, the last having finished at `done_us`: those
    /// not yet seen to have finished have, and a late one is over.
    pub(crate) fn finished(&mut self, done_us: u64) {
        self.late = false;
        for p in self.untimed.iter_mut().flatten().filter(|p| p.done_us == 0) {
            p.done_us = done_us.max(p.sent_us);
        }
    }

    /// The pass that went out on `frame` took `t`. The cap of the refresh running follows it
    /// ([`next_cap`]), for [`STOP_PASS_TARGET_MS`] at the stop and [`PASS_TARGET_MS`] otherwise; a pass
    /// of an earlier refresh sizes nothing. A GPU reading joins the motion's ([`DragReadings`]); at
    /// the stop, one within the target keeps the cap at least at what they fit (one over it still
    /// shrinks it). `Some(ms)`: the cut-out begins.
    pub(crate) fn timed(&mut self, frame: u64, t: PassTime) -> Option<f64> {
        let k = self.untimed.iter().position(|p| p.is_some_and(|p| p.frame == frame))?;
        let pass = self.untimed[k].take()?;
        if let PassTime::Gpu(ms) = t {
            self.drag.add(pass.steps, pass.px, ms);
        }
        if self.refresh != 0 && pass.refresh == self.refresh {
            let target = if self.settle_from != 0 { STOP_PASS_TARGET_MS } else { PASS_TARGET_MS };
            self.cap = next_cap(self.cap, pass.steps, t, target);
            if self.settle_from != 0 && matches!(t, PassTime::Gpu(ms) if ms <= target) {
                self.cap = self.cap.max(self.drag.fit(pass.px, target));
            }
        }
        let ms = t.ms();
        (ms >= crate::tunables::cost().value_cut_out_ms && !self.cut_out).then(|| {
            self.cut_out = true;
            ms
        })
    }

    /// The view is still: the cut-out ends.
    pub(crate) fn still(&mut self) {
        self.cut_out = false;
    }

    /// Stage 3 at the stop (the user, 2026-12-02): is this still frame planned as a moving one, so a
    /// value refresh draws the values the view stopped at (`values`)? From the first still frame after
    /// motion, while the picture on screen (`on_screen`, [`on_screen`]) is not of them, for at most
    /// [`SETTLE_MS`]. ⛔Without it the walk at rest held the picture on screen until it finished, the
    /// drag's first one when value refreshes had been cut out: 23-30 s on PLUTO's RTX 3070.
    /// `applies`: stage 3 is on, and this is a live deep view of a custom formula. Meanwhile its value
    /// passes are sized for [`STOP_PASS_TARGET_MS`], and a value refresh of the values that ends blank
    /// ends it ([`Limits::ended_blank`]).
    pub(crate) fn settling(&mut self, applies: bool, moving: bool, on_screen: Option<u64>, values: u64, now_us: u64) -> bool {
        if !applies || moving || values == 0 {
            let moving_now = applies && moving && values != 0;
            // A new motion: its own readings size its stop.
            if !moving_now || !self.was_moving {
                self.drag = DragReadings::default();
            }
            self.settle_from = 0;
            self.was_moving = moving_now;
            self.blank_stop &= !moving;
            return false;
        }
        if std::mem::take(&mut self.was_moving) {
            self.settle_from = now_us.max(1);
        }
        let over = now_us.saturating_sub(self.settle_from) as f64 > SETTLE_MS * 1000.0;
        if self.settle_from == 0 || on_screen == Some(values) || over {
            self.settle_from = 0;
            return false;
        }
        self.settle_values = values;
        true
    }

    /// A value refresh of `values` walked to its whole ask and nothing in it escaped (`PinStop::Blank`,
    /// which never takes the screen). At the stop, of the values stopped at, that is their picture: the
    /// whole view inside. Another refresh would draw it again, so the stop is over: no value refresh
    /// starts until the view moves, and the walk at rest draws the picture at full size, as with stage 3
    /// off. ⛔Without it an all-inside stop drew one value refresh after another until [`SETTLE_MS`]:
    /// the final picture 4.3 s after let-go against 1.0-1.3 s off (RTX 3080, 2026-12-04, step 4 case 2).
    pub(crate) fn ended_blank(&mut self, values: u64) {
        if self.settle_from != 0 && values != 0 && values == self.settle_values {
            self.settle_from = 0;
            self.blank_stop = true;
        }
    }
}

/// A value pass's time: its GPU reading if one came (`gpu`), or else, once the pass is seen to have
/// finished and `PIN_PRICE_WAIT_FRAMES` have passed since it went out (`frame` is now), its
/// completion's stand-in. `None`: not yet.
pub(crate) fn pass_time(p: &ValuePass, gpu: Option<f64>, frame: u64, frame_period_ms: f64) -> Option<PassTime> {
    if let Some(ms) = gpu.filter(|ms| ms.is_finite() && *ms >= 0.0) {
        return Some(PassTime::Gpu(ms));
    }
    if p.done_us == 0 || frame.saturating_sub(p.frame) < crate::tunables::PIN_PRICE_WAIT_FRAMES {
        return None;
    }
    let wall = p.done_us.saturating_sub(p.sent_us) as f64 / 1000.0;
    let period = if frame_period_ms.is_finite() { frame_period_ms.max(0.0) } else { 0.0 };
    Some(PassTime::Completion((wall - f64::from(crate::tunables::PIN_PASS_FRAMES) * period).max(0.0)))
}

/// The cap after a pass of `steps` of the refresh took `t` (limits 2 and 4), for passes of
/// `target_ms` ([`PASS_TARGET_MS`], or [`STOP_PASS_TARGET_MS`] at the stop). A pass over the target
/// shrinks it to what would have fit, whatever the time came from. Only a GPU reading within the
/// target lets it grow: to what fits the target at that pass's speed, never past twice that pass. A
/// completion within the target changes nothing, and a time of 0 says nothing (the RX 6800 XT's
/// timestamps read 0.0 for passes that ran).
pub(crate) fn next_cap(cap: u64, steps: u64, t: PassTime, target_ms: f64) -> u64 {
    let ms = t.ms();
    if steps == 0 || !(ms > 0.0) || !ms.is_finite() {
        return cap;
    }
    let fit = (steps as f64 * target_ms / ms).min(u64::MAX as f64) as u64;
    match t {
        _ if ms > target_ms => cap.min(fit.max(1)),
        PassTime::Gpu(_) => cap.max(fit.min(steps.saturating_mul(2))),
        PassTime::Completion(_) => cap,
    }
}

/// Is a value pass late? One still in the queue (`inflight`) `age_us` after it went out, past the
/// pin gate's wait (`limit_us`, `render::pin_gate_timeout_us`): the gate would let another out
/// behind it, and a value refresh stops instead (limit 1).
pub(crate) fn is_late(inflight: u32, age_us: u64, limit_us: u64) -> bool {
    inflight > 0 && age_us > limit_us
}

/// The steps a value refresh's next pass may carry: its cap (limits 2 and 4), and where the view's
/// mode has no calibration (`calibrated`, `Perf::calibrated_mode`: both RTX 3070s, floatexp on every
/// card) never more than the start-up budget (`startup`, `Perf::bootstrap_steps`), whatever its
/// readings say (the user, 2026-12-05). ⛔Without it a floatexp drag on the RTX 3080 grew its passes to
/// 4.17e9 steps against a start-up budget of 4e8: each GPU reading of 0.0-0.1 ms (pixels that escaped
/// early) doubled the cap, as [`next_cap`] allows (step 4 case 6). The readings are of the refresh's own
/// frames, so dropping those that land on a frame that only reprojects did not hold it.
pub(crate) fn pass_cap(cap: u64, calibrated: bool, startup: u64) -> u64 {
    if calibrated {
        cap
    } else {
        cap.min(startup)
    }
}

/// The iterations a pass of `px` samples may carry under a cap of `cap` steps, at least one; 0 = no
/// cap.
pub(crate) fn cap_iters(cap: u64, px: u64) -> u32 {
    if cap == 0 {
        return 0;
    }
    u32::try_from(cap / px.max(1)).unwrap_or(u32::MAX).max(1)
}

/// The values of the picture on screen, for the frame record: the held picture's while one is shown
/// (`display_hold`, over a snapshot: `hold_verified`), and otherwise the texture's (`texture`,
/// `RefCache::shown_values`). ⛔The texture's alone said a picture of the last values was up for the
/// whole walk after a drag, while the snapshot of the drag's first values stood over it (PLUTO's RTX
/// 3070, 2026-12-02).
pub(crate) fn on_screen(display_hold: bool, hold_verified: bool, held: Option<u64>, texture: Option<u64>) -> Option<u64> {
    if display_hold && hold_verified {
        held
    } else {
        texture
    }
}

/// The policy a pinned refresh's verdict goes by: a value refresh at the stop ([`Limits::settling`])
/// ends once its picture has converged (`RefreshPolicy::Converged`), whatever the view's own (`base`).
/// It is the small first picture of the values stopped at, and the walk at rest goes on to the end:
/// walked to its whole ask on this PC's RTX 3070 it took 22 passes (0.8 s), every pixel escaped by
/// 3,800 of 60,000 iterations (2026-12-02).
pub(crate) fn pin_policy(value_pin: bool, settling: bool, base: super::RefreshPolicy) -> super::RefreshPolicy {
    if value_pin && settling {
        super::RefreshPolicy::Converged
    } else {
        base
    }
}

/// Has a walk at rest that keeps a value refresh's picture (the small one drawn at the stop, or one
/// adopted while moving) a picture of its own to show instead (the user, 2026-12-02)? Its latest
/// reading (`tag`, `cursor`, `escaped` of `px`, the top of its escapes `esc_max_bits`) is of a pass sent
/// after the snapshot was taken (`since`: a still view runs nothing else), it shows a picture, and the
/// walk is past `RANGE_TOP_MARGIN` times the top of the escapes it has seen: none came in the last
/// fifth of it, the test a pin's early finish makes (`RefreshPolicy::Converged`). ⛔Held to the walk's
/// end, PLUTO's RTX 3070 showed the 32x24 picture for 25 s; its walk passed this 2.9 s after let-go.
pub(crate) fn walk_converged(tag: u64, cursor: u32, escaped: u32, px: u32, esc_max_bits: u32, since: u64) -> bool {
    let top = f32::from_bits(esc_max_bits);
    tag > since
        && super::content_has_detail(escaped, px)
        && esc_max_bits != u32::MAX
        && top.is_finite()
        && top > 0.0
        && f64::from(cursor) >= f64::from(top) * crate::tunables::RANGE_TOP_MARGIN
}

/// The frame record's stage 3 bits ([`seen`]).
pub(crate) fn motion_bits(value_pin: bool, held: bool, cut_out: bool) -> u8 {
    let bit = |on: bool, bit: u8| if on { bit } else { 0 };
    bit(value_pin, seen::VALUE_PIN) | bit(held, seen::VALUE_HELD) | bit(cut_out, seen::VALUE_CUT)
}

#[cfg(test)]
#[path = "../../tests/unit/render/value_refresh/tests.rs"]
mod tests;
