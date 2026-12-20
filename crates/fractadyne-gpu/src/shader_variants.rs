//! The pipeline builders and the shader's source variants: the full-screen and raster pipelines, the iterate and chunk pipeline constants, the trap tier, the shader module and its period-walk, optics and hop variants cut by their markers.

use super::*;

pub(crate) fn fullscreen_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    fs_entry: &str,
    formats: &[wgpu::TextureFormat],
    label: &str,
) -> wgpu::RenderPipeline {
    raster_pipeline(device, shader, layout, "vs_main", fs_entry, formats, label)
}

/// [`fullscreen_pipeline`] with its fragment stage specialized by `constants` (the shader's
/// `override` declarations; see [`iter_constants`]).
pub(crate) fn fullscreen_pipeline_c(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    fs_entry: &str,
    formats: &[wgpu::TextureFormat],
    label: &str,
    constants: &std::collections::HashMap<String, f64>,
) -> wgpu::RenderPipeline {
    raster_pipeline_c(device, shader, layout, "vs_main", fs_entry, formats, label, constants)
}

/// The iterate pipelines' overridable constants: `RN_BLA` compiles the renormalized step's u-space
/// BLA in (only for a render whose request carries a tree). Off is the shader's default, so the
/// empty map — the pipelines every other render builds — is unchanged.
/// `tier` compiles in the trap shapes above the base up to it ([`TrapTier`]: `TRAP_EXTRA` for the
/// shapes of F4 part 3, `TRAP_WAVES` with it for the sinc, the square wave and two of coloring plan
/// §12's, `TRAP_NODAL` with both for the drum, `TRAP_CHLADNI` with those for the square plate,
/// `TRAP_EDGE_WAVES` with those for the vibrating polygon, and `TRAP_DRAWING` with all five for a
/// drawing's outline; [`trap_tier`]) for a frame that draws one; the base, the empty map
/// again. `walk` compiles in the period's walk (`PERIOD_WALK`, coloring plan D3) for a frame whose
/// inside is colored by the period ([`MandelbrotParams::period_walk`]). `shape` compiles in the
/// orbit's shape (`SHAPE`, coloring plan F3) for a frame that accumulates it
/// ([`MandelbrotParams::shape_pipelines`]). `masses` compiles in the masses' term (`MASSES`,
/// design/masses.md) for a frame with a mass that moves an orbit
/// ([`MandelbrotParams::masses_pipelines`]).
pub(crate) fn iter_constants(
    rn_bla: bool,
    tier: TrapTier,
    walk: bool,
    shape: bool,
    masses: impl Into<MassTerm>,
) -> &'static std::collections::HashMap<String, f64> {
    use std::collections::HashMap;
    type Map = std::sync::OnceLock<HashMap<String, f64>>;
    let masses: MassTerm = masses.into();
    // The tier in bits 1 to 3 (seven tiers; eight at most), the masses' term in bits 6 and 7.
    static MAPS: [Map; 256] = [const { Map::new() }; 256];
    MAPS[usize::from(rn_bla)
        | (tier as usize) << 1
        | usize::from(walk) << 4
        | usize::from(shape) << 5
        | masses.index() << 6]
        .get_or_init(|| {
            let mut m = HashMap::new();
            if rn_bla {
                m.insert("RN_BLA".to_string(), 1.0);
            }
            if masses.on() {
                m.insert("MASSES".to_string(), 1.0);
            }
            if masses.optics() {
                m.insert("OPTICS".to_string(), 1.0);
            }
            if walk {
                m.insert("PERIOD_WALK".to_string(), 1.0);
            }
            if shape {
                m.insert("SHAPE".to_string(), 1.0);
            }
            if tier >= TrapTier::Extra {
                m.insert("TRAP_EXTRA".to_string(), 1.0);
            }
            if tier >= TrapTier::Waves {
                m.insert("TRAP_WAVES".to_string(), 1.0);
            }
            if tier >= TrapTier::Drum {
                m.insert("TRAP_NODAL".to_string(), 1.0);
            }
            if tier >= TrapTier::Chladni {
                m.insert("TRAP_CHLADNI".to_string(), 1.0);
            }
            if tier >= TrapTier::Polygon {
                m.insert("TRAP_EDGE_WAVES".to_string(), 1.0);
            }
            if tier >= TrapTier::Outline {
                m.insert("TRAP_DRAWING".to_string(), 1.0);
            }
            m
        })
}

