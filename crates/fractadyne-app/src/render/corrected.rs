//! Corrected offscreen renders: `render_corrected_iter`, `render_export_corrected`, the norm range and equalization applied to an export, and the normalized render paths.

use super::*;

impl FractadyneApp {

    /// Render the iteration buffer with **multi-reference glitch correction** (offscreen). Renders
    /// with the base reference (Pauldelbrot flagging on), then repeatedly drops a fresh reference
    /// into the largest remaining glitched region, re-renders, and adopts the now-correct pixels —
    /// until nothing is glitched or `max_refs` is hit. Returns the merged raw RGBA32F iteration
    /// buffer (`w*h*4`) plus `(references_used, residual_glitches)`. Single-texture (bounded by the
    /// GPU max dim); the caller colors the result. Perturbation modes only (direct has no glitches).
    #[allow(clippy::too_many_arguments)] // TODO (hygiene stage 7c): fold into a render-request struct
    pub(crate) fn render_corrected_iter(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        vp: &Viewport,
        julia: bool,
        width: u32,
        height: u32,
        max_refs: usize,
        req: Option<&fractadyne_gpu::ExportRequest>,
        budget: CorrectionBudget,
    ) -> Option<CorrectedIter> {
        // Per-dispatch work budget for the tiled correction renders (nominal steps = tile²·max_iter).
        // Smaller than the export path's (fractadyne-gpu `TILE_WORK_BUDGET` = 2e10) because
        // correction passes run with BLA OFF, so deep-interior "dark core" pixels cost ~50× the
        // nominal per-pixel work; small tiles keep each GPU dispatch well inside the TDR window.
        // This is the fix for the >1h uninterruptible-dispatch pathology (TODO.md Open bugs).
        // The LOOP is bounded by `budget` — admission-priced work, never a wall clock (a
        // wall-clock cut made corrected output load-dependent; see [`CorrectionBudget`]).
        // ⭐⭐**Clone the caller's reference rather than building a second one.** The base pass
        // here wants the SAME orbit the caller already has — same viewport, same julia flag, so
        // `current_export_request_for` returns an identical build (measured at 2.37e4000×: both
        // came back `len=443144 iter=2008192 prec=13481`). At that depth the rebuild costs **387 s**
        // against the old 120 s wall-clock deadline, so the correction was three times blown before
        // its first tile and the whole pass was discarded — 387 s spent to throw away. The clone
        // copies the orbit (~7 MB there), which is nothing beside that.
        //
        // ⚠Only the frame size is checked, because `ss` and `glitch_on` are overridden below and
        // the reference does not depend on them; a request for a different SIZE would be wrong.
        let mut cpu_spent = 0u64;
        let mut gpu_spent = 0u64;
        let mut req = match req {
            Some(r) if r.width == width && r.height == height => r.clone(),
            _ => {
                // The build in FRONT of the loop, priced BEFORE it is paid — the other half
                // of the old defect: at 2.37e4000× this build alone took 387 s against a
                // 120 s deadline that only started counting afterwards, so the whole render
                // was spent to be thrown away. If the front build cannot fit the budget,
                // decline up front and let the caller fall back to the plain export.
                let ask = self.export_eff_iter(vp, julia);
                let price = glitch_build_price(ask, vp.precision);
                if price > budget.cpu_bits2 {
                    crate::diag::breadcrumb(format!(
                        "glitch correction: declined — front reference build priced {price} against a {} steps·bits² budget",
                        budget.cpu_bits2
                    ));
                    return None;
                }
                cpu_spent += price;
                self.current_export_request_for(vp, julia)
            }
        };
        req.width = width;
        req.height = height;
        req.ss = 1;
        req.glitch_on = 1;
        // Accumulate GPU counters + iterate time across the base pass and every correction
        // pass, so the colored result carries real telemetry (color_iter_buffer alone reports
        // zeros, which is why a glitch-corrected export used to log all-zero counters).
        let mut counters = [0u64; fractadyne_gpu::COUNTER_SLOTS];
        let mut iterate_ms = 0.0f64;
        let mut max_dispatch_ms = 0.0f64;
        // The base render is NOT priced against the budget: it is the frame itself — the
        // caller's fallback renders the exact same frame uncorrected, so declining it here
        // cannot save any work, only degrade the output. (Its nominal steps also wildly
        // overprice a BLA/SA-skipping deep frame: the 2.37e4000× base measured 0.58 s of GPU.)
        // The budget bounds the CORRECTION OVERHEAD — the optional passes beyond this frame.
        // Per-dispatch TDR safety inside the base is CORRECT_WORK_BUDGET's tiling, unchanged.
        // Iterate scaffold (shader + pipeline) built ONCE and reused across the base pass and every
        // ROI correction pass below — the same laziness as `gather`. The corrector can call
        // `render_iter_tiled` up to `max_refs` (≤64) times, and its per-call setup was measured at
        // ~7 s over a correction-heavy render (14.3 → 21.7 s); reuse removes all but the first build.
        let iter_scaffold = fractadyne_gpu::IterScaffold::new(device);
        let base = fractadyne_gpu::render_iter_tiled_aux(device, queue, &req, CORRECT_WORK_BUDGET, None, None, Some(&iter_scaffold)).ok()?;
        for (c, v) in counters.iter_mut().zip(base.counters) {
            *c += v;
        }
        iterate_ms += base.iterate_ms;
        max_dispatch_ms = max_dispatch_ms.max(base.max_dispatch_ms);
        let mut merged = base.pixels;
        let mut merged_aux = base.aux;
        // Direct path never glitches; nothing to correct.
        if RenderMode::from_u32(req.mode).is_direct() {
            return Some(CorrectedIter {
                pixels: merged, aux: merged_aux, refs_used: 1, residual: 0, counters, iterate_ms, max_dispatch_ms,
            });
        }
        let center_bf = [vp.center_x.clone(), vp.center_y.clone()];
        let span = vp.complex_span_fe();
        let precision = vp.precision;
        let eff_iter = req.max_iter;
        let delta_exp = req.delta_exp;
        let (w, h) = (width as usize, height as usize);
        let mut refs_used = 1usize;
        // The multi-reference loop is the app's worst historical time sink (>1 h at 1e500×,
        // F3/F14) — every pass names itself for the watchdog and, under the `glitch` trace
        // category, reports its cost, so "slow" and "hung" are distinguishable.
        let t_glitch = Instant::now();
        // Built at most once per render, and only if a pass actually reaches the gather (same
        // laziness as the chunker): the pipeline costs ~11 ms to create against the ~3 ms dispatch
        // it drives, so building it per pass would cost nearly 4x the work it does.
        let mut gather: Option<fractadyne_gpu::GatherPass> = None;

        for _ in 1..max_refs {
            // Glitched pixels carry the -2 sentinel (r < -1.5); interior is -1, escaped ≥ 0.
            let glitch: Vec<usize> = (0..w * h).filter(|&i| merged[i * 4] < -1.5).collect();
            if glitch.is_empty() {
                break;
            }
            crate::diag::breadcrumb(format!(
                "glitch correction: pass {}/{max_refs}, {} px glitched, {:.1}s elapsed",
                refs_used,
                glitch.len(),
                t_glitch.elapsed().as_secs_f64(),
            ));
            // New reference at the glitched pixel nearest the region's centroid.
            let (mut sx, mut sy) = (0.0f64, 0.0f64);
            for &i in &glitch {
                sx += (i % w) as f64;
                sy += (i / w) as f64;
            }
            let n = glitch.len() as f64;
            let (cxp, cyp) = (sx / n, sy / n);
            let seed = *glitch
                .iter()
                .min_by(|&&a, &&b| {
                    let da = ((a % w) as f64 - cxp).powi(2) + ((a / w) as f64 - cyp).powi(2);
                    let db = ((b % w) as f64 - cxp).powi(2) + ((b / w) as f64 - cyp).powi(2);
                    da.partial_cmp(&db).unwrap()
                })
                .unwrap();
            // Bignum coordinate of that export pixel's CENTER (the +0.5 matches the shader's texel
            // center), mapped into the viewport's pixel space. Getting this exact makes δc = 0 at
            // the seed pixel, so it renders exactly and can't glitch against its own reference —
            // which guarantees each pass resolves at least the seed and the loop converges.
            let vpx = ((seed % w) as f64 + 0.5) * (vp.width_px / w as f64);
            let vpy = ((seed / w) as f64 + 0.5) * (vp.height_px / h as f64);
            let (rx, ry) = vp.pixel_to_complex(vpx, vpy);
            // WORK-box — both halves admitted here, BEFORE the pass pays for anything, so
            // the loop's cut point is a function of the request, never of machine load (the
            // wall-clock predecessor cut two identical runs at different passes, 3–101 bytes
            // apart, whenever the box was busy). CPU: this pass's fresh orbit + BLA tree.
            // GPU: the pass renders exactly the glitched pixels (an admitted pass then runs
            // to completion; per-dispatch TDR bounds are separate and unchanged). Checking
            // GPU admission up here too keeps a GPU-refused pass from paying a CPU build
            // it would then throw away.
            let build_price = glitch_build_price(eff_iter, precision);
            if cpu_spent.saturating_add(build_price) > budget.cpu_bits2 {
                crate::diag::breadcrumb(format!(
                    "glitch correction: work-boxed (CPU) after {refs_used} refs — next build priced {build_price}, {cpu_spent} of {} spent",
                    budget.cpu_bits2
                ));
                break;
            }
            let pass_steps = (glitch.len() as u64).saturating_mul(eff_iter.max(1) as u64);
            if gpu_spent.saturating_add(pass_steps) > budget.gpu_steps {
                crate::diag::breadcrumb(format!(
                    "glitch correction: work-boxed (GPU) after {refs_used} refs — next pass priced {pass_steps} nominal steps, {gpu_spent} of {} spent",
                    budget.gpu_steps
                ));
                break;
            }
            cpu_spent += build_price;
            gpu_spent += pass_steps;
            let (orbit, len, rp, masses_v) = self.compute_reference(
                &center_bf,
                span,
                eff_iter,
                precision,
                julia,
                Some([rx, ry]),
            );
            let dx =
                fractadyne_core::ref_offset_mantissa(&center_bf[0], &rp[0], delta_exp, precision);
            let dy =
                fractadyne_core::ref_offset_mantissa(&center_bf[1], &rp[1], delta_exp, precision);
            // Re-reference pass: fresh orbit, and — ⭐since the e100 device loss — a FRESH BLA
            // TREE to go with it. The base reference's tree cannot be reused (it approximates
            // THAT orbit), which is why this used to run with `bla_on = 0`; but "cannot reuse"
            // was silently taken to mean "cannot have one", and a correction pass with no
            // iteration skip at all is a different renderer from the one that produced the base
            // image. Measured at 7.885e100× with 4M iterations: a correction tile ran at
            // **0.04 Gsteps/s against the base pass's 174** — 4000× slower, in the same frame —
            // which is what put a "bounded" 7×7 tile (49 px!) past the OS watchdog and lost the
            // device, deterministically. The tree costs one build per pass and buys back that
            // factor, so the pass is bounded by the same arithmetic that bounds every other
            // render instead of by hope. SA stays off (it seeds from the base reference's point).
            // (None with the masses' momentum, design/masses.md §17: its V samples go where it would.)
            let bla_dc_max = self
                .bla_eligible(RenderMode::from_u32(req.mode), julia)
                .then(|| Self::bla_dc_max(req.span_mantissa, delta_exp))
                .filter(|_| masses_v.is_empty());
            let (bla, bla_on) = match bla_dc_max {
                Some(dc_max) => {
                    let power = fractadyne_core::formula::power(req.formula);
                    let eps = crate::tunables::cost().bla_eps;
                    let aux = aux_agg_from_orbit(
                        &orbit,
                        self.bla_lane_freq(),
                        self.bla_tail_alpha(),
                        self.coloring.trap(),
                        self.coloring.outline_for(self.coloring.trap()),
                        power,
                    );
                    // The request's masses: the tree of the step its pixels take (design/masses.md §16).
                    let tree = match req.masses.as_ref() {
                        Some(m) => fractadyne_core::bla_tree_masses_gpu(
                            &orbit,
                            dc_max,
                            eps,
                            aux,
                            req.formula,
                            m,
                        ),
                        None => {
                            fractadyne_core::bla_tree_gpu(&orbit, dc_max, eps, aux, req.formula)
                        }
                    };
                    let on = u32::from(!tree.is_empty());
                    (std::sync::Arc::new(tree), on)
                }
                None => (std::sync::Arc::new(Vec::new()), 0),
            };
            let mut r = req.clone();
            r.orbit = orbit;
            r.orbit_len = len;
            r.masses_v = masses_v;
            r.ref_offset = RefOffset::from_df32(dx, dy);
            r.sa_skip = 0;
            // The renormalized step described the PRIMARY reference's orbit, not this one's.
            r.rn = fractadyne_gpu::Renorm::default();
            r.rn_bla = std::sync::Arc::new(Vec::new());
            r.bla_on = bla_on;
            r.bla = bla;
            // ⭐⭐A correction pass exists to repair `glitch`, and the adoption below reads NOTHING
            // else — so ask the GPU for exactly those pixels and nothing else. `render_iter_gather`
            // renders a tiny ceil(sqrt(N))-wide texture whose texel i takes its coordinate from the
            // list, which is ~4,000× less work per pass at the measured 1.3e6× scene (489 glitched
            // of 2,073,600) and reads back 2 KB instead of ~33 MB. Output is bit-identical by
            // construction: the gather entry point and `fs_iterate` share the same kernel and are
            // handed the same texel-center coordinate, so this is cost removal, not a quality trade.
            //
            // The tiled + ROI path stays as the fallback for the one regime the gather cannot bound:
            // a gather batch is a handful of pixels, so its dispatch is one pixel's entire dependent
            // chain and no batch size shortens it, whereas a tile can be split along the ITERATION
            // axis. `gather_dispatch_safe` asks the chunk pricer the same question it asks for a
            // tile, so the two agree on what "too long for one dispatch" means. Either way an
            // ADMITTED pass runs to completion (its steps are already spent against the budget);
            // an `Err` is a genuine device failure, and we keep the merge earlier passes built.
            let coords: Vec<[u32; 2]> =
                glitch.iter().map(|&i| [(i % w) as u32, (i / w) as u32]).collect();
            // Both branches yield the same thing: the G-buffer for `glitch` (and its aux plane, when
            // the frame carries the final angle), in `glitch` order.
            let (pass, pass_aux) = if fractadyne_gpu::gather_dispatch_safe(&r) {
                let gp = gather.get_or_insert_with(|| fractadyne_gpu::GatherPass::new(device));
                match gp.run(device, queue, &r, &coords, CORRECT_WORK_BUDGET, None) {
                    Ok(g) => {
                        for (c, v) in counters.iter_mut().zip(g.counters) {
                            *c += v;
                        }
                        max_dispatch_ms = max_dispatch_ms.max(g.max_dispatch_ms);
                        debug_assert_eq!(g.pixels.len(), glitch.len() * 4);
                        (g.pixels, g.aux)
                    }
                    Err(_) => break,
                }
            } else {
                let mut roi = vec![false; w * h];
                for &i in &glitch {
                    roi[i] = true;
                }
                match fractadyne_gpu::render_iter_tiled_aux(
                    device, queue, &r, CORRECT_WORK_BUDGET, None, Some(&roi), Some(&iter_scaffold),
                ) {
                    Ok(p) => {
                        for (c, v) in counters.iter_mut().zip(p.counters) {
                            *c += v;
                        }
                        iterate_ms += p.iterate_ms;
                        max_dispatch_ms = max_dispatch_ms.max(p.max_dispatch_ms);
                        (texels_at(&p.pixels, &glitch), texels_at(&p.aux, &glitch))
                    }
                    Err(_) => break,
                }
            };
            refs_used += 1;
            // Adopt pixels this reference resolved (no longer glitched). `k` indexes the pass
            // result, `i` the full frame — the pass only ever held the glitched pixels.
            for (k, &i) in glitch.iter().enumerate() {
                if pass[k * 4] >= -1.5 {
                    merged[i * 4..i * 4 + 4].copy_from_slice(&pass[k * 4..k * 4 + 4]);
                    if !merged_aux.is_empty() {
                        merged_aux[i * 4..i * 4 + 4].copy_from_slice(&pass_aux[k * 4..k * 4 + 4]);
                    }
                }
            }
        }
        // Residual glitches after the final pass (0 = fully corrected). `residual` keeps meaning
        // "pixels correction could not resolve" — the selftest's convergence checks assert it
        // reaches 0 — even though they are now filled below instead of left as sentinels.
        let leftover: Vec<usize> = (0..w * h).filter(|&i| merged[i * 4] < -1.5).collect();
        let residual = leftover.len();
        // ⭐THE RESIDUAL WAS PAINTED BLACK. A pixel still flagged when the loop stopped (its
        // reference cap or work box) kept the -2 sentinel, and the color pass renders anything
        // negative as INTERIOR. `--glitch-audit` (2026-09-28) checked the pixels correction changes
        // against the arbitrary-precision oracle. EVERY one it made worse was one of these: 15 of
        // 120 sampled, with 312–2,892 such pixels per scene. The plain render of the same pixel
        // agreed with the oracle. So they get the base reference's plain value: the base pass with
        // flagging off, which is exactly what `--no-glitch` computes.
        if !leftover.is_empty() {
            let mut r = req.clone();
            r.glitch_on = 0;
            let coords: Vec<[u32; 2]> = leftover.iter().map(|&i| [(i % w) as u32, (i / w) as u32]).collect();
            let plain: Option<(Vec<f32>, Vec<f32>)> = if fractadyne_gpu::gather_dispatch_safe(&r) {
                let gp = gather.get_or_insert_with(|| fractadyne_gpu::GatherPass::new(device));
                gp.run(device, queue, &r, &coords, CORRECT_WORK_BUDGET, None).ok().map(|g| {
                    for (c, v) in counters.iter_mut().zip(g.counters) {
                        *c += v;
                    }
                    max_dispatch_ms = max_dispatch_ms.max(g.max_dispatch_ms);
                    (g.pixels, g.aux)
                })
            } else {
                let mut roi = vec![false; w * h];
                for &i in &leftover {
                    roi[i] = true;
                }
                fractadyne_gpu::render_iter_tiled_aux(device, queue, &r, CORRECT_WORK_BUDGET, None, Some(&roi), Some(&iter_scaffold))
                    .ok()
                    .map(|p| {
                        for (c, v) in counters.iter_mut().zip(p.counters) {
                            *c += v;
                        }
                        iterate_ms += p.iterate_ms;
                        max_dispatch_ms = max_dispatch_ms.max(p.max_dispatch_ms);
                        (texels_at(&p.pixels, &leftover), texels_at(&p.aux, &leftover))
                    })
            };
            // A device error here keeps the sentinels, exactly as before this pass existed.
            if let Some((px, aux)) = plain {
                for (k, &i) in leftover.iter().enumerate() {
                    merged[i * 4..i * 4 + 4].copy_from_slice(&px[k * 4..k * 4 + 4]);
                    if !merged_aux.is_empty() {
                        merged_aux[i * 4..i * 4 + 4].copy_from_slice(&aux[k * 4..k * 4 + 4]);
                    }
                }
            }
        }
        if crate::diag::trace_on("glitch") {
            crate::diag::trace(
                "glitch",
                format!(
                    "correction done: refs={refs_used} residual={residual} in {:.1}s, max_dispatch={max_dispatch_ms:.0}ms",
                    t_glitch.elapsed().as_secs_f64()
                ),
            );
        }
        Some(CorrectedIter { pixels: merged, aux: merged_aux, refs_used, residual, counters, iterate_ms, max_dispatch_ms })
    }

