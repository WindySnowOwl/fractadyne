//! The self-test `value-false-stop`: what a moving deep view sends when its frames are so slow that
//! the app takes it as stopped in the middle of a drag, with `VALUE_REFRESH` off and on
//! (design/custom-formulas.md 4.10).
//!
//! A drag has stopped when no value has changed for `SETTLE_DELAY` (180 ms). At 47 ms a frame, as on
//! the RX 6800 XT, some values are kept for longer. In a drag of 64 values (2026-12-01, the setting
//! off) that happened 8 times: the stopped view began a full-size walk, and the next value ended it.
//! The reuse hold keeps only a whole picture, so it refused that one, and each time a pinned refresh
//! started while the view moved. Each sent one pass: on the next frame the reuse hold has its way
//! again, and the refresh is dropped. Where frames are fast, nothing is sent while it moves.
//!
//! The frames are planned (`build_params`) and NOTHING IS DRAWN, as in `value_stop`. They are that
//! drag's own: which moved, which were taken as stopped, and which had new values. Each is as long as
//! there, so that the references come about as late. Its stops were of one frame. With the setting
//! on, a stop takes up the latest values, whose reference is not there yet, so those send nothing.
//! ⛔Where it IS there depends on how fast the machine builds it (a third frame in a release build,
//! later in a debug one). So in the second case a stop lasts until the view has begun its picture,
//! and the check fails if no refresh starts after one: it once passed with none started, and
//! missed a planted fault in what a refresh does next.
//!
//! What must hold: with the setting off, the drag does what the card's did, or the rest shows
//! nothing. And whatever the setting, nothing is sent before the first stop, each stop starts one
//! refresh at most, NO REFRESH SENDS A SECOND PASS, and none is of other values than those drawn.

use super::value_stop::{BUDGET, FORMULA, PANEL};
use super::SelfCheck;
use crate::custom_formula::CustomFormula;
use crate::render::frame_plan::FrameKind;
use crate::render::value_refresh::seen;
use std::sync::Arc;
use super::{push_check, Suite};

const NAME: &str = "a drag taken as stopped again and again: no refresh sends a second pass while it moves";
/// The RX 6800 XT's drag, a letter a frame: `m` moving, `s` taken as stopped, a capital for new
/// values. ⛔To its last moving frame, past its last new value, where it starts its eighth refresh.
/// Cut at that value, the setting seemed to start one more in a release build (8 against 7).
const DRAG: &str = "MMMmmmsMMMmmmmMMmMmmmMmMMmmmMmMMmmmsMMMmmmsMMMmMmmmMMmMmmmMMmMmmmMmMMmmmsMMMmmmsMMmMmmmMMmMmmmMMmMmmmMmMMmmmsMMMmmmsMMmMmmmMMmMmmmMmMMmmmMmMMmmmsMMMmmm";
/// How many times it was taken as stopped.
const STOPS: usize = 8;
/// How long each of its frames took.
const FRAME_MS: u64 = 47;
/// The most frames a stop waits for the view to begin its picture.
const STOP_MOST: usize = 60;

/// What a drag would send.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sent {
    /// Stops at which the view began a picture, and the frames that all the stops took.
    begun: usize,
    still: usize,
    /// Passes while it moves: before the first stop; then the first of a refresh; a later one; another.
    before: usize,
    first: usize,
    later: usize,
    other: usize,
    /// The most steps one of those has.
    steps: u64,
    /// Moving frames on which the old picture was refused.
    refused: usize,
    /// Frames on which a refresh is of other values than those drawn.
    mixed: usize,
    /// How many sets of values it drew.
    drawn: usize,
}