/// [`iter_constants`] for a chunk pass: with `CHUNK_AUX` on for a trap or period frame's
/// (`ExportRequest::aux_chunks`), its trap tier and the period's walk; a plain frame's are exactly
/// `iter_constants`'. With `masses`, the masses' term (an export's chunk passes, design/masses.md
/// step 4: one pixel's chain with masses costs up to ~23 us a step on the RTX 3080, so only
/// iteration windows bound a dispatch; the live view's walks never take them yet).
pub(crate) fn chunk_constants(
    rn_bla: bool,
    tier: TrapTier,
    aux: bool,
    walk: bool,
    masses: impl Into<MassTerm>,
) -> &'static std::collections::HashMap<String, f64> {
    use std::collections::HashMap;
    type Map = std::sync::OnceLock<HashMap<String, f64>>;
    let masses: MassTerm = masses.into();
    static MAPS: [Map; 128] = [const { Map::new() }; 128];
    // Never the orbit's shape: a frame with it runs its tiles in one pass (`aux_chunks`).
    if !aux {
        return iter_constants(rn_bla, tier, walk, false, masses);
    }
    MAPS[usize::from(rn_bla)
        | (tier as usize) << 1
        | usize::from(walk) << 4
        | masses.index() << 5]
        .get_or_init(|| {
            let mut m = iter_constants(rn_bla, tier, walk, false, masses).clone();
            m.insert("CHUNK_AUX".to_string(), 1.0);
            m
        })
}

/// Which trap shapes a frame needs compiled in: the highest tier among its trap and the inside's own
/// as each is placed ([`fractadyne_core::coloring::TrapType::tier_for`]: a sine wave with harmonics
/// overlaid is the waves') while it accumulates the trap, else the base.
/// ⛔A pipeline built without a shape's tier measures it as the point (an overlaid sine wave as the
/// wave alone): every pipeline that iterates such a frame must ask this.
pub(crate) fn trap_tier(
    stats: fractadyne_core::coloring::StatSet,
    trap_type: u32,
    trap_place: fractadyne_core::coloring::TrapPlace,
    trap_in: Option<(fractadyne_core::coloring::TrapType, fractadyne_core::coloring::TrapPlace)>,
) -> TrapTier {
    use fractadyne_core::coloring::{Stat, TrapType};
    if !stats.has(Stat::Trap) {
        return TrapTier::Base;
    }
    let tier = TrapType::from_gpu_id(trap_type).map_or(TrapTier::Base, |t| t.tier_for(trap_place));
    tier.max(trap_in.map_or(TrapTier::Base, |(t, p)| t.tier_for(p)))
}

/// [`fullscreen_pipeline`] with its own vertex stage (`vs_split_tiles`: a split refresh's tiles).
pub(crate) fn raster_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    vs_entry: &str,
    fs_entry: &str,
    formats: &[wgpu::TextureFormat],
    label: &str,
) -> wgpu::RenderPipeline {
    raster_pipeline_c(
        device,
        shader,
        layout,
        vs_entry,
        fs_entry,
        formats,
        label,
        iter_constants(false, TrapTier::Base, false, false, false),
    )
}

