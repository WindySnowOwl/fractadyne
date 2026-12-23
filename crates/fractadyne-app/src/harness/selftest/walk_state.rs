//! The self-test `walk-state` (2026-11-29: at 1e30x, Distance, then Orbit trap, then Smooth left the
//! picture black). A walk resumes from per-pixel state that only its own passes keep: the GPU frees
//! it as it runs anything else. The app took the walk it had finished as still on screen when its
//! signature came back, and sent its empty tail, which the GPU ran on a blank state.
//!
//! Checked on one deep view by planning its frames (`build_params`; nothing is drawn) and reading the
//! range each would send. A walk starts again, at 0, once another calculation has gone out: an orbit
//! trap, a whole frame under a grown budget (no setting touched), a Life frame. It does so whether
//! it had finished or was part-way, and keeps its bands' measured costs. Nothing replaced it: it goes
//! on. And a still view comes to rest whatever its budget does: swinging between one dispatch and a
//! walk, it calculates again once, then keeps to its walk. What the GPU itself does with a walk's
//! state is the UI walk's `walk-back` steps' to check.
//!
//! And a pass that was planned and not sent does not count (2026-12-23: `⚠WALK STATE GONE` in every
//! small window). A frame that holds the last picture sends nothing; its walk had been moved on before
//! the hold was decided, so a walk held long enough "finished" with no pass run, and the first frame
//! after the hold sent its empty tail. Held for a reference too shallow for the view until a fitting one
//! lands, and by the caller (a tour's render) with half the walk run: both must start again at 0.

use super::SelfCheck;
use crate::render::WalkSig;
use crate::{ColorMethod, FractalKind};
use super::{push_check, Suite};

/// The frames' panel and iterations: more than `SMALL` allows one dispatch and less than `BIG` does.
const PANEL: [u32; 2] = [320, 200];
const ITER: u32 = 25_000;
const SMALL: u64 = 400_000_000;
const BIG: u64 = 60_000_000_000;
/// The deep recolor steps' view (`mandelbrot-corpus07-1e30`): floatexp, every pixel escapes.
const CX: &str = crate::harness::corpus_view::CORPUS_07_RE;
const CY: &str = crate::harness::corpus_view::CORPUS_07_IM;
const LOG2MAG: f64 = 99.657_842_846_620_87;
/// How many times the budget swings up past the frame's cost and back down.
const SWINGS: u32 = 10;
/// Held frames: far more than the walk has passes.
const HELD: u32 = 40;
/// How far past its reference the held view is zoomed, octaves: past `DEEP_LAG_HOLD`, still inside the
/// reference's precision.
const PAST: f64 = 2.5;
/// The last band, far past the walks' own passes, and the license it is given: what a kept ledger
/// still holds.
const BAND: usize = crate::tunables::CHUNK_BANDS - 1;
const LICENSE: u32 = 12_345;

/// What a frame would send, as far as a walk is concerned.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sent {
    /// A walk's first pass, which makes its own state.
    Start,
    /// A walk's later pass, which needs the state the one before it left.
    Resume,
    /// A finished walk's empty tail, which needs it too.
    Tail,
    /// Another calculation, which frees it.
    Other,
    /// A held frame: nothing is calculated.
    Held,
}

impl crate::FractadyneApp {
    /// One settled frame of the view under `method` and a converged `budget`; `hold`: as while the
    /// view is dragged, the last picture moved instead of a calculation.
    #[inline(never)]
    fn walk_state_frame(&mut self, method: ColorMethod, budget: u64, hold: bool) -> Sent {
        self.coloring.color_method = method;
        self.perf.fe_budget = [budget; 2];
        self.perf.fe_budget_ok = [true; 2];
        self.perf.frame_idx += 1;
        self.perf.fed_frame = [self.perf.frame_idx; 2];
        let center_bf = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let (center, span) = (self.viewport.center_f64(), self.viewport.complex_span_fe());
        let (mag, l2) = (self.viewport.magnification(), self.viewport.log2_magnification());
        let p = self.build_params(
            center_bf, center, span, mag, l2, self.fractal, false, ITER, false, 1, PANEL, 0,
            hold.then_some([0.1, 0.0]),
        );
        match p.chunk_range {
            _ if p.reproject != 0 => Sent::Held,
            None => Sent::Other,
            Some([0, _]) => Sent::Start,
            Some([a, b]) if a >= b => Sent::Tail,
            Some(_) => Sent::Resume,
        }
    }

