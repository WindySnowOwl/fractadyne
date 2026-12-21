//! The self-test `value-stop`: with `VALUE_REFRESH` on, a pinned refresh stops before any pass on
//! other values of a custom formula than its own (`render::value_refresh::must_stop`,
//! design/custom-formulas.md 4.10). And what it shares with `value_drawn`.
//!
//! The frames of a moving deep view are planned (`build_params`) and NOTHING IS DRAWN, so no pass
//! goes to the GPU, whatever they would send. A refresh is under way, and the values change in the
//! middle of it while the reference stays. (In the app with the setting off, a change also drops
//! the reference, and that ends the refresh by itself. With it on, a view keeps its values while
//! its refresh runs. So neither shows what the stop is for, and the test makes the change itself.)
//! With the setting off, the control, the refresh must go on: a later pass, from the old values'
//! state, on the new ones. With it on, it must stop before one. And it must not stop while its
//! values are its own.

use super::SelfCheck;
use crate::custom_formula::CustomFormula;
use crate::harness::corpus_view::{corpus_view, SEAHORSE_4E12};
use crate::render::value_refresh::{seen, DrawnFormula};
use crate::render::WalkSig;
use crate::{ColorMethod, FractalKind};
use std::sync::Arc;
use super::{push_check, Suite};

/// As small as the live experiments were, though nothing is drawn.
pub(super) const PANEL: [u32; 2] = [32, 24];
/// Less than the whole ask (32 x 24 pixels of 60,000 iterations, 4.6e7 steps), so that a refresh
/// takes several passes.
pub(super) const BUDGET: u64 = 8_000_000;
pub(super) const FORMULA: &str = "z = z^2 + c + p1";
/// A tenth and a fifth of the view's height.
const FIRST: (f64, f64) = (1e-13, 0.0);
const SECOND: (f64, f64) = (2e-13, 0.0);
/// The frames planned after the values change.
const AFTER: usize = 4;
const NAME: &str = "a pinned refresh stops before a pass on other values than its own";

/// What one planned frame would do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Planned {
    /// It would send a pass of a refresh that is not its first: a later window of a walk, which goes on
    /// from its state, or a later set of a split refresh's pixels.
    pub(super) later: bool,
    /// The frame record says that the refresh is not of the values this frame draws.
    pub(super) differs: bool,
    /// The values it draws, and the frame record's bits for them.
    pub(super) drawn: u64,
    pub(super) bits: u8,
}

/// How a refresh under way is left before the values change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Under {
    /// A walk, part-way.
    Walk,
    /// A split refresh, one set of its four done.
    Split,
    /// A walk whose passes are all done, waiting for its reading.
    Finished,
}

/// One case, and what must come of it.
struct Case {
    under: Under,
    /// Whether the values change.
    change: bool,
    /// The setting.
    on: bool,
    stops: bool,
    /// Passes of it are planned on other values than its own.
    mixes: bool,
    /// It plans later passes. `None`: the case does not ask.
    goes_on: Option<bool>,
}

/// What the cases found.
struct Found {
    wrong: Vec<String>,
    cases: usize,
    /// Passes on other values than their refresh's, and the refreshes of those that then finished.
    mixed: usize,
    mixed_finished: usize,
    /// The reference was the same throughout.
    same_ref: bool,
}

impl crate::FractadyneApp {
    /// One frame of the planned view, moving or still.
    pub(super) fn planned_value_frame(&mut self, moving: bool) -> Planned {
        self.planned_value_frame_of(moving, PANEL, BUDGET)
    }