/// [`raster_pipeline`] with its fragment stage specialized by `constants`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn raster_pipeline_c(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    vs_entry: &str,
    fs_entry: &str,
    formats: &[wgpu::TextureFormat],
    label: &str,
    constants: &std::collections::HashMap<String, f64>,
) -> wgpu::RenderPipeline {
    let targets: Vec<Option<wgpu::ColorTargetState>> = formats
        .iter()
        .map(|&format| {
            Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })
        })
        .collect();
    // An iterate entry point on a device whose compiler fuses `two_prod`'s product gets the WGSL
    // product barrier (`fusion`, TODO PR-C2). Every module these entry points live in — the built-in
    // shader and the custom and strip modules made from it — declares `PRODUCT_BARRIER`.
    let with_barrier;
    let constants = if fs_entry.starts_with("fs_iterate") && fusion::product_barrier(device) {
        let mut c = constants.clone();
        c.insert("PRODUCT_BARRIER".to_string(), 1.0);
        with_barrier = c;
        &with_barrier
    } else {
        constants
    };
    // What makes this pipeline the same as an earlier one, so a slow repeat can be recognized
    // (`pipeline_compile::driver_cache_not_keeping`).
    let mut consts: Vec<String> = constants.iter().map(|(k, v)| format!("{k}={v}")).collect();
    consts.sort();
    let name = format!("{label} {fs_entry}");
    let shape = format!("{vs_entry} {} {formats:?}", consts.join(","));
    pipeline_compile::compiling_keyed(&name, &shape, || device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vs_entry),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fs_entry),
            targets: &targets,
            compilation_options: wgpu::PipelineCompilationOptions { constants, ..Default::default() },
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    }))
}

/// The WGSL shader module (iterate + color passes). Created per call site — the live view builds it
/// once at init and each export builds it once; both are occasional, so the compile cost is
/// negligible and a single definition keeps the four former copies from drifting.
pub(crate) fn shader_module(device: &wgpu::Device) -> wgpu::ShaderModule {
    pipeline_compile::set_source(0);
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fractadyne.shader"),
        source: wgpu::ShaderSource::Wgsl(renderer_wgsl().into()),
    })
}

/// The fixed module's WGSL, which [`shader_module`] compiles and a split iterate pipeline, a strip
/// module ([`strip`]) and a custom formula's module ([`custom`]) are cut from: `mandelbrot.wgsl`
/// with the coloring methods' and trap shapes' GPU numbers appended
/// (`fractadyne_core::coloring::wgsl_ids`, design/coloring-plan.md A10). Appended, not prepended,
/// so a compiler message's line numbers are the file's. The file alone does not compile: every
/// module must start from this text.
/// ⛔Without the period's walk (coloring plan D3): its four calls are blanked ([`without_period_walk`]),
/// every byte and line in its place. Only a frame whose inside is colored by the period iterates with
/// them ([`renderer_wgsl_walk`]): in every other module, behind the pipeline constant `PERIOD_WALK`
/// alone, the driver still compiled the walk's functions, ~20% of a cold compile (2026-12-06).
pub fn renderer_wgsl() -> &'static str {
    static SRC: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| without_period_walk(renderer_wgsl_walk()));
    SRC.as_str()
}

/// What ends each of the mirrors' and lenses' calls in `mandelbrot.wgsl` ([`renderer_wgsl_optics`]).
pub(crate) const OPTICS_MARK: &str = "// @@OPTICS";

/// The lines that open and close the mirrors' and lenses' functions in `mandelbrot.wgsl`: blanked whole,
/// these lines with them, outside their module ([`without_optics`]).
pub(crate) const OPTICS_BEGIN: &str = "// ==OPTICS_BEGIN";
pub(crate) const OPTICS_END: &str = "// ==OPTICS_END";

/// [`pipeline_compile::set_source`]'s key for the mirrors' module ([`OPTICS_MARK`]).
pub(crate) const OPTICS_SOURCE: u64 = 0x0d3_9e41_0d00_0002;

/// What ends each of the deep step's calls (`optics_delta`, `optics_delta_fe`), and the lines that open and
/// close its functions: blanked in the hop's module too ([`renderer_wgsl_hop`]). The calls' mark holds
/// [`OPTICS_MARK`], so they go with the rest outside the mirrors' modules.
pub(crate) const OPTICS_DEEP_MARK: &str = "// @@OPTICS_DEEP";
pub(crate) const OPTICS_DEEP_BEGIN: &str = "// ==OPTICS_DEEP_BEGIN";
pub(crate) const OPTICS_DEEP_END: &str = "// ==OPTICS_DEEP_END";

