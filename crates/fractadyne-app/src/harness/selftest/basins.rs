//! The self-test `basins` (coloring plan D4): a Julia set's inside colored by how quickly each orbit
//! settles onto the attracting cycle, pauldelbrot's smooth count. For sampled inside pixels the
//! GPU's count (the trap's lane of an interior pixel) against the CPU's, the same rule in f64: the
//! orbit's first point within `ε` of the chosen cycle point, at iteration `n` and distance `d`,
//! counts `n / p + frac` (`fractadyne_gpu::basin_rows`). The count is the same whichever later
//! visit reads it, so where f32 enters the disk a period apart from f64 the two still agree. On the
//! direct path and the df32 one, a cycle that attracts linearly (the rabbit, a period-5 bulb's) and
//! one read by the superattracting form (near the rabbit's center). Then the parameter plane (D4
//! point 4), where each pixel has a cycle of its own: the GPU's count, from the cycle the period's
//! walk finds, against the CPU's model count from the cycle `attracting_cycle` finds
//! (`fractadyne_core::cycle::basin_model_count`), on the direct path and the df32 one; and the Inside
//! list's claim that switching between the trap's inside and the basins calculates, against the
//! lanes the GPU writes for each.

use super::SelfCheck;
use fractadyne_core::Viewport;
use super::{push_check, Suite};

/// The square frames' side.
const N: u32 = 160;

