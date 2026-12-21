//! The self-test `worker-families` (user, 2026-11-29: zooming Burning Ship 3 with the wheel, flashes of
//! another view or coloring method). The second graphics device draws motion frames as walks of
//! chunked passes (`LiveTwin::walk`), and walked a frame of ANY family, but the chunk passes implement
//! only those with `FormulaCaps::resumable_passes`: every other was drawn with Mandelbrot's step
//! around its own reference, and the window showed the result. The window itself and an export ask.
//!
//! Checked on one device, at the depths of both perturbation modes: the frame a worker would hand
//! back is the frame the window's own single pass draws, for fold families and for two that walk.

use super::{SelfCheck, FOLD_DEEP, MULTIBROT_DEEP};
use crate::{ColorMethod, FractalKind};
use fractadyne_gpu::{GBuffer, LiveTwin, MandelbrotParams, WalkPricer, WalkStats};
use super::{push_check, Suite};

/// The frames' size and iterations (the deep points' own, as the `bla` group runs them).
const LW: u32 = 96;
const LH: u32 = 60;
const LITER: u32 = 30_000;
/// The pass target, ms: a whole frame here fits one opening pass, and no window of a walk is longer.
const PASS_MS: f64 = 1000.0;
/// The depths, octaves: df32 (the report's own) and floatexp.
const DEPTHS: [f64; 2] = [70.0, 100.0];
/// The families that must not be walked, and the two that are (the controls).
const FOLDS: [FractalKind; 5] =
    [FractalKind::BurningShip3, FractalKind::BurningShip, FractalKind::Tricorn, FractalKind::Celtic3, FractalKind::Buffalo4];
const WALKING: [FractalKind; 2] = [FractalKind::Multibrot3, FractalKind::Multibrot6];

/// One frame both ways, reduced to what the check reads.
struct Both {
    mode: u32,
    /// Texels that escape in one picture and not the other, or at counts more than half an
    /// iteration apart.
    wrong: usize,
    escaped: usize,
    /// How many different whole counts the window's picture has (one would be no picture).
    counts: usize,
    passes: u32,
}

#[inline(never)]
fn one_pass(device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, p: &MandelbrotParams) -> Result<GBuffer, String> {
    let mut t = LiveTwin::new(device, queue);
    t.frame(device, queue, p).map_err(|e| e.to_string())?;
    t.gbuffer(device, queue, p.view_id, false).map_err(|e| e.to_string())
}

/// The frame as the worker draws it, and its walk.
#[inline(never)]
fn as_worker(
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
    p: &MandelbrotParams,
    pass_ms: f64,
) -> Result<(GBuffer, WalkStats), String> {
    let mut t = LiveTwin::new(device, queue);
    let mut pricer = WalkPricer::default().with_pass_ms(pass_ms);
    let stats = t.walk(device, queue, p, &mut pricer, &|| false).map_err(|e| e.to_string())?;
    Ok((t.gbuffer(device, queue, p.view_id, false).map_err(|e| e.to_string())?, stats))
}

#[inline(never)]
fn both(device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, p: &MandelbrotParams, pass_ms: f64) -> Result<Both, String> {
    let window = one_pass(device, queue, p)?;
    let (worker, stats) = as_worker(device, queue, p, pass_ms)?;
    if [window.width, window.height] != [worker.width, worker.height] {
        return Err(format!("sizes differ: {}x{} and {}x{}", window.width, window.height, worker.width, worker.height));
    }
    let pairs = || window.iter.chunks(4).zip(worker.iter.chunks(4)).map(|(a, b)| (a[0], b[0]));
    let mut whole: Vec<i64> = pairs().filter(|(a, _)| *a >= 0.0).map(|(a, _)| a as i64).collect();
    let escaped = whole.len();
    whole.sort_unstable();
    whole.dedup();
    Ok(Both {
        mode: p.mode,
        wrong: pairs().filter(|&(a, b)| (a < 0.0) != (b < 0.0) || (a >= 0.0 && (a - b).abs() > 0.5)).count(),
        escaped,
        counts: whole.len(),
        passes: stats.passes,
    })
}