    /// [`Self::planned_value_frame`] on another panel (the viewport is of its size), at most `budget`
    /// steps a pass.
    #[inline(never)]
    pub(super) fn planned_value_frame_of(&mut self, moving: bool, panel: [u32; 2], budget: u64) -> Planned {
        self.perf.fe_budget = [budget; 2];
        self.perf.fe_budget_ok = [true; 2];
        self.perf.frame_idx += 1;
        self.perf.fed_frame = [self.perf.frame_idx; 2];
        // Nothing is sent, so nothing will land: each pass has, by the next frame.
        self.perf.pin_inflight[0] = 0;
        self.perf.chunk_inflight[0] = None;
        self.perf.chunk_running[0] = None;
        let center_bf = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let (center, span) = (self.viewport.center_f64(), self.viewport.complex_span_fe());
        let (mag, l2) = (self.viewport.magnification(), self.viewport.log2_magnification());
        let iters = self.render_cfg.max_iter;
        let p = self.build_params(center_bf, center, span, mag, l2, self.fractal, false, iters, moving, 1, panel, 0, None);
        // What the GPU would say: these pixels are all of that view. The reuse hold keeps no other
        // picture, so without it every frame here would be a new one. Not of a pinned refresh's pass.
        // ⛔Whether they are a WHOLE picture is the app's to say (`ContentTrack::live_complete`), never
        // this function's: one that said so of a walk's first pass hid what a view does after it was
        // taken as stopped in the middle of a drag (`value_false_stop`).
        if p.reproject == 0 && self.perf.pin[0].is_none() {
            let stamp = self.perf.content[0].live_stamp;
            self.perf.pixels_stamp[0].store(stamp, std::sync::atomic::Ordering::SeqCst);
        }
        let window = matches!(p.chunk_range, Some([a, b]) if a > 0 && a < b);
        let set = p.split[0] > 1 && p.split[1] > 0;
        let bits = self.perf.rec[0].val_bits;
        Planned {
            later: p.reproject == 0 && (window || set),
            differs: bits & seen::REFRESH_DIFFERS != 0,
            drawn: p.custom.as_ref().map_or(0, |s| s.picture),
            bits,
        }
    }

    /// Plans still frames until the app says that their picture is whole. Whether it did.
    pub(super) fn planned_whole_picture(&mut self, panel: [u32; 2], budget: u64) -> bool {
        (0..400).any(|_| {
            self.planned_value_frame_of(false, panel, budget);
            self.perf.content[0].live_complete
        })
    }

