//! One export tile and the frame around it: `TileOut`, `TileRenderer`, the tile sums, the count base's resolution, and `render_export_impl`/`render_export_at`.

use super::*;

/// One tile's output and what it cost (see [`ExportResult`] for the meaning of each figure).
pub(crate) struct TileOut {
    x0: u32,
    y0: u32,
    pub(crate) w: u32,
    pub(crate) h: u32,
    /// Linear RGBA, row-major, `w*h*4` floats.
    rgba: Vec<f32>,
    /// An iterate-only tile's aux target the same way, where its frame carries the final angle
    /// (coloring plan D1); else empty.
    aux: Vec<f32>,
    counters: [u64; crate::COUNTER_SLOTS],
    pub(crate) iterate_ms: f64,
    pub(crate) color_ms: f64,
    wall_ms: f64,
    /// `Some(passes)` when the tile took the chunked entry point.
    chunked: Option<u32>,
    max_dispatch_ms: f64,
    max_work: u64,
    packs: u32,
}

/// One device's means of rendering tiles of one export: its pipelines, its copy of the reference,
/// the uniforms, and the pricers that size its chunk windows and step passes (which change how a
/// tile is dispatched, never a pixel: "bit-identical for any window", see `ChunkPricer`).
pub(crate) struct TileRenderer<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    req: &'a ExportRequest,
    plan: ExportPlan,
    /// `fs_iterate`, whole or split by precision mode (`iter_split`).
    iter_pipeline: crate::iter_split::ModePipelines,
    color_pipeline: wgpu::RenderPipeline,
    color_bgl: wgpu::BindGroupLayout,
    chunker: Option<TileChunker>,
    pricer: ChunkPricer,
    steps: StepPricer,
    running_read: wgpu::Buffer,
    iter_uniform: wgpu::Buffer,
    color_uniform: wgpu::Buffer,
    counters_buf: wgpu::Buffer,
    counters_read: wgpu::Buffer,
    iter_bg: wgpu::BindGroup,
    lut_buf: wgpu::Buffer,
    /// The reference (orbit, BLA, u-space BLA) on this device, bound in `iter_bg`.
    _orbit_buf: wgpu::Buffer,
    /// The full-resolution step (hi, lo per axis) and iteration resolution.
    step: [f32; 4],
    full: [f32; 2],
    /// [`ExportRequest::ref_fold`], scanned once for every tile.
    fold: [u32; 4],
    /// The iterations a tile that runs whole asks for: the request's, or fewer while it climbs
    /// ([`Self::tile_climbing`]).
    ask: u32,
    /// The color uniforms every tile shares, but for its apron (`tile_apron`), written per tile.
    cu: ColorUniforms,
    /// Read back each tile's ITERATION values (the G-buffer `fs_iterate` writes) instead of its
    /// colors: [`render_iter_multi`], whose caller colors the whole frame once it knows the frame's
    /// escape range (a normalized export). Requires `ss = 1`, so a tile's iteration texture is the
    /// tile's own size.
    pub(crate) iter_only: bool,
}

