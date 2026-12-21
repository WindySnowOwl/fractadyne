//! The self-test `value-drawn`: with `VALUE_REFRESH` on, a moving deep view draws one set of a custom
//! formula's values at a time, by that set's own reference (`render::value_refresh`,
//! design/custom-formulas.md 4.10).
//!
//! The frames are planned (`build_params`) and NOTHING IS DRAWN, as in `value_stop`: this is what the
//! app would do, and nothing goes to the GPU. Values are set as a slider sets them. What must hold on
//! every frame: all of it is of one set, and its reference is that set's or there is none. The cases
//! are the ways that could go wrong and still look right: values changed while the view was direct,
//! with the old reference still there; a build for the values SET that arrives for a view drawing
//! others; an export taken in the middle. The control is the same with the setting off.

use super::value_stop::{Under, BUDGET, FORMULA, PANEL};
use super::SelfCheck;
use crate::custom_formula::CustomFormula;
use crate::harness::corpus_view::{corpus_view, SEAHORSE_4E12};
use crate::render::value_refresh::{seen, VALUE_WAIT_FRAMES};
use crate::render::{IterBudget, RecomputeResult};
use std::sync::Arc;
use super::{push_check, Suite};

const NAME: &str = "a moving deep view draws one set of values, by its own reference";
/// How many things each half asks, so that one that is skipped is not a pass.
const ASKED_ON: usize = 59;
const ASKED_OFF: usize = 17;

/// What was asked, and which of it was not so.
#[derive(Default)]
struct Asked {
    wrong: Vec<String>,
    asked: usize,
}

impl Asked {
    fn ask(&mut self, what: &str, ok: bool) {
        self.asked += 1;
        if !ok {
            self.wrong.push(what.into());
        }
    }
}

impl crate::FractadyneApp {
    /// Sets the formula with other values as a slider does (`show_formula_values`).
    pub(super) fn value_drawn_set(&mut self, f: &Arc<CustomFormula>) {
        self.custom = Some(f.clone());
        self.drop_other_values_refs();
    }

    /// View 0's reference is for what it draws, or it has none.
    fn value_drawn_own_ref(&self) -> bool {
        self.ref_cache[0].ref_pt.is_none() || self.ref_cache[0].ref_values == self.view_reference_key(0)
    }

