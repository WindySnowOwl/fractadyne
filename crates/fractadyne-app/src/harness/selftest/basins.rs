//! The self-test `basins` (coloring plan D4): a Julia set's inside colored by how quickly each orbit
//! settles onto the attracting cycle, pauldelbrot's smooth count. For sampled inside pixels the
//! GPU's count (the trap's lane of an interior pixel) against the CPU's, the same rule in f64: the
//! orbit's first point within `ε` of the chosen cycle point, at iteration `n` and distance `d`,
//! counts `n / p + frac` (`fractadyne_gpu::basin_rows`). The count is the same whichever later
//! visit reads it, so where f32 enters the disk a period apart from f64 the two still agree. On the
//! direct path and the df32 one, a cycle that attracts linearly (the rabbit, a period-5 bulb's) and
//! one read by the superattracting form (near the rabbit's center). Then the parameter plane, with no
//! cycle to settle onto (its inside one color), and the Inside list's claim that switching between
//! the trap's inside and the basins calculates, against the lanes the GPU writes for each.

use super::SelfCheck;
use fractadyne_core::Viewport;

/// The square frames' side.
const N: u32 = 160;

/// The count lane and the trap lane (the basins' count on an interior pixel) of `vp`, the Julia set
/// or the parameter plane.
#[inline(never)]
fn lanes(app: &mut crate::FractadyneApp, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, vp: &Viewport, julia: bool) -> Option<(Vec<f32>, Vec<f32>)> {
    let mut r = Box::new(app.lanes_request_for(vp, julia, None));
    (r.width, r.height, r.ss) = (N, N, 1);
    let out = fractadyne_gpu::render_lanes(device, queue, &r, crate::tunables::CORRECT_WORK_BUDGET).ok()?;
    (out.aux.len() == out.pixels.len()).then_some((out.pixels, out.aux))
}

/// The CPU's count at `z0` for `z^2 + c` against `b`, by the same rule as the shader; `None` for an
/// orbit that escapes or never comes within the disk.
fn cpu_count(z0: (f64, f64), c: (f64, f64), b: &fractadyne_gpu::Basin, max_iter: u32) -> Option<f64> {
    let ln_lam = b.log2_multiplier * std::f64::consts::LN_2;
    let superattracting = !(ln_lam >= fractadyne_gpu::BASIN_SUPER_LAMBDA.ln());
    let eps = if superattracting { fractadyne_gpu::BASIN_EPS_SUPER } else { fractadyne_gpu::BASIN_EPS };
    let (mut x, mut y) = z0;
    for n in 1..=max_iter {
        (x, y) = (x * x - y * y + c.0, 2.0 * x * y + c.1);
        if x * x + y * y > 256.0 {
            return None;
        }
        let (dx, dy) = (x - b.point[0], y - b.point[1]);
        let d = dx.hypot(dy);
        if d < eps && d > 0.0 {
            let frac = if superattracting {
                1.0 - (d.ln() / eps.ln()).ln() / f64::from(b.degree.max(2)).ln()
            } else {
                let ln_r = eps.ln() + ln_lam;
                (d.ln() - ln_r) / -ln_lam
            };
            return Some(f64::from(n) / f64::from(b.period) + frac);
        }
    }
    None
}

