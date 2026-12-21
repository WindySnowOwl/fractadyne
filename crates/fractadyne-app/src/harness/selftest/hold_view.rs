//! The self-test `hold-view` (2026-11-29: Home was drawn 8 times too large). While a view is
//! calculated in passes the screen keeps its last picture, placed by where that picture was drawn.
//! Only the perturbation frames kept that record: a direct view's hold was placed by the last deep
//! one's, and a deep view that followed a direct one placed the direct view's picture by the deep
//! view before it.
//!
//! Checked by planning frames (`build_params`; nothing is drawn): each jump's held picture must be
//! sampled where its OWN view drew the points now on screen, as the two viewports' mappings say
//! (`Viewport::pixel_to_complex`, `complex_to_pixel`; none of the app's transform code). Where a
//! bound applies, its scale is the bound's and the screen's center still samples its own point.
//! Every case first has to reach the frame it is about (a fresh snapshot, a freeze, a pin); deep
//! views that follow deep views are the control.

use super::SelfCheck;
use crate::render::WalkSig;
use crate::{ColorMethod, FractalKind};
use fractadyne_core::Viewport;
use super::{push_check, Suite};

const PANEL: [u32; 2] = [320, 200];
/// Iterations and budgets: a whole frame in one dispatch, and one that has to walk. A direct view
/// takes `HUGE` of them: entered from a deep one it opens with its own arithmetic's budget, up to
/// the most any dispatch may take (3e11 steps), not the one a case gives it.
const FEW: u32 = 2_000;
const MANY: u32 = 25_000;
const HUGE: u32 = 5_000_000;
const BIG: u64 = 60_000_000_000;
const SMALL: u64 = 400_000_000;
/// How far a sampled point may lie from where the picture has it, in the panel's pixels.
const OFF_PX: f64 = 0.01;

/// A view: its center, its magnification (log2) and its angle.
#[derive(Clone, Copy, Debug, PartialEq)]
struct At(&'static str, &'static str, f64, f64);

const HOME: At = At("-0.5", "0", 0.0, 0.0);
/// Direct views: within the jump bound of Home, turned, and past the bound.
const NEAR: At = At("-0.9", "0.2", 2.0, 0.0);
const TURNED: At = At("-0.7", "-0.1", 1.0, 30.0);
const FAR: At = At("-0.743", "0.131", 9.0, 0.0);
/// Deep views at one place (`mandelbrot-corpus07-1e30`'s), and one elsewhere.
const CX: &str = crate::harness::corpus_view::CORPUS_07_RE;
const CY: &str = crate::harness::corpus_view::CORPUS_07_IM;
const DEEP_A: At = At(CX, CY, 80.0, 0.0);
const DEEP_B: At = At(CX, CY, 99.657_842_846_620_87, 0.0);
/// 60 octaves out from it, their place off this one's center by a sixth of its width and a tenth of its height.
const AROUND: At =
    At("-1.178853950373678747911373866849720956148855", "0.1853420232412490265512092752061929308714979", 39.5, 0.0);
/// Far past f64's range: the offset from Home, in spans of this view, is no f64.
const DEEPEST: At = At(CX, CY, 4_000.0, 0.0);
const ELSEWHERE: At = At("-0.74364388703715870475219150611477", "0.13182590420531197049213170130", 80.0, 0.0);

/// What a frame shows, and how.
#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    /// The frame's own texture.
    Live,
    /// A snapshot taken this frame, or one taken before.
    Fresh,
    Kept,
    /// The texture as it is, moved (a freeze, or a moving frame that reuses it).
    Moved,
}

/// One planned frame: what it shows, where it samples it, and whether its arithmetic is direct.
#[derive(Clone, Copy, Debug)]
struct Frame {
    how: How,
    uv: [f32; 3],
    turn: [f32; 2],
    direct: bool,
    whole: bool,
}

/// Where a held picture must be.
#[derive(Clone, Copy, Debug)]
enum Place {
    /// At full size, unmoved and unturned.
    Full,
    /// Every point where that view drew it.
    Drawn(At),
    /// Magnified by the jump bound, about the point that becomes the center.
    Bound(At),
}

impl At {
    fn viewport(self) -> Viewport {
        let mut vp = Viewport::new(f64::from(PANEL[0]), f64::from(PANEL[1]));
        let bf = |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the views' coordinates parse");
        vp.set_center_log2mag(bf(self.0), bf(self.1), self.2);
        vp.rotation = self.3;
        vp
    }

