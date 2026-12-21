//! Per-render plumbing kept across exports: the chunk pipelines and their key, `ExportCache` and its base, and `warm_trap_chunks`.

use super::*;

/// Per-render plumbing for the chunked per-tile iterate: the resumable chunk pipeline, the
/// state->G-buffer resolve pipeline, and one max-tile-sized pair of ping-pong state texture sets
/// shared by every tile (chunk 0 of each tile initializes from scratch, so no cross-tile state
/// survives; passes are scissored to the tile's sample rect so out-of-tile texels neither burn
/// iterations nor pollute the per-tile event counters).
/// What a [`TileChunker`]'s pipelines are built from beside the device and the fixed shader: the key
/// an [`ExportCache`] keeps them by.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct ChunkKey {
    pub(crate) fe: bool,
    pub(crate) rn_bla: bool,
    pub(crate) aux: Option<fractadyne_core::coloring::TrapTier>,
    /// The period's walk (`PERIOD_WALK`), in a period frame's four-target passes alone.
    pub(crate) walk: bool,
    /// The masses' term (`MASSES`, design/masses.md step 4), with the mirrors and lenses' (`OPTICS`).
    pub(crate) masses: crate::MassTerm,
}

impl ChunkKey {
    /// A trap frame's running values ride in the fourth target in every mode (`CHUNK_AUX`).
    pub(crate) fn targets(self) -> usize {
        if self.fe || self.aux.is_some() {
            4
        } else {
            3
        }
    }
}

/// A [`TileChunker`]'s pipelines: they depend on neither the export's size nor its view.
#[derive(Clone)]
pub(crate) struct ChunkPipelines {
    pub(crate) chunk: wgpu::RenderPipeline,
    pub(crate) resolve: wgpu::RenderPipeline,
    pub(crate) state_bgl: wgpu::BindGroupLayout,
}

impl ChunkPipelines {
    pub(crate) fn build(device: &wgpu::Device, shader: &wgpu::ShaderModule, iter_bgl: &wgpu::BindGroupLayout, key: ChunkKey) -> Self {
        let targets = key.targets();
        let state_bgl = crate::state_bind_group_layout_n(device, targets as u32);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("export.tilechunk_layout"),
            bind_group_layouts: &[iter_bgl, &state_bgl],
            push_constant_ranges: &[],
        });
        let chunk_formats = [ITER_FORMAT; 4];
        let chunk = crate::fullscreen_pipeline_c(
            device,
            shader,
            &layout,
            match (key.fe, key.aux.is_some()) {
                (true, _) => "fs_iterate_chunk_fe",
                (false, true) => "fs_iterate_chunk_aux",
                (false, false) => "fs_iterate_chunk",
            },
            &chunk_formats[..targets],
            "export.tilechunk_pipeline",
            crate::chunk_constants(
                key.rn_bla,
                key.aux.unwrap_or_default(),
                key.aux.is_some(),
                key.walk,
                key.masses,
            ),
        );
        let resolve = fullscreen_pipeline(
            device, shader, &layout, if key.aux.is_some() { "fs_resolve_aux" } else { "fs_resolve" },
            &[ITER_FORMAT, ITER_FORMAT], "export.tilechunk_resolve",
        );
        Self { chunk, resolve, state_bgl }
    }
}

