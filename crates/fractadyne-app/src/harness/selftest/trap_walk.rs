//! The self-test `trap-walk` (2026-12-08): the live half of the trap windows. A live trap frame walks
//! in passes as a plain frame does (`MandelbrotParams::trap_walks`, the app's `walk_carries_stats`),
//! the trap's running values in the fourth state target, and its resolve writes the aux lane as the
//! single pass does. Before, such a frame drew each settle tile in one dispatch over every iteration,
//! one pixel's chain bounding it whatever the tile's area.
//!
//! Each frame is the app's own params (`build_params`, a star outline outside and its turned copy
//! inside), drawn by the live renderer three ways: a walk whose windows end inside the frame's
//! escapes, one window, and one pass. Windows never change a pixel, so the first two agree bit for bit
//! in every mode; mode 2's chunked and single-pass programs agree too, and modes 0 and 1's are
//! separately compiled programs that can round a pixel apart, so there those are counted. Last, the
//! live budget prices the trap (`ColoringConfig::trap_price_weight`): a frame without one at exactly a
//! plain step, a star outline above it, a 1000-segment ring above the star; and an outline keeps out of
//! the deep G-buffer bundle, which any other trap still rides in.

use super::trap_windows::{ring, star, view};
use super::SelfCheck;
use crate::{ColorMethod, FractalKind, InteriorMode, RenderMode, Stat, TrapPlace, TrapType};
use super::{push_check, Suite};

const LW: u32 = 192;
const LH: u32 = 120;

struct Frame {
    name: &'static str,
    re: &'static str,
    im: &'static str,
    mag: f64,
    iters: u32,
    /// The mode it must run in: 1 direct, 0 df32, 2 floatexp.
    mode: u32,
    /// Some of its texels are inside (none of corpus 07's at 21,000 iterations is).
    inside: bool,
}

/// Texels whose four channels are not the same bits.
fn texels_differ(a: &[f32], b: &[f32]) -> usize {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(x, y)| {
            x.iter()
                .zip(y.iter())
                .any(|(p, q)| p.to_bits() != q.to_bits())
        })
        .count()
}

/// Texels of two G-buffers that differ in any channel of either plane, but with `cycle` the inside's
/// final angle (aux w of a texel `a` counts as inside): in direct and df32 a chunk pass runs the
/// exact-repeat check with its schedule saved afresh each pass, so where the passes split decides
/// which point of the cycle an inside pixel stops on, and so its angle. Nothing that colors a trap
/// frame's inside reads it (an export's pictures agree whatever its windows, the `trap-windows` group).
fn gbuffers_differ(a: &fractadyne_gpu::GBuffer, b: &fractadyne_gpu::GBuffer, cycle: bool) -> usize {
    let n = a.iter.len().min(b.iter.len()) / 4;
    (0..n)
        .filter(|&k| {
            let inside = a.iter[4 * k] < 0.0;
            (0..4).any(|c| a.iter[4 * k + c].to_bits() != b.iter[4 * k + c].to_bits())
                || (0..4).any(|c| {
                    !(cycle && inside && c == 3)
                        && a.aux[4 * k + c].to_bits() != b.aux[4 * k + c].to_bits()
                })
        })
        .count()
}