impl<'a> TileRenderer<'a> {
    /// `cache`: the device's kept shader and pipelines ([`ExportCache`]); a custom formula's are never kept.
    pub(crate) fn new(
        device: &'a wgpu::Device,
        queue: &'a wgpu::Queue,
        req: &'a ExportRequest,
        plan: ExportPlan,
        cache: Option<&ExportCache>,
    ) -> Result<Self, GpuError> {
        let (w, h, ss) = (plan.w, plan.h, plan.ss);
        // The fixed shader's module, layouts and pipelines from the cache the device's owner keeps
        // (`ExportCache`); without one, or for a custom formula, this export builds its own.
        let cache = match cache.filter(|_| req.custom.is_none()) {
            Some(c) if !c.serves(device) => {
                eprintln!("[fd-export] an export cache was handed another device: this export builds its own pipelines");
                None
            }
            c => c,
        };
        let ExportBase { shader, iter_bgl, color_bgl, iter_layout, color_layout } =
            cache.map_or_else(|| ExportBase::new(device, req.custom.as_deref()), ExportCache::base);
        // A frame whose inside is colored by the period iterates with the walk's module, its four-target
        // chunk passes too; its color pass, and every other frame's pipelines, with the fixed one
        // (`renderer_wgsl`: the walk's calls cost every module that has them ~20% of a cold compile).
        let walk = req.period_walk();
        let chunk_walk = walk && plan.aux.is_some();
        // A frame with an active element, the mirrors' module (`renderer_wgsl_optics`), its chunk passes too.
        let term = req.mass_term();
        let optics = term.optics();
        let walk_shader = if optics {
            Some(cache.map_or_else(
                || crate::optics_module_for(device, term),
                |c| c.optics_shader(term),
            ))
        } else {
            walk.then(|| {
                cache.map_or_else(
                    || crate::walk_shader_module(device),
                    ExportCache::walk_shader,
                )
            })
        };
        let iter_shader = walk_shader.as_ref().unwrap_or(&shader);
        // The u-space BLA is compiled into every iterate pipeline of a render whose request carries a
        // tree — the single-pass control included, so the two agree as they do without one.
        // Split on OpenGL (`iter_split`); a custom formula's module keeps its own, leaner mode 2.
        let build_iter = || {
            let split = match req.custom {
                None => crate::iter_split::SplitModules::new(
                    device,
                    crate::renderer_wgsl_for(walk, term),
                    "export.shader",
                ),
                Some(_) => None,
            };
            crate::iter_split::SplitModules::build(split.as_ref(), iter_shader, |m, half| {
                crate::fullscreen_pipeline_c(
                    device,
                    m,
                    &iter_layout,
                    "fs_iterate",
                    &[ITER_FORMAT, ITER_FORMAT],
                    &format!("export.iter_pipeline{half}"),
                    crate::iter_constants(
                        plan.rn_bla,
                        req.trap_tier(),
                        req.period_walk(),
                        req.shape_pipelines(),
                        req.mass_term(),
                    ),
                )
            })
        };
        let iter_pipeline = match cache {
            Some(c) => c.iter(
                plan.rn_bla,
                req.trap_tier(),
                req.period_walk(),
                req.shape_pipelines(),
                req.mass_term(),
                build_iter,
            ),
            None => build_iter(),
        };
        // The color pass is the fixed module's (`pipeline_compile`: each module's pipelines under its
        // own source).
        if walk {
            crate::pipeline_compile::set_source(0);
        }
        let lines = req.angle_lines();
        let build_color = || {
            crate::color_hook::color_pipeline(
                device, &shader, &color_layout, EXPORT_FORMAT, "export.color_pipeline", req.color_hook.as_deref(), lines,
            )
        };
        let color_pipeline = match cache {
            Some(c) => c.color(req.color_hook.as_deref(), lines, build_color),
            None => build_color(),
        };

        // ⚠BUILT UP FRONT WHEN IN SCOPE, NOT LAZILY — and that is a CORRECTNESS requirement, not a
        // preference. `fs_iterate` and `fs_iterate_chunk` are separate entry points compiled
        // independently, and on this backend they do NOT produce identical arithmetic: measured on the
        // corpus's 06-seahorse-1e24 at ss=2, chunked against unchunked differs on 279 pixels and 47
        // rebases out of 30.8M, and it still differs (378 px, 67 rebases) when the chunked path is
        // forced to run in ONE window with no state round-trip at all. So the divergence is the
        // COMPILED PROGRAM, not the boundary — the same NVIDIA folding family as the df32 EFTs.
        //
        // Building lazily meant a single frame mixed both programs: `pricer.observe` runs on unchunked
        // tiles too (deliberately — a hot tile must be able to teach the pricer), so the first hot tile
        // flipped the rest of the render onto the other entry point. The rendered image therefore
        // depended on the tile budget, the adaptive cap, and where in the frame the expensive region
        // sat. Measured: budgets 10e9/20e9/40e9 gave 57- and 40-pixel disagreements against the
        // reference. With one entry point for the whole render, the same three budgets give ZERO.
        //
        // The cost the old note worried about is still respected: a tile that does not need splitting
        // runs ONE window, i.e. the same single dispatch it always did, plus one `fs_resolve` pass.
        // What we now pay unconditionally within scope is the two pipelines and the ping-pong state
        // textures (the pipelines once per device where its owner keeps an `ExportCache`, as the method
        // sheet's and the second card's workers do). The corrector's loop (`render_iter_tiled`) keeps its lazy build for now — it calls
        // in up to 64 times per render, where that setup was measured at ~7 s (bench scene 04,
        // 14.3 s -> 21.7 s).
        if optics {
            crate::pipeline_compile::set_source(term.source());
        } else if chunk_walk {
            crate::pipeline_compile::set_source(crate::WALK_SOURCE);
        }
        let chunker: Option<TileChunker> = if plan.chunk_scope {
            Some(TileChunker::new(
                device,
                if chunk_walk || optics {
                    iter_shader
                } else {
                    &shader
                },
                &iter_bgl,
                plan.fe,
                plan.state_size,
                plan.occupancy,
                plan.rn_bla,
                plan.aux,
                chunk_walk,
                req.mass_term(),
                cache,
            ))
        } else {
            None
        };
        let running_read = make_running_read(device);

        let uniform = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let iter_uniform = uniform("export.iter_uniform", std::mem::size_of::<IterUniforms>() as u64);
        let color_uniform = uniform("export.color_uniform", std::mem::size_of::<ColorUniforms>() as u64);

        let IterSet { orbit_buf, counters_buf, counters_read, iter_bg } = iter_set(device, queue, req, &iter_bgl, &iter_uniform, "export.counters_read")?;

        // Coloring uniform is constant across tiles; step is the full-resolution step. So is the
        // palette LUT beside it — one write, then every tile colors through the same table.
        let lut_buf = crate::make_lut_buffer(device);
        let (lut_len, lut_smooth) = crate::write_lut(queue, &lut_buf, &req.lut, req.lut_smooth);
        let iw = req.interior.upload(queue, &lut_buf);
        // The tile path filters at the request's width where the one-pass path filters at 1; every
        // other word is the same request's, built once in `color_uniforms_for` (hygiene stage 4a).
        let cu = ColorUniforms { aa_filter: req.aa_filter.max(1), ..color_uniforms_for(req, ss, w, h, lut_len, lut_smooth, iw) };
        queue.write_buffer(&color_uniform, 0, bytemuck::bytes_of(&cu));
        let split = |v: f64| -> (f32, f32) {
            let hi = v as f32;
            (hi, (v - hi as f64) as f32)
        };
        // Step mantissa = span_mantissa (already × 2^-delta_exp) / texdim — O(1), no overflow.
        let (sxh, sxl) = split(req.span_mantissa.x / (w as f64 * ss as f64));
        let (syh, syl) = split(req.span_mantissa.y / (h as f64 * ss as f64));
        Ok(Self {
            device,
            queue,
            req,
            plan,
            iter_pipeline,
            color_pipeline,
            color_bgl,
            chunker,
            pricer: ChunkPricer::for_pass(req.pass_ms)
                .with_card(req.card_step_ms_priced(plan.aux.is_some()), plan_tile_samples(&plan))
                .with_serial(req.chunk_serial_ms(plan.aux.is_some())),
            steps: StepPricer::for_pass(req.pass_ms).with_card(card_step_ms(req.mode)),
            running_read,
            iter_uniform,
            color_uniform,
            counters_buf,
            counters_read,
            iter_bg,
            lut_buf,
            _orbit_buf: orbit_buf,
            step: [sxh, sxl, syh, syl],
            full: [w as f32 * ss as f32, h as f32 * ss as f32],
            fold: req.ref_fold(),
            ask: req.max_iter,
            cu,
            iter_only: false,
        })
    }

