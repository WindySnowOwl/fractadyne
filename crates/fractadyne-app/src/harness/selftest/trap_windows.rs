//! The self-test `trap-windows` (2026-12-03, local plan trap-windows-2026-12-03): a trap frame's export
//! runs its tiles in iteration windows, the trap's running values carried between them in the fourth
//! state target (`CHUNK_AUX` in mandelbrot.wgsl, `ExportRequest::trap_chunks`). Before, such a frame was
//! one dispatch a tile, and one pixel's chain bounded the pass whatever the tile's area: where every step
//! scans a full 192-entry outline list, ~14 us a step on an RTX 3080, ~1.4 s a trap at 100,000
//! iterations, and a headless render lost the device.
//!
//! Each frame is exported three ways: in many small windows (a short pass target), in the windows an
//! export opens with, and in one dispatch a tile as before. Windows never change a pixel, so the first
//! two agree bit for bit in every mode. Mode 2's chunked and single-pass programs agree bit for bit, so
//! there the third does too; in modes 0 and 1 they are separately compiled programs that can round a
//! pixel apart (the note at `ExportResult::tiles_total`), so those are counted. Last, where every step
//! scans a full list, the windows keep each pass short: that frame is never rendered in one dispatch.
//! And one device's exports keep a trap chunker's pipelines between them (`fractadyne_gpu::ExportCache`).

use super::SelfCheck;
use crate::{ColorMethod, FractalKind, InteriorMode, TrapPlace, TrapType};
use fractadyne_core::outline::Outline;
use fractadyne_core::Viewport;
use super::{push_check, Suite};

const W: u32 = 192;
const H: u32 = 144;

pub(super) fn view(re: &str, im: &str, mag: f64, w: u32, h: u32) -> Viewport {
    let mut vp = Viewport::new(f64::from(w), f64::from(h));
    let at = |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the view's coordinate");
    vp.set_center_mag(at(re), at(im), mag);
    vp.precision = fractadyne_core::precision_for_magnification(mag);
    vp
}

/// A five-pointed star: ten segments, short cell lists, a scan that stops early and late.
pub(super) fn star() -> Option<Outline> {
    let pts: Vec<[f64; 2]> = (0..=10)
        .map(|k| {
            let a = std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * f64::from(k) / 5.0;
            let r = if k % 2 == 0 { 1.0 } else { 0.45 };
            [r * a.cos(), r * a.sin()]
        })
        .collect();
    Outline::from_paths(&[pts]).ok()
}

/// A ring of 1000 segments: a point near its center finds every one at one distance, so each step
/// scans a full list (`outline::MAX_CELL`), the worst an outline costs.
pub(super) fn ring() -> Option<Outline> {
    let pts: Vec<[f64; 2]> = (0..=1000)
        .map(|k| {
            let a = std::f64::consts::TAU * f64::from(k % 1000) / 1000.0;
            [a.cos(), a.sin()]
        })
        .collect();
    Outline::from_paths(&[pts]).ok()
}

/// How the inside is colored.
#[derive(Clone, Copy)]
enum Inside {
    /// By its own outline trap, turned and smaller.
    Trap,
    /// By the basins (D4, a Julia set's).
    Basins,
}

struct Frame {
    name: &'static str,
    julia: Option<(f64, f64)>,
    vp: Viewport,
    iters: u32,
    inside: Inside,
    /// The mode it must run in: 1 direct, 0 df32, 2 floatexp.
    mode: u32,
}

/// Texels whose four channels are not the same bits.
fn texels_differ(a: &[f32], b: &[f32]) -> usize {
    a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(x, y)| x.iter().zip(y.iter()).any(|(p, q)| p.to_bits() != q.to_bits())).count()
}

