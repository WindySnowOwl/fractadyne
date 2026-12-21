//! Rendering an export across several devices: the tile grid, the device shares, `render_export_multi*` and `render_iter_multi*`.

use super::*;

/// The fixed tile grid of a multi-device render, in raster order. Step-bounded (occupancy) tiles
/// are the grid a single device uses too, so a split render is that render's tiles exactly; the
/// others are `tile` squares laid out as the single-device loop lays them before its wall-adaptive
/// cap has moved (a split render has no one device's wall time to adapt to).
pub(crate) fn multi_tile_rects(plan: &ExportPlan) -> Vec<[u32; 4]> {
    let mut rects = Vec::new();
    let mut ty0 = 0u32;
    while ty0 < plan.h {
        let th = if plan.occupancy { plan.row_h.min(plan.h - ty0) } else { plan.tile.min(plan.h - ty0) };
        let mut tx0 = 0u32;
        while tx0 < plan.w {
            let tw = if plan.occupancy { plan.col_w.min(plan.w - tx0) } else { plan.tile.min(plan.w - tx0).min(th.max(16)) };
            rects.push([tx0, ty0, tw, th]);
            tx0 += tw;
        }
        ty0 += th;
    }
    rects
}

/// What each device did in a [`render_export_multi`].
#[derive(Clone, Debug, Default)]
pub struct DeviceShare {
    /// Tiles it rendered, and their output pixels.
    pub tiles: u32,
    pub pixels: u64,
    /// Its pure-GPU iterate and color time, summed over its tiles (ms).
    pub iterate_ms: f64,
    pub color_ms: f64,
    /// Why it stopped early, if it did (its unfinished tile went to another device).
    pub error: Option<String>,
}

/// Whether [`render_export_multi`] can split this request across devices. Only the chunked
/// iterate: outside its scope (aux coloring, a formula without resumable passes, a device without
/// the state-attachment width) a tile is one unbounded dispatch, kept safe only by the single
/// device loop's wall-adaptive tile size, which a split render cannot have.
pub fn export_splits(limits: &[wgpu::Limits], req: &ExportRequest) -> bool {
    !limits.is_empty() && export_plan(&min_limits(limits), req, true).chunk_scope
}

fn min_limits(limits: &[wgpu::Limits]) -> wgpu::Limits {
    let mut l = limits[0].clone();
    for o in &limits[1..] {
        l.max_texture_dimension_2d = l.max_texture_dimension_2d.min(o.max_texture_dimension_2d);
        l.max_buffer_size = l.max_buffer_size.min(o.max_buffer_size);
        l.max_storage_buffer_binding_size = l.max_storage_buffer_binding_size.min(o.max_storage_buffer_binding_size);
        l.max_color_attachment_bytes_per_sample = l.max_color_attachment_bytes_per_sample.min(o.max_color_attachment_bytes_per_sample);
    }
    l
}