    /// Render the tile at output pixel `(tx0, ty0)`, `tw`×`th`.
    pub(crate) fn tile(&mut self, tx0: u32, ty0: u32, tw: u32, th: u32, cancel: &std::sync::atomic::AtomicBool) -> Result<TileOut, GpuError> {
        let (device, queue, req) = (self.device, self.queue, self.req);
        let ss = self.plan.ss;
        let t_tile = std::time::Instant::now();
        let (mut iterate_ms, mut color_ms, mut max_dispatch_ms, mut max_work, mut packs) = (0.0f64, 0.0f64, 0.0f64, 0u64, 0u32);
        // A lit export's apron (`ExportPlan::apron`): output pixels past each side that has a
        // neighboring tile, iterated with the tile so the color pass reads the frame's pixels
        // there. Never for an iterate-only tile, whose texture is read back as the tile.
        let apron = if self.iter_only { 0 } else { self.plan.apron };
        let sides = tile_apron_sides(tx0, ty0, tw, th, self.plan.w, self.plan.h, apron);
        let [al, at, ar, ab] = sides;
        let iw = (tw + al + ar) * ss;
        let ih = (th + at + ab) * ss;
        // The color uniforms' per-tile words: the apron, and a spotlight in the tile's own
        // coordinates (`tile_vignette`).
        let spot = self.cu.vig_on == 1;
        if apron > 0 || spot {
            let mut cu = ColorUniforms { tile_apron: pack_tile_apron(sides), ..self.cu };
            if spot {
                let (c, r, s) = tile_vignette(self.cu.vig_center, self.cu.vig_radius, self.cu.vig_soft, tx0, ty0, tw, th, self.plan.w, self.plan.h);
                (cu.vig_center, cu.vig_radius, cu.vig_soft) = (c, r, s);
            }
            queue.write_buffer(&self.color_uniform, 0, bytemuck::bytes_of(&cu));
        }
        let [sxh, sxl, syh, syl] = self.step;

        let mut iu = IterUniforms {
            max_iter: self.ask,
            step: [sxh, sxl, syh, syl],
            res: self.full,
            px_offset: [((tx0 - al) * ss) as f32 + req.jitter[0] * ss as f32, ((ty0 - at) * ss) as f32 + req.jitter[1] * ss as f32],
            orbit_stats: req.iter_stats().bits(),
            stripe_freq: req.stripe_freq,
            trap_type: req.trap_type,
            aux_on: crate::aux_on_word( req.iter_stats().accumulates(), req.stripe_tail, req.stripe_tail_len, req.shape_kind.gpu_id(), ),
            start_iter: 0,
            end_iter: 0,
            gather: [0; 2],
            fold: self.fold,
            trap: crate::trap_uniform(req.trap_place),
            trap_in: crate::trap_in_uniform(req.trap_type, req.trap_place, req.trap_in, req.iter_stats().has(fractadyne_core::coloring::Stat::Trap)).0,
            trap_in_row: crate::trap_in_uniform(req.trap_type, req.trap_place, req.trap_in, req.iter_stats().has(fractadyne_core::coloring::Stat::Trap)).1,
            outline_row: req.outline_row(),
            trap_tail: crate::trap_tail_row(req.trap_tail, req.iter_stats().has(fractadyne_core::coloring::Stat::Trap)),
            trap_wave: crate::trap_wave_rows( req.trap_type, req.trap_place, req.trap_in, req.iter_stats().has(fractadyne_core::coloring::Stat::Trap), req.drum_tables_base(), ) .0,
            trap_in_wave: crate::trap_wave_rows( req.trap_type, req.trap_place, req.trap_in, req.iter_stats().has(fractadyne_core::coloring::Stat::Trap), req.drum_tables_base(), ) .1,
            mass_head: crate::mass_rows(req.masses.as_ref()).0,
            mass_rows: crate::mass_rows(req.masses.as_ref()).1,
            optic_head: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).0,
            optic_soft: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).1,
            optic_rows: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).2,
            ..req.iter_uniforms_base()
        };
        queue.write_buffer(&self.iter_uniform, 0, bytemuck::bytes_of(&iu));

        // An iterate-only tile reads its iteration texture back, so that one can be copied from;
        // every other tile keeps the plain one.
        let iter_tex = self.iter_only.then(|| {
            debug_assert_eq!((iw, ih), (tw, th), "an iterate-only tile needs ss = 1");
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("export.iter_tex_read"),
                size: wgpu::Extent3d { width: iw.max(1), height: ih.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::ITER_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        });
        let iter_view = match &iter_tex {
            Some(t) => t.create_view(&wgpu::TextureViewDescriptor::default()),
            None => make_iter_texture(device, [iw, ih]),
        };
        // ...and its aux target too where the frame carries the final angle (coloring plan D1): a
        // normalized export colors from both, and a split read only the iteration values, so such
        // an export rendered on one card.
        let aux_tex = (self.iter_only && !req.iter_stats().is_empty()).then(|| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("export.aux_tex_read"),
                size: wgpu::Extent3d { width: iw.max(1), height: ih.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::ITER_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        });
        let aux_view = match &aux_tex {
            Some(t) => t.create_view(&wgpu::TextureViewDescriptor::default()),
            None => make_iter_texture(device, [iw, ih]),
        };
        let color_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("export.color_tex"),
            size: wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: EXPORT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let color_bg =
            make_color_bg(device, &self.color_bgl, &self.color_uniform, &self.lut_buf, &iter_view, &aux_view);

        let bpp = 16u32; // Rgba32Float
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let unpadded_bpr = tw * bpp;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let out_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("export.readback"),
            size: (padded_bpr * th) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let aux_buf = aux_tex.as_ref().map(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("export.aux_readback"),
                size: (padded_bpr * th) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });

        // Per-pass GPU timestamps — unconditional since D3.1 (the tile already blocks on
        // poll(Wait), so the extra 32-byte map is marginal). Four queries: iterate
        // begin/end (0,1) and color begin/end (2,3), resolved and read after the poll.
        let ts = if device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            let set = device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("export.timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count: 4,
            });
            let resolve = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("export.ts_resolve"),
                size: 256, // >= 4*8 bytes and a multiple of QUERY_RESOLVE_BUFFER_ALIGNMENT
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let read = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("export.ts_read"),
                size: 32,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            Some((set, resolve, read))
        } else {
            None
        };

        // Chunked tiles iterate BEFORE the main encoder: each window is its own polled
        // submission (that is the whole point), and the first window clears the counters.
        let chunked = match self.chunker.as_ref() {
            Some(ch) if self.plan.occupancy => {
                let (passes, read_set, max_chunk) = ch.run_tile_steps(
                    device, queue, &self.iter_bg, &self.counters_buf, &self.running_read, &mut iu,
                    &self.iter_uniform, [iw, ih], req.max_iter, &mut self.steps, Some(cancel), None,
                    &mut iterate_ms, &mut max_work, &mut packs,
                )?;
                max_dispatch_ms = max_dispatch_ms.max(max_chunk);
                Some((passes, read_set))
            }
            Some(ch) => {
                let (passes, read_set, max_chunk) = ch.run_tile(
                    device, queue, &self.iter_bg, &self.counters_buf, &mut iu, &self.iter_uniform,
                    [iw, ih], req.max_iter, &mut self.pricer, Some(cancel), None,
                    &mut iterate_ms, &mut max_work,
                )?;
                max_dispatch_ms = max_dispatch_ms.max(max_chunk);
                Some((passes, read_set))
            }
            None => None,
        };
        if chunked.is_none() {
            // The classic single-dispatch iterate below runs the whole ask in one pass.
            crate::dispatch_guard::admit(req.mode, req.formula, iw as u64 * ih as u64 * self.ask as u64)?;
        }
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("export.encoder"),
        });
        if chunked.is_none() {
            // Zero the event counters before THIS tile's iterate pass, so each tile's counts
            // are read back independently and summed in u64 (no cross-tile u32 wrap). On a
            // chunked tile the first window's encoder already did this.
            enc.clear_buffer(&self.counters_buf, 0, None);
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
            // Chunked: settle the ping-pong state into the tile's G-buffer (`fs_resolve`),
            // so the color pass below is oblivious to how the iterate was dispatched.
            // Unchunked: the classic single-dispatch iterate. Either way the pass writes
            // iter/aux and the iterate timestamps bracket it.
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("export.iter_pass"),
                color_attachments: &[attach(&iter_view), attach(&aux_view)],
                depth_stencil_attachment: None,
                timestamp_writes: ts.as_ref().map(|(set, _, _)| {
                    wgpu::RenderPassTimestampWrites {
                        query_set: set,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }
                }),
                occlusion_query_set: None,
            });
            match (self.chunker.as_ref(), chunked) {
                (Some(ch), Some((_, read_set))) => {
                    pass.set_pipeline(&ch.resolve_pipeline);
                    pass.set_bind_group(0, &self.iter_bg, &[]);
                    pass.set_bind_group(1, &ch.state_bg[read_set], &[]);
                    pass.draw(0..3, 0..1);
                }
                _ => {
                    pass.set_pipeline(self.iter_pipeline.for_mode(self.req.mode));
                    pass.set_bind_group(0, &self.iter_bg, &[]);
                    pass.draw(0..3, 0..1);
                }
            }
        }
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("export.color_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: ts.as_ref().map(|(set, _, _)| {
                    wgpu::RenderPassTimestampWrites {
                        query_set: set,
                        beginning_of_pass_write_index: Some(2),
                        end_of_pass_write_index: Some(3),
                    }
                }),
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.color_pipeline);
            pass.set_bind_group(0, &color_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        if let Some((set, resolve, read)) = &ts {
            enc.resolve_query_set(set, 0..4, resolve, 0);
            enc.copy_buffer_to_buffer(resolve, 0, read, 0, 32);
        }
        enc.copy_buffer_to_buffer(
            &self.counters_buf, 0, &self.counters_read, 0, (crate::COUNTER_SLOTS * 4) as u64,
        );
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                // The colors, or for an iterate-only tile the iteration values (same format, same
                // size at ss = 1). The color pass above still runs: it keeps the timestamp layout.
                texture: iter_tex.as_ref().unwrap_or(&color_tex),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &out_buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(th),
                },
            },
            wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
        );
        if let (Some(tex), Some(buf)) = (&aux_tex, &aux_buf) {
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                wgpu::TexelCopyBufferInfo {
                    buffer: buf,
                    layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded_bpr), rows_per_image: Some(th) },
                },
                wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
            );
        }
        queue.submit(std::iter::once(enc.finish()));

        let slice = out_buf.slice(..);
        let rx = map_read(&out_buf);
        // The aux readback is driven by the same submission: the poll that completes the one above
        // has fired its callback too.
        let aux_rx = aux_buf.as_ref().map(|buf| {
            map_read(buf)
        });
        let ts_rx = ts.as_ref().map(|(_, _, read)| {
            map_read(read)
        });
        let ctr_rx = map_read(&self.counters_read);
        // Bounded wait for THIS tile's output readback instead of an unbounded `poll(Wait)`:
        // honors the export's cancel flag (shutdown / superseded) and surfaces a lost device
        // rather than hanging the export worker. The counter/timestamp `recv()`s below are
        // driven by the same submission, so the poll that completes this one has already fired
        // their callbacks — they no longer block.
        await_readback(device, &rx, Some(cancel), None).into_result()?;

        // This tile's event counts (u64: the caller sums them across tiles).
        let mut counters = [0u64; crate::COUNTER_SLOTS];
        if ctr_rx.recv().map(|r| r.is_ok()).unwrap_or(false) {
            let mapped = self.counters_read.slice(..).get_mapped_range();
            let tile_ctr: &[u32] = bytemuck::cast_slice(&mapped[..crate::COUNTER_SLOTS * 4]);
            for (sum, &c) in counters.iter_mut().zip(tile_ctr) {
                *sum += c as u64;
            }
            drop(mapped);
            self.counters_read.unmap();
        }

        // Resolved timestamps → pure-GPU iterate/color ms (ticks × the queue's timestamp
        // period), accumulated into the active `timing::capture` scope.
        if let (Some((_, _, read)), Some(ts_rx)) = (&ts, &ts_rx) {
            if ts_rx.recv().map(|r| r.is_ok()).unwrap_or(false) {
                let mapped = read.slice(..).get_mapped_range();
                let t: &[u64] = bytemuck::cast_slice(&mapped[..32]);
                let period = queue.get_timestamp_period() as f64; // ns per tick
                let it_ms = t[1].saturating_sub(t[0]) as f64 * period / 1.0e6;
                let co_ms = t[3].saturating_sub(t[2]) as f64 * period / 1.0e6;
                drop(mapped);
                read.unmap();
                iterate_ms += it_ms;
                color_ms += co_ms;
                crate::timing::accumulate(it_ms, co_ms);
                crate::pass_sink::report(it_ms + co_ms);
            }
        }

        let data = slice.get_mapped_range();
        let row_floats = (tw * 4) as usize;
        let mut rgba = vec![0.0_f32; row_floats * th as usize];
        for r in 0..th as usize {
            let src = r * padded_bpr as usize;
            let src_row: &[f32] = bytemuck::cast_slice(&data[src..src + unpadded_bpr as usize]);
            rgba[r * row_floats..(r + 1) * row_floats].copy_from_slice(src_row);
        }
        drop(data);
        out_buf.unmap();
        let mut aux = Vec::new();
        if let (Some(buf), Some(arx)) = (&aux_buf, aux_rx) {
            if !arx.recv().map(|r| r.is_ok()).unwrap_or(false) {
                return Err(GpuError::Readback("the tile's aux plane could not be read back".into()));
            }
            let data = buf.slice(..).get_mapped_range();
            aux = vec![0.0_f32; row_floats * th as usize];
            for r in 0..th as usize {
                let src = r * padded_bpr as usize;
                let src_row: &[f32] = bytemuck::cast_slice(&data[src..src + unpadded_bpr as usize]);
                aux[r * row_floats..(r + 1) * row_floats].copy_from_slice(src_row);
            }
            drop(data);
            buf.unmap();
        }

        let wall_ms = t_tile.elapsed().as_secs_f64() * 1000.0;
        if chunked.is_none() {
            max_dispatch_ms = max_dispatch_ms.max(wall_ms);
            max_work = max_work.max(iw as u64 * ih as u64 * self.ask as u64);
            // An UNCHUNKED tile is still evidence: it ran the full ask in `wall_ms`, so it
            // prices the serial chain exactly as a window would. Feeding it in is what keeps
            // the lazy trigger honest — a render whose ask fits one opening window but whose
            // tiles turn out slow anyway will raise the high-water mark here, shrink the
            // opening below the ask, and start chunking from the next tile on. (The wall
            // includes readback and the color pass, so it over-prices slightly — the safe
            // direction: chunking engages sooner, never later.)
            self.pricer.observe(self.ask, wall_ms);
        }
        Ok(TileOut {
            x0: tx0,
            y0: ty0,
            w: tw,
            h: th,
            rgba,
            aux,
            counters,
            iterate_ms,
            color_ms,
            wall_ms,
            chunked: chunked.map(|(p, _)| p),
            max_dispatch_ms,
            max_work,
            packs,
        })
    }

    /// The tile `rect` (`[x, y, w, h]`) of a frame that runs WHOLE and whose iterations one pass may
    /// not hold ([`ExportRequest::masses_whole_most`]): rendered at `open` iterations, and again at more
    /// while a point of it is neither out nor at the request's own count, each step up as far as the
    /// pass before it measured safe ([`climb_ask`]). A tile that cannot climb is cut in four, down to
    /// [`CLIMB_TILE_MIN`]; past that the request is refused, as before every request was. A tile no
    /// point of which ran out is exactly the one the whole count gives. Its pieces go to `out`.
    pub(crate) fn tile_climbing(
        &mut self,
        rect: [u32; 4],
        open: u32,
        cancel: &std::sync::atomic::AtomicBool,
        out: &mut Vec<TileOut>,
    ) -> Result<(), GpuError> {
        let (full, serial) = (self.req.max_iter, self.req.masses_serial_ms());
        let mut todo = vec![(rect, open.min(full))];
        while let Some(([x, y, w, h], mut ask)) = todo.pop() {
            let (mut spent, mut hottest) = (0.0f64, 0.0f64);
            loop {
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err(GpuError::Canceled);
                }
                self.ask = ask;
                let tile = self.tile(x, y, w, h, cancel);
                self.ask = full;
                let mut tile = tile?;
                let left = tile.counters[crate::CTR_MAXITER];
                // The card's own time where it has one: the wall holds the readback and the queue too.
                let ms = if tile.iterate_ms > 0.0 { tile.iterate_ms } else { tile.wall_ms };
                spent += tile.iterate_ms;
                hottest = hottest.max(tile.max_dispatch_ms);
                if tile_trace_on() && (left > 0 || ask > open) {
                    eprintln!("[fd-export] tile {x},{y} {w}x{h} at {ask} of {full} iterations: {ms:.1} ms, {left} points left");
                }
                if left == 0 || ask >= full {
                    (tile.iterate_ms, tile.max_dispatch_ms) = (spent, hottest);
                    out.push(tile);
                    break;
                }
                if let Some(next) = climb_ask(ask, full, ms, serial) {
                    ask = next;
                } else if w > CLIMB_TILE_MIN || h > CLIMB_TILE_MIN {
                    let (l, t) = (w.div_ceil(2), h.div_ceil(2));
                    let parts = [[x, y, l, t], [x + l, y, w - l, t], [x, y + t, l, h - t], [x + l, y + t, w - l, h - t]];
                    todo.extend(parts.into_iter().filter(|p| p[2] > 0 && p[3] > 0).map(|p| (p, ask)));
                    break;
                } else {
                    return Err(GpuError::MassesTooLong { iters: full, most: open });
                }
            }
        }
        Ok(())
    }
}

