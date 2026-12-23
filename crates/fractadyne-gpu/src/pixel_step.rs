//! The step between neighboring pixels, measured on a finished picture
//! ([`MandelbrotParams::measure_step`](crate::MandelbrotParams::measure_step)).
//!
//! "Normalize deep colors" engages where enough neighboring pixels lie more than half a palette
//! period apart ([`CTR_GRAD_HIST`](crate::CTR_GRAD_HIST)). Only a chunked walk's resolve pass measured
//! that, so a still view drawn in one pass was judged by whatever its last moving preview had left: a
//! reduced picture stopped after a few hundred iterations. One Julia pane read 0.046 and was
//! normalized wherever a walk drew it, and 0.037 or less, under the 0.04 limit, wherever one pass did
//! (2026-12-23).
//!
//! ⭐A shader of its own, over the iteration texture, and not a few lines in `fs_iterate`: any change
//! to the text of mandelbrot.wgsl makes every driver compile the kernels again (30 to 45 s on an
//! RTX 3070), and a fragment cannot read its neighbor's count in the pass that computes it.

use egui_wgpu::wgpu;
use egui_wgpu::wgpu::util::DeviceExt;

/// Pixels between samples, each way (`cs_pixel_step`), and the shader's workgroup side.
const STRIDE: u32 = 4;
const GROUP: u32 = 8;

/// The measuring pass, built the first time a frame asks for it.
pub(crate) struct PixelStep {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

/// Whether the device can run the pass on a picture of any size it can hold. Without it a one-pass
/// view keeps its preview's reading, as before.
pub(crate) fn available(device: &wgpu::Device) -> bool {
    let l = device.limits();
    l.max_compute_workgroups_per_dimension >= groups(l.max_texture_dimension_2d)
        && l.max_compute_invocations_per_workgroup >= GROUP * GROUP
        && l.max_compute_workgroup_size_x >= GROUP
        && l.max_compute_workgroup_size_y >= GROUP
        && l.max_storage_buffers_per_shader_stage >= 1
}

/// The workgroups that cover `pixels` pixels.
pub(crate) fn groups(pixels: u32) -> u32 {
    pixels.div_ceil(STRIDE * GROUP)
}

impl PixelStep {
    pub(crate) fn new(device: &wgpu::Device) -> PixelStep {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pixel_step.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("pixel_step.wgsl").into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty, count: None };
        let buffer = |ty| wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fractadyne.pixel_step.layout"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(1, buffer(wgpu::BufferBindingType::Storage { read_only: false })),
                entry(2, buffer(wgpu::BufferBindingType::Uniform)),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fractadyne.pixel_step.pipeline_layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = crate::pipeline_compile::compiling(|| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("fractadyne.pixel_step"),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some("cs_pixel_step"),
                compilation_options: Default::default(),
                cache: None,
            })
        });
        PixelStep { layout, pipeline }
    }

    /// Tally the picture in `tex` (`size` texels, `ss` across a pixel) into `counters`, after the pass
    /// that drew it and before the counters are copied for reading.
    pub(crate) fn measure(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        tex: &wgpu::TextureView,
        counters: &wgpu::Buffer,
        size: [u32; 2],
        ss: u32,
    ) {
        let ss = ss.max(1);
        // Its own small buffer each time: the dual view's two panes measure in one submission, and a
        // queued write to a shared one would give both the second pane's size.
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("fractadyne.pixel_step.uniform"),
            contents: bytemuck::cast_slice(&[size[0], size[1], ss, 0u32]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fractadyne.pixel_step.group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(tex) },
                wgpu::BindGroupEntry { binding: 1, resource: counters.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: uniform.as_entire_binding() },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("fractadyne.pixel_step"), timestamp_writes: None });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(groups(size[0].div_ceil(ss)), groups(size[1].div_ceil(ss)), 1);
    }
}

#[cfg(test)]
#[path = "../tests/unit/pixel_step/tests.rs"]
mod tests;
