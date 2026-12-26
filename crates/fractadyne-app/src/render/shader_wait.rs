//! A live frame whose shaders are still being built: the view keeps its last picture up, placed for
//! where it is now, while workers build them (`fractadyne_gpu::build_frame_shaders`).
//!
//! The pipelines above the base are built the first time a coloring, a mass, a mirror or a depth needs
//! them, and after an update of the driver or of Fractadyne the largest take a minute. They were built
//! on the UI thread: a view with one mirror, zoomed past ~15,000x, froze the window for 56 s (the
//! maintainer's session, 2026-12-25).
//!
//! What a frame needs is asked BEFORE it is planned ([`FractadyneApp::frame_shaders`]), since planning
//! moves the grids, walks and budgets on. ⛔So the answer must hold every pipeline the plan can come to:
//! `build_params` builds what was missed on the UI thread, as before, and the log says so
//! (`Perf::shaders_missed`; the UI walk fails a step that counts one).

use super::*;
use fractadyne_gpu::{FrameShaders, WalkPasses};

/// How long a frame waits for its shaders before the view holds its picture. What the driver's cache
/// holds is back well within it, and the change then shows at once.
const WAIT_FIRST: Duration = Duration::from_millis(150);

/// One view's wait for its shaders ([`FractadyneApp::live_params`]).
#[derive(Default)]
pub(crate) struct ShaderWait {
    /// The last frame built for the view: what a waiting one shows again. ⛔Whole, its reference's
    /// buffers too: the GPU's copy of them is keyed on what these params say it holds.
    shown: Option<Box<MandelbrotParams>>,
    waiting: Option<Waiting>,
}

struct Waiting {
    shaders: FrameShaders,
    since: Instant,
    /// The last frame that waited: a view no longer drawn (a closed pane) waits for nothing.
    frame: u64,
}

impl Waiting {
    /// Whether it still goes on in frame `now`: it did in that one, or in the one before it (a reader
    /// may run before this frame's panes are drawn).
    fn on(&self, now: u64) -> bool {
        now.saturating_sub(self.frame) <= 1
    }
}

impl ShaderWait {
    /// The view's texture is about to hold another kind of picture (a Life universe, an L-system):
    /// there is nothing to hold.
    pub(crate) fn forget(&mut self) {
        *self = ShaderWait::default();
    }
}

impl FractadyneApp {
    /// Whether view `v` holds its last picture until its shaders are built.
    pub(crate) fn waiting_for_shaders(&self, v: usize) -> bool {
        self.perf.shader_wait[v.min(1)].waiting.as_ref().is_some_and(|w| w.on(self.perf.frame_idx))
    }

    /// How many whole seconds view `v` has waited for its shaders, while it does.
    pub(crate) fn shader_wait_seconds(&self, v: usize) -> Option<u64> {
        let w = self.perf.shader_wait[v.min(1)].waiting.as_ref()?;
        w.on(self.perf.frame_idx).then(|| w.since.elapsed().as_secs())
    }

    /// Whether something view `v` needs before it can draw is being built: its reference or its shaders.
    pub(crate) fn view_building(&self, v: usize) -> bool {
        self.recompute_rx[v.min(1)].is_some() || self.waiting_for_shaders(v)
    }

    /// Whether a live walk can serve `fractal`'s frames in `band`: the device's state targets, the
    /// family's passes, and the statistics the coloring accumulates.
    pub(crate) fn walk_possible(&self, fractal: FractalKind, julia: bool, band: RenderMode) -> bool {
        actuators::can_chunk(self.perf.actuators.as_ref(), band)
            && self.resumable(fractal)
            && self.walk_carries_stats(fractal, julia, band)
            && !self.coloring.period_iterates_whole(band)
    }

