//! The packer: a tile's still-running pixels gathered into a dense grid so their passes keep the lanes busy (`Packer`, its pipelines, uniforms and grid).

use super::*;

/// The largest side of a packed grid's state textures (see [`Packer`]), which is sized to hold half
/// its tile — a 1920×1080 tile packs at its halfway point into 1,024² — up to this.
const PACK_SIDE_MAX: u32 = 1024;
/// A packed grid this small is not packed again: its passes are bound by one pixel's chain of
/// steps, not by idle lanes, and a repack (a scatter and a gather) would cost more than it saves.
pub(crate) const PACK_MIN_REPACK: u64 = 4096;
/// The largest tile (samples) that packs. A tile's running list can hold every pixel of it, so the
/// two lists cost `16·area` bytes: 64 MB at this size. Only a shallow, low-iteration view gets
/// bigger occupancy tiles, and its tails are short.
pub(crate) const PACK_MAX_TILE_AREA: u64 = 2048 * 2048;

/// `PackU` in the shader.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PackUniforms {
    packed: u32,
    n: u32,
    w: u32,
    pad0: u32,
    tex: [f32; 2],
    pad1: [f32; 2],
}

/// A tile's packed grid: `n` pixels in a `w`-wide grid of `rows` rows, texel `i` being tile pixel
/// `lists[list][i]`; the latest state is in `state[read]`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PackedGrid {
    pub(crate) n: u32,
    pub(crate) w: u32,
    pub(crate) rows: u32,
    pub(crate) list: usize,
    pub(crate) read: usize,
}

/// ⭐⭐PACKED TAILS for the step-bounded tiles ([`TileChunker::run_tile_steps`]; the shader's note
/// at `fs_iterate_chunk_fe_packed`). A tile's last passes run a few pixels scattered across it, and
/// a warp shades a block of neighbors and runs while any one of them does: measured at 4K with
/// the step counts per pass, a pass with 10–50% of its tile running cost 8× the busy rate per step
/// at 1.2e148, 1–10% 20×, under 1% 77×, and those passes were 27% of the iterate there and 50% at
/// 4.2e275. So once at most half a tile (or half a packed grid) still runs, its pixels move into a
/// dense grid and the passes run there; when the tile is done they are written back, and the
/// resolve reads the tile's state exactly as before. Measured at 4K on the RTX 3080, pass wall with
/// `TILE_PACK` 0 → 1, every image identical: 1.2e148 3.53 → 2.91 s, 4.2e275 1.00 → 0.71 s, the
/// ladder's period-951,094 minibrot 9.82 → 9.21 s, the 1e10003 minibrot 1.07 → 1.06 s.
///
/// What packing cannot remove: a step costs more the later it comes (at 1.2e148 a full tile's
/// pass 5 runs 3.5× pass 0's cost per step with every pixel still running, and a dense packed pass
/// ~1 ns a step against 0.11), and a tile's last few pixels are one chain of dependent steps.
///
/// Every pass lists the pixels it leaves running (`pk_next`, one entry per `CTR_CHUNK_RUNNING`
/// count), so packing needs no extra pass to find them. The whole-tile passes use the packed entry
/// point too (`packed = 0`), so a tile runs ONE compiled program whether it packs or not.
pub(crate) struct Packer {
    pub(crate) pass_pipeline: wgpu::RenderPipeline,
    gather_pipeline: wgpu::RenderPipeline,
    scatter_pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    lists: [wgpu::Buffer; 2],
    /// `bg[k]` reads `lists[k]` (`pk_cur`) and writes `lists[1 - k]` (`pk_next`).
    pub(crate) bg: [wgpu::BindGroup; 2],
    pub(crate) state: [Vec<wgpu::TextureView>; 2],
    pub(crate) state_bg: [wgpu::BindGroup; 2],
    /// The packed grid's side: it holds `side²` pixels.
    pub(crate) side: u32,
    /// The tile state textures' size, where the scatter places its points.
    tex: [f32; 2],
}

/// A [`Packer`]'s pipelines and its lists' layout: they depend on neither the export's size nor its
/// view, only on the constants and the chunker's state layout, so an [`ExportCache`] keeps them beside
/// the chunker's.
#[derive(Clone)]
pub(crate) struct PackPipelines {
    bgl: wgpu::BindGroupLayout,
    pass: wgpu::RenderPipeline,
    gather: wgpu::RenderPipeline,
    scatter: wgpu::RenderPipeline,
}

impl PackPipelines {
    pub(crate) fn build(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        iter_bgl: &wgpu::BindGroupLayout,
        state_bgl: &wgpu::BindGroupLayout,
        rn_bla: bool,
        aux: Option<fractadyne_core::coloring::TrapTier>,
    ) -> Self {
        let storage = |binding, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("export.pack_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage(1, true),
                storage(2, false),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("export.pack_layout"),
            bind_group_layouts: &[iter_bgl, state_bgl, &bgl],
            push_constant_ranges: &[],
        });
        let formats = [ITER_FORMAT; 4];
        let pass_pipeline = crate::fullscreen_pipeline_c(
            device, shader, &layout, "fs_iterate_chunk_fe_packed", &formats, "export.pack_pass",
            // Mode 2's: no repeat check there, so never the period's walk.
            // Never the masses: a frame with them takes no step-bounded tiles (`export_plan`).
            crate::chunk_constants(rn_bla, aux.unwrap_or_default(), aux.is_some(), false, false),
        );
        let gather_pipeline =
            fullscreen_pipeline(device, shader, &layout, "fs_pack_gather", &formats, "export.pack_gather");
        let targets: Vec<Option<wgpu::ColorTargetState>> = formats
            .iter()
            .map(|&format| {
                Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })
            })
            .collect();
        let scatter_pipeline = crate::pipeline_compile::compiling(|| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("export.pack_scatter"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_pack_scatter"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: 8,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Uint32x2,
                        offset: 0,
                        shader_location: 0,
                    }],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_pack_scatter"),
                targets: &targets,
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::PointList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        }));
        Self { bgl, pass: pass_pipeline, gather: gather_pipeline, scatter: scatter_pipeline }
    }
}

