//! `--gputest`'s subgroup report (TODO PR-A3): does this adapter offer subgroup operations, does
//! this wgpu/naga accept them in WGSL, and what does a FRAGMENT pass — the stage the renderer
//! iterates in — actually get?
//!
//! Subgroup-uniform branches (take a BLA skip together, defer a rebase until most lanes need one)
//! are reported at 10–30% for comparable divergent loops, but only if the three answers are yes.
//! This measures; nothing in the renderer uses subgroups.
//!
//! ⚠naga 24 knows no `subgroups` enable extension, so the WGSL spec's `enable subgroups;` is a parse
//! error here (wgpu #5555: native builds omit it). The probe compiles both forms and says which one
//! this build accepts, so the day an upgrade flips it the report shows it.

use crate::GpuError;
use egui_wgpu::wgpu;

/// What one adapter says and does about subgroups.
#[derive(Debug)]
pub struct SubgroupReport {
    /// `Features::SUBGROUP` (compute and fragment), `SUBGROUP_VERTEX`, `SUBGROUP_BARRIER`.
    pub feature: bool,
    pub vertex: bool,
    pub barrier: bool,
    /// The adapter's subgroup sizes, as wgpu reports them (`Limits::{min,max}_subgroup_size`).
    pub min_size: u32,
    pub max_size: u32,
    /// Each shader form the probe tried, and whether this build compiled it (`None` = not offered,
    /// so nothing was tried).
    pub forms: Vec<(&'static str, Result<(), String>)>,
    /// The fragment pass, run with the first form that compiled.
    pub run: Option<Result<SubgroupRun, String>>,
}

/// What a fullscreen fragment pass saw, pixel by pixel.
#[derive(Debug, Clone, PartialEq)]
pub struct SubgroupRun {
    pub pixels: u32,
    /// Every `subgroup_size` value a pixel reported (0 when the form had no built-ins).
    pub sizes: Vec<u32>,
    /// Lanes active in each pixel's subgroup (`subgroupAdd(1u)`): least, mean, most.
    pub active_min: u32,
    pub active_mean: f64,
    pub active_max: u32,
    /// Share of pixels whose subgroup was full (active == subgroup_size).
    pub full_share: f64,
    /// `subgroupBallot(true)` counted the same lanes as `subgroupAdd(1u)` in every pixel.
    pub ballot_agrees: bool,
}

const W: u32 = 64;
const H: u32 = 64;

const VS: &str = "
@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(i & 2u) * 2.0 - 1.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}
";

/// The operations with the subgroup built-ins as fragment inputs.
const FS_BUILTINS: &str = "
@fragment
fn fs(@builtin(subgroup_size) size: u32, @builtin(subgroup_invocation_id) lane: u32) -> @location(0) vec4<u32> {
    let lanes = subgroupAdd(1u);
    let b = subgroupBallot(true);
    let ballot = countOneBits(b.x) + countOneBits(b.y) + countOneBits(b.z) + countOneBits(b.w);
    return vec4<u32>(lanes, size, ballot, subgroupBroadcastFirst(lane));
}
";

/// The operations alone, for a build that refuses the built-ins in the fragment stage.
const FS_OPS: &str = "
@fragment
fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<u32> {
    let lanes = subgroupAdd(1u);
    let b = subgroupBallot(true);
    let ballot = countOneBits(b.x) + countOneBits(b.y) + countOneBits(b.z) + countOneBits(b.w);
    return vec4<u32>(lanes, 0u, ballot, subgroupBroadcastFirst(u32(p.x)));
}
";

/// Ask `adapter` about subgroups and, where it offers them, compile and run the probe on a device of
/// its own (the caller's device was made without the feature).
pub fn subgroup_probe(adapter: &wgpu::Adapter) -> SubgroupReport {
    let f = adapter.features();
    let l = adapter.limits();
    let mut report = SubgroupReport {
        feature: f.contains(wgpu::Features::SUBGROUP),
        vertex: f.contains(wgpu::Features::SUBGROUP_VERTEX),
        barrier: f.contains(wgpu::Features::SUBGROUP_BARRIER),
        min_size: l.min_subgroup_size,
        max_size: l.max_subgroup_size,
        forms: Vec::new(),
        run: None,
    };
    if !report.feature {
        return report;
    }
    // The adapter's own limits, which it always satisfies (a GL adapter cannot meet the defaults).
    let dev = crate::assemble::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("gputest.subgroups.device"),
            required_features: wgpu::Features::SUBGROUP,
            required_limits: l,
            memory_hints: wgpu::MemoryHints::default(),
        },
        None,
    ));
    let (device, queue) = match dev {
        Ok(d) => d,
        Err(e) => {
            report.run = Some(Err(format!("device with SUBGROUP refused: {e}")));
            return report;
        }
    };
    let forms: [(&'static str, String); 3] = [
        ("ops + built-ins", format!("{VS}{FS_BUILTINS}")),
        ("ops only", format!("{VS}{FS_OPS}")),
        ("with `enable subgroups;`", format!("enable subgroups;\n{VS}{FS_BUILTINS}")),
    ];
    let mut first_ok: Option<wgpu::RenderPipeline> = None;
    for (name, src) in forms {
        let built = build(&device, &src);
        report.forms.push((name, built.as_ref().map(|_| ()).map_err(|e| e.clone())));
        if first_ok.is_none() {
            if let Ok(p) = built {
                first_ok = Some(p);
            }
        }
    }
    report.run = first_ok.map(|p| run(&device, &queue, &p).map_err(|e| e.to_string()));
    report
}