/// ⭐**AN EXPORT'S SHADER AND PIPELINES KEPT BETWEEN EXPORTS, BY WHOEVER OWNS THE DEVICE.** Every export builds its
/// pipelines again (`pipeline_compile`'s note), tens of ms each from a warm driver cache, and since trap
/// windows (`ExportRequest::trap_chunks`) a trap export builds a chunker's two besides: the method
/// sheet's trap cells went from ~40 to ~90 ms each on the RTX 3080 (2026-12-04), and on the first walk
/// of a new build on the RTX 3070, its driver's cache cold, to 1-12 s, so the sheet missed cells. A
/// thread that renders many exports on ONE device it opened (the method sheet's worker, the second
/// card's) keeps one of these beside that device and renders through [`render_export_cached`]: each
/// kind of chunker is built once. So are the fixed shader's module, its layouts, and the iterate and
/// color pipelines, which every export made again: ~40 ms of each export's setup on the RTX 3080, most
/// of a plain method sheet cell (2026-12-04). A floatexp chunker's packed tails' pipelines ([`Packer`])
/// are kept beside it: they were 25-60 ms of a deep sheet cell's.
///
/// ⛔One device only. A wgpu 24 device's id is unique only within its instance, and the app opens each
/// headless device on its own (`pipeline_compile`), so a cache cannot find its device by looking: it
/// is made with it, and refuses another it can tell apart ([`Self::serves`]). The fixed shader only: a
/// custom formula's export builds its own, as before.
pub struct ExportCache {
    device: wgpu::Device,
    chunkers: std::sync::Mutex<Vec<(ChunkKey, ChunkPipelines)>>,
    /// Chunkers built, and found built, through this cache.
    built: std::sync::atomic::AtomicU32,
    found: std::sync::atomic::AtomicU32,
    /// The fixed shader's module and layouts, made by the first export through this cache.
    base: std::sync::OnceLock<ExportBase>,
    /// The fixed shader's module with the period's walk (`crate::walk_shader_module`), made by the
    /// first export of a frame whose inside is colored by the period.
    walk_shader: std::sync::OnceLock<wgpu::ShaderModule>,
    /// The hop's module (`crate::hop_shader_module`), made by the first direct export with an element.
    hop_shader: std::sync::OnceLock<wgpu::ShaderModule>,
    /// The module with the mirrors and lenses (`crate::optics_shader_module`), made by the first export
    /// of a frame with an active element.
    optics_shader: std::sync::OnceLock<wgpu::ShaderModule>,
    /// The iterate pipelines by their constants (`iter_constants`: the u-space BLA, the trap tier and
    /// the period's walk).
    iters: std::sync::Mutex<Vec<(IterConsts, crate::iter_split::ModePipelines)>>,
    /// The color pipelines by their [`ColorKey`], the [`HOOKS_KEPT`] latest hooks'.
    colors: std::sync::Mutex<Vec<(ColorKey, wgpu::RenderPipeline)>>,
    /// Iterate and color pipelines built, and found built, through this cache.
    pipes_built: std::sync::atomic::AtomicU32,
    pipes_found: std::sync::atomic::AtomicU32,
    /// The packed tails' pipelines of the floatexp chunkers, by their constants (u-space BLA, trap
    /// tier), and those built and found built through this cache.
    packers: std::sync::Mutex<Vec<(PackKey, PackPipelines)>>,
    packs_built: std::sync::atomic::AtomicU32,
    packs_found: std::sync::atomic::AtomicU32,
}

/// What a floatexp chunker's packed tails' pipelines are built from beside the device, the fixed shader
/// and the chunker's state layout: the u-space BLA and the trap tier.
type PackKey = (bool, Option<fractadyne_core::coloring::TrapTier>);

/// A cached iterate pipeline's constants (`iter_constants`): the u-space BLA, the trap tier and the
/// period's walk.
type IterConsts = (
    bool,
    fractadyne_core::coloring::TrapTier,
    bool,
    bool,
    crate::MassTerm,
);

/// The color hooks whose pipelines an [`ExportCache`] keeps: a hook is the user's own text, any number
/// of them in a session.
const HOOKS_KEPT: usize = 8;

/// A cached color pipeline's identity: its hook's text (`None`: the fixed one), and whether Binary
/// decomposition and the rays are compiled in (`crate::angle_lines`).
type ColorKey = (Option<String>, bool);

/// What every export makes before its pipelines from the device and its shader alone: the module, and
/// the iterate and color passes' layouts. An [`ExportCache`] keeps the fixed shader's.
#[derive(Clone)]
pub(crate) struct ExportBase {
    pub(crate) shader: wgpu::ShaderModule,
    pub(crate) iter_bgl: wgpu::BindGroupLayout,
    pub(crate) color_bgl: wgpu::BindGroupLayout,
    pub(crate) iter_layout: wgpu::PipelineLayout,
    pub(crate) color_layout: wgpu::PipelineLayout,
}

impl ExportBase {
    /// The fixed shader's, or a custom formula's when given.
    pub(crate) fn new(device: &wgpu::Device, custom: Option<&crate::custom::CustomShader>) -> Self {
        let shader = crate::shader_module_for(device, custom);
        let iter_bgl = iter_bind_group_layout(device);
        let color_bgl = color_bind_group_layout(device);
        let iter_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("export.iter_layout"),
            bind_group_layouts: &[&iter_bgl],
            push_constant_ranges: &[],
        });
        let color_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("export.color_layout"),
            bind_group_layouts: &[&color_bgl],
            push_constant_ranges: &[],
        });
        Self { shader, iter_bgl, color_bgl, iter_layout, color_layout }
    }
}

