//! The self-test `period-inside` (coloring plan D3): the inside colored by the period of the cycle
//! each orbit settles onto. For sampled inside pixels the GPU's period (the stripe's lane of an
//! interior pixel) and multiplier (log2 |λ|, the triangle's lane) against the CPU's, the same rule
//! in f64: the exact-repeat check (z saved at steps 1, 2, 4, ...; the first bit-for-bit match), then
//! the walk to the first step back within a relative tolerance, the multiplier summed on the way.
//! ⭐The bit-exact length is often a multiple of the period (the prototype: 50 to 75% of the pixels),
//! so agreeing with the CPU's REDUCED period is what shows the walk ran. On the direct path (the
//! Mandelbrot set, Multibrot 3) and the df32 one (a period-159 minibrot at 3e6x). The inside's distance
//! (coloring plan G1), which the same walk computes, against `fractadyne_core::cycle::interior_distance`
//! on the same views. Then: a frame in iteration windows carries the period, and the distance, as its
//! single pass does; the Inside list says a switch to
//! the period calculates, and the lanes say why; the trap's shading reads the trap the trap inside
//! measures.

use super::SelfCheck;
use fractadyne_core::Viewport;
use super::{push_check, Suite};

/// The square frames' side.
const N: u32 = 160;

/// The CPU's period at `c` for `z^d + c`, as the shader finds it, with log2 |λ| over it; `None` for
/// an orbit that escapes or does not repeat within `max_iter`.
fn cpu_period(c: (f64, f64), d: u32, max_iter: u32) -> Option<(u32, f64)> {
    let step = |(x, y): (f64, f64)| -> (f64, f64) {
        let (mut px, mut py) = (x, y);
        for _ in 1..d {
            (px, py) = (px * x - py * y, px * y + py * x);
        }
        (px + c.0, py + c.1)
    };
    let (mut z, mut saved) = ((0.0f64, 0.0f64), (0.0f64, 0.0f64));
    let (mut k, mut at) = (0u32, 1u32);
    for n in 0..max_iter {
        z = step(z);
        let m2 = z.0 * z.0 + z.1 * z.1;
        if m2 > 1.0e20 {
            return None;
        }
        k += 1;
        if z == saved {
            let raw = k - at / 2;
            // The walk: the first step back within a relative 1e-8 where the cycle attracts (|λ| < 1
            // over it: a satellite's orbit shadows its parent's repelling cycle) (the GPU's df32 uses 1e-4; the
            // rounding wobble is a few ulps either way), log2 |d w^(d-1)| summed on the way.
            let tol2 = 1.0e-16 * m2.max(1.0e-12);
            let (mut w, mut lg) = (z, 0.0f64);
            for j in 1..=raw.min(max_iter - n - 1) {
                lg += f64::from(d).log2()
                    + f64::from(d - 1) * 0.5 * (w.0 * w.0 + w.1 * w.1).max(1.0e-300).log2();
                w = step(w);
                let (dx, dy) = (w.0 - z.0, w.1 - z.1);
                if lg < 0.0 && dx * dx + dy * dy <= tol2 {
                    return Some((j, lg));
                }
            }
            return None;
        }
        if k == at {
            saved = z;
            at *= 2;
        }
    }
    None
}

/// The count lane and the aux lanes of `vp`'s parameter plane.
#[inline(never)]
fn lanes(
    app: &mut crate::FractadyneApp,
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
    vp: &Viewport,
) -> Option<(Vec<f32>, Vec<f32>)> {
    let mut r = Box::new(app.lanes_request_for(vp, false, None));
    (r.width, r.height, r.ss) = (N, N, 1);
    let out = fractadyne_gpu::render_lanes(device, queue, &r, crate::tunables::CORRECT_WORK_BUDGET).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_lanes")).ok()?;
    Some((out.pixels, out.aux))
}

fn view(re: &str, im: &str, mag: f64) -> Viewport {
    let mut vp = Viewport::new(f64::from(N), f64::from(N));
    let at = |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the view's coordinate");
    vp.set_center_mag(at(re), at(im), mag);
    vp
}

/// Texels whose four channels differ in any bit.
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

