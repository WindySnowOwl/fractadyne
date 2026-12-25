//! Planning an export: `render_export` and its cached form, `ExportPlan`, the tile samples, the apron plan and sides, and the tile vignette.

use super::*;

pub fn render_export(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    progress: &std::sync::atomic::AtomicU32,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<ExportResult, GpuError> {
    render_export_impl(device, queue, req, progress, cancel, true, None)
}

/// [`render_export`] with the chunkers' pipelines kept in `cache` between the exports of `device` (see
/// [`ExportCache`]): for a thread that renders many on one device it owns.
pub fn render_export_cached(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    progress: &std::sync::atomic::AtomicU32,
    cancel: &std::sync::atomic::AtomicBool,
    cache: &ExportCache,
) -> Result<ExportResult, GpuError> {
    render_export_impl(device, queue, req, progress, cancel, true, Some(cache))
}

/// [`render_export`] whose tiles open at `open` iterations and climb ([`TileRenderer::tile_climbing`])
/// whatever the request holds: the self-test's, which compares the picture with the whole count's.
#[doc(hidden)]
pub fn render_export_climbing(device: &wgpu::Device, queue: &wgpu::Queue, req: &ExportRequest, open: u32) -> Result<ExportResult, GpuError> {
    let (progress, cancel) = (std::sync::atomic::AtomicU32::new(0), std::sync::atomic::AtomicBool::new(false));
    render_export_at(device, queue, req, &progress, &cancel, true, None, Some(open))
}

/// What every tile of one export shares, decided once from the request and the device limits: the
/// tile size, whether the iterate is chunked, and whether mode 2 runs step-bounded occupancy tiles
/// (and so the fixed equal grid `row_h`×`col_w`). A multi-device render plans from the SMALLEST
/// limits among its devices, so every device can render every tile.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ExportPlan {
    pub(crate) w: u32,
    pub(crate) h: u32,
    pub(crate) ss: u32,
    /// The nominal tile side (output px), and the occupancy grid's row height and column width.
    pub(crate) tile: u32,
    pub(crate) row_h: u32,
    pub(crate) col_w: u32,
    pub(crate) fe: bool,
    pub(crate) chunk_scope: bool,
    pub(crate) occupancy: bool,
    pub(crate) rn_bla: bool,
    /// A trap frame whose tiles iterate in windows (`ExportRequest::trap_chunks`): its trap tier.
    pub(crate) aux: Option<fractadyne_core::coloring::TrapTier>,
    pub(crate) state_size: [u32; 2],
    /// Output pixels each tile iterates past every side that has a neighboring tile (its apron):
    /// 1 for a lit export, whose relief reads a 3x3 neighborhood, or one with a statistic bump (E4),
    /// which reads the next pixels' statistic; else 0 (`apron_plan`).
    pub(crate) apron: u32,
}

/// The samples one tile of `plan` holds (its state's area).
pub(crate) fn plan_tile_samples(plan: &ExportPlan) -> u64 {
    u64::from(plan.state_size[0]) * u64::from(plan.state_size[1])
}

/// The plan of a request's tiles; a lit export's tiles take an apron (`ExportPlan::apron`).
pub(crate) fn export_plan(limits: &wgpu::Limits, req: &ExportRequest, allow_chunking: bool) -> ExportPlan {
    // A statistic bump (E4) reads the next pixels' statistic as the relief reads their normals.
    export_plan_with(
        limits,
        req,
        allow_chunking,
        req.light == 1
            || crate::stat_bump_words(req.color_method, req.stat_bump, &req.stat_fit).0 != 0,
    )
}

/// The tile, the occupancy grid and the chunk state's size with an apron of `apron` output pixels
/// (0 or 1) around each tile, from the `tile` the bounds allow: the tile gives up those pixels,
/// so the area it iterates is the planned one and every bound (texture, buffer, work, card) holds
/// as without; the state has room for the wall-adaptive cap's floor of 16 px (`export_tile_cap`,
/// which can lift a smaller planned tile to it) and the apron around it. `(tile, row_h, col_w,
/// state_size)`; with no apron exactly the plan as before. The state is no larger than the frame.
pub(crate) fn apron_plan(tile: u32, w: u32, h: u32, ss: u32, occupancy: bool, apron: u32) -> (u32, u32, u32, [u32; 2]) {
    let tile = if apron > 0 { tile.saturating_sub(2 * apron).max(1) } else { tile };
    let (row_h, col_w) = (balanced_extent(h, tile), balanced_extent(w, tile));
    // ⭐**NO LARGER THAN THE FRAME.** No tile is, nor its apron, which stops at the frame's edges
    // (`tile_apron_sides`), but the nominal tile is: 2048 for a 55x41 export, whose state was then a
    // 2048-px square, ~537 MB for a trap frame's two sets of four targets. Made for each export, it
    // cost each trap cell of the method sheet ~11 ms on the RTX 3080 before its first window, the
    // export's next submission waiting for it (2026-12-04).
    let frame = [w * ss, h * ss];
    let state_size = if occupancy {
        [(col_w + 2 * apron) * ss, (row_h + 2 * apron) * ss]
    } else if apron > 0 {
        let side = (tile.max(16) + 2 * apron) * ss;
        [side.min(frame[0]), side.min(frame[1])]
    } else {
        [(tile * ss).min(frame[0]), (tile * ss).min(frame[1])]
    };
    (tile, row_h, col_w, state_size)
}

