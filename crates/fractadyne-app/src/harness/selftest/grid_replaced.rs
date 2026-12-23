//! The self-test `grid-replaced` (PLUTO's RTX 3070, 2026-12-19: Turn off extras, then Turn extras back on,
//! left the picture gray but for one tile in a corner). A settled view too dear for one pass is drawn in a
//! grid of tiles, remembered by the picture it is of; a finished grid only repeats its last tile, which the
//! GPU skips. A picture drawn whole in between replaced the grid's pixels and left the grid: when the first
//! picture was asked for again, the grid counted as finished, and only its last tile was drawn.
//!
//! Checked by planning one view's frames (`build_params`; nothing is drawn) under a budget that is still
//! climbing: with a band texture the view needs a grid, without one it is drawn whole. Every pixel each
//! frame would draw is marked; after each switch the whole picture must have been drawn again, whether the
//! grid had finished or was part-way.

use super::SelfCheck;
use super::{push_check, Suite};
use crate::{ColorMethod, FractalKind};
use fractadyne_core::coloring::BandTexture;

const PANEL: [u32; 2] = [320, 200];
const ITER: u32 = 2_000;
/// Supersampling: the view costs 1.28e8 steps at one sample a pixel and 5.12e8 at four.
const AA: u32 = 2;
/// Between the two: a whole frame at one sample a pixel, a grid at four.
const BUDGET: u64 = 200_000_000;
/// More frames than the grid has tiles, with its wait for a budget it trusts.
const FRAMES: u32 = 120;

/// What the frames since a switch have drawn.
#[derive(Default)]
struct Drawn {
    /// One flag for each panel pixel.
    px: Vec<bool>,
    whole: u32,
    /// Tiles, a finished grid's repeats of its last one left out.
    tiles: u32,
    last: Option<[u32; 4]>,
}

impl Drawn {
    fn new() -> Self {
        Self { px: vec![false; (PANEL[0] * PANEL[1]) as usize], ..Default::default() }
    }
    fn share(&self) -> f64 {
        self.px.iter().filter(|&&p| p).count() as f64 / self.px.len() as f64
    }
}

impl crate::FractadyneApp {
    /// One settled frame of the view, its bands textured or not; what it draws goes into `drawn`.
    #[inline(never)]
    fn grid_replaced_frame(&mut self, textured: bool, drawn: &mut Drawn) {
        self.coloring.band_texture = if textured { BandTexture::Stripe } else { BandTexture::None };
        self.perf.fe_budget = [BUDGET; 2];
        self.perf.fe_budget_ok = [false; 2];
        self.perf.frame_idx += 1;
        self.perf.fed_frame = [self.perf.frame_idx; 2];
        let center_bf = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let (center, span) = (self.viewport.center_f64(), self.viewport.complex_span_fe());
        let (mag, l2) = (self.viewport.magnification(), self.viewport.log2_magnification());
        let p = self.build_params(center_bf, center, span, mag, l2, self.fractal, false, ITER, false, AA, PANEL, 0, None);
        if p.reproject != 0 {
            return;
        }
        match p.tile {
            None => {
                drawn.whole += 1;
                drawn.px.fill(true);
            }
            Some([_, _, 0, _] | [_, _, _, 0]) => {}
            Some([x, y, w, h]) => {
                drawn.tiles += u32::from(drawn.last != p.tile);
                drawn.last = p.tile;
                // The grid is at the panel's own size here (`checks`): a tile's pixels are the panel's.
                for row in y..(y + h).min(PANEL[1]) {
                    let at = |x: u32| (row * PANEL[0] + x.min(PANEL[0])) as usize;
                    drawn.px[at(x)..at(x + w)].fill(true);
                }
            }
        }
    }

    /// `n` frames of the view after a switch, and what they draw.
    #[inline(never)]
    fn grid_replaced_frames(&mut self, textured: bool, n: u32) -> Drawn {
        let mut drawn = Drawn::new();
        for _ in 0..n {
            self.grid_replaced_frame(textured, &mut drawn);
        }
        drawn
    }

