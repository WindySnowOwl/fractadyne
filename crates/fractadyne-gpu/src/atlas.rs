//! The palette browser's thumbnails, and the method sheet's (coloring plan B7): the view's current
//! iteration texture colored through each palette, or each coloring method, in turn, into one atlas
//! texture that egui draws from.
//!
//! ⭐**Nothing is iterated.** Coloring is its own pass over the iteration texture the view already
//! holds, so a thumbnail costs one small color pass, however deep the view: `fs_color` drawn into a
//! cell of one texture. Each thumbnail uses the coloring the view was last drawn with
//! (`ViewResources::last_cu`) — method, cycle, offset, normalization, lighting — with only the
//! palette swapped, so it shows what choosing that palette would show.
//!
//! ⭐**Drawn in strips across all the cells, not a cell at a time** ([`draw_cells`]): every cell's
//! first 16 rows, then every cell's next 16. Each cell reads the same places in the view's texture.
//! They are far apart (16 texels from one thumbnail texel to the next, for a 320-wide thumbnail of a
//! 5068x7714 texture), and drawn whole, a cell seems to read more than the GPU's caches hold, so
//! the next one fetches it all again. A strip is small enough to still be there. The pixels are the
//! same: 190 cells of that texture took an RTX 3070 70 to 71 ms, not 843 to 1002, and 190 of a
//! 5792x8816 one an RTX 3080 67 to 70 ms, not 855 to 882 (2026-11-30).
//!
//! ⭐**A few cells at a time**: [`new_atlas`] makes the texture, and the app draws the cells into it
//! in batches, each a submission, the next once the last is back (`ui::sheet_fill` in the app).
//!
//! ⚠**Color space.** `fs_color` writes display values into a non-sRGB target, which is what the
//! screen shows. egui samples a registered texture as LINEAR and encodes it for display, so the
//! atlas is registered through an sRGB VIEW of the same texture: sampling decodes the display values
//! to linear and egui's encode puts them back, unchanged. Registered through the plain view, every
//! thumbnail would come out pale.

use crate::{make_color_bg, make_lut_buffer, write_lut, write_lut2, ColorUniforms, Renderer};
use egui_wgpu::wgpu;

/// One palette for [`render_palette_atlas`]: its baked table, as `Lut::entries`, and whether to
/// interpolate between entries (`Lut::smooth`).
pub struct AtlasPalette {
    pub lut: Vec<[f32; 4]>,
    pub smooth: bool,
}

/// What one cell of an atlas shows ([`render_atlas`]): the view's texture through a palette, with
/// the view's own coloring or another method's.
#[derive(Clone, Copy)]
pub struct AtlasCell<'a> {
    pub palette: &'a AtlasPalette,
    /// `None`: the coloring the view was last drawn with, exactly (the palette browser's cells, and
    /// the method sheet's cell for the method in use).
    pub coloring: Option<CellColoring>,
    /// `Some`: `palette` is the INSIDE's, shaded this way, and the outside keeps the view's palette
    /// (the palette browser choosing the inside's palette). `None`: `palette` is the outside's and
    /// the inside keeps the view's.
    pub inside: Option<fractadyne_core::coloring::InteriorShading>,
}

/// Another coloring method for one cell, over the same iteration texture (the method sheet, B7).
/// Everything else is the view's: offset, lighting, glow, interior color. ⚠The texture must hold
/// what the method colors by (its orbit statistic, `ColorMethod::reads`), or the cell shows the
/// "no statistics" value: the caller's cell plan decides which cells can be drawn this way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellColoring {
    pub method: fractadyne_core::coloring::ColorMethod,
    /// The palette rate for this method: the app's, which depends on the method (a bounded value
    /// takes a few sweeps over 0..1, the count a rate per iteration).
    pub cycle: f32,
    /// How this method shades the inside, which depends on the method when the view chose nothing
    /// (the orbit trap colors it, the others do not; coloring plan B5). The interior palette is the
    /// view's own.
    pub interior: fractadyne_core::coloring::InteriorShading,
}

