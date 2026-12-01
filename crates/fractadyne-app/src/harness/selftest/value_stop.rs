//! The self-test `value-stop`: with `VALUE_REFRESH` on, a pinned refresh stops before any pass on
//! other values of a custom formula than its own (`render::value_refresh::must_stop`,
//! design/custom-formulas.md 4.10).
//!
//! The frames of a moving deep view are planned (`build_params`) and NOTHING IS DRAWN, so no pass
//! goes to the GPU, whatever they would send. A refresh is under way, and the values change in the
//! middle of it while the reference stays. (In the app today a change also drops the reference,
//! and that ends the refresh by itself, so a slider can not show what the stop is for. A view that
//! keeps drawing one set of values will keep its reference.) With the setting off, the control, the
//! refresh must go on: a later pass, from the old values' state, on the new ones. With it on, it
//! must stop before one. And it must not stop while its values are its own.

use super::SelfCheck;
use crate::custom_formula::CustomFormula;
use crate::harness::corpus_view::{corpus_view, SEAHORSE_4E12};
use crate::render::{value_refresh::seen, WalkSig};
use crate::{ColorMethod, FractalKind};
use std::sync::Arc;

/// As small as the live experiments were, though nothing is drawn.
const PANEL: [u32; 2] = [32, 24];
/// Less than the whole ask (32 x 24 pixels of 60,000 iterations, 4.6e7 steps), so that a refresh
/// takes several passes.
const BUDGET: u64 = 8_000_000;
const FORMULA: &str = "z = z^2 + c + p1";
/// A tenth and a fifth of the view's height.
const FIRST: (f64, f64) = (1e-13, 0.0);
const SECOND: (f64, f64) = (2e-13, 0.0);
/// The frames planned after the values change.
const AFTER: usize = 4;

/// What one frame would do.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Planned {
    /// It would send a pass of a refresh that is not its first: a later window of a walk, which goes on
    /// from its state, or a later set of a split refresh's pixels.
    later: bool,
    /// The frame record says that the refresh is not of the values this frame draws.
    differs: bool,
}

/// How a refresh under way is left before the values change.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Under {
    /// A walk, part-way.
    Walk,
    /// A split refresh, one set of its four done.
    Split,
    /// A walk whose passes are all done, waiting for its reading.
    Finished,
}

impl crate::FractadyneApp {
    /// One frame of the view, moving or still.
    #[inline(never)]
    fn value_stop_frame(&mut self, moving: bool) -> Planned {
        self.perf.fe_budget = [BUDGET; 2];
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
        let p = self.build_params(center_bf, center, span, mag, l2, self.fractal, false, iters, moving, 1, PANEL, 0, None);
        let window = matches!(p.chunk_range, Some([a, b]) if a > 0 && a < b);
        let set = p.split[0] > 1 && p.split[1] > 0;
        Planned { later: p.reproject == 0 && (window || set), differs: self.perf.rec[0].val_bits & seen::REFRESH_DIFFERS != 0 }
    }