/// Compile `src` into the probe's pipeline, catching what a bad shader raises (without a scope wgpu
/// would hand it to the uncaptured-error handler, which panics).
fn build(device: &wgpu::Device, src: &str) -> Result<wgpu::RenderPipeline, String> {
    device.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("gputest.subgroups"),
        source: wgpu::ShaderSource::Wgsl(src.into()),
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("gputest.subgroups.pipeline"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::TextureFormat::Rgba32Uint.into())],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });
    match crate::assemble::block_on(device.pop_error_scope()) {
        None => Ok(pipeline),
        // ⚠`active` is a WGSL reserved word, hence `lanes` above (the first run of this probe
        // refused both forms for it). Keep only the reason: wgpu's wrapper lines and naga's source
        // excerpt say nothing a report needs.
        Some(e) => Err(error_reason(&e.to_string())),
    }
}

fn run(device: &wgpu::Device, queue: &wgpu::Queue, pipeline: &wgpu::RenderPipeline) -> Result<SubgroupRun, GpuError> {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("gputest.subgroups.out"),
        size: wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Uint,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    let unpadded_bpr = W * 16;
    let padded_bpr = unpadded_bpr.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let out_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("gputest.subgroups.readback"),
        size: (padded_bpr * H) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("gputest.subgroups.enc") });
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("gputest.subgroups.pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(pipeline);
        pass.draw(0..3, 0..1);
    }
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo {
            buffer: &out_buf,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded_bpr), rows_per_image: Some(H) },
        },
        wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 },
    );
    queue.submit(std::iter::once(enc.finish()));
    let slice = out_buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    crate::await_readback(device, &rx, None, None).into_result()?;
    let data = slice.get_mapped_range();
    let mut px: Vec<[u32; 4]> = Vec::with_capacity((W * H) as usize);
    for r in 0..H {
        let src = (r * padded_bpr) as usize;
        let row: &[u32] = bytemuck::cast_slice(&data[src..src + unpadded_bpr as usize]);
        px.extend(row.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]));
    }
    drop(data);
    out_buf.unmap();
    Ok(summarize(&px))
}

/// The reason in a wgpu validation error's text, without its wrapper lines ("Validation Error",
/// "Caused by:", "In Device::create_…") or naga's source excerpt.
pub fn error_reason(text: &str) -> String {
    let wrapper = |l: &str| {
        l.is_empty() || l == "Validation Error" || l == "Caused by:" || l.starts_with("In Device::") || l.starts_with("┌") || l.starts_with("│") || l.starts_with("=") || l.starts_with("└")
    };
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !wrapper(l)).collect();
    lines.first().map(|l| l.to_string()).unwrap_or_else(|| text.trim().to_string())
}

/// The pass's pixels (`[active, subgroup_size, ballot lanes, first lane]`) as a [`SubgroupRun`].
pub fn summarize(px: &[[u32; 4]]) -> SubgroupRun {
    let n = px.len().max(1) as f64;
    let mut sizes: Vec<u32> = px.iter().map(|p| p[1]).collect();
    sizes.sort_unstable();
    sizes.dedup();
    let active = px.iter().map(|p| p[0]);
    SubgroupRun {
        pixels: px.len() as u32,
        sizes,
        active_min: active.clone().min().unwrap_or(0),
        active_mean: active.clone().map(f64::from).sum::<f64>() / n,
        active_max: active.max().unwrap_or(0),
        full_share: px.iter().filter(|p| p[1] > 0 && p[0] == p[1]).count() as f64 / n,
        ballot_agrees: px.iter().all(|p| p[0] == p[2]),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/harness/subgroups/tests.rs"]
mod tests;
