//! The step-bounded tiled iterate (the corrector's path): the running-count readback, `IterScaffold`, the carried state, `render_iter_tiled*`, `render_lanes` and the runner they share.

use super::*;

/// The readback the step-bounded runner reads after every pass: the step accounting
/// (`CTR_STEP_PX` up to and including `CTR_CHUNK_RUNNING`), so the tile trace can price each pass
/// by the steps it executed. Its last word is the running count the loop stops on.
pub(crate) const RUNNING_READ_WORDS: usize = crate::CTR_CHUNK_RUNNING - crate::CTR_STEP_PX + 1;

pub(crate) fn make_running_read(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("export.running_read"),
        size: (RUNNING_READ_WORDS * 4) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Tiled variant of [`render_iter`]: renders the raw iteration texture in **bounded per-tile
/// dispatches** (each ≈ `work_budget` nominal steps) and reassembles the full `width×height`
/// RGBA32F buffer. The point is that no single GPU submission runs long enough to trip the OS
/// watchdog or to hang uninterruptibly on the deep-interior "dark dendrite core" pixels that no
/// acceleration (SA/BLA) can skip — the pathology that made multi-reference glitch correction run
/// for hours. `deadline` is checked between tiles: once it passes, the render returns
/// `GpuError::Canceled`, so the correction loop can keep whatever it has already merged and stop
/// instead of blocking. `ss = 1` (the correction path never supersamples); emits the iteration
/// texture (not a colored image) so the caller can find glitched pixels (`smooth_iter < -1.5`).
///
/// ⭐`roi` (region of interest) is a `width*height` mask of the pixels the caller will actually
/// READ; tiles containing none of them are skipped entirely and their pixels are left ZERO. This
/// exists because the multi-reference corrector re-rendered the WHOLE FRAME once per extra
/// reference to repair a handful of pixels — measured at 1.3e6×, passes 5..64 each re-iterated
/// all 2,073,600 pixels to resolve one or two, and correction ate 10.2 s of an 11.1 s render.
/// Restricting each pass to the tiles that still contain glitched pixels changes NO output (the
/// caller adopts only the pixels it asked for) and removes almost all of that cost. `None`
/// renders the full frame.
///
/// ⚠A skipped tile's pixels read back as 0.0, which is a *valid-looking* escape value — so a
/// caller passing `roi` must never read outside its own mask.
/// Reusable, size-independent iterate scaffolding for [`render_iter_tiled`]: the WGSL module, the
/// iterate bind-group layout, and the `fs_iterate` pipeline. Building these costs a WGSL compile
/// (~9 ms) plus pipeline creation, and it is IDENTICAL for every call on a given device — nothing
/// here depends on the request, tile size, or ROI. The multi-reference corrector calls
/// `render_iter_tiled` up to 64 times per render (once for the base pass, once per ROI correction
/// pass), so hoisting this out of the per-call path — the same move [`GatherPass`] already makes —
/// removes that repeated setup (measured at ~7 s over a correction-heavy render, 14.3 → 21.7 s).
///
/// Pass `Some(&scaffold)` to reuse it; `None` makes `render_iter_tiled` build a private one, exactly
/// as it always did. The chunker's own pipelines are still built per call, but from this cached
/// shader rather than a fresh compile.
pub struct IterScaffold {
    shader: wgpu::ShaderModule,
    iter_bgl: wgpu::BindGroupLayout,
    /// `fs_iterate`, whole or split by precision mode (`iter_split`).
    iter_pipeline: crate::iter_split::ModePipelines,
}

impl IterScaffold {
    pub fn new(device: &wgpu::Device) -> Self {
        Self::new_for(
            device,
            None,
            fractadyne_core::coloring::TrapTier::Base,
            false,
            false,
            false,
        )
    }

    /// For a custom formula's module (`None` = the fixed one).
    /// `tier`: with the trap shapes up to it compiled in ([`ExportRequest::trap_tier`]); `walk`: with
    /// the period's walk ([`ExportRequest::period_walk`]); `shape`: with the orbit's shape
    /// ([`ExportRequest::shape_pipelines`]); `masses`: with the masses' term
    /// ([`ExportRequest::masses_pipelines`]).
    fn new_for(
        device: &wgpu::Device,
        custom: Option<&crate::custom::CustomShader>,
        tier: fractadyne_core::coloring::TrapTier,
        walk: bool,
        shape: bool,
        masses: impl Into<crate::MassTerm>,
    ) -> Self {
        // Split on OpenGL (`iter_split`); a custom formula's module keeps its own, leaner mode 2. A
        // period frame's, the walk's module (`renderer_wgsl_walk`); a frame with an element's, the
        // mirrors' (`renderer_wgsl_optics`).
        let masses: crate::MassTerm = masses.into();
        let split = custom
            .is_none()
            .then_some(crate::renderer_wgsl_for(walk, masses));
        let shader = if masses.optics() {
            crate::optics_module_for(device, masses)
        } else if walk {
            crate::walk_shader_module(device)
        } else {
            crate::shader_module_for(device, custom)
        };
        Self::from_shader(device, shader, split, tier, walk, shape, masses)
    }

    /// For an exponential-map strip: the strip module ([`crate::strip`]), which every pipeline of a
    /// strip's render — its chunk passes, packed passes and resolve — is built from.
    fn new_strip(device: &wgpu::Device) -> Self {
        let src = crate::strip::source().expect("the strip module's slots");
        Self::from_shader(
            device,
            crate::strip::module(device),
            Some(&src),
            fractadyne_core::coloring::TrapTier::Base,
            false,
            false,
            false,
        )
    }

    /// `split_src`: the source `shader` was made from, when its iterate pipeline may be split.
    fn from_shader(
        device: &wgpu::Device,
        shader: wgpu::ShaderModule,
        split_src: Option<&str>,
        tier: fractadyne_core::coloring::TrapTier,
        walk: bool,
        shape: bool,
        masses: impl Into<crate::MassTerm>,
    ) -> Self {
        let masses: crate::MassTerm = masses.into();
        let iter_bgl = iter_bind_group_layout(device);
        let iter_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("itertiled.layout"),
            bind_group_layouts: &[&iter_bgl],
            push_constant_ranges: &[],
        });
        let split = split_src
            .and_then(|src| crate::iter_split::SplitModules::new(device, src, "itertiled.shader"));
        let iter_pipeline =
            crate::iter_split::SplitModules::build(split.as_ref(), &shader, |m, half| {
                crate::fullscreen_pipeline_c(
                    device,
                    m,
                    &iter_layout,
                    "fs_iterate",
                    &[ITER_FORMAT, ITER_FORMAT],
                    &format!("itertiled.pipeline{half}"),
                    crate::iter_constants(false, tier, walk, shape, masses),
                )
            });
        Self {
            shader,
            iter_bgl,
            iter_pipeline,
        }
    }
}