/// The count lane and the trap lane (the basins' count on an interior pixel) of `vp`, the Julia set
/// or the parameter plane.
#[inline(never)]
fn lanes(app: &mut crate::FractadyneApp, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, vp: &Viewport, julia: bool) -> Option<(Vec<f32>, Vec<f32>)> {
    let mut r = Box::new(app.lanes_request_for(vp, julia, None));
    (r.width, r.height, r.ss) = (N, N, 1);
    let out = fractadyne_gpu::render_lanes(device, queue, &r, crate::tunables::CORRECT_WORK_BUDGET).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_lanes")).ok()?;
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
        // The parameter plane (D4 point 4): each interior pixel's count from its own cycle, the one
        // the period's walk finds, against the CPU's model count from the one `attracting_cycle`
        // finds in f64 with the same iterations. Past |λ| 0.98 the count is steep in λ (the edge,
        // where it grows without bound), so those pixels are left out of the comparison. ANTI-
        // VACUITY: the counts must spread over more than a period (a constant would not).
        self.julia_mode = false;
        // (name, center, magnification, iterations, the render mode it must run in: 1 direct, 0 df32
        // perturbation). ⚠At 1000x a parameter-plane export is still direct: the minibrot is what
        // takes the perturbed walk (`period_walk_pert`).
        type PlaneCase = (&'static str, (&'static str, &'static str), f64, u32, u32);
        let plane_cases: [PlaneCase; 3] = [
            ("direct", ("-0.5", "0"), 1.0, 5_000, 1),
            (
                "direct at 1000x, by the main cardioid's edge, |λ| 0.97",
                ("-0.048075", "0.6190275"),
                1_000.0,
                5_000,
                1,
            ),
            (
                "df32 perturbation, the period-159 minibrot at 1e7",
                ("-0.74606136053292837", "0.13373885409252123"),
                1.07e7,
                40_000,
                0,
            ),
        ];
        for (name, (re, im), mag, iters, want_mode) in plane_cases {
            self.render_cfg.max_iter = iters;
            let basin = self.basin_for(false);
            let mut vp = Viewport::new(f64::from(N), f64::from(N));
            let at =
                |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the view's coordinate");
            vp.set_center_mag(at(re), at(im), mag);
            let mode = self.lanes_request_for(&vp, false, None).mode;
            let (mut read, mut off, mut gpu_only, mut cpu_only, mut worst) =
                (0usize, 0usize, 0usize, 0usize, 0.0f64);
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            if let Some((px, aux)) = lanes(self, device, queue, &vp, false) {
                for y in (1..N as usize).step_by(2) {
                    for x in (1..N as usize).step_by(2) {
                        let i = (y * N as usize + x) * 4;
                        if px[i] >= 0.0 {
                            continue; // escaped
                        }
                        let c = vp.complex_at_pixel_f64(x as f64 + 0.5, y as f64 + 0.5);
                        let cpu =
                            fractadyne_core::cycle::attracting_cycle([c.0, c.1], 2, iters, 256)
                                .map(|cy| cy.multiplier(2))
                                .filter(|l| l[0].hypot(l[1]) <= 0.98)
                                .and_then(|l| fractadyne_core::cycle::basin_model_count(l, 2));
                        let g = f64::from(aux[i + 2]);
                        match (g >= 0.0, cpu) {
                            (true, Some(v)) => {
                                read += 1;
                                let e = (g - v).abs();
                                worst = worst.max(e);
                                off += (e > 0.02 + 1e-3 * v) as usize;
                                (lo, hi) = (lo.min(v), hi.max(v));
                            }
                            (true, None) => gpu_only += 1,
                            (false, Some(_)) => cpu_only += 1,
                            (false, None) => {}
                        }
                    }
                }
            }
            // Where |λ| is past 0.98 the CPU's side is left out, so a count there is the GPU's alone
            // by design: only the CPU-alone side may not exceed its share.
            checks.push(SelfCheck {
                category: "consistency",
                name: format!("the Mandelbrot set's basins count each pixel's own cycle as the CPU's model ({name})"),
                params: format!(
                    "{N}x{N} at {mag}x centered on ({re}, {im}), {iters} iterations, mode {mode} (want {want_mode}), every 2nd pixel inside; the basin {:?}",
                    basin.map(|b| b.plane)
                ),
                result: format!(
                    "(read in both, off by 0.02 + 0.1%, only the GPU read one, only the CPU): {:?}; the worst {worst:.4}; the CPU's counts {lo:.3} to {hi:.3}",
                    (read, off, gpu_only, cpu_only)
                ),
                threshold: "the plane's basin, in the mode named; at least 200 read in both; at most 2% off and 5% read by the CPU alone; the counts spread over more than 1",
                pass: basin.is_some_and(|b| b.plane) && mode == want_mode && read >= 200 && off * 50 <= read && cpu_only * 20 <= read && hi - lo > 1.0,
            });
        }
        // The early stop (D4 point 3): a deep Julia view, the inside solid, with its stop and without:
        // the count lane the same bit for bit (escaped pixels' counts, the inside's -1), and with it
        // fewer steps executed (the step counters, one pixel in 64). ANTI-VACUITY: the steps must fall
        // under a third, which they cannot unless inside pixels stopped (the view is 70% inside).
        // Centered on the rabbit's α point for the f64 constant the app draws (to 80 digits: a deep
        // view of the decimal constant's α sits wholly inside or outside, 2026-12-07).
        self.julia_mode = true;
        self.julia_c = (-0.12256116687665, 0.74486176661974);
        self.coloring.interior = Some(crate::InteriorMode::Solid);
        self.render_cfg.max_iter = 20_000;
        let alpha = (
            "-0.27633762359311451512519774700290849524282532404062004509920036748278624223609364",
            "0.47972798430939418491216237486464035789809875626650549141463290182795323498491949",
        );
        for (name, mag, want_mode) in [
            ("df32 perturbation at 1e20", 1.0e20, 0u32),
            ("floatexp at 1e30", 1.0e30, 2u32),
        ] {
            let mut vp = Viewport::new(f64::from(N), f64::from(N));
            let at =
                |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the view's coordinate");
            vp.set_center_mag(at(alpha.0), at(alpha.1), mag);
            let mut on = Box::new(self.lanes_request_for(&vp, true, None));
            (on.width, on.height, on.ss) = (N, N, 1);
            let mut off = on.clone();
            off.cycle_stop = None;
            let run = |r: &fractadyne_gpu::ExportRequest| {
                fractadyne_gpu::render_lanes(device, queue, r, crate::tunables::CORRECT_WORK_BUDGET).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_lanes")).ok()
            };
            let (a, b) = (run(&on), run(&off));
            let steps = |r: &fractadyne_gpu::ExportResult| {
                fractadyne_gpu::StepStats::from_u64_slots(&r.counters).executed
            };
            let (same, inside, s_on, s_off) = match (&a, &b) {
                (Some(a), Some(b)) => (
                    a.pixels.len() == b.pixels.len()
                        && a.pixels
                            .iter()
                            .zip(&b.pixels)
                            .all(|(x, y)| x.to_bits() == y.to_bits()),
                    b.pixels.iter().step_by(4).filter(|v| **v < 0.0).count(),
                    steps(a),
                    steps(b),
                ),
                _ => (false, 0, 0, 0),
            };
            checks.push(SelfCheck {
                category: "consistency",
                name: format!("a deep Julia view's inside stops at its cycle and draws the same ({name})"),
                params: format!(
                    "the rabbit's α point, {N}x{N} at {mag:e}x, 20000 iterations, the inside solid, mode {} (want {want_mode}); the stop {:?}",
                    on.mode, on.cycle_stop
                ),
                result: format!("the main lanes bit for bit the same: {same}; {inside} inside; steps executed (1 in 64 px) {s_on} with the stop, {s_off} without"),
                threshold: "a stop, in the mode named; the same lanes; at least 1000 inside; under a third of the steps",
                pass: on.cycle_stop.is_some() && on.mode == want_mode && same && inside >= 1000 && s_on * 3 < s_off,
            });
        }
        self.coloring.interior = Some(crate::InteriorMode::Basin);
        self.render_cfg.max_iter = 5_000;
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

impl crate::FractadyneApp {
    // ---- a Julia set's basins (coloring plan D4): `basins` ----
    pub(super) fn group_basins(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.basins_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
