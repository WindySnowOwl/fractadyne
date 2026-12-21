//! The self-test group `transfer` (`--selftest-filter transfer`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- The palette map's curves, its wraps and steps (coloring plan C2) ----
    // Each against its CPU definition (`Transfer::apply`, `wrap_coord`, the LUT read as the
    // color pass reads it) over the count lane of the same view: the export's colors at the
    // tour's point at 1e10x, point sampled, under a map that fits the frame's escape range to
    // 2.5 sweeps. A CONTROL each (the next curve's definition; Repeat for a wrap; no steps for
    // steps) must differ, so the comparison cannot pass on a curve that never ran.
    pub(super) fn group_transfer(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use fractadyne_core::coloring::{wrap_coord, Transfer, Wrap};
        let saved_spec = self.coloring_spec();
        let saved = (self.fractal, self.julia_mode, self.dual, self.render_cfg.max_iter, self.render_cfg.auto_iter, self.effects.light, self.effects.de);
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.dual = false;
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 8_000;
        self.effects.light = false;
        self.effects.de = false;
        self.coloring.hook.turn_off();
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.use_custom_palette = false;
        self.coloring.use_duotone = false;
        self.coloring.use_binary = false;
        self.coloring.palette_idx = fractadyne_color::preset_by_id("unity").unwrap_or(0);
        self.coloring.palette_adjust = fractadyne_color::adjust::PaletteAdjust::NEUTRAL;
        self.coloring.normalize_live = false;
        self.coloring.normalize_fit = false;
        self.coloring.transfer = Transfer::Linear;
        self.coloring.wrap = Wrap::Repeat;
        self.coloring.steps = 0;
        let (w, h) = (160u32, 90u32);
        let at = |s: &str| fractadyne_core::parse_bf_prec(s, 256).expect("the tour point's coordinate");
        let mut vp = Viewport::new(w as f64, h as f64);
        vp.set_center_mag(
            at(crate::harness::corpus_view::CORPUS_07_RE),
            at(crate::harness::corpus_view::CORPUS_07_IM),
            1e10,
        );
        let mut req = self.lanes_request_for(&vp, false, None);
        req.width = w;
        req.height = h;
        req.aa_palette = fractadyne_gpu::PaletteAa::Off;
        (self.fractal, self.julia_mode, self.dual, self.render_cfg.max_iter, self.render_cfg.auto_iter, self.effects.light, self.effects.de) = saved;
        self.apply_coloring_spec(&saved_spec);
        let counts: Option<Vec<f32>> = fractadyne_gpu::render_lanes(device, queue, &req, crate::tunables::CORRECT_WORK_BUDGET).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_lanes")).ok()
            .map(|r| r.pixels.chunks_exact(4).map(|t| t[0]).collect());
        let escaped: Vec<f32> = counts.as_deref().unwrap_or(&[]).iter().copied().filter(|c| *c >= 0.0).collect();
        let lo = escaped.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = escaped.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let (sweeps, user_offset) = (2.5_f32, 0.125_f32);
        // The fitted map of [lo, hi] under a curve: (mode, floor, rate, offset), as the app's.
        let map = |t: Transfer| -> (u32, f32, f32, f32) {
            match t {
                Transfer::Linear => {
                    let c = sweeps / (hi - lo).max(1.0e-6);
                    (0, 0.0, c, user_offset - lo * c)
                }
                t => (t.gpu_id(), lo, sweeps / crate::render::curve_span(hi - lo, t), user_offset),
            }
        };
        // The LUT read at a folded position, as `palette` (wrapping) or `palette_held` reads it.
        let lut = req.lut.clone();
        let smooth = req.lut_smooth;
        let read = |t: f64, held: bool| -> [f64; 3] {
            let n = lut.len();
            let rgb = |e: [f32; 4]| [e[0] as f64, e[1] as f64, e[2] as f64];
            let mix = |a: [f64; 3], b: [f64; 3], f: f64| [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f];
            if n == 0 {
                return [0.0; 3];
            }
            let tt = if held { t.clamp(0.0, 1.0) } else { t - t.floor() };
            if !smooth {
                return rgb(lut[((tt * n as f64) as usize).min(n - 1)]);
            }
            if held {
                let x = (tt * n as f64 - 0.5).clamp(0.0, (n - 1) as f64);
                let i0 = x.floor() as usize;
                return mix(rgb(lut[i0]), rgb(lut[(i0 + 1).min(n - 1)]), x - x.floor());
            }
            let x = tt * n as f64 - 0.5;
            let i0 = x.floor() as i64;
            mix(rgb(lut[i0.rem_euclid(n as i64) as usize]), rgb(lut[(i0 + 1).rem_euclid(n as i64) as usize]), x - x.floor())
        };
        // The CPU's colors of the escaped pixels under (curve, wrap, steps), in pixel order.
        let cpu = |t: Transfer, wrap: Wrap, steps: u32| -> Vec<Option<[f64; 3]>> {
            let (mode, floor, rate, off) = map(t);
            counts
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .map(|&c| {
                    (c >= 0.0).then(|| {
                        let x = if mode == 0 { c as f64 } else { t.apply((c - floor).max(0.0) as f64) };
                        read(wrap_coord(x * rate as f64 + off as f64, wrap, steps), wrap != Wrap::Repeat)
                    })
                })
                .collect()
        };
        // The GPU's colors under (curve, wrap, steps).
        let gpu = |t: Transfer, wrap: Wrap, steps: u32| -> Option<Vec<f32>> {
            let (mode, floor, rate, off) = map(t);
            let mut r = req.clone();
            (r.norm_mode, r.norm_lo, r.cycle, r.offset) = (mode, floor, rate, off);
            (r.wrap, r.steps) = (wrap.gpu_id(), steps as f32);
            let (progress, cancel) = (std::sync::atomic::AtomicU32::new(0), std::sync::atomic::AtomicBool::new(false));
            fractadyne_gpu::render_export(device, queue, &r, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok().map(|x| x.pixels)
        };
        // The share of escaped pixels more than one 8-bit level apart, and the largest gap.
        let apart = |g: &[f32], c: &[Option<[f64; 3]>]| -> (f64, f64) {
            let (mut n, mut bad, mut worst) = (0usize, 0usize, 0.0f64);
            for (px, want) in g.chunks_exact(4).zip(c) {
                let Some(want) = want else { continue };
                let d = (0..3).map(|k| (px[k] as f64 - want[k]).abs() * 255.0).fold(0.0, f64::max);
                n += 1;
                worst = worst.max(d);
                bad += (d > 1.0) as usize;
            }
            (bad as f64 / n.max(1) as f64, worst)
        };
        let cases: Vec<(Transfer, Wrap, u32, (Transfer, Wrap, u32))> = Transfer::ALL
            .iter()
            .enumerate()
            .map(|(i, &t)| (t, Wrap::Repeat, 0, (Transfer::ALL[(i + 1) % Transfer::ALL.len()], Wrap::Repeat, 0)))
            .chain([
                (Transfer::Sqrt, Wrap::Mirror, 0, (Transfer::Sqrt, Wrap::Repeat, 0)),
                (Transfer::Sqrt, Wrap::Clamp, 0, (Transfer::Sqrt, Wrap::Repeat, 0)),
                (Transfer::Linear, Wrap::Repeat, 6, (Transfer::Linear, Wrap::Repeat, 0)),
                (Transfer::Log, Wrap::Mirror, 4, (Transfer::Log, Wrap::Mirror, 0)),
            ])
            .collect();
        let mut curves = (true, Vec::new());
        let mut wraps = (true, Vec::new());
        for (t, wrap, steps, (ct, cw, cs)) in cases {
            let name = format!("{}{}{}", t.key(), if wrap == Wrap::Repeat { String::new() } else { format!(" {}", wrap.key()) }, if steps > 0 { format!(" {steps} steps") } else { String::new() });
            let (ok, line) = match gpu(t, wrap, steps) {
                Some(g) if escaped.len() > 1000 => {
                    let (bad, worst) = apart(&g, &cpu(t, wrap, steps));
                    let (control, _) = apart(&g, &cpu(ct, cw, cs));
                    (bad <= 0.005 && control >= 0.05, format!("{name}: {:.2}% apart (max {worst:.2} levels), control {:.0}%", bad * 100.0, control * 100.0))
                }
                _ => (false, format!("{name}: no render, or {} escaped px", escaped.len())),
            };
            let slot = if wrap == Wrap::Repeat && steps == 0 { &mut curves } else { &mut wraps };
            slot.0 &= ok;
            slot.1.push(line);
        }
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "export",
            name: "every palette map curve is its definition".into(),
            params: format!("the coloring-method tour's point at 1e10x, {w}x{h}, ss 1, point sampled, unity; the frame's escape range [{lo:.1}, {hi:.1}] fitted to {sweeps} sweeps; each against `Transfer::apply` over the count lane, the next curve's as the control"),
            result: curves.1.join("; "),
            threshold: "at most 0.5% of the escaped pixels more than 1 level apart; the control 5% or more",
            pass: curves.0,
        });
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "export",
            name: "the palette's wraps and steps are their definitions".into(),
            params: "as above; mirror and clamp under sqrt, 6 steps under linear, 4 steps of a mirrored log map; `wrap_coord` over the count lane, Repeat or no steps as the control".to_string(),
            result: wraps.1.join("; "),
            threshold: "at most 0.5% of the escaped pixels more than 1 level apart; the control 5% or more",
            pass: wraps.0,
        });
    }
}
