//! The self-test `optics` (design/optics.md §19): mirrors and lenses on this card.
//!
//! 1. **Deep pixels against their own orbits.** Views found on the boundary of the set with their
//!    elements (design §14's G and H, §18's K), drawn by the export's path in df32 at 1e10x and
//!    floatexp at 1e30x; at a grid of pixels each pixel's own orbit at high precision
//!    (`Optics::escape_hp`, the deep reference's own step). Only steady pixels count: a pixel whose
//!    count changes when it is moved 0.001 of a pixel is chaos, its count not one number. A view
//!    whose pixels all share one count proves nothing: the counts must spread. Control: the frame
//!    drawn without the elements misses some of the truths.
//! 2. **A live chunked walk with mirrors is its one pass,** bit for bit, in the live view's own
//!    params on the reference it built (the window walk and the worker's), as the masses' check is:
//!    the mirrors' chunk passes against their one pass.
//! 3. **Direct mode against the f64 twin** (the hop's own module, `MassTerm::HOP`), every kind and
//!    a one-way and a bouncing one: the steady pixels' counts.
//! 4. **An export that runs whole climbs to the counts it needs.** Stripes add up along the orbit, so
//!    with a mirror each tile is one pass, which holds only so many iterations
//!    (`masses_whole_most`): the tiles open there and climb by what they measure (`tile_climbing`).
//!    Opened at 60 the picture is the whole count's, bit for bit, and at 100,000 iterations, which
//!    were refused before 2026-12-25, it is that picture again but for the points the whole count left.
//!    One tile size throughout: a picture cut otherwise differs by a level here and there.

use super::SelfCheck;
use fractadyne_core::masses::Masses;
use fractadyne_core::optics::{Element, Optics, Shape, Side, SOFTNESS_DEFAULT};
use fractadyne_core::{BigFloat, Viewport};
use super::{push_check, Suite};

/// The prototype's elements (design §14's checks), each at strength 1.
const LINE: Shape = Shape::Line {
    ax: -1.05,
    ay: 0.55,
    bx: -0.15,
    by: 0.95,
};
const PARA: Shape = Shape::Parabola {
    vx: -1.45,
    vy: 0.0,
    fx: -0.95,
    fy: 0.0,
    half: 0.9,
};
const LENS: Shape = Shape::Lens {
    ax: -0.7,
    ay: -0.6,
    bx: -0.7,
    by: 0.6,
    focal: 0.5,
};
/// A bowl of a circle about (-1.43, 0) (its bulge tan(θ/4) for the prototype's opening).
const BOWL: Shape = Shape::Arc {
    ax: -1.0894399988,
    ay: -0.578508848718,
    bx: -1.0894399988,
    by: 0.578508848718,
    bulge: 0.3639702343,
};

/// Design §14's view G: the line mirror, back only.
const G_CENTER: (&str, &str) = (
    "-0.1",
    "0.875771725178563724669679338607509917048640922414020738993584633286622682662029",
);
/// Design §14's view H: four one-way elements.
const H_CENTER: (&str, &str) = (
    "-0.1",
    "0.915626811981270842442813314851226492845377696194484915754355017394425054436831",
);
/// Design §18's view K: the parabola, bouncing at 1.
const K_CENTER: (&str, &str) = (
    "-1.25",
    "0.0382367313606707559024333863548970170501967887264638224568775723334093555883166",
);

/// The deep frames' size, iterations and sample grid (G×G pixels).
const W: u32 = 320;
const H: u32 = 240;
const ITERS: u32 = 2000;
const G: u32 = 10;

fn element(shape: Shape, side: Side, bounce: f64) -> Element {
    Element {
        shape,
        strength: 1.0,
        side,
        bounce,
    }
}

fn four() -> Optics {
    Optics::new(
        [
            element(LINE, Side::Back, 0.0),
            element(PARA, Side::Front, 0.0),
            element(LENS, Side::Front, 0.0),
            element(BOWL, Side::Back, 0.0),
        ],
        SOFTNESS_DEFAULT,
    )
}

fn one(shape: Shape, side: Side, bounce: f64) -> Optics {
    Optics::new([element(shape, side, bounce)], SOFTNESS_DEFAULT)
}

/// The elements alone, on masses of an empty list.
fn on_masses(optics: Optics) -> Masses {
    Masses::default().with_optics(optics)
}

