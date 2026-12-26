//! The self-test `grid-colors` (the maintainer's session, 2026-12-25: one view with a mirror, its colors
//! different at every opening). A view too dear for one pass is drawn in tiles over a rough picture as
//! large as the budget affords at that moment, and its palette was fitted to that rough picture's values
//! and held: another budget, other colors.
//!
//! Checked by opening one view three times through the live renderer: in one pass, and in tiles under two
//! budgets, whose rough pictures differ in size. The tiles count into one reading of the finished picture
//! (`fractadyne_gpu::GridTally`), so every opening must end on the windows the single pass ends on: the
//! orbit shape's, the inside's, the escape range, the layer's fit and the step between pixels. While that
//! reading is on its way the view says so (its supersampling waits on it), and afterwards it is quiet.
//!
//! And while the tiles of a deep view land, the rough picture stands on screen in colors of its own: held
//! before its reading was in, it kept the map of a view never read, one flat dark color, until the last tile.

use super::SelfCheck;
use super::{push_check, Suite};
use crate::{ColorMethod, FractalKind};
use fractadyne_core::coloring::{BandTexture, ShapeKind};
use fractadyne_gpu::LiveTwin;

const PANEL: [u32; 2] = [320, 200];
const ITER: u32 = 2_000;
/// The seahorse valley, 60 times enlarged: escapes from tens of iterations to the last, and an inside.
const VIEW: (f64, f64, f64) = (-0.7453, 0.1127, 60.0);
/// The maintainer's view, drawn from a reference: only there is a picture held on screen for tiles.
const DEEP: (f64, f64, f64) = (-0.041618917092703996, 0.985467378182628, 3.0e7);
/// Steps a pass may carry. The view costs 1.28e8: whole at the first, in tiles at the others, over a rough
/// picture of about 190 and about 57 pixels across: the first is held on screen until the last tile, over the
/// second the tiles show as they land (`render::decide::tiles_show_live`).
const WHOLE: u64 = 1 << 42;
const BUDGETS: [u64; 2] = [45_000_000, 4_000_000];
/// More frames than the smaller budget's grid has tiles, with its reading's way back.
const FRAMES: u32 = 160;

type Window = Option<(f32, f32)>;

/// What an opening of the view ended on.
#[derive(Debug, Default)]
struct Opening {
    /// The rough picture's width, and the tiles drawn over it (0: one pass).
    rough: u32,
    tiles: u32,
    /// The windows on the frame the last tile went out, taken from the rough picture.
    before: Window,
    shape: Window,
    inside: Window,
    escape: Window,
    palette: Window,
    layer: Window,
    step: Option<f32>,
    /// The frames that waited for the finished picture's reading, and whether one still would.
    waited: u32,
    waiting: bool,
    /// The frames that showed a held picture under the shape's coloring, its window read, and those of
    /// them that drew it under no window.
    held: u32,
    unmapped: u32,
}

impl crate::FractadyneApp {
    /// The next frame of the view at rest, under `budget` steps a pass.
    fn grid_colors_frame(&mut self, budget: u64) -> fractadyne_gpu::MandelbrotParams {
        self.perf.fe_budget = [budget; 2];
        self.perf.fe_budget_ok = [true; 2];
        self.perf.frame_idx += 1;
        self.perf.fed_frame = [self.perf.frame_idx; 2];
        let center_bf = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let (center, span) = (self.viewport.center_f64(), self.viewport.complex_span_fe());
        let (mag, l2) = (self.viewport.magnification(), self.viewport.log2_magnification());
        self.build_params(center_bf, center, span, mag, l2, self.fractal, false, ITER, false, 1, PANEL, 0, None)
    }