impl crate::FractadyneApp {
    /// The group's checks (see the module).
    pub(super) fn basins_checks(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        let saved = (
            (self.fractal, self.julia_mode, self.julia_c, self.coloring.color_method, self.coloring.interior),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter),
        );
        self.fractal = crate::FractalKind::Mandelbrot;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.interior = Some(crate::InteriorMode::Basin);
        (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (5_000, false);
        // (name, c, center, magnification): the direct path below 100x, df32 perturbation above.
        let cases: [(&str, (f64, f64), (&str, &str), f64); 4] = [
            ("the rabbit, direct", (-0.1, 0.72), ("0", "0"), 1.0),
            ("the rabbit at 1000x, df32", (-0.1, 0.72), ("-0.1", "0.72"), 1_000.0),
            ("a period-5 bulb, direct", (-0.495309, 0.550322), ("0", "0"), 1.0),
            ("near the rabbit's center (superattracting form), direct", (-0.12256, 0.74486), ("0", "0"), 1.0),
        ];
        let mut checks = Vec::new();
        for (name, c, (re, im), mag) in cases {
            self.julia_c = c;
            self.julia_mode = true;
            let basin = self.basin_for(true);
            let mut vp = Viewport::new(f64::from(N), f64::from(N));
            let at = |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the view's coordinate");
            vp.set_center_mag(at(re), at(im), mag);
            let got = lanes(self, device, queue, &vp, true);
            let (mut read, mut off, mut gpu_only, mut cpu_only, mut worst) = (0usize, 0usize, 0usize, 0usize, 0.0f64);
            if let (Some((px, aux)), Some(b)) = (&got, &basin) {
                for y in (1..N as usize).step_by(2) {
                    for x in (1..N as usize).step_by(2) {
                        let i = (y * N as usize + x) * 4;
                        if px[i] >= 0.0 {
                            continue; // escaped
                        }
                        let g = aux[i + 2];
                        let cpu = cpu_count(vp.complex_at_pixel_f64(x as f64 + 0.5, y as f64 + 0.5), c, b, 5_000);
                        match (g >= 0.0, cpu) {
                            (true, Some(v)) => {
                                read += 1;
                                let e = (f64::from(g) - v).abs();
                                worst = worst.max(e);
                                off += (e > 0.02) as usize;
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
                name: format!("a Julia set's basins count as the CPU's ({name})"),
                params: format!(
                    "c = {:?}, {N}x{N} at {mag}x, 5000 iterations, every 2nd pixel inside; the cycle {:?}",
                    c,
                    basin.map(|b| (b.period, b.log2_multiplier))
                ),
                result: format!("(read in both, off by 0.02, only the GPU read one, only the CPU): {:?}; the worst {worst:.4}", (read, off, gpu_only, cpu_only)),
                threshold: "a cycle found; at least 200 read in both; at most 2% off, and at most 2% read by one alone",
                pass: basin.is_some_and(|b| b.period > 0) && read >= 200 && off * 50 <= read && (gpu_only + cpu_only) * 50 <= read,
            });
        }
        // The parameter plane has no cycle to settle onto: the inside one color, every interior
        // pixel "never settled", never the trap distance its lane would otherwise carry.
        self.julia_mode = false;
        let basin = self.basin_for(false);
        let mut vp = Viewport::new(f64::from(N), f64::from(N));
        vp.set_center_mag(fractadyne_core::parse_bf_prec("-0.5", 256).expect("re"), fractadyne_core::parse_bf_prec("0", 256).expect("im"), 1.0);
        let (mut inside, mut settled, mut seen) = (0usize, 0usize, None);
        if let Some((px, aux)) = lanes(self, device, queue, &vp, false) {
            for i in (0..px.len()).step_by(4) {
                if px[i] < 0.0 {
                    inside += 1;
                    if aux[i + 2] != -1.0 {
                        settled += 1;
                        seen.get_or_insert(aux[i + 2]);
                    }
                }
            }
        }
        checks.push(SelfCheck {
            category: "consistency",
            name: "the Mandelbrot set's inside under Basins stays one color".into(),
            params: format!("{N}x{N} at 1x centered on -0.5, 5000 iterations; the basin {:?}", basin.map(|b| b.period)),
            result: format!("{inside} inside, {settled} with a count other than -1 (the first {seen:?})"),
            threshold: "a period-0 basin; at least 1000 inside, none with a count",
            pass: basin.is_some_and(|b| b.period == 0) && inside >= 1000 && settled == 0,
        });
        // Between the trap's inside and the basins the statistic is the same (the trap's lane), but
        // the lane is not: the Inside list must say a switch calculates, and the GPU's lanes say
        // why (an interior pixel's lane differs between the two).
        use crate::ui::method_list::SwitchCost;
        self.julia_mode = true;
        self.julia_c = (-0.1, 0.72);
        let mut vp = Viewport::new(f64::from(N), f64::from(N));
        vp.set_center_mag(fractadyne_core::parse_bf_prec("0", 256).expect("re"), fractadyne_core::parse_bf_prec("0", 256).expect("im"), 1.0);
        self.coloring.interior = Some(crate::InteriorMode::Trap);
        let to_basin = self.inside_switch_cost(crate::InteriorMode::Basin);
        let trap = lanes(self, device, queue, &vp, true);
        self.coloring.interior = Some(crate::InteriorMode::Basin);
        let to_trap = self.inside_switch_cost(crate::InteriorMode::Trap);
        let basins = lanes(self, device, queue, &vp, true);
        let (mut inside, mut differ) = (0usize, 0usize);
        if let (Some((px, a)), Some((_, b))) = (&trap, &basins) {
            for i in (0..px.len()).step_by(4) {
                if px[i] < 0.0 {
                    inside += 1;
                    differ += (a[i + 2] != b[i + 2]) as usize;
                }
            }
        }
        checks.push(SelfCheck {
            category: "consistency",
            name: "switching between the trap's inside and the basins calculates, as the Inside list says".into(),
            params: format!("the rabbit's Julia set, {N}x{N} at 1x, 5000 iterations"),
            result: format!("the list: trap to basins {to_basin:?}, basins to trap {to_trap:?}; {differ} of {inside} interior pixels' trap lanes differ"),
            threshold: "both Recalculates; at least 1000 inside, 90% of them differing",
            pass: to_basin == SwitchCost::Recalculates && to_trap == SwitchCost::Recalculates && inside >= 1000 && differ * 10 >= inside * 9,
        });
        (
            (self.fractal, self.julia_mode, self.julia_c, self.coloring.color_method, self.coloring.interior),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter),
        ) = saved;
        checks
    }
}