/// [`render_export`] across several devices (design/multi-gpu.md Phase 2): one thread per device,
/// each with its own copy of the reference and its own pipelines, takes the next tile of a fixed
/// grid from a shared counter until none is left, so a fast and a slow card balance themselves and
/// the tail is at most one tile. The tiles are assembled here, in the caller's thread.
///
/// Same-class devices give exactly the image one of them renders alone when the grid is the
/// single-device grid (step-bounded mode 2, `export_plan`'s `occupancy`); different classes give
/// each tile as ITS device draws it. A device that fails (lost, or its reference too large for it)
/// is retired and its tile goes back for another; the render fails only when none is left.
/// Requires [`export_splits`]; a request outside it renders on the first device as usual.
/// `adapters`: each device's card for the compile account ([`crate::pipeline_compile::set_adapter`]),
/// 0 for the window's card; a device it does not cover counts as the window's.
pub fn render_export_multi(
    devices: &[(&wgpu::Device, &wgpu::Queue)],
    adapters: &[u64],
    req: &ExportRequest,
    progress: &std::sync::atomic::AtomicU32,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(ExportResult, Vec<DeviceShare>), GpuError> {
    // Test hook: `FRACTADYNE_SPLIT_LOSE_AFTER=d:n` — device `d` (0 = the first) fails as a lost device
    // would after `n` tiles, so the hand-back and the recovery run without losing a real one.
    let lose_after: Option<(usize, u32)> = std::env::var("FRACTADYNE_SPLIT_LOSE_AFTER").ok().and_then(|v| {
        let (d, n) = v.trim().split_once(':')?;
        Some((d.parse().ok()?, n.parse().ok()?))
    });
    render_export_multi_with(devices, adapters, req, progress, cancel, lose_after, false)
}

/// [`render_export_multi`] with its failure hook as a parameter: `lose_after = Some((d, n))` makes
/// device `d` fail as a lost device would after `n` tiles (the selftest's check of the hand-back).
/// `together`: every device finishes setting up before any takes a tile, as under the loss hook,
/// so a check that every device rendered is not a race against the slowest one's setup (the
/// selftest's twin got 0 of 12 tiles in ~0.5 s splits, with fast compiles and slow, 2026-10-17).
/// A real export never waits for a device that is slow to start.
#[doc(hidden)]
pub fn render_export_multi_with(
    devices: &[(&wgpu::Device, &wgpu::Queue)],
    adapters: &[u64],
    req: &ExportRequest,
    progress: &std::sync::atomic::AtomicU32,
    cancel: &std::sync::atomic::AtomicBool,
    lose_after: Option<(usize, u32)>,
    together: bool,
) -> Result<(ExportResult, Vec<DeviceShare>), GpuError> {
    // The count base is measured once, on the first device, before the tiles are shared out
    // (coloring plan D2), so every device stores the frame at the same base.
    let auto = req.count_base == crate::CountBase::Auto;
    let resolved = match devices.first() {
        Some((d, q)) => resolve_count_base(d, q, req)?,
        None => None,
    };
    let req = resolved.as_ref().unwrap_or(req);
    let mut out = render_multi_impl(devices, adapters, req, progress, cancel, lose_after, together, false)?;
    out.0.count_base = req.count_base_fixed();
    if below_count_base(auto, &out.0) {
        let again = ExportRequest { count_base: crate::CountBase::Fixed(0), ..req.clone() };
        return render_multi_impl(devices, adapters, &again, progress, cancel, lose_after, together, false);
    }
    Ok(out)
}

/// The ITERATION buffer of `req` across several devices, as [`render_export_multi`] splits an
/// export: the same tile grid, the same balancing, each tile's G-buffer read back instead of its
/// colors (channel 0 the smooth count, < 0 interior), assembled `width×height×4`. For a caller that
/// colors the frame itself once it knows the whole frame's escape range (a normalized export):
/// before this, such an export rendered on the window's card alone while `--gpus` had opened the
/// others (2026-11-15: 17 of the benchmark kit's 35 scenes, every one of them `--normalize`).
/// Requires `ss = 1` and [`export_splits`]; anything else is an error, for the caller to render on
/// one device instead (`render_iter_tiled`).
pub fn render_iter_multi(
    devices: &[(&wgpu::Device, &wgpu::Queue)],
    adapters: &[u64],
    req: &ExportRequest,
    progress: &std::sync::atomic::AtomicU32,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(ExportResult, Vec<DeviceShare>), GpuError> {
    render_multi_impl(devices, adapters, req, progress, cancel, None, false, true)
}

/// [`render_iter_multi`] with `together` as [`render_export_multi_with`] has it: every device set
/// up before any takes a tile, so a selftest's "both devices rendered" is not a race.
#[doc(hidden)]
pub fn render_iter_multi_with(
    devices: &[(&wgpu::Device, &wgpu::Queue)],
    adapters: &[u64],
    req: &ExportRequest,
    progress: &std::sync::atomic::AtomicU32,
    cancel: &std::sync::atomic::AtomicBool,
    together: bool,
) -> Result<(ExportResult, Vec<DeviceShare>), GpuError> {
    render_multi_impl(devices, adapters, req, progress, cancel, None, together, true)
}

/// A device's [`TileRenderer`] for a multi-device render, reading back colors or (`iter_only`)
/// iteration values.
fn tile_renderer<'a>(
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    req: &'a ExportRequest,
    plan: ExportPlan,
    iter_only: bool,
) -> Result<TileRenderer<'a>, GpuError> {
    let mut r = TileRenderer::new(device, queue, req, plan, None)?;
    r.iter_only = iter_only;
    Ok(r)
}