/// The escape counts of a frame's pixels (`pixels` or a G-buffer's iteration plane, 4 floats a
/// texel, the count first, negative inside) against the truths at `samples` ((x, y), truth, steady):
/// (steady samples, those right, the median offset of count less truth). A sample is right when
/// both are inside, or both escape and the count less the truth is within 1.5 of the median (the
/// frame's smooth count against the first step past the radius).
fn judge(px: &[f32], w: u32, samples: &[((u32, u32), Option<u32>, bool)]) -> (usize, usize, f64) {
    let at = |(x, y): (u32, u32)| {
        px.get(((y * w + x) * 4) as usize)
            .copied()
            .unwrap_or(f32::NAN)
    };
    // The offset over the samples where both escape.
    let mut d: Vec<f64> = samples
        .iter()
        .filter_map(|&(p, n, _)| {
            let a = at(p);
            n.filter(|_| a >= 0.0).map(|n| f64::from(a) - f64::from(n))
        })
        .collect();
    d.sort_by(f64::total_cmp);
    let off = d.get(d.len() / 2).copied().unwrap_or(0.0);
    let right = |p, n: Option<u32>| {
        let a = at(p);
        match n {
            None => a < 0.0,
            Some(n) => a >= 0.0 && (f64::from(a) - f64::from(n) - off).abs() <= 1.5,
        }
    };
    let steady: Vec<_> = samples.iter().filter(|s| s.2).collect();
    let ok = steady.iter().filter(|s| right(s.0, s.1)).count();
    (steady.len(), ok, off)
}

/// The truths at a G×G grid of `vp`'s pixels: each pixel's own orbit at high precision, and
/// whether its count stays put with the pixel moved 0.001 px four ways. Worked on up to eight
/// threads.
fn truths(
    vp: &Viewport,
    optics: &Optics,
    iters: u32,
    g: u32,
) -> Vec<((u32, u32), Option<u32>, bool)> {
    let (w, h) = (vp.width_px as u32, vp.height_px as u32);
    let bits = 160 + vp.log2_magnification().max(0.0) as usize;
    let jobs: Vec<(u32, u32)> = (0..g)
        .flat_map(|j| (0..g).map(move |i| ((2 * i + 1) * w / (2 * g), (2 * j + 1) * h / (2 * g))))
        .collect();
    let count = |x: f64, y: f64| {
        let (cx, cy): (BigFloat, BigFloat) = vp.pixel_to_complex(x, y);
        optics.escape_hp(&cx, &cy, iters, 256.0, bits)
    };
    let out = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(&(x, y)) = jobs.get(k) else { break };
                let (fx, fy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                let n = count(fx, fy);
                let steady = [(0.001, 0.0), (-0.001, 0.0), (0.0, 0.001), (0.0, -0.001)]
                    .iter()
                    .all(|&(dx, dy)| count(fx + dx, fy + dy) == n);
                if let Ok(mut v) = out.lock() {
                    v.push((k, (x, y), n, steady));
                }
            });
        }
    });
    let mut v = out.into_inner().unwrap_or_default();
    v.sort_by_key(|t| t.0);
    v.into_iter().map(|(_, p, n, s)| (p, n, s)).collect()
}

/// The f64 twin's count at `c`: z ← hop(z, z² + c) from 0, the first step past radius 256.
fn twin(optics: &Optics, c: (f64, f64), iters: u32) -> Option<u32> {
    let mut z = (0.0, 0.0);
    for n in 1..=iters {
        let w = (z.0 * z.0 - z.1 * z.1 + c.0, 2.0 * z.0 * z.1 + c.1);
        z = optics.hop(z, w);
        if z.0.hypot(z.1) > 256.0 {
            return Some(n);
        }
    }
    None
}