/// The apron of the tile at `(tx0, ty0)`, `tw`x`th` output px, of a `w`x`h` frame: `apron` on each
/// side that has a neighboring tile, 0 at the frame's edges (which clamp, as a frame in one
/// piece does). `[left, top, right, bottom]`.
pub(crate) fn tile_apron_sides(tx0: u32, ty0: u32, tw: u32, th: u32, w: u32, h: u32, apron: u32) -> [u32; 4] {
    [
        if tx0 > 0 { apron } else { 0 },
        if ty0 > 0 { apron } else { 0 },
        if tx0 + tw < w { apron } else { 0 },
        if ty0 + th < h { apron } else { 0 },
    ]
}

/// The spotlight (`Vignette`: its center in the frame's uv, its radius and softness as fractions
/// of the frame's height) in the coordinates of the tile at `(tx0, ty0)`, `tw`x`th` output px, of a
/// `w`x`h` frame, which the color pass measures it in (its own uv, its own height). Exact: the
/// shader's distance in tile heights is the frame's scaled by h / th, and so are both edges of its
/// smoothstep. (2026-11-26: a tiled export, a 4K tour frame say, drew a spotlight in every tile.)
/// `(center, radius, soft)`.
pub(crate) fn tile_vignette(center: [f32; 2], radius: f32, soft: f32, tx0: u32, ty0: u32, tw: u32, th: u32, w: u32, h: u32) -> ([f32; 2], f32, f32) {
    let (tw, th) = (tw.max(1) as f32, th.max(1) as f32);
    let c = [(center[0] * w as f32 - tx0 as f32) / tw, (center[1] * h as f32 - ty0 as f32) / th];
    let k = h as f32 / th;
    (c, radius * k, soft * k)
}

/// [`tile_apron_sides`] packed for `ColorU.tile_apron`, a byte a side.
pub(crate) fn pack_tile_apron(s: [u32; 4]) -> u32 {
    s[0] | (s[1] << 8) | (s[2] << 16) | (s[3] << 24)
}

