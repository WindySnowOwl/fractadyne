//! The self-test group `worker` (`--selftest-filter worker`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ⭐⭐A SECOND GPU'S SAMPLE (`gpu_worker`, design/multi-gpu-live.md L2). The live view folds
    // supersampling samples rendered on another device into its running average, so a sample
    // must not depend on the device that made it. The rig is a TWIN device on this adapter:
    // the worker's own instance, device, queue and thread, through the export renderer, must
    // give the bytes this device gives for the same jittered request. Two controls keep it
    // honest, because each claim has a vacuous way to pass:
    // - the jitter must change the picture (a twin that ignored it would agree about an
    //   unjittered frame, and every sample of a run would be the same sample);
    // - a whole-pixel jitter must be a whole-pixel SHIFT: the units and sign the live view
    //   uses (`px_offset = jitter · ss`), through the iterate AND the color pass.
    pub(super) fn group_worker(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        use std::sync::atomic::{AtomicBool, AtomicU32};
        const WW: u32 = 192;
        const WH: u32 = 120;
        let mag = 1.0e30;
        let mut vp = Viewport::new(WW as f64, WH as f64);
        vp.center_x = fractadyne_core::parse_bf(CRX).unwrap();
        vp.center_y = fractadyne_core::parse_bf(CRY).unwrap();
        vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (WH as f64 * mag));
        vp.precision = fractadyne_core::precision_for_magnification(mag);
        let saved_iter = self.render_cfg.max_iter;
        let saved_auto = self.render_cfg.auto_iter;
        let saved_method = self.coloring.color_method;
        self.render_cfg.max_iter = 20_000;
        self.render_cfg.auto_iter = false;
        self.coloring.color_method = crate::ColorMethod::Smooth;
        let mut req = self.current_export_request_for(&vp, false);
        self.render_cfg.max_iter = saved_iter;
        self.render_cfg.auto_iter = saved_auto;
        self.coloring.color_method = saved_method;
        req.width = WW;
        req.height = WH;
        req.ss = 2;
        req.jitter = [0.31, -0.22];
        let progress = AtomicU32::new(0);
        let cancel = AtomicBool::new(false);
        let bit_exact = |a: &[f32], b: &[f32]| -> usize {
            a.iter().zip(b).filter(|(x, y)| x.to_bits() != y.to_bits()).count()
        };
        let local = |r: &fractadyne_gpu::ExportRequest| {
            fractadyne_gpu::render_export(device, queue, r, &progress, &cancel)
                .map_err(|e| crate::harness::selftest::gpu_error(&e, "render_export, worker case"))
                .ok()
        };
        let mine = local(&req).map(crate::gpu_worker::sample_of);
        let worker = self
            .render_state
            .as_ref()
            .map(|rs| rs.adapter.get_info())
            .ok_or_else(|| "no window adapter".to_string())
            .and_then(|info| crate::gpu_worker::Worker::spawn("same", &info));
        // One job of run `run`, waited for: its sample, `None` if it was canceled, or why not.
        type Answer = Result<Option<std::sync::Arc<fractadyne_gpu::AccumSample>>, String>;
        let ask = |wk: &crate::gpu_worker::Worker, run: u64| -> Answer {
            if !wk.submit(crate::gpu_worker::Job { view: 0, run, index: 1, req: req.clone() }) {
                return Err("the worker refused the job".into());
            }
            let t0 = std::time::Instant::now();
            loop {
                if let Some(d) = wk.try_recv() {
                    return d.err.map_or(Ok(d.sample), Err);
                }
                if t0.elapsed().as_secs() > 120 {
                    return Err("no answer in 120 s".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        let theirs = worker
            .as_ref()
            .map_err(|e| e.clone())
            .and_then(|wk| ask(wk, 1)?.ok_or_else(|| "cancelled".to_string()));
        let (pass, result) = match (&mine, &theirs) {
            (Some(m), Ok(t)) if m.rgba.len() == t.rgba.len() && [m.width, m.height] == [t.width, t.height] => {
                let diffs = bit_exact(&m.rgba, &t.rgba);
                (diffs == 0, format!("{diffs} of {} channels differ ({}×{})", m.rgba.len(), t.width, t.height))
            }
            (_, Err(e)) => (false, format!("the worker did not deliver: {e}")),
            _ => (false, "render failed, or the sizes differ".into()),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Worker",
            name: "a twin device's jittered sample is bit-identical".into(),
            params: format!("corpus07 1e30x, 20k iter, {WW}×{WH} ss 2, jitter (0.31, -0.22), mode {}", req.mode),
            result,
            threshold: "0 channels differ (bit for bit)",
            pass,
        });

        // Control 1: the jitter reaches the picture.
        let mut flat = req.clone();
        flat.jitter = [0.0, 0.0];
        let unjittered = local(&flat).map(crate::gpu_worker::sample_of);
        let (pass, result) = match (&mine, &unjittered) {
            (Some(m), Some(u)) if m.rgba.len() == u.rgba.len() => {
                let diffs = bit_exact(&m.rgba, &u.rgba);
                (diffs > 0, format!("{diffs} of {} channels differ from the unjittered frame", m.rgba.len()))
            }
            _ => (false, "render failed".into()),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Worker",
            name: "the jitter changes the sample (control)".into(),
            params: "the case above, jitter (0, 0)".into(),
            result,
            threshold: "some channels differ",
            pass,
        });

        // Control 2: jitter (1, 0) at ss 1 samples each pixel's right-hand neighbor. The edge
        // columns are left out: their color reads a neighbor one frame has and the other not.
        let mut a = req.clone();
        a.ss = 1;
        a.jitter = [0.0, 0.0];
        let mut b = a.clone();
        b.jitter = [1.0, 0.0];
        let (ra, rb) = (local(&a), local(&b));
        let (pass, result) = match (&ra, &rb) {
            (Some(ra), Some(rb)) if ra.pixels.len() == rb.pixels.len() => {
                let (w, h) = (ra.width as usize, ra.height as usize);
                let (mut shifted, mut aligned) = (0usize, 0usize);
                for y in 0..h {
                    for x in 1..w - 2 {
                        for k in 0..4 {
                            let bv = rb.pixels[(y * w + x) * 4 + k].to_bits();
                            shifted += (bv != ra.pixels[(y * w + x + 1) * 4 + k].to_bits()) as usize;
                            aligned += (bv != ra.pixels[(y * w + x) * 4 + k].to_bits()) as usize;
                        }
                    }
                }
                (
                    shifted == 0 && aligned > 0,
                    format!("{shifted} texels differ from the frame shifted one pixel ({aligned} from the unshifted)"),
                )
            }
            _ => (false, "render failed".into()),
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Worker",
            name: "a whole-pixel jitter is a whole-pixel shift (control)".into(),
            params: format!("corpus07 1e30x, {WW}×{WH} ss 1, jitter (1, 0) vs (0, 0)"),
            result,
            threshold: "0 differ shifted, some differ unshifted",
            pass,
        });

        // A canceled run's job answers without a sample, even when the cancel reaches the
        // worker before the job does (the app cancels on a run's reset, queued or rendering);
        // and the cancel does not stick: the next run's job renders.
        let say = |a: &Answer| match a {
            Ok(Some(_)) => "a sample".to_string(),
            Ok(None) => "no sample".to_string(),
            Err(e) => e.clone(),
        };
        let (pass, result) = match &worker {
            Err(e) => (false, format!("no worker: {e}")),
            Ok(wk) => {
                wk.cancel(0, 2);
                let (cancelled, next) = (ask(wk, 2), ask(wk, 3));
                (
                    matches!((&cancelled, &next), (Ok(None), Ok(Some(_)))),
                    format!("canceled run's job: {}; next run's job: {}", say(&cancelled), say(&next)),
                )
            }
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Worker",
            name: "a cancelled run's job answers without a sample; the next run's renders".into(),
            params: "the twin above, cancel(view 0, run 2) before run 2's job is sent".into(),
            result,
            threshold: "no sample, then a sample",
            pass,
        });

        // ⭐ONE STILL ACROSS DEVICES (design/multi-gpu.md Phase 2): split by tile between this
        // device and a twin, the image must be the bytes this device renders alone — the split
        // keeps the single device's tile grid (mode 2 step-bounded), and a tile's pixels depend
        // on nothing but the request. Control: both devices really rendered tiles (a split that
        // left everything to one would pass vacuously). Then the twin fails after one tile: its
        // tile goes back for this device, and the image must not change.
        let mut s = req.clone();
        s.jitter = [0.0, 0.0];
        s.tile_px_max = Some(48); // several tiles at 192×120
        let alone = local(&s);
        let twin = self
            .render_state
            .as_ref()
            .map(|rs| rs.adapter.get_info())
            .ok_or_else(|| "no window adapter".to_string())
            .and_then(|info| crate::gpu_worker::open_headless("same", &info, crate::gpu_choice::backends(), "fractadyne.selftest"));
        let split = |lose: Option<(usize, u32)>| -> Result<(fractadyne_gpu::ExportResult, Vec<fractadyne_gpu::DeviceShare>), String> {
            let t = twin.as_ref().map_err(|e| e.clone())?;
            // `together`: both devices set up before either takes a tile. Twelve small tiles
            // otherwise go to this device before the twin is ready ([12, 0] in ~0.5 s, with a
            // warm driver cache and a cold one, 2026-10-16/17; once in W5).
            fractadyne_gpu::render_export_multi_with(&[(device, queue), (&t.device, &t.queue)], &[0, t.compile_tag], &s, &progress, &cancel, lose, true)
                .map_err(|e| e.to_string())
        };
        for (lose, name, threshold) in [
            (None, "a still split across this device and a twin is bit-identical, both rendering", "0 channels differ; both devices rendered tiles"),
            (Some((1, 0)), "a split whose twin fails at its first tile hands it back, bit-identical", "0 channels differ; the twin stopped, every tile rendered"),
        ] {
            let (pass, result) = match (&alone, split(lose)) {
                (Some(a), Ok((r, shares))) if a.pixels.len() == r.pixels.len() => {
                    let diffs = bit_exact(&a.pixels, &r.pixels);
                    let tiles: Vec<u32> = shares.iter().map(|x| x.tiles).collect();
                    let ok = diffs == 0
                        && r.tiles_total == a.tiles_total
                        && a.tiles_total > 2
                        && match lose {
                            None => tiles.iter().all(|&k| k > 0),
                            Some(_) => shares[1].error.is_some() && tiles.iter().sum::<u32>() == a.tiles_total,
                        };
                    (ok, format!("{diffs} of {} channels differ; tiles per device {tiles:?} of {}{}", a.pixels.len(), a.tiles_total,
                        shares[1].error.as_ref().map_or(String::new(), |e| format!("; the twin stopped: {e}"))))
                }
                (_, Err(e)) => (false, format!("the split did not render: {e}")),
                _ => (false, "render failed, or the sizes differ".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Worker",
                name: name.into(),
                params: format!("corpus07 1e30x, 20k iter, {WW}×{WH} ss 2, 48-px tiles, mode {}", s.mode),
                result,
                threshold,
                pass,
            });
        }

        // ⭐THE ITERATION BUFFER ACROSS DEVICES (`render_iter_multi`), which a normalized export
        // (`--render --normalize --gpus`) colors once it has the whole frame's escape range.
        // Before it, such an export never split (2026-11-15, 17 of the kit's 35 scenes). Split
        // between this device and the twin, the buffer must be the one this device renders
        // alone (`render_iter_tiled`, the single-card path), bit for bit; control: both devices
        // rendered tiles.
        {
            let mut s1 = s.clone();
            s1.ss = 1;
            let alone = fractadyne_gpu::render_iter_tiled(device, queue, &s1, 20_000_000_000, None, None, None).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_tiled")).ok();
            let split = twin.as_ref().map_err(|e| e.clone()).and_then(|t| {
                fractadyne_gpu::render_iter_multi_with(&[(device, queue), (&t.device, &t.queue)], &[0, t.compile_tag], &s1, &progress, &cancel, true)
                    .map_err(|e| e.to_string())
            });
            let (pass, result) = match (&alone, &split) {
                (Some(a), Ok((r, shares))) if a.pixels.len() == r.pixels.len() => {
                    let diffs = bit_exact(&a.pixels, &r.pixels);
                    let tiles: Vec<u32> = shares.iter().map(|x| x.tiles).collect();
                    let escaped = a.pixels.chunks_exact(4).filter(|p| p[0] >= 0.0).count();
                    (
                        diffs == 0 && tiles.len() == 2 && tiles.iter().all(|&k| k > 0) && escaped > 0,
                        format!("{diffs} of {} channels differ; tiles per device {tiles:?}; {escaped} escaped px", a.pixels.len()),
                    )
                }
                (_, Err(e)) => (false, format!("the split did not render: {e}")),
                _ => (false, "render failed, or the sizes differ".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Worker",
                name: "an iteration buffer split across this device and a twin is bit-identical, both rendering".into(),
                params: format!("corpus07 1e30x, 20k iter, {WW}×{WH} ss 1, 48-px tiles, mode {}", s1.mode),
                result,
                threshold: "0 channels differ; both devices rendered tiles; some pixels escaped",
                pass,
            });
        }

        // ...and with the final angle carried (coloring plan D1: a normalized export with Angle
        // phase, Binary decomposition or the rays), against the single card's path for it
        // (`render_iter_tiled_aux`): the aux plane too, which a split did not read back, so such an
        // export rendered on the window's card alone. Control: the angle is there (pixels whose
        // aux lane w is not 0) and both devices rendered tiles.
        {
            let mut s2 = s.clone();
            s2.ss = 1;
            s2.orbit_stats = s2.orbit_stats.with(fractadyne_core::coloring::Stat::Angle);
            let alone = fractadyne_gpu::render_iter_tiled_aux(
                device,
                queue,
                &s2,
                20_000_000_000,
                None,
                None,
                None,
            ).map_err(|e| crate::harness::selftest::gpu_error(&e, "render_iter_tiled_aux")).ok();
            let split = twin.as_ref().map_err(|e| e.clone()).and_then(|t| {
                fractadyne_gpu::render_iter_multi_with(
                    &[(device, queue), (&t.device, &t.queue)],
                    &[0, t.compile_tag],
                    &s2,
                    &progress,
                    &cancel,
                    true,
                )
                .map_err(|e| e.to_string())
            });
            let (pass, result) = match (&alone, &split) {
                (Some(a), Ok((r, shares)))
                    if a.pixels.len() == r.pixels.len() && a.aux.len() == r.aux.len() =>
                {
                    let (dp, da) = (bit_exact(&a.pixels, &r.pixels), bit_exact(&a.aux, &r.aux));
                    let tiles: Vec<u32> = shares.iter().map(|x| x.tiles).collect();
                    let angles = a.aux.chunks_exact(4).filter(|p| p[3] != 0.0).count();
                    (
                        dp == 0 && da == 0 && tiles.len() == 2 && tiles.iter().all(|&k| k > 0) && angles > 0,
                        format!(
                            "{dp} of {} main and {da} of {} aux channels differ; tiles per device {tiles:?}; {angles} px with an angle",
                            a.pixels.len(),
                            a.aux.len()
                        ),
                    )
                }
                (Some(a), Ok((r, _))) => (
                    false,
                    format!(
                        "sizes differ: main {} and {}, aux {} and {}",
                        a.pixels.len(),
                        r.pixels.len(),
                        a.aux.len(),
                        r.aux.len()
                    ),
                ),
                (_, Err(e)) => (false, format!("the split did not render: {e}")),
                _ => (false, "the single card's render failed".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Worker",
                name: "an iteration buffer with the final angle split across this device and a twin is bit-identical, its aux plane too"
                    .into(),
                params: format!("corpus07 1e30x, 20k iter, {WW}×{WH} ss 1, 48-px tiles, mode {}, the final angle carried", s2.mode),
                result,
                threshold: "0 main and 0 aux channels differ; both devices rendered tiles; some pixels have an angle",
                pass,
            });
        }

        // ⭐THE SECOND DEVICE'S SHORT PASSES (`ExportRequest::pass_ms`, `WORKER_PASS_MS`). Its settle
        // samples run with a pass target so that, on a card it shares with the window or the
        // desktop, no pass holds up a present; where passes split never changes a pixel, so the
        // sample must be the one the export's own sizing renders. Both pass shapes it can take: the
        // deep view above (step-bounded passes) and a df32 view (chunk windows). Control: the
        // target reached the renderer — it took MORE passes (a target that changed nothing would
        // pass the identity check vacuously).
        {
            let mut vp = Viewport::new(WW as f64, WH as f64);
            vp.center_x = fractadyne_core::parse_bf(SX).unwrap();
            vp.center_y = fractadyne_core::parse_bf(SY).unwrap();
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (WH as f64 * 1.0e8));
            vp.precision = fractadyne_core::precision_for_magnification(1.0e8);
            let saved = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.coloring.color_method);
            self.render_cfg.max_iter = 200_000;
            self.render_cfg.auto_iter = false;
            self.coloring.color_method = crate::ColorMethod::Smooth;
            let mut df = self.current_export_request_for(&vp, false);
            (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.coloring.color_method) = saved;
            df.width = WW;
            df.height = WH;
            df.ss = 2;
            for (label, base) in [("floatexp 1e30x, step-bounded", req.clone()), ("df32 1e8x, chunk windows", df)] {
                let mut short = base.clone();
                short.pass_ms = Some(1.0);
                let (pass, result) = match (local(&base), local(&short)) {
                    (Some(a), Some(b)) if a.pixels.len() == b.pixels.len() => {
                        let diffs = bit_exact(&a.pixels, &b.pixels);
                        (
                            diffs == 0 && b.chunk_passes > a.chunk_passes,
                            format!(
                                "{diffs} of {} channels differ; {} passes against {} (longest {:.1} ms against {:.1})",
                                a.pixels.len(),
                                b.chunk_passes,
                                a.chunk_passes,
                                b.max_dispatch_ms,
                                a.max_dispatch_ms
                            ),
                        )
                    }
                    _ => (false, "render failed, or the sizes differ".into()),
                };
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Worker",
                    name: format!("a pass target changes no pixel, and shortens the passes ({label})"),
                    params: format!("{WW}×{WH} ss 2, mode {}, pass_ms 1 against the export's own sizing", base.mode),
                    result,
                    threshold: "0 channels differ; more passes",
                    pass,
                });
            }
        }

        // ⭐THE LIVE RENDERER ON ANOTHER DEVICE (design/multi-gpu-live.md L3). A motion refresh
        // from a second GPU is adopted as the window's frozen frame, so it must be the frame the
        // window's device renders from the same params, and the export renderer is not that
        // frame (a separately compiled program, a few hundred pixels apart). `LiveTwin` runs the
        // window's own `prepare` headless: one on this device and one on the twin are given the
        // app's own params for a deep view (`build_params`), one pass and then a chunked walk,
        // and must agree bit for bit in both planes. The G-buffer then crosses: adopted into a
        // view on this device it must read back unchanged, and the next frame at the same key
        // must not iterate it again. Controls: the frame really is this view's (escaped texels,
        // and a one-pixel jitter changes it).
        {
            const LW: u32 = 192;
            const LH: u32 = 120;
            const LITER: u32 = 20_000;
            let saved_vp = self.viewport.clone();
            let saved = (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.coloring.color_method);
            // ⛔⭐`build_params` mutates far more frame state than any list of fields would
            // catch — the thumbnail check above leaked twice that way, and the first build of
            // this one failed "unmeasured budget bounds the FIRST dispatch" (a chunked 244 became
            // an unchunked 256, 3.998e8 → 4.195e8 steps). So it runs on a FRESH frame state (the
            // device's capabilities copied in), a cold reference cache and no build in flight,
            // and the session's are put back whole afterwards.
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
            self.render_cfg.max_iter = LITER;
            self.render_cfg.auto_iter = false;
            self.coloring.color_method = crate::ColorMethod::Smooth;
            self.viewport.set_size(LW as f64, LH as f64);
            self.viewport.set_center_log2mag(
                fractadyne_core::parse_bf(CRX).unwrap(),
                fractadyne_core::parse_bf(CRY).unwrap(),
                100.0, // 1.3e30×: floatexp (mode 2), the chunked mode
            );
            let live = |app: &mut Self| {
                app.perf.frame_idx += 1;
                let center_bf = [app.viewport.center_x.clone(), app.viewport.center_y.clone()];
                let center = app.viewport.center_f64();
                let span = app.viewport.complex_span_fe();
                let mag = app.viewport.magnification();
                let l2 = app.viewport.log2_magnification();
                app.build_params(center_bf, center, span, mag, l2, app.fractal, false, LITER, false, 1, [LW, LH], 0, None)
            };
            let mut warm = 0;
            while self.ref_cache[0].ref_pt.is_none() && warm < 400 {
                let _ = live(self);
                std::thread::sleep(std::time::Duration::from_millis(10));
                warm += 1;
            }
            let have_ref = self.ref_cache[0].ref_pt.is_some();
            let pr = live(self);
            self.viewport = saved_vp;
            (self.render_cfg.max_iter, self.render_cfg.auto_iter, self.coloring.color_method) = saved;
            self.perf = saved_perf;
            self.ref_cache = saved_cache;
            self.recompute_rx = saved_rx;

            // The frame's own params, as a whole frame at its full size (the app's walk state —
            // tile, chunk window, split, reprojection — is set per pass below).
            let mut base = pr.headless();
            base.tile = None;
            base.chunk_range = None;
            base.chunk_idx = 0;
            base.split = [1, 0];
            base.ss = 1;
            base.jitter = [0.0, 0.0];
            base.resolution = [LW, LH];
            let max_iter = base.max_iter;
            let render = |dev: &eframe::wgpu::Device, q: &eframe::wgpu::Queue, passes: &[fractadyne_gpu::MandelbrotParams]| -> Result<fractadyne_gpu::GBuffer, String> {
                let mut t = fractadyne_gpu::LiveTwin::new(dev, q);
                for p in passes {
                    t.frame(dev, q, p).map_err(|e| e.to_string())?;
                }
                t.gbuffer(dev, q, base.view_id, true).map_err(|e| e.to_string())
            };
            let on_twin = |passes: &[fractadyne_gpu::MandelbrotParams]| -> Result<fractadyne_gpu::GBuffer, String> {
                let t = twin.as_ref().map_err(|e| e.clone())?;
                render(&t.device, &t.queue, passes)
            };
            let differ = |a: &fractadyne_gpu::GBuffer, b: &fractadyne_gpu::GBuffer| -> Option<usize> {
                ([a.width, a.height] == [b.width, b.height] && a.iter.len() == b.iter.len() && a.aux.len() == b.aux.len())
                    .then(|| bit_exact(&a.iter, &b.iter) + bit_exact(&a.aux, &b.aux))
            };
            let escaped = |g: &fractadyne_gpu::GBuffer| g.iter.chunks(4).filter(|t| t[0] >= 0.0).count();
            let one = [base.clone()];
            let here_one = render(device, queue, &one);
            // The walk's windows end INSIDE this frame's escapes (the quintiles of the one-pass
            // frame's counts), so pixels pause and resume from state; then the rest of the
            // limit, then the walk's empty tail. (Fifths of the limit ended past every pixel's
            // escape here: a walk that paused nothing, which the check below now refuses.)
            let mut counts: Vec<f32> = here_one
                .as_ref()
                .map(|g| g.iter.chunks(4).map(|t| t[0]).filter(|v| *v >= 0.0).collect())
                .unwrap_or_default();
            counts.sort_by(|a, b| a.total_cmp(b));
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
            let here_walk = render(device, queue, &walk);
            let twin_one = on_twin(&one);
            let twin_walk = on_twin(&walk);
            let params = format!(
                "corpus07 1.3e30x, {max_iter} iter, {LW}×{LH}, mode {}, the app's params; walk {:?} + tail",
                base.mode,
                walk.iter().filter_map(|p| p.chunk_range).filter(|r| r[0] < r[1]).map(|r| r[1]).collect::<Vec<_>>()
            );
            // A walk is only a walk if pixels pause in it: some must escape after the first window.
            let paused = |g: &fractadyne_gpu::GBuffer| g.iter.chunks(4).filter(|t| t[0] > step as f32).count();
            let walk_note = match (&here_walk, &here_one) {
                (Ok(w), Ok(o)) => format!(
                    "; {} escaped after the first window; the walk and the one pass differ in {} channels here",
                    paused(w),
                    differ(w, o).map_or("all".to_string(), |d| d.to_string())
                ),
                _ => String::new(),
            };
            for (name, here, there, walked) in [
                ("a live frame on a twin device is bit-identical (one pass)", &here_one, &twin_one, false),
                ("a live chunked walk on a twin device is bit-identical", &here_walk, &twin_walk, true),
            ] {
                let (pass, result) = match (here, there) {
                    (Ok(a), Ok(b)) => match differ(a, b) {
                        Some(d) => (
                            d == 0 && have_ref && base.mode == 2 && (!walked || paused(a) > 0),
                            format!(
                                "{d} of {} channels differ; {} of {} texels escaped{}",
                                a.iter.len() * 2,
                                escaped(a),
                                a.iter.len() / 4,
                                if walked { walk_note.as_str() } else { "" }
                            ),
                        ),
                        None => (false, format!("sizes differ: {}×{} and {}×{}", a.width, a.height, b.width, b.height)),
                    },
                    (Err(e), _) => (false, format!("this device: {e}")),
                    (_, Err(e)) => (false, format!("the twin: {e}")),
                };
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Worker",
                    name: name.into(),
                    params: params.clone(),
                    result: if have_ref { result } else { format!("{result}; the reference never arrived") },
                    threshold: "0 channels differ (iter + aux planes), mode 2; a walk pauses pixels",
                    pass,
                });
            }

            // The worker's own walk (`LiveTwin::walk`): a mode-2 walk runs STEP-BOUNDED passes,
            // each pixel stopped after a number of steps rather than at an iteration, so its
            // pixels pause at different iterations, unlike any window walk. It must still be the
            // chunked walk's frame bit for bit. A 1 ms pass target makes the first pass's cap a
            // few dozen steps here, so the walk takes many passes and pauses pixels in each.
            let stepped = twin.as_ref().map_err(|e| e.clone()).and_then(|t| {
                let mut lt = fractadyne_gpu::LiveTwin::new(&t.device, &t.queue);
                let mut pricer = fractadyne_gpu::WalkPricer::default().with_pass_ms(1.0);
                let stats = lt.walk(&t.device, &t.queue, &base, &mut pricer, &|| false).map_err(|e| e.to_string())?;
                let g = lt.gbuffer(&t.device, &t.queue, base.view_id, true).map_err(|e| e.to_string())?;
                Ok((g, stats))
            });
            let (pass, result) = match (&here_walk, &stepped) {
                (Ok(a), Ok((b, stats))) => match differ(a, b) {
                    Some(d) => (
                        d == 0 && have_ref && base.mode == 2 && stats.passes >= 3,
                        format!(
                            "{d} of {} channels differ from the chunked walk; {} passes, longest {:.1} ms; {} of {} texels escaped",
                            a.iter.len() * 2,
                            stats.passes,
                            stats.max_pass_ms,
                            escaped(b),
                            b.iter.len() / 4
                        ),
                    ),
                    None => (false, format!("sizes differ: {}×{} and {}×{}", a.width, a.height, b.width, b.height)),
                },
                (Err(e), _) => (false, format!("this device: {e}")),
                (_, Err(e)) => (false, format!("the twin: {e}")),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Worker",
                name: "a worker's step-bounded walk is the chunked walk's frame, bit-identical".into(),
                params: format!("corpus07 1.3e30x, {max_iter} iter, {LW}×{LH}, mode {}; LiveTwin::walk at a 1 ms pass target", base.mode),
                result: if have_ref { result } else { format!("{result}; the reference never arrived") },
                threshold: "0 channels differ (iter + aux planes), mode 2; at least 3 passes",
                pass,
            });

            // Control: the frame is this view's — escaped texels, and a whole-pixel jitter moves it.
            let mut shifted = base.clone();
            shifted.jitter = [1.0, 0.0];
            let here_shifted = render(device, queue, &[shifted]);
            let (pass, result) = match (&here_one, &here_shifted) {
                (Ok(a), Ok(b)) => {
                    let d = differ(a, b).unwrap_or(0);
                    (d > 0 && escaped(a) > 0, format!("{} texels escaped; {d} channels differ from the frame jittered one pixel", escaped(a)))
                }
                _ => (false, "render failed".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Worker",
                name: "the twins drew this view (control)".into(),
                params: "the one-pass frame above, and it at jitter (1, 0)".into(),
                result,
                threshold: "some escaped; some differ",
                pass,
            });

            // Adoption: the twin's walk installed in a view on this device reads back unchanged;
            // and a frame adopted under these params is not iterated again at the same key (a
            // DIFFERENT frame, the jittered one, is adopted, so a re-render would show).
            let (pass, result) = match (&twin_walk, &here_shifted) {
                (Ok(g), Ok(other)) => {
                    let adopt = |g: &fractadyne_gpu::GBuffer, then: &[fractadyne_gpu::MandelbrotParams]| -> Result<fractadyne_gpu::GBuffer, String> {
                        let mut t = fractadyne_gpu::LiveTwin::new(device, queue);
                        let mut p = base.clone();
                        p.adopt = fractadyne_gpu::AdoptFrame::upload(device, g).map(std::sync::Arc::new);
                        t.frame(device, queue, &p).map_err(|e| e.to_string())?;
                        for p in then {
                            t.frame(device, queue, p).map_err(|e| e.to_string())?;
                        }
                        t.gbuffer(device, queue, base.view_id, true).map_err(|e| e.to_string())
                    };
                    match (adopt(g, &[]), adopt(other, &one)) {
                        (Ok(a), Ok(b)) => {
                            let (da, db) = (differ(g, &a), differ(other, &b));
                            (
                                da == Some(0) && db == Some(0),
                                format!(
                                    "adopted walk: {} channels differ; adopted jittered frame after a frame at its key: {}",
                                    da.map_or("size differs".to_string(), |d| d.to_string()),
                                    db.map_or("size differs".to_string(), |d| d.to_string()),
                                ),
                            )
                        }
                        (Err(e), _) | (_, Err(e)) => (false, e),
                    }
                }
                _ => (false, "the frames to adopt did not render".into()),
            };
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Worker",
                name: "a twin's frame adopted here reads back unchanged and is not re-iterated".into(),
                params: "the twin's walk above; the jittered frame adopted under the unjittered params".into(),
                result,
                threshold: "0 channels differ, both",
                pass,
            });
        }

        // ⭐A LIVE WALK WITH MASSES (design/masses.md §14). The live view's chunk passes compile the
        // masses' term in (`prepare_masses_chunk_now`: the three-target pass in the df32 band, the
        // four-target one in floatexp), so a frame with masses walked in windows must be its one
        // pass bit for bit, as the plain frame above is. The app's own params with masses
        // (`build_params`, on a reference the live view built with them: §13's view B, a pull with
        // a swirl and a push under 1/r²); the windows end inside the frame's escapes. ⛔A walk run by
        // the plain chunk pass, which has no term, is not its one pass, which has it. The df32 band
        // stays df32 with masses (`band_bla_if`): the mode is checked. Control: the same frame
        // without the masses differs.
        {
            use fractadyne_core::masses::{Falloff, Mass, Masses};
            const LW: u32 = 192;
            const LH: u32 = 120;
            const LITER: u32 = 6_000;
            const BX: &str = "-0.5";
            const BY: &str = "0.2633228579910103617437184778542448933061656316795";
            // With momentum 0.6 view B's center escapes within a few steps (the momentum tears
            // most of the set away): a point on the boundary of the map WITH that momentum
            // (design/masses.md §17, found in 60 digits), where pixels run long and some stay.
            // ⛔Its real part exact in binary: a short decimal reads at 64 bits here (`parse_bf`),
            // 1e-20 from the decimal the truth means, another place at 1e30x.
            const MX: &str = "-1.125";
            const MY: &str = "0.037362501044858364985462331468134419203518399534723";
            let masses = Masses::new(
                [
                    Mass {
                        x: 0.35,
                        y: 0.0,
                        pull: 0.05,
                        swirl: 0.02,
                        soft: 0.05,
                    },
                    Mass {
                        x: -0.7,
                        y: 0.45,
                        pull: -0.04,
                        swirl: -0.03,
                        soft: 0.05,
                    },
                ],
                Falloff::Space,
                0.0,
            );
            // The band with BLA on, which stays df32 with masses and takes no tree
            // (`band_bla_if`, design/masses.md §16 item 3); floatexp at 1e30x with their tree; and
            // both again with momentum (§17), whose δv the walks carry between their passes in the
            // derivative's state, and whose frames take no tree but the reference's V samples.
            for (label, log2mag, mode, bla, mu, (cx, cy)) in [
                ("df32 1e10x", 33.22, 0u32, true, 0.0, (BX, BY)),
                (
                    "floatexp 1e30x, with the masses' tree",
                    99.66,
                    2u32,
                    true,
                    0.0,
                    (BX, BY),
                ),
                (
                    "df32 1e10x, with momentum 0.6",
                    33.22,
                    0u32,
                    true,
                    0.6,
                    (MX, MY),
                ),
                (
                    "floatexp 1e30x, with momentum 0.6",
                    99.66,
                    2u32,
                    true,
                    0.6,
                    (MX, MY),
                ),
            ] {
                let masses = Masses::new(masses.list().to_vec(), masses.falloff, mu);
                // A fresh frame state, a cold reference cache and no build in flight, the
                // session's put back whole afterwards, as the live twin's check above does.
                let saved_vp = self.viewport.clone();
                let saved = (
                    self.render_cfg.max_iter,
                    self.render_cfg.auto_iter,
                    self.coloring.color_method,
                    self.render_cfg.use_bla,
                );
                self.render_cfg.use_bla = bla;
                let saved_masses = self.masses.replace(masses.clone());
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
                self.render_cfg.max_iter = LITER;
                self.render_cfg.auto_iter = false;
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.viewport.set_size(LW as f64, LH as f64);
                self.viewport.set_center_log2mag(
                    fractadyne_core::parse_bf(cx).unwrap(),
                    fractadyne_core::parse_bf(cy).unwrap(),
                    log2mag,
                );
                let live = |app: &mut Self| {
                    app.perf.frame_idx += 1;
                    let center_bf =
                        [app.viewport.center_x.clone(), app.viewport.center_y.clone()];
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
                        LITER,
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
                self.viewport = saved_vp;
                (
                    self.render_cfg.max_iter,
                    self.render_cfg.auto_iter,
                    self.coloring.color_method,
                    self.render_cfg.use_bla,
                ) = saved;
                self.masses = saved_masses;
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
                let max_iter = base.max_iter;
                let render = |passes: &[fractadyne_gpu::MandelbrotParams]| -> Result<fractadyne_gpu::GBuffer, String> {
                    let mut t = fractadyne_gpu::LiveTwin::new(device, queue);
                    for p in passes {
                        t.frame(device, queue, p).map_err(|e| e.to_string())?;
                    }
                    t.gbuffer(device, queue, base.view_id, true).map_err(|e| e.to_string())
                };
                let differ = |a: &fractadyne_gpu::GBuffer,
                              b: &fractadyne_gpu::GBuffer|
                 -> Option<usize> {
                    ([a.width, a.height] == [b.width, b.height]
                        && a.iter.len() == b.iter.len()
                        && a.aux.len() == b.aux.len())
                    .then(|| bit_exact(&a.iter, &b.iter) + bit_exact(&a.aux, &b.aux))
                };
                let escaped = |g: &fractadyne_gpu::GBuffer| {
                    g.iter.chunks(4).filter(|t| t[0] >= 0.0).count()
                };
                let one = render(&[base.clone()]);
                // The windows end at the quintiles of the one pass's escape counts, then the rest
                // of the limit, then the walk's empty tail.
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
                // And the worker's own walk (`LiveTwin::walk`, a second GPU's settle samples): its
                // passes are step-bounded in floatexp, so its pixels pause at other iterations than
                // any window's; at a 1 ms pass target it takes many.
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
                // The control: the same frame without the masses, and without their tree (the plain
                // step would read its nodes as complex ones).
                let mut plain = base.clone();
                plain.masses = None;
                plain.bla_on = 0;
                plain.masses_v = std::sync::Arc::new(Vec::new());
                let without = render(&[plain]);
                // The tree is in the params exactly where the case asks for one in floatexp, never
                // with momentum; the reference's V samples exactly with momentum.
                let tree = base.bla_on == 1;
                let tree_ok = tree == (bla && base.mode == 2 && mu == 0.0);
                let v_ok = base.masses_v.is_empty() == (mu == 0.0);
                let paused = |g: &fractadyne_gpu::GBuffer| {
                    g.iter.chunks(4).filter(|t| t[0] > step as f32).count()
                };
                // With momentum the walk must carry δv over several windows, and some pixels
                // must stay to the limit (the repeat check compares v too): a view whose pixels
                // all escape in the first few steps tests one boundary.
                let windows = walk.len() - 1;
                let stays = |g: &fractadyne_gpu::GBuffer| escaped(g) < g.iter.len() / 4;
                let reach_ok =
                    |o: &fractadyne_gpu::GBuffer| mu == 0.0 || (windows >= 3 && stays(o));
                let (pass, result) = match (&one, &walked, &stepped, &without) {
                    (Ok(o), Ok(w), Ok((s, stats)), Ok(p)) => match (differ(o, w), differ(o, s), differ(o, p)) {
                        (Some(d), Some(ds), Some(dp)) => (
                            d == 0
                                && ds == 0
                                && stats.passes >= 3
                                && dp > 0
                                && have_ref
                                && base.mode == mode
                                && base.masses.is_some()
                                && tree_ok
                                && v_ok
                                && reach_ok(o)
                                && paused(w) > 0,
                            format!(
                                "{d} of {} channels differ; {} of {} texels escaped, {} after the first window; mode {} (want {mode}){}, {}, {} V samples; the worker's walk: {ds} differ, {} passes, longest {:.1} ms; without the masses {dp} channels differ",
                                o.iter.len() * 2,
                                escaped(o),
                                o.iter.len() / 4,
                                paused(w),
                                base.mode,
                                if base.masses.is_some() { ", with the masses" } else { ", WITHOUT the masses" },
                                if tree { "the masses' tree" } else { "no tree" },
                                base.masses_v.len(),
                                stats.passes,
                                stats.max_pass_ms,
                            ),
                        ),
                        _ => (false, "sizes differ".into()),
                    },
                    (Err(e), _, _, _) | (_, Err(e), _, _) | (_, _, _, Err(e)) => (false, e.clone()),
                    (_, _, Err(e), _) => (false, format!("the worker's walk: {e}")),
                };
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Worker",
                    name: format!("a live chunked walk with masses is its one pass, bit for bit ({label})"),
                    params: format!(
                        "design/masses.md §13 view B's two masses (1/r²){}, {max_iter} iter, {LW}×{LH}, the app's params; walk {:?} + tail",
                        if mu == 0.0 { " at its center" } else { " at §17's center (on the boundary with the momentum)" },
                        walk.iter().filter_map(|p| p.chunk_range).filter(|r| r[0] < r[1]).map(|r| r[1]).collect::<Vec<_>>()
                    ),
                    result: if have_ref { result } else { format!("{result}; the reference never arrived") },
                    threshold: "0 channels differ (iter + aux planes) for the window walk and the worker's, the mode named, with the masses and their tree exactly where the case asks for it in floatexp (never with momentum), the V samples exactly with momentum; a walk pauses pixels, the worker's in 3 passes or more, with momentum in 3 windows or more and some pixels staying to the limit; without them some differ",
                    pass,
                });
            }
        }
    }
}