    /// Runs `test` on the planned view: `first` at 3.9e12x on a small panel, its whole reference built.
    /// `test` sets `VALUE_REFRESH` as it needs it (off to begin with, stage 3 too: `value_motion`).
    /// Everything is put back after. `None`: no reference in 30 s. ⛔Stage 3 off by its own switch: with
    /// it on by default (2026-12-06), `value-drawn` and `value-false-stop`, which test stages 1 and 2,
    /// ran with stage 3 on and failed 3 of their checks.
    #[inline(never)]
    pub(super) fn in_planned_value_view<T>(
        &mut self,
        first: &Arc<CustomFormula>,
        test: impl FnOnce(&mut Self) -> T,
    ) -> Option<T> {
        let saved_view = (self.viewport.clone(), self.fractal, self.julia_mode, self.coloring.color_method, self.custom.clone());
        let saved_cfg = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa, self.allow_tiled_settle);
        let saved_refs = self.ref_cache.clone();
        let saved_budget = (self.perf.fe_budget, self.perf.fe_budget_ok, self.perf.fed_frame, self.perf.actuators);
        let saved_values = (self.perf.value_refresh, self.perf.values_set, self.perf.value_seq, self.drawn.clone());
        let saved_pixels = self.perf.pixels_stamp[0].load(std::sync::atomic::Ordering::SeqCst);
        let saved_content = (self.perf.content[0].live_complete, self.perf.content[0].live_stamp, self.perf.content[0].live_tag);
        let saved_motion = self.perf.value_motion;
        // Planned, never drawn: a card that cannot walk this view plans one here all the same.
        self.perf.actuators = Some(crate::render::Actuators::new(true, true, self.perf.ts_supported, 0));
        self.perf.value_refresh = false;
        self.perf.value_motion = false;
        self.drawn = Default::default();
        (self.fractal, self.julia_mode) = (FractalKind::Custom, false);
        self.custom = Some(first.clone());
        self.coloring.color_method = ColorMethod::Smooth;
        self.render_cfg.max_iter = corpus_view(SEAHORSE_4E12).iters;
        self.render_cfg.auto_iter = false;
        self.render_cfg.aa = 1;
        self.allow_tiled_settle = false;
        self.viewport.set_size(f64::from(PANEL[0]), f64::from(PANEL[1]));
        let v = corpus_view(SEAHORSE_4E12);
        self.viewport.set_center_log2mag(v.re, v.im, v.log2mag);
        self.invalidate_refs();
        self.perf.pin = [None, None];
        self.perf.tile_state = [None, None];
        self.perf.tile_pending = [false, false];
        // The whole reference: a partial one grows, and each install can end a refresh by itself.
        let t0 = std::time::Instant::now();
        let ready = |app: &Self| app.ref_cache[0].ref_pt.is_some() && !app.ref_cache[0].partial && app.recompute_rx[0].is_none();
        while !ready(self) && t0.elapsed().as_secs() < 30 {
            self.planned_value_frame(false);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let out = ready(self).then(|| test(self));

        // Everything above was planned for another view: nothing of it may go on into the next group.
        self.invalidate_refs();
        self.perf.pin = [None, None];
        self.perf.chunk_dirty[0] = false;
        self.perf.chunk_sig[0] = WalkSig::NONE;
        self.perf.chunk_cursor[0] = 0;
        self.perf.chunk_inflight[0] = None;
        self.perf.chunk_running[0] = None;
        self.perf.chunk_bands[0] = [0; crate::tunables::CHUNK_BANDS];
        self.perf.chunk_pending[0] = false;
        self.perf.pin_inflight[0] = 0;
        self.perf.hold_active[0] = false;
        self.perf.walk_state_gone[0] = false;
        self.perf.tile_state = [None, None];
        self.perf.tile_pending = [false, false];
        (self.perf.value_refresh, self.perf.values_set, self.perf.value_seq, self.drawn) = saved_values;
        self.perf.value_motion = saved_motion;
        self.perf.pixels_stamp[0].store(saved_pixels, std::sync::atomic::Ordering::SeqCst);
        let ct = &mut self.perf.content[0];
        (ct.live_complete, ct.live_stamp, ct.live_tag) = saved_content;
        (self.perf.fe_budget, self.perf.fe_budget_ok, self.perf.fed_frame, self.perf.actuators) = saved_budget;
        self.ref_cache = saved_refs;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa, self.allow_tiled_settle) = saved_cfg;
        (self.viewport, self.fractal, self.julia_mode, self.coloring.color_method, self.custom) = saved_view;
        out
    }

    /// A refresh of `formula` begun afresh: a whole picture is drawn, the view goes an octave deeper and
    /// moves, and a refresh of it starts and plans a later pass. Then it is left as `under`. Whether
    /// all of that happened. ⚠The reference on hand is taken for `formula`'s: nothing is drawn by it.
    #[inline(never)]
    pub(super) fn begin_planned_refresh(&mut self, formula: &Arc<CustomFormula>, under: Under) -> bool {
        let v = corpus_view(SEAHORSE_4E12);
        self.custom = Some(formula.clone());
        self.drawn = Default::default();
        self.ref_cache[0].ref_values = formula.shader.picture;
        self.perf.pin = [None, None];
        self.perf.chunk_dirty[0] = false;
        self.perf.chunk_sig[0] = WalkSig::NONE;
        self.perf.chunk_cursor[0] = 0;
        self.perf.walk_state_gone[0] = false;
        self.viewport.set_center_log2mag(v.re.clone(), v.im.clone(), v.log2mag - 1.0);
        let whole = self.planned_whole_picture(PANEL, BUDGET);
        self.viewport.set_center_log2mag(v.re, v.im, v.log2mag);
        let begun = whole && (0..20).any(|_| {
            let f = self.planned_value_frame(true);
            f.later && !f.differs && self.perf.pin[0].is_some()
        });
        let Some(pin) = self.perf.pin[0].as_mut().filter(|_| begun) else { return false };
        let ask = pin.gpu_iter;
        match under {
            Under::Walk => self.perf.chunk_cursor[0] < ask,
            Under::Split => {
                (pin.split, pin.split_next) = (4, 1);
                true
            }
            Under::Finished => {
                self.perf.chunk_cursor[0] = ask;
                true
            }
        }
    }

    /// The check's cases, on the planned view.
    #[inline(never)]
    fn value_stop_cases(&mut self, first: &Arc<CustomFormula>, second: &Arc<CustomFormula>) -> Found {
        let orbit = (self.ref_cache[0].orbit_id, self.ref_cache[0].orbit_len);
        let case = |under, change, on, stops, mixes, goes_on| Case { under, change, on, stops, mixes, goes_on };
        let cases = [
            case(Under::Walk, true, false, false, true, Some(true)),
            case(Under::Walk, true, true, true, false, None),
            case(Under::Split, true, false, false, true, Some(true)),
            case(Under::Split, true, true, true, false, None),
            // It has no pass left to send, and off, it waits to be shown: of the old values.
            case(Under::Finished, true, false, false, false, Some(false)),
            case(Under::Finished, true, true, true, false, None),
            // Its values are its own: it goes on, whatever the setting.
            case(Under::Walk, false, false, false, false, Some(true)),
            case(Under::Walk, false, true, false, false, Some(true)),
            case(Under::Split, false, true, false, false, Some(true)),
        ];
        let mut found = Found { wrong: Vec::new(), cases: cases.len(), mixed: 0, mixed_finished: 0, same_ref: false };
        for c in &cases {
            self.perf.value_refresh = c.on;
            let begun = self.begin_planned_refresh(first, c.under);
            let started = self.perf.pin[0].as_ref().map(|p| p.started_frame);
            // ⛔Not as a slider sets them: the new values are drawn at once, by the reference on hand.
            if c.change {
                self.custom = Some(second.clone());
                self.ref_cache[0].ref_values = second.shader.picture;
                self.drawn[0] =
                    DrawnFormula { formula: c.on.then(|| second.clone()), since: self.perf.frame_idx, ended_unshown: false };
            }
            let (mut stopped, mut finished) = (false, false);
            let (mut mixed, mut later) = (0, 0);
            for _ in 0..AFTER {
                // That refresh, not one that started after it. ⛔One whose sets are all done ends by
                // FINISHING, and is shown: not a stop.
                let its = |app: &Self| {
                    app.perf.pin[0].as_ref().filter(|p| Some(p.started_frame) == started).map(|p| (p.split, p.split_next))
                };
                let before = its(self);
                let f = self.planned_value_frame(true);
                let same = its(self).is_some();
                if let Some((split, next)) = before.filter(|_| !same) {
                    let all_done = split > 1 && next >= split;
                    finished |= all_done;
                    stopped |= !all_done;
                }
                later += usize::from(f.later && same);
                mixed += usize::from(f.later && f.differs);
            }
            found.mixed += mixed;
            found.mixed_finished += usize::from(mixed > 0 && finished);
            let as_wanted = stopped == c.stops && (mixed > 0) == c.mixes && c.goes_on.is_none_or(|g| (later > 0) == g);
            if !begun || !as_wanted {
                found.wrong.push(format!(
                    "{:?}, values {}, {}: begun {begun}; stopped {stopped} (want {}), finished {finished}, \
                     {mixed} mixing passes (want {}), {later} later passes (want {:?})",
                    c.under,
                    if c.change { "changed" } else { "kept" },
                    if c.on { "on" } else { "off" },
                    c.stops,
                    if c.mixes { "some" } else { "none" },
                    c.goes_on,
                ));
            }
        }
        found.same_ref = orbit == (self.ref_cache[0].orbit_id, self.ref_cache[0].orbit_len);
        found
    }

    /// The group's check (see the module).
    #[inline(never)]
    pub(super) fn value_stop_checks(&mut self) -> Vec<SelfCheck> {
        let made = |v: (f64, f64)| CustomFormula::compile(FORMULA, &[v]).map(Arc::new).ok();
        let two = made(FIRST).zip(made(SECOND)).filter(|(a, b)| a.shader.picture != b.shader.picture);
        let found = two.and_then(|(a, b)| self.in_planned_value_view(&a, |app| app.value_stop_cases(&a, &b)));
        let (pass, result) = match &found {
            Some(f) => (
                f.wrong.is_empty() && f.mixed > 0 && f.same_ref,
                format!(
                    "{} of {} cases wrong{}{}; {} mixing passes planned in the controls, and {} refreshes of them \
                     finished, to be shown; the whole reference was the same throughout: {}",
                    f.wrong.len(),
                    f.cases,
                    if f.wrong.is_empty() { "" } else { ": " },
                    f.wrong.join("; "),
                    f.mixed,
                    f.mixed_finished,
                    f.same_ref,
                ),
            ),
            None => (false, "no two formulas of two keys, or no reference in 30 s".into()),
        };
        vec![SelfCheck {
            category: "Live budget",
            name: NAME.into(),
            params: format!(
                "{FORMULA} at 3.9e12x, {}x{}, planned and not drawn; a walk, a split refresh and a finished walk, {AFTER} frames each",
                PANEL[0], PANEL[1]
            ),
            result,
            threshold: "off, a walk and a split refresh go on and mix; on, all three stop and nothing mixes; kept values never stop one; on one whole reference",
            pass,
        }]
    }
}

impl crate::FractadyneApp {
    // ---- a pinned refresh stops before a pass on other values than its own: `value_stop` ----
    pub(super) fn group_value_stop(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.value_stop_checks() {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