pub(crate) fn export_plan_with(limits: &wgpu::Limits, req: &ExportRequest, allow_chunking: bool, apron: bool) -> ExportPlan {
    let max_dim = limits.max_texture_dimension_2d;
    let max_buf = limits.max_buffer_size;
    let w = req.width.max(1);
    let h = req.height.max(1);
    let ss = req.ss.max(1);
    // Tile size (output px): keep tile×ss within the texture cap and the per-tile
    // readback buffer (tile²·16 B) within the buffer-size limit. Tiling lets exports
    // exceed the single-texture/buffer limits without crashing. Also bound each tile by
    // *iteration work* (tile²·ss²·iter) so a single GPU submission can't run long enough
    // to trip the OS watchdog (TDR ≈ 2 s → device-lost) or monopolize the shared device
    // and freeze the live UI — the render stays responsive across many short tiles.
    const TILE_WORK_BUDGET: u64 = 20_000_000_000;
    // A caller may cap per-tile work below the default (the tour path does). A smaller budget also
    // lowers the tile-size floor so the cap is actually honored — at extreme `max_iter` a 64²
    // floor tile could still exceed a small budget, so drop the floor to 16² when one is set.
    let budget = req.work_budget.unwrap_or(TILE_WORK_BUDGET);
    let fe = req.mode == 2;
    // A trap frame carries its running values in a fourth state target (`trap_chunks`), and a period
    // frame its kept repeat check (`period_chunks`).
    let trap = req.aux_chunks();
    let chunk_scope = allow_chunking
        && (req.mode == 1 || req.mode == 0 || req.mode == 2)
        && req.resumable()
        // Not with statistics accumulated as the orbit runs, but the trap's: the chunk state carries
        // no others. The final angle alone chunks, the resolve writing it from the state's z (B8).
        && (!req.iter_stats().accumulates() || trap)
        && limits.max_color_attachment_bytes_per_sample >= if fe || trap { 64 } else { 48 };
    let aux = (chunk_scope && trap).then(|| req.trap_tier());
    // A pass target (`ExportRequest::pass_ms`) prices chunk windows and step caps; where the
    // iterate cannot chunk, the tile is the pass, and only a smaller work budget shortens it.
    let budget = match req.pass_ms.filter(|m| m.is_finite() && *m > 0.0) {
        Some(m) if !chunk_scope && req.work_budget.is_none() => {
            ((budget as f64) * (m / CHUNK_HOT_MS).min(1.0)) as u64
        }
        _ => budget,
    };
    let by_tex = (max_dim / ss).max(1);
    let by_buf = (((max_buf / 16) as f64).sqrt() as u32).max(256);
    // A step with masses costs many plain ones (`masses_weight`, in direct steps). Chunked, its
    // windows bound each dispatch (priced by the card's bound and the pricer), and weighing the tile
    // by the whole ask only made it small: each small tile then cost its slowest chain's wall, ~27
    // tiles of ~86 ms for 0.4 s of work (design/masses.md §13 item 7). Whole, the tile is the pass.
    let masses_w = if chunk_scope {
        1.0
    } else {
        req.masses_weight()
    };
    let work_per_px =
        ((ss as u64 * ss as u64 * req.max_iter.max(1) as u64) as f64 * masses_w).ceil() as u64;
    // ⚠The 64² efficiency floor may NEVER override the work budget upward — it did, and at an
    // extreme ask the floor tile was 3.3× the budget: a bookmark thumbnail (which had inherited
    // the export dialog's ss=2 on top of an explicit 4,000,000) dispatched 64²-px tiles of
    // 6.55e10 nominal each at a view where nominal ≈ real, racing the live session's settle walk
    // on the same queue — device lost (crash-1787194989, beta.109). The floor drops to 16²
    // whenever the budget asks for less than 64²; readback-overhead efficiency is a luxury the
    // watchdog budget outranks. (Nominal pricing itself is still the residual here: a wall-
    // adaptive tile loop — the §12 design, offline flavor — is the recorded follow-up.)
    let by_work_raw = ((budget / work_per_px.max(1)) as f64).sqrt() as u32;
    let by_work = by_work_raw.max(if by_work_raw < 64 { 16 } else { 64 });
    // Chunked per-tile iterate (crash-1787292746, the export-TDR fix): when the request fits the
    // resumable chunk shaders' scope, every tile's iterate runs as wall-priced iteration windows
    // (see `ChunkPricer`) instead of one unbounded dispatch — a dwell-bound tile is LATENCY-bound
    // (wall = max dwell / serial chain rate, independent of area), so the area cap below cannot
    // price it. Out of scope (aux coloring, non-holomorphic formulas, or a device without the
    // state-attachment width) keeps the single-dispatch path unchanged. Glitch detection IS in
    // scope since beta.124 (`ST_GLITCHED`).
    // Mode 2 in chunk scope: occupancy-sized tiles run as step-bounded passes (see
    // `OCC_TILE_SAMPLES`). Everything else keeps the nominal-work tile, which is its bound.
    // ⛔Not a trap frame's: a step-bounded pass is sized from a prior of ~1.5 ns a pixel-step, and an
    // outline's worst step costs ~550 ns at full occupancy (RTX 3080): its windows are priced instead.
    // Nor one with masses, whose chain is latency bound too (`masses_serial_ms`).
    let occupancy =
        chunk_scope && fe && crate::tile_occupancy_on() && aux.is_none() && !req.masses_pipelines();
    let tile_work = if occupancy { occupancy_tile(by_work, ss) } else { by_work };
    // The card's own bound (`CARD_STEP_MS`): one pass of the fewest iterations a pass can hold
    // (a step-bounded pass's floor, a chunk window's floor, or the whole ask where the tile is the
    // pass) over the tile costs about `CHUNK_HOT_MS` at the card's measured cost per step; a trap
    // frame's at the trap's worst step.
    let by_card = req.card_step_ms_priced(aux.is_some()).map_or(u32::MAX, |c| {
        let window = if occupancy {
            STEP_MIN_CAP
        } else if chunk_scope {
            req.max_iter.min(CHUNK_ABS_MIN)
        } else {
            req.max_iter
        };
        card_tile_side(c, window, ss)
    });
    let tile = by_tex
        .min(by_buf)
        .min(tile_work)
        .min(by_card)
        .min(req.tile_px_max.unwrap_or(u32::MAX))
        .clamp(1, 2048);
    // Step-bounded tiles split the frame into EQUAL rows and columns (see `balanced_extent`), and
    // their state is allocated at that size; the others are at most `tile` square.
    let apron = u32::from(apron);
    let (tile, row_h, col_w, state_size) = apron_plan(tile, w, h, ss, occupancy, apron);
    ExportPlan { w, h, ss, tile, row_h, col_w, fe, chunk_scope, occupancy, rn_bla: req.rn_bla_k() > 0, aux, state_size, apron }
}

#[cfg(test)]
#[path = "../../tests/unit/export/plan/tile_apron.rs"]
mod tile_apron;
