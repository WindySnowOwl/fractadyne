//! The one-pass iterate renders: the counters' readback, `render_iter`, its timed and probe forms, the passes they share, and the iterate resources (`IterSet`, `iter_set`).

use super::*;

/// Copy the event-counter atomics to a MAP_READ staging buffer and read them back
/// (blocking; every caller is already synchronous), widened to u64. Zeros on any failure.
/// Used by the single-pass `render_iter` (one texture, no cross-tile accumulation, so the
/// u32 slots can't wrap); the tiled `render_export` sums per tile inline instead.
pub(crate) fn read_counters(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    counters_buf: &wgpu::Buffer,
    counters_read: &wgpu::Buffer,
) -> [u64; crate::COUNTER_SLOTS] {
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("export.counters_copy"),
    });
    enc.copy_buffer_to_buffer(counters_buf, 0, counters_read, 0, (crate::COUNTER_SLOTS * 4) as u64);
    queue.submit(std::iter::once(enc.finish()));
    let slice = counters_read.slice(..);
    let rx = map_read(counters_read);
    // Bounded wait (device-loss-aware); on anything but success the counters stay zero, as the old
    // `recv().is_ok()` guard already did.
    let ready = matches!(await_readback(device, &rx, None, None), ReadbackWait::Ready);
    let mut out = [0u64; crate::COUNTER_SLOTS];
    if ready {
        let mapped = slice.get_mapped_range();
        let raw: &[u32] = bytemuck::cast_slice(&mapped[..crate::COUNTER_SLOTS * 4]);
        for (o, &c) in out.iter_mut().zip(raw) {
            *o = c as u64;
        }
        drop(mapped);
        counters_read.unmap();
    }
    out
}

/// Render only the **iteration pass** for a single (clamped) tile and read back the raw
/// iteration texture — RGBA32F per pixel: `(smooth_iter, normal.x, normal.y, DE_log2)`,
/// with `smooth_iter < 0` marking interior. For validation (`--selftest`): comparing raw
/// dwell across render modes is far more sensitive than comparing final colors. Always
/// `ss = 1`; size is clamped to the device's max 2D texture dimension.
pub fn render_iter(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
) -> Result<ExportResult, GpuError> {
    render_iter_passes(device, queue, req, None, None, None)
}

/// [`render_iter`], warmed and timed: the pass once untimed, then `reps` times, each in a submission
/// of its own, waited for and timed both ways (`[GPU timestamp ms, wall ms]`, the timestamp NaN
/// without `TIMESTAMP_QUERY`; in a queue other threads also use, the wall includes the work queued
/// ahead of it and only the timestamp is the pass's own), then once more for the image returned. A driver
/// may compile a pipeline at its first use, not its creation, and a COLD pass — all `render_iter`
/// ever times — is not its own cost: the RX 6800 XT's timestamps read a 1024² pass at 1.75 ms whose
/// warmed twin took ~190. For the live view's pre-switch floatexp probe, which prices a mode from
/// these on a worker thread.
pub fn render_iter_timed(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    reps: u32,
) -> Result<(ExportResult, Vec<[f64; 2]>), GpuError> {
    let mut out = Vec::new();
    let r = render_iter_passes(device, queue, req, None, Some((reps, &mut out)), None)?;
    Ok((r, out))
}

/// [`render_iter_timed`] for the start-up speed probe: through the live renderer's own iterate
/// pipeline (`live`, from [`crate::live_iter_pipeline`]), so nothing compiles, and with the
/// exact-repeat check OFF for these passes alone, so every interior pixel runs every step.
///
/// ⚠Both matter on a slow card. A compile of the iterate shader took 12–26 s on OpenGL on Intel HD
/// Graphics 4400 (2026-11-09), every launch, which a probe of its own would add to start-up; and
/// with the check on, an all-interior view stops each pixel once its orbit repeats bit for bit
/// (~24 steps at the calibration views), so the pass would time a fraction of the steps it is
/// charged for and read the card as faster than it is: the wrong side for a safety measurement.
/// The check stays on for every other dispatch (it is per pass here, not the process-wide switch).
pub fn render_iter_probe(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    reps: u32,
    live: &crate::LiveIterPipeline,
) -> Result<(ExportResult, Vec<[f64; 2]>), GpuError> {
    let mut out = Vec::new();
    let r = render_iter_passes(device, queue, req, None, Some((reps, &mut out)), Some(live))?;
    Ok((r, out))
}