/// Where two G-buffers differ, channel by channel, `[escaped, inside]` by the first's count: the
/// iteration plane's four channels, then the aux plane's.
fn channels_differ(a: &fractadyne_gpu::GBuffer, b: &fractadyne_gpu::GBuffer) -> String {
    let mut n = [[0usize; 2]; 8];
    for (k, (ti, ta)) in a
        .iter
        .chunks_exact(4)
        .zip(a.aux.chunks_exact(4))
        .enumerate()
    {
        let side = usize::from(ti[0] < 0.0);
        for c in 0..4 {
            if ti[c].to_bits() != b.iter[4 * k + c].to_bits() {
                n[c][side] += 1;
            }
            if ta[c].to_bits() != b.aux[4 * k + c].to_bits() {
                n[4 + c][side] += 1;
            }
        }
    }
    let f = |r: &[[usize; 2]]| {
        r.iter()
            .map(|[e, i]| format!("{e}/{i}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    format!("iter [{}] aux [{}]", f(&n[..4]), f(&n[4..]))
}

impl crate::FractadyneApp {
    /// The group's checks (see the module).
    pub(super) fn trap_walk_checks(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> Vec<SelfCheck> {
        let saved = (
            (
                self.fractal,
                self.julia_mode,
                self.coloring.color_method,
                self.coloring.interior,
            ),
            (
                self.coloring.trap_type,
                self.coloring.trap_place,
                self.coloring.trap_tail,
            ),
            (
                self.coloring.interior_trap,
                self.coloring.interior_trap_place,
                self.render_cfg.max_iter,
                self.render_cfg.auto_iter,
            ),
            (
                self.coloring.trap_outline.clone(),
                self.coloring.trap_outline_gpu.clone(),
                self.coloring.trap_outline_name.clone(),
            ),
            self.viewport.clone(),
        );
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.color_method = ColorMethod::OrbitTrap;
        self.coloring.trap_type = TrapType::Outline;
        self.coloring.trap_place = TrapPlace::DEFAULT;
        self.coloring.trap_tail = false;
        self.coloring.interior = Some(InteriorMode::Trap);
        self.coloring.interior_trap = Some(TrapType::Outline);
        self.coloring.interior_trap_place = TrapPlace {
            rotation: 45.0,
            size: 0.5,
            ..TrapPlace::DEFAULT
        };
        self.render_cfg.auto_iter = false;
        let mut checks = Vec::new();
        match star() {
            Some(o) => {
                self.coloring.set_outline(Some(o), "selftest star".into());
                checks.extend(self.trap_walk_frames(device, queue));
                checks.push(self.trap_walk_prices());
            }
            None => checks.push(SelfCheck {
                category: "IterChunk",
                name: "a live trap frame walks".into(),
                params: "a star outline".into(),
                result: "the star did not make an outline".into(),
                threshold: "an outline",
                pass: false,
            }),
        }
        let (
            (fractal, julia, method, interior),
            (ty, place, tail),
            (inside, inside_place, iters, auto),
            (o, og, on),
            vp,
        ) = saved;
        (self.fractal, self.julia_mode) = (fractal, julia);
        (self.coloring.color_method, self.coloring.interior) = (method, interior);
        (
            self.coloring.trap_type,
            self.coloring.trap_place,
            self.coloring.trap_tail,
        ) = (ty, place, tail);
        (
            self.coloring.interior_trap,
            self.coloring.interior_trap_place,
        ) = (inside, inside_place);
        (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (iters, auto);
        (
            self.coloring.trap_outline,
            self.coloring.trap_outline_gpu,
            self.coloring.trap_outline_name,
        ) = (o, og, on);
        self.viewport = vp;
        checks
    }

    /// Each frame's three drawings (see the module).
    fn trap_walk_frames(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> Vec<SelfCheck> {
        const SX: &str = "-0.743643887037151";
        const SY: &str = "0.131825904205330";
        const CRX: &str = crate::harness::corpus_view::CORPUS_07_RE;
        const CRY: &str = crate::harness::corpus_view::CORPUS_07_IM;
        // Corpus 07 at 1e30x twice: at 21,000 iterations every texel escapes (80% by 338), the BLA
        // skipping most of each orbit; at 330 a third of them run to the limit, so the inside's own trap
        // resumes from state in floatexp too.
        let frames = [
            Frame {
                name: "home",
                re: "-0.5",
                im: "0",
                mag: 1.0,
                iters: 3_000,
                mode: 1,
                inside: true,
            },
            Frame {
                name: "the seahorse valley at 2e4x",
                re: SX,
                im: SY,
                mag: 2.0e4,
                iters: 3_000,
                mode: 0,
                inside: true,
            },
            Frame {
                name: "corpus 07 at 1e30x",
                re: CRX,
                im: CRY,
                mag: 1.0e30,
                iters: 21_000,
                mode: 2,
                inside: false,
            },
            Frame {
                name: "corpus 07 at 1e30x, 330 iterations",
                re: CRX,
                im: CRY,
                mag: 1.0e30,
                iters: 330,
                mode: 2,
                inside: true,
            },
        ];
        let mut checks = Vec::new();
        for f in &frames {
            self.render_cfg.max_iter = f.iters;
            self.viewport = view(f.re, f.im, f.mag, LW, LH);
            // A fresh frame state, cold reference cache and no build in flight, as the `angle` group
            // builds its params; the session's are put back whole afterwards.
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
            let band = self.live_render_mode(FractalKind::Mandelbrot, false, f.mag);
            let walks = self.walk_carries_stats(FractalKind::Mandelbrot, false, band);
            let pw = self.trap_price(
                band,
                self.viewport.center_f64(),
                self.viewport.complex_span_fe(),
                false,
                f.iters,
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
                    FractalKind::Mandelbrot,
                    false,
                    f.iters,
                    false,
                    1,
                    [LW, LH],
                    0,
                    None,
                )
            };
            let mut warm = 0;
            while band != RenderMode::Direct && self.ref_cache[0].ref_pt.is_none() && warm < 400 {
                let _ = live(self);
                std::thread::sleep(std::time::Duration::from_millis(10));
                warm += 1;
            }
            let have_ref = band == RenderMode::Direct || self.ref_cache[0].ref_pt.is_some();
            let pr = live(self);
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
            // The windows below are whole windows: a settled mode-2 frame's step cap (`WALK_STEPS`)
            // belongs to the twin's own walk, the fourth drawing.
            base.step_cap = 0;
            base.chunk_walk = 0;
            let max_iter = base.max_iter;
            let render = |passes: &[fractadyne_gpu::MandelbrotParams]| -> Result<fractadyne_gpu::GBuffer, String> {
                let mut t = fractadyne_gpu::LiveTwin::new(device, queue);
                for p in passes {
                    t.frame(device, queue, p).map_err(|e| e.to_string())?;
                }
                t.gbuffer(device, queue, base.view_id, true).map_err(|e| e.to_string())
            };
            let walk_of = |cuts: &[u32]| {
                let mut walk = Vec::new();
                let mut s0 = 0;
                for &e in cuts {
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
                walk
            };
            let one = render(&[base.clone()]);
            // The walk's windows end inside this frame's escapes (the quintiles of the one pass's
            // counts), so pixels pause and resume from state; then the walk's empty tail.
            let mut counts: Vec<f32> = one
                .as_ref()
                .map(|g| {
                    g.iter
                        .chunks(4)
                        .map(|t| t[0])
                        .filter(|v| *v >= 0.0)
                        .collect()
                })
                .unwrap_or_default();
            counts.sort_by(|a, b| a.total_cmp(b));
            let mut cuts: Vec<u32> = (1..5)
                .filter_map(|k| counts.get(counts.len() * k / 5).map(|v| *v as u32))
                .filter(|&c| c > 0 && c < max_iter)
                .collect();
            cuts.dedup();
            cuts.push(max_iter);
            let first = cuts[0];
            let walked = render(&walk_of(&cuts));
            let whole = render(&walk_of(&[max_iter]));
            // ...and the twin's own walk, as the live view's settled walk runs it: windows priced for a
            // 1 ms pass in direct and df32, step-bounded passes in floatexp.
            let twin_walk = {
                let mut t = fractadyne_gpu::LiveTwin::new(device, queue);
                let mut pricer = fractadyne_gpu::WalkPricer::default().with_pass_ms(1.0);
                t.walk(device, queue, &base, &mut pricer, &|| false)
                    .map_err(|e| e.to_string())
                    .and_then(|s| {
                        t.gbuffer(device, queue, base.view_id, true)
                            .map(|g| (g, s.passes))
                            .map_err(|e| e.to_string())
                    })
            };
            let cycle = f.mode != 2;
            let (pass, result) = match (&one, &walked, &whole, &twin_walk) {
                (Ok(a), Ok(w), Ok(h), Ok((tw, tw_passes)))
                    if a.iter.len() == w.iter.len()
                        && w.iter.len() == h.iter.len()
                        && h.iter.len() == tw.iter.len()
                        && a.aux.len() == w.aux.len()
                        && w.aux.len() == h.aux.len()
                        && h.aux.len() == tw.aux.len()
                        && !a.aux.is_empty() =>
                {
                    let windows = gbuffers_differ(w, h, cycle);
                    let twin = gbuffers_differ(tw, h, cycle);
                    let single = texels_differ(&h.iter, &a.iter).max(texels_differ(&h.aux, &a.aux));
                    let all = w.iter.len() / 4;
                    // Texels that escaped after the first window, and the inside's: their trap came from
                    // a resumed state. The trap lane (aux z) holds a distance on every texel; a resolve
                    // that wrote none would leave AUX_NONE's 1e30 everywhere.
                    let paused = w.iter.chunks(4).filter(|t| t[0] > first as f32).count();
                    let inside = w.iter.chunks(4).filter(|t| t[0] < 0.0).count();
                    let none = w
                        .aux
                        .chunks(4)
                        .chain(tw.aux.chunks(4))
                        .filter(|x| x[2] >= 1.0e29)
                        .count();
                    let mut traps: Vec<u32> = w.aux.chunks(4).map(|x| x[2].to_bits()).collect();
                    traps.sort_unstable();
                    traps.dedup();
                    let quintiles = cuts
                        .iter()
                        .map(|c| c.to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let ok = have_ref
                        && base.mode == f.mode
                        && base.trap_walks()
                        && walks
                        && pw > 1.0
                        && cuts.len() >= 3
                        && paused > 0
                        && (inside > 0) == f.inside
                        && none == 0
                        && traps.len() > 100
                        && windows == 0
                        && twin == 0
                        && *tw_passes >= 3
                        && if f.mode == 2 {
                            single == 0
                        } else {
                            single * 1000 <= all
                        };
                    let none_of = |g: &fractadyne_gpu::GBuffer| {
                        g.aux.chunks(4).filter(|x| x[2] >= 1.0e29).count()
                    };
                    (
                        ok,
                        format!(
                            "mode {}; {} windows: {windows} texels differ from one window; the twin's walk, {tw_passes} passes: {twin}; \
                             one window against one pass: {single} of {all}; {paused} texels escaped after the first window, {inside} inside; \
                             {} distinct trap values, {none} without one (one window {}, one pass {}); the GPU walks it: {}, the app: {walks}; \
                             a step priced at {pw:.2} plain steps; escaped/inside differing by channel, walk vs one window: {}; \
                             twin vs one window: {}; one window vs one pass: {}; BLA {}, series skip {}; cuts at {quintiles}",
                            base.mode,
                            cuts.len(),
                            traps.len(),
                            none_of(h),
                            none_of(a),
                            base.trap_walks(),
                            channels_differ(w, h),
                            channels_differ(tw, h),
                            channels_differ(h, a),
                            base.bla_on,
                            base.sa_skip
                        ),
                    )
                }
                (Ok(_), Ok(_), Ok(_), Ok(_)) => (
                    false,
                    "the G-buffers differ in size, or carry no aux plane".into(),
                ),
                (Err(e), _, _, _) | (_, Err(e), _, _) | (_, _, Err(e), _) | (_, _, _, Err(e)) => {
                    (false, format!("render failed: {e}"))
                }
            };
            checks.push(SelfCheck {
                category: "IterChunk",
                name: format!("a live trap frame's walk is its one window's picture: {}", f.name),
                params: format!(
                    "{LW}x{LH}, {} iterations, a star outline outside and its turned copy inside, the app's params; a walk cut at the escapes' \
                     quintiles, the twin's walk at a 1 ms pass, one window, one pass",
                    f.iters
                ),
                result: if have_ref { result } else { format!("{result}; the reference never arrived") },
                threshold: "the GPU and the app walk it, priced above a plain step; resumed texels outside, and in where the frame has an inside; \
                            >100 trap values, none missing; \
                            0 texels differ from one window, for the cut walk and the twin's (at least 3 passes), but for the inside's final angle \
                            in modes 0 and 1; one window against one pass 0 in mode 2, at most 0.1% in modes 0 and 1 (separately compiled programs)",
                pass,
            });
        }
        checks
    }

    /// The live budget's price of a step, and the deep bundle (see the module). Priced along the home
    /// view's sample orbits (`sample_orbits`, 3,000 steps asked).
    fn trap_walk_prices(&mut self) -> SelfCheck {
        let modes = [
            RenderMode::Direct,
            RenderMode::Df32Pert,
            RenderMode::Floatexp,
        ];
        let home = view("-0.5", "0", 1.0, LW, LH);
        let (center, span) = (home.center_f64(), home.complex_span_fe());
        let price = |app: &Self| modes.map(|m| app.trap_price(m, center, span, false, 3_000));
        let star = price(self);
        // The stripe in floatexp rides with the trap in the bundle unless the trap is an outline (its
        // inside one color, which would otherwise carry the trap for itself).
        let interior = self.coloring.interior.take();
        self.coloring.color_method = ColorMethod::Stripe;
        let stripe_outline = self
            .coloring
            .orbit_stats(RenderMode::Floatexp)
            .has(Stat::Trap);
        let (ty, inside) = (self.coloring.trap_type, self.coloring.interior_trap);
        self.coloring.trap_type = TrapType::Circle;
        self.coloring.interior_trap = None;
        let stripe_circle = self
            .coloring
            .orbit_stats(RenderMode::Floatexp)
            .has(Stat::Trap);
        (self.coloring.trap_type, self.coloring.interior_trap) = (ty, inside);
        self.coloring.interior = interior;
        // Smooth with its inside one color: no trap anywhere.
        let interior = self.coloring.interior.take();
        self.coloring.color_method = ColorMethod::Smooth;
        let plain = price(self);
        self.coloring.interior = interior;
        self.coloring.color_method = ColorMethod::OrbitTrap;
        let trap_alone = self
            .coloring
            .orbit_stats(RenderMode::Floatexp)
            .accumulates_trap_alone();
        // The ring at the unit size, which orbits pass near, and at a hundred times it, where every orbit
        // stays at its center and every step reads its whole list.
        let ring = match ring() {
            Some(o) => {
                let keep = (
                    self.coloring.trap_outline.clone(),
                    self.coloring.trap_outline_gpu.clone(),
                    self.coloring.trap_outline_name.clone(),
                );
                let place = (self.coloring.trap_place, self.coloring.interior_trap_place);
                // Two traps reading their whole lists, in direct: the price where no orbit comes near.
                let whole = fractadyne_gpu::trap_step_weight_of(
                    RenderMode::Direct.to_u32(),
                    2.0 * fractadyne_gpu::trap_outline_steps(o.longest_cell() as f64),
                );
                self.coloring.set_outline(Some(o), "selftest ring".into());
                let unit = price(self);
                self.coloring.trap_place = TrapPlace {
                    size: 100.0,
                    ..TrapPlace::DEFAULT
                };
                self.coloring.interior_trap_place = TrapPlace {
                    size: 100.0,
                    rotation: 90.0,
                    ..TrapPlace::DEFAULT
                };
                let large = price(self);
                (self.coloring.trap_place, self.coloring.interior_trap_place) = place;
                (
                    self.coloring.trap_outline,
                    self.coloring.trap_outline_gpu,
                    self.coloring.trap_outline_name,
                ) = keep;
                Some((unit, large, whole))
            }
            None => None,
        };
        let pass = plain == [1.0; 3]
            && star.iter().all(|&w| w > 1.0)
            && ring.is_some_and(|(unit, large, whole)| {
                unit.iter().zip(large).all(|(&u, l)| u > 1.0 && l > u) && large[0] >= 0.9 * whole
            })
            && !stripe_outline
            && stripe_circle
            && trap_alone;
        let fmt =
            |p: &[f64; 3]| format!("direct {:.2}, df32 {:.2}, floatexp {:.2}", p[0], p[1], p[2]);
        SelfCheck {
            category: "IterChunk",
            name: "the live budget prices a trap's step, and an outline keeps out of the deep bundle".into(),
            params: "the home view's sample orbits; Smooth, a star outline, a 1000-segment ring at the unit size and at 100 (every orbit at \
                     its center), outside and inside; a stripe frame in floatexp with the star, then a circle"
                .into(),
            result: format!(
                "Smooth: {}; the star: {}; the ring: {}, at size 100: {}; the stripe carries the star: {stripe_outline}, the circle: \
                 {stripe_circle}; the deep trap frame accumulates the trap alone: {trap_alone}",
                fmt(&plain),
                fmt(&star),
                ring.as_ref().map_or("no outline".into(), |r| fmt(&r.0)),
                ring.as_ref().map_or("no outline".into(), |r| format!("{} (whole lists {:.2})", fmt(&r.1), r.2))
            ),
            threshold: "Smooth exactly 1 in every mode; the star above 1; the ring above 1, at size 100 above that, and in direct at least 90% \
                        of two whole lists' price; \
                        the bundle carries a circle and not an outline; the deep trap frame the trap alone",
            pass,
        }
    }
}

impl crate::FractadyneApp {
    // ---- a live trap frame's walk in passes, and its price: `trap_walk` ----
    pub(super) fn group_trap_walk(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.trap_walk_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