#[allow(clippy::too_many_arguments)]
fn render_multi_impl(
    devices: &[(&wgpu::Device, &wgpu::Queue)],
    adapters: &[u64],
    req: &ExportRequest,
    progress: &std::sync::atomic::AtomicU32,
    cancel: &std::sync::atomic::AtomicBool,
    lose_after: Option<(usize, u32)>,
    together: bool,
    iter_only: bool,
) -> Result<(ExportResult, Vec<DeviceShare>), GpuError> {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    if devices.is_empty() {
        return Err(GpuError::Readback("no device to render on".into()));
    }
    let limits: Vec<wgpu::Limits> = devices.iter().map(|(d, _)| d.limits()).collect();
    if iter_only && (req.ss != 1 || !export_splits(&limits, req)) {
        return Err(GpuError::Readback("an iteration buffer splits across devices only at ss = 1, inside the chunked iterate".into()));
    }
    if devices.len() == 1 || !export_splits(&limits, req) {
        let (d, q) = devices[0];
        let r = render_export_impl(d, q, req, progress, cancel, true, None)?;
        let share = DeviceShare { tiles: r.tiles_total, pixels: r.width as u64 * r.height as u64, iterate_ms: r.iterate_ms, color_ms: r.color_ms, error: None };
        return Ok((r, vec![share]));
    }
    // Iterate-only tiles are read back whole: no apron (and no tile given up for one).
    let plan = export_plan_with(&min_limits(&limits), req, true, false);
    let rects = multi_tile_rects(&plan);
    let n = rects.len();
    let next = AtomicUsize::new(0);
    let requeue = std::sync::Mutex::new(Vec::<usize>::new());
    let total_px = (plan.w as u64).saturating_mul(plan.h as u64).max(1);
    let mut sum = TileSum::new(plan.w, plan.h);
    let mut done = vec![false; n];
    let mut shares = vec![DeviceShare::default(); devices.len()];
    let (tx, rx) = std::sync::mpsc::channel::<(usize, usize, Result<TileOut, GpuError>)>();
    let take = || -> Option<usize> {
        if let Some(k) = requeue.lock().ok().and_then(|mut q| q.pop()) {
            return Some(k);
        }
        let k = next.fetch_add(1, Relaxed);
        (k < n).then_some(k)
    };
    // Under the loss hook every device starts taking tiles at once, so the one meant to fail
    // takes one: a fast window device otherwise took every tile while the other was still
    // building its pipelines, and the hook never fired (the RTX 3070 on PLUTO, 2026-10-08).
    let together_barrier = std::sync::Barrier::new(devices.len());
    let start_together = together || lose_after.is_some();
    std::thread::scope(|sc| {
        for (di, &(device, queue)) in devices.iter().enumerate() {
            let (tx, take, requeue, rects, together) = (tx.clone(), &take, &requeue, &rects, &together_barrier);
            let adapter = adapters.get(di).copied().unwrap_or(0);
            sc.spawn(move || {
                crate::pipeline_compile::set_adapter(adapter);
                let renderer = tile_renderer(device, queue, req, plan, iter_only);
                if start_together {
                    together.wait();
                }
                let mut renderer = match renderer {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = tx.send((di, usize::MAX, Err(e)));
                        return;
                    }
                };
                let mut rendered = 0u32;
                while let Some(k) = take() {
                    if cancel.load(Relaxed) {
                        let _ = tx.send((di, k, Err(GpuError::Canceled)));
                        return;
                    }
                    let [x, y, w, h] = rects[k];
                    let out = if lose_after == Some((di, rendered)) {
                        Err(GpuError::DeviceLost)
                    } else {
                        renderer.tile(x, y, w, h, cancel)
                    };
                    rendered += 1;
                    match out {
                        Ok(t) => {
                            if tx.send((di, k, Ok(t))).is_err() {
                                return;
                            }
                        }
                        Err(e) => {
                            // Retire this device; its tile goes back for another.
                            if !matches!(e, GpuError::Canceled) {
                                if let Ok(mut q) = requeue.lock() {
                                    q.push(k);
                                }
                            }
                            let _ = tx.send((di, k, Err(e)));
                            return;
                        }
                    }
                }
            });
        }
        drop(tx);
        for (di, k, r) in rx {
            match r {
                Ok(t) => {
                    let s = &mut shares[di];
                    s.tiles += 1;
                    s.pixels += t.w as u64 * t.h as u64;
                    s.iterate_ms += t.iterate_ms;
                    s.color_ms += t.color_ms;
                    sum.add(&t);
                    done[k] = true;
                    progress.store(((sum.done_px.saturating_mul(1000)) / total_px) as u32, Relaxed);
                }
                Err(e) => shares[di].error = Some(e.to_string()),
            }
        }
    });
    if cancel.load(Relaxed) {
        return Err(GpuError::Canceled);
    }
    // A tile handed back after the other devices had already finished: render it on the first
    // device still standing.
    let missing: Vec<usize> = (0..n).filter(|&k| !done[k]).collect();
    if !missing.is_empty() {
        let Some(di) = (0..devices.len()).find(|&i| shares[i].error.is_none()) else {
            let why = shares.iter().filter_map(|s| s.error.clone()).collect::<Vec<_>>().join("; ");
            return Err(GpuError::Readback(format!("every device failed: {why}")));
        };
        let (d, q) = devices[di];
        let mut renderer = tile_renderer(d, q, req, plan, iter_only)?;
        for k in missing {
            let [x, y, w, h] = rects[k];
            let t = renderer.tile(x, y, w, h, cancel)?;
            let s = &mut shares[di];
            s.tiles += 1;
            s.pixels += t.w as u64 * t.h as u64;
            s.iterate_ms += t.iterate_ms;
            s.color_ms += t.color_ms;
            sum.add(&t);
            progress.store(((sum.done_px.saturating_mul(1000)) / total_px) as u32, Relaxed);
        }
    }
    Ok((sum.finish(plan.h, plan.ss), shares))
}