    /// A refresh of the first values begun afresh: a still frame is drawn, the view goes an octave
    /// deeper and moves, and a refresh of it starts and plans a later pass. Then it is left as `under`.
    /// Whether all of that happened.
    #[inline(never)]
    fn value_stop_begin(&mut self, formula: &Arc<CustomFormula>, under: Under) -> bool {
        let v = corpus_view(SEAHORSE_4E12);
        self.custom = Some(formula.clone());
        self.perf.pin = [None, None];
        self.perf.chunk_dirty[0] = false;
        self.perf.chunk_sig[0] = WalkSig::NONE;
        self.perf.chunk_cursor[0] = 0;
        self.perf.walk_state_gone[0] = false;
        self.viewport.set_center_log2mag(v.re.clone(), v.im.clone(), v.log2mag - 1.0);
        self.value_stop_frame(false);
        self.viewport.set_center_log2mag(v.re, v.im, v.log2mag);
        let begun = (0..20).any(|_| {
            let f = self.value_stop_frame(true);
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

    /// The group's check (see the module).
    #[inline(never)]
    pub(super) fn value_stop_checks(&mut self) -> Vec<SelfCheck> {
        let made = |v: (f64, f64)| CustomFormula::compile(FORMULA, &[v]).map(Arc::new);
        let (Ok(first), Ok(second)) = (made(FIRST), made(SECOND)) else {
            return vec![SelfCheck {
                category: "Live budget",
                name: NAME.into(),
                params: FORMULA.into(),
                result: "the formula does not build".into(),
                threshold: "it builds",
                pass: false,
            }];
        };
        let saved_view = (self.viewport.clone(), self.fractal, self.julia_mode, self.coloring.color_method, self.custom.clone());
        let saved_cfg = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa, self.allow_tiled_settle);
        let saved_refs = self.ref_cache.clone();
        let saved_budget = (self.perf.fe_budget, self.perf.fe_budget_ok, self.perf.fed_frame, self.perf.actuators);
        let saved_on = self.perf.value_refresh;
        // Planned, never drawn: a card that cannot walk this view plans one here all the same.
        self.perf.actuators = Some(crate::render::Actuators::new(true, true, self.perf.ts_supported, 0));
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
        self.perf.tile_state = [None, None];
        self.perf.tile_pending = [false, false];
        // The whole reference: a partial one grows, and each install can end a refresh by itself.
        let t0 = std::time::Instant::now();
        let ready = |app: &Self| app.ref_cache[0].ref_pt.is_some() && !app.ref_cache[0].partial && app.recompute_rx[0].is_none();
        while !ready(self) && t0.elapsed().as_secs() < 30 {
            self.value_stop_frame(false);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let have_ref = ready(self);
        let orbit = (self.ref_cache[0].orbit_id, self.ref_cache[0].orbit_len);

        // Each case: how the refresh is left, whether the values change, the setting, whether the refresh
        // then stops, and whether later passes are planned of it on other values than its own. `None`:
        // what the case does not depend on.
        struct Case {
            under: Under,
            change: bool,
            on: bool,
            stops: bool,
            mixes: bool,
            goes_on: Option<bool>,
        }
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
        let (first_key, second_key) = (first.shader.picture, second.shader.picture);
        // Passes on other values than their refresh's, and the refreshes of them that then finished.
        let (mut wrong, mut seen_mixing, mut shown_mixed) = (Vec::new(), 0, 0);
        for c in &cases {
            self.perf.value_refresh = c.on;
            let begun = self.value_stop_begin(&first, c.under);
            let started = self.perf.pin[0].as_ref().map(|p| p.started_frame);
            // ⛔Not `show_formula_values`: the reference has to stay.
            if c.change {
                self.custom = Some(second.clone());
            }
            let (mut stopped, mut finished) = (false, false);
            let (mut mixed, mut later) = (0, 0);
            for _ in 0..AFTER {
                // That refresh, not one that started after it. ⛔One whose sets are all done ends by
                // FINISHING, and is shown: not a stop.
                let its = |app: &Self| app.perf.pin[0].as_ref().filter(|p| Some(p.started_frame) == started).map(|p| (p.split, p.split_next));
                let before = its(self);
                let f = self.value_stop_frame(true);
                let same = its(self).is_some();
                if let Some((split, next)) = before.filter(|_| !same) {
                    let all_done = split > 1 && next >= split;
                    finished |= all_done;
                    stopped |= !all_done;
                }
                later += usize::from(f.later && same);
                mixed += usize::from(f.later && f.differs);
            }
            seen_mixing += mixed;
            shown_mixed += usize::from(mixed > 0 && finished);
            let as_wanted = stopped == c.stops && (mixed > 0) == c.mixes && c.goes_on.is_none_or(|g| (later > 0) == g);
            if !begun || !as_wanted {
                wrong.push(format!(
                    "{:?}, values {}, {}: begun {begun}; stopped {stopped} (want {}), finished {finished}, {mixed} mixing passes (want {}), \
                     {later} later passes (want {:?})",
                    c.under,
                    if c.change { "changed" } else { "kept" },
                    if c.on { "on" } else { "off" },
                    c.stops,
                    if c.mixes { "some" } else { "none" },
                    c.goes_on,
                ));
            }
        }
        let same_ref = orbit == (self.ref_cache[0].orbit_id, self.ref_cache[0].orbit_len);

        // Everything above was planned for another view: nothing of it may go on into the next group.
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
        self.perf.value_refresh = saved_on;
        (self.perf.fe_budget, self.perf.fe_budget_ok, self.perf.fed_frame, self.perf.actuators) = saved_budget;
        self.ref_cache = saved_refs;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa, self.allow_tiled_settle) = saved_cfg;
        (self.viewport, self.fractal, self.julia_mode, self.coloring.color_method, self.custom) = saved_view;

        vec![SelfCheck {
            category: "Live budget",
            name: NAME.into(),
            params: format!(
                "{FORMULA} at 3.9e12x, {}x{}, planned and not drawn; a walk, a split refresh and a finished walk, {AFTER} frames each",
                PANEL[0], PANEL[1]
            ),
            result: format!(
                "{} of {} cases wrong{}{}; {seen_mixing} mixing passes planned in the controls, and {shown_mixed} refreshes of them finished, to be shown; two keys: {}; \
                 the whole reference built: {have_ref}, unchanged throughout: {same_ref}",
                wrong.len(),
                cases.len(),
                if wrong.is_empty() { "" } else { ": " },
                wrong.join("; "),
                first_key != second_key,
            ),
            threshold: "off, a walk and a split refresh go on and mix; on, all three stop and nothing mixes; kept values never stop one; on one whole reference",
            pass: wrong.is_empty() && seen_mixing > 0 && first_key != second_key && have_ref && same_ref,
        }]
    }
}

const NAME: &str = "a pinned refresh stops before a pass on other values than its own";
