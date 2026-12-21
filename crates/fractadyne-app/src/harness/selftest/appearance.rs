//! The self-test group `appearance` (`--selftest-filter appearance`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    pub(super) fn group_appearance(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        let (aw, ah) = (480u32, 270u32);
        // One view with interior, exterior and filament in frame, so every method has
        // something to color. Shallow on purpose: this is about coloring, not depth.
        let render = |app: &mut Self, dev: &eframe::wgpu::Device, q: &eframe::wgpu::Queue|
         -> Option<Vec<u8>> {
            let mut vp = Viewport::new(aw as f64, ah as f64);
            vp.set_center_mag(
                fractadyne_core::BigFloat::from_f64(-0.743_643_887_037_15, 64),
                fractadyne_core::BigFloat::from_f64(0.131_825_904_205_31, 64),
                2.0e3,
            );
            let req = app.current_export_request_for(&vp, false);
            let progress = std::sync::atomic::AtomicU32::new(0);
            let cancel = std::sync::atomic::AtomicBool::new(false);
            fractadyne_gpu::render_export(dev, q, &req, &progress, &cancel).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export")).ok()
                .map(|r| fractadyne_export::to_srgb8_dithered(&r.pixels, r.width))
        };

        // Pin everything that is not the variable under test.
        self.fractal = crate::FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.dual = false;
        self.render_cfg.auto_iter = false;
        self.render_cfg.max_iter = 2_000;
        self.render_cfg.aa = 1;
        self.coloring.use_custom_palette = false;
        self.coloring.use_binary = false;
        self.coloring.use_duotone = false;
        self.coloring.cycle = 0.27;
        self.coloring.offset = 0.1;
        self.anim.palette_anim = crate::PaletteAnim::Off;
        self.effects.light = false;
        self.effects.de = false;

        // --- color methods, steps 48-53 ---
        let mut frames: Vec<(String, Vec<u8>)> = Vec::new();
        for m in crate::ColorMethod::ALL {
            self.coloring.color_method = m;
            match render(self, device, queue) {
                Some(px) => frames.push((m.label().to_string(), px)),
                None => push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "appearance",
                    name: format!("method renders — {}", m.label()),
                    params: format!("{aw}x{ah}"),
                    result: "render_export failed".into(),
                    threshold: "must render",
                    pass: false,
                }),
            }
        }
        for (name, px) in &frames {
            let (sd, b) = frame::coherence(px);
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "appearance",
                name: format!("method coherent — {name}"),
                params: format!("{aw}x{ah}"),
                result: format!("stddev {sd:.1}, {b} buckets"),
                threshold: "stddev ≥ 6, ≥ 3 buckets",
                pass: frame::coherent(px),
            });
        }
        // Every pair, not just neighbors: two methods collapsing onto each other is the
        // defect, and which two is not predictable.
        let mut worst = (f64::INFINITY, String::new());
        for i in 0..frames.len() {
            for j in (i + 1)..frames.len() {
                let d = frame::distance(&frames[i].1, &frames[j].1);
                if d < worst.0 {
                    worst = (d, format!("{} vs {}", frames[i].0, frames[j].0));
                }
            }
        }
        if !frames.is_empty() {
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "appearance",
                name: "colour methods are all different".into(),
                params: format!("{} methods, {} pairs", frames.len(), frames.len() * (frames.len() - 1) / 2),
                result: format!("closest pair {} at meanΔ {:.2}", worst.1, worst.0),
                threshold: "meanΔ ≥ 1.0 for every pair",
                pass: worst.0 >= 1.0,
            });
        }
        self.coloring.color_method = crate::ColorMethod::Smooth;

        // --- palettes, step 54 ---
        // ⚠A breadcrumb per palette and per row of the comparison: the whole check runs for
        // tens of seconds, and with no activity for that long the watchdog may log a "possible
        // hang" (it did on 2026-10-28, failing a run's logcheck with every check passing).
        // Each frame is judged coherent as it renders and kept only as its signature: 190
        // palettes make 17,955 pairs, and frame against frame that took minutes (and held
        // every frame). A pair the signatures call different is different (`frame::signature`).
        const SIGNATURE_RUNS: usize = 4800;
        let presets = fractadyne_color::PRESETS.len();
        let mut pal: Vec<(String, Vec<f32>)> = Vec::new();
        let mut pcoherent = true;
        for (i, name) in fractadyne_color::PRESETS.iter().enumerate() {
            self.coloring.palette_idx = i;
            if let Some(px) = render(self, device, queue) {
                pcoherent &= frame::coherent(&px);
                pal.push((name.name.to_string(), frame::signature(&px, SIGNATURE_RUNS)));
            }
            crate::diag::breadcrumb(format!("selftest: palette {}/{presets} rendered", i + 1));
        }
        let mut pworst = (f64::INFINITY, String::new());
        for i in 0..pal.len() {
            crate::diag::breadcrumb(format!("selftest: palette {}/{} compared", i + 1, pal.len()));
            for j in (i + 1)..pal.len() {
                let d = frame::signature_distance(&pal[i].1, &pal[j].1);
                if d < pworst.0 {
                    pworst = (d, format!("{} vs {}", pal[i].0, pal[j].0));
                }
            }
        }
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "appearance",
            name: "palettes are all different and coherent".into(),
            params: format!("{} of {presets} palettes rendered", pal.len()),
            result: format!("closest pair {} at signature meanΔ {:.2}; all coherent: {pcoherent}", pworst.1, pworst.0),
            threshold: "every palette renders, coherent; signature meanΔ ≥ 1.0 for every pair (at most the frames' meanΔ)",
            pass: pal.len() == presets && pcoherent && pworst.0 >= 1.0,
        });
        self.coloring.palette_idx = 0;

        // --- controls that must visibly do something, steps 55-57 and 60-62 ---
        // Each is a differential against the same baseline, with BOTH sides required coherent.
        // ⚠NOT exercised here: "Log color scale" and "Normalize deep colors" reach the
        // image only through the LIVE normalized mapping. `render_export` does not
        // normalize unless asked, so toggling either against this path reports a
        // byte-identical frame - measured, meanΔ 0.00 - and a check built on it would
        // be green and vacuous. Checklist steps 29, 30 and 57 need the live path; see
        // design/checklist-automation.md.
        self.coloring.transfer = fractadyne_core::coloring::Transfer::Linear;
        self.coloring.normalize_live = false;
        let base = render(self, device, queue);
        type Toggle<'a> = (&'a str, Box<dyn Fn(&mut FractadyneApp)>, Box<dyn Fn(&mut FractadyneApp)>);
        let toggles: Vec<Toggle> = vec![
            ("cycle slider",
                Box::new(|a: &mut Self| a.coloring.cycle = 0.8),
                Box::new(|a: &mut Self| a.coloring.cycle = 0.27)),
            ("offset slider",
                Box::new(|a: &mut Self| a.coloring.offset = 0.6),
                Box::new(|a: &mut Self| a.coloring.offset = 0.1)),
            ("divide iterations",
                Box::new(|a: &mut Self| a.coloring.iter_div = 8),
                Box::new(|a: &mut Self| a.coloring.iter_div = 1)),
            ("binary (set)",
                Box::new(|a: &mut Self| a.coloring.use_binary = true),
                Box::new(|a: &mut Self| a.coloring.use_binary = false)),
            ("duotone",
                Box::new(|a: &mut Self| a.coloring.use_duotone = true),
                Box::new(|a: &mut Self| a.coloring.use_duotone = false)),
            ("3D relief lighting",
                Box::new(|a: &mut Self| a.effects.light = true),
                Box::new(|a: &mut Self| a.effects.light = false)),
            ("distance glow",
                Box::new(|a: &mut Self| a.effects.de = true),
                Box::new(|a: &mut Self| a.effects.de = false)),
        ];

        if let Some(base) = base {
            let base_ok = frame::coherent(&base);
            for (name, on, off) in toggles {
                on(self);
                let got = render(self, device, queue);
                off(self);
                let (result, pass) = match got {
                    Some(px) => {
                        let d = frame::distance(&base, &px);
                        let ok = frame::coherent(&px);
                        let (sd, b) = frame::coherence(&px);
                        (
                            format!("meanΔ {d:.2} vs baseline; stddev {sd:.1}, {b} buckets, coherent: {ok}"),
                            base_ok && ok && d >= 1.0,
                        )
                    }
                    None => ("render_export failed".to_string(), false),
                };
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "appearance",
                    name: format!("control changes the image — {name}"),
                    params: format!("{aw}x{ah}, both frames must be coherent"),
                    result,
                    threshold: "meanΔ ≥ 1.0",
                    pass,
                });
            }
        }
        // --- negative control for the coherence predicate ---
        // Every check above leans on `coherent`. A predicate that accepted anything would
        // make all of them vacuous while reporting a clean run, so prove the other end:
        // one iteration escapes every pixel at once and must render a FLAT frame, and
        // `coherent` must reject it.
        let iter_was = self.render_cfg.max_iter;
        self.render_cfg.max_iter = 1;
        let flat = render(self, device, queue);
        self.render_cfg.max_iter = iter_was;
        if let Some(px) = flat {
            let (sd, b) = frame::coherence(&px);
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "appearance",
                name: "the flat-frame control is rejected".into(),
                params: "max_iter = 1, so every pixel escapes immediately".into(),
                result: format!("stddev {sd:.1}, {b} buckets — coherent: {}", frame::coherent(&px)),
                threshold: "must NOT be judged coherent",
                pass: !frame::coherent(&px),
            });
        }

        // --- anti-aliasing, step 66 ---
        // Supersampling must visibly soften edges. Measured as the mean luma step between
        // horizontally adjacent pixels: aliased edges are hard jumps, a resolved edge is a
        // ramp. Both frames must be coherent, so this cannot pass by rendering nothing.
        //
        // ⚠The supersampling of an EXPORT comes from `export.ss`, not `render_cfg.aa` -
        // that one drives the live view. Written against `aa` first, this check reported
        // an identical edge measure at 1x and 2x, to two decimal places, because nothing
        // it set ever reached the renderer. An unchanged number is the shape of a check
        // that cannot fail, not of a feature that does nothing.
        let ss_was = self.export.ss;
        self.export.ss = 1;
        let aa1 = render(self, device, queue);
        self.export.ss = 2;
        let aa2 = render(self, device, queue);
        self.export.ss = ss_was;
        if let (Some(a), Some(b)) = (aa1, aa2) {
            let (e1, e2) = (frame::neighbour_step(&a, aw), frame::neighbour_step(&b, aw));
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "appearance",
                name: "supersampling softens edges".into(),
                params: format!("{aw}x{ah}, export ss 1x vs 2x"),
                result: format!("edge step {e1:.2} -> {e2:.2}"),
                threshold: "2x strictly lower, both coherent",
                pass: frame::coherent(&a) && frame::coherent(&b) && e2 < e1,
            });
        }
    }
}