    /// The shaders a frame of view `v` in `mode` compiles beyond the base, from the settings: what
    /// `FrameShaders::of` reads off the params they come to, with the passes of a walk the frame may
    /// not need.
    pub(crate) fn frame_shaders(&self, fractal: FractalKind, julia: bool, v: usize, mode: RenderMode) -> FrameShaders {
        if fractal == FractalKind::Custom {
            return FrameShaders::BASE; // its own module's, built with it
        }
        let c = &self.coloring;
        let trap = c.trap();
        let stats = fractadyne_gpu::iter_stats(c.orbit_stats(mode), self.shown_method().gpu_id());
        let masses = fractadyne_gpu::MassTerm::of(self.masses_now().as_ref(), false, mode.to_u32());
        let fe = mode == RenderMode::Floatexp;
        FrameShaders {
            tier: fractadyne_gpu::trap_tier(stats, c.trap_type.gpu_id(), trap.place, trap.inside),
            walk: self.view_interior_shade(self.shown_method(), v.min(1)).shading.walks()
                || self.basin_for(julia).is_some_and(|b| b.plane),
            shape: stats.has(crate::Stat::Shape),
            masses,
            passes: if !self.walk_possible(fractal, julia, mode) {
                WalkPasses::Plain
            } else if stats.accumulates() {
                WalkPasses::Trap { fe }
            } else if masses.on() {
                WalkPasses::Masses { fe }
            } else {
                WalkPasses::Plain
            },
        }
    }

