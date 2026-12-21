//! The self-test `trap-tail-repeat`: an inside orbit that repeats still ages its older hits to its end
//! (`aux_past_repeat` in mandelbrot.wgsl, 2026-11-30). The exact-repeat check ends such an orbit, and
//! the trap's tail forgets a hit by how many iterations ago it was, so what the orbit has left has
//! to be worked out. Before it was, with the cross and the default tail of 256, 45% of the inside at
//! home was visibly off at 5,000 iterations: it kept curves from each orbit's first steps, which
//! the tail should have forgotten by then.
//!
//! Each frame is rendered with the check on, as shipped, and with it off, when every orbit runs all
//! its iterations. Inside, the trap's values must agree; outside, every value bit for bit. The
//! check must also still save the time it is there for: by the loop trips the shader counts in the
//! df32 loop, and by the GPU's time in the direct one, which counts none.

use super::SelfCheck;
use crate::{ColorMethod, FractalKind, TrapPlace, TrapType};
use fractadyne_core::Viewport;
use super::{push_check, Suite};

/// One frame: its name, its family, the Julia constant if it is a Julia set, the viewport, its
/// iterations, and the inside's own trap if it has one.
struct Frame {
    name: &'static str,
    fractal: FractalKind,
    julia: Option<(f64, f64)>,
    vp: Viewport,
    iters: u32,
    inside: Option<TrapType>,
    /// The mode it must run in: 1 direct, 0 the df32 loop.
    mode: u32,
}

const W: u32 = 192;
const H: u32 = 144;

fn view(re: &str, im: &str, mag: f64) -> Viewport {
    let mut vp = Viewport::new(f64::from(W), f64::from(H));
    let at = |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the view's coordinate");
    vp.set_center_mag(at(re), at(im), mag);
    vp.precision = fractadyne_core::precision_for_magnification(mag);
    vp
}