/// The side, in output pixels, below which a tile that cannot climb ([`TileRenderer::tile_climbing`]) is
/// not cut again: its time is one chain's, whatever its area.
const CLIMB_TILE_MIN: u32 = 8;

/// The running totals of a render's tiles, and the image they are assembled into.
pub(crate) struct TileSum {
    w: u32,
    pixels: Vec<f32>,
    /// The aux plane the same way, from tiles that read theirs back ([`TileOut::aux`]); else empty.
    aux: Vec<f32>,
    ctr_sum: [u64; crate::COUNTER_SLOTS],
    iterate_ms: f64,
    color_ms: f64,
    max_dispatch_ms: f64,
    max_work: u64,
    tiles_total: u32,
    tiles_chunked: u32,
    chunk_passes: u32,
    packs: u32,
    pub(crate) done_px: u64,
}

impl TileSum {
    pub(crate) fn new(w: u32, h: u32) -> Self {
        Self {
            w,
            pixels: vec![0.0_f32; (w as usize) * (h as usize) * 4],
            aux: Vec::new(),
            ctr_sum: [0; crate::COUNTER_SLOTS],
            iterate_ms: 0.0,
            color_ms: 0.0,
            max_dispatch_ms: 0.0,
            max_work: 0,
            tiles_total: 0,
            tiles_chunked: 0,
            chunk_passes: 0,
            packs: 0,
            done_px: 0,
        }
    }