/// [`pipeline_compile::set_source`]'s key for the hop's module ([`renderer_wgsl_hop`]).
pub(crate) const HOP_SOURCE: u64 = 0x0d3_9e41_0d00_0003;

/// What ends each of the period's walk calls in `mandelbrot.wgsl` ([`without_period_walk`]).
pub(crate) const WALK_MARK: &str = "// @@PERIOD_WALK";

/// [`pipeline_compile::set_source`]'s key for the walk's module: not 0, the fixed module's, so a
/// pipeline of the same name and shape built from each is not read as a repeat of the other.
pub(crate) const WALK_SOURCE: u64 = 0x0d3_9e41_0d00_0001;

/// `src` with every line that holds [`WALK_MARK`] blanked: spaces for its bytes, its line end kept,
/// so a compiler message's line and the coloring hooks' byte offsets (`color_hook`) are unchanged.
pub(crate) fn without_period_walk(src: &str) -> String {
    without_marked(src, WALK_MARK)
}

/// `src` without the mirrors and lenses: their calls' lines blanked ([`OPTICS_MARK`]), and their functions,
/// every line from [`OPTICS_BEGIN`] to [`OPTICS_END`]; spaces for each line's bytes, its end kept, as
/// [`without_period_walk`].
pub(crate) fn without_optics(src: &str) -> String {
    without_block(src, OPTICS_MARK, OPTICS_BEGIN, OPTICS_END)
}

/// `src` without the mirrors' and lenses' deep step ([`OPTICS_DEEP_MARK`], from [`OPTICS_DEEP_BEGIN`] to
/// [`OPTICS_DEEP_END`]), as [`without_optics`].
pub(crate) fn without_optics_deep(src: &str) -> String {
    without_block(src, OPTICS_DEEP_MARK, OPTICS_DEEP_BEGIN, OPTICS_DEEP_END)
}

/// `src` with every line that holds `mark` blanked, and every line from one that holds `begin` to one
/// that holds `end`, as [`without_period_walk`].
fn without_block(src: &str, mark: &str, begin: &str, end: &str) -> String {
    let mut inside = false;
    src.split_inclusive('\n')
        .map(|line| {
            let opens = line.contains(begin);
            let blank = inside || opens || line.contains(mark);
            inside = (inside || opens) && !line.contains(end);
            if !blank {
                return line.to_string();
            }
            let body = line.trim_end_matches(['\r', '\n']);
            format!("{}{}", " ".repeat(body.len()), &line[body.len()..])
        })
        .collect()
}

/// `src` with every line that holds `mark` blanked, as [`without_period_walk`].
pub(crate) fn without_marked(src: &str, mark: &str) -> String {
    src.split_inclusive('\n')
        .map(|line| {
            if !line.contains(mark) {
                return line.to_string();
            }
            let body = line.trim_end_matches(['\r', '\n']);
            format!("{}{}", " ".repeat(body.len()), &line[body.len()..])
        })
        .collect()
}

/// The fixed module's WGSL with the period's walk calls (coloring plan D3): the text of
/// [`walk_shader_module`], which a frame whose inside is colored by the period iterates with, its
/// pipelines built with `PERIOD_WALK` ([`iter_constants`]). [`renderer_wgsl`] is this with them
/// blanked. The mirrors' and lenses' calls blanked too ([`renderer_wgsl_optics`]).
pub fn renderer_wgsl_walk() -> &'static str {
    static SRC: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| without_optics(renderer_wgsl_optics()));
    SRC.as_str()
}