    /// One opening of the view, at rest from its first frame, under `budget` steps a pass; `deep`: once its
    /// reference is in.
    #[inline(never)]
    fn grid_colors_opening(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, budget: u64, deep: bool) -> Result<Opening, String> {
        self.invalidate_refs();
        let t0 = std::time::Instant::now();
        while deep && (self.ref_cache[0].ref_pt.is_none() || self.recompute_rx[0].is_some()) {
            if t0.elapsed().as_secs() > 30 {
                return Err("no reference in 30 s".into());
            }
            self.grid_colors_frame(budget);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        self.perf = crate::Perf { ts_supported: self.perf.ts_supported, wall_fallback: self.perf.wall_fallback, actuators: self.perf.actuators, ..Default::default() };
        // A view's first frame drops what was learned in another precision, and is sized by the opening
        // guess: here the view has learned its budget already.
        self.perf.budget_mode = [self.live_render_mode(self.fractal, false, self.viewport.magnification()).to_u32(); 2];
        let mut t = LiveTwin::new(device, queue);
        let mut o = Opening::default();
        let mut last = None;
        for _ in 0..FRAMES {
            let p = self.grid_colors_frame(budget);
            match p.tile {
                None if o.rough == 0 => o.rough = p.resolution[0],
                Some([_, _, w, h]) if w > 0 && h > 0 && last != p.tile => {
                    o.tiles += 1;
                    last = p.tile;
                    o.before = self.perf.trap_pal[0].or(self.perf.norm_pal[0]);
                }
                _ => {}
            }
            o.waited += u32::from(self.grid_reading_due(0));
            if p.display_hold && self.perf.trap_pal[0].is_some() {
                o.held += 1;
                o.unmapped += u32::from(self.perf.norm_drawn[0].is_none());
            }
            t.frame(device, queue, &p).map_err(|e| e.to_string())?;
        }
        (o.shape, o.inside) = (self.perf.trap_pal[0], self.perf.inside_pal[0]);
        (o.escape, o.palette) = (self.perf.norm_range[0], self.perf.norm_pal[0]);
        o.layer = self.perf.stat_fed[0].into_iter().flatten().next();
        o.step = self.perf.norm_grad[0];
        o.waiting = self.grid_reading_due(0);
        Ok(o)
    }

    /// The group's checks (see the module).
    #[inline(never)]
    pub(super) fn grid_colors_checks(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        let saved_view = (self.viewport.clone(), self.fractal, self.julia_mode);
        let saved_cfg = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa, self.render_cfg.prefer_detail, self.allow_tiled_settle);
        let saved_coloring = (self.coloring.color_method, self.coloring.orbit_shape, self.coloring.stat_layer);
        let saved_refs = self.ref_cache.clone();
        let saved_rx = std::mem::take(&mut self.recompute_rx);
        let fresh = crate::Perf { ts_supported: self.perf.ts_supported, wall_fallback: self.perf.wall_fallback, actuators: self.perf.actuators, ..Default::default() };
        let saved_perf = std::mem::replace(&mut self.perf, fresh);
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.render_cfg.max_iter = ITER;
        self.render_cfg.auto_iter = false;
        self.render_cfg.aa = 1;
        self.render_cfg.prefer_detail = true;
        self.allow_tiled_settle = true;
        self.viewport.set_size(f64::from(PANEL[0]), f64::from(PANEL[1]));

        let mut checks = Vec::new();
        for (what, view, method, layer) in [
            ("the orbit's shape", VIEW, ColorMethod::OrbitShape, BandTexture::None),
            ("a layer over the escape count", VIEW, ColorMethod::Smooth, BandTexture::Triangle),
            ("the orbit's shape, deep", DEEP, ColorMethod::OrbitShape, BandTexture::None),
        ] {
            let deep = view == DEEP;
            self.viewport.reset_to(view.0, view.1);
            self.zoom_center(1.0 / view.2);
            self.coloring.color_method = method;
            self.coloring.orbit_shape = ShapeKind::Swirl;
            self.coloring.stat_layer = layer;
            let runs = [WHOLE, BUDGETS[0], BUDGETS[1]].map(|b| self.grid_colors_opening(device, queue, b, deep));
            let (pass, result) = match &runs {
                [Ok(one), Ok(a), Ok(b)] => {
                    // One histogram, its buckets measured from another floor where the range's top is a
                    // quantile of them, or binned over another range: the layer's and the palette's top.
                    let near = |x: Window, y: Window, tol: f32| match (x, y) {
                        (Some(x), Some(y)) => (x.0 - y.0).abs().max((x.1 - y.1).abs()) <= tol * (y.1 - y.0),
                        (x, y) => x.is_none() && y.is_none(),
                    };
                    let as_one = |t: &Opening| {
                        t.shape == one.shape
                            && t.inside == one.inside
                            && t.escape == one.escape
                            && near(t.palette, one.palette, 0.01)
                            && near(t.layer, one.layer, 0.02)
                            && t.step == one.step
                    };
                    let tiled = |t: &Opening| t.tiles > 2 && t.waited > 0 && !t.waiting && t.unmapped == 0;
                    let held = !deep || a.held > 0;
                    let differed = held && a.rough != b.rough && a.before != b.before;
                    let fitted = if method == ColorMethod::OrbitShape { one.shape.is_some() } else { one.escape.is_some() && one.layer.is_some() };
                    (
                        one.tiles == 0 && fitted && differed && [a, b].iter().all(|&t| tiled(t) && as_one(t)),
                        format!("one pass: {one:.4?}; in tiles: {a:.4?}; {b:.4?}"),
                    )
                }
                r => (false, format!("not drawn: {:?}", r.iter().filter_map(|r| r.as_ref().err()).collect::<Vec<_>>())),
            };
            checks.push(SelfCheck {
                category: "Coloring",
                name: format!("a view drawn in tiles settles in its finished picture's colors: {what}"),
                params: format!(
                    "{} + {}i at {}x, {}x{}, {ITER} iterations; in one pass, and in tiles of at most {:.0e} and {:.0e} steps",
                    view.0, view.1, view.2, PANEL[0], PANEL[1], BUDGETS[0] as f64, BUDGETS[1] as f64
                ),
                result,
                threshold: "rough pictures that read differently, held in colors of their own, and every window the single pass's in the end",
                pass,
            });
        }

        self.invalidate_refs();
        self.perf = saved_perf;
        self.recompute_rx = saved_rx;
        self.ref_cache = saved_refs;
        (self.coloring.color_method, self.coloring.orbit_shape, self.coloring.stat_layer) = saved_coloring;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa, self.render_cfg.prefer_detail, self.allow_tiled_settle) = saved_cfg;
        (self.viewport, self.fractal, self.julia_mode) = saved_view;
        checks
    }

    // ---- a view drawn in tiles is colored by its finished picture: `grid_colors` ----
    pub(super) fn group_grid_colors(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.grid_colors_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