    pub(crate) fn add(&mut self, t: &TileOut) {
        let row_floats = (t.w * 4) as usize;
        for r in 0..t.h {
            let dst = (((t.y0 + r) * self.w + t.x0) * 4) as usize;
            self.pixels[dst..dst + row_floats].copy_from_slice(&t.rgba[r as usize * row_floats..(r as usize + 1) * row_floats]);
        }
        if !t.aux.is_empty() {
            if self.aux.is_empty() {
                self.aux = vec![0.0_f32; self.pixels.len()];
            }
            for r in 0..t.h {
                let dst = (((t.y0 + r) * self.w + t.x0) * 4) as usize;
                self.aux[dst..dst + row_floats].copy_from_slice(&t.aux[r as usize * row_floats..(r as usize + 1) * row_floats]);
            }
        }
        for (sum, &c) in self.ctr_sum.iter_mut().zip(&t.counters) {
            *sum += c;
        }
        self.iterate_ms += t.iterate_ms;
        self.color_ms += t.color_ms;
        self.max_dispatch_ms = self.max_dispatch_ms.max(t.max_dispatch_ms);
        self.max_work = self.max_work.max(t.max_work);
        self.tiles_total += 1;
        self.tiles_chunked += u32::from(t.chunked.is_some());
        self.chunk_passes += t.chunked.unwrap_or(0);
        self.packs += t.packs;
        self.done_px += (t.w as u64) * (t.h as u64);
    }