    /// Full glitch-corrected offscreen render → colored image. Runs multi-reference correction on
    /// the iteration buffer, then colors it. Returns `None` (caller falls back to a normal export)
    /// when the size exceeds the GPU's single-texture limit — tiling is future work — or the
    /// coloring needs running orbit statistics the merged buffer can't carry (it carries the final
    /// angle, which is read off the final z).
    /// `req` is the caller's already-built request, reused for the COLOR pass. ⭐⭐**Passing it
    /// saves a whole second reference build** — the color pass reads the merged iteration buffer
    /// and never touches the orbit, so building one here was pure waste. Measured at 2.37e4000×:
    /// two identical bignum builds of 430 s and 400 s for a render whose GPU work was **0.58 s**,
    /// and the second existed only to fill in a struct the colorer ignores. `None` (the selftest,
    /// which has no request) falls back to building one exactly as before.
    pub(crate) fn render_export_corrected(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        vp: &Viewport,
        julia: bool,
        width: u32,
        height: u32,
        req: Option<&fractadyne_gpu::ExportRequest>,
        budget: CorrectionBudget,
    ) -> Option<fractadyne_gpu::ExportResult> {
        // The multi-reference ITERATION is tiled + work-bounded (see render_corrected_iter),
        // but the final COLOR pass still colors the merged buffer in one un-tiled texture set
        // (≈ 32 B/px), so this path is still bounded by the GPU's max 2-D texture dimension and a
        // conservative area cap to avoid OOM. Above either, fall back to the tiled (uncorrected)
        // path. ~32 MP covers 4K/5K/6K comfortably. `budget` work-boxes the correction loop.
        const MAX_CORRECT_PX: u64 = 32_000_000;
        // ⛔⭐The export's supersampling. This path used to iterate and color at ONE sample a pixel
        // whatever the export asked for, and said nothing: every view it corrects (the
        // non-holomorphic families, and every Julia view) lost its `--ss` / Anti-alias setting. Now
        // the correction runs on the supersampled frame — `ss` texels a pixel along each axis, the
        // normalized export's shape — and the color pass averages them as `render_export` does.
        // (`None`, the selftest's correction checks, has no export settings: one sample, as before.)
        let ss = req.map_or(1, |r| r.ss.max(1));
        let (iw, ih) = (width * ss, height * ss);
        let max_dim = device.limits().max_texture_dimension_2d;
        if self.coloring.accumulates_as_it_runs() {
            return None;
        }
        if iw > max_dim || ih > max_dim || (iw as u64) * (ih as u64) > MAX_CORRECT_PX {
            // Said, not silent: the caller's fallback is the plain export, which keeps the
            // supersampling and does not correct.
            crate::diag::log_line(
                "export",
                &format!(
                    "glitch correction: skipped — {width}x{height} at {ss}x{ss} samples is {iw}x{ih}, past the corrected path's {} Mpx; rendering uncorrected",
                    MAX_CORRECT_PX / 1_000_000
                ),
            );
            return None;
        }
        // The correction loop's request at the supersampled size (its reference is the caller's,
        // cloned — only the frame grows). At `ss = 1` the caller's own request, as before.
        let grown;
        let iter_req = match req {
            Some(r) if ss > 1 && r.width == width && r.height == height => {
                let mut q = r.clone();
                q.width = iw;
                q.height = ih;
                q.ss = 1;
                grown = q;
                Some(&grown)
            }
            other => other,
        };
        let ci = self.render_corrected_iter(device, queue, vp, julia, iw, ih, 64, iter_req, budget)?;
        // ⚠The size guard is load-bearing: a request built for a different frame size would color
        // the merged buffer against the wrong dimensions. Both real callers pass their own
        // `req.width`/`req.height` as `width`/`height`, so it holds; anything else rebuilds.
        let built;
        let req = match req {
            Some(r) if r.width == width && r.height == height => r,
            _ => {
                let mut q = self.current_export_request_for(vp, julia);
                q.width = width;
                q.height = height;
                built = q;
                &built
            }
        };
        let mut res = fractadyne_gpu::color_iter_aux_ss(device, queue, req, &ci.pixels, &ci.aux, ss).ok()?;
        // color_iter_aux_ss only colors; carry the correction's accumulated counters/time so
        // the perf line and counters reflect what the multi-reference render actually did.
        res.counters = ci.counters;
        res.iterate_ms = ci.iterate_ms;
        // The color pass is one small dispatch; the correction loop is where a submission can run
        // long, so the reported peak must be the max of the two rather than the colorer's alone.
        res.max_dispatch_ms = res.max_dispatch_ms.max(ci.max_dispatch_ms);
        Some(res)
    }