    /// Smooth's walk of the view begun afresh by a frame, then left as its passes would leave it:
    /// finished, or (`!done`) half-way. Whether that frame was a walk's first pass.
    #[inline(never)]
    fn walk_state_begin(&mut self, done: bool) -> bool {
        self.perf.chunk_sig[0] = WalkSig::NONE;
        self.perf.walk_state_gone[0] = false;
        // The cases share one view: what an earlier one made it keep to must not decide this one.
        self.perf.walk_again[0] = None;
        let first = self.walk_state_frame(ColorMethod::Smooth, SMALL, false);
        let end = self.perf.chunk_walk_end[0];
        self.perf.chunk_inflight[0] = None;
        self.perf.chunk_running[0] = None;
        self.perf.chunk_cursor[0] = if done { end } else { (end / 2).max(1) };
        self.perf.chunk_bands[0][BAND] = LICENSE;
        first == Sent::Start && end > 1
    }

    /// `n` frames that must hold the last picture, each pass they plan counted as run (its price taken
    /// in, as the event loop does by the wall). How many held.
    #[inline(never)]
    fn walk_state_held(&mut self, n: u32, by_caller: bool) -> u32 {
        let mut held = 0;
        for _ in 0..n {
            held += u32::from(self.walk_state_frame(ColorMethod::Smooth, SMALL, by_caller) == Sent::Held);
            self.perf.chunk_inflight[0] = None;
            self.perf.chunk_running[0] = None;
        }
        held
    }