    pub(crate) fn finish(self, h: u32, ss: u32) -> ExportResult {
        ExportResult {
            count_base: 0,
            width: self.w,
            height: h,
            ss,
            pixels: self.pixels,
            iterate_ms: self.iterate_ms,
            color_ms: self.color_ms,
            counters: self.ctr_sum,
            max_dispatch_ms: self.max_dispatch_ms,
            max_dispatch_work: self.max_work,
            chunk_passes: self.chunk_passes,
            tiles_total: self.tiles_total,
            tiles_chunked: self.tiles_chunked,
            packs: self.packs,
            aux: self.aux,
        }
    }
}

/// The tile budget of the pass that measures a frame's lowest count ([`measure_count_base`]): the
/// app's correction passes' (`CORRECT_WORK_BUDGET`), which tile a raw plane for the same safety.
const COUNT_BASE_PASS_BUDGET: u64 = 2_000_000_000;

/// The base a frame's counts are stored at when its request leaves it to the render
/// ([`crate::CountBase::Auto`], coloring plan D2): 0 where a base cannot apply
/// ([`ExportRequest::count_base_applies`]) or the budget stops short of [`crate::COUNT_BASE_MIN`];
/// else measured. `None`: the request's own base, already fixed.
pub(crate) fn resolve_count_base(device: &wgpu::Device, queue: &wgpu::Queue, req: &ExportRequest) -> Result<Option<ExportRequest>, GpuError> {
    if req.count_base != crate::CountBase::Auto {
        return Ok(None);
    }
    let base = if req.count_base_applies() && req.max_iter >= crate::COUNT_BASE_MIN { measure_count_base(device, queue, req)? } else { 0 };
    Ok(Some(ExportRequest { count_base: crate::CountBase::Fixed(base), ..req.clone() }))
}