impl Packer {
    /// `pipes` are built for `state_bgl`, the chunker's state layout ([`PackPipelines::build`]).
    pub(crate) fn new(device: &wgpu::Device, pipes: PackPipelines, state_bgl: &wgpu::BindGroupLayout, tile_size: [u32; 2]) -> Self {
        let area = tile_size[0] as u64 * tile_size[1] as u64;
        let list = |label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: (area * 8).max(8),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX,
                mapped_at_creation: false,
            })
        };
        let lists = [list("export.pack_list0"), list("export.pack_list1")];
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("export.pack_uniform"),
            size: std::mem::size_of::<PackUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bg = |k: usize| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("export.pack_bg"),
                layout: &pipes.bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: lists[k].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: lists[1 - k].as_entire_binding() },
                ],
            })
        };
        let bg = [bg(0), bg(1)];
        // Half the tile, as a square of even side (a multiple of 8: `gather` widths are).
        let side = (((area / 2).max(1) as f64).sqrt().ceil() as u32).next_multiple_of(8).min(PACK_SIDE_MAX);
        let state = [
            crate::make_state_textures(device, [side, side], 4),
            crate::make_state_textures(device, [side, side], 4),
        ];
        let state_bg = [
            crate::make_state_bg(device, state_bgl, &state[0]),
            crate::make_state_bg(device, state_bgl, &state[1]),
        ];
        let tex = crate::state_texture_size(tile_size);
        Self {
            pass_pipeline: pipes.pass,
            gather_pipeline: pipes.gather,
            scatter_pipeline: pipes.scatter,
            uniform,
            lists,
            bg,
            state,
            state_bg,
            side,
            tex: [tex[0] as f32, tex[1] as f32],
        }
    }

    /// The pack uniform for the next submission: a whole-tile pass (`None`) or one over `grid`.
    pub(crate) fn write(&self, queue: &wgpu::Queue, grid: Option<&PackedGrid>) {
        let u = PackUniforms {
            packed: u32::from(grid.is_some()),
            n: grid.map_or(0, |g| g.n),
            w: grid.map_or(0, |g| g.w),
            pad0: 0,
            tex: self.tex,
            pad1: [0.0; 2],
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
    }

    /// Pack the `n` (at most `side²`) running pixels `lists[list]` names from the tile state
    /// `tile_bg` into a grid, as wide as it is tall so a warp's block of texels is all in use.
    pub(crate) fn gather(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        iter_bg: &wgpu::BindGroup,
        tile_bg: &wgpu::BindGroup,
        n: u32,
        list: usize,
    ) -> PackedGrid {
        let w = ((n as f64).sqrt().ceil() as u32).next_multiple_of(8).clamp(8, self.side);
        let grid = PackedGrid { n, w, rows: n.div_ceil(w), list, read: 0 };
        self.write(queue, Some(&grid));
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("export.pack_gather_enc"),
        });
        {
            let attachments: Vec<_> = self.state[grid.read]
                .iter()
                .map(|v| {
                    Some(wgpu::RenderPassColorAttachment {
                        view: v,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })
                })
                .collect();
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("export.pack_gather"),
                color_attachments: &attachments,
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.gather_pipeline);
            pass.set_bind_group(0, iter_bg, &[]);
            pass.set_bind_group(1, tile_bg, &[]);
            pass.set_bind_group(2, &self.bg[list], &[]);
            pass.set_scissor_rect(0, 0, grid.w, grid.rows);
            pass.draw(0..3, 0..1);
        }
        queue.submit(std::iter::once(enc.finish()));
        grid
    }

    /// Write every texel of `grid` back to its pixel of the tile state `tile` (the pixels that
    /// settled in the grid as well as the ones still running).
    pub(crate) fn scatter(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        iter_bg: &wgpu::BindGroup,
        tile: &[wgpu::TextureView],
        grid: &PackedGrid,
    ) {
        self.write(queue, Some(grid));
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("export.pack_scatter_enc"),
        });
        {
            let attachments: Vec<_> = tile
                .iter()
                .map(|v| {
                    Some(wgpu::RenderPassColorAttachment {
                        view: v,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })
                })
                .collect();
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("export.pack_scatter"),
                color_attachments: &attachments,
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.scatter_pipeline);
            pass.set_bind_group(0, iter_bg, &[]);
            pass.set_bind_group(1, &self.state_bg[grid.read], &[]);
            pass.set_bind_group(2, &self.bg[grid.list], &[]);
            pass.set_vertex_buffer(0, self.lists[grid.list].slice(..grid.n as u64 * 8));
            pass.draw(0..grid.n, 0..1);
        }
        queue.submit(std::iter::once(enc.finish()));
    }
}