impl crate::FractadyneApp {
    /// The drag, from a whole picture of `f[0]`. Its stops are of one frame, or, `until_begun`, last
    /// until the view has begun its picture. `None`: that first picture never came.
    #[inline(never)]
    fn value_false_stop_drag(&mut self, f: &[Arc<CustomFormula>], on: bool, until_begun: bool) -> Option<Sent> {
        self.perf.value_refresh = on;
        if !self.planned_whole_picture(PANEL, BUDGET) {
            return None;
        }
        let (mut s, mut next, mut stops) = (Sent::default(), 1, 0);
        let mut seq = self.perf.rec[0].val_seq;
        for c in DRAG.chars() {
            if c.is_ascii_uppercase() {
                self.value_drawn_set(&f[next]);
                next += 1;
            }
            let moving = c.eq_ignore_ascii_case(&'m');
            stops += usize::from(!moving);
            let frames = if until_begun && !moving { STOP_MOST } else { 1 };
            for _ in 0..frames {
                let frame = self.planned_value_frame(moving);
                let r = &self.perf.rec[0];
                s.drawn += usize::from(r.val_seq != seq);
                seq = r.val_seq;
                s.mixed += usize::from(frame.bits & seen::REFRESH_DIFFERS != 0);
                s.refused += usize::from(moving && r.reuse_refused);
                s.still += usize::from(!moving);
                let sent = r.dispatched;
                if sent && moving {
                    let window = u64::from(r.chunk_hi.saturating_sub(r.chunk_lo));
                    s.steps = s.steps.max(u64::from(r.res_w) * u64::from(r.res_h) * window);
                    match (stops, r.frame_kind == FrameKind::PinWalk.code(), frame.later) {
                        (0, ..) => s.before += 1,
                        (_, true, false) => s.first += 1,
                        (_, true, true) => s.later += 1,
                        _ => s.other += 1,
                    }
                }
                s.begun += usize::from(sent && !moving);
                std::thread::sleep(std::time::Duration::from_millis(FRAME_MS));
                if sent {
                    break;
                }
            }
        }
        Some(s)
    }

    /// The group's checks (see the module).
    #[inline(never)]
    pub(super) fn value_false_stop_checks(&mut self) -> Vec<SelfCheck> {
        let wants = 1 + DRAG.chars().filter(char::is_ascii_uppercase).count();
        // From a tenth of the view's height, and none of them twice: a drag that came back to the
        // values on screen would find their picture already shown.
        let all: Vec<_> = (0..wants)
            .filter_map(|k| CustomFormula::compile(FORMULA, &[(1e-13 + 2e-15 * k as f64, 0.0)]).map(Arc::new).ok())
            .collect();
        let keys: std::collections::HashSet<u64> = all.iter().map(|f| f.shader.picture).collect();
        [false, true]
            .into_iter()
            .map(|until_begun| {
                let mut drag = |on: bool| {
                    let able = keys.len() == wants;
                    able.then(|| self.in_planned_value_view(&all[0], |app| app.value_false_stop_drag(&all, on, until_begun)))
                        .flatten()
                        .flatten()
                };
                let (off, on) = (drag(false), drag(true));
                let safe = |s: &Sent| {
                    s.begun <= STOPS && s.before == 0 && s.first <= STOPS && s.later == 0 && s.other == 0 && s.mixed == 0
                };
                let started = |s: &Sent| s.begun > 0 && s.refused > 0 && s.first > 0;
                let pass = off.zip(on).is_some_and(|(off, on)| {
                    // ⛔Off must do what the card did, and after the longer stops on must start a
                    // refresh too, or there is none whose second pass could be missed.
                    let asked = started(&off) && off.drawn == wants - 1 && (!until_begun || (started(&on) && on.begun == STOPS));
                    asked && safe(&off) && safe(&on) && on.steps <= off.steps && on.drawn < off.drawn
                });
                let stops = if until_begun { "each stop until a picture is begun" } else { "stops of 1 frame, as there" };
                SelfCheck {
                    category: "Live budget",
                    name: format!("{NAME} ({stops})"),
                    params: format!(
                        "{FORMULA} at 3.9e12x, {}x{}, planned and not drawn; the RX 6800 XT's drag, {FRAME_MS} ms a frame",
                        PANEL[0], PANEL[1]
                    ),
                    result: format!("off {off:?}; on {on:?}"),
                    threshold: "off, the old picture is refused and refreshes start while it moves, as there (and on, after the longer stops). Both: nothing before the first stop, one refresh a stop at most, no second pass, no mixing. On: no pass of more steps than off, and fewer sets drawn",
                    pass,
                }
            })
            .collect()
    }
}

impl crate::FractadyneApp {
    // ---- a drag whose frames are slow, so that it is taken as stopped: `value_false_stop` ----
    pub(super) fn group_value_false_stop(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.value_false_stop_checks() {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
