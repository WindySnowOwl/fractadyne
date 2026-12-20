//! Coloring offscreen iteration buffers: the color pass's uniform for an export (`color_uniforms_for`) and the buffer colorers (`color_iter_buffer*`, `color_lanes`, `color_planes`).

use super::*;

/// The color pass's uniform for coloring a `w × h` image from an `ss`-supersampled main target
/// with `req`'s coloring and an uploaded LUT of `lut_len` entries: no reprojection, the
/// one-tap filter. [`color_iter_buffer_ss`]'s, and the zoom-video assembler's, so a frame
/// assembled from strips is colored exactly as a buffer handed to it would be.
pub(crate) fn color_uniforms_for(req: &ExportRequest, ss: u32, w: u32, h: u32, lut_len: u32, lut_smooth: u32, iw: crate::InteriorWords) -> ColorUniforms {
    let eqw = crate::eq_words(req.equalize.as_ref(), req.palette_fade.equalize.as_ref());
    // The map about the frame's count base (coloring plan D2; base 0: the request's words).
    let (map_offset, map_lo, fade_offset, fade_lo) = req.count_map_words();
    // Each word helper once, its tuple read by field below (hygiene stage 4a, GPU-04: the calls
    // were repeated per field, nineteen for five tuples).
    let band = crate::band_texture_words(req.color_method, req.band_texture);
    let layer = crate::stat_layer_words(req.color_method, req.stat_layer, &req.stat_fit);
    let bump = crate::stat_bump_words(req.color_method, req.stat_bump, &req.stat_fit);
    let gloss = crate::stat_gloss_words(req.color_method, req.stat_gloss, &req.stat_fit);
    let angle = crate::angle_form_words(req.formula);
    ColorUniforms {
        lut_len,
        cycle: req.cycle,
        offset: map_offset,
        ss,
        light: req.light,
        light_angle: req.light_angle,
        light_height: req.light_height,
        de_on: req.de_on,
        de_strength: req.de_strength,
        de_width: req.de_width,
        de_phase: req.de_phase,
        color_method: req.color_method,
        aa_filter: 1,
        reproject: 0,
        uv_offset: [0.0, 0.0],
        uv_scale: 1.0,
        vig_on: req.vignette.on,
        vig_dim: req.vignette.dim,
        vig_soft: req.vignette.soft,
        vig_center: req.vignette.center,
        vig_radius: req.vignette.radius,
        lut_smooth,
        interior_col: req.interior_col,
        out_res: [w as f32, h as f32],
        norm_mode: req.norm_mode,
        norm_lo: map_lo,
        aa_palette: req.aa_palette.gpu_word(),
        fade_weight: req.palette_fade.weight,
        fade_mode: req.palette_fade.mode,
        fade_lo,
        fade_cycle: req.palette_fade.cycle,
        fade_offset,
        // The image is the texture's own base (`w·ss` samples across `w` pixels).
        display_w: 0.0,
        interior_mode: iw.mode,
        lut2_len: iw.lut2_len,
        lut2_smooth: iw.lut2_smooth,
        interior_cycle: iw.cycle,
        interior_offset: iw.offset,
        aa_ln_p: crate::aa_ln_p(req.formula),
        aa_scale: crate::aa_scale(req.aa_sample),
        tap_stride: 0,
        band_tex_center: band.2,
        hook_p: req.hook_params,
        wrap: req.wrap,
        steps: req.steps,
        edge_mode: req.edge.mode,
        edge_curve: req.edge.curve,
        edge_px: req.edge.width,
        edge_strength: req.edge.strength,
        band_tex: band.0,
        band_tex_amount: band.1,
        edge_col: [req.edge.color[0], req.edge.color[1], req.edge.color[2], 1.0],
        grid_on: req.grid.gpu_on(),
        grid_spacing: req.grid.spacing,
        grid_width: req.grid.width,
        grid_strength: req.grid.strength,
        grid_col: req.grid.gpu_color(),
        relief_steep_px: req.relief.gpu_steep_px(),
        relief_highlight: req.relief.gpu_highlight(),
        relief_shininess: req.relief.shininess,
        tile_apron: 0,
        relief_hl_col: req.relief.gpu_color(),
        eq: eqw.row,
        eq_knots: eqw.knots,
        fade_eq_knots: eqw.fade_knots,
        band_tex_near: band.3,
        layer_stat: layer.0,
        layer_blend: layer.1,
        layer_contrast: layer.2,
        layer_opacity: layer.3,
        layer_center: layer.4,
        uv_turn: [0.0; 2],
        bump_stat: bump.0,
        bump_height: bump.1,
        bump_center: bump.2,
        period_strength: iw.period_strength,
        gloss_stat: gloss.0,
        gloss_amount: gloss.1,
        gloss_center: gloss.2,
        count_base: req.count_base_fixed() as f32,
        angle_phase: req.angle.gpu_phase(),
        binary_strength: req.angle.gpu_binary(),
        angle_nu_floor: angle.0,
        ray_base: angle.1,
        period_trap_lo: iw.period_trap[0],
        period_trap_k: iw.period_trap[1],
        bump_contrast: bump.3,
        gloss_contrast: gloss.3,
        shape_kind: req.shape_kind.gpu_id(),
        settles: u32::from(req.settled_lanes()),
        _pad_shape: [0; 2],
    }
}