/// Rows of each thumbnail drawn at a time ([`draw_cells`]). Chosen on an RTX 3070 (2026-11-30, 190
/// cells): on a 5068x7714 texture, 4, 8, 16, 32 and 64 rows took the GPU 76, 60, 71, 79 and 82 ms
/// (the 8 and the 32 from one run each), and on a 2172x3306 one 12, 11, 11, 15 and 22 ms. Fewer rows
/// are more draws: the processor took 12 to 16, 7 to 16, 5 to 7, 4 to 6 and 3 ms to prepare and
/// record them all (whole cells: 2 to 5, once 12).
const STRIP_ROWS: u32 = 16;

/// An atlas of thumbnails. Hold it to keep showing it; hand it to [`new_atlas`] to use its texture
/// again, or to [`free_palette_atlas`] when done.
pub struct PaletteAtlas {
    texture: wgpu::Texture,
    /// What egui draws it by.
    pub id: egui::TextureId,
    /// One thumbnail's size in texels.
    pub cell: [u32; 2],
    pub cols: u32,
    /// How many thumbnails it has room for.
    pub count: usize,
    /// The view texture its cells were last drawn from: its size in texels and the supersampling
    /// factor its pixels were built at ([`crate::atlas_taps`] of its texels make a thumbnail's). 0
    /// before any are drawn.
    pub source_size: [u32; 2],
    pub source_ss: u32,
}

#[cfg(test)]
#[path = "../tests/unit/atlas/atlas_tests.rs"]
mod atlas_tests;

impl PaletteAtlas {
    /// Where thumbnail `k` sits in the atlas, in uv (0..1).
    pub fn uv(&self, k: usize) -> egui::Rect {
        let size = self.texture.size();
        let (col, row) = ((k as u32) % self.cols, (k as u32) / self.cols);
        let (w, h) = (size.width as f32, size.height as f32);
        egui::Rect::from_min_max(
            egui::pos2((col * self.cell[0]) as f32 / w, (row * self.cell[1]) as f32 / h),
            egui::pos2(((col + 1) * self.cell[0]) as f32 / w, ((row + 1) * self.cell[1]) as f32 / h),
        )
    }
}

/// Why an atlas could not be drawn.
#[derive(Debug, PartialEq, Eq)]
pub enum AtlasError {
    /// The renderer is not installed, or the view has not drawn a frame yet.
    NoView,
    /// The atlas would be larger than this device's largest texture.
    TooLarge,
    /// No palettes, or a zero-sized cell.
    Empty,
}

/// Draw `palettes` over view `view_id`'s current iteration texture into an atlas of `cols` columns
/// of `cell`-sized thumbnails, each with the view's own coloring, all in one submission
/// ([`render_atlas`]).
pub fn render_palette_atlas(
    rs: &egui_wgpu::RenderState,
    view_id: u32,
    palettes: &[AtlasPalette],
    cell: [u32; 2],
    cols: u32,
    reuse: Option<PaletteAtlas>,
) -> Result<PaletteAtlas, AtlasError> {
    let cells: Vec<AtlasCell> = palettes.iter().map(|p| AtlasCell { palette: p, coloring: None, inside: None }).collect();
    render_atlas(rs, view_id, &cells, cell, cols, reuse)
}

/// [`render_palette_atlas`] for the inside: each thumbnail is the view with `palettes[k]` as the
/// inside's palette, shaded `shading` (the view's inside with a palette of its own), and the
/// outside as the view has it.
pub fn render_inside_palette_atlas(
    rs: &egui_wgpu::RenderState,
    view_id: u32,
    palettes: &[AtlasPalette],
    shading: fractadyne_core::coloring::InteriorShading,
    cell: [u32; 2],
    cols: u32,
    reuse: Option<PaletteAtlas>,
) -> Result<PaletteAtlas, AtlasError> {
    let cells: Vec<AtlasCell> =
        palettes.iter().map(|p| AtlasCell { palette: p, coloring: None, inside: Some(shading) }).collect();
    render_atlas(rs, view_id, &cells, cell, cols, reuse)
}

/// [`render_palette_atlas`] for cells that may each color the texture another way ([`AtlasCell`]).
/// ⚠One submission, for a few cells (the UI test's probes): a window's sheet is drawn in batches
/// ([`new_atlas`], [`draw_cells`]).
pub fn render_atlas(
    rs: &egui_wgpu::RenderState,
    view_id: u32,
    palettes: &[AtlasCell],
    cell: [u32; 2],
    cols: u32,
    reuse: Option<PaletteAtlas>,
) -> Result<PaletteAtlas, AtlasError> {
    let mut atlas = new_atlas(rs, palettes.len(), cell, cols, reuse)?;
    let cells: Vec<(usize, AtlasCell)> = palettes.iter().copied().enumerate().collect();
    match draw_cells(rs, view_id, &mut atlas, &cells) {
        Ok(()) => Ok(atlas),
        Err(e) => {
            free_palette_atlas(rs, atlas);
            Err(e)
        }
    }
}

