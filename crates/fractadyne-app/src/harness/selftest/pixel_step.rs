//! The self-test `pixel-step` (2026-12-23: "Normalize deep colors" decided about a shallow still view
//! without looking at its finished picture). The guard asks how many neighboring pixels lie more than
//! half a palette period apart. Only a chunked walk measured that, so a still view drawn in one pass was
//! judged by its last moving preview: reduced, and stopped after a few hundred iterations. One Julia
//! pane read 0.046, over the 0.04 limit, wherever a walk drew it, and 0.037 or less wherever one pass did.
//!
//! Checked on that pane (the seahorse valley's Julia set), drawn through the live renderer. The pass
//! that measures a finished picture counts what the walk's resolve counts, and what a tally of the
//! picture read back counts, at one and at four samples a pixel. The live view, moving and then still,
//! ends on the step of its finished picture, with one verdict whatever its anti-aliasing. And moving
//! again it keeps that verdict, though its previews read below the limit (`render::alias_limit`).

use super::SelfCheck;
use super::{push_check, Suite};
use crate::{ColorMethod, FractalKind};
use fractadyne_gpu::{GradHist, LiveTwin, MandelbrotParams, GRAD_HIST_BUCKETS};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

const PANEL: [u32; 2] = [640, 400];
const ITER: u32 = 1_500;
/// The Julia constant the dual view shows beside corpus 02, whose pane was the report.
const C: (f64, f64) = (-0.743643, 0.131825);
/// The Cycle slider the corpus's views are saved with.
const CYCLE: f32 = 0.27;
/// Frames enough for a reading to come back: recorded, mapped, published, taken.
const LAND: u32 = 5;
/// A budget no frame here comes near, so that a still frame is one whole pass.
const BUDGET: u64 = 1 << 42;

/// The step histogram of a picture read back, on the shader's grid (every fourth pixel each way),
/// each sample against the one `apart` texels to its right.
fn tally(g: &fractadyne_gpu::GBuffer, apart: u32) -> GradHist {
    let (w, h, ss) = (g.width as usize, g.height as usize, g.ss.max(1) as usize);
    let (w, h) = if g.iter.len() == w * h * 4 { (w, h) } else { (w * ss, h * ss) };
    let mut hist: GradHist = [0; GRAD_HIST_BUCKETS];
    for y in (0..h).step_by(4 * ss) {
        for x in (0..w).step_by(4 * ss) {
            let q = x + apart as usize;
            if q >= w {
                continue;
            }
            let (a, b) = (g.iter[(y * w + x) * 4], g.iter[(y * w + q) * 4]);
            if a < 0.0 || b < 0.0 {
                continue;
            }
            let d = (b - a).abs();
            hist[if d < 1.0 { 0 } else { 1 + d.log2().floor().clamp(0.0, 10.0) as usize }] += 1;
        }
    }
    hist
}

/// The share of a histogram's pairs that alias at the test's palette rate.
fn aliasing(h: &GradHist, rate: f32) -> f32 {
    let n: u32 = h.iter().sum();
    crate::render::alias_fraction(&h.map(|c| c as f32 / n.max(1) as f32), rate, crate::render::ALIAS_PHASE_LIMIT)
}

/// Each bucket's count, in samples that differ.
fn differ(a: &GradHist, b: &GradHist) -> u32 {
    a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).sum()
}

/// `passes` through a fresh live renderer, each repeated until its reading is back (a repeat draws
/// nothing): the last reading of the step, and the picture.
#[inline(never)]
fn read_step(device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, passes: &[MandelbrotParams]) -> Result<(GradHist, fractadyne_gpu::GBuffer), String> {
    let mut t = LiveTwin::new(device, queue);
    let sink: fractadyne_gpu::GradHistSink = Arc::new(Mutex::new(None));
    for p in passes {
        let p = MandelbrotParams { grad_hist: Some(sink.clone()), maxiter_count: Some(Arc::new(AtomicU64::new(u64::MAX))), ..p.clone() };
        for _ in 0..LAND {
            t.frame(device, queue, &p).map_err(|e| e.to_string())?;
        }
    }
    let g = t.gbuffer(device, queue, passes[0].view_id, false).map_err(|e| e.to_string())?;
    let h = sink.lock().ok().and_then(|mut h| h.take()).ok_or("no reading came back")?;
    Ok((h, g))
}

/// What a run of the live view read (`pixel_step_live`).
struct Run {
    /// The aliasing share the guard held at the end of the previews, and at rest.
    moving: Option<f32>,
    still: Option<f32>,
    /// The picture it rested on.
    g: fractadyne_gpu::GBuffer,
    /// Moving again: the frames, those normalized, and the lowest share the guard held.
    again: (u32, u32, f32),
}