    /// Map the palette onto the escape range `[clo, chi]` in `req`, as a normalized export does: with
    /// normalize on, the `cycle` slider means palette SWEEPS across the range; log only when the
    /// user asked for it (`log_palette`) — never switched by the range itself, so a sequence of frames
    /// whose range crosses a threshold keeps one mapping. Shared with zoom-video assembly.
    pub(crate) fn apply_norm_range(&self, req: &mut fractadyne_gpu::ExportRequest, clo: f32, chi: f32) {
        let range = (chi - clo).max(1.0);
        let sweeps = 0.5 + self.coloring.cycle * 6.0;
        if self.coloring.transfer != fractadyne_core::coloring::Transfer::Linear {
            // A curve (log, the roots, square: C2) — the shader takes v to T(v − lo), so the span is
            // measured through the curve and it subtracts `lo` itself (hence no −clo·cycle term).
            req.norm_mode = self.coloring.transfer.gpu_id();
            req.norm_lo = clo;
            req.cycle = sweeps / curve_span(range, self.coloring.transfer);
            req.offset = self.coloring.offset;
        } else {
            req.cycle = sweeps / range;
            req.offset = -clo * req.cycle + self.coloring.offset;
        }
    }

    /// Equalize colors on a normalized export's map ([`Self::apply_norm_range`]'s, coloring plan C6):
    /// the share asked for, of the remap of `q`, the frame's own escape values, over the window
    /// `[clo, chi]` and its curve (the user's, as the export's map: never switched by the range). A
    /// linear map is rewritten about its floor, the same colors. Smooth only.
    pub(crate) fn apply_norm_eq(&self, req: &mut fractadyne_gpu::ExportRequest, clo: f32, chi: f32, q: &fractadyne_core::coloring::Quantiles) {
        let share = self.coloring.equalize;
        if !(share > 0.0) || self.coloring.color_method != crate::ColorMethod::Smooth || !(chi > clo) {
            return;
        }
        let t = self.coloring.transfer;
        let sweeps = 0.5 + self.coloring.cycle * 6.0;
        if t == fractadyne_core::coloring::Transfer::Linear {
            req.norm_mode = 0;
            req.norm_lo = clo;
            req.cycle = sweeps / (chi - clo).max(1.0);
            req.offset = self.coloring.offset;
        }
        let knots = fractadyne_core::coloring::eq_knots(q, clo as f64, chi as f64, t);
        req.equalize = Some(fractadyne_gpu::Equalize { share, sweeps, knots });
    }