pub(crate) fn render_iter_passes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    sets: Option<(u32, Option<u32>)>,
    timed: Option<(u32, &mut Vec<[f64; 2]>)>,
    live: Option<&crate::LiveIterPipeline>,
) -> Result<ExportResult, GpuError> {
    // Always whole: a frame with masses only to so many iterations (`masses_whole_guard`).
    req.masses_whole_guard(false)?;
    let max_dim = device.limits().max_texture_dimension_2d;
    let w = req.width.clamp(1, max_dim);
    let h = req.height.clamp(1, max_dim);
    // Every submission here is the whole ask in one pass, or one of `k` split sets (about 1/k of
    // the tiles) at the whole ask.
    let per_pass_px = (w as u64 * h as u64).div_ceil(sets.map_or(1, |(k, _)| k.max(1)) as u64);
    crate::dispatch_guard::admit(req.mode, req.formula, per_pass_px * req.max_iter as u64)?;

    // A lent live pipeline is the whole-frame one (`fs_iterate` from `vs_main`), never the split-set
    // geometry, and the built-in module's, never a custom formula's.
    debug_assert!(live.is_none() || (sets.is_none() && req.custom.is_none()));
    // ...and without the trap shapes above the base or the period's walk: a request that draws one, or
    // walks, builds its own.
    let live = live.filter(|_| {
        req.trap_tier() == fractadyne_core::coloring::TrapTier::Base
            && !req.period_walk()
            && !req.shape_pipelines()
    });
    let own;
    let (iter_pipeline, iter_bgl) = match live {
        Some(l) => (&l.pipeline, l.iter_bgl.clone()),
        None => {
            // A period frame's with the walk's module (`renderer_wgsl_walk`).
            let shader = if req.mass_term().optics() {
                crate::optics_module_for(device, req.mass_term())
            } else if req.period_walk() {
                crate::walk_shader_module(device)
            } else {
                crate::shader_module_for(device, req.custom.as_deref())
            };
            let iter_bgl = iter_bind_group_layout(device);
            let iter_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("selftest.iter_layout"),
                bind_group_layouts: &[&iter_bgl],
                push_constant_ranges: &[],
            });
            // Split on OpenGL (`iter_split`); a custom formula's module keeps its own, leaner mode 2.
            let split = match req.custom {
                None => crate::iter_split::SplitModules::new(
                    device,
                    crate::renderer_wgsl_for(req.period_walk(), req.mass_term()),
                    "selftest.shader",
                ),
                Some(_) => None,
            };
            own = crate::iter_split::SplitModules::build(split.as_ref(), &shader, |m, half| {
                if sets.is_some() {
                    crate::raster_pipeline_c(
                        device,
                        m,
                        &iter_layout,
                        "vs_split_tiles",
                        "fs_iterate",
                        &[ITER_FORMAT, ITER_FORMAT],
                        &format!("selftest.iter_split_pipeline{half}"),
                        crate::iter_constants(
                            false,
                            req.trap_tier(),
                            req.period_walk(),
                            req.shape_pipelines(),
                            req.mass_term(),
                        ),
                    )
                } else {
                    crate::fullscreen_pipeline_c(
                        device, m, &iter_layout, "fs_iterate", &[ITER_FORMAT, ITER_FORMAT],
                        &format!("selftest.iter_pipeline{half}"),
                        crate::iter_constants(
                            false,
                            req.trap_tier(),
                            req.period_walk(),
                            req.shape_pipelines(),
                            req.mass_term(),
                        ),
                    )
                }
            });
            // The half for this run's mode, when split; its uniforms carry the same `mode`.
            (own.for_mode(req.mode), iter_bgl)
        }
    };

    let iter_uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("selftest.iter_uniform"),
        size: std::mem::size_of::<IterUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let IterSet { orbit_buf: _orbit_buf, counters_buf, counters_read, iter_bg } = iter_set(device, queue, req, &iter_bgl, &iter_uniform, "selftest.counters_read")?;

    let split = |v: f64| -> (f32, f32) {
        let hi = v as f32;
        (hi, (v - hi as f64) as f32)
    };
    let (sxh, sxl) = split(req.span_mantissa.x / w as f64);
    let (syh, syl) = split(req.span_mantissa.y / h as f64);
    let mut iu = IterUniforms {
        step: [sxh, sxl, syh, syl],
        res: [w as f32, h as f32],
        px_offset: [0.0, 0.0],
        orbit_stats: fractadyne_core::coloring::StatSet::NONE.bits(),
        stripe_freq: 1.0,
        trap_type: fractadyne_core::coloring::TrapType::Point.gpu_id(),
        aux_on: 0,
        start_iter: 0,
        end_iter: 0,
        gather: [0; 2],
        fold: req.ref_fold(),
        trap: crate::TrapU::default(),
        trap_in: crate::TrapU::default(),
        trap_in_row: [0; 4],
        outline_row: [0; 4],
        trap_tail: crate::trap_tail_row(0, false),
        trap_wave: [0; 4],
        trap_in_wave: [0; 4],
        mass_head: crate::mass_rows(req.masses.as_ref()).0,
        mass_rows: crate::mass_rows(req.masses.as_ref()).1,
        optic_head: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).0,
        optic_soft: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).1,
        optic_rows: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).2,
        ..req.iter_uniforms_base()
    };
    // The speed probe's passes (`render_iter_probe`) run the exact-repeat check OFF (bit 1).
    if live.is_some() {
        iu.tail[0] |= 2;
    }
    queue.write_buffer(&iter_uniform, 0, bytemuck::bytes_of(&iu));

    let tex = |label| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ITER_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default())
    };
    let aux_view = tex("selftest.iter_aux");
    let main_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("selftest.iter_main"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: ITER_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let main_copy_view = main_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let bpp = 16u32;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let unpadded_bpr = w * bpp;
    let padded_bpr = unpadded_bpr.div_ceil(align) * align;
    let out_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("selftest.readback"),
        size: (padded_bpr * h) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    // Iterate-pass timestamps (D3.1/F14): render_iter is the primitive under the
    // multi-reference glitch loop — the app's worst historical time sink ran on a path
    // with zero instrumentation.
    // GPU timestamps for the one-pass render only; a split render is timed by wall clock below.
    let ts = if (sets.is_none() || timed.is_some()) && device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
        let set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("selftest.timestamps"),
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        });
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("selftest.ts_resolve"),
            size: 256,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("selftest.ts_read"),
            size: 16,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Some((set, resolve, read))
    } else {
        None
    };
    // `time_iter_pass`: the same pass `reps` + 1 times, each alone in the queue and timed both ways;
    // the first only warms the pipeline (a driver may compile it at its first use, not its creation).
    if let Some((reps, out)) = timed {
        if sets.is_some() {
            iu.tail[2] = 1;
            iu.tail[3] = 0;
            queue.write_buffer(&iter_uniform, 0, bytemuck::bytes_of(&iu));
        }
        for rep in 0..=reps {
            let mut e = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("selftest.timed_enc"),
            });
            {
                let attach = |v| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                });
                let mut pass = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("selftest.timed_pass"),
                    color_attachments: &[attach(&main_copy_view), attach(&aux_view)],
                    depth_stencil_attachment: None,
                    timestamp_writes: ts.as_ref().map(|(set, _, _)| wgpu::RenderPassTimestampWrites {
                        query_set: set,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }),
                    occlusion_query_set: None,
                });
                pass.set_pipeline(iter_pipeline);
                pass.set_bind_group(0, &iter_bg, &[]);
                if sets.is_some() {
                    pass.draw(0..6, 0..w.div_ceil(16) * h.div_ceil(16));
                } else {
                    pass.draw(0..3, 0..1);
                }
            }
            if let Some((set, resolve, read)) = &ts {
                e.resolve_query_set(set, 0..2, resolve, 0);
                e.copy_buffer_to_buffer(resolve, 0, read, 0, 16);
            }
            let t0 = std::time::Instant::now();
            queue.submit(std::iter::once(e.finish()));
            let _ = device.poll(wgpu::Maintain::Wait);
            let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let mut ts_ms = f64::NAN;
            if let Some((_, _, read)) = &ts {
                let trx = map_read(read);
                let _ = device.poll(wgpu::Maintain::Wait);
                if trx.recv().map(|r| r.is_ok()).unwrap_or(false) {
                    let mapped = read.slice(..).get_mapped_range();
                    let t: &[u64] = bytemuck::cast_slice(&mapped[..16]);
                    ts_ms = t[1].saturating_sub(t[0]) as f64 * queue.get_timestamp_period() as f64 / 1.0e6;
                    drop(mapped);
                    read.unmap();
                }
            }
            if rep > 0 {
                out.push([ts_ms, wall_ms]);
            }
        }
    }
    let mut enc =
        device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("selftest.enc") });
    let mut split_wall_ms = 0.0f64;
    match sets {
        None => {
            let attach = |v| Some(wgpu::RenderPassColorAttachment {
                view: v,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            });
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("selftest.iter_pass"),
                color_attachments: &[attach(&main_copy_view), attach(&aux_view)],
                depth_stencil_attachment: None,
                timestamp_writes: ts.as_ref().map(|(set, _, _)| wgpu::RenderPassTimestampWrites {
                    query_set: set,
                    beginning_of_pass_write_index: Some(0),
                    end_of_pass_write_index: Some(1),
                }),
                occlusion_query_set: None,
            });
            pass.set_pipeline(iter_pipeline);
            pass.set_bind_group(0, &iter_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        Some((k, only)) => {
            // One submission per set: the uniform carries the set, and a queued write lands before
            // the submission after it (the readback encoder above is submitted after all of them).
            let tiles = w.div_ceil(16) * h.div_ceil(16);
            let sets: Vec<u32> = only.map_or_else(|| (0..k).collect(), |j| vec![j]);
            for (n, j) in sets.into_iter().enumerate() {
                iu.tail[2] = k;
                iu.tail[3] = j;
                queue.write_buffer(&iter_uniform, 0, bytemuck::bytes_of(&iu));
                let mut e = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("selftest.split_enc"),
                });
                {
                    let load = if n == 0 {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    } else {
                        wgpu::LoadOp::Load
                    };
                    let attach = |v| Some(wgpu::RenderPassColorAttachment {
                        view: v,
                        resolve_target: None,
                        ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                    });
                    let mut pass = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("selftest.iter_split_pass"),
                        color_attachments: &[attach(&main_copy_view), attach(&aux_view)],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(iter_pipeline);
                    pass.set_bind_group(0, &iter_bg, &[]);
                    pass.draw(0..6, 0..tiles);
                }
                // Alone in the queue from submission to completion: that interval is its cost.
                let t0 = std::time::Instant::now();
                queue.submit(std::iter::once(e.finish()));
                let _ = device.poll(wgpu::Maintain::Wait);
                split_wall_ms += t0.elapsed().as_secs_f64() * 1000.0;
            }
        }
    }
    if let Some((set, resolve, read)) = &ts {
        enc.resolve_query_set(set, 0..2, resolve, 0);
        enc.copy_buffer_to_buffer(resolve, 0, read, 0, 16);
    }
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &main_tex,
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
    // Bounded readback (device-loss-aware). The timestamp `recv()` below shares this submission, so
    // it is already complete once this returns.
    await_readback(device, &rx, None, None).into_result()?;
    let mut iterate_ms = split_wall_ms;
    if let (Some((_, _, read)), Some(ts_rx)) = (&ts, &ts_rx) {
        if ts_rx.recv().map(|r| r.is_ok()).unwrap_or(false) {
            let mapped = read.slice(..).get_mapped_range();
            let t: &[u64] = bytemuck::cast_slice(&mapped[..16]);
            iterate_ms = t[1].saturating_sub(t[0]) as f64
                * queue.get_timestamp_period() as f64
                / 1.0e6;
            drop(mapped);
            read.unmap();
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

    let counters = read_counters(device, queue, &counters_buf, &counters_read);
    Ok(ExportResult {
        count_base: req.count_base_fixed(),
        width: w, height: h, ss: 1, pixels, iterate_ms, color_ms: 0.0, counters,
        max_dispatch_ms: 0.0, max_dispatch_work: 0, chunk_passes: 0, tiles_total: 0, tiles_chunked: 0,
        packs: 0,
        aux: Vec::new(),
    })
}

/// The iterate pass's per-request resources: the reference orbit uploaded, the counters buffer and
/// its readback twin (`label`), and the bind group over them with `iter_uniform`. Four export paths
/// assembled these by hand (hygiene stage 4a, GPU-07).
pub(crate) struct IterSet {
    pub(crate) orbit_buf: wgpu::Buffer,
    pub(crate) counters_buf: wgpu::Buffer,
    pub(crate) counters_read: wgpu::Buffer,
    pub(crate) iter_bg: wgpu::BindGroup,
}

pub(crate) fn iter_set(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    iter_bgl: &wgpu::BindGroupLayout,
    iter_uniform: &wgpu::Buffer,
    label: &str,
) -> Result<IterSet, GpuError> {
    let orbit_buf = req.upload_reference(device, queue)?;
    let counters_buf = crate::make_counters_buf(device);
    let counters_read = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: (crate::COUNTER_SLOTS * 4) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let iter_bg = make_iter_bg(device, iter_bgl, iter_uniform, &orbit_buf, &counters_buf);
    Ok(IterSet { orbit_buf, counters_buf, counters_read, iter_bg })
}