    /// Plans frames until view 0 has the whole reference of what it draws. Few: in a moving view each
    /// counts toward its wait.
    fn value_drawn_reference(&mut self, moving: bool, a: &mut Asked, what: &str) {
        let has = |app: &Self| {
            let c = &app.ref_cache[0];
            c.ref_pt.is_some() && !c.partial && c.ref_values == app.view_reference_key(0) && app.recompute_rx[0].is_none()
        };
        let mut own = true;
        for _ in 0..40 {
            if has(self) {
                break;
            }
            self.planned_value_frame(moving);
            own &= self.value_drawn_own_ref();
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        a.ask(&format!("{what}: its whole reference came"), has(self));
        a.ask(&format!("{what}: never another's on the way"), own);
    }

    /// A build for the values SET, as the live view's worker makes it, and as long as one started
    /// ahead would be. ⛔Not by `fresh_build_for_selftest`, which picks and builds with the
    /// built-in steps: for a custom formula that is another orbit. And not as an export asks for it: shorter than the reference on hand, and never younger, it would be
    /// dropped as stale whatever its values. (Its values must also be near enough to the ones on
    /// hand: here how soon the center escapes, the reference's length, depends on them.)
    fn value_drawn_build(&self) -> Option<RecomputeResult> {
        let budget = IterBudget { max_iter: self.render_cfg.max_iter + 32 * 256, auto_iter: false };
        let inputs = self.export_reference_inputs_for(&self.viewport.clone(), false, budget)?;
        Some(crate::render::recompute_worker(inputs))
    }

    /// With the setting on. `f`: five sets of values of one formula, another formula, and values so
    /// near the second set's and the fourth's that their references differ in nothing else.
    #[inline(never)]
    fn value_drawn_on(&mut self, f: &[Arc<CustomFormula>; 8]) -> Asked {
        let key = |k: usize| f[k].shader.picture;
        let deep = corpus_view(SEAHORSE_4E12);
        let mut a = Asked::default();
        self.perf.value_refresh = true;

        // A still view draws what is set, and its picture is of that.
        self.value_drawn_set(&f[0]);
        let still = self.planned_value_frame(false);
        a.ask("still: draws what is set", still.drawn == key(0));
        self.value_drawn_reference(false, &mut a, "still");
        // ⛔A whole one. The reuse hold keeps no other: over a walk's first pass a refresh starts, ends
        // unshown, and the latest values are taken up at once (`value_false_stop`).
        let whole = self.planned_whole_picture(PANEL, BUDGET);
        a.ask("still: its picture is whole, and of that", whole && self.ref_cache[0].shown_values == Some(key(0)));

        // That picture is up, so new values are taken up at once, and not by the old reference.
        self.value_drawn_set(&f[1]);
        let took = self.planned_value_frame(true);
        a.ask("moving: takes up new values once its picture is up", took.drawn == key(1));
        a.ask("moving: not by the old reference", self.value_drawn_own_ref());
        self.value_drawn_reference(true, &mut a, "moving");

        // Their picture is not up (the reuse hold keeps the old one). Newer values wait, and the
        // reference stays.
        a.ask("moving: the old picture is still up, or the next show nothing", self.ref_cache[0].shown_values == Some(key(0)));
        let orbit = self.ref_cache[0].orbit_id;
        for n in 0..5 {
            self.value_drawn_set(&f[2]);
            let held = self.planned_value_frame(true);
            let kept = self.ref_cache[0].ref_pt.is_some() && self.ref_cache[0].orbit_id == orbit;
            a.ask(&format!("put off {n}: draws the older values"), held.drawn == key(1));
            a.ask(&format!("put off {n}: by their own reference, kept"), kept && self.value_drawn_own_ref());
            a.ask(&format!("put off {n}: the record says so"), held.bits & seen::SET_DIFFERS != 0);
        }
        // Only the frame sees the older ones.
        a.ask("put off: the formula set is still set", self.custom.as_ref().is_some_and(|c| c.shader.picture == key(2)));
        let req = self.current_export_request_for(&self.viewport.clone(), false);
        a.ask("put off: an export is of the values set", req.custom.as_ref().is_some_and(|s| s.picture == key(2)));

        // A build for the values SET, as one started ahead is, is not this view's, though it differs
        // from the one on hand in nothing but its values.
        self.value_drawn_set(&f[6]);
        a.ask("put off: so do values near them", self.planned_value_frame(true).drawn == key(1));
        let built = self.value_drawn_build();
        let len = self.ref_cache[0].orbit_len;
        let alike = built.as_ref().is_some_and(|r| r.custom_key() == key(6) && r.orbit_len == len);
        let lens = (built.as_ref().map(|r| r.orbit_len), len, self.ref_cache[0].partial);
        a.ask(&format!("put off: a build for those is as long as the one on hand, or the next shows nothing {lens:?}"), alike);
        if let Some(res) = built {
            self.install_recompute_for_selftest(0, res);
        }
        let c = &self.ref_cache[0];
        a.ask("put off: that build is not installed", c.ref_values == key(1) && c.orbit_id == orbit);
        self.value_drawn_set(&f[2]);

        // A wait ends by itself, with no refresh running to end it.
        a.ask("waiting: no refresh is running", self.perf.pin[0].is_none());
        self.perf.frame_idx += VALUE_WAIT_FRAMES;
        let waited = self.planned_value_frame(true);
        a.ask("waiting: the latest, after long enough", waited.drawn == key(2) && self.value_drawn_own_ref());
        self.value_drawn_reference(true, &mut a, "waited");

        // It stops: what is set, and not by the reference of the values it drew.
        self.value_drawn_set(&f[3]);
        a.ask("stopping: still the older values while it moves", self.planned_value_frame(true).drawn == key(2));
        let stopped = self.planned_value_frame(false);
        a.ask("stopped: draws what is set", stopped.drawn == key(3) && stopped.bits & seen::SET_DIFFERS == 0);
        a.ask("stopped: not by the old reference", self.value_drawn_own_ref());
        self.value_drawn_reference(false, &mut a, "stopped");

        // ⛔Out to where it draws directly, the values changed there, and back in.
        self.viewport.set_center_log2mag(deep.re.clone(), deep.im.clone(), 1.0);
        let direct = self.planned_value_frame(false);
        a.ask("direct: draws what is set", direct.drawn == key(3) && direct.bits == 0);
        // (No frame after this one draws directly: it would already drop it.)
        self.value_drawn_set(&f[4]);
        let left_over = self.ref_cache[0].ref_pt.is_some() && self.ref_cache[0].ref_values == key(3);
        a.ask("direct: the old values' reference is still there, or the next two show nothing", left_over);
        self.viewport.set_center_log2mag(deep.re.clone(), deep.im.clone(), deep.log2mag);
        let back = self.planned_value_frame(true);
        a.ask("back deep: draws what is set", back.drawn == key(4));
        a.ask("back deep: not by the reference left over", self.value_drawn_own_ref());
        self.value_drawn_reference(true, &mut a, "back deep");

        // ⛔A refresh that ends unshown, where the next of the same values starts IN THE SAME FRAME (the
        // picture up is still the shallow one). That must not keep them: such a view would never
        // take up others. Its age ends it here, and the wait is kept short, so only the rule can
        // let go.
        let begun = (0..20).any(|_| {
            self.planned_value_frame(true);
            self.perf.pin[0].as_ref().is_some_and(|p| p.values == key(4))
        });
        a.ask("unshown: a refresh of these values is running", begun);
        self.value_drawn_set(&f[0]);
        a.ask("unshown: it keeps them", self.planned_value_frame(true).drawn == key(4));
        let first = self.perf.pin[0].as_ref().map(|p| p.started_frame);
        self.perf.frame_idx += crate::tunables::PIN_MAX_FRAMES + 1;
        self.drawn[0].since = self.perf.frame_idx;
        self.planned_value_frame(true);
        let next = self.perf.pin[0].as_ref().map(|p| (p.started_frame, p.values));
        let again = next.is_some_and(|(at, own)| Some(at) != first && own == key(4));
        a.ask("unshown: another of the same started in the frame it ended in, or the next show nothing", first.is_some() && again && self.drawn[0].ended_unshown);
        let on = self.planned_value_frame(true);
        a.ask("unshown: the next does not keep them", on.drawn == key(0));
        a.ask("unshown: it stopped before a pass on the new ones", !on.differs && self.perf.pin[0].as_ref().is_none_or(|p| p.values == key(0)));
        a.ask("unshown: and it says nothing of the new ones", !self.drawn[0].ended_unshown);

        // Another formula is never put off.
        self.value_drawn_set(&f[1]);
        a.ask("another formula: values alone are put off", self.planned_value_frame(true).drawn == key(0));
        self.custom = Some(f[5].clone());
        self.invalidate_refs();
        a.ask("another formula: drawn at once", self.planned_value_frame(true).drawn == key(5));

        // A refresh keeps its values while it runs. One that ends and is not shown does not hold the
        // view: here a frame of the second card's took the screen, and no refresh starts over it.
        self.value_drawn_set(&f[0]);
        self.planned_value_frame(false);
        self.value_drawn_reference(false, &mut a, "before a refresh");
        let begun = self.begin_planned_refresh(&f[0], Under::Walk);
        a.ask("a refresh: one of the values drawn is under way", begun && self.view_reference_key(0) == key(0));
        self.value_drawn_set(&f[1]);
        let on = self.planned_value_frame(true);
        let runs = self.perf.pin[0].as_ref().is_some_and(|p| p.values == key(0));
        a.ask("a refresh: keeps its values while it runs", on.drawn == key(0) && !on.differs && runs);
        let l2 = self.viewport.log2_magnification();
        let c = &mut self.ref_cache[0];
        (c.frozen_by_worker, c.frozen_l2, c.frozen_res) = (true, l2, 1.0);
        (c.frozen_at, c.shown_values) = (Some(std::time::Instant::now()), None);
        let ended = self.planned_value_frame(true);
        let over = self.perf.pin[0].is_none() && self.drawn[0].ended_unshown;
        a.ask("a refresh: ended, its picture not shown", ended.drawn == key(0) && over);
        a.ask("a refresh: an unshown one does not hold the view", self.planned_value_frame(true).drawn == key(1));
        a.ask("a refresh: and it says nothing of the new values", !self.drawn[0].ended_unshown);
        a
    }

    /// The control, with the setting off: what is set is drawn at once, and the reference goes as soon
    /// as the values change, as it always has.
    #[inline(never)]
    fn value_drawn_off(&mut self, f: &[Arc<CustomFormula>; 8]) -> Asked {
        let mut a = Asked::default();
        self.perf.value_refresh = false;
        self.value_drawn_set(&f[0]);
        self.value_drawn_reference(false, &mut a, "off");
        self.planned_value_frame(false);
        for k in [1, 2, 3] {
            let had = self.ref_cache[0].ref_pt.is_some();
            self.value_drawn_set(&f[k]);
            a.ask(&format!("off {k}: the reference goes as the values change"), had && self.ref_cache[0].ref_pt.is_none());
            let frame = self.planned_value_frame(true);
            let at_once = frame.drawn == f[k].shader.picture && frame.bits & seen::SET_DIFFERS == 0;
            a.ask(&format!("off {k}: draws what is set, at once"), at_once);
            self.value_drawn_reference(true, &mut a, &format!("off {k}"));
        }
        a.ask("off: no view draws anything of its own", self.drawn.iter().all(|d| d.formula.is_none()));
        // ⛔A reference for other values is not the one on hand, though it is at the same point and as
        // long. (Not set as a slider sets them: that would drop the one on hand.)
        self.custom = Some(f[7].clone());
        let c = &self.ref_cache[0];
        let (point, len, orbit) = (c.ref_pt.clone(), c.orbit_len, c.orbit_id);
        let built = self.value_drawn_build();
        let as_long = built.as_ref().is_some_and(|r| r.custom_key() == f[7].shader.picture && r.orbit_len == len);
        let lens = (built.as_ref().map(|r| r.orbit_len), len, self.ref_cache[0].partial, self.ref_cache[0].ref_values == f[3].shader.picture);
        a.ask(&format!("off: a build for other values is as long as the one on hand, or the next shows nothing {lens:?}"), as_long);
        if let Some(res) = built {
            self.install_recompute_for_selftest(0, res);
        }
        let c = &self.ref_cache[0];
        let taken = c.ref_values == f[7].shader.picture && c.orbit_id != orbit;
        a.ask("off: and it is installed, at the same point", taken && point.is_some() && c.ref_pt == point);
        a
    }

    /// The group's checks (see the module).
    #[inline(never)]
    pub(super) fn value_drawn_checks(&mut self) -> Vec<SelfCheck> {
        let made = |text: &str, p1: f64| CustomFormula::compile(text, &[(p1, 0.0)]).map(Arc::new).ok();
        // Five sets a tenth of the view's height apart, another formula, and two sets a trillionth of
        // it from the second and the fourth.
        let sets = (1..=5).map(|k| f64::from(k) * 1e-13);
        let near = [2e-13 + 1e-25, 4e-13 + 1e-25];
        let all: Vec<_> = sets
            .filter_map(|p1| made(FORMULA, p1))
            .chain(made("z = z^3 + c + p1", 1e-13))
            .chain(near.into_iter().filter_map(|p1| made(FORMULA, p1)))
            .collect();
        let keys: std::collections::HashSet<u64> = all.iter().map(|f| f.shader.picture).collect();
        let eight: Option<[Arc<CustomFormula>; 8]> = all.try_into().ok().filter(|_| keys.len() == 8);
        let (on, off) = match &eight {
            Some(f) => (
                self.in_planned_value_view(&f[0], |app| app.value_drawn_on(f)),
                self.in_planned_value_view(&f[0], |app| app.value_drawn_off(f)),
            ),
            None => (None, None),
        };
        let check = |name: String, out: Option<Asked>, want: usize| {
            let (pass, result) = match &out {
                Some(a) => (
                    a.wrong.is_empty() && a.asked == want,
                    format!(
                        "{} wrong of {} asked (of {want}){}{}",
                        a.wrong.len(),
                        a.asked,
                        if a.wrong.is_empty() { "" } else { ": " },
                        a.wrong.join("; ")
                    ),
                ),
                None => (false, "no eight formulas of eight keys, or no reference in 30 s".into()),
            };
            SelfCheck {
                category: "Live budget",
                name,
                params: format!("{FORMULA} at 3.9e12x, {}x{}, planned and not drawn", PANEL[0], PANEL[1]),
                result,
                threshold: "none wrong, and all of them asked",
                pass,
            }
        };
        vec![check(NAME.into(), on, ASKED_ON), check(format!("{NAME}: the setting off, as today"), off, ASKED_OFF)]
    }
}

impl crate::FractadyneApp {
    // ---- a moving deep view draws one set of values, by its own reference: `value_drawn` ----
    pub(super) fn group_value_drawn(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.value_drawn_checks() {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