    /// **Auto-normalized** export: color the smooth-iter field with the palette CYCLE mapped to the
    /// frame's actual escape-value range, instead of the fixed `cycle`. At extreme depth the
    /// smooth-iter counts are ~1e5–1e6 and vary steeply, so a fixed cycle aliases a correct escape
    /// field into per-pixel speckle (corpus 14/15). Two passes: the tiled iteration buffer
    /// (`render_iter_tiled`, any size), then a CPU min/max over the escaped pixels to set
    /// `cycle = sweeps/range`, `offset = -min·cycle`, then color; supersampled and box-downsampled.
    /// Returns `None` (caller falls back to the normal export) for a method not colored by the escape
    /// count (any but Smooth: its value is not in the count's range), a frame that accumulates a
    /// statistic (the final angle alone, for the angle colorings, is carried), an all-interior
    /// frame (nothing to normalize), or a supersampled size past the single-texture color cap.
    /// `prev_smoothed` carries the EMA of the escape-value range from earlier frames of a TOUR, so
    /// the palette mapping does not BREATHE frame to frame: normalizing each frame to its own
    /// independent min/max makes a video shimmer as the range wanders. `None` (a single GUI export)
    /// colors with the frame's own measured range, unchanged. Returns the new smoothed range for
    /// the caller to carry forward.
    pub(crate) fn render_export_normalized(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        vp: &Viewport,
        julia: bool,
        width: u32,
        height: u32,
        ss: u32,
        norm: NormRange,
        precomputed: Option<RecomputeResult>,
        base: Option<&fractadyne_gpu::ExportRequest>,
        work_budget: u64,
    ) -> Option<(fractadyne_gpu::ExportResult, NormReading)> {
        const MAX_PX: u64 = 40_000_000; // single-texture color pass (~6K·6K); above → fall back
        // Legacy render-order smoothing (see [`NormRange::Ema`]): α = 0.2 lags a range that only
        // grows, and the distribution with it.
        const NORM_EMA_ALPHA: f32 = 0.2;
        let ss = ss.max(1);
        let (iw, ih) = (width * ss, height * ss);
        let max_dim = device.limits().max_texture_dimension_2d;
        if iw > max_dim
            || ih > max_dim
            || (iw as u64) * (ih as u64) > MAX_PX
            || self.coloring.accumulates_as_it_runs()
            || !self.coloring.color_method.can(crate::Capability::NormalizedExport)
        {
            return None;
        }
        // Reuse the tour pipeline's precomputed reference when present (the normalized path builds
        // the same reference the normal path would, so the pipeline's cost-hiding still applies).
        //
        // ⭐Or the CALLER's request, when it has one (`base`): a CLI `--render --normalize` had
        // already built it, and this built it again — the same orbit twice on the main thread
        // (2026-09-27, 4.2e275 corpus scene: two identical `building reference [export]` crumbs,
        // 0.64 s each). The caller's request is also the one carrying the export's aspect FIT
        // (`build_export_job`'s contain span), which a fresh build here does not apply — though no
        // case has been measured where that changed the picture (the two corpus scenes checked
        // came out pixel-identical either way).
        let mut req = match (base, precomputed) {
            (Some(b), None) => b.clone(),
            (_, precomputed) => self.current_export_request_with_ref(vp, julia, precomputed),
        };
        req.width = iw;
        req.height = ih;
        req.ss = 1;
        // Pass 1 — supersampled iteration buffer (tiled → bounded dispatches, any size). The
        // caller-supplied `work_budget` keeps each tile's dispatch under the OS watchdog for a
        // shallow-view/high-iter tour frame (see `render_export`'s `work_budget`).
        let iter = self.normalized_iterate(device, queue, &req, work_budget)?;
        let (clo, chi) = match norm {
            // A time-keyed range is applied EXACTLY — no measurement reduction, and no
            // all-interior fallback: a frame with nothing escaped keeps the sequence's mapping
            // (the interior color is range-independent anyway) instead of silently flipping to
            // the un-normalized path for one frame, which was itself a mapping discontinuity.
            NormRange::Fixed(r, _) => r,
            NormRange::OwnFrame | NormRange::Anchor | NormRange::Ema(_) => {
                // Escape-value range over escaped pixels (channel 0 = smooth iter; < 0 = interior).
                let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                for px in iter.pixels.chunks_exact(4) {
                    let v = px[0];
                    if v >= 0.0 {
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                }
                if hi < lo {
                    return None; // all-interior frame: nothing to normalize → normal path
                }
                // A single export (`OwnFrame`, and `Ema(None)`) uses the frame's own range,
                // byte-identical to the original behavior.
                match norm {
                    NormRange::Ema(Some(((plo, phi), _))) => (
                        plo + NORM_EMA_ALPHA * (lo - plo),
                        phi + NORM_EMA_ALPHA * (hi - phi),
                    ),
                    _ => (lo, hi),
                }
            }
        };
        self.apply_norm_range(&mut req, clo, chi);
        // Equalize colors (C6): the distribution the map is equalized by. A single export's is the
        // frame's own; a tour frame's the blend of its keyframes' (C6b: time-keyed like its range,
        // so its colors do not flicker as a distribution measured frame by frame would); the legacy
        // fallback's eased as its range is. A keyframe's measurement always takes it, for the frames
        // around it to blend; the others only when the map is equalized.
        let equalizing = self.coloring.equalize > 0.0;
        let eq = match norm {
            NormRange::Fixed(_, q) => q,
            NormRange::Anchor => buffer_quantiles(&iter.pixels),
            NormRange::OwnFrame => equalizing.then(|| buffer_quantiles(&iter.pixels)).flatten(),
            NormRange::Ema(prev) => equalizing.then(|| buffer_quantiles(&iter.pixels)).flatten().map(|own| match prev.and_then(|p| p.1) {
                Some(p) => fractadyne_core::coloring::quantiles_zip(&p, &own, |a, b| a + NORM_EMA_ALPHA * (b - a)),
                None => own,
            }),
        };
        if let Some(q) = &eq {
            self.apply_norm_eq(&mut req, clo, chi, q);
        }
        // Pass 2 — color the buffer with the normalized cycle.
        let mut res = fractadyne_gpu::color_iter_aux_ss(device, queue, &req, &iter.pixels, &iter.aux, 1).ok()?;
        // Box-downsample the supersampled colored buffer to the output resolution.
        if ss > 1 {
            let (ow, oh) = (width as usize, height as usize);
            let sw = iw as usize;
            let inv = 1.0 / (ss * ss) as f32;
            let mut out = vec![0.0f32; ow * oh * 4];
            for oy in 0..oh {
                for ox in 0..ow {
                    for c in 0..4 {
                        let mut s = 0.0f32;
                        for dy in 0..ss as usize {
                            for dx in 0..ss as usize {
                                s += res.pixels[((oy * ss as usize + dy) * sw + ox * ss as usize + dx) * 4 + c];
                            }
                        }
                        out[(oy * ow + ox) * 4 + c] = s * inv;
                    }
                }
            }
            res.pixels = out;
        }
        res.width = width;
        res.height = height;
        res.ss = ss;
        res.iterate_ms = iter.iterate_ms;
        res.counters = iter.counters;
        // Same as the corrected path: the iterate pass is where a submission runs long, so the
        // reported peak is the max of the two, not the colorer's 0.0 alone.
        res.max_dispatch_ms = res.max_dispatch_ms.max(iter.max_dispatch_ms);
        res.tiles_total = iter.tiles_total;
        res.tiles_chunked = iter.tiles_chunked;
        res.chunk_passes = iter.chunk_passes;
        res.max_dispatch_work = iter.max_dispatch_work;
        Some((res, ((clo, chi), eq)))
    }

    /// Pass 1 of [`Self::render_export_normalized`]: the iteration buffer, split across the cards
    /// `--render … --gpus` opened (`export_extra`) when the request splits, else on `device` alone.
    /// ⭐Before this, a normalized export never split: 17 of the benchmark kit's 35 scenes
    /// (2026-11-15, every one of them `--normalize`) opened the second card, rendered on the first
    /// and logged neither "split across" nor "cannot be split". The split gives the single card's
    /// iteration values (same tile grid; same-class cards compute them alike), so the range and
    /// the colors that follow are the same.
    fn normalized_iterate(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
        req: &fractadyne_gpu::ExportRequest,
        work_budget: u64,
    ) -> Option<fractadyne_gpu::ExportResult> {
        // A frame that carries the final angle (coloring plan D1) splits too: each card reads back
        // its tiles' aux plane beside their iteration values (`TileOut::aux`).
        if !self.export_extra.is_empty() {
            let (devices, names, adapters) =
                crate::export::split_devices((device, queue, &self.gpu_name), &self.export_extra);
            let limits: Vec<eframe::wgpu::Limits> = devices.iter().map(|(d, _)| d.limits()).collect();
            if devices.len() > 1 && req.ss == 1 && fractadyne_gpu::export_splits(&limits, req) {
                let (progress, cancel) = (std::sync::atomic::AtomicU32::new(0), std::sync::atomic::AtomicBool::new(false));
                let t = std::time::Instant::now();
                match fractadyne_gpu::render_iter_multi(&devices, &adapters, req, &progress, &cancel) {
                    Ok((r, shares)) => {
                        crate::export::log_split(&names, &shares, t);
                        return Some(r);
                    }
                    Err(e) => crate::diag::log_line(
                        "render",
                        &format!("--gpus: the normalized iterate could not split ({e}); the window's card renders it"),
                    ),
                }
            } else {
                crate::diag::log_line(
                    "render",
                    "--gpus: this normalized render cannot be split by tile (outside the chunked iterate): the window's card renders it",
                );
            }
        }
        fractadyne_gpu::render_iter_tiled_aux(device, queue, req, work_budget, None, None, None).ok()
    }
}