    /// The iterations it is walked at.
    fn iterations(self) -> u32 {
        if self.2 < 13.0 { HUGE } else { MANY }
    }
}

impl Frame {
    /// The pixel of the held picture that `fs_color` samples for the panel's pixel `(px, py)` (its
    /// own formula, as in `hold_turn_tests`; the picture is the panel's size).
    fn samples(&self, px: f64, py: f64) -> (f64, f64) {
        let (w, h) = (f64::from(PANEL[0]), f64::from(PANEL[1]));
        let (mut dx, mut dy) = (px - w * 0.5, py - h * 0.5);
        if self.turn != [0.0, 0.0] {
            let (c, s) = (f64::from(self.turn[0]), f64::from(self.turn[1]));
            (dx, dy) = (c * dx + s * dy, c * dy - s * dx);
        }
        let k = f64::from(self.uv[2]);
        (dx * k + (0.5 - f64::from(self.uv[0])) * w, dy * k + (0.5 - f64::from(self.uv[1])) * h)
    }

    /// Why this frame's held picture is not at `place` for a view at `now`; `None` when it is.
    fn misplaced(&self, now: At, place: Place) -> Option<String> {
        let (w, h) = (f64::from(PANEL[0]), f64::from(PANEL[1]));
        let points: &[(f64, f64)] = match place {
            Place::Full => {
                return (self.uv != [0.0, 0.0, 1.0] || self.turn != [0.0, 0.0])
                    .then(|| format!("{:?} turn {:?}, wanted full size and unmoved", self.uv, self.turn));
            }
            Place::Bound(_) if self.uv[2] != 0.125 => return Some(format!("scale {}, wanted 1/8", self.uv[2])),
            Place::Bound(_) => &[(0.5, 0.5)],
            Place::Drawn(_) => &[(0.5, 0.5), (0.1, 0.2), (0.9, 0.3), (0.25, 0.85), (0.7, 0.6)],
        };
        let (Place::Drawn(was) | Place::Bound(was)) = place else { return None };
        let (was_vp, now_vp) = (was.viewport(), now.viewport());
        points.iter().find_map(|&(u, v)| {
            let (px, py) = (u * w, v * h);
            let c = now_vp.pixel_to_complex(px, py);
            let (wx, wy) = was_vp.complex_to_pixel(&c.0, &c.1);
            let (gx, gy) = self.samples(px, py);
            ((gx - wx).abs() > OFF_PX || (gy - wy).abs() > OFF_PX).then(|| {
                format!("({px:.0}, {py:.0}) samples ({gx:.3}, {gy:.3}), drawn at ({wx:.3}, {wy:.3}); transform {:?}", self.uv)
            })
        })
    }
}

impl crate::FractadyneApp {
    /// One frame of the view `at`, as the GPU would have reported all the frames before it.
    #[inline(never)]
    fn hold_view_frame(&mut self, at: At, iter: u32, budget: u64, moving: bool) -> Frame {
        self.viewport = at.viewport();
        self.perf.fe_budget = [budget; 2];
        self.perf.fe_budget_ok = [true; 2];
        self.perf.frame_idx += 1;
        self.perf.fed_frame = [self.perf.frame_idx; 2];
        self.perf.full_inflight = [0; 2];
        self.perf.chunk_inflight[0] = None;
        self.perf.chunk_running[0] = None;
        // The texture is wholly the view its last frame named (the GPU's account of it).
        let stamp = self.perf.content[0].live_stamp;
        self.perf.pixels_stamp[0].store(stamp, std::sync::atomic::Ordering::SeqCst);
        let center_bf = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let (center, span) = (self.viewport.center_f64(), self.viewport.complex_span_fe());
        let (mag, l2) = (self.viewport.magnification(), self.viewport.log2_magnification());
        let p = self.build_params(
            center_bf, center, span, mag, l2, self.fractal, false, iter, moving, 1, PANEL, 0, None,
        );
        Frame {
            how: match (p.hold_copy, p.display_hold, p.reproject != 0) {
                (true, _, _) => How::Fresh,
                (_, true, _) => How::Kept,
                (_, _, true) => How::Moved,
                _ => How::Live,
            },
            uv: [p.uv_offset[0], p.uv_offset[1], p.uv_scale],
            turn: p.uv_turn,
            direct: p.mode == 1,
            whole: p.reproject == 0 && p.chunk_range.is_none() && p.tile.is_none() && p.resolution == PANEL,
        }
    }