    /// The live view's frame: [`Self::build_params`]', with the progressive average's fold ruled on, or
    /// the last one held while its shaders are built. `None` when they are and nothing has been drawn
    /// yet to hold.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn live_params(
        &mut self,
        ctx: &egui::Context,
        center_bf: [fractadyne_core::BigFloat; 2],
        center: (f64, f64),
        span: (fractadyne_core::FloatExp, fractadyne_core::FloatExp),
        magnification: f64,
        log2mag: f64,
        fractal: FractalKind,
        julia: bool,
        eff_iter: u32,
        interacting: bool,
        aa_target: u32,
        resolution: [u32; 2],
        view_id: u32,
        reproject: Option<[f32; 2]>,
    ) -> Option<MandelbrotParams> {
        let v = (view_id as usize).min(1);
        let need = self.frame_shaders(fractal, julia, v, self.live_render_mode(fractal, julia, magnification));
        if self.must_wait_for_shaders(need, fractal, julia, v) {
            let mut held = self.held_params(&center_bf, span, log2mag, fractal, julia, magnification, resolution, v)?;
            self.accum_confirm(ctx, v, &mut held);
            return Some(held);
        }
        // Only the live view may start a tiled settle (the profiling and benchmark callers of
        // `build_params` time single dispatches).
        self.allow_tiled_settle = true;
        let mut params = self.build_params(
            center_bf, center, span, magnification, log2mag, fractal, julia, eff_iter, interacting, aa_target,
            resolution, view_id, reproject,
        );
        self.allow_tiled_settle = false;
        self.accum_confirm(ctx, v, &mut params);
        let used = FrameShaders::of(&params);
        if !need.covers(&used) {
            // ⛔A bug in `frame_shaders`: the first use of what it left out is built on this thread.
            self.perf.shaders_missed += 1;
            if self.perf.shaders_missed == 1 {
                crate::diag::log_line(
                    "render",
                    &format!("⚠view {v}: a frame needs shaders that were not foreseen: {used:?}, foreseen {need:?}"),
                );
            }
        }
        let mut shown = Box::new(params.clone());
        shown.adopt = None; // shown once, and a picture's worth of memory
        shown.accum_external = None;
        self.perf.shader_wait[v].shown = Some(shown);
        Some(params)
    }

    /// Whether view `v`'s next frame, which needs `need`, must wait for shaders, starting their builds.
    /// Shaders the driver's cache holds are waited for here, once ([`WAIT_FIRST`]).
    fn must_wait_for_shaders(&mut self, need: FrameShaders, fractal: FractalKind, julia: bool, v: usize) -> bool {
        let frame = self.perf.frame_idx;
        let was = self.perf.shader_wait[v].waiting.take().filter(|w| w.on(frame));
        let Some(rs) = self.render_state.as_ref() else { return false };
        let mut ready = fractadyne_gpu::frame_shaders_ready(rs, &need);
        if !ready {
            if !fractadyne_gpu::build_frame_shaders(rs, &need) {
                return false; // `build_params` builds them on this thread, as on OpenGL
            }
            if was.as_ref().is_none_or(|w| w.shaders != need) {
                let t = Instant::now();
                ready = fractadyne_gpu::wait_for_frame_shaders(rs, &need, WAIT_FIRST);
                self.perf.ui_compile_ms += t.elapsed().as_secs_f64() * 1000.0;
            }
        }
        if !ready {
            if was.is_none() {
                crate::diag::log_line(
                    "render",
                    &format!("view {v}: the last picture stays up while its shaders are built ({need:?})"),
                );
            }
            let since = was.map_or_else(Instant::now, |w| w.since);
            self.perf.shader_wait[v].waiting = Some(Waiting { shaders: need, since, frame });
            return true;
        }
        if let Some(w) = was {
            crate::diag::log_line(
                "render",
                &format!("view {v}: its shaders were ready after {:.1} s", w.since.elapsed().as_secs_f64()),
            );
        }
        // A view with mirrors or lenses is likely to be zoomed, and the shaders of the depth it comes to
        // are the longest builds of all: they are made meanwhile, the deep ones first.
        if need.masses.optics() {
            let ahead = [RenderMode::Df32Pert, RenderMode::Floatexp, RenderMode::Direct]
                .map(|m| self.frame_shaders(fractal, julia, v, m));
            fractadyne_gpu::build_shaders_ahead(rs, &ahead);
        }
        false
    }

    /// The last frame of view `v` again, placed for the view as it is now ([`Self::place_held`]):
    /// nothing is iterated. `None` when it has drawn none.
    #[allow(clippy::too_many_arguments)]
    fn held_params(
        &mut self,
        center: &[fractadyne_core::BigFloat; 2],
        span: (fractadyne_core::FloatExp, fractadyne_core::FloatExp),
        log2mag: f64,
        fractal: FractalKind,
        julia: bool,
        magnification: f64,
        panel: [u32; 2],
        v: usize,
    ) -> Option<MandelbrotParams> {
        self.note_zoom_step(v, log2mag);
        let mut p = (**self.perf.shader_wait[v].shown.as_ref()?).clone();
        // A frame that showed its snapshot still does: the picture under it was part-way.
        let held = if p.display_hold { self.perf.hold_view[v].clone() } else { self.ref_cache[v].drawn_view() };
        let delta_exp = if span.0.m == 0.0 { 0 } else { span.0.log2().floor() as i32 };
        let s = -f64::from(delta_exp);
        let span = (span.0.mul_pow2(s).to_f64(), span.1.mul_pow2(s).to_f64());
        let precision = fractadyne_core::precision_for_octaves(log2mag.max(0.0).ceil() as u64);
        let direct = self.live_render_mode(fractal, julia, magnification).is_direct();
        let ([x, y, scale], turn) = self.place_held(v, held.as_ref(), center, log2mag, delta_exp, span, precision, direct);
        p.reproject = 1;
        (p.uv_offset, p.uv_scale, p.uv_turn) = ([x, y], scale, turn);
        p.hold_copy = false;
        p.display_res = panel;
        p.pass_frame = self.perf.frame_idx;
        let accum = &self.perf.accum_cmd[v];
        (p.accum_present, p.accum_commit, p.accum_reset) = (accum.present, accum.commit, accum.reset);
        self.perf.hold_verified_sent[v] = (self.perf.frame_idx, p.hold_verified);
        self.perf.view_drawn[v] = self.perf.frame_idx;
        self.perf.prev_real[v] = false;
        Some(p)
    }

    /// U39: did the view just JUMP in — a sudden step from rest, not a glide at any speed
    /// (`frame_plan::is_jump_in`)? Then the held frame stands across a jump until a new one is
    /// latched, and only then may its magnification be clamped (`frame_plan::hold_jump_next`).
    /// On the LIVE view, before a pin shadows it; once per frame (a tiled settle can build twice,
    /// and a repeat call's zero step would make the next glide step look sudden).
    pub(crate) fn note_zoom_step(&mut self, v: usize, log2mag: f64) {
        let p = &mut self.perf;
        if p.hold_seen_frame[v] == p.frame_idx {
            return;
        }
        p.hold_seen_frame[v] = p.frame_idx;
        let d_l2 = log2mag - p.hold_l2_last[v];
        let jumped_in = frame_plan::is_jump_in(d_l2, p.hold_step_last[v]);
        p.hold_l2_last[v] = log2mag;
        p.hold_step_last[v] = d_l2.abs();
        p.hold_jump[v] = frame_plan::hold_jump_next(p.hold_jump[v], jumped_in, false);
    }
}

/// A view whose first picture still waits for its shaders: black, under the spinner.
pub(crate) fn draw_no_picture(painter: &egui::Painter, rect: egui::Rect) {
    painter.rect_filled(rect, egui::CornerRadius::ZERO, egui::Color32::BLACK);
}

#[cfg(test)]
#[path = "../../tests/unit/render/shader_wait/tests.rs"]
mod tests;