/// A frame's count base from its lowest escape count ([`crate::count_base_for`]), read from the
/// raw plane of the same view at a quarter of its size, one sample a pixel, at base 0: a sixteenth
/// of the samples, and the base sits a whole [`crate::COUNT_BASE_STEP`] below what it found, room
/// for the lower counts between its samples.
fn measure_count_base(device: &wgpu::Device, queue: &wgpu::Queue, req: &ExportRequest) -> Result<u32, GpuError> {
    let pre = ExportRequest {
        width: (req.width / 4).max(16),
        height: (req.height / 4).max(16),
        ss: 1,
        jitter: [0.0, 0.0],
        tile_px_max: None,
        count_base: crate::CountBase::Fixed(0),
        ..req.clone()
    };
    let r = render_iter_tiled(device, queue, &pre, COUNT_BASE_PASS_BUDGET, None, None, None)?;
    let min = r.pixels.chunks_exact(4).map(|p| p[0]).filter(|v| *v >= 0.0).fold(f32::INFINITY, f32::min);
    Ok(crate::count_base_for(min.is_finite().then_some(f64::from(min))))
}

/// Whether a frame rendered at the base its render chose must be rendered again at 0: a pixel
/// escaped below the base (`CTR_BELOW_BASE`), which the measuring pass's samples missed. Its colors
/// are then the frame's as before D2, never worse.
pub(crate) fn below_count_base(auto: bool, out: &ExportResult) -> bool {
    let below = out.counters[crate::CTR_BELOW_BASE];
    if auto && out.count_base > 0 && below > 0 {
        eprintln!("[fd-export] count base {}: {below} samples escaped below it; rendered again at 0", out.count_base);
        return true;
    }
    false
}