    /// The view `at` drawn whole, in one dispatch and shown live, its reference (if it needs one)
    /// built in full, and at rest: twice over, since a step as large as the one before it is no
    /// jump (`frame_plan::is_jump_in`). Whether it was, within 30 s.
    #[inline(never)]
    fn hold_view_whole(&mut self, at: At) -> bool {
        let t0 = std::time::Instant::now();
        let mut drawn = 0;
        while drawn < 2 && t0.elapsed().as_secs() < 30 {
            let f = self.hold_view_frame(at, FEW, BIG, false);
            let rc = &self.ref_cache[0];
            let built = f.direct || (rc.ref_pt.is_some() && !rc.partial && self.recompute_rx[0].is_none());
            if f.whole && f.how == How::Live && built {
                drawn += 1;
            } else {
                drawn = 0;
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        drawn == 2
    }

    /// The view `at` taken up as a walk until a frame takes a fresh snapshot: that frame. `None` if
    /// none did within 30 s, or the view was drawn live first (the snapshot would be of itself).
    #[inline(never)]
    fn hold_view_walk(&mut self, at: At) -> Option<Frame> {
        let t0 = std::time::Instant::now();
        while t0.elapsed().as_secs() < 30 {
            let f = self.hold_view_frame(at, at.iterations(), SMALL, false);
            match f.how {
                How::Fresh => return Some(f),
                How::Live => return None,
                How::Kept | How::Moved => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
        }
        None
    }

    /// Nothing held, pinned or part-way, and no jump behind it: what each case starts from.
    #[inline(never)]
    fn hold_view_reset(&mut self) {
        self.perf.pin[0] = None;
        self.perf.pin_inflight[0] = 0;
        self.perf.pin_reg_pending[0] = 0;
        self.perf.chunk_dirty[0] = false;
        self.perf.chunk_sig[0] = WalkSig::NONE;
        self.perf.chunk_cursor[0] = 0;
        self.perf.chunk_inflight[0] = None;
        self.perf.chunk_running[0] = None;
        self.perf.chunk_bands[0] = [0; crate::tunables::CHUNK_BANDS];
        self.perf.chunk_pending[0] = false;
        self.perf.walk_state_gone[0] = false;
        self.perf.walk_again[0] = None;
        self.perf.tile_state = [None, None];
        self.perf.tile_pending = [false, false];
        self.perf.hold_active[0] = false;
        self.perf.hold_jump[0] = false;
        self.perf.hold_uv[0] = [0.0, 0.0, 1.0];
        self.perf.hold_turn[0] = [0.0, 0.0];
        self.perf.jump_win[0] = None;
        self.perf.jump_map_until[0] = None;
        self.perf.shown_held[0] = false;
    }

    /// The direct views' holds: what each frame must show, and where (`Err`: never reached).
    #[inline(never)]
    fn hold_view_direct_cases(&mut self) -> Vec<(&'static str, Option<String>)> {
        let mut out = Vec::new();
        let judge = |f: Option<Frame>, direct: bool, now: At, place: Place| match f {
            None => Some("no snapshot before it was drawn".to_string()),
            Some(f) if f.direct != direct => Some(format!("not the arithmetic wanted: {f:?}")),
            Some(f) => f.misplaced(now, place),
        };
        let reached = |ok: bool, r: Option<String>| if ok { r } else { Some("its views were never drawn".into()) };

        // The report's own order: a jump between two deep views (its hold at the bound), then Home,
        // then Home at more iterations.
        self.hold_view_reset();
        let a = self.hold_view_whole(DEEP_A);
        self.invalidate_refs();
        let deep = self.hold_view_walk(DEEP_B);
        out.push(("control: a deep jump's hold, at the bound", reached(a, judge(deep, false, DEEP_B, Place::Bound(DEEP_A)))));
        let drawn = self.hold_view_whole(DEEP_B) && self.hold_view_whole(HOME);
        let f = self.hold_view_walk(HOME);
        out.push(("Home again at more iterations, after it", reached(drawn && deep.is_some(), judge(f, true, HOME, Place::Full))));

        // From one direct view to the next, each walked at once.
        for (name, from, to, place) in [
            ("a direct view, from Home", HOME, NEAR, Place::Drawn(HOME)),
            ("Home, from a direct view", NEAR, HOME, Place::Drawn(NEAR)),
            ("a turned direct view, from Home", HOME, TURNED, Place::Drawn(HOME)),
            ("Home, from a turned direct view", TURNED, HOME, Place::Drawn(TURNED)),
            ("a direct jump in past the bound", HOME, FAR, Place::Bound(HOME)),
            ("a direct jump out past the bound, not shrunk away", FAR, HOME, Place::Full),
            ("Home, from a deep view, not shrunk away", DEEP_B, HOME, Place::Full),
        ] {
            self.hold_view_reset();
            let drawn = self.hold_view_whole(from);
            // A stale transform of some deep hold, which must not show.
            self.perf.hold_uv[0] = [0.25, -0.25, 0.125];
            self.perf.hold_turn[0] = [0.0, 1.0];
            let f = self.hold_view_walk(to);
            out.push((name, reached(drawn, judge(f, true, to, place))));
            // The frame drew its first pass: whatever it shows next stands across no jump.
            if self.perf.hold_jump[0] {
                out.push((name, Some("a frame was drawn, and a jump still stands".into())));
            }
        }

        // On to a third view (Undo, a bookmark) while the second is still being calculated: the
        // snapshot stays, and it is the first view's picture still.
        for (name, from, through, to, place) in [
            ("back Home from a direct view part-way", HOME, FAR, HOME, Place::Full),
            ("back Home from a deep view part-way", HOME, DEEP_B, HOME, Place::Full),
            ("on from a direct view part-way, nearby", HOME, FAR, NEAR, Place::Drawn(HOME)),
            ("on from a direct view part-way, past the bound", HOME, NEAR, FAR, Place::Bound(HOME)),
            ("out from a deep view part-way to a direct one, from a deep one", DEEP_A, DEEP_B, HOME, Place::Full),
        ] {
            self.hold_view_reset();
            let drawn = self.hold_view_whole(from);
            self.invalidate_refs();
            let held = self.hold_view_walk(through).is_some();
            let mut judged = None;
            for _ in 0..3 {
                let f = self.hold_view_frame(to, to.iterations(), SMALL, false);
                judged = judged.or(if f.how == How::Kept {
                    judge(Some(f), true, to, place)
                } else {
                    Some(format!("not the snapshot it had: {f:?}"))
                });
            }
            out.push((name, reached(drawn && held, judged)));
            if self.perf.hold_jump[0] {
                out.push((name, Some("a frame was drawn, and a jump still stands".into())));
            }
        }
        out
    }

    /// A deep view that follows a direct one: a freeze while its reference builds, its first
    /// walk's snapshot, a moving frame, and a pinned refresh.
    #[inline(never)]
    fn hold_view_deep_cases(&mut self) -> Vec<(&'static str, Option<String>)> {
        let mut out = Vec::new();
        let judge = |f: Frame, how: How, now: At, place: Place| {
            if f.how != how || f.direct {
                return Some(format!("not the frame wanted ({how:?}, deep): {f:?}"));
            }
            f.misplaced(now, place)
        };
        let reached = |ok: bool, r: Option<String>| if ok { r } else { Some("its views were never drawn".into()) };

        for (names, first) in [
            (["a freeze after Home, a deep view before it", "…and its walk's snapshot"], Some(ELSEWHERE)),
            (["a freeze after Home, the first deep view", "…and its walk's snapshot"], None),
        ] {
            self.hold_view_reset();
            self.ref_cache[0] = crate::RefCache::default();
            let drawn = first.is_none_or(|v| self.hold_view_whole(v)) && self.hold_view_whole(HOME);
            self.invalidate_refs();
            let f = self.hold_view_frame(DEEP_A, MANY, SMALL, false);
            out.push((names[0], reached(drawn, judge(f, How::Moved, DEEP_A, Place::Bound(HOME)))));
            let f = self.hold_view_walk(DEEP_A);
            out.push((names[1], reached(drawn, f.map_or(Some("no snapshot before it was drawn".into()), |f| judge(f, How::Fresh, DEEP_A, Place::Bound(HOME))))));
        }
        // A jump far in from a deep view, and from Home to past f64's range: the offset is at the
        // true scale however far the jump.
        for (name, from, to) in [
            ("a freeze 60 octaves in, off the old center", AROUND, DEEP_B),
            ("a freeze 4,000 octaves in, from Home", HOME, DEEPEST),
        ] {
            self.hold_view_reset();
            self.invalidate_refs();
            let drawn = self.hold_view_whole(from);
            self.invalidate_refs();
            let f = self.hold_view_frame(to, MANY, SMALL, false);
            out.push((name, reached(drawn, judge(f, How::Moved, to, Place::Bound(from)))));
        }
        // The same view climbing, and a deep view after a deep one: as before.
        self.hold_view_reset();
        self.invalidate_refs();
        let drawn = self.hold_view_whole(DEEP_A);
        let f = self.hold_view_walk(DEEP_A);
        out.push(("control: a deep view at more iterations", reached(drawn, f.map_or(Some("no snapshot before it was drawn".into()), |f| judge(f, How::Fresh, DEEP_A, Place::Full)))));

        // A moving deep view reuses its own last frame, and never a direct view's.
        self.hold_view_reset();
        let drawn = self.hold_view_whole(DEEP_A);
        let f = self.hold_view_frame(DEEP_A, MANY, SMALL, true);
        out.push(("control: a moving deep view reuses its own frame", reached(drawn, judge(f, How::Moved, DEEP_A, Place::Full))));
        self.hold_view_reset();
        let drawn = self.hold_view_whole(DEEP_A) && self.hold_view_whole(HOME);
        let f = self.hold_view_frame(DEEP_A, MANY, SMALL, true);
        out.push((
            "a moving deep view after Home begins its own frame, Home's picture over it",
            reached(drawn, judge(f, How::Fresh, DEEP_A, Place::Bound(HOME))),
        ));
        let pinned = self.perf.pin[0].is_some();
        let f = self.hold_view_frame(DEEP_A, MANY, SMALL, true);
        out.push((
            "…and the next frame of its pinned refresh",
            reached(drawn && pinned, judge(f, How::Kept, DEEP_A, Place::Bound(HOME))),
        ));
        out
    }

    /// The group's checks (see the module).
    #[inline(never)]
    pub(super) fn hold_view_checks(&mut self) -> Vec<SelfCheck> {
        let saved_view = (self.viewport.clone(), self.fractal, self.julia_mode, self.coloring.color_method);
        let saved_cfg = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa, self.allow_tiled_settle);
        let saved_refs = self.ref_cache.clone();
        let saved_budget = (self.perf.fe_budget, self.perf.fe_budget_ok, self.perf.fed_frame, self.perf.actuators);
        // Planned, never drawn: a card that cannot walk a floatexp view plans one here all the same.
        self.perf.actuators = Some(crate::render::Actuators::new(true, true, self.perf.ts_supported, 0));
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.color_method = ColorMethod::Smooth;
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = MANY;
        self.render_cfg.aa = 1;
        self.allow_tiled_settle = true;
        self.invalidate_refs();

        let direct = self.hold_view_direct_cases();
        let deep = self.hold_view_deep_cases();

        // Everything above was planned for other views: nothing of it may go on into the next group.
        self.hold_view_reset();
        self.recompute_rx = [None, None];
        (self.perf.fe_budget, self.perf.fe_budget_ok, self.perf.fed_frame, self.perf.actuators) = saved_budget;
        self.ref_cache = saved_refs;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa, self.allow_tiled_settle) = saved_cfg;
        (self.viewport, self.fractal, self.julia_mode, self.coloring.color_method) = saved_view;

        let params = format!("{}x{}, planned and not drawn; {FEW} iterations whole, {MANY} walked ({HUGE} direct)", PANEL[0], PANEL[1]);
        let check = |name: &str, cases: Vec<(&'static str, Option<String>)>| {
            let wrong: Vec<String> = cases.iter().filter_map(|(n, r)| r.as_ref().map(|r| format!("{n}: {r}"))).collect();
            SelfCheck {
                category: "Live view",
                name: name.into(),
                params: params.clone(),
                result: format!("{} of {} cases wrong{}{}", wrong.len(), cases.len(), if wrong.is_empty() { "" } else { ": " }, wrong.join("; ")),
                threshold: "each held picture where its own view drew it (within 0.01 px), or at its bound",
                pass: !cases.is_empty() && wrong.is_empty(),
            }
        };
        vec![
            check("a direct view's held picture is placed by the view that drew it", direct),
            check("a deep view after a direct one places the direct view's picture", deep),
        ]
    }
}

impl crate::FractadyneApp {
    // ---- a held picture is placed by the view that drew it, direct or deep: `hold_view` ----
    pub(super) fn group_hold_view(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.hold_view_checks() {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
