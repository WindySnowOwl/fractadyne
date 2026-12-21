//! The chunked per-tile iterate: `TileChunker`, which walks a tile in step-priced windows.

use super::*;

pub(crate) struct TileChunker {
    chunk_pipeline: wgpu::RenderPipeline,
    pub(crate) resolve_pipeline: wgpu::RenderPipeline,
    state: [Vec<wgpu::TextureView>; 2],
    pub(crate) state_bg: [wgpu::BindGroup; 2],
    /// Packed tails for the step-bounded tiles (see [`Packer`]); `None` when this render's tiles
    /// are not step-bounded, or packing is off (`TILE_PACK`).
    pack: Option<Packer>,
}

impl TileChunker {
    /// `max_size` is the largest sample grid any tile can ask for (static tile bound x ss).
    /// `steps`: the tiles will run as step-bounded passes ([`Self::run_tile_steps`]). `rn_bla`: the
    /// iterate compiles in the renormalized step's u-space BLA ([`crate::iter_constants`]).
    /// `walk`: a period frame's passes, with the period's walk compiled in (`PERIOD_WALK`; with `aux`
    /// alone, whose fourth target keeps its repeat check).
    /// `cache`: the pipelines kept for the device's exports ([`ExportCache`]), where the caller keeps
    /// them and the export's shader is the fixed one. `masses`: the masses' term compiled in
    /// (`ExportRequest::masses_pipelines`); never with `steps`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        iter_bgl: &wgpu::BindGroupLayout,
        fe: bool,
        max_size: [u32; 2],
        steps: bool,
        rn_bla: bool,
        aux: Option<fractadyne_core::coloring::TrapTier>,
        walk: bool,
        masses: crate::MassTerm,
        cache: Option<&ExportCache>,
    ) -> Self {
        let t = std::time::Instant::now();
        debug_assert!(
            !(masses.on() && steps),
            "a frame with masses takes no step-bounded tiles"
        );
        let key = ChunkKey {
            fe,
            rn_bla,
            aux,
            walk: walk && aux.is_some(),
            masses,
        };
        let build = || ChunkPipelines::build(device, shader, iter_bgl, key);
        let (pipes, found) = match cache {
            Some(c) if c.serves(device) => c.chunker(key, build),
            Some(_) => {
                eprintln!("[fd-export] an export cache was handed another device: its chunker is built afresh");
                (build(), false)
            }
            None => (build(), false),
        };
        let targets = key.targets();
        let state = [
            crate::make_state_textures(device, max_size, targets),
            crate::make_state_textures(device, max_size, targets),
        ];
        let state_bg = [
            crate::make_state_bg(device, &pipes.state_bgl, &state[0]),
            crate::make_state_bg(device, &pipes.state_bgl, &state[1]),
        ];
        // The packed tails' pipelines, kept beside the chunker's where the caller keeps those.
        let mut pack_found = None;
        let pack = (fe
            && steps
            && crate::tile_pack_on()
            && max_size[0] as u64 * max_size[1] as u64 <= PACK_MAX_TILE_AREA)
            .then(|| {
                let build = || PackPipelines::build(device, shader, iter_bgl, &pipes.state_bgl, rn_bla, aux);
                let (pp, kept) = match cache {
                    Some(c) if c.serves(device) => c.packer((rn_bla, aux), build),
                    _ => (build(), false),
                };
                pack_found = Some(kept);
                Packer::new(device, pp, &pipes.state_bgl, max_size)
            });
        if tile_trace_on() {
            let kept = |k: bool| if k { "kept from an earlier export" } else { "built" };
            eprintln!(
                "[fd-export] chunker ready in {:.1} ms ({:?}; its pipelines {}{})",
                t.elapsed().as_secs_f64() * 1000.0,
                key,
                kept(found),
                pack_found.map_or(String::new(), |k| format!(", its packer's {}", kept(k)))
            );
        }
        Self { chunk_pipeline: pipes.chunk, resolve_pipeline: pipes.resolve, state, state_bg, pack }
    }

    /// Run one tile's iterate as bounded chunk passes over `[0, max_iter)`, one submission each
    /// (polled to completion, so every dispatch the watchdog sees is one priced window). The
    /// caller's `iu` must already describe the tile (res/px_offset/step); its iteration range is
    /// overwritten per pass and left at the final range, exactly as `render_iter_chunked` leaves
    /// it for the resolve. Returns `(passes, read_set, max_chunk_ms)`; the caller resolves from
    /// `state_bg[read_set]`. `wall_sum_ms` collects the summed chunk walls (the iterate-time
    /// figure for chunked tiles — GPU timestamps would cost a readback per pass for <1% accuracy).
    /// `max_work` records the largest `window × area` issued (nominal work).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_tile(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        iter_bg: &wgpu::BindGroup,
        counters_buf: &wgpu::Buffer,
        iu: &mut IterUniforms,
        iter_uniform: &wgpu::Buffer,
        grid: [u32; 2],
        max_iter: u32,
        pricer: &mut ChunkPricer,
        cancel: Option<&std::sync::atomic::AtomicBool>,
        deadline: Option<std::time::Instant>,
        wall_sum_ms: &mut f64,
        max_work: &mut u64,
    ) -> Result<(u32, usize, f64), GpuError> {
        let area = grid[0] as u64 * grid[1] as u64;
        let mut window = pricer.open(max_iter);
        let mut read_set = 0usize;
        let mut passes = 0u32;
        let mut max_chunk_ms = 0.0f64;
        let mut s = 0u32;
        while s < max_iter {
            if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
                return Err(GpuError::Canceled);
            }
            if passes > 0 && deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                // Between chunks, like the tile loop between tiles; never before the first pass
                // (a tile that starts must settle, or the caller would merge an unresolved tile).
                return Err(GpuError::Canceled);
            }
            let e = s.saturating_add(window).min(max_iter);
            crate::dispatch_guard::admit(iu.mode, iu.formula, area * (e - s) as u64)?;
            *max_work = (*max_work).max(area * (e - s) as u64);
            iu.start_iter = s;
            iu.end_iter = e;
            queue.write_buffer(iter_uniform, 0, bytemuck::bytes_of(iu));
            let write_set = 1 - read_set;
            let t = std::time::Instant::now();
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("export.tilechunk_enc"),
            });
            if passes == 0 {
                // The tile's counter epoch starts with its first chunk; later passes accumulate.
                enc.clear_buffer(counters_buf, 0, None);
            }
            {
                let attach = |v| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                });
                let attachments: Vec<_> = self.state[write_set].iter().map(attach).collect();
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("export.tilechunk_pass"),
                    color_attachments: &attachments,
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&self.chunk_pipeline);
                pass.set_bind_group(0, iter_bg, &[]);
                pass.set_bind_group(1, &self.state_bg[read_set], &[]);
                pass.set_scissor_rect(0, 0, grid[0], grid[1]);
                pass.draw(0..3, 0..1);
            }
            queue.submit(std::iter::once(enc.finish()));
            // Bounded barrier: fence this chunk (for its wall measurement and before the next)
            // while honoring the cancel flag and escaping a lost device. `deadline` stays enforced
            // between chunks above (returning `Canceled`), so the wait itself takes no deadline —
            // a single chunk is already `CHUNK_HOT_MS`-bounded when healthy.
            await_submitted(device, queue, cancel, None).into_result()?;
            let wall = t.elapsed().as_secs_f64() * 1000.0;
            if tile_trace_on() {
                eprintln!("[fd-export] chunk [{s},{e}) wall={wall:.1}ms");
            }
            *wall_sum_ms += wall;
            // ⭐**AND INTO THE PROFILER'S ACCUMULATOR.** `wall_sum_ms` reaches
            // `ExportResult::iterate_ms`, but `timing::capture` — what `--profile`'s `gpu-it`
            // column and every "Gsteps/s" figure read — only ever saw the TIMESTAMPED
            // `export.iter_pass`, and on a chunked tile that pass runs the cheap `fs_resolve`,
            // not the iterate. So the one instrument you would reach for to ask "is the GPU
            // saturated" reported the settle, not the work: measured 2026-09-17 at 1024² ×
            // 20,000 iterations, `gpu-it` read **0.14 ms** for a render whose iterate really
            // costs ~90 ms — off by ~600×, and in the flattering direction. Each chunk is
            // already fenced (`await_submitted` right above), so its wall IS its GPU time to
            // well under the 1% the doc comment quotes.
            crate::timing::accumulate(wall, 0.0);
            crate::pass_sink::report(wall);
            max_chunk_ms = max_chunk_ms.max(wall);
            pricer.observe(e - s, wall);
            window = pricer.next(window, wall, max_iter);
            read_set = write_set;
            passes += 1;
            s = e;
        }
        Ok((passes, read_set, max_chunk_ms))
    }

    /// Run one MODE-2 tile as STEP-BOUNDED passes (see [`OCC_TILE_SAMPLES`]): every pass spans the
    /// whole `[0, max_iter)` and stops each pixel after `step_cap` executed steps, and passes repeat
    /// until the shader reports no pixel still running (`CTR_CHUNK_RUNNING`, cleared before and read
    /// after each pass — the read is also the pass's fence). Pass 0 starts from scratch; later
    /// passes set `start_iter = 1`, which the chunk shader reads only as "resume from state". Same
    /// return and accounting as [`Self::run_tile`]; `max_work` records the largest
    /// `running × step_cap`, the pixel-steps a pass was allowed, and `packs` counts the times the tile
    /// packed ([`Packer`]).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_tile_steps(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        iter_bg: &wgpu::BindGroup,
        counters_buf: &wgpu::Buffer,
        running_read: &wgpu::Buffer,
        iu: &mut IterUniforms,
        iter_uniform: &wgpu::Buffer,
        grid: [u32; 2],
        max_iter: u32,
        steps: &mut StepPricer,
        cancel: Option<&std::sync::atomic::AtomicBool>,
        deadline: Option<std::time::Instant>,
        wall_sum_ms: &mut f64,
        max_work: &mut u64,
        packs: &mut u32,
    ) -> Result<(u32, usize, f64), GpuError> {
        let area = grid[0] as u64 * grid[1] as u64;
        let slot = (crate::CTR_CHUNK_RUNNING * 4) as u64;
        let mut read_set = 0usize;
        let mut passes = 0u32;
        let mut max_chunk_ms = 0.0f64;
        let mut active = area; // pixels still running when this pass starts
        // The tile trace's running totals of sampled loop trips, full steps and df32 full steps.
        let mut seen = [0u64; 3];
        // The packed grid this tile's passes run over once it has packed (see `Packer`).
        let mut packed: Option<PackedGrid> = None;
        loop {
            if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
                return Err(GpuError::Canceled);
            }
            if passes > 0 && deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                return Err(GpuError::Canceled);
            }
            let cap = steps.cap_for(area, active, passes == 0);
            crate::dispatch_guard::admit(iu.mode, iu.formula, active * cap as u64)?;
            *max_work = (*max_work).max(active * cap as u64);
            iu.start_iter = u32::from(passes > 0);
            iu.end_iter = max_iter;
            iu.tail[1] = cap;
            queue.write_buffer(iter_uniform, 0, bytemuck::bytes_of(iu));
            if let Some(pk) = &self.pack {
                pk.write(queue, packed.as_ref());
            }
            let t = std::time::Instant::now();
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("export.tilesteps_enc"),
            });
            if passes == 0 {
                // The tile's counter epoch starts with its first pass; later passes accumulate.
                enc.clear_buffer(counters_buf, 0, None);
            } else {
                enc.clear_buffer(counters_buf, slot, Some(4));
            }
            {
                let attach = |v| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                });
                // A packed tile runs over its grid; a whole tile over its own state. With a packer,
                // the whole-tile passes run the packed entry point too and list their running
                // pixels in `lists[0]` (bind group 1 writes it).
                let (write, read_bg, scissor) = match (&self.pack, &packed) {
                    (Some(pk), Some(g)) => (&pk.state[1 - g.read], &pk.state_bg[g.read], [g.w, g.rows]),
                    _ => (&self.state[1 - read_set], &self.state_bg[read_set], grid),
                };
                let attachments: Vec<_> = write.iter().map(attach).collect();
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("export.tilesteps_pass"),
                    color_attachments: &attachments,
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                match &self.pack {
                    Some(pk) => {
                        pass.set_pipeline(&pk.pass_pipeline);
                        pass.set_bind_group(2, &pk.bg[packed.map_or(1, |g| g.list)], &[]);
                    }
                    None => pass.set_pipeline(&self.chunk_pipeline),
                }
                pass.set_bind_group(0, iter_bg, &[]);
                pass.set_bind_group(1, read_bg, &[]);
                pass.set_scissor_rect(0, 0, scissor[0], scissor[1]);
                pass.draw(0..3, 0..1);
            }
            let first = (crate::CTR_STEP_PX * 4) as u64;
            enc.copy_buffer_to_buffer(counters_buf, first, running_read, 0, (RUNNING_READ_WORDS * 4) as u64);
            queue.submit(std::iter::once(enc.finish()));
            let rx = map_read(running_read);
            // Bounded, cancel- and device-loss-aware, like every other wait here.
            await_readback(device, &rx, cancel, None).into_result()?;
            let words: Vec<u32> = {
                let mapped = running_read.slice(..).get_mapped_range();
                let v = mapped.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
                drop(mapped);
                running_read.unmap();
                v
            };
            let running = words[RUNNING_READ_WORDS - 1];
            let wall = t.elapsed().as_secs_f64() * 1000.0;
            if tile_trace_on() {
                // Sampled loop trips so far this tile (1 px in 64); the pass's share is the delta.
                let w = |i: usize| words[i - crate::CTR_STEP_PX] as u64 | (words[i - crate::CTR_STEP_PX + 1] as u64) << 32;
                let now = [w(crate::CTR_STEP_EXEC), w(crate::CTR_STEP_FULL), w(crate::CTR_STEP_BIG)];
                let [px_steps, full, big] = [0, 1, 2].map(|i| 64 * now[i].saturating_sub(seen[i]));
                seen = now;
                eprintln!(
                    "[fd-export] steps pass {passes} cap={cap} wall={wall:.1}ms running={running} active={active} \
px_steps={px_steps} ns_per={:.3} packed={} full={full} full_df32={big}",
                    wall * 1.0e6 / px_steps.max(1) as f64,
                    packed.map_or(0, |g| g.n)
                );
            }
            *wall_sum_ms += wall;
            // Into the profiler's accumulator too — see the note in `run_tile`.
            crate::timing::accumulate(wall, 0.0);
            crate::pass_sink::report(wall);
            max_chunk_ms = max_chunk_ms.max(wall);
            steps.observe(wall, active, cap);
            active = running as u64;
            passes += 1;
            match &mut packed {
                Some(g) => g.read = 1 - g.read,
                None => read_set = 1 - read_set,
            }
            let Some(pk) = &self.pack else {
                if running == 0 {
                    break;
                }
                continue;
            };
            // The pass listed its running pixels in the list its bind group writes.
            let listed = packed.map_or(0, |g| 1 - g.list);
            let space = packed.map_or(area, |g| g.n as u64);
            let pack_now = running > 0
                && running as u64 * 2 <= space
                && running as u64 <= pk.side as u64 * pk.side as u64
                && (packed.is_none() || space > PACK_MIN_REPACK);
            if running == 0 || pack_now {
                // The grid's pixels, settled and running, back into the tile before it repacks or
                // resolves. (Queued behind the pass; the next pass's read is the fence.)
                if let Some(g) = packed.take() {
                    pk.scatter(device, queue, iter_bg, &self.state[read_set], &g);
                }
            }
            if running == 0 {
                break;
            }
            if pack_now {
                packed = Some(pk.gather(device, queue, iter_bg, &self.state_bg[read_set], running, listed));
                *packs += 1;
            }
        }
        // Leave the uniform as a plain chunk pass would: the resolve reads no cap, but nothing
        // after this tile should inherit one.
        iu.tail[1] = 0;
        Ok((passes, read_set, max_chunk_ms))
    }
}