/// An atlas with room for `count` thumbnails of `cell` texels, `cols` across: their pictures are
/// drawn into it by [`draw_cells`]. `reuse` is the previous atlas: its texture, with the pictures in
/// it, and its egui id are used again when the size matches, and freed otherwise.
pub fn new_atlas(
    rs: &egui_wgpu::RenderState,
    count: usize,
    cell: [u32; 2],
    cols: u32,
    reuse: Option<PaletteAtlas>,
) -> Result<PaletteAtlas, AtlasError> {
    let device = &rs.device;
    let format = rs.renderer.read().callback_resources.get::<Renderer>().map(|r| r.target_format);
    let size = [cols.saturating_mul(cell[0]), (count as u32).div_ceil(cols.max(1)).saturating_mul(cell[1])];
    let max = device.limits().max_texture_dimension_2d;
    let problem = if count == 0 || cell[0] == 0 || cell[1] == 0 || cols == 0 {
        Some(AtlasError::Empty)
    } else if format.is_none() {
        Some(AtlasError::NoView)
    } else if size[0] > max || size[1] > max {
        Some(AtlasError::TooLarge)
    } else {
        None
    };
    let (format, reuse) = match (problem, format, reuse) {
        (None, Some(_), Some(old)) if old.texture.size().width == size[0] && old.texture.size().height == size[1] => {
            return Ok(PaletteAtlas { texture: old.texture, id: old.id, cell, cols, count, source_size: [0, 0], source_ss: 0 });
        }
        (None, Some(format), old) => (format, old),
        (problem, _, old) => {
            if let Some(old) = old {
                free_palette_atlas(rs, old);
            }
            return Err(problem.unwrap_or(AtlasError::NoView));
        }
    };
    if let Some(old) = reuse {
        free_palette_atlas(rs, old);
    }
    let srgb = format.add_srgb_suffix();
    let view_formats: &[wgpu::TextureFormat] = if srgb != format { &[srgb] } else { &[] };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fractadyne.palette_atlas"),
        size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        // COPY_SRC: `read_cell`, the UI test's look at one cell.
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats,
    });
    let sampled = texture.create_view(&wgpu::TextureViewDescriptor { format: Some(srgb), ..Default::default() });
    let id = rs.renderer.write().register_native_texture(device, &sampled, wgpu::FilterMode::Linear);
    Ok(PaletteAtlas { texture, id, cell, cols, count, source_size: [0, 0], source_ss: 0 })
}

/// Draw `cells` of `atlas`, each given with its place in it, over view `view_id`'s current iteration
/// texture, in one submission. The other cells keep their pictures.
pub fn draw_cells(
    rs: &egui_wgpu::RenderState,
    view_id: u32,
    atlas: &mut PaletteAtlas,
    cells: &[(usize, AtlasCell)],
) -> Result<(), AtlasError> {
    draw_cells_by(rs, view_id, atlas, cells, STRIP_ROWS)
}