impl crate::FractadyneApp {
    /// One frame of the pane, as the window plans it.
    #[inline(never)]
    fn pixel_step_frame(&mut self, moving: bool, aa: u32) -> MandelbrotParams {
        self.perf.fe_budget = [BUDGET; 2];
        self.perf.fe_budget_ok = [true; 2];
        self.perf.frame_idx += 1;
        self.perf.fed_frame = [self.perf.frame_idx; 2];
        let center_bf = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let (center, span) = (self.viewport.center_f64(), self.viewport.complex_span_fe());
        let (mag, l2) = (self.viewport.magnification(), self.viewport.log2_magnification());
        self.build_params(center_bf, center, span, mag, l2, self.fractal, true, ITER, moving, aa, PANEL, 0, None)
    }

    /// The live view: previews while it moves, then still at `aa` samples a side, then moving again (a
    /// zoom of a fifth of an octave).
    #[inline(never)]
    fn pixel_step_live(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, aa: u32) -> Result<Run, String> {
        self.perf = crate::Perf { ts_supported: self.perf.ts_supported, wall_fallback: self.perf.wall_fallback, actuators: self.perf.actuators, ..Default::default() };
        self.viewport.reset_to(0.0, 0.0);
        let mut t = LiveTwin::new(device, queue);
        for _ in 0..3 * LAND {
            let p = self.pixel_step_frame(true, 1);
            t.frame(device, queue, &p).map_err(|e| e.to_string())?;
        }
        let moving = self.norm_alias_fraction(0);
        for _ in 0..3 * LAND {
            let p = self.pixel_step_frame(false, aa);
            t.frame(device, queue, &p).map_err(|e| e.to_string())?;
        }
        // The last reading is taken by the frame after it.
        self.pixel_step_frame(false, aa);
        let g = t.gbuffer(device, queue, 0, false).map_err(|e| e.to_string())?;
        let still = self.norm_alias_fraction(0);
        let mut again = (0, 0, f32::INFINITY);
        for _ in 0..20 {
            self.zoom_center(0.5f64.powf(0.01));
            let p = self.pixel_step_frame(true, 1);
            t.frame(device, queue, &p).map_err(|e| e.to_string())?;
            again = (again.0 + 1, again.1 + u32::from(self.norm_aliases(0)), again.2.min(self.norm_alias_fraction(0).unwrap_or(0.0)));
        }
        Ok(Run { moving, still, g, again })
    }

    /// The group's checks (see the module).
    #[inline(never)]
    pub(super) fn pixel_step_checks(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        let saved_view = (self.viewport.clone(), self.fractal, self.julia_mode, self.julia_c);
        let saved_cfg = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.allow_tiled_settle);
        let saved_coloring = (self.coloring.color_method, self.coloring.cycle, self.coloring.iter_div);
        let saved_refs = self.ref_cache.clone();
        let saved_rx = std::mem::take(&mut self.recompute_rx);
        let fresh = crate::Perf { ts_supported: self.perf.ts_supported, wall_fallback: self.perf.wall_fallback, actuators: self.perf.actuators, ..Default::default() };
        let saved_perf = std::mem::replace(&mut self.perf, fresh);
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = true;
        self.julia_c = C;
        self.render_cfg.max_iter = ITER;
        self.render_cfg.auto_iter = false;
        self.allow_tiled_settle = false;
        self.coloring.color_method = ColorMethod::Smooth;
        self.coloring.cycle = CYCLE;
        self.coloring.iter_div = 1;
        self.viewport.set_size(f64::from(PANEL[0]), f64::from(PANEL[1]));
        self.viewport.reset_to(0.0, 0.0);
        self.invalidate_refs();
        let rate = self.color_cycle();
        let mut checks = Vec::new();