/// The raw iteration plane of `req`, tiled by `work_budget` (`--render-iter`, the corrector's
/// passes, the audits, the exponential-map strips): `pixels` = (smooth iteration, normal.x,
/// normal.y, log2 distance), one sample a pixel. It accumulates NO orbit statistics, whatever the
/// method (a strip's own aux excepted): see [`render_lanes`] for the frame an aux method colors.
#[allow(clippy::too_many_arguments)]
pub fn render_iter_tiled(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    work_budget: u64,
    deadline: Option<std::time::Instant>,
    roi: Option<&[bool]>,
    scaffold: Option<&IterScaffold>,
) -> Result<ExportResult, GpuError> {
    render_iter_tiled_impl(device, queue, req, work_budget, deadline, roi, scaffold, Carry::Nothing)
}

/// Which of a frame's statistics ([`ExportRequest::iter_stats`]) a raw render takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Carry {
    /// None: the main plane alone.
    Nothing,
    /// What is read off the final z (the final angle, coloring plan B8), if that is all the frame
    /// asks for: the main plane is then the one without it.
    AtEscape,
    /// All of them.
    All,
}

impl Carry {
    pub(crate) fn of(self, req: &ExportRequest) -> fractadyne_core::coloring::StatSet {
        let asked = req.iter_stats();
        match self {
            Carry::All => asked,
            Carry::AtEscape if !asked.accumulates() => asked,
            _ => fractadyne_core::coloring::StatSet::NONE,
        }
    }
    /// Whether the aux plane comes back: a statistic [`Carry::of`] carries, or an inside colored by
    /// the period (coloring plan D3), whose lanes an interior pixel writes at its repeat with no
    /// statistic at all (`period_aux` in the shader). ⛔Asked of the statistics alone, a corrected,
    /// normalized or lanes render of such a frame read no aux plane, and its inside came out one
    /// color (the self-test `period-inside`, 2026-12-06).
    pub(crate) fn reads_aux(self, req: &ExportRequest) -> bool {
        !self.of(req).is_empty() || (!matches!(self, Carry::Nothing) && req.interior.shading.walks())
    }
}