/// [`draw_cells`] in strips of `rows` rows, which change how long it takes and not one pixel: the UI
/// test draws a cell undivided to hold the browser's to that.
pub fn draw_cells_by(
    rs: &egui_wgpu::RenderState,
    view_id: u32,
    atlas: &mut PaletteAtlas,
    cells: &[(usize, AtlasCell)],
    rows: u32,
) -> Result<(), AtlasError> {
    let rows = rows.max(1);
    let cells: Vec<(u32, &AtlasCell)> = cells.iter().filter(|(k, _)| *k < atlas.count).map(|(k, c)| (*k as u32, c)).collect();
    if cells.is_empty() {
        return Err(AtlasError::Empty);
    }
    let (cell, cols) = (atlas.cell, atlas.cols);
    // What the draw needs from the live renderer, cloned out so the lock is not held while encoding.
    let found = {
        let guard = rs.renderer.read();
        guard.callback_resources.get::<Renderer>().and_then(|r| {
            let v = r.views.get(&view_id)?;
            let cu = v.last_cu?;
            v.rendered.then(|| {
                (
                    // Through the view's coloring hook when its frame was: a thumbnail is the view
                    // with another palette, and with Binary decomposition and the rays where the
                    // view's frame has them (its uniforms', which the thumbnails keep).
                    r.color_pair_for(v.last_hook).get(&rs.device, cu.angle_lines(), "the method sheet").clone(),
                    r.color_bgl.clone(),
                    v.tex_view.clone(),
                    v.aux_view.clone(),
                    v.last_ss.max(1),
                    cu,
                    v.lut_buf.clone(),
                    v.size,
                )
            })
        })
    };
    let Some((pipeline, bgl, tex_view, aux_view, ss, cu, view_lut, source_size)) = found else {
        return Err(AtlasError::NoView);
    };
    let device = &rs.device;

    // One uniform and one LUT buffer per palette: every draw reads its own, since writes to a
    // single buffer between draws of one submission would all land before any of them ran. A cell
    // takes the slot of the view's LUT buffer it does not replace by a copy on the GPU below: the
    // interior palette (its second slot) under an outside palette, the outside palette (its first)
    // under an inside one.
    let mut lut_bufs = Vec::with_capacity(cells.len());
    let bind_groups: Vec<wgpu::BindGroup> = cells
        .iter()
        .map(|(_, c)| {
            let p = c.palette;
            let lut_buf = make_lut_buffer(device);
            lut_bufs.push((lut_buf.clone(), c.inside.is_some()));
            // An inside cell keeps the view's outside palette, copied into its first slot below.
            let (lut_len, lut_smooth) = match c.inside {
                None => write_lut(&rs.queue, &lut_buf, &p.lut, p.smooth),
                Some(_) => (cu.lut_len, cu.lut_smooth),
            };
            let mut thumb = ColorUniforms {
                lut_len,
                lut_smooth,
                ss,
                // The texture as it is, not a reprojection of a frozen frame, and nothing laid over
                // it: no spotlight, no dissolve from another palette map.
                reproject: 0,
                uv_offset: [0.0, 0.0],
                uv_scale: 1.0,
                vig_on: 0,
                out_res: [cell[0] as f32, cell[1] as f32],
                fade_weight: 0.0,
                // At most 2×2 samples a thumbnail texel, whatever the view's supersampling: all 64
                // at 8x were ~2e9 colorings an atlas, a second of GPU time (2026-11-15).
                tap_stride: crate::atlas_tap_stride(ss),
                // `display_w` stays the panel's: a thumbnail is the view in miniature, so its
                // distance colors and glow bands sit where the panel shows them.
                ..cu
            };
            if let Some(shading) = c.inside {
                // The candidate is the inside's palette, in the second slot.
                let (lut2_len, lut2_smooth) = write_lut2(&rs.queue, &lut_buf, Some(&p.lut), p.smooth);
                thumb.lut2_len = lut2_len;
                thumb.lut2_smooth = lut2_smooth;
                thumb.interior_mode = shading.gpu_id();
            }
            if let Some(k) = c.coloring {
                // Another method over the same texture: its own rate, and no range mapping, whose
                // window was measured for the view's method's values (`norm_mode`).
                thumb.color_method = k.method.gpu_id();
                thumb.cycle = k.cycle;
                thumb.interior_mode = k.interior.gpu_id();
                thumb.norm_mode = 0;
                thumb.norm_lo = 0.0;
            }
            let uniform = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("fractadyne.palette_atlas_uniform"),
                size: std::mem::size_of::<ColorUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            rs.queue.write_buffer(&uniform, 0, bytemuck::bytes_of(&thumb));
            make_color_bg(device, &bgl, &uniform, &lut_buf, &tex_view, &aux_view)
        })
        .collect();

    let target = atlas.texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("fractadyne.palette_atlas"),
    });
    let slot = (crate::LUT_SLOT * 16) as u64;
    for (b, inside) in &lut_bufs {
        if *inside {
            // The view's outside palette, under this cell's inside one.
            encoder.copy_buffer_to_buffer(&view_lut, 0, b, 0, slot);
        } else if cu.lut2_len > 0 {
            encoder.copy_buffer_to_buffer(&view_lut, slot, b, slot, slot);
        }
    }
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fractadyne.palette_atlas"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target,
                resolve_target: None,
                // The other cells keep theirs (and a new texture starts as zeros).
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&pipeline);
        // Every cell's first strip, then every cell's next (the module doc). The viewport is the
        // whole cell's, so each pixel is what one undivided draw would give.
        for top in (0..cell[1]).step_by(rows as usize) {
            for ((k, _), bg) in cells.iter().zip(&bind_groups) {
                let (x, y) = ((k % cols) * cell[0], (k / cols) * cell[1]);
                pass.set_viewport(x as f32, y as f32, cell[0] as f32, cell[1] as f32, 0.0, 1.0);
                pass.set_scissor_rect(x, y + top, cell[0], rows.min(cell[1] - top));
                pass.set_bind_group(0, bg, &[]);
                pass.draw(0..3, 0..1);
            }
        }
    }
    rs.queue.submit(Some(encoder.finish()));
    (atlas.source_size, atlas.source_ss) = (source_size, ss);
    Ok(())
}

