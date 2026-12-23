//! The self-test `direct-view-build` (2026-12-22: the "working" spinner never stopped at a finished 1e4
//! view). A finished reference build is collected by the frames that use a reference. A view that turns
//! direct while its build runs uses none, and kept the build: it counted as being worked on for good.
//!
//! Checked by planning one view's frames (`build_params`; nothing is drawn): deep enough for a reference,
//! which starts a build; then shallow enough to draw without one, which must let go of it; then deep
//! again, which must start another, and install it.

use super::SelfCheck;
use super::{push_check, Suite};
use crate::FractalKind;

const PANEL: [u32; 2] = [320, 200];
const ITER: u32 = 2_000;
/// The corpus's 1e30 view, at a magnification that needs a reference and at one that does not.
const CX: &str = crate::harness::corpus_view::CORPUS_07_RE;
const CY: &str = crate::harness::corpus_view::CORPUS_07_IM;
const DEEP: f64 = 40.0;
const SHALLOW: f64 = 10.0;

impl crate::FractadyneApp {
    /// One settled frame of the view at 2^`log2mag`; whether it draws without a reference.
    #[inline(never)]
    fn direct_view_frame(&mut self, log2mag: f64) -> bool {
        let at = |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the view's own coordinates parse");
        self.viewport.set_center_log2mag(at(CX), at(CY), log2mag);
        self.perf.frame_idx += 1;
        self.perf.fed_frame = [self.perf.frame_idx; 2];
        let center_bf = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let (center, span) = (self.viewport.center_f64(), self.viewport.complex_span_fe());
        let (mag, l2) = (self.viewport.magnification(), self.viewport.log2_magnification());
        self.build_params(center_bf, center, span, mag, l2, self.fractal, false, ITER, false, 1, PANEL, 0, None);
        self.live_render_mode(self.fractal, false, mag).is_direct()
    }

    /// The group's checks (see the module).
    #[inline(never)]
    pub(super) fn direct_view_build_checks(&mut self) -> Vec<SelfCheck> {
        let saved_view = (self.viewport.clone(), self.fractal, self.julia_mode);
        let saved_cfg = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.allow_tiled_settle);
        let saved_refs = self.ref_cache.clone();
        let saved_fed = self.perf.fed_frame;
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.render_cfg.max_iter = ITER;
        self.render_cfg.auto_iter = false;
        self.allow_tiled_settle = false;
        self.viewport.set_size(f64::from(PANEL[0]), f64::from(PANEL[1]));
        self.invalidate_refs();

        // The frame that starts a build cannot collect it: whatever the worker's speed, it is held here.
        let deep_direct = self.direct_view_frame(DEEP);
        let started = self.recompute_rx[0].is_some();
        // It is done by the time the view turns direct, or it is not: neither may be kept.
        let mut kept = 0u32;
        let mut shallow_direct = true;
        for _ in 0..5 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            shallow_direct &= self.direct_view_frame(SHALLOW);
            kept += u32::from(self.recompute_rx[0].is_some());
        }
        let installed_shallow = self.ref_cache[0].ref_pt.is_some();
        // Deep again: another build, collected and installed.
        let t0 = std::time::Instant::now();
        let ready = |app: &Self| app.ref_cache[0].ref_pt.is_some() && app.recompute_rx[0].is_none();
        while !ready(self) && t0.elapsed().as_secs() < 30 {
            self.direct_view_frame(DEEP);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let again = ready(self);

        // Everything above was planned for another view: nothing of it may go on into the next group.
        self.invalidate_refs();
        self.perf.chunk_sig[0] = crate::render::WalkSig::NONE;
        self.perf.chunk_cursor[0] = 0;
        self.perf.chunk_inflight[0] = None;
        self.perf.chunk_pending[0] = false;
        self.perf.tile_state = [None, None];
        self.perf.tile_pending = [false, false];
        self.perf.fed_frame = saved_fed;
        self.ref_cache = saved_refs;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.allow_tiled_settle) = saved_cfg;
        (self.viewport, self.fractal, self.julia_mode) = saved_view;

        vec![SelfCheck {
            category: "Live budget",
            name: "a view that stops using a reference lets go of its build".into(),
            params: format!("2^{DEEP}, then 5 frames at 2^{SHALLOW}, then 2^{DEEP}; planned and not drawn"),
            result: format!(
                "a build started: {started}; held in {kept} of 5 direct frames (installed there: {installed_shallow}); \
                 deep again, another built and installed: {again}"
            ),
            threshold: "started, held in none, built again",
            pass: !deep_direct && shallow_direct && started && kept == 0 && again,
        }]
    }

    // ---- a view that turns direct lets go of its reference build: `direct_view_build` ----
    pub(super) fn group_direct_view_build(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.direct_view_build_checks() {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