impl crate::FractadyneApp {
    /// The group's checks (see the module).
    pub(super) fn trap_tail_repeat_checks(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> Vec<SelfCheck> {
        let saved = (
            (self.fractal, self.julia_mode, self.julia_c, self.coloring.color_method, self.coloring.interior),
            (self.coloring.trap_type, self.coloring.trap_place, self.coloring.trap_tail, self.coloring.trap_tail_len),
            (self.coloring.interior_trap, self.coloring.interior_trap_place, self.render_cfg.max_iter, self.render_cfg.auto_iter),
        );
        self.coloring.color_method = ColorMethod::OrbitTrap;
        self.coloring.interior = None;
        (self.coloring.trap_place, self.coloring.interior_trap_place) = (TrapPlace::DEFAULT, TrapPlace::DEFAULT);
        self.coloring.trap_tail = true;
        self.render_cfg.auto_iter = false;
        let mb7 = FractalKind::from_name("Multibrot 7").unwrap_or(FractalKind::Mandelbrot);
        let frames = [
            Frame { name: "home", fractal: FractalKind::Mandelbrot, julia: None, vp: view("-0.5", "0", 1.0), iters: 5_000, inside: None, mode: 1 },
            Frame {
                name: "home, the inside's own cross",
                fractal: FractalKind::Mandelbrot,
                julia: None,
                vp: view("-0.5", "0", 1.0),
                iters: 5_000,
                inside: Some(TrapType::Cross),
                mode: 1,
            },
            Frame {
                name: "the rabbit's Julia set",
                fractal: FractalKind::Mandelbrot,
                julia: Some((-0.1226, 0.7449)),
                vp: view("0", "0", 1.0),
                iters: 5_000,
                inside: None,
                mode: 1,
            },
            Frame {
                name: "a Multibrot 7 minibrot",
                fractal: mb7,
                julia: None,
                vp: view(super::MB7_MINIBROT[0], super::MB7_MINIBROT[1], 4.0 / super::MB7_MINIBROT_SPAN),
                iters: 20_000,
                inside: None,
                mode: 0,
            },
        ];
        let mut checks = Vec::new();
        for f in &frames {
            (self.fractal, self.julia_mode) = (f.fractal, f.julia.is_some());
            if let Some(c) = f.julia {
                self.julia_c = c;
            }
            // With a trap of its own, the inside must read that one's aged hits, not the point's.
            self.coloring.trap_type = if f.inside.is_some() { TrapType::Point } else { TrapType::Cross };
            self.coloring.interior_trap = f.inside;
            self.render_cfg.max_iter = f.iters;
            let (mut seen, mut ok) = (Vec::new(), true);
            for tail in [16u32, 256, 1024] {
                self.coloring.trap_tail_len = tail;
                let mut r = Box::new(self.lanes_request_for(&f.vp, f.julia.is_some(), None));
                (r.width, r.height, r.ss) = (W, H, 1);
                let render = |on: bool| {
                    fractadyne_gpu::set_cycle_check(on);
                    fractadyne_gpu::render_lanes(device, queue, &r, crate::tunables::CORRECT_WORK_BUDGET).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_lanes")).ok()
                };
                let (on, off) = (render(true), render(false));
                fractadyne_gpu::set_cycle_check(crate::tunables::cost().cycle_check == 1);
                let (Some(a), Some(b)) = (on, off) else {
                    ok = false;
                    seen.push(format!("tail {tail}: no render"));
                    continue;
                };
                // Inside in both: how many, and how many whose trap value is over 2% off. And every
                // value of an outside pixel, its trap's too, that differs.
                let (mut inside, mut off2, mut outside) = (0usize, 0usize, 0usize);
                let texels = a.pixels.chunks_exact(4).zip(a.aux.chunks_exact(4)).zip(b.pixels.chunks_exact(4).zip(b.aux.chunks_exact(4)));
                for ((pa, xa), (pb, xb)) in texels {
                    if pa[0] < 0.0 && pb[0] < 0.0 {
                        inside += 1;
                        let (x, y) = (f64::from(xa[2]), f64::from(xb[2]));
                        off2 += usize::from((x - y).abs() > 0.02 * y.abs().max(1.0e-6));
                    } else {
                        let bits = |p: &[f32], x: &[f32]| [p[0].to_bits(), x[2].to_bits()];
                        outside += usize::from(bits(pa, xa) != bits(pb, xb));
                    }
                }
                // The df32 loop's trips, on the shader's 1-in-64 grid: the check still cuts them.
                let trips = |x: &fractadyne_gpu::ExportResult| fractadyne_gpu::StepStats::from_u64_slots(&x.counters).executed;
                let (t_on, t_off) = (trips(&a), trips(&b));
                let saves = f.mode != 0 || (t_off > 0 && t_on * 2 < t_off);
                ok &= r.mode == f.mode && inside >= 500 && off2 * 200 <= inside && outside == 0 && saves;
                let trips = if f.mode == 0 { format!(", trips {t_on} against {t_off}") } else { String::new() };
                seen.push(format!("tail {tail}: mode {}, {off2} of {inside} inside over 2% off, {outside} others differ{trips}", r.mode));
            }
            checks.push(SelfCheck {
                category: "consistency",
                name: format!("the trap's tail reads to the end of an orbit that repeats: {}", f.name),
                params: format!("{W}x{H}, {} iterations, the cross where the inside reads it, tails 16, 256 and 1024; the exact-repeat check on against off", f.iters),
                result: seen.join("; "),
                threshold: "each tail: at least 500 inside, at most 0.5% of them over 2% off, nothing else differs; the df32 loop's trips under half",
                pass: ok,
            });
        }
        checks.push(self.trap_tail_repeat_speed(device, queue));
        let ((fractal, julia, julia_c, method, interior), (ty, place, on, len), (inside, inside_place, iters, auto)) = saved;
        (self.fractal, self.julia_mode, self.julia_c) = (fractal, julia, julia_c);
        (self.coloring.color_method, self.coloring.interior) = (method, interior);
        (self.coloring.interior_trap, self.coloring.interior_trap_place) = (inside, inside_place);
        (self.coloring.trap_type, self.coloring.trap_place, self.coloring.trap_tail, self.coloring.trap_tail_len) = (ty, place, on, len);
        (self.render_cfg.max_iter, self.render_cfg.auto_iter) = (iters, auto);
        checks
    }

    /// The direct loop's speed with a tail: far quicker with the check on than off, at the view the
    /// exact-repeat check's own timing uses. ⛔Not at home: a frame that small takes as long as its
    /// slowest pixels, on the set's edge, which never repeat (3.41 ms on against 3.56 off, 2026-11-30).
    #[inline(never)]
    fn trap_tail_repeat_speed(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> SelfCheck {
        const ITERS: u32 = 20_000;
        const SIZE: [u32; 2] = [256, 358];
        self.fractal = FractalKind::from_name("Multibrot 4").unwrap_or(FractalKind::Mandelbrot);
        (self.julia_mode, self.julia_c) = (true, super::MB4_JULIA_C);
        let mut vp = Viewport::new(f64::from(SIZE[0]), f64::from(SIZE[1]));
        vp.center_x = fractadyne_core::BigFloat::from_f64(0.0, 64);
        vp.center_y = fractadyne_core::BigFloat::from_f64(0.0, 64);
        vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(4.0 / f64::from(SIZE[1]));
        (self.coloring.trap_type, self.coloring.interior_trap) = (TrapType::Cross, None);
        self.coloring.trap_tail_len = 256;
        self.render_cfg.max_iter = ITERS;
        let mut r = Box::new(self.current_export_request_for(&vp, true));
        (r.width, r.height, r.ss) = (SIZE[0], SIZE[1], 1);
        // Warmed passes, the median of three: the GPU's own time where it has timestamps.
        let timed = |on: bool| {
            fractadyne_gpu::set_cycle_check(on);
            let (_, t) = fractadyne_gpu::render_iter_timed(device, queue, &r, 3).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_timed")).ok()?;
            let gpu: Vec<f64> = t.iter().map(|x| x[0]).filter(|g| g.is_finite() && *g > 0.0).collect();
            let mut v: Vec<f64> = if !gpu.is_empty() && gpu.len() == t.len() { gpu } else { t.iter().map(|x| x[1]).collect() };
            v.sort_by(f64::total_cmp);
            v.get(v.len() / 2).copied()
        };
        let (on, off) = (timed(true), timed(false));
        fractadyne_gpu::set_cycle_check(crate::tunables::cost().cycle_check == 1);
        let (on, off) = (on.unwrap_or(f64::NAN), off.unwrap_or(f64::NAN));
        SelfCheck {
            category: "consistency",
            name: "the exact-repeat check still saves the direct loop's time with the trap's tail on".into(),
            params: format!("a Multibrot 4 Julia set, {}x{}, {ITERS} iterations, the cross, tail 256; the iterate pass, the median of three", SIZE[0], SIZE[1]),
            result: format!("mode {}; {on:.2} ms with the check on, {off:.2} ms off", r.mode),
            threshold: "direct; on < off / 4",
            pass: r.mode == 1 && on < off / 4.0,
        }
    }
}

impl crate::FractadyneApp {
    // ---- the trap's tail past an orbit's exact repeat: `trap_tail_repeat` ----
    pub(super) fn group_trap_tail_repeat(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        for c in self.trap_tail_repeat_checks(device, queue) {
            push_check(&mut suite.checks, &mut suite.last_check_t, c);
        }
    }
}