/// The whole file: the mirrors' and lenses' calls (design/optics.md §13) and the period's walk's (behind
/// `PERIOD_WALK`: a frame with elements compiles its code too, which beside the deep step's is little).
/// The text of [`optics_shader_module`], which a frame with an active element iterates with.
pub fn renderer_wgsl_optics() -> &'static str {
    static SRC: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        // The interior palette's place in the LUT buffer (B5) between the file and the table's
        // block, which stays last (`coloring_ids_tests`).
        format!(
            "{}\n// Where the interior palette starts in the LUT buffer (`LUT_SLOT`, coloring plan B5).\nconst LUT2_BASE: u32 = {}u;\n{}",
            include_str!("mandelbrot.wgsl"),
            LUT_SLOT,
            fractadyne_core::coloring::wgsl_ids()
        )
    });
    SRC.as_str()
}

/// The mirrors' module without their deep step ([`without_optics_deep`]): the hop alone, the text of
/// [`hop_shader_module`], which a DIRECT frame with an active element iterates with ([`MassTerm::HOP`]).
/// Its perturbation loops leave the elements out, and no frame that runs them builds from it.
pub fn renderer_wgsl_hop() -> &'static str {
    static SRC: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| without_optics_deep(renderer_wgsl_optics()));
    SRC.as_str()
}

/// [`renderer_wgsl`], or with the period's walk ([`renderer_wgsl_walk`]) for `walk`, or with the mirrors and
/// lenses ([`renderer_wgsl_optics`], or [`renderer_wgsl_hop`]) for the masses' term `masses`.
pub(crate) fn renderer_wgsl_for(walk: bool, masses: MassTerm) -> &'static str {
    if masses.hop() {
        renderer_wgsl_hop()
    } else if masses.optics() {
        renderer_wgsl_optics()
    } else if walk {
        renderer_wgsl_walk()
    } else {
        renderer_wgsl()
    }
}

/// [`shader_module`] with the period's walk ([`renderer_wgsl_walk`]): the module of a period frame's
/// iterate and chunk pipelines alone, made where the first of them is built.
pub(crate) fn walk_shader_module(device: &wgpu::Device) -> wgpu::ShaderModule {
    pipeline_compile::set_source(WALK_SOURCE);
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fractadyne.shader.period"),
        source: wgpu::ShaderSource::Wgsl(renderer_wgsl_walk().into()),
    })
}

/// [`shader_module`] with the mirrors and lenses ([`renderer_wgsl_optics`]): the module of a frame with an
/// active element's iterate and chunk pipelines alone.
pub(crate) fn optics_shader_module(device: &wgpu::Device) -> wgpu::ShaderModule {
    pipeline_compile::set_source(OPTICS_SOURCE);
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fractadyne.shader.optics"),
        source: wgpu::ShaderSource::Wgsl(renderer_wgsl_optics().into()),
    })
}

/// [`shader_module`] with the mirrors' and lenses' hop alone ([`renderer_wgsl_hop`]): a direct frame with an
/// active element's.
pub(crate) fn hop_shader_module(device: &wgpu::Device) -> wgpu::ShaderModule {
    pipeline_compile::set_source(HOP_SOURCE);
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fractadyne.shader.hop"),
        source: wgpu::ShaderSource::Wgsl(renderer_wgsl_hop().into()),
    })
}

/// The mirrors' module, or the hop's, for the masses' term `masses` (one that has elements).
pub(crate) fn optics_module_for(device: &wgpu::Device, masses: MassTerm) -> wgpu::ShaderModule {
    if masses.hop() {
        hop_shader_module(device)
    } else {
        optics_shader_module(device)
    }
}

/// [`shader_module`], or a custom formula's generated module ([`custom::build`]) when given. The
/// generated module keeps every entry point but the perturbation paths, so the color and resolve
/// pipelines build from it unchanged.
pub(crate) fn shader_module_for(
    device: &wgpu::Device,
    custom: Option<&custom::CustomShader>,
) -> wgpu::ShaderModule {
    match custom {
        None => shader_module(device),
        Some(c) => {
            pipeline_compile::set_source(c.key);
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("fractadyne.custom"),
                source: wgpu::ShaderSource::Wgsl((*c.source).into()),
            })
        }
    }
}