/// Cell `k`'s texels as the atlas holds them, rows top to bottom, as display-space RGBA8 (a BGRA
/// target's bytes put in that order), read back from the GPU: for the UI test, which holds a method
/// sheet cell against the view's own coloring and against an export's `to_srgb8` bytes. Waits at
/// most five seconds; `None` if the cell does not exist, the target is not an 8-bit RGBA or BGRA
/// format, or the read fails.
pub fn read_cell(rs: &egui_wgpu::RenderState, atlas: &PaletteAtlas, k: usize) -> Option<Vec<u8>> {
    use wgpu::TextureFormat as F;
    if k >= atlas.count {
        return None;
    }
    let bgra = match atlas.texture.format() {
        F::Rgba8Unorm | F::Rgba8UnormSrgb => false,
        F::Bgra8Unorm | F::Bgra8UnormSrgb => true,
        _ => return None,
    };
    let (device, queue) = (&rs.device, &rs.queue);
    let [w, h] = atlas.cell;
    let (col, row) = ((k as u32) % atlas.cols, (k as u32) / atlas.cols);
    let texel = atlas.texture.format().block_copy_size(None)?;
    let unpadded = w * texel;
    let padded = unpadded.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("fractadyne.atlas_cell_read"),
        size: (padded * h) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("fractadyne.atlas_cell_read") });
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &atlas.texture,
            mip_level: 0,
            origin: wgpu::Origin3d { x: col * w, y: row * h, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(h) },
        },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit(std::iter::once(enc.finish()));
    let slice = buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    crate::export::await_readback(device, &rx, None, Some(deadline)).into_result().ok()?;
    let data = slice.get_mapped_range();
    let mut out = Vec::with_capacity((unpadded * h) as usize);
    for r in 0..h as usize {
        let src = r * padded as usize;
        out.extend_from_slice(&data[src..src + unpadded as usize]);
    }
    drop(data);
    buf.unmap();
    if bgra {
        for px in out.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
    }
    Some(out)
}

/// Let egui forget an atlas; the texture goes with it.
pub fn free_palette_atlas(rs: &egui_wgpu::RenderState, atlas: PaletteAtlas) {
    rs.renderer.write().free_texture(&atlas.id);
}

/// How many of view `view_id`'s texels a thumbnail of `cell` texels reads now
/// ([`crate::atlas_taps`] for each of its own).
pub fn cell_texels(rs: &egui_wgpu::RenderState, view_id: u32, cell: [u32; 2]) -> u64 {
    let guard = rs.renderer.read();
    let view = guard.callback_resources.get::<Renderer>().and_then(|r| r.views.get(&view_id));
    let taps = view.and_then(|v| Some(crate::atlas_taps(v.last_ss, v.last_cu?.aa_filter))).unwrap_or(1);
    u64::from(taps) * u64::from(cell[0]) * u64::from(cell[1])
}

/// How many times view `view_id`'s iteration texture has been written: a thumbnail drawn at one
/// count is out of date at another. `None` before the view's first frame.
pub fn view_writes(rs: &egui_wgpu::RenderState, view_id: u32) -> Option<u64> {
    let guard = rs.renderer.read();
    let v = guard.callback_resources.get::<Renderer>()?.views.get(&view_id)?;
    v.rendered.then_some(v.writes)
}