/// Color an already-computed iteration buffer (main target, `w*h*4` floats: smooth-iter, normal.x,
/// normal.y, DE) into a linear-RGBA image. The multi-reference glitch corrector merges several
/// `render_iter` passes into one glitch-free buffer, then hands it here to be colored. Supports the
/// non-aux coloring methods (smooth / distance / relief / glow — everything that reads only the
/// main target), and with [`color_iter_aux_ss`] those that read the final angle; a method with a
/// running statistic (stripe/TIA/trap) needs what the merged buffer doesn't carry, so the caller
/// renders those uncorrected.
pub fn color_iter_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    iter_pixels: &[f32],
) -> Result<ExportResult, GpuError> {
    color_iter_buffer_ss(device, queue, req, iter_pixels, 1)
}

/// [`color_iter_buffer`] for a SUPERSAMPLED iteration buffer: `iter_pixels` is
/// `(req.width·ss) × (req.height·ss)` texels and the image comes back at `req.width × req.height`,
/// colored by the same `fs_color` taps as [`render_export`] — each output pixel shades its `ss×ss`
/// texels with one palette footprint and averages them, and lighting reads the averaged slope.
/// ⛔The glitch corrector used to color at `ss = 1` and drop the export's supersampling without a
/// word, for every view it corrects (the non-holomorphic families, and every Julia view): a
/// `--ss 3` Burning Ship came out at one sample a pixel. A CPU box-average of a 1× coloring is not
/// the same picture (the palette footprint and the relief neighborhood are sized per OUTPUT
/// pixel), which is why the supersampled buffer is colored here rather than downsampled after.
pub fn color_iter_buffer_ss(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    iter_pixels: &[f32],
    ss: u32,
) -> Result<ExportResult, GpuError> {
    color_planes(device, queue, req, iter_pixels, None, ss)
}

/// [`color_iter_buffer_ss`] with the final angle in `aux_pixels` when the frame carries it (as
/// [`render_iter_tiled_aux`] reads it back; empty, as it is otherwise, for none).
pub fn color_iter_aux_ss(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    iter_pixels: &[f32],
    aux_pixels: &[f32],
    ss: u32,
) -> Result<ExportResult, GpuError> {
    color_planes(device, queue, req, iter_pixels, (!aux_pixels.is_empty()).then_some(aux_pixels), ss)
}

/// [`color_iter_buffer`] with the aux plane too (`aux_pixels`, as [`render_lanes`] reads it back):
/// what an aux method colors, so a frame's lanes colored here are its export (coloring plan B9's
/// check that the lanes are the numbers the picture is made of).
pub fn color_lanes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    iter_pixels: &[f32],
    aux_pixels: &[f32],
) -> Result<ExportResult, GpuError> {
    color_planes(device, queue, req, iter_pixels, Some(aux_pixels), 1)
}

