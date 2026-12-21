//! The self-test `settled-basins` (design/custom-formulas.md §12): a custom formula whose own test stops
//! orbits that settle. Its settled pixels are inside, with their lanes as the shader writes them (the
//! basin's key in the stripe's, log2 of the distance in texels in the triangle's, the count in the
//! trap's), against the CPU twin along each pixel's own orbit in f64 (`ir::settle_f64` and
//! `ir::deriv::settled_lanes`, with the shader's rules: the settle test, the kept step `SETTLE_RES`).
//! Newton's method for z³ = 1 in its own plane (Inside ▸ Distance), Nova's parameter plane (Basin) and
//! Magnet I's (Distance, where orbits also escape), and the same frames with a solid inside.

use super::SelfCheck;
use fractadyne_core::ir;
use fractadyne_core::Viewport;
use super::{push_check, Suite};

/// The frames' size.
const N: u32 = 96;

fn view(re: f64, im: f64, mag: f64) -> Viewport {
    let mut vp = Viewport::new(f64::from(N), f64::from(N));
    let at = |v: f64| {
        fractadyne_core::parse_bf_prec(&v.to_string(), 128).expect("the view's coordinate")
    };
    vp.set_center_mag(at(re), at(im), mag);
    vp
}

/// (name, source, the Julia constant of a Julia view, center, magnification, iterations, inside)
type Case = (
    &'static str,
    &'static str,
    Option<(f64, f64)>,
    (f64, f64),
    f64,
    u32,
    crate::InteriorMode,
);

/// A sorted list's `q` quantile.
fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    sorted[((sorted.len() - 1) as f64 * q).round() as usize]
}