    /// The group's checks (see the module).
    #[inline(never)]
    pub(super) fn grid_replaced_checks(&mut self) -> Vec<SelfCheck> {
        let saved_view = (self.viewport.clone(), self.fractal, self.julia_mode);
        let saved_coloring = (self.coloring.color_method, self.coloring.band_texture);
        let saved_cfg = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa, self.allow_tiled_settle);
        let saved_refs = self.ref_cache.clone();
        let saved_budget = (self.perf.fe_budget, self.perf.fe_budget_ok, self.perf.fed_frame, self.perf.actuators);
        // Planned, never drawn: a card without the walk's targets plans as one that has them.
        self.perf.actuators = Some(crate::render::Actuators::new(true, true, self.perf.ts_supported, 0));
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.color_method = ColorMethod::Smooth;
        self.render_cfg.max_iter = ITER;
        // The iterations by themselves: with a count typed in, every still view gets a grid.
        self.render_cfg.auto_iter = true;
        self.render_cfg.aa = AA;
        self.allow_tiled_settle = true;
        self.viewport.set_size(f64::from(PANEL[0]), f64::from(PANEL[1]));
        self.viewport.reset_to(-0.5, 0.0);
        self.invalidate_refs();
        let clean = |app: &mut Self| {
            app.perf.tile_state = [None, None];
            app.perf.tile_pending = [false, false];
        };

        let mut checks = Vec::new();
        for (name, before) in [("finished", FRAMES), ("part-way", 0)] {
            clean(self);
            // The grid, all of it or until it has drawn two of its tiles.
            let first = if before > 0 {
                self.grid_replaced_frames(true, before)
            } else {
                let mut d = Drawn::new();
                while d.tiles < 2 && d.whole < FRAMES {
                    self.grid_replaced_frame(true, &mut d);
                }
                d
            };
            let at_panel = self.perf.tile_state[0].as_ref().and_then(|g| g.geo).is_some_and(|(res, ..)| res.get() == PANEL);
            let pending = self.perf.tile_pending[0];
            // The picture without the texture, drawn whole over it; then with it again.
            let plain = self.grid_replaced_frames(false, 2);
            let again = self.grid_replaced_frames(true, FRAMES);
            let set_up = at_panel && first.tiles >= 2 && pending == (before == 0) && plain.whole > 0 && plain.tiles == 0;
            checks.push(SelfCheck {
                category: "Live budget",
                name: format!("a picture drawn whole over a {name} grid of tiles ends the grid"),
                params: format!(
                    "{}x{} at {AA}x{AA} samples, {ITER} iterations, a budget of {:.1e} steps still climbing; planned and not drawn",
                    PANEL[0], PANEL[1], BUDGET as f64
                ),
                result: format!(
                    "textured: {} tiles, pending {pending}, at the panel's size {at_panel}; without: {} whole frames and {} tiles; \
                     textured again: {} whole frames and {} tiles over {:.1}% of the picture",
                    first.tiles,
                    plain.whole,
                    plain.tiles,
                    again.whole,
                    again.tiles,
                    again.share() * 100.0
                ),
                threshold: "a grid, then whole frames, then all of the picture again",
                pass: set_up && again.px.iter().all(|&p| p),
            });
        }

        // Everything above was planned for another view: nothing of it may go on into the next group.
        clean(self);
        self.invalidate_refs();
        (self.perf.fe_budget, self.perf.fe_budget_ok, self.perf.fed_frame, self.perf.actuators) = saved_budget;
        self.ref_cache = saved_refs;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.render_cfg.aa, self.allow_tiled_settle) = saved_cfg;
        (self.coloring.color_method, self.coloring.band_texture) = saved_coloring;
        (self.viewport, self.fractal, self.julia_mode) = saved_view;
        checks
    }

    // ---- a picture drawn whole over a grid of tiles ends the grid: `grid_replaced` ----
    pub(super) fn group_grid_replaced(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.grid_replaced_checks() {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