        // The pass against the walk's resolve and against the picture read back.
        let still = self.pixel_step_frame(false, 1);
        let asked = (still.measure_step, self.pixel_step_frame(true, 1).measure_step);
        let whole = |ss: u32| {
            let mut p = still.headless();
            (p.tile, p.chunk_range, p.chunk_idx, p.split) = (None, None, 0, [1, 0]);
            (p.ss, p.resolution, p.jitter, p.reproject, p.count_base) = (ss, PANEL, [0.0, 0.0], 0, 0);
            p.measure_step = true;
            p
        };
        let window = |s: u32, e: u32, k: u32| MandelbrotParams { chunk_range: Some([s, e]), chunk_idx: k, ..whole(1) };
        let one = read_step(device, queue, &[whole(1)]);
        let four = read_step(device, queue, &[whole(2)]);
        let walked = fractadyne_gpu::chunking_available(device)
            .then(|| read_step(device, queue, &[window(0, 400, 0), window(400, ITER, 1), window(ITER, ITER, 2)]));
        let walk_text = match (&one, &walked) {
            (_, None) => "this device cannot walk".to_string(),
            (Ok((a, _)), Some(Ok((w, _)))) => format!("{} of {} samples in another bucket than the walk's", differ(a, w), w.iter().sum::<u32>()),
            (a, w) => format!("no reading: one pass {:?}, the walk {:?}", a.as_ref().err(), w.as_ref().and_then(|w| w.as_ref().err())),
        };
        let walk_ok = match (&one, &walked) {
            (Ok(_), None) => true,
            (Ok((a, _)), Some(Ok((w, _)))) => w.iter().sum::<u32>() > 1000 && differ(a, w) == 0,
            _ => false,
        };
        let read = |r: &Result<(GradHist, fractadyne_gpu::GBuffer), String>, ss: u32| {
            r.as_ref().ok().map(|(h, g)| (differ(h, &tally(g, ss)), h.iter().sum::<u32>(), aliasing(h, rate), aliasing(&tally(g, 1), rate)))
        };
        let (r1, r4) = (read(&one, 1), read(&four, 2));
        checks.push(SelfCheck {
            category: "Coloring",
            name: "a finished picture's step between pixels is what a walk of it measures".into(),
            params: format!("the Julia set of {} + {}i, {}x{}, {ITER} iterations, in one pass and in a walk", C.0, C.1, PANEL[0], PANEL[1]),
            result: format!(
                "{walk_text}; (samples in another bucket than the picture read back's, samples, the aliasing share, the same between \
                 neighboring samples): one sample a pixel {r1:?}, four {r4:?}"
            ),
            threshold: "the walk's, and the picture's at both",
            pass: walk_ok && [r1, r4].iter().all(|r| r.is_some_and(|r| r.0 == 0 && r.1 > 1000)),
        });

        // The live view, moving and then still.
        let limit = crate::tunables::ALIAS_FRACTION_LIMIT;
        for aa in [1u32, 2] {
            let live = self.pixel_step_live(device, queue, aa);
            let (pass, result) = match &live {
                Err(e) => (false, e.clone()),
                Ok(Run { moving, still, g, .. }) => {
                    let want = aliasing(&tally(g, g.ss.max(1)), rate);
                    (
                        g.ss == aa && still.is_some_and(|f| (f - want).abs() < 1.0e-4 && (f > limit) == (want > limit)),
                        format!("moving {moving:.4?}; still {still:.4?}; the finished picture's {want:.4} at {} samples a side", g.ss),
                    )
                }
            };
            checks.push(SelfCheck {
                category: "Coloring",
                name: format!("a still view drawn in one pass at {aa}x{aa} is judged by its finished picture"),
                params: format!("the same Julia set, moving and then still; a still frame asks for the step {}, a moving one {}", asked.0, asked.1),
                result: format!("the share of neighboring pixels more than half a palette period apart: {result}"),
                threshold: "the finished picture's, within 0.0001; asked for by the still frame alone",
                pass: pass && asked == (true, false),
            });
            let again = live.as_ref().ok().map(|r| (r.again, r.still.is_some_and(|f| f > limit)));
            checks.push(SelfCheck {
                category: "Coloring",
                name: format!("a view that rested normalized at {aa}x{aa} keeps its colors as it moves again"),
                params: "the same Julia set, still and then zoomed by a fifth of an octave in 20 frames".into(),
                result: format!("((frames, those normalized, the lowest share read), rested normalized): {again:?}"),
                threshold: "every frame normalized, though a preview reads under the limit",
                pass: again.is_some_and(|((n, kept, low), rested)| rested && kept == n && low < limit),
            });
        }

        self.invalidate_refs();
        self.perf = saved_perf;
        self.recompute_rx = saved_rx;
        self.ref_cache = saved_refs;
        (self.coloring.color_method, self.coloring.cycle, self.coloring.iter_div) = saved_coloring;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.allow_tiled_settle) = saved_cfg;
        (self.viewport, self.fractal, self.julia_mode, self.julia_c) = saved_view;
        checks
    }

    // ---- a still view's aliasing guard reads its finished picture: `pixel_step` ----
    pub(super) fn group_pixel_step(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.pixel_step_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