/// The value of `key` in `list`, made by `build` the first time, and whether it was found; counted in
/// `counts` (built, found).
fn kept_or_built<K: PartialEq, V: Clone>(
    list: &std::sync::Mutex<Vec<(K, V)>>,
    key: K,
    build: impl FnOnce() -> V,
    counts: (&std::sync::atomic::AtomicU32, &std::sync::atomic::AtomicU32),
) -> (V, bool) {
    use std::sync::atomic::Ordering::Relaxed;
    let mut kept = list.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, v)) = kept.iter().find(|(k, _)| *k == key) {
        counts.1.fetch_add(1, Relaxed);
        return (v.clone(), true);
    }
    let v = build();
    kept.push((key, v.clone()));
    counts.0.fetch_add(1, Relaxed);
    (v, false)
}

impl ExportCache {
    /// A cache for the exports on `device`, and on no other.
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            device: device.clone(),
            chunkers: std::sync::Mutex::new(Vec::new()),
            built: std::sync::atomic::AtomicU32::new(0),
            found: std::sync::atomic::AtomicU32::new(0),
            base: std::sync::OnceLock::new(),
            walk_shader: std::sync::OnceLock::new(),
            optics_shader: std::sync::OnceLock::new(),
            hop_shader: std::sync::OnceLock::new(),
            iters: std::sync::Mutex::new(Vec::new()),
            colors: std::sync::Mutex::new(Vec::new()),
            pipes_built: std::sync::atomic::AtomicU32::new(0),
            pipes_found: std::sync::atomic::AtomicU32::new(0),
            packers: std::sync::Mutex::new(Vec::new()),
            packs_built: std::sync::atomic::AtomicU32::new(0),
            packs_found: std::sync::atomic::AtomicU32::new(0),
        }
    }

    /// May it serve an export on `device`?
    pub(crate) fn serves(&self, device: &wgpu::Device) -> bool {
        self.device == *device
    }

    /// The module with the period's walk ([`crate::walk_shader_module`]), made the first time.
    pub(crate) fn walk_shader(&self) -> wgpu::ShaderModule {
        // As making the module says: the pipelines built next are the walk's.
        crate::pipeline_compile::set_source(crate::WALK_SOURCE);
        self.walk_shader.get_or_init(|| crate::walk_shader_module(&self.device)).clone()
    }

    /// The module with the mirrors and lenses ([`crate::optics_shader_module`]), or the hop's for
    /// `masses` ([`crate::MassTerm::hop`]), made the first time.
    pub(crate) fn optics_shader(&self, masses: crate::MassTerm) -> wgpu::ShaderModule {
        crate::pipeline_compile::set_source(masses.source());
        let cell = if masses.hop() {
            &self.hop_shader
        } else {
            &self.optics_shader
        };
        cell.get_or_init(|| crate::optics_module_for(&self.device, masses))
            .clone()
    }

    /// The chunker pipelines of `key`, built by `build` the first time; and whether they were found.
    pub(crate) fn chunker(&self, key: ChunkKey, build: impl FnOnce() -> ChunkPipelines) -> (ChunkPipelines, bool) {
        kept_or_built(&self.chunkers, key, build, (&self.built, &self.found))
    }

    /// The packed tails' pipelines of a floatexp chunker with the constants `key` (u-space BLA, trap
    /// tier), built by `build` the first time; and whether they were found.
    pub(crate) fn packer(
        &self,
        key: PackKey,
        build: impl FnOnce() -> PackPipelines,
    ) -> (PackPipelines, bool) {
        kept_or_built(&self.packers, key, build, (&self.packs_built, &self.packs_found))
    }

    /// The fixed shader's module and layouts, made the first time.
    pub(crate) fn base(&self) -> ExportBase {
        // As making the module says (`shader_module`): the pipelines built next are the fixed shader's.
        crate::pipeline_compile::set_source(0);
        self.base.get_or_init(|| ExportBase::new(&self.device, None)).clone()
    }

    /// The iterate pipelines of the constants `rn_bla`, `tier`, `walk`, `shape` and `masses`
    /// (`iter_constants`), built by `build` the first time.
    pub(crate) fn iter(
        &self,
        rn_bla: bool,
        tier: fractadyne_core::coloring::TrapTier,
        walk: bool,
        shape: bool,
        masses: crate::MassTerm,
        build: impl FnOnce() -> crate::iter_split::ModePipelines,
    ) -> crate::iter_split::ModePipelines {
        kept_or_built(
            &self.iters,
            (rn_bla, tier, walk, shape, masses),
            build,
            (&self.pipes_built, &self.pipes_found),
        )
        .0
    }

    /// The color pipeline of `hook` (`None`: the fixed one), with Binary decomposition and the rays
    /// compiled in or not (`lines`, `crate::angle_lines`), built by `build` the first time. A new hook
    /// past the [`HOOKS_KEPT`] latest takes the place of the oldest, both of its pipelines.
    pub(crate) fn color(
        &self,
        hook: Option<&crate::color_hook::ColorHook>,
        lines: bool,
        build: impl FnOnce() -> wgpu::RenderPipeline,
    ) -> wgpu::RenderPipeline {
        let key = (hook.map(|h| h.text.clone()), lines);
        if let Some(text) = key.0.as_ref() {
            let mut kept = self.colors.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut hooks: Vec<&String> = Vec::new();
            for ((k, _), _) in kept.iter() {
                if let Some(k) = k.as_ref().filter(|k| !hooks.contains(k)) {
                    hooks.push(k);
                }
            }
            if !hooks.contains(&text) && hooks.len() >= HOOKS_KEPT {
                let oldest = hooks[0].clone();
                kept.retain(|((k, _), _)| k.as_ref() != Some(&oldest));
            }
        }
        kept_or_built(&self.colors, key, build, (&self.pipes_built, &self.pipes_found)).0
    }

    /// `(built, found)`: the chunkers built through this cache, and those it found built.
    pub fn counts(&self) -> (u32, u32) {
        use std::sync::atomic::Ordering::Relaxed;
        (self.built.load(Relaxed), self.found.load(Relaxed))
    }

    /// `(built, found)`: the iterate and color pipelines built through this cache, and those it found
    /// built.
    pub fn pipeline_counts(&self) -> (u32, u32) {
        use std::sync::atomic::Ordering::Relaxed;
        (self.pipes_built.load(Relaxed), self.pipes_found.load(Relaxed))
    }

    /// `(built, found)`: the packed tails' pipelines built through this cache, and those it found built.
    pub fn packer_counts(&self) -> (u32, u32) {
        use std::sync::atomic::Ordering::Relaxed;
        (self.packs_built.load(Relaxed), self.packs_found.load(Relaxed))
    }
}