impl crate::FractadyneApp {
    /// The group's checks (see the module).
    pub(super) fn trap_windows_checks(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        let saved = (
            (self.fractal, self.julia_mode, self.julia_c, self.coloring.color_method, self.coloring.interior),
            (self.coloring.trap_type, self.coloring.trap_place, self.coloring.trap_tail),
            (self.coloring.interior_trap, self.coloring.interior_trap_place, self.render_cfg.max_iter, self.render_cfg.auto_iter),
            (self.coloring.trap_outline.clone(), self.coloring.trap_outline_gpu.clone(), self.coloring.trap_outline_name.clone()),
        );
        self.fractal = FractalKind::Mandelbrot;
        self.coloring.color_method = ColorMethod::OrbitTrap;
        self.coloring.trap_type = TrapType::Outline;
        self.coloring.trap_tail = false;
        self.render_cfg.auto_iter = false;
        let mut checks = Vec::new();
        match star() {
            Some(o) => {
                self.coloring.set_outline(Some(o), "selftest star".into());
                checks.extend(self.trap_windows_frames(device, queue));
                checks.push(self.trap_windows_bundle(device, queue));
                checks.push(self.trap_windows_cache(device, queue));
            }
            None => checks.push(SelfCheck {
                category: "IterChunk",
                name: "a trap frame in iteration windows".into(),
                params: "a star outline".into(),
                result: "the star did not make an outline".into(),
                threshold: "an outline",
                pass: false,
            }),
        }
        checks.push(self.trap_windows_bound(device, queue));
        let ((fractal, julia, julia_c, method, interior), (ty, place, tail), (inside, inside_place, iters, auto), (o, og, on)) = saved;
        (self.fractal, self.julia_mode, self.julia_c) = (fractal, julia, julia_c);
        (self.coloring.color_method, self.coloring.interior) = (method, interior);
        (self.coloring.trap_type, self.coloring.trap_place, self.coloring.trap_tail) = (ty, place, tail);
        (self.coloring.interior_trap, self.coloring.interior_trap_place) = (inside, inside_place);
        (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (iters, auto);
        (self.coloring.trap_outline, self.coloring.trap_outline_gpu, self.coloring.trap_outline_name) = (o, og, on);
        checks
    }

    /// The three exports of each frame (see the module).
    fn trap_windows_frames(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        const SX: &str = "-0.743643887037151";
        const SY: &str = "0.131825904205330";
        const CRX: &str = crate::harness::corpus_view::CORPUS_07_RE;
        const CRY: &str = crate::harness::corpus_view::CORPUS_07_IM;
        let frames = [
            Frame { name: "home", julia: None, vp: view("-0.5", "0", 1.0, W, H), iters: 3_000, inside: Inside::Trap, mode: 1 },
            Frame { name: "the seahorse valley at 2e4x", julia: None, vp: view(SX, SY, 2.0e4, W, H), iters: 3_000, inside: Inside::Trap, mode: 0 },
            Frame { name: "corpus 07 at 1e30x", julia: None, vp: view(CRX, CRY, 1.0e30, W, H), iters: 21_000, inside: Inside::Trap, mode: 2 },
            Frame {
                name: "the rabbit's Julia set, the basins inside",
                julia: Some((-0.1226, 0.7449)),
                vp: view("0", "0", 1.0, W, H),
                iters: 3_000,
                inside: Inside::Basins,
                mode: 1,
            },
        ];
        let mut checks = Vec::new();
        for f in &frames {
            self.julia_mode = f.julia.is_some();
            if let Some(c) = f.julia {
                self.julia_c = c;
            }
            self.coloring.trap_place = TrapPlace::DEFAULT;
            match f.inside {
                Inside::Trap => {
                    self.coloring.interior = Some(InteriorMode::Trap);
                    self.coloring.interior_trap = Some(TrapType::Outline);
                    self.coloring.interior_trap_place = TrapPlace { rotation: 45.0, size: 0.5, ..TrapPlace::DEFAULT };
                }
                Inside::Basins => {
                    self.coloring.interior = Some(InteriorMode::Basin);
                    self.coloring.interior_trap = None;
                }
            }
            self.render_cfg.max_iter = f.iters;
            let mut req = self.current_export_request_for(&f.vp, f.julia.is_some());
            (req.width, req.height, req.ss) = (W, H, 1);
            // Point sampled, as every bit-identity claim of the chunk battery (its note on `aa_req`).
            req.aa_palette = fractadyne_gpu::PaletteAa::Off;
            let mut small = req.clone();
            small.pass_ms = Some(1.0);
            use std::sync::atomic::{AtomicBool, AtomicU32};
            let (progress, cancel) = (AtomicU32::new(0), AtomicBool::new(false));
            let chunked = |r: &fractadyne_gpu::ExportRequest| fractadyne_gpu::render_export(device, queue, r, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok();
            let (a, b) = (chunked(&small), chunked(&req));
            let u = fractadyne_gpu::render_export_unchunked(device, queue, &req, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export_unchunked")).ok();
            let (pass, result) = match (&a, &b, &u) {
                (Some(a), Some(b), Some(u)) if a.pixels.len() == b.pixels.len() && b.pixels.len() == u.pixels.len() => {
                    let windows = texels_differ(&a.pixels, &b.pixels);
                    let single = texels_differ(&b.pixels, &u.pixels);
                    let all = a.pixels.len() / 4;
                    let chunked_whole = |x: &fractadyne_gpu::ExportResult| x.tiles_total > 0 && x.tiles_chunked == x.tiles_total;
                    // The frame is what it is named after: the inside's own trap, or the basins.
                    let inside_as_named = match f.inside {
                        Inside::Trap => req.trap_in.is_some() && req.basin.is_none(),
                        Inside::Basins => req.basin.is_some() && req.trap_in.is_none(),
                    };
                    let ok = req.trap_chunks()
                        && inside_as_named
                        && req.mode == f.mode
                        && chunked_whole(a)
                        && chunked_whole(b)
                        && u.tiles_chunked == 0
                        && a.chunk_passes >= 4 * a.tiles_total
                        && windows == 0
                        && if f.mode == 2 { single == 0 } else { single * 1000 <= all };
                    (
                        ok,
                        format!(
                            "mode {}; small windows: {} passes over {} tiles, the export's: {} over {}; {windows} texels differ between them; \
                             against one dispatch a tile: {single} of {all} differ",
                            req.mode, a.chunk_passes, a.tiles_total, b.chunk_passes, b.tiles_total
                        ),
                    )
                }
                _ => (false, format!("a render failed (mode {}, the trap {})", req.mode, if req.trap_chunks() { "in windows" } else { "NOT in windows" })),
            };
            checks.push(SelfCheck {
                category: "IterChunk",
                name: format!("a trap frame in iteration windows is its single pass's picture: {}", f.name),
                params: format!(
                    "{W}x{H}, {} iterations, a star outline outside, {}; small windows (a 1 ms pass target), the export's, one dispatch a tile",
                    f.iters,
                    match f.inside {
                        Inside::Trap => "its own turned outline inside",
                        Inside::Basins => "the basins inside",
                    }
                ),
                result,
                threshold: "the trap in windows, every tile chunked, at least 4 passes a tile in small windows; 0 texels differ between the windows; \
                            against one dispatch a tile 0 in mode 2, at most 0.1% in modes 0 and 1 (separately compiled programs)",
                pass,
            });
        }
        checks
    }

    /// A deep trap export accumulates the trap alone (`export_orbit_stats`), where the live frame carries
    /// the whole G-buffer for a switch between methods: the picture must be the one the G-buffer gives,
    /// bit for bit (each statistic accumulates on its own), both in one dispatch a tile.
    #[inline(never)]
    fn trap_windows_bundle(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> SelfCheck {
        const CRX: &str = crate::harness::corpus_view::CORPUS_07_RE;
        const CRY: &str = crate::harness::corpus_view::CORPUS_07_IM;
        self.julia_mode = false;
        self.coloring.trap_place = TrapPlace::DEFAULT;
        self.coloring.interior = Some(InteriorMode::Trap);
        self.coloring.interior_trap = Some(TrapType::Outline);
        self.coloring.interior_trap_place = TrapPlace { rotation: 45.0, size: 0.5, ..TrapPlace::DEFAULT };
        self.render_cfg.max_iter = 21_000;
        let vp = view(CRX, CRY, 1.0e30, W, H);
        let mut alone = self.current_export_request_for(&vp, false);
        (alone.width, alone.height, alone.ss) = (W, H, 1);
        alone.aa_palette = fractadyne_gpu::PaletteAa::Off;
        let mut bundled = alone.clone();
        bundled.orbit_stats = alone.orbit_stats.union(crate::StatSet::GBUFFER);
        use std::sync::atomic::{AtomicBool, AtomicU32};
        let (progress, cancel) = (AtomicU32::new(0), AtomicBool::new(false));
        let one = |r: &fractadyne_gpu::ExportRequest| fractadyne_gpu::render_export_unchunked(device, queue, r, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export_unchunked")).ok();
        let (a, b) = (one(&alone), one(&bundled));
        let (pass, result) = match (&a, &b) {
            (Some(a), Some(b)) if a.pixels.len() == b.pixels.len() => {
                let d = texels_differ(&a.pixels, &b.pixels);
                (
                    alone.mode == 2 && alone.trap_chunks() && !bundled.trap_chunks() && d == 0,
                    format!(
                        "mode {}; the export accumulates {} (in windows: {}), the live frame's set {}; {d} of {} texels differ",
                        alone.mode,
                        alone.iter_stats(),
                        alone.trap_chunks(),
                        bundled.iter_stats(),
                        a.pixels.len() / 4
                    ),
                )
            }
            _ => (false, "a render failed".into()),
        };
        SelfCheck {
            category: "IterChunk",
            name: "a deep trap export without the G-buffer bundle is the same picture".into(),
            params: format!(
                "corpus 07 at 1e30x, {W}x{H}, 21,000 iterations, a star outline outside and inside; one dispatch a tile, the trap alone against the G-buffer"
            ),
            result,
            threshold: "mode 2; the export's set chunks and the bundled one does not; 0 texels differ",
            pass,
        }
    }

    /// One device's exports keep a trap chunker's pipelines between them (`fractadyne_gpu::ExportCache`,
    /// the method sheet's and the second card's workers), and their iterate and color pipelines: the
    /// first export through a cache builds them, the next finds them, and both are, bit for bit, the
    /// picture of an export that builds its own. The iterate and color pipelines and the shader's module
    /// were ~40 ms of every export's setup on the RTX 3080 (2026-12-04).
    /// Built for each export, a trap cell of the sheet took ~90 ms against ~40 on the RTX 3080, and 1-12
    /// s on the RTX 3070's first walk of a build (2026-12-04).
    #[inline(never)]
    fn trap_windows_cache(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> SelfCheck {
        self.julia_mode = false;
        self.coloring.trap_place = TrapPlace::DEFAULT;
        self.coloring.interior = Some(InteriorMode::Trap);
        self.coloring.interior_trap = Some(TrapType::Outline);
        self.coloring.interior_trap_place = TrapPlace { rotation: 45.0, size: 0.5, ..TrapPlace::DEFAULT };
        self.render_cfg.max_iter = 3_000;
        let vp = view("-0.5", "0", 1.0, W, H);
        let mut req = self.current_export_request_for(&vp, false);
        (req.width, req.height, req.ss) = (W, H, 1);
        req.aa_palette = fractadyne_gpu::PaletteAa::Off;
        use std::sync::atomic::{AtomicBool, AtomicU32};
        let (progress, cancel) = (AtomicU32::new(0), AtomicBool::new(false));
        let cache = fractadyne_gpu::ExportCache::new(device);
        let own = fractadyne_gpu::render_export(device, queue, &req, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok();
        let first = fractadyne_gpu::render_export_cached(device, queue, &req, &progress, &cancel, &cache).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export_cached")).ok();
        let (after_first, pipes_first) = (cache.counts(), cache.pipeline_counts());
        let second = fractadyne_gpu::render_export_cached(device, queue, &req, &progress, &cancel, &cache).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export_cached")).ok();
        let (built, found) = cache.counts();
        let (pipes_built, pipes_found) = cache.pipeline_counts();
        let (pass, result) = match (&own, &first, &second) {
            (Some(o), Some(a), Some(b)) if o.pixels.len() == a.pixels.len() && a.pixels.len() == b.pixels.len() => {
                let (da, db) = (texels_differ(&o.pixels, &a.pixels), texels_differ(&o.pixels, &b.pixels));
                let chunked = |x: &fractadyne_gpu::ExportResult| x.tiles_total > 0 && x.tiles_chunked == x.tiles_total;
                (
                    req.trap_chunks()
                        && req.mode == 1
                        && chunked(o)
                        && chunked(a)
                        && chunked(b)
                        && after_first == (1, 0)
                        && built == 1
                        && found >= 1
                        && pipes_first == (2, 0)
                        && pipes_built == 2
                        && pipes_found >= 2
                        && da == 0
                        && db == 0,
                    format!(
                        "mode {}; chunkers built {} and found {} after the first export through the cache, {built} and {found} after the \
                         second; iterate and color pipelines built {} and found {}, then {pipes_built} and {pipes_found}; against the \
                         export that built its own: {da} and {db} of {} texels differ",
                        req.mode,
                        after_first.0,
                        after_first.1,
                        pipes_first.0,
                        pipes_first.1,
                        o.pixels.len() / 4
                    ),
                )
            }
            _ => (false, format!("a render failed (the trap {} in windows)", if req.trap_chunks() { "is" } else { "is NOT" })),
        };
        SelfCheck {
            category: "IterChunk",
            name: "one device's trap exports keep their chunker's pipelines and draw the same picture".into(),
            params: format!("home, {W}x{H}, 3,000 iterations, a star outline outside and its turned outline inside; once alone, twice through one cache"),
            result,
            threshold: "direct, every tile chunked; one chunker and the iterate and color pipelines built by the first export through the cache and found by the second; 0 texels differ",
            pass,
        }
    }

    /// Where every step scans a full list, the windows keep the passes short: a ring outline at size 100
    /// outside and inside (turned, so the two are distinct), every orbit near its center, at a view where
    /// no pixel escapes or repeats within 20,000 iterations (just inside the cardioid, multiplier 0.999 at
    /// the golden angle). In one dispatch a tile it would take ~0.56 s on an RTX 3080: never run so here.
    #[inline(never)]
    fn trap_windows_bound(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> SelfCheck {
        const SIZE: u32 = 128;
        const ITERS: u32 = 20_000;
        const LIMIT_MS: f64 = 400.0;
        let name = "a trap frame whose every step scans a full outline list keeps its passes short";
        let Some(o) = ring() else {
            return SelfCheck {
                category: "IterChunk",
                name: name.into(),
                params: "a ring outline".into(),
                result: "the ring did not make an outline".into(),
                threshold: "an outline",
                pass: false,
            };
        };
        let longest = o.longest_cell();
        self.coloring.set_outline(Some(o), "selftest ring".into());
        self.julia_mode = false;
        self.coloring.interior = Some(InteriorMode::Trap);
        self.coloring.interior_trap = Some(TrapType::Outline);
        self.coloring.trap_place = TrapPlace { size: 100.0, ..TrapPlace::DEFAULT };
        self.coloring.interior_trap_place = TrapPlace { size: 100.0, rotation: 90.0, ..TrapPlace::DEFAULT };
        self.render_cfg.max_iter = ITERS;
        let vp = view("-0.39012849477343359", "-0.58595232572216582", 8.0e3, SIZE, SIZE);
        let mut req = self.current_export_request_for(&vp, false);
        (req.width, req.height, req.ss) = (SIZE, SIZE, 1);
        use std::sync::atomic::{AtomicBool, AtomicU32};
        let (progress, cancel) = (AtomicU32::new(0), AtomicBool::new(false));
        // ⛔Only ever in windows: refuse rather than dispatch the frame whole.
        let r = req.trap_chunks().then(|| fractadyne_gpu::render_export(device, queue, &req, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok()).flatten();
        let (pass, result) = match &r {
            Some(x) => (
                req.mode == 1
                    && longest >= 192
                    && x.tiles_total > 0
                    && x.tiles_chunked == x.tiles_total
                    && x.chunk_passes >= 2 * x.tiles_total
                    && x.max_dispatch_ms > 0.0
                    && x.max_dispatch_ms <= LIMIT_MS,
                format!(
                    "mode {}; longest list {longest}; {} passes over {} tiles; longest pass {:.0} ms, iterate {:.0} ms",
                    req.mode, x.chunk_passes, x.tiles_total, x.max_dispatch_ms, x.iterate_ms
                ),
            ),
            None => (false, format!("not rendered (the trap {} in windows)", if req.trap_chunks() { "is" } else { "is NOT" })),
        };
        SelfCheck {
            category: "IterChunk",
            name: name.into(),
            params: format!("{SIZE}x{SIZE}, {ITERS} iterations, a 1000-segment ring at size 100 outside and inside, just inside the cardioid"),
            result,
            threshold: "direct; the longest list 192; every tile chunked, at least 2 passes a tile; the longest pass at most 400 ms",
            pass,
        }
    }
}

impl crate::FractadyneApp {
    // ---- a trap frame's export in iteration windows: `trap_windows` ----
    pub(super) fn group_trap_windows(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.trap_windows_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