impl crate::FractadyneApp {
    pub(super) fn optics_checks(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> Vec<SelfCheck> {
        let saved = (
            (self.fractal, self.julia_mode, self.masses.clone()),
            (self.coloring.interior, self.coloring.color_method),
            (
                self.render_cfg.max_iter,
                self.render_cfg.auto_iter,
                self.render_cfg.use_bla,
            ),
        );
        self.fractal = crate::FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.interior = Some(crate::InteriorMode::Solid);
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.render_cfg.auto_iter = false;
        let mut checks = Vec::new();
        self.optics_truth_checks(device, queue, &mut checks);
        self.optics_walk_checks(device, queue, &mut checks);
        self.optics_direct_checks(device, queue, &mut checks);
        self.optics_climb_checks(device, queue, &mut checks);
        let ((fractal, julia, masses), (interior, method), (iters, auto, bla)) = saved;
        (self.fractal, self.julia_mode, self.masses) = (fractal, julia, masses);
        (self.coloring.interior, self.coloring.color_method) = (interior, method);
        (
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.render_cfg.use_bla,
        ) = (iters, auto, bla);
        checks
    }

    /// The export's frame of `vp` with `masses` (None: none), `iters` iterations: its pixels, its
    /// mode and whether it walked a BLA tree, or why not.
    fn optics_frame(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        vp: &Viewport,
        masses: Option<Masses>,
        iters: u32,
    ) -> Result<(Vec<f32>, u32, u32), String> {
        self.masses = masses;
        self.render_cfg.max_iter = iters;
        let mut r = Box::new(self.lanes_request_for(vp, false, None));
        (r.width, r.height, r.ss) = (vp.width_px as u32, vp.height_px as u32, 1);
        r.count_base = fractadyne_gpu::CountBase::Fixed(0);
        let (mode, bla) = (r.mode, r.bla_on);
        fractadyne_gpu::render_lanes(device, queue, &r, crate::tunables::CORRECT_WORK_BUDGET)
            .map(|o| (o.pixels, mode, bla))
            .map_err(|e| e.to_string())
    }

    /// 1: deep pixels against their own orbits at high precision.
    fn optics_truth_checks(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        checks: &mut Vec<SelfCheck>,
    ) {
        for (label, (cx, cy), log2mag, mode, optics) in [
            (
                "df32 1e10x, four one-way elements",
                H_CENTER,
                33.219_280_948_873_62,
                0u32,
                four(),
            ),
            (
                "df32 1e10x, a parabola bouncing at 1",
                K_CENTER,
                33.219_280_948_873_62,
                0,
                one(PARA, Side::Both, 1.0),
            ),
            (
                "floatexp 1e30x, a line mirror back only",
                G_CENTER,
                99.657_842_846_620_87,
                2,
                one(LINE, Side::Back, 0.0),
            ),
            (
                "floatexp 1e30x, four one-way elements",
                H_CENTER,
                99.657_842_846_620_87,
                2,
                four(),
            ),
        ] {
            let mut vp = Viewport::new(f64::from(W), f64::from(H));
            let c = |v: &str| fractadyne_core::parse_bf_prec(v, 320).expect("a coordinate");
            vp.set_center_log2mag(c(cx), c(cy), log2mag);
            let samples = truths(&vp, &optics, ITERS, G);
            let with =
                self.optics_frame(device, queue, &vp, Some(on_masses(optics.clone())), ITERS);
            let without = self.optics_frame(device, queue, &vp, None, ITERS);
            let steady_escaped: std::collections::BTreeSet<u32> =
                samples.iter().filter(|s| s.2).filter_map(|s| s.1).collect();
            let (pass, result) = match (&with, &without) {
                (Ok((px, m, bla)), Ok((plain, _, _))) => {
                    let (steady, ok, off) = judge(px, W, &samples);
                    let (_, plain_ok, _) = judge(plain, W, &samples);
                    (
                        steady >= 10
                            && ok == steady
                            && steady_escaped.len() >= 8
                            && *m == mode
                            && *bla == 0
                            && plain_ok < steady,
                        format!(
                            "{ok} of {steady} steady pixels right (offset {off:.2}), {} distinct steady counts, mode {m} (want {mode}), BLA {bla}; without the elements {plain_ok} right",
                            steady_escaped.len()
                        ),
                    )
                }
                (Err(e), _) | (_, Err(e)) => (false, format!("a render failed: {e}")),
            };
            checks.push(SelfCheck {
                category: "consistency",
                name: format!("deep pixels with mirrors and lenses are their own orbits ({label})"),
                params: format!(
                    "design/optics.md §19: {W}x{H}, {ITERS} iterations, a {G}x{G} grid against Optics::escape_hp at {} bits; steady = the count stays put with the pixel moved 0.001 px four ways",
                    160 + log2mag as usize
                ),
                result,
                threshold: "every steady pixel right, 10 or more steady, 8 or more distinct steady counts, the mode named, no BLA tree; without the elements some wrong",
                pass,
            });
        }
    }

    /// 4: an export that runs whole climbs to the counts it needs.
    fn optics_climb_checks(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        checks: &mut Vec<SelfCheck>,
    ) {
        use std::sync::atomic::{AtomicBool, AtomicU32};
        const OPEN: u32 = 60;
        const TILE: u32 = 16;
        let (w, h) = (W / 2, H / 2);
        let mut vp = Viewport::new(f64::from(w), f64::from(h));
        let c = |v: &str| fractadyne_core::parse_bf_prec(v, 320).expect("a coordinate");
        vp.set_center_log2mag(c(K_CENTER.0), c(K_CENTER.1), 33.219_280_948_873_62);
        self.masses = Some(on_masses(one(PARA, Side::Both, 1.0)));
        self.coloring.color_method = crate::ColorMethod::Stripe;
        let mut request = |iters: u32| {
            self.render_cfg.max_iter = iters;
            let mut r = Box::new(self.current_export_request_for(&vp, false));
            (r.width, r.height, r.ss, r.tile_px_max) = (w, h, 1, Some(TILE));
            r
        };
        let (asked, much, few) = (request(ITERS), request(100_000), request(OPEN));
        let export = |r: &fractadyne_gpu::ExportRequest| fractadyne_gpu::render_export(device, queue, r, &AtomicU32::new(0), &AtomicBool::new(false));
        let (whole, short) = (export(&asked), export(&few));
        let climbed = fractadyne_gpu::render_export_climbing(device, queue, &asked, OPEN);
        let far = export(&much);
        let (pass, result) = match (&whole, &short, &climbed, &far) {
            (Ok(whole), Ok(short), Ok(climbed), Ok(far)) => {
                let differ = |r: &fractadyne_gpu::ExportResult| {
                    r.pixels.chunks_exact(4).zip(whole.pixels.chunks_exact(4)).filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.to_bits() != y.to_bits())).count()
                };
                let left = |r: &fractadyne_gpu::ExportResult| r.counters[fractadyne_gpu::CTR_MAXITER];
                let (at_open, by_climb, at_much) = (differ(short), differ(climbed), differ(far));
                (
                    at_open > 100
                        && by_climb == 0
                        // A point the whole count left, and the eight around it: the color pass reads them.
                        && at_much as u64 <= 9 * left(whole)
                        && left(whole) < 20
                        && left(far) == 0
                        && whole.chunk_passes == 0
                        && [whole, climbed, far].iter().all(|r| r.tiles_total == w.div_ceil(TILE) * h.div_ceil(TILE)),
                    format!(
                        "{at_open} pixels wrong at {OPEN} iterations, {by_climb} after climbing from there, {at_much} at 100,000 ({} left at {ITERS}, {} at 100,000); {} chunk passes, longest pass {:.0} ms",
                        left(whole), left(far), whole.chunk_passes, climbed.max_dispatch_ms.max(far.max_dispatch_ms)
                    ),
                )
            }
            _ => {
                let e = [whole.err(), short.err(), climbed.err(), far.err()].into_iter().flatten().next();
                (false, format!("a render failed: {}", e.map_or_else(String::new, |e| e.to_string())))
            }
        };
        checks.push(SelfCheck {
            category: "consistency",
            name: "an export with a mirror and stripes climbs to the iterations it needs".to_string(),
            params: format!("{w}x{h} at 1e10x, a parabola bouncing at 1, Stripe average, {TILE} px tiles: opened at {OPEN} of {ITERS} iterations, and at their own bound of 100,000, against {ITERS} in one pass"),
            result,
            threshold: "0 pixels differ after climbing, and at 100,000 only the points left at the whole count (under 20) and the pixels around them, none left there; over 100 differ at the opening count; one grid of tiles, no chunk passes",
            pass,
        });
    }

    /// 2: a live chunked walk with mirrors is its one pass, bit for bit.
    fn optics_walk_checks(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        checks: &mut Vec<SelfCheck>,
    ) {
        const LW: u32 = 192;
        const LH: u32 = 120;
        let cases = [
            (
                "df32 1e10x, four one-way elements",
                H_CENTER,
                33.219_280_948_873_62,
                0u32,
                on_masses(four()),
                320usize,
            ),
            (
                "floatexp 1e30x, a line mirror back only",
                G_CENTER,
                99.657_842_846_620_87,
                2,
                on_masses(one(LINE, Side::Back, 0.0)),
                320,
            ),
        ];
        for (label, (cx, cy), log2mag, mode, masses, bits) in cases {
            let optics = masses.optics().clone();
            // A fresh frame state, a cold reference cache and no build in flight, the session's put
            // back whole afterwards (the masses' walk check's way).
            let saved_vp = self.viewport.clone();
            let saved_masses = self.masses.replace(masses.clone());
            let saved_iter = self.render_cfg.max_iter;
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
            self.render_cfg.max_iter = ITERS;
            self.viewport.set_size(f64::from(LW), f64::from(LH));
            self.viewport.set_center_log2mag(
                fractadyne_core::parse_bf_prec(cx, bits).expect("a coordinate"),
                fractadyne_core::parse_bf_prec(cy, bits).expect("a coordinate"),
                log2mag,
            );
            let live = |app: &mut Self| {
                app.perf.frame_idx += 1;
                let center_bf = [app.viewport.center_x.clone(), app.viewport.center_y.clone()];
                let center = app.viewport.center_f64();
                let span = app.viewport.complex_span_fe();
                let mag = app.viewport.magnification();
                let l2 = app.viewport.log2_magnification();
                app.build_params(
                    center_bf,
                    center,
                    span,
                    mag,
                    l2,
                    app.fractal,
                    false,
                    ITERS,
                    false,
                    1,
                    [LW, LH],
                    0,
                    None,
                )
            };
            let mut warm = 0;
            while self.ref_cache[0].ref_pt.is_none() && warm < 400 {
                let _ = live(self);
                std::thread::sleep(std::time::Duration::from_millis(10));
                warm += 1;
            }
            let have_ref = self.ref_cache[0].ref_pt.is_some();
            let pr = live(self);
            let live_vp = self.viewport.clone();
            self.viewport = saved_vp;
            self.masses = saved_masses;
            self.render_cfg.max_iter = saved_iter;
            self.perf = saved_perf;
            self.ref_cache = saved_cache;
            self.recompute_rx = saved_rx;

            let mut base = pr.headless();
            base.tile = None;
            base.chunk_range = None;
            base.chunk_idx = 0;
            base.split = [1, 0];
            base.ss = 1;
            base.jitter = [0.0, 0.0];
            base.resolution = [LW, LH];
            // ⛔Iteration windows take no step cap. The live dispatch's (`step_cap`, from this frame's
            // price: with the elements up to 93 plain steps a step) would pause floatexp pixels short of
            // a window's end, and the next window, starting past them, leaves them as stale: every
            // pixel then read as inside. The live view's floatexp walk is step-bounded, never cut in
            // windows as well: that is the worker's walk below, which takes its own caps.
            let live_cap = base.step_cap;
            base.step_cap = 0;
            let max_iter = base.max_iter;
            let render = |passes: &[fractadyne_gpu::MandelbrotParams]| -> Result<fractadyne_gpu::GBuffer, String> {
                let mut t = fractadyne_gpu::LiveTwin::new(device, queue);
                for p in passes {
                    t.frame(device, queue, p).map_err(|e| e.to_string())?;
                }
                t.gbuffer(device, queue, base.view_id, true).map_err(|e| e.to_string())
            };
            let differ =
                |a: &fractadyne_gpu::GBuffer, b: &fractadyne_gpu::GBuffer| -> Option<usize> {
                    let n = |x: &[f32], y: &[f32]| {
                        x.iter()
                            .zip(y)
                            .filter(|(p, q)| p.to_bits() != q.to_bits())
                            .count()
                    };
                    ([a.width, a.height] == [b.width, b.height]
                        && a.iter.len() == b.iter.len()
                        && a.aux.len() == b.aux.len())
                    .then(|| n(&a.iter, &b.iter) + n(&a.aux, &b.aux))
                };
            let escaped =
                |g: &fractadyne_gpu::GBuffer| g.iter.chunks(4).filter(|t| t[0] >= 0.0).count();
            let one_pass = render(&[base.clone()]);
            // The windows end at the quintiles of the one pass's escape counts, then the rest of
            // the limit, then the walk's empty tail.
            let mut counts: Vec<f32> = one_pass
                .as_ref()
                .map(|g| {
                    g.iter
                        .chunks(4)
                        .map(|t| t[0])
                        .filter(|v| *v >= 0.0)
                        .collect()
                })
                .unwrap_or_default();
            counts.sort_by(f32::total_cmp);
            let mut cuts: Vec<u32> = (1..5)
                .filter_map(|k| counts.get(counts.len() * k / 5).map(|v| *v as u32))
                .filter(|&c| c > 0 && c < max_iter)
                .collect();
            cuts.dedup();
            cuts.push(max_iter);
            let step = cuts[0];
            let mut walk = Vec::new();
            let mut s0 = 0;
            for e in cuts {
                let mut p = base.clone();
                p.chunk_range = Some([s0, e]);
                p.chunk_idx = walk.len() as u32;
                walk.push(p);
                s0 = e;
            }
            let mut tail = base.clone();
            tail.chunk_range = Some([max_iter, max_iter]);
            tail.chunk_idx = walk.len() as u32;
            walk.push(tail);
            let walked = render(&walk);
            // And the worker's own walk (`LiveTwin::walk`), at a 1 ms pass target: many passes.
            let stepped = (|| {
                let mut lt = fractadyne_gpu::LiveTwin::new(device, queue);
                let mut pricer = fractadyne_gpu::WalkPricer::default().with_pass_ms(1.0);
                let stats = lt
                    .walk(device, queue, &base, &mut pricer, &|| false)
                    .map_err(|e| e.to_string())?;
                let g = lt
                    .gbuffer(device, queue, base.view_id, true)
                    .map_err(|e| e.to_string())?;
                Ok::<_, String>((g, stats))
            })();
            // The control: the same frame without the elements.
            let mut plain = base.clone();
            plain.masses = None;
            let without = render(&[plain]);
            let with_elements = base.masses.as_ref().is_some_and(|m| m.optics().active());
            // The live frame against each pixel's own orbit, as the export's frames are judged.
            let samples = truths(&live_vp, &optics, max_iter, G);
            let (t_steady, t_ok, t_off) = one_pass
                .as_ref()
                .map(|g| judge(&g.iter, LW, &samples))
                .unwrap_or((0, 0, 0.0));
            let t_counts: std::collections::BTreeSet<u32> =
                samples.iter().filter(|s| s.2).filter_map(|s| s.1).collect();
            let paused = |g: &fractadyne_gpu::GBuffer| {
                g.iter.chunks(4).filter(|t| t[0] > step as f32).count()
            };
            let (pass, result) = match (&one_pass, &walked, &stepped, &without) {
                (Ok(o), Ok(w), Ok((s, stats)), Ok(p)) => match (differ(o, w), differ(o, s), differ(o, p)) {
                    (Some(d), Some(ds), Some(dp)) => (
                        d == 0
                            && ds == 0
                            && stats.passes >= 3
                            && dp > 0
                            && have_ref
                            && base.mode == mode
                            && with_elements
                            && paused(w) > 0
                            && t_steady >= 10
                            && t_ok == t_steady
                            && t_counts.len() >= 8
                            && base.bla_on == 0,
                        format!(
                            "{d} of {} channels differ; {} of {} texels escaped, {} after the first window; mode {} (want {mode}){}; the worker's walk: {ds} differ, {} passes, longest {:.1} ms; without the elements {dp} channels differ; against their own orbits {t_ok} of {t_steady} steady pixels right (offset {t_off:.2}), {} distinct steady counts; the reference {} long, BLA {}, {} V samples; the live step cap {live_cap}",
                            o.iter.len() * 2,
                            escaped(o),
                            o.iter.len() / 4,
                            paused(w),
                            base.mode,
                            if with_elements { ", with the elements" } else { ", WITHOUT the elements" },
                            stats.passes,
                            stats.max_pass_ms,
                            t_counts.len(),
                            base.orbit_len,
                            base.bla_on,
                            base.masses_v.len(),
                        ),
                    ),
                    _ => (false, "sizes differ".into()),
                },
                (Err(e), _, _, _) | (_, Err(e), _, _) | (_, _, _, Err(e)) => (false, e.clone()),
                (_, _, Err(e), _) => (false, format!("the worker's walk: {e}")),
            };
            checks.push(SelfCheck {
                category: "Worker",
                name: format!("a live chunked walk with mirrors and lenses is its one pass, bit for bit ({label})"),
                params: format!(
                    "design/optics.md §19, {max_iter} iter, {LW}×{LH}, the app's params; walk {:?} + tail",
                    walk.iter().filter_map(|p| p.chunk_range).filter(|r| r[0] < r[1]).map(|r| r[1]).collect::<Vec<_>>()
                ),
                result: if have_ref { result } else { format!("{result}; the reference never arrived") },
                threshold: "0 channels differ (iter + aux planes) for the window walk and the worker's, the mode named, with the elements; a walk pauses pixels, the worker's in 3 passes or more; without them some differ; every steady pixel of 10 or more right against its own orbit, 8 or more distinct steady counts; no BLA tree",
                pass,
            });
        }
    }

    /// 3: direct mode against the f64 twin, every kind.
    fn optics_direct_checks(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        checks: &mut Vec<SelfCheck>,
    ) {
        const DW: u32 = 160;
        const DH: u32 = 100;
        const DITERS: u32 = 300;
        let mut vp = Viewport::new(f64::from(DW), f64::from(DH));
        let c = |v: &str| fractadyne_core::parse_bf_prec(v, 128).expect("a coordinate");
        vp.set_center_mag(c("-0.55"), c("0"), 0.9);
        let plain = self.optics_frame(device, queue, &vp, None, DITERS);
        for (label, optics) in [
            ("a line mirror", one(LINE, Side::Both, 0.0)),
            ("an arc", one(BOWL, Side::Both, 0.0)),
            ("a parabola", one(PARA, Side::Both, 0.0)),
            ("a lens", one(LENS, Side::Both, 0.0)),
            ("a line mirror, front only", one(LINE, Side::Front, 0.0)),
            ("a line mirror, back only", one(LINE, Side::Back, 0.0)),
            ("a parabola bouncing at 1", one(PARA, Side::Both, 1.0)),
        ] {
            // Every second pixel each way, its twin's count and whether it stays put moved
            // 0.001 px four ways.
            let samples: Vec<((u32, u32), Option<u32>, bool)> = (0..DH / 2)
                .flat_map(|j| (0..DW / 2).map(move |i| (2 * i, 2 * j)))
                .map(|(x, y)| {
                    let at = |dx: f64, dy: f64| {
                        twin(
                            &optics,
                            vp.complex_at_pixel_f64(
                                f64::from(x) + 0.5 + dx,
                                f64::from(y) + 0.5 + dy,
                            ),
                            DITERS,
                        )
                    };
                    let n = at(0.0, 0.0);
                    let steady = [(0.001, 0.0), (-0.001, 0.0), (0.0, 0.001), (0.0, -0.001)]
                        .iter()
                        .all(|&(dx, dy)| at(dx, dy) == n);
                    ((x, y), n, steady)
                })
                .collect();
            let with = self.optics_frame(device, queue, &vp, Some(on_masses(optics)), DITERS);
            let (pass, result) = match (&with, &plain) {
                (Ok((px, m, _)), Ok((pl, _, _))) => {
                    let (steady, ok, off) = judge(px, DW, &samples);
                    let (_, plain_ok, _) = judge(pl, DW, &samples);
                    (
                        steady >= 1000 && ok * 1000 >= steady * 998 && *m == 1 && plain_ok + 10 <= steady,
                        format!(
                            "{ok} of {steady} steady pixels right (offset {off:.2}), mode {m}; without the element {plain_ok} right"
                        ),
                    )
                }
                (Err(e), _) | (_, Err(e)) => (false, format!("a render failed: {e}")),
            };
            checks.push(SelfCheck {
                category: "consistency",
                name: format!("direct mode with mirrors and lenses is the f64 twin ({label})"),
                params: format!(
                    "design/optics.md §19: {DW}x{DH} at 0.9x about -0.55, {DITERS} iterations, every second pixel each way against Optics::hop in f64; steady = the count stays put moved 0.001 px four ways"
                ),
                result,
                threshold: "99.8% or more of 1000 or more steady pixels right, direct mode (1); without the element 10 or more wrong",
                pass,
            });
        }
    }
}

impl crate::FractadyneApp {
    // ---- mirrors and lenses (design/optics.md §19): `optics` ----
    pub(super) fn group_optics(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.optics_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