    /// The walk of a view held by the caller, half of it run; then of a view held because its reference
    /// is too shallow for it, until one that fits lands. The last case: it moves the view.
    #[inline(never)]
    fn walk_state_unsent(&mut self) -> SelfCheck {
        let begun = self.walk_state_begin(false);
        let by_caller = self.walk_state_held(HELD, true);
        let asks = self.perf.chunk_pending[0];
        let after_caller = self.walk_state_frame(ColorMethod::Smooth, SMALL, false);

        // Zoomed in past the reference. A build that never lands keeps another from starting.
        let (never, rx) = std::sync::mpsc::channel();
        self.recompute_rx[0] = Some(rx);
        let at = |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the view's own coordinates parse");
        self.viewport.set_center_log2mag(at(CX), at(CY), LOG2MAG + PAST);
        let shallow = self.walk_state_held(HELD, false);
        drop(never);
        self.recompute_rx[0] = None;
        // The next frames start one that fits, and hold until it is in.
        let orbit = self.ref_cache[0].orbit_id;
        let t0 = std::time::Instant::now();
        let mut after_shallow = Sent::Held;
        while after_shallow == Sent::Held && t0.elapsed().as_secs() < 30 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            after_shallow = self.walk_state_frame(ColorMethod::Smooth, SMALL, false);
            if after_shallow == Sent::Held {
                self.perf.chunk_inflight[0] = None;
                self.perf.chunk_running[0] = None;
            }
        }
        let landed = self.ref_cache[0].orbit_id != orbit;
        SelfCheck {
            category: "Live budget",
            name: "a walk's pass that was planned and not sent does not count".into(),
            params: format!(
                "{}x{}, {ITER} iterations @1e30x (floatexp), planned and not drawn; {HELD} frames held by the caller \
                 with half the walk run, then {HELD} at {PAST} octaves past the reference",
                PANEL[0], PANEL[1]
            ),
            result: format!(
                "by the caller: begun {begun}, {by_caller} held, asking for more frames {asks}, then {after_caller:?}; \
                 past the reference: {shallow} held, another landed {landed}, then {after_shallow:?}"
            ),
            threshold: "all held, no frames asked for under the caller's hold, then a walk's first pass each time",
            pass: begun
                && by_caller == HELD
                && !asks
                && after_caller == Sent::Start
                && shallow == HELD
                && landed
                && after_shallow == Sent::Start,
        }
    }

    /// The group's checks (see the module).
    #[inline(never)]
    pub(super) fn walk_state_checks(&mut self) -> Vec<SelfCheck> {
        let saved_view = (self.viewport.clone(), self.fractal, self.julia_mode, self.coloring.color_method);
        let saved_cfg = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa, self.allow_tiled_settle);
        let saved_refs = self.ref_cache.clone();
        let saved_budget = (self.perf.fe_budget, self.perf.fe_budget_ok, self.perf.fed_frame, self.perf.actuators);
        // Planned, never drawn: a card that cannot walk a floatexp view plans one here all the same.
        self.perf.actuators = Some(crate::render::Actuators::new(true, true, self.perf.ts_supported, 0));
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.render_cfg.max_iter = ITER;
        self.render_cfg.auto_iter = false;
        self.render_cfg.aa = 1;
        self.allow_tiled_settle = true;
        self.viewport.set_size(f64::from(PANEL[0]), f64::from(PANEL[1]));
        let at = |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the view's own coordinates parse");
        self.viewport.set_center_log2mag(at(CX), at(CY), LOG2MAG);
        self.invalidate_refs();
        self.perf.tile_state = [None, None];
        self.perf.tile_pending = [false, false];
        // The whole reference: a partial one grows, and each install starts the walk again by itself.
        let t0 = std::time::Instant::now();
        let ready = |app: &Self| app.ref_cache[0].ref_pt.is_some() && !app.ref_cache[0].partial && app.recompute_rx[0].is_none();
        while !ready(self) && t0.elapsed().as_secs() < 30 {
            self.walk_state_frame(ColorMethod::Smooth, SMALL, false);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let have_ref = ready(self);
        let orbit = (self.ref_cache[0].orbit_id, self.ref_cache[0].orbit_len);

        // Each case: how far the walk had got, the frames between, what they must send, what the
        // walk's next frame must.
        type Between = fn(&mut crate::FractadyneApp) -> Sent;
        let trap: Between = |a| a.walk_state_frame(ColorMethod::OrbitTrap, SMALL, false);
        let trap_held: Between = |a| a.walk_state_frame(ColorMethod::OrbitTrap, SMALL, true);
        let bigger: Between = |a| a.walk_state_frame(ColorMethod::Smooth, BIG, false);
        let life: Between = |a| {
            let _ = a.build_life_params(0.0, PANEL, 1);
            Sent::Other
        };
        let cases: [(&str, bool, Option<(Between, Sent)>, Sent); 8] = [
            ("finished, then a trap", true, Some((trap, Sent::Other)), Sent::Start),
            ("part-way, then a trap", false, Some((trap, Sent::Other)), Sent::Start),
            ("finished, then a whole frame under a bigger budget", true, Some((bigger, Sent::Other)), Sent::Start),
            ("part-way, then a whole frame under a bigger budget", false, Some((bigger, Sent::Other)), Sent::Start),
            ("finished, then a Life frame", true, Some((life, Sent::Other)), Sent::Start),
            ("finished, nothing between", true, None, Sent::Tail),
            ("part-way, nothing between", false, None, Sent::Resume),
            ("finished, then a held trap frame, which calculates nothing", true, Some((trap_held, Sent::Held)), Sent::Tail),
        ];
        let (mut wrong, mut costs_lost) = (Vec::new(), Vec::new());
        for (name, done, between, want) in cases {
            let begun = self.walk_state_begin(done);
            let sent = between.map(|(f, want)| (f(self), want));
            let met = begun && sent.is_none_or(|(got, want)| got == want);
            let got = self.walk_state_frame(ColorMethod::Smooth, SMALL, false);
            if !met || got != want {
                wrong.push(format!(
                    "{name}: a first pass {begun}, between {:?} (want {:?}), then {got:?} (want {want:?})",
                    sent.map(|s| s.0),
                    sent.map(|s| s.1)
                ));
            }
            if self.perf.chunk_bands[0][BAND] != LICENSE {
                costs_lost.push(name);
            }
        }
        // A finished walk, then the budget up and down again `SWINGS` times with nothing else touched.
        let swings_begun = self.walk_state_begin(true);
        let epoch = self.perf.chunk_walk_epoch[0];
        let mut whole = 0u32;
        for _ in 0..SWINGS {
            whole += u32::from(self.walk_state_frame(ColorMethod::Smooth, BIG, false) == Sent::Other);
            self.walk_state_frame(ColorMethod::Smooth, SMALL, false);
            // Its passes run and it finishes, as it would while the budget moves.
            self.perf.chunk_inflight[0] = None;
            self.perf.chunk_running[0] = None;
            self.perf.chunk_cursor[0] = self.perf.chunk_walk_end[0];
        }
        let again = self.perf.chunk_walk_epoch[0].wrapping_sub(epoch);
        let same_ref = orbit == (self.ref_cache[0].orbit_id, self.ref_cache[0].orbit_len);
        let unsent = self.walk_state_unsent();

        // Everything above was planned for another view: nothing of it may go on into the next group.
        self.perf.chunk_sig[0] = WalkSig::NONE;
        self.perf.chunk_cursor[0] = 0;
        self.perf.chunk_inflight[0] = None;
        self.perf.chunk_bands[0] = [0; crate::tunables::CHUNK_BANDS];
        self.perf.chunk_pending[0] = false;
        self.perf.walk_state_gone[0] = false;
        self.perf.walk_again[0] = None;
        self.perf.tile_state = [None, None];
        self.perf.tile_pending = [false, false];
        (self.perf.fe_budget, self.perf.fe_budget_ok, self.perf.fed_frame, self.perf.actuators) = saved_budget;
        self.ref_cache = saved_refs;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa, self.allow_tiled_settle) = saved_cfg;
        (self.viewport, self.fractal, self.julia_mode, self.coloring.color_method) = saved_view;

        let params = format!(
            "{}x{}, {ITER} iterations @1e30x (floatexp), planned and not drawn; budgets {:.1e} and {:.1e} steps",
            PANEL[0], PANEL[1], SMALL as f64, BIG as f64
        );
        let usable = have_ref && same_ref;
        vec![
            SelfCheck {
                category: "Live budget",
                name: "a walk another calculation replaced starts again; one nothing did goes on".into(),
                params: params.clone(),
                result: format!(
                    "{} of {} cases wrong{}{}; the whole reference built: {have_ref}, unchanged throughout: {same_ref}",
                    wrong.len(),
                    cases.len(),
                    if wrong.is_empty() { "" } else { ": " },
                    wrong.join("; ")
                ),
                threshold: "each case's frames as wanted, on one whole reference",
                pass: usable && wrong.is_empty(),
            },
            SelfCheck {
                category: "Live budget",
                name: "a budget that swings cannot keep a still view calculating".into(),
                params: format!("{params}; {SWINGS} swings"),
                result: format!("a finished walk to begin with: {swings_begun}; {whole} whole frames, {again} walks started again"),
                // The first swing up must take the whole frame, or nothing was swung.
                threshold: "1 whole frame and 1 walk started again",
                pass: usable && swings_begun && whole == 1 && again == 1,
            },
            SelfCheck {
                category: "Live budget",
                name: "a walk that starts again keeps its bands' measured costs".into(),
                params,
                result: format!("a band's license of {LICENSE} was lost in {} of {} cases {costs_lost:?}", costs_lost.len(), cases.len()),
                threshold: "lost in none",
                pass: usable && costs_lost.is_empty(),
            },
            unsent,
        ]
    }
}

impl crate::FractadyneApp {
    // ---- a walk whose state another calculation freed starts again: `walk_state` ----
    pub(super) fn group_walk_state(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.walk_state_checks() {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