impl crate::FractadyneApp {
    /// The live view's own params at a deep point of `kind`, `depth` octaves in, as the whole frame the
    /// worker is given; built on a fresh frame state and a cold reference cache, and the session's put
    /// back whole after (as `count_base`'s `cb_live_params`).
    #[inline(never)]
    fn worker_family_params(&mut self, kind: FractalKind, at: (&str, &str), depth: f64) -> Option<Box<MandelbrotParams>> {
        let saved_view = (self.viewport.clone(), self.fractal, self.julia_mode);
        let saved = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.coloring.color_method);
        let fresh = crate::Perf {
            ts_supported: self.perf.ts_supported,
            wall_fallback: self.perf.wall_fallback,
            actuators: self.perf.actuators,
            ..Default::default()
        };
        let saved_perf = std::mem::replace(&mut self.perf, fresh);
        let saved_cache = self.ref_cache.clone();
        let saved_rx = std::mem::take(&mut self.recompute_rx);
        self.ref_cache[0] = Default::default();
        (self.fractal, self.julia_mode) = (kind, false);
        self.render_cfg.max_iter = LITER;
        self.render_cfg.auto_iter = false;
        self.coloring.color_method = ColorMethod::Smooth;
        self.viewport.set_size(f64::from(LW), f64::from(LH));
        let prec = fractadyne_core::precision_for_octaves(depth.ceil() as u64) as usize;
        let parse = |s: &str| fractadyne_core::parse_bf_prec(s, prec).expect("a fixture's coordinates parse");
        self.viewport.set_center_log2mag(parse(at.0), parse(at.1), depth);
        let live = |app: &mut Self| {
            app.perf.frame_idx += 1;
            let center_bf = [app.viewport.center_x.clone(), app.viewport.center_y.clone()];
            let (center, span) = (app.viewport.center_f64(), app.viewport.complex_span_fe());
            let (mag, l2) = (app.viewport.magnification(), app.viewport.log2_magnification());
            app.build_params(center_bf, center, span, mag, l2, app.fractal, false, LITER, false, 1, [LW, LH], 0, None)
        };
        // Any installed reference: both drawings are given the same one, so the question is the same.
        let have_ref = |app: &Self| app.ref_cache[0].ref_pt.is_some();
        let t0 = std::time::Instant::now();
        while !have_ref(self) && t0.elapsed().as_secs() < 20 {
            let _ = live(self);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let ready = have_ref(self);
        let pr = live(self);
        (self.viewport, self.fractal, self.julia_mode) = saved_view;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.coloring.color_method) = saved;
        self.perf = saved_perf;
        self.ref_cache = saved_cache;
        self.recompute_rx = saved_rx;
        if !ready {
            return None;
        }
        // What `live_offer` sends: the whole frame at one sample a pixel.
        let mut p = Box::new(pr.headless());
        p.tile = None;
        p.chunk_range = None;
        p.chunk_idx = 0;
        p.split = [1, 0];
        p.ss = 1;
        p.jitter = [0.0, 0.0];
        p.resolution = [LW, LH];
        Some(p)
    }

    /// The group's checks (see the module).
    #[inline(never)]
    pub(super) fn worker_family_checks(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        let point = |kind: FractalKind| {
            FOLD_DEEP.iter().chain(MULTIBROT_DEEP.iter()).find(|(k, ..)| *k == kind).map(|(_, x, y)| (*x, *y))
        };
        let texels = (LW * LH) as usize;
        let mut checks = Vec::new();
        for (kinds, walks) in [(&FOLDS[..], false), (&WALKING[..], true)] {
            let (mut lines, mut ok) = (Vec::new(), true);
            for (&kind, depth) in kinds.iter().flat_map(|k| DEPTHS.iter().map(move |d| (k, *d))) {
                let name = format!("{} 2^{depth:.0}", kind.name());
                // A family that walks is also cut into windows, or its control would be one pass.
                let pass_ms = if walks { 1.0 } else { PASS_MS };
                let got = point(kind)
                    .ok_or_else(|| "no fixture".to_string())
                    .and_then(|at| self.worker_family_params(kind, at, depth).ok_or_else(|| "no reference in 20 s".to_string()))
                    .and_then(|p| both(device, queue, &p, pass_ms));
                match got {
                    Ok(b) => {
                        let picture = b.escaped * 10 >= texels && b.counts >= 8;
                        // The two depths a fold family reaches both arithmetics at (the window draws a
                        // walking family's shallower band in floatexp too).
                        let mode = walks || b.mode == if depth < 93.0 { 0 } else { 2 };
                        let passes = if walks { b.passes >= 2 } else { b.passes == 1 };
                        let same = b.wrong * 100 <= texels;
                        ok &= picture && mode && passes && same;
                        lines.push(format!(
                            "{name} (mode {}): {:.1}% wrong, {} passes, {:.0}% escaped at {} counts",
                            b.mode,
                            100.0 * b.wrong as f64 / texels as f64,
                            b.passes,
                            100.0 * b.escaped as f64 / texels as f64,
                            b.counts
                        ));
                    }
                    Err(e) => {
                        ok = false;
                        lines.push(format!("{name}: {e}"));
                    }
                }
            }
            checks.push(SelfCheck {
                category: "Worker",
                name: if walks {
                    "a family the chunk passes draw is walked by a worker into the window's picture (control)".into()
                } else {
                    "a worker draws a fold family as the window does".into()
                },
                params: format!("{LW}x{LH}, {LITER} iterations, Smooth; LiveTwin::walk against one pass, on this device"),
                result: lines.join("; "),
                threshold: if walks {
                    "at most 1% of texels wrong, in 2 or more passes; at least 10% escaped at 8 or more counts"
                } else {
                    "at most 1% of texels wrong, in 1 pass; mode 0 then 2; at least 10% escaped at 8 or more counts"
                },
                pass: ok,
            });
        }
        checks
    }
}

impl crate::FractadyneApp {
    // ---- a worker draws every family as the window does: `worker_families` ----
    pub(super) fn group_worker_families(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.worker_family_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