/// Build the trap windows' chunk pipelines of every trap tier once on `device`, so the driver's cache
/// holds them before an export needs them: the start-up worker that builds the live trap pipelines
/// (`warm_trap_shapes`) does it after those. Cold, the driver's cache empty after an update, a build is
/// seconds; left to the first trap export, the RTX 3070's method sheet waited 1-12 s a cell on the
/// first walk of a new build (2026-12-04). Direct and df32 frames' (`fs_iterate_chunk_aux`), without the
/// u-space BLA: the sheet's, and most exports'. Then a period frame's (`ExportRequest::period_chunks`),
/// with the period's walk, without a trap shape.
pub fn warm_trap_chunks(device: &wgpu::Device) {
    use fractadyne_core::coloring::TrapTier;
    let shader = shader_module(device);
    let walk_shader = crate::walk_shader_module(device);
    let iter_bgl = iter_bind_group_layout(device);
    let kinds = [
        (TrapTier::Base, false),
        (TrapTier::Extra, false),
        (TrapTier::Waves, false),
        (TrapTier::Drum, false),
        (TrapTier::Chladni, false),
        (TrapTier::Polygon, false),
        (TrapTier::Outline, false),
        (TrapTier::Base, true),
    ];
    for (tier, walk) in kinds {
        let t = std::time::Instant::now();
        crate::pipeline_compile::set_source(if walk { crate::WALK_SOURCE } else { 0 });
        let m = if walk { &walk_shader } else { &shader };
        let _ = ChunkPipelines::build(
            device,
            m,
            &iter_bgl,
            ChunkKey {
                fe: false,
                rn_bla: false,
                aux: Some(tier),
                walk,
                masses: crate::MassTerm::OFF,
            },
        );
        let with = if walk { " (the period's walk)" } else { "" };
        eprintln!("[fd-gpu] the trap windows' {tier:?}{with} chunk pipelines built on a worker in {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
}