fn color_planes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    iter_pixels: &[f32],
    aux_pixels: Option<&[f32]>,
    ss: u32,
) -> Result<ExportResult, GpuError> {
    let w = req.width.max(1);
    let h = req.height.max(1);
    let ss = ss.max(1);
    // The iteration input, `ss` texels to an output pixel along each axis.
    let (iw, ih) = (w * ss, h * ss);
    assert_eq!(iter_pixels.len(), (iw as usize) * (ih as usize) * 4, "iteration buffer is not (w·ss)×(h·ss)");
    assert!(aux_pixels.is_none_or(|a| a.len() == iter_pixels.len()), "the aux plane is not the iteration plane's size");
    let shader = shader_module(device);
    let color_bgl = color_bind_group_layout(device);
    let color_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("coloriter.layout"),
        bind_group_layouts: &[&color_bgl],
        push_constant_ranges: &[],
    });
    let color_pipeline = crate::color_hook::color_pipeline(
        device, &shader, &color_layout, EXPORT_FORMAT, "coloriter.pipeline", req.color_hook.as_deref(), req.angle_lines(),
    );

    let color_uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("coloriter.uniform"),
        size: std::mem::size_of::<ColorUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let lut_buf = crate::make_lut_buffer(device);
    let (lut_len, lut_smooth) = crate::write_lut(queue, &lut_buf, &req.lut, req.lut_smooth);
    let interior = req.interior.upload(queue, &lut_buf);
    let cu = color_uniforms_for(req, ss, w, h, lut_len, lut_smooth, interior);
    queue.write_buffer(&color_uniform, 0, bytemuck::bytes_of(&cu));

    // Upload the merged iteration buffer into a sampled texture, and the aux plane when one is given;
    // otherwise a zeroed aux (unused for the supported non-aux methods) satisfies the color bind group.
    let make_input = |label| device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: iw, height: ih, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: ITER_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let write = |tex: &wgpu::Texture, data: &[f32]| {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(data),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(iw * 16),
                rows_per_image: Some(ih),
            },
            wgpu::Extent3d { width: iw, height: ih, depth_or_array_layers: 1 },
        );
    };
    let iter_tex = make_input("coloriter.iter");
    write(&iter_tex, iter_pixels);
    let aux_tex = make_input("coloriter.aux");
    match aux_pixels {
        Some(a) => write(&aux_tex, a),
        None => write(&aux_tex, &vec![0.0_f32; (iw as usize) * (ih as usize) * 4]),
    }
    let iter_view = iter_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let aux_view = aux_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let color_bg =
        make_color_bg(device, &color_bgl, &color_uniform, &lut_buf, &iter_view, &aux_view);

    let color_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("coloriter.out"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: EXPORT_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let bpp = 16u32;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let unpadded_bpr = w * bpp;
    let padded_bpr = unpadded_bpr.div_ceil(align) * align;
    let out_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("coloriter.readback"),
        size: (padded_bpr * h) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    // Color begin/end timestamps, so the normalized and corrected exports (which color here)
    // report `gpu_color` like `render_export` does instead of 0.0.
    let ts = device.features().contains(wgpu::Features::TIMESTAMP_QUERY).then(|| {
        let set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("coloriter.timestamps"),
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        });
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("coloriter.ts_resolve"),
            size: 256, // >= 2*8 bytes and a multiple of QUERY_RESOLVE_BUFFER_ALIGNMENT
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("coloriter.ts_read"),
            size: 16,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        (set, resolve, read)
    });

    let mut enc =
        device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("coloriter.enc") });
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("coloriter.pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &color_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: ts.as_ref().map(|(set, _, _)| wgpu::RenderPassTimestampWrites {
                query_set: set,
                beginning_of_pass_write_index: Some(0),
                end_of_pass_write_index: Some(1),
            }),
            occlusion_query_set: None,
        });
        pass.set_pipeline(&color_pipeline);
        pass.set_bind_group(0, &color_bg, &[]);
        pass.draw(0..3, 0..1);
    }
    if let Some((set, resolve, read)) = &ts {
        enc.resolve_query_set(set, 0..2, resolve, 0);
        enc.copy_buffer_to_buffer(resolve, 0, read, 0, 16);
    }
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &color_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &out_buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bpr),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit(std::iter::once(enc.finish()));

    let slice = out_buf.slice(..);
    let rx = map_read(&out_buf);
    let ts_rx = ts.as_ref().map(|(_, _, read)| {
        map_read(read)
    });
    // Bounded readback (device-loss-aware) — the glitch-correction coloring path. The timestamp
    // map shares this submission, so its `recv()` below no longer blocks.
    await_readback(device, &rx, None, None).into_result()?;
    let mut color_ms = 0.0f64;
    if let (Some((_, _, read)), Some(ts_rx)) = (&ts, &ts_rx) {
        if ts_rx.recv().map(|r| r.is_ok()).unwrap_or(false) {
            let mapped = read.slice(..).get_mapped_range();
            let t: &[u64] = bytemuck::cast_slice(&mapped[..16]);
            color_ms = t[1].saturating_sub(t[0]) as f64 * queue.get_timestamp_period() as f64 / 1.0e6;
            drop(mapped);
            read.unmap();
            crate::timing::accumulate(0.0, color_ms);
            crate::pass_sink::report(color_ms);
        }
    }

    let data = slice.get_mapped_range();
    let mut pixels = vec![0.0_f32; (w as usize) * (h as usize) * 4];
    let row_floats = (w * 4) as usize;
    for r in 0..h {
        let src = (r * padded_bpr) as usize;
        let src_row: &[f32] = bytemuck::cast_slice(&data[src..src + unpadded_bpr as usize]);
        let dst = (r as usize) * row_floats;
        pixels[dst..dst + row_floats].copy_from_slice(src_row);
    }
    drop(data);
    out_buf.unmap();

    Ok(ExportResult {
        count_base: req.count_base_fixed(),
        width: w,
        height: h,
        ss,
        pixels,
        iterate_ms: 0.0,
        color_ms,
        counters: [0u64; crate::COUNTER_SLOTS],
        max_dispatch_ms: 0.0,
        max_dispatch_work: 0,
        chunk_passes: 0,
        tiles_total: 0,
        tiles_chunked: 0,
        packs: 0,
        aux: Vec::new(),
    })
}