pub(crate) fn render_export_impl(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    progress: &std::sync::atomic::AtomicU32,
    cancel: &std::sync::atomic::AtomicBool,
    allow_chunking: bool,
    cache: Option<&ExportCache>,
) -> Result<ExportResult, GpuError> {
    let auto = req.count_base == crate::CountBase::Auto;
    let resolved = resolve_count_base(device, queue, req)?;
    let req = resolved.as_ref().unwrap_or(req);
    let out = render_export_at(device, queue, req, progress, cancel, allow_chunking, cache, None)?;
    if below_count_base(auto, &out) {
        let again = ExportRequest { count_base: crate::CountBase::Fixed(0), ..req.clone() };
        return render_export_at(device, queue, &again, progress, cancel, allow_chunking, cache, None);
    }
    Ok(out)
}

/// [`render_export_impl`] at the request's own base (`count_base_fixed`). `open`: the iterations a
/// frame that runs whole opens its tiles at, for the self-test; `None`: the request's own bound.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_export_at(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    progress: &std::sync::atomic::AtomicU32,
    cancel: &std::sync::atomic::AtomicBool,
    allow_chunking: bool,
    cache: Option<&ExportCache>,
    open: Option<u32>,
) -> Result<ExportResult, GpuError> {
    use std::sync::atomic::Ordering::Relaxed;
    let mut plan = export_plan(&device.limits(), req, allow_chunking);
    // A frame with masses that cannot chunk runs whole, and one pass holds only so many iterations: past
    // that its tiles open there and climb (`tile_climbing`), sized for the count they open at.
    let open = open.filter(|_| !plan.chunk_scope).or_else(|| req.masses_whole_most(plan.chunk_scope));
    if let Some(most) = open {
        plan = export_plan(&device.limits(), &ExportRequest { max_iter: most, ..req.clone() }, allow_chunking);
    }
    let (w, h, ss, tile) = (plan.w, plan.h, plan.ss, plan.tile);
    let mut renderer = TileRenderer::new(device, queue, req, plan, cache)?;
    let mut sum = TileSum::new(w, h);

    // Wall-adaptive cap (see `export_tile_cap`, `TileCap`): starts at the nominal bound, then prices
    // every subsequent tile from the last one's measured wall time. Progress is by PIXELS because the
    // tile count is no longer fixed.
    let mut tcap = TileCap::new(tile);
    let total_px = (w as u64).saturating_mul(h as u64).max(1);

    let mut ty0 = 0u32;
    while ty0 < h {
        let th = if plan.occupancy { plan.row_h.min(h - ty0) } else { tcap.cap.min(h - ty0) };
        let mut tx0 = 0u32;
        while tx0 < w {
            if cancel.load(Relaxed) {
                return Err(GpuError::Canceled);
            }
            let cap = tcap.cap;
            let tw = if plan.occupancy { plan.col_w.min(w - tx0) } else { cap.min(w - tx0).min(th.max(16)) };
            if let Some(open) = open {
                let mut parts = Vec::new();
                renderer.tile_climbing([tx0, ty0, tw, th], open, cancel, &mut parts)?;
                parts.iter().for_each(|p| sum.add(p));
                progress.store(((sum.done_px.saturating_mul(1000)) / total_px) as u32, Relaxed);
                tx0 += tw;
                continue;
            }
            let out = renderer.tile(tx0, ty0, tw, th, cancel)?;
            sum.add(&out);
            progress.store(((sum.done_px.saturating_mul(1000)) / total_px) as u32, Relaxed);
            let chunk_passes = out.chunked.unwrap_or(0);
            if tile_trace_on() {
                eprintln!(
                    "[fd-export] tile {tx0},{ty0} {tw}x{th} ss={ss} wall={:.1}ms \
cap={cap} chunks={chunk_passes} steps={}", out.wall_ms, plan.occupancy
                );
            }
            // Step-bounded tiles keep their size: the step cap bounds each pass, and shrinking the
            // area would only give back the occupancy the tile exists for.
            if chunk_passes <= 1 && !plan.occupancy {
                tcap.observe(tw as u64 * th as u64, out.wall_ms);
            }
            // else: serial regime — the wall is dwell-chain time, which shrinking the AREA cannot
            // reduce (it only multiplies how many chains the frame pays; the same wrong-actuator
            // retreat as the home-from-deep device loss). The chunk windows already bound every
            // dispatch, so the area cap holds its value here.
            tx0 += tw;
        }
        ty0 += th;
    }
    let mut out = sum.finish(h, ss);
    out.count_base = req.count_base_fixed();
    Ok(out)
}