impl crate::FractadyneApp {
    pub(super) fn settled_basins_checks(
        &mut self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> Vec<SelfCheck> {
        use crate::InteriorMode;
        let saved = (
            (
                self.fractal,
                self.custom.clone(),
                self.julia_mode,
                self.julia_c,
            ),
            (self.coloring.interior, self.coloring.color_method),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter),
        );
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.render_cfg.auto_iter = false;
        let mut checks = Vec::new();
        let cases: [Case; 3] = [
            (
                "Newton's basins for z³ = 1, Distance",
                "w = z\nz = z - (z^3 - 1)/(3*z^2)\n|z - w| > 0.000000001",
                Some((0.0, 0.0)),
                (0.0, 0.0),
                0.8,
                100,
                InteriorMode::Distance,
            ),
            (
                "Nova's parameter plane, Basin",
                "z = 1:\nw = z\nz = z - (z^3 - 1)/(3*z^2) + c\n|z - w| > 0.000000001",
                None,
                (-0.5, 0.0),
                3.0,
                300,
                InteriorMode::Basin,
            ),
            (
                "Magnet I, Distance",
                "z = sqr((z^2 + c - 1)/(2*z + c - 2))\n|z| <= 100 && |z - 1| > 0.000001",
                None,
                (1.3, 0.0),
                0.9,
                300,
                InteriorMode::Distance,
            ),
        ];
        for (name, src, julia, (re, im), mag, iters, inside) in cases {
            let applied = crate::custom_formula::CustomFormula::compile(src, &[])
                .map(|c| self.apply_custom_formula(c));
            let formula = ir::parse::parse(src).ok();
            let derived = formula
                .as_ref()
                .and_then(|f| ir::deriv::with_derivative(f, julia.is_some()).ok());
            self.julia_mode = julia.is_some();
            if let Some(jc) = julia {
                self.julia_c = jc;
            }
            (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (iters, false);
            let vp = view(re, im, mag);
            let texel = {
                let (a, b) = (
                    vp.complex_at_pixel_f64(0.5, 0.5),
                    vp.complex_at_pixel_f64(1.5, 0.5),
                );
                (b.0 - a.0).hypot(b.1 - a.1)
            };
            let lanes = |app: &mut Self, mode: InteriorMode| {
                app.coloring.interior = Some(mode);
                let mut r = Box::new(app.lanes_request_for(&vp, julia.is_some(), None));
                (r.width, r.height, r.ss) = (N, N, 1);
                fractadyne_gpu::render_lanes(
                    device,
                    queue,
                    &r,
                    crate::tunables::CORRECT_WORK_BUDGET,
                ).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_lanes")).ok()
                .map(|o| (o.pixels, o.aux))
            };
            // The basins' frame reads its aux plane (the settled lanes); a solid inside writes none,
            // and only its count lane is read.
            let got = lanes(self, inside).filter(|(p, a)| a.len() == p.len());
            let solid = lanes(self, InteriorMode::Solid);
            let (Ok(()), Some(f), Some(d), Some((px, aux)), Some((spx, _))) =
                (applied, formula, derived, got, solid)
            else {
                checks.push(SelfCheck {
                    category: "consistency",
                    name: format!(
                        "a settled orbit's basin, count and distance are the CPU's ({name})"
                    ),
                    params: String::new(),
                    result: "the formula did not compile or derive, or a render failed".into(),
                    threshold: "renders",
                    pass: false,
                });
                continue;
            };
            let dz = Some(ir::deriv::dz_var(&f));
            let (mut status_same, mut total, mut settled_cpu) = (0usize, 0usize, 0usize);
            // The pixels the GPU settled, and how many of them a solid inside draws inside.
            let (mut settled_gpu, mut solid_inside) = (0usize, 0usize);
            let (mut keys, mut counts, mut dists) = (Vec::new(), Vec::new(), Vec::new());
            for y in 0..N as usize {
                for x in 0..N as usize {
                    let i = (y * N as usize + x) * 4;
                    let p = vp.complex_at_pixel_f64(x as f64 + 0.5, y as f64 + 0.5);
                    let (z0, c) = match julia {
                        Some(jc) => (p, jc),
                        None => ((0.0, 0.0), p),
                    };
                    let Ok(s) = ir::settle_f64(&d, z0, c, &[], iters, f64::INFINITY) else {
                        continue;
                    };
                    let cpu = ir::deriv::settled_lanes(&s, dz);
                    total += 1;
                    let gpu_settled = px[i] < 0.0 && aux[i + 2] >= 0.0;
                    status_same += usize::from(gpu_settled == cpu.is_some());
                    if gpu_settled {
                        settled_gpu += 1;
                        solid_inside += usize::from(spx[i] < 0.0);
                    }
                    if let Some(l) = cpu {
                        settled_cpu += 1;
                        if gpu_settled {
                            let dk = (f64::from(aux[i]) - l.key + 0.5).rem_euclid(1.0) - 0.5;
                            keys.push(dk.abs());
                            counts.push((f64::from(aux[i + 2]) - l.count).abs());
                            if inside == InteriorMode::Distance {
                                if let (Some(dd), true) = (l.distance, aux[i + 1] < 1.0e29) {
                                    dists.push((f64::from(aux[i + 1]) - (dd / texel).log2()).abs());
                                }
                            }
                        }
                    }
                }
            }
            for v in [&mut keys, &mut counts, &mut dists] {
                v.sort_by(f64::total_cmp);
            }
            let both = keys.len();
            let dist_ok = inside != InteriorMode::Distance
                || (dists.len() * 2 >= both && quantile(&dists, 0.95) <= 0.02);
            let pass = total > 0
                && settled_cpu * 4 >= total
                && status_same * 100 >= total * 98
                && solid_inside == settled_gpu
                && both * 10 >= settled_cpu * 9
                && quantile(&keys, 0.99) <= 1.0e-4
                && quantile(&counts, 0.95) <= 0.02
                && dist_ok;
            checks.push(SelfCheck {
                category: "consistency",
                name: format!("a settled orbit's basin, count and distance are the CPU's ({name})"),
                params: format!("{N}x{N} at {mag}x, {iters} iterations; the CPU in f64 along each pixel's own orbit, with the shader's settle test and kept step"),
                result: format!(
                    "{total} pixels, {settled_cpu} settled on the CPU; settled or not as the GPU in {status_same}; of the GPU's {settled_gpu} settled, inside with a solid inside {solid_inside}; \
                     key off by (p99) {:.2e}, count (p50, p95) {:.2e}, {:.2e}; distance in log2 texels ({} read, p50, p95) {:.2e}, {:.2e}",
                    quantile(&keys, 0.99),
                    quantile(&counts, 0.5),
                    quantile(&counts, 0.95),
                    dists.len(),
                    quantile(&dists, 0.5),
                    quantile(&dists, 0.95)
                ),
                threshold: "a quarter of the pixels settled or more; 98% settled or not as the CPU; every pixel the GPU settled inside with a solid inside; 90% of the settled read in both; \
                            the key within 1e-4 at the 99th percentile, the count within 0.02 at the 95th; with Distance, half or more read and within 0.02 log2 at the 95th",
                pass,
            });
        }
        (
            (self.fractal, self.custom, self.julia_mode, self.julia_c),
            (self.coloring.interior, self.coloring.color_method),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter),
        ) = saved;
        checks
    }
}

impl crate::FractadyneApp {
    // ---- a custom formula's settled orbits (design/custom-formulas.md §12): `settled-basins` ----
    pub(super) fn group_settled_basins(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.settled_basins_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