impl crate::FractadyneApp {
    /// The group's checks (see the module).
    pub(super) fn period_inside_checks(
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
            (self.coloring.period_shade, self.coloring.period_strength),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter),
        );
        self.julia_mode = false;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.interior = Some(crate::InteriorMode::Period);
        self.coloring.period_shade = fractadyne_core::coloring::PeriodShade::Multiplier;
        let mut checks = Vec::new();
        // (name, fractal, degree, center, magnification, iterations): direct below 1e4x, df32 above.
        let cases = [
            (
                "the Mandelbrot set, direct",
                crate::FractalKind::Mandelbrot,
                2,
                ("-0.75", "0"),
                1.0,
                3_000,
            ),
            (
                "Multibrot 3, direct",
                crate::FractalKind::Multibrot3,
                3,
                ("0", "0"),
                0.8,
                3_000,
            ),
            (
                "a period-159 minibrot at 3e6x, df32",
                crate::FractalKind::Mandelbrot,
                2,
                ("-0.74606136053292837", "0.13373885409252123"),
                3.0e6,
                40_000,
            ),
        ];
        for (name, fractal, d, (re, im), mag, iters) in cases {
            self.fractal = fractal;
            (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (iters, false);
            let vp = view(re, im, mag);
            let got = lanes(self, device, queue, &vp);
            let (mut inside, mut read, mut period_off, mut lam_off, mut gpu_only, mut cpu_only) =
                (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
            let mut periods = std::collections::BTreeMap::<u32, usize>::new();
            let mut gpu_periods = std::collections::BTreeMap::<u32, usize>::new();
            let mut odd = Vec::new();
            if let Some((px, aux)) = got.as_ref().filter(|(p, a)| a.len() == p.len()) {
                for y in 0..N as usize {
                    for x in 0..N as usize {
                        let i = (y * N as usize + x) * 4;
                        if px[i] >= 0.0 {
                            continue; // escaped
                        }
                        inside += 1;
                        let (gp, glg) = (aux[i], aux[i + 1]);
                        let cpu = cpu_period(
                            vp.complex_at_pixel_f64(x as f64 + 0.5, y as f64 + 0.5),
                            d,
                            iters,
                        );
                        match (gp >= 0.5, cpu) {
                            (true, Some((p, lg))) => {
                                read += 1;
                                *periods.entry(p).or_default() += 1;
                                *gpu_periods.entry(gp.round() as u32).or_default() += 1;
                                period_off += (gp.round() as u32 != p) as usize;
                                if gp.round() as u32 != p && odd.len() < 8 {
                                    odd.push((gp.round() as u32, p, glg, lg as f32));
                                }
                                let lam = |l: f64| l.min(0.0).exp2();
                                lam_off += ((lam(f64::from(glg)) - lam(lg)).abs() > 0.01) as usize;
                            }
                            (true, None) => gpu_only += 1,
                            (false, Some(_)) => cpu_only += 1,
                            (false, None) => {}
                        }
                    }
                }
            }
            checks.push(SelfCheck {
                category: "consistency",
                name: format!("the inside's period and multiplier are the CPU's ({name})"),
                params: format!("{N}x{N} at {mag}x, {iters} iterations, every pixel inside; the CPU in f64 with the same rule"),
                result: format!(
                    "{inside} inside; (read in both, period off, |λ| off by 0.01, only the GPU found one, only the CPU): {:?}; periods {periods:?}, the GPU's {gpu_periods:?}; \
                     the first off (GPU, CPU, their log2 |λ|): {odd:?}",
                    (read, period_off, lam_off, gpu_only, cpu_only)
                ),
                threshold: "at least 200 read in both; at most 1% with another period and 2% another |λ|; at most 30% of the inside found by one alone (the rim, where f64 and df32 repeat at different steps)",
                pass: read >= 200 && period_off * 100 <= read && lam_off * 50 <= read && (gpu_only + cpu_only) * 100 <= inside * 30,
            });
        }
        // The inside's distance (coloring plan G1, §13) against the CPU's, `fractadyne_core::cycle::
        // interior_distance` on the cycle the CPU finds in f64: log2 of it in texels, which the walk
        // leaves in the triangle's lane where it leaves log2 |λ| for the period.
        self.coloring.interior = Some(crate::InteriorMode::Distance);
        for (name, fractal, d, (re, im), mag, iters) in cases {
            self.fractal = fractal;
            (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (iters, false);
            let vp = view(re, im, mag);
            let texel = {
                let (a, b) = (
                    vp.complex_at_pixel_f64(0.5, 0.5),
                    vp.complex_at_pixel_f64(1.5, 0.5),
                );
                (b.0 - a.0).hypot(b.1 - a.1)
            };
            let got = lanes(self, device, queue, &vp);
            let (mut inside, mut read, mut off, mut gpu_only, mut cpu_only, mut worst) =
                (0usize, 0usize, 0usize, 0usize, 0usize, 0.0f64);
            if let Some((px, aux)) = got.as_ref().filter(|(p, a)| a.len() == p.len()) {
                for y in 0..N as usize {
                    for x in 0..N as usize {
                        let i = (y * N as usize + x) * 4;
                        if px[i] >= 0.0 {
                            continue; // escaped
                        }
                        inside += 1;
                        let c = vp.complex_at_pixel_f64(x as f64 + 0.5, y as f64 + 0.5);
                        let gpu =
                            (aux[i] >= 0.5 && aux[i + 1] < 1.0e29).then(|| f64::from(aux[i + 1]));
                        let cpu = fractadyne_core::cycle::attracting_cycle(
                            [c.0, c.1],
                            d,
                            iters,
                            fractadyne_core::cycle::MAX_PERIOD,
                        )
                        .and_then(|cy| fractadyne_core::cycle::interior_distance(&cy, d))
                        .map(|dist| (dist / texel).log2());
                        match (gpu, cpu) {
                            (Some(g), Some(c)) => {
                                read += 1;
                                let e = (g - c).abs();
                                worst = worst.max(e);
                                off += (e > 0.01) as usize;
                            }
                            (Some(_), None) => gpu_only += 1,
                            (None, Some(_)) => cpu_only += 1,
                            (None, None) => {}
                        }
                    }
                }
            }
            checks.push(SelfCheck {
                category: "consistency",
                name: format!("the inside's distance is the CPU's ({name})"),
                params: format!("{N}x{N} at {mag}x, {iters} iterations, every pixel inside; the CPU in f64: the cycle it finds, then the same derivatives"),
                result: format!(
                    "{inside} inside; (read in both, log2 off by 0.01, only the GPU, only the CPU): {:?}; the worst log2 apart {worst:.4}",
                    (read, off, gpu_only, cpu_only)
                ),
                threshold: "at least 200 read in both; at most 2% further apart than 0.01 in log2 (0.7%); at most 30% of the inside found by one alone (the rim, where the walk finds no return)",
                pass: read >= 200 && off * 50 <= read && (gpu_only + cpu_only) * 100 <= inside * 30,
            });
        }
        // A frame in iteration windows (small passes, as a long export runs) carries the period as
        // its single pass does: the same picture, every tile chunked. The control: the same frame
        // with a solid inside differs, so the period is in the picture. And so does the distance (G1),
        // which the same walk hands over.
        for (what, chosen, (name, fractal, (re, im), mag, iters)) in [
            (
                "period",
                crate::InteriorMode::Period,
                (
                    "direct",
                    crate::FractalKind::Mandelbrot,
                    ("-0.75", "0"),
                    1.0,
                    3_000,
                ),
            ),
            (
                "period",
                crate::InteriorMode::Period,
                (
                    "df32",
                    crate::FractalKind::Mandelbrot,
                    ("-0.74606136053292837", "0.13373885409252123"),
                    3.0e6,
                    40_000,
                ),
            ),
            (
                "distance",
                crate::InteriorMode::Distance,
                (
                    "direct",
                    crate::FractalKind::Mandelbrot,
                    ("-0.75", "0"),
                    1.0,
                    3_000,
                ),
            ),
            (
                "distance",
                crate::InteriorMode::Distance,
                (
                    "df32",
                    crate::FractalKind::Mandelbrot,
                    ("-0.74606136053292837", "0.13373885409252123"),
                    3.0e6,
                    40_000,
                ),
            ),
        ] {
            self.fractal = fractal;
            (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (iters, false);
            let vp = view(re, im, mag);
            self.coloring.interior = Some(chosen);
            let mut req = self.current_export_request_for(&vp, false);
            (req.width, req.height, req.ss) = (N, N, 1);
            req.aa_palette = fractadyne_gpu::PaletteAa::Off;
            let mut small = req.clone();
            small.pass_ms = Some(1.0);
            self.coloring.interior = Some(crate::InteriorMode::Solid);
            let mut solid = self.current_export_request_for(&vp, false);
            (solid.width, solid.height, solid.ss) = (N, N, 1);
            solid.aa_palette = fractadyne_gpu::PaletteAa::Off;
            self.coloring.interior = Some(chosen);
            use std::sync::atomic::{AtomicBool, AtomicU32};
            let (progress, cancel) = (AtomicU32::new(0), AtomicBool::new(false));
            let chunked =
                fractadyne_gpu::render_export(device, queue, &small, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok();
            let single =
                fractadyne_gpu::render_export_unchunked(device, queue, &req, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export_unchunked")).ok();
            let plain =
                fractadyne_gpu::render_export_unchunked(device, queue, &solid, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export_unchunked")).ok();
            let (pass, result) = match (&chunked, &single, &plain) {
                (Some(c), Some(s), Some(p)) => {
                    let all = s.pixels.len() / 4;
                    let differ = texels_differ(&c.pixels, &s.pixels);
                    let control = texels_differ(&s.pixels, &p.pixels);
                    let whole = c.tiles_total > 0
                        && c.tiles_chunked == c.tiles_total
                        && s.tiles_chunked == 0;
                    (
                        whole && differ * 1000 <= all && control * 100 >= all,
                        format!(
                            "{} of {} tiles chunked in {} passes; {differ} of {all} texels differ from the single pass; the control (a solid inside) differs in {control}",
                            c.tiles_chunked, c.tiles_total, c.chunk_passes
                        ),
                    )
                }
                _ => (false, "a render failed".to_string()),
            };
            checks.push(SelfCheck {
                category: "consistency",
                name: format!("a frame in iteration windows carries the {what} as its single pass does ({name})"),
                params: format!("{N}x{N} at {mag}x, {iters} iterations, 1 ms passes against one pass a tile, point sampled"),
                result,
                threshold: "every tile chunked, the single pass none; at most 0.1% of texels differ; the control at least 1% (a deep view is a few percent inside)",
                pass,
            });
        }
        // A trap's tail left on from an Orbit trap drawing changes nothing where no trap is drawn: the
        // shader never sees it (`trap_tail_row`). The export chose its passes by the setting alone,
        // though, and took the plain windows, which keep no repeat check, so the walk never ran and
        // the inside came out black (main 8485, 2026-12-12; the round trip's distance drawings caught
        // it). The control: a solid inside.
        self.fractal = crate::FractalKind::Mandelbrot;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (3_000, false);
        let vp = view("-0.75", "0", 1.0);
        let was_tail = (self.coloring.trap_tail, self.coloring.trap_tail_len);
        for chosen in [crate::InteriorMode::Period, crate::InteriorMode::Distance] {
            use std::sync::atomic::{AtomicBool, AtomicU32};
            let (progress, cancel) = (AtomicU32::new(0), AtomicBool::new(false));
            let mut shots = Vec::new();
            for (interior, tail) in [
                (chosen, false),
                (chosen, true),
                (crate::InteriorMode::Solid, false),
            ] {
                self.coloring.interior = Some(interior);
                (self.coloring.trap_tail, self.coloring.trap_tail_len) = (tail, 64);
                let mut req = self.current_export_request_for(&vp, false);
                (req.width, req.height, req.ss) = (N, N, 1);
                req.aa_palette = fractadyne_gpu::PaletteAa::Off;
                req.pass_ms = Some(1.0);
                shots.push(
                    fractadyne_gpu::render_export(device, queue, &req, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok(),
                );
            }
            let (pass, result) = match (&shots[0], &shots[1], &shots[2]) {
                (Some(off), Some(on), Some(solid)) => {
                    let all = off.pixels.len() / 4;
                    let differ = texels_differ(&off.pixels, &on.pixels);
                    let control = texels_differ(&off.pixels, &solid.pixels);
                    (
                        differ == 0 && control * 100 >= all,
                        format!("{differ} of {all} texels differ with the tail on; the control (a solid inside) differs in {control}"),
                    )
                }
                _ => (false, "a render failed".to_string()),
            };
            checks.push(SelfCheck {
                category: "consistency",
                name: format!("a trap's tail left on changes nothing in a frame that draws no trap ({} inside)", chosen.key()),
                params: format!("the overview, {N}x{N} at 1x, 3000 iterations, the tail at 64, 1 ms passes, point sampled"),
                result,
                threshold: "no texel differs; the control at least 1%",
                pass,
            });
        }
        (self.coloring.trap_tail, self.coloring.trap_tail_len) = was_tail;
        // The Inside list says a switch to the period calculates, and the lanes say why: an interior
        // pixel's stripe lane holds its period only with the period chosen.
        use crate::ui::method_list::SwitchCost;
        self.fractal = crate::FractalKind::Mandelbrot;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (3_000, false);
        let vp = view("-0.75", "0", 1.0);
        self.coloring.interior = Some(crate::InteriorMode::Solid);
        let to_period = self.inside_switch_cost(crate::InteriorMode::Period);
        let solid = lanes(self, device, queue, &vp);
        self.coloring.interior = Some(crate::InteriorMode::Period);
        let to_solid = self.inside_switch_cost(crate::InteriorMode::Solid);
        let period = lanes(self, device, queue, &vp);
        let (mut inside, mut differ) = (0usize, 0usize);
        // A solid inside reads no aux plane (nothing writes one): its stripe lane is "no period".
        let with_aux = |l: &Option<(Vec<f32>, Vec<f32>)>| {
            l.as_ref().filter(|(p, a)| a.len() == p.len()).is_some()
        };
        if let (Some((px, a)), Some((_, b))) =
            (&solid, period.as_ref().filter(|_| with_aux(&period)))
        {
            for i in (0..px.len()).step_by(4) {
                if px[i] < 0.0 {
                    inside += 1;
                    differ += (a.get(i).copied().unwrap_or(0.0) != b[i]) as usize;
                }
            }
        }
        checks.push(SelfCheck {
            category: "consistency",
            name: "switching between a solid inside and the period calculates, as the Inside list says".into(),
            params: format!("the overview, {N}x{N} at 1x, 3000 iterations"),
            result: format!("the list: solid to period {to_period:?}, period to solid {to_solid:?}; {differ} of {inside} interior pixels' stripe lanes differ"),
            threshold: "both Recalculates; at least 1000 inside, 90% of them differing",
            pass: to_period == SwitchCost::Recalculates && to_solid == SwitchCost::Recalculates && inside >= 1000 && differ * 10 >= inside * 9,
        });
        // The trap's shading reads the trap the trap inside measures (its lane, the same values), and
        // keeps the periods the multiplier's shading has.
        self.coloring.interior = Some(crate::InteriorMode::Trap);
        let trap = lanes(self, device, queue, &vp);
        self.coloring.interior = Some(crate::InteriorMode::Period);
        self.coloring.period_shade = fractadyne_core::coloring::PeriodShade::Trap;
        let by_trap = lanes(self, device, queue, &vp);
        let (mut inside, mut trap_same, mut period_same) = (0usize, 0usize, 0usize);
        if let (Some((px, t)), Some((_, b)), Some((_, p))) = (
            trap.as_ref().filter(|_| with_aux(&trap)),
            by_trap.as_ref().filter(|_| with_aux(&by_trap)),
            period.as_ref().filter(|_| with_aux(&period)),
        ) {
            for i in (0..px.len()).step_by(4) {
                if px[i] < 0.0 {
                    inside += 1;
                    trap_same += (t[i + 2].to_bits() == b[i + 2].to_bits()) as usize;
                    period_same += (p[i].to_bits() == b[i].to_bits()
                        && p[i + 1].to_bits() == b[i + 1].to_bits())
                        as usize;
                }
            }
        }
        checks.push(SelfCheck {
            category: "consistency",
            name: "the period's trap shading reads the trap inside's trap and keeps the periods".into(),
            params: format!("the overview, {N}x{N} at 1x, 3000 iterations, the default point trap"),
            result: format!("{inside} inside; the trap lane as the trap inside's in {trap_same}, the period and multiplier as the multiplier shading's in {period_same}"),
            threshold: "at least 1000 inside, every one the same in both",
            pass: inside >= 1000 && trap_same == inside && period_same == inside,
        });
        (
            (
                self.fractal,
                self.julia_mode,
                self.coloring.color_method,
                self.coloring.interior,
            ),
            (self.coloring.period_shade, self.coloring.period_strength),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter),
        ) = saved;
        checks
    }
}

impl crate::FractadyneApp {
    // ---- the inside by its period (coloring plan D3): `period-inside` ----
    pub(super) fn group_period_inside(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.period_inside_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