/// [`render_iter_tiled`], and when the frame carries the final angle alone (Decomposition, or an
/// angle coloring over another method: coloring plan D1) the angle in `aux` (else `aux` is empty):
/// what the corrected and the normalized exports iterate by. The main plane is
/// [`render_iter_tiled`]'s, which an angle written at escape does not change.
#[allow(clippy::too_many_arguments)]
pub fn render_iter_tiled_aux(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    work_budget: u64,
    deadline: Option<std::time::Instant>,
    roi: Option<&[bool]>,
    scaffold: Option<&IterScaffold>,
) -> Result<ExportResult, GpuError> {
    render_iter_tiled_impl(device, queue, req, work_budget, deadline, roi, scaffold, Carry::AtEscape)
}

/// Every lane of `req`'s G-buffer (`--render-lanes`, coloring plan B9): the main plane as
/// [`render_iter_tiled`] has it, and with the orbit statistics the frame accumulates
/// ([`ExportRequest::iter_stats`]: the method's own and any asked for) accumulated as the colored
/// export accumulates them (the same uniforms and entry point, never chunked: the chunk state
/// carries no statistics) and the aux plane read back into `aux` (stripe, triangle, trap, angle;
/// `AUX_NONE`'s values in a lane nothing accumulated). With no statistic it is
/// [`render_iter_tiled`]'s frame bit for bit and `aux` is empty. With one, the main plane can
/// differ from [`render_iter_tiled`]'s on pixels whose count is unstable, as a stripe export's
/// does: the statistics block the series and change BLA's walk (coloring plan B1b).
pub fn render_lanes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    work_budget: u64,
) -> Result<ExportResult, GpuError> {
    // The count lane at the base a colored export of the request would take (coloring plan D2),
    // which the result carries (`ExportResult::count_base`).
    let auto = req.count_base == crate::CountBase::Auto;
    let resolved = resolve_count_base(device, queue, req)?;
    let req = resolved.as_ref().unwrap_or(req);
    let out = render_iter_tiled_impl(device, queue, req, work_budget, None, None, None, Carry::All)?;
    if below_count_base(auto, &out) {
        let again = ExportRequest { count_base: crate::CountBase::Fixed(0), ..req.clone() };
        return render_iter_tiled_impl(device, queue, &again, work_budget, None, None, None, Carry::All);
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn render_iter_tiled_impl(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    work_budget: u64,
    deadline: Option<std::time::Instant>,
    roi: Option<&[bool]>,
    scaffold: Option<&IterScaffold>,
    carry: Carry,
) -> Result<ExportResult, GpuError> {
    let max_dim = device.limits().max_texture_dimension_2d;
    let max_buf = device.limits().max_buffer_size;
    let w = req.width.max(1);
    let h = req.height.max(1);

    // Tile size (output px): bound by the texture cap, the per-tile readback buffer
    // (tile²·16 B ≤ max_buf), and — the whole point — the ITERATION WORK per dispatch.
    // work_per_px = max_iter (ss = 1). A `work_budget` smaller than the export path's keeps
    // tiles small enough that even a tile full of ~50×-cost, BLA-unskippable dark-core pixels
    // finishes well inside the TDR window, so the loop stays interruptible between tiles.
    let by_tex = max_dim.max(1);
    let by_buf = (((max_buf / 16) as f64).sqrt() as u32).max(256);
    // ⛔**MEASURED-FALSE, 2026-08-21: do not shrink the tile when an `roi` is set.** The idea was
    // that a big tile defeats ROI twice over — it catches a scattered glitch almost everywhere
    // (10/11 tiles wanted at 816 px) and allocates ~32 MB of textures + readback to repair a
    // handful of pixels. Tried at 128 px: skipping improved (58/155 tiles) and output was
    // byte-identical, but correction got SLOWER — 138 → 161 ms per pass, 9.0 → 10.6 s total.
    // The extra submissions cost more than the allocation they save, so per-tile FIXED overhead
    // dominates, not bytes. The way out is fewer, smaller dispatches — i.e. the gather pass in
    // the TODO — not a different tile size.
    // Chunked per-tile iterate, same rule and reason as `render_export`. ⭐Glitch detection is
    // IN scope since beta.124 (`ST_GLITCHED`), which is what matters here: this is the multi-
    // reference corrector's own base pass, whose BLA-less dark-core tiles are the most
    // latency-bound dispatches the app issues, and its 120 s deadline is only checked BETWEEN
    // tiles — so before chunking, one such tile could still overrun the watchdog inside it.
    // What the frame carries ([`Carry`]): all it asks for in a lanes render, the final angle alone for
    // the corrected and normalized exports, else nothing. A strip's aux is its own (`StripMap`), never
    // this.
    let strip = req.map.mode != 0;
    let stats = if strip { fractadyne_core::coloring::StatSet::NONE } else { carry.of(req) };
    // Statistics accumulated as the orbit runs; the final angle alone is written at escape (B8).
    let accum = stats.accumulates();
    // Not with those, as `render_export`: the chunk state carries none of them.
    let chunk_scope = (req.mode == 1 || req.mode == 0 || req.mode == 2)
        && req.resumable()
        && !accum
        // ...nor a period frame's kept repeat check (D3), which only the colored export's four-target
        // passes have room for: here its tiles are single passes, as a trap frame's are.
        && !req.interior.shading.walks()
        && device.limits().max_color_attachment_bytes_per_sample
            >= if req.mode == 2 { 64 } else { 48 };
    // A frame with masses that cannot chunk runs whole: only so many iterations (`masses_whole_guard`).
    req.masses_whole_guard(chunk_scope)?;
    // The work per pixel, as `export_plan` weighs it (masses whole only).
    let masses_w = if chunk_scope {
        1.0
    } else {
        req.masses_weight()
    };
    let work_per_px = (req.max_iter.max(1) as f64 * masses_w).ceil() as u64;
    let by_work = (((work_budget / work_per_px.max(1)) as f64).sqrt() as u32).max(16);
    // Occupancy-sized, step-bounded tiles (see `OCC_TILE_SAMPLES`), mode 2 only as in
    // `render_export`. They always chunk, which is safe here because mode 2's two entry points
    // agree bit for bit. Not for the corrector's ROI passes, whose wanted pixels are scattered and
    // whose tile size was measured on its own (the note above). Nor with masses, as `export_plan`.
    let occupancy = chunk_scope
        && req.mode == 2
        && roi.is_none()
        && crate::tile_occupancy_on()
        && !req.masses_pipelines();
    // An exponential-map STRIP renders with the strip module ([`crate::strip`]: every pipeline below,
    // the chunk passes and the resolve included), reads its aux target back too, and chunks from
    // its FIRST tile: the lazy chunker below could otherwise leave a strip's first tiles on
    // `fs_iterate`, whose arithmetic is not the chunk path's bit for bit (`tiles_chunked`), and
    // only the chunked resolve writes a strip's count, fraction and angle.
    let tile_work = if occupancy {
        occupancy_tile(by_work, 1)
    } else {
        by_work
    };
    // The card's own bound, as in `export_plan` (`CARD_STEP_MS`; with masses, theirs).
    let by_card = req.card_step_ms_priced(false).map_or(u32::MAX, |c| {
        let window = if occupancy {
            STEP_MIN_CAP
        } else if chunk_scope {
            req.max_iter.min(CHUNK_ABS_MIN)
        } else {
            req.max_iter
        };
        card_tile_side(c, window, 1)
    });
    let tile = by_tex
        .min(by_buf)
        .min(tile_work)
        .min(by_card)
        .min(req.tile_px_max.unwrap_or(u32::MAX))
        .clamp(1, 2048);

    let t_setup = std::time::Instant::now();
    // Reuse the caller's scaffold (the corrector hoists one across its up-to-64 passes) or build a
    // private one — same shader/layout/pipeline either way, so output is byte-identical. A caller's
    // scaffold holds the FIXED module, so a custom formula always builds its own.
    let local_scaffold;
    // Nor a request that draws a trap shape above the base, walks to the period, accumulates the
    // orbit's shape or has masses: it builds its own.
    let sc = match scaffold.filter(|_| {
        req.custom.is_none()
            && !strip
            && req.trap_tier() == fractadyne_core::coloring::TrapTier::Base
            && !req.period_walk()
            && !req.shape_pipelines()
            && !req.masses_pipelines()
    }) {
        Some(s) => s,
        None => {
            local_scaffold = if strip {
                IterScaffold::new_strip(device)
            } else {
                IterScaffold::new_for(
                    device,
                    req.custom.as_deref(),
                    req.trap_tier(),
                    req.period_walk(),
                    req.shape_pipelines(),
                    req.mass_term(),
                )
            };
            &local_scaffold
        }
    };
    let shader = &sc.shader;
    let iter_bgl = &sc.iter_bgl;
    // The half for this render's mode, when split; its uniforms carry the same `mode`.
    let iter_pipeline = sc.iter_pipeline.for_mode(req.mode);
    let setup_ms = t_setup.elapsed().as_secs_f64() * 1000.0;

    // Lazy for the same reason as `render_export` — and it matters most HERE, since the
    // multi-reference corrector calls this once per pass (up to 64).
    let mut chunker: Option<TileChunker> = None;
    let mut pricer = ChunkPricer::new()
        .with_card(
            req.card_step_ms_priced(false),
            u64::from(tile) * u64::from(tile),
        )
        .with_serial(req.chunk_serial_ms(false));
    let mut steps = StepPricer::new().with_card(card_step_ms(req.mode));
    let running_read = make_running_read(device);
    let mut max_dispatch_ms = 0.0f64;
    let mut max_work = 0u64;
    let (mut tiles_total, mut tiles_chunked, mut chunk_passes) = (0u32, 0u32, 0u32);
    let mut packs = 0u32;
    // Pure-GPU iterate time, same accounting as `render_export`: an unchunked tile's timestamped
    // pass, plus a chunked tile's fenced window walls (`run_tile`) and its timestamped resolve.
    // Until beta.149 this path reported 0.0, so every normalized export's `gpu_iterate` read
    // zero — exactly the deep scenes a profile most wants split.
    let mut sum_iterate_ms = 0.0f64;
    let ts_on = device.features().contains(wgpu::Features::TIMESTAMP_QUERY);
    // ROI effectiveness, reported under the `tile` trace: skipping depends entirely on whether
    // the wanted pixels CLUSTER, and tile size falls out of the work budget, so "how much did
    // this actually save" is not something to reason about — measure it.
    let (mut roi_skipped, mut roi_total) = (0u32, 0u32);

    let iter_uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("itertiled.uniform"),
        size: std::mem::size_of::<IterUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let IterSet { orbit_buf: _orbit_buf, counters_buf, counters_read, iter_bg } = iter_set(device, queue, req, iter_bgl, &iter_uniform, "itertiled.counters_read")?;
    // Iterate begin/end timestamps (queries 0, 1). One set for the whole call, not one per tile
    // as in `render_export`: every tile is awaited before the next is encoded, so reuse is safe,
    // and the corrector calls this up to 64× where per-tile fixed cost is what dominates.
    let ts = ts_on.then(|| {
        let set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("itertiled.timestamps"),
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        });
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("itertiled.ts_resolve"),
            size: 256, // >= 2*8 bytes and a multiple of QUERY_RESOLVE_BUFFER_ALIGNMENT
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("itertiled.ts_read"),
            size: 16,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        (set, resolve, read)
    });

    let split = |v: f64| -> (f32, f32) {
        let hi = v as f32;
        (hi, (v - hi as f64) as f32)
    };
    // Step mantissa is per full-resolution pixel (ss = 1); px_offset places each tile in the
    // full frame, exactly as `render_export` does — so no per-tile reference arithmetic.
    let (sxh, sxl) = split(req.span_mantissa.x / w as f64);
    let (syh, syl) = split(req.span_mantissa.y / h as f64);
    let fold = req.ref_fold(); // once, not per tile

    let bpp = 16u32;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let mut pixels = vec![0.0_f32; (w as usize) * (h as usize) * 4];
    // Any statistic, the final angle alone included: since the angle is written at escape (B8)
    // rather than accumulated, a lanes render of Decomposition, or of `--lanes angle`, asked for an
    // aux plane this did not read ("buffer/size mismatch: expected N, got 0", 2026-11-28).
    let read_aux = strip || carry.reads_aux(req);
    let mut aux_pixels = if read_aux { vec![0.0_f32; (w as usize) * (h as usize) * 4] } else { Vec::new() };
    let mut ctr_sum = [0u64; crate::COUNTER_SLOTS];

    // Wall-adaptive cap, same rule as `render_export` (see `export_tile_cap`): the correction
    // loop's budget is nominal too, and its dark-core tiles are exactly where nominal != real.
    let mut tcap = TileCap::new(tile);
    // Step-bounded tiles split the frame into EQUAL rows and columns (see `balanced_extent`), and
    // their state is allocated at that size; the others are at most `tile` square, and no larger than
    // the frame (`apron_plan`'s note).
    let (row_h, col_w) = (balanced_extent(h, tile), balanced_extent(w, tile));
    let state_size = if occupancy { [col_w, row_h] } else { [tile.min(w), tile.min(h)] };
    let mut ty0 = 0u32;
    while ty0 < h {
        let th = if occupancy { row_h.min(h - ty0) } else { tcap.cap.min(h - ty0) };
        let mut tx0 = 0u32;
        while tx0 < w {
            let t_tile = std::time::Instant::now();
            if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                return Err(GpuError::Canceled);
            }
            let cap = tcap.cap;
            let tw = if occupancy { col_w.min(w - tx0) } else { cap.min(w - tx0).min(th.max(16)) };
            roi_total += 1;
            // Region of interest: skip a tile the caller will not read from. The scan is O(tile
            // area) of plain bools against a GPU dispatch over the same area, so it pays for
            // itself the first time it says "no".
            if let Some(mask) = roi {
                let wanted = (ty0..ty0 + th).any(|y| {
                    let row = (y as usize) * (w as usize);
                    mask[row + tx0 as usize..row + (tx0 + tw) as usize].iter().any(|&m| m)
                });
                if !wanted {
                    roi_skipped += 1;
                    tx0 += tw;
                    continue;
                }
            }
            let mut iu = IterUniforms {
                step: [sxh, sxl, syh, syl],
                res: [w as f32, h as f32],
                px_offset: [tx0 as f32, ty0 as f32],
                orbit_stats: stats.bits(),
                stripe_freq: if accum { req.stripe_freq } else { 1.0 },
                trap_type: if accum { req.trap_type } else { fractadyne_core::coloring::TrapType::Point.gpu_id() },
                aux_on: if accum { crate::aux_on_word( true, req.stripe_tail, req.stripe_tail_len, req.shape_kind.gpu_id(), ) } else { 0 },
                start_iter: 0,
                end_iter: 0,
                gather: [0; 2],
                fold,
                trap: if accum { crate::trap_uniform(req.trap_place) } else { crate::TrapU::default() },
                trap_in: crate::trap_in_uniform(req.trap_type, req.trap_place, req.trap_in, accum && req.iter_stats().has(fractadyne_core::coloring::Stat::Trap)).0,
                trap_in_row: crate::trap_in_uniform(req.trap_type, req.trap_place, req.trap_in, accum && req.iter_stats().has(fractadyne_core::coloring::Stat::Trap)).1,
                outline_row: req.outline_row(),
                trap_tail: crate::trap_tail_row(req.trap_tail, accum && req.iter_stats().has(fractadyne_core::coloring::Stat::Trap)),
                trap_wave: crate::trap_wave_rows( req.trap_type, req.trap_place, req.trap_in, accum && req.iter_stats().has(fractadyne_core::coloring::Stat::Trap), req.drum_tables_base(), ) .0,
                trap_in_wave: crate::trap_wave_rows( req.trap_type, req.trap_place, req.trap_in, accum && req.iter_stats().has(fractadyne_core::coloring::Stat::Trap), req.drum_tables_base(), ) .1,
                mass_head: crate::mass_rows(req.masses.as_ref()).0,
                mass_rows: crate::mass_rows(req.masses.as_ref()).1,
                optic_head: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).0,
                optic_soft: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).1,
                optic_rows: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).2,
                ..req.iter_uniforms_base()
            };
            queue.write_buffer(&iter_uniform, 0, bytemuck::bytes_of(&iu));

            let mk = |label| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: ITER_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                })
            };
            let main_tex = mk("itertiled.main");
            let aux_tex = mk("itertiled.aux");
            let main_view = main_tex.create_view(&wgpu::TextureViewDescriptor::default());
            let aux_view = aux_tex.create_view(&wgpu::TextureViewDescriptor::default());

            let unpadded_bpr = tw * bpp;
            let padded_bpr = unpadded_bpr.div_ceil(align) * align;
            let out_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("itertiled.readback"),
                size: (padded_bpr * th) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let aux_buf = read_aux.then(|| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("itertiled.readback_aux"),
                    size: (padded_bpr * th) as u64,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            });

            // Same lazy trigger as `render_export`; step-bounded tiles and strips chunk from the
            // first tile.
            if chunk_scope
                && chunker.is_none()
                && (occupancy || strip || pricer.open(req.max_iter) < req.max_iter)
            {
                chunker = Some(TileChunker::new(
                    device,
                    shader,
                    iter_bgl,
                    req.mode == 2,
                    state_size,
                    occupancy,
                    occupancy && req.rn_bla_k() > 0,
                    None,
                    false,
                    req.mass_term(),
                    None,
                ));
            }
            // Chunked tiles iterate BEFORE the main encoder, one polled submission per window;
            // the first window clears the counters. The deadline is honored between windows.
            let chunked = match chunker.as_ref() {
                Some(ch) if occupancy => {
                    let (passes, read_set, max_chunk) = ch.run_tile_steps(
                        device, queue, &iter_bg, &counters_buf, &running_read, &mut iu,
                        &iter_uniform, [tw, th], req.max_iter, &mut steps, None, deadline,
                        &mut sum_iterate_ms, &mut max_work, &mut packs,
                    )?;
                    max_dispatch_ms = max_dispatch_ms.max(max_chunk);
                    Some((passes, read_set))
                }
                Some(ch) => {
                    let (passes, read_set, max_chunk) = ch.run_tile(
                        device, queue, &iter_bg, &counters_buf, &mut iu, &iter_uniform,
                        [tw, th], req.max_iter, &mut pricer, None, deadline,
                        &mut sum_iterate_ms, &mut max_work,
                    )?;
                    max_dispatch_ms = max_dispatch_ms.max(max_chunk);
                    Some((passes, read_set))
                }
                None => None,
            };
            tiles_total += 1;
            tiles_chunked += u32::from(chunked.is_some());
            chunk_passes += chunked.map_or(0, |(p, _)| p);
            if chunked.is_none() {
                crate::dispatch_guard::admit(req.mode, req.formula, tw as u64 * th as u64 * req.max_iter as u64)?;
            }
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("itertiled.enc"),
            });
            if chunked.is_none() {
                // Zero counters before THIS tile so per-tile u32 counts can't wrap; summed in
                // u64. On a chunked tile the first window's encoder already did this.
                enc.clear_buffer(&counters_buf, 0, None);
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
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("itertiled.iter_pass"),
                    color_attachments: &[attach(&main_view), attach(&aux_view)],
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
                match (chunker.as_ref(), chunked) {
                    (Some(ch), Some((_, read_set))) => {
                        pass.set_pipeline(&ch.resolve_pipeline);
                        pass.set_bind_group(0, &iter_bg, &[]);
                        pass.set_bind_group(1, &ch.state_bg[read_set], &[]);
                        pass.draw(0..3, 0..1);
                    }
                    _ => {
                        pass.set_pipeline(iter_pipeline);
                        pass.set_bind_group(0, &iter_bg, &[]);
                        pass.draw(0..3, 0..1);
                    }
                }
            }
            if let Some((set, resolve, read)) = &ts {
                enc.resolve_query_set(set, 0..2, resolve, 0);
                enc.copy_buffer_to_buffer(resolve, 0, read, 0, 16);
            }
            enc.copy_buffer_to_buffer(
                &counters_buf, 0, &counters_read, 0, (crate::COUNTER_SLOTS * 4) as u64,
            );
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
                        rows_per_image: Some(th),
                    },
                },
                wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
            );
            if let Some(ab) = &aux_buf {
                enc.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        texture: &aux_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: ab,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(padded_bpr),
                            rows_per_image: Some(th),
                        },
                    },
                    wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
                );
            }
            queue.submit(std::iter::once(enc.finish()));

            let slice = out_buf.slice(..);
            let rx = map_read(&out_buf);
            let aux_rx = aux_buf.as_ref().map(|ab| {
                map_read(ab)
            });
            let ctr_rx = map_read(&counters_read);
            let ts_rx = ts.as_ref().map(|(_, _, read)| {
                map_read(read)
            });
            // Bounded readback: escapes a lost device rather than blocking here forever. This path
            // has no cancel flag yet (the deadline stays enforced between tiles); the counter and
            // timestamp `recv()`s below share this submission, so they are complete once we return.
            await_readback(device, &rx, None, None).into_result()?;
            if ctr_rx.recv().map(|r| r.is_ok()).unwrap_or(false) {
                let mapped = counters_read.slice(..).get_mapped_range();
                let tile_ctr: &[u32] = bytemuck::cast_slice(&mapped[..crate::COUNTER_SLOTS * 4]);
                for (sum, &c) in ctr_sum.iter_mut().zip(tile_ctr) {
                    *sum += c as u64;
                }
                drop(mapped);
                counters_read.unmap();
            }
            if let (Some((_, _, read)), Some(ts_rx)) = (&ts, &ts_rx) {
                if ts_rx.recv().map(|r| r.is_ok()).unwrap_or(false) {
                    let mapped = read.slice(..).get_mapped_range();
                    let t: &[u64] = bytemuck::cast_slice(&mapped[..16]);
                    let period = queue.get_timestamp_period() as f64; // ns per tick
                    let iterate_ms = t[1].saturating_sub(t[0]) as f64 * period / 1.0e6;
                    drop(mapped);
                    read.unmap();
                    sum_iterate_ms += iterate_ms;
                    crate::timing::accumulate(iterate_ms, 0.0);
                    crate::pass_sink::report(iterate_ms);
                }
            }
            let data = slice.get_mapped_range();
            let row_floats = (tw * 4) as usize;
            for r in 0..th {
                let src = (r * padded_bpr) as usize;
                let src_row: &[f32] =
                    bytemuck::cast_slice(&data[src..src + unpadded_bpr as usize]);
                let dst = (((ty0 + r) * w + tx0) * 4) as usize;
                pixels[dst..dst + row_floats].copy_from_slice(src_row);
            }
            drop(data);
            out_buf.unmap();
            // The aux copy shares the submission the main readback just awaited.
            if let (Some(ab), Some(arx)) = (&aux_buf, &aux_rx) {
                if !arx.recv().map(|r| r.is_ok()).unwrap_or(false) {
                    return Err(GpuError::Readback("the aux target".into()));
                }
                let adata = ab.slice(..).get_mapped_range();
                for r in 0..th {
                    let src = (r * padded_bpr) as usize;
                    let src_row: &[f32] = bytemuck::cast_slice(&adata[src..src + unpadded_bpr as usize]);
                    let dst = (((ty0 + r) * w + tx0) * 4) as usize;
                    aux_pixels[dst..dst + row_floats].copy_from_slice(src_row);
                }
                drop(adata);
                ab.unmap();
            }
            let wall_ms = t_tile.elapsed().as_secs_f64() * 1000.0;
            let chunk_passes = chunked.map_or(0, |(p, _)| p);
            if chunked.is_none() {
                max_dispatch_ms = max_dispatch_ms.max(wall_ms);
                max_work = max_work.max(tw as u64 * th as u64 * req.max_iter as u64);
                pricer.observe(req.max_iter, wall_ms); // see `render_export` — keeps lazy honest
            }
            if tile_trace_on() {
                eprintln!(
                    "[fd-export] itile {tx0},{ty0} {tw}x{th} wall={wall_ms:.1}ms cap={cap} \
chunks={chunk_passes} steps={occupancy}"
                );
            }
            // Step-bounded tiles keep their size (see `render_export`).
            if chunk_passes <= 1 && !occupancy {
                tcap.observe(tw as u64 * th as u64, wall_ms);
            }
            // else: serial regime — hold the area cap (see `render_export`; same reasoning).
            tx0 += tw;
        }
        ty0 += th;
    }
    if roi.is_some() && tile_trace_on() {
        eprintln!(
            "[fd-export] roi: {roi_skipped}/{roi_total} tiles skipped (tile={tile}px) setup={setup_ms:.0}ms total={:.0}ms",
            t_setup.elapsed().as_secs_f64() * 1000.0
        );
    }
    Ok(ExportResult {
        count_base: req.count_base_fixed(),
        width: w,
        height: h,
        ss: 1,
        pixels,
        iterate_ms: sum_iterate_ms,
        color_ms: 0.0,
        counters: ctr_sum,
        max_dispatch_ms,
        max_dispatch_work: max_work,
        chunk_passes,
        tiles_total,
        tiles_chunked,
        packs,
        aux: aux_pixels,
    })
}
