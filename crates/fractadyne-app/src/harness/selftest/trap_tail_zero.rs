//! The self-test `trap-tail-zero`: the orbit trap's tail forgets a hit of exactly 0 (2026-11-30). The tail
//! forgets a hit by growing its distance, and 0 grew to 0, so such a hit stayed the nearest for ever:
//! at two deep views of the corpus every pixel read 0, at every length.
//!
//! The Mandelbrot set's imaginary axis, down the middle of an odd-width frame: each of those pixels'
//! first point is c itself, exactly on the cross. Inside the set the orbit then settles off the
//! cross, so with a short tail the pixel's trap value is how far off it settled. Every inside pixel is
//! held to the same steps in f64 on the CPU, and the axis's apart.
//!
//! With the exact-repeat check as shipped (on). It stops an inside orbit that has begun to repeat, and
//! until that day's fix the tail then aged its older hits only as far as that: 56 of the 65
//! pixels on the axis were over 2% off. `trap-tail-repeat` holds the rest of that fix.

use super::SelfCheck;
use fractadyne_core::Viewport;
use super::{push_check, Suite};

/// The square frame's side: odd, so that the middle column is the view's center.
const N: u32 = 65;
const ITERS: u32 = 400;
const TAIL: u32 = 4;

/// The trap value (the cross, at home) at the orbit's end, for an orbit that stays; `None` for one
/// that escapes. `tail` 0: the plain nearest approach.
fn cpu_trap(c: (f64, f64), tail: u32) -> Option<f64> {
    let grow = fractadyne_core::coloring::trap_tail_growth(tail);
    let (mut x, mut y, mut trap) = (0.0f64, 0.0f64, 1.0e30f64);
    for _ in 0..ITERS {
        (x, y) = (x * x - y * y + c.0, 2.0 * x * y + c.1);
        if x * x + y * y > 256.0 {
            return None;
        }
        trap = fractadyne_core::coloring::trap_tail_age(trap, grow).min(x.abs().min(y.abs()));
    }
    Some(trap)
}

/// The counts and the trap values of `vp`.
#[inline(never)]
fn lanes(app: &mut crate::FractadyneApp, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, vp: &Viewport) -> Option<Vec<(f32, f32)>> {
    let mut r = Box::new(app.lanes_request_for(vp, false, None));
    (r.width, r.height, r.ss) = (N, N, 1);
    let out = fractadyne_gpu::render_lanes(device, queue, &r, crate::tunables::CORRECT_WORK_BUDGET).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_lanes")).ok()?;
    (out.aux.len() == out.pixels.len()).then(|| out.pixels.chunks_exact(4).zip(out.aux.chunks_exact(4)).map(|(p, a)| (p[0], a[2])).collect())
}

impl crate::FractadyneApp {
    /// The group's checks (see the module).
    pub(super) fn trap_tail_zero_checks(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        let saved = (
            (self.fractal, self.julia_mode, self.coloring.color_method, self.coloring.interior),
            (self.coloring.trap_type, self.coloring.trap_place, self.coloring.trap_tail, self.coloring.trap_tail_len),
            (self.render_cfg.max_iter, self.render_cfg.auto_iter),
        );
        self.fractal = crate::FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.coloring.color_method = crate::ColorMethod::OrbitTrap;
        self.coloring.interior = None;
        self.coloring.trap_type = crate::TrapType::Cross;
        self.coloring.trap_place = crate::TrapPlace::DEFAULT;
        self.coloring.trap_tail_len = TAIL;
        (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (ITERS, false);
        let mut vp = Viewport::new(f64::from(N), f64::from(N));
        let at = |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the view's coordinate");
        vp.set_center_mag(at("0"), at("0.3"), 6.0);
        let mut checks = Vec::new();
        for tail in [0, TAIL] {
            self.coloring.trap_tail = tail > 0;
            let got = lanes(self, device, queue, &vp);
            // [on the axis, elsewhere]: inside in both, off by over 2%, exactly 0 on the GPU.
            let mut seen = [[0usize; 3]; 2];
            for (i, (count, trap)) in got.iter().flatten().enumerate() {
                let (px, py) = (i as u32 % N, i as u32 / N);
                let Some(cpu) = (*count < 0.0).then(|| cpu_trap(vp.complex_at_pixel_f64(f64::from(px) + 0.5, f64::from(py) + 0.5), tail)).flatten() else {
                    continue;
                };
                let s = &mut seen[usize::from(px != N / 2)];
                s[0] += 1;
                // With the tail off the axis's own value is 0, which 2% of says nothing about.
                s[1] += usize::from((f64::from(*trap) - cpu).abs() > 0.02 * cpu.max(1.0e-6));
                s[2] += usize::from(*trap == 0.0);
            }
            let [axis, rest] = seen;
            let zeros_ok = if tail == 0 { axis[2] == axis[0] } else { axis[2] == 0 && rest[2] == 0 };
            checks.push(SelfCheck {
                category: "consistency",
                name: if tail == 0 {
                    "the trap's nearest approach is 0 where an orbit starts on the trap (the tail off)".into()
                } else {
                    "the trap's tail forgets a hit of exactly 0".into()
                },
                params: format!("the set's imaginary axis down the middle of {N}x{N} at 6x, the cross, {ITERS} iterations, tail {tail}; inside pixels against the CPU"),
                result: format!("(inside in both, over 2% off, exactly 0): {axis:?} on the axis, {rest:?} elsewhere"),
                threshold: if tail == 0 {
                    "at least 20 on the axis and 500 elsewhere; all on the axis exactly 0; at most 2% off in each"
                } else {
                    "at least 20 on the axis and 500 elsewhere; none exactly 0; at most 2% off in each"
                },
                pass: axis[0] >= 20 && rest[0] >= 500 && zeros_ok && axis[1] * 50 <= axis[0] && rest[1] * 50 <= rest[0],
            });
        }
        let ((fractal, julia, method, interior), (ty, place, on, len), (iters, auto)) = saved;
        (self.fractal, self.julia_mode, self.coloring.color_method, self.coloring.interior) = (fractal, julia, method, interior);
        (self.coloring.trap_type, self.coloring.trap_place, self.coloring.trap_tail, self.coloring.trap_tail_len) = (ty, place, on, len);
        (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (iters, auto);
        checks
    }
}

impl crate::FractadyneApp {
    // ---- the orbit trap's tail forgets a hit of exactly 0: `trap_tail_zero` ----
    pub(super) fn group_trap_tail_zero(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.trap_tail_zero_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
