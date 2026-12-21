//! The iterate pipeline sets and their slots: a custom formula's pipelines, the built-in iterate sources, the mass term, the trap-shape, trap-walk and masses-chunk pipelines, and the warmers and `prepare_*_now` that build them ahead of use.

use super::*;

/// A custom formula's iterate pipelines, from its generated module (`custom::build`) and the fixed
/// layouts: the `fs_iterate` pair (full-screen and split-tile), the resumable chunk pass with its
/// resolve, and — for a perturbable formula — the four-target mode-2 (floatexp) pair (each `None`
/// where the device lacks the state targets, as for the built-ins).
pub(crate) struct CustomPipelines {
    pub(crate) key: u64,
    iter: wgpu::RenderPipeline,
    iter_split: wgpu::RenderPipeline,
    /// The module and layout the pair above came from, and the pair for each trap tier above the base
    /// ([`TrapTier`]), built when a frame first draws one of its shapes.
    module: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    /// The pairs above the base: the tiers above it, then every tier with the orbit's shape
    /// ([`Self::iter_pair`]).
    extra: [std::sync::OnceLock<(wgpu::RenderPipeline, wgpu::RenderPipeline)>; 2 * TIERS - 1],
    pub(crate) chunk: Option<(wgpu::RenderPipeline, wgpu::RenderPipeline)>,
    pub(crate) chunk_fe: Option<(wgpu::RenderPipeline, wgpu::RenderPipeline)>,
}

/// What the live iterate pipelines are built from: the module, its halves where the device splits
/// them ([`iter_split`]) and the layout; and the walk's module and halves ([`walk_shader_module`]),
/// made when a pair with the period's walk is first built.
pub(crate) struct IterSrc {
    pub(crate) shader: wgpu::ShaderModule,
    pub(crate) split: Option<iter_split::SplitModules>,
    pub(crate) layout: wgpu::PipelineLayout,
    pub(crate) walk: std::sync::OnceLock<(wgpu::ShaderModule, Option<iter_split::SplitModules>)>,
    /// The mirrors' module and halves ([`optics_shader_module`]), made when a pair with an element is first
    /// built.
    pub(crate) optics: std::sync::OnceLock<(wgpu::ShaderModule, Option<iter_split::SplitModules>)>,
    /// The hop's ([`hop_shader_module`]), made when a direct pair with an element is first built.
    pub(crate) hop: std::sync::OnceLock<(wgpu::ShaderModule, Option<iter_split::SplitModules>)>,
}

impl IterSrc {
    /// The mirrors' module and halves, or the hop's for `masses` ([`MassTerm::hop`]), made the first time.
    fn optics_pair(
        &self,
        device: &wgpu::Device,
        masses: MassTerm,
    ) -> &(wgpu::ShaderModule, Option<iter_split::SplitModules>) {
        if masses.hop() {
            return self.hop.get_or_init(|| {
                (
                    hop_shader_module(device),
                    iter_split::SplitModules::new(
                        device,
                        renderer_wgsl_hop(),
                        "fractadyne.shader.hop",
                    ),
                )
            });
        }
        self.optics.get_or_init(|| {
            (
                optics_shader_module(device),
                iter_split::SplitModules::new(
                    device,
                    renderer_wgsl_optics(),
                    "fractadyne.shader.optics",
                ),
            )
        })
    }

    /// The module a chunk pass with the masses' term `masses` builds from: the mirrors' or the hop's with
    /// an element.
    pub(crate) fn chunk_module(&self, device: &wgpu::Device, masses: MassTerm) -> &wgpu::ShaderModule {
        if masses.optics() {
            pipeline_compile::set_source(masses.source());
            &self.optics_pair(device, masses).0
        } else {
            &self.shader
        }
    }

    /// `fs_iterate` full-screen and over a split refresh's tiles, with the trap shapes of `tier` and
    /// below compiled in, the period's walk with `walk`, the orbit's shape with `shape` and the
    /// masses' term with `masses`.
    pub(crate) fn build(
        &self,
        device: &wgpu::Device,
        tier: TrapTier,
        walk: bool,
        shape: bool,
        masses: impl Into<MassTerm>,
    ) -> (iter_split::ModePipelines, iter_split::ModePipelines) {
        let masses: MassTerm = masses.into();
        let c = iter_constants(false, tier, walk, shape, masses);
        let tag = format!(
            "{}{}{}{}",
            tier_tag(tier),
            if walk { ".period" } else { "" },
            if shape { ".shape" } else { "" },
            masses.tag()
        );
        let (shader, split) = if masses.optics() {
            let o = self.optics_pair(device, masses);
            (&o.0, o.1.as_ref())
        } else if walk {
            let w = self.walk.get_or_init(|| {
                (walk_shader_module(device), iter_split::SplitModules::new(device, renderer_wgsl_walk(), "fractadyne.shader.period"))
            });
            (&w.0, w.1.as_ref())
        } else {
            (&self.shader, self.split.as_ref())
        };
        // Each module's pipelines under its own source (`pipeline_compile`), whichever thread builds them.
        pipeline_compile::set_source(if masses.optics() {
            masses.source()
        } else if walk {
            WALK_SOURCE
        } else {
            0
        });
        let iter = iter_split::SplitModules::build(split, shader, |m, half| {
            fullscreen_pipeline_c(
                device, m, &self.layout, "fs_iterate", &[ITER_FORMAT, ITER_FORMAT],
                &format!("fractadyne.iter_pipeline{half}{tag}"), c,
            )
        });
        let split = iter_split::SplitModules::build(split, shader, |m, half| {
            raster_pipeline_c(
                device, m, &self.layout, "vs_split_tiles", "fs_iterate", &[ITER_FORMAT, ITER_FORMAT],
                &format!("fractadyne.iter_split_pipeline{half}{tag}"), c,
            )
        });
        (iter, split)
    }
}

/// The live iterate pair with a tier's trap shapes compiled in, once built.
pub(crate) type TrapShapePipelines = std::sync::OnceLock<(iter_split::ModePipelines, iter_split::ModePipelines)>;

/// A pipeline label's suffix for a trap tier: none for the base, as the labels always were.
fn tier_tag(tier: TrapTier) -> &'static str {
    match tier {
        TrapTier::Base => "",
        TrapTier::Extra => ".traps",
        TrapTier::Waves => ".waves",
        TrapTier::Drum => ".drum",
        TrapTier::Chladni => ".plate",
        TrapTier::Polygon => ".polygon",
        TrapTier::Outline => ".outline",
    }
}

/// How many trap tiers there are ([`TrapTier::ALL`]), the stride of the slots below.
pub(crate) const TIERS: usize = TrapTier::ALL.len();

/// Which of the masses' terms a pipeline compiles in ([`MandelbrotParams::mass_term`]): none, the
/// masses' (`MASSES`), theirs with the mirrors' and lenses' (`OPTICS`), or with the mirrors' and lenses'
/// hop alone (`HOP`). The mirrors' and lenses' deep step is long (design/optics.md §13): a frame with
/// masses alone keeps pipelines without it, and so does a direct frame with elements (§15), whose
/// iterate pipeline holds every precision mode but runs only the direct one: with the deep step in it,
/// its first compile took 75 s on the RTX 3080 against 8.4 s without.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MassTerm(u8);

impl MassTerm {
    pub const OFF: MassTerm = MassTerm(0);
    pub const MASSES: MassTerm = MassTerm(1);
    pub const OPTICS: MassTerm = MassTerm(2);
    pub const HOP: MassTerm = MassTerm(3);

    /// A frame's in precision mode `mode`: none without masses that move an orbit (or with a custom
    /// formula, which writes its own step); with an active element the mirrors' and lenses', their hop
    /// alone in direct mode (1), which never runs the deep step.
    pub fn of(
        masses: Option<&fractadyne_core::masses::Masses>,
        custom: bool,
        mode: u32,
    ) -> MassTerm {
        match masses.filter(|m| m.active() && !custom) {
            None => MassTerm::OFF,
            Some(m) if m.optics().active() && mode == 1 => MassTerm::HOP,
            Some(m) if m.optics().active() => MassTerm::OPTICS,
            Some(_) => MassTerm::MASSES,
        }
    }

    /// Whether it compiles any term in (`MASSES`).
    pub fn on(self) -> bool {
        self.0 != 0
    }

    /// Whether it compiles the mirrors and lenses in (`OPTICS`), the deep step or the hop alone.
    pub fn optics(self) -> bool {
        self.0 >= 2
    }

    /// Whether it is the mirrors' and lenses' hop alone ([`renderer_wgsl_hop`]): a direct frame's.
    pub fn hop(self) -> bool {
        self.0 == 3
    }

    pub(crate) fn index(self) -> usize {
        usize::from(self.0)
    }

    /// Its pipelines' label part.
    fn tag(self) -> &'static str {
        ["", ".masses", ".optics", ".hop"][self.index()]
    }

    /// What a log line says of it.
    fn with(self) -> &'static str {
        [
            "",
            " with the masses",
            " with the masses and the mirrors and lenses",
            " with the masses and the mirrors' and lenses' hop",
        ][self.index()]
    }

    /// The source key of its module's pipelines ([`pipeline_compile::set_source`]): the mirrors' or the
    /// hop's; 0 (the fixed module's) otherwise.
    pub(crate) fn source(self) -> u64 {
        match self.0 {
            2 => OPTICS_SOURCE,
            3 => HOP_SOURCE,
            _ => 0,
        }
    }
}

impl From<bool> for MassTerm {
    fn from(on: bool) -> MassTerm {
        MassTerm(u8::from(on))
    }
}

/// Where the live renderer keeps the pair of a tier, the period's walk, the orbit's shape and the
/// masses in `iter_tiers`: the tiers above the base without any first, lowest first (the Extra pair
/// at 0), then every tier with the walk, then every tier with the shape, then with both; then all of
/// those again with the masses, again with the mirrors and lenses and again with their hop alone
/// ([`MassTerm`]). Never the base
/// without any, which is the renderer's own pair.
pub(crate) fn iter_slot(tier: TrapTier, walk: bool, shape: bool, masses: impl Into<MassTerm>) -> usize {
    tier as usize
        + TIERS * usize::from(walk)
        + 2 * TIERS * usize::from(shape)
        + 4 * TIERS * masses.into().index()
        - 1
}

/// How many pairs `iter_tiers` holds ([`iter_slot`]'s largest, plus one).
pub(crate) const ITER_SLOTS: usize = 16 * TIERS - 1;

/// A live trap walk's chunk pipeline and its resolve, once built.
pub(crate) type TrapWalkPipelines = std::sync::OnceLock<(wgpu::RenderPipeline, wgpu::RenderPipeline)>;

/// The paint callback has said once that it refused a walk its passes could not carry.
pub(crate) static WALK_REFUSED_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Where the live renderer keeps a trap walk's pair in `trap_walk`: by tier, floatexp's after the rest,
/// then all of those again with each of the masses' terms ([`MassTerm`]).
pub(crate) fn trap_walk_slot(tier: TrapTier, fe: bool, masses: impl Into<MassTerm>) -> usize {
    tier as usize + TIERS * usize::from(fe) + 2 * TIERS * masses.into().index()
}

/// Build a live trap walk's pair: an export's trap windows' entry points and constants
/// (`fs_iterate_chunk_aux`, or `fs_iterate_chunk_fe` in floatexp, then `fs_resolve_aux`, with
/// `CHUNK_AUX` and the trap's tier, and the masses' term with `masses`), on the live renderer's own
/// four-target layout, which its state bind groups match.
pub(crate) fn build_trap_walk(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    tier: TrapTier,
    fe: bool,
    masses: impl Into<MassTerm>,
    on: &str,
) -> (wgpu::RenderPipeline, wgpu::RenderPipeline) {
    let masses: MassTerm = masses.into();
    let t = std::time::Instant::now();
    pipeline_compile::set_source(0);
    let c = chunk_constants(false, tier, true, false, masses);
    let tag = format!(
        "{}{}{}",
        if fe { ".fe" } else { "" },
        tier_tag(tier),
        masses.tag()
    );
    let chunk = fullscreen_pipeline_c(
        device,
        shader,
        layout,
        if fe {
            "fs_iterate_chunk_fe"
        } else {
            "fs_iterate_chunk_aux"
        },
        &[ITER_FORMAT; 4],
        &format!("fractadyne.trap_walk_chunk{tag}"),
        c,
    );
    let resolve = fullscreen_pipeline_c(
        device,
        shader,
        layout,
        "fs_resolve_aux",
        &[ITER_FORMAT, ITER_FORMAT],
        &format!("fractadyne.trap_walk_resolve{tag}"),
        c,
    );
    eprintln!(
        "[fd-gpu] the live trap walk's {tier:?}{}{} pipelines built on {on} in {:.0} ms",
        if fe { " floatexp" } else { "" },
        masses.with(),
        t.elapsed().as_secs_f64() * 1000.0
    );
    (chunk, resolve)
}

/// Have a live trap walk's pair for `tier` (floatexp's with `fe`, the masses' term with `masses`)
/// ready before a frame that walks one reaches the paint callback, as [`prepare_trap_shapes_now`] does
/// for the iterate pairs. `true` when it was not ready and the caller's thread waited.
pub fn prepare_trap_walk_now(
    render_state: &egui_wgpu::RenderState,
    tier: TrapTier,
    fe: bool,
    masses: MassTerm,
) -> bool {
    let (src, layout, pair) = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else {
            return false;
        };
        let Some(layout) = r.chunk_layout4.clone() else {
            return false;
        };
        let pair = &r.trap_walk[trap_walk_slot(tier, fe, masses)];
        if pair.get().is_some() {
            return false;
        }
        (r.iter_src.clone(), layout, pair.clone())
    };
    pair.get_or_init(|| {
        build_trap_walk(
            &render_state.device,
            src.chunk_module(&render_state.device, masses),
            &layout,
            tier,
            fe,
            masses,
            "the UI thread",
        )
    });
    true
}

/// Build the masses' chunk pass for a live walk without a trap (design/masses.md §14):
/// `fs_iterate_chunk` (direct and df32, three state targets) or `fs_iterate_chunk_fe` (floatexp, four)
/// with their term (`MASSES`), on the live renderer's own layout for that many targets, and say how
/// long it took and where. Its resolve is the plain one ([`Renderer::resolve_pipeline`],
/// `resolve_fe_pipeline`), as an export's is: the resolve has no step.
pub(crate) fn build_masses_chunk(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    fe: bool,
    masses: MassTerm,
    on: &str,
) -> wgpu::RenderPipeline {
    let t = std::time::Instant::now();
    pipeline_compile::set_source(0);
    let targets = if fe { 4 } else { 3 };
    let chunk = fullscreen_pipeline_c(
        device,
        shader,
        layout,
        if fe {
            "fs_iterate_chunk_fe"
        } else {
            "fs_iterate_chunk"
        },
        &[ITER_FORMAT; 4][..targets],
        &format!(
            "fractadyne.chunk{}_pipeline{}",
            if fe { "_fe" } else { "" },
            masses.tag()
        ),
        chunk_constants(false, TrapTier::Base, false, false, masses),
    );
    eprintln!(
        "[fd-gpu] the live walk's{} chunk pipeline{} built on {on} in {:.0} ms",
        if fe { " floatexp" } else { "" },
        masses.with(),
        t.elapsed().as_secs_f64() * 1000.0
    );
    chunk
}

/// Have the masses' chunk pass for a live walk without a trap ready (floatexp's with `fe`) before a
/// frame that walks one reaches the paint callback ([`build_masses_chunk`]). `true` when it was not
/// ready and the caller's thread waited; `false` too where the device has no state targets for it
/// (the frame is then clamped, as any walk there is).
pub fn prepare_masses_chunk_now(
    render_state: &egui_wgpu::RenderState,
    fe: bool,
    masses: MassTerm,
) -> bool {
    let (src, layout, chunk) = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else {
            return false;
        };
        let layout = if fe {
            r.chunk_layout4.clone()
        } else {
            r.chunk_layout3.clone()
        };
        let Some(layout) = layout else {
            return false;
        };
        let chunk = &r.masses_chunk[masses_chunk_slot(fe, masses)];
        if chunk.get().is_some() {
            return false;
        }
        (r.iter_src.clone(), layout, chunk.clone())
    };
    chunk.get_or_init(|| {
        build_masses_chunk(
            &render_state.device,
            src.chunk_module(&render_state.device, masses),
            &layout,
            fe,
            masses,
            "the UI thread",
        )
    });
    true
}

/// Where the live renderer keeps the masses' chunk pass (`masses_chunk`): floatexp's after the other,
/// both again with the mirrors and lenses, and again with their hop alone.
pub(crate) fn masses_chunk_slot(fe: bool, masses: MassTerm) -> usize {
    usize::from(fe) + 2 * masses.index().saturating_sub(1)
}

/// Build the live iterate pair with a tier's trap shapes compiled in, the period's walk with `walk`,
/// the orbit's shape with `shape` and the masses' term with `masses`, and say how long it took and
/// where.
pub(crate) fn build_trap_shapes(
    device: &wgpu::Device,
    src: &IterSrc,
    on: &str,
    tier: TrapTier,
    walk: bool,
    shape: bool,
    masses: impl Into<MassTerm>,
) -> (iter_split::ModePipelines, iter_split::ModePipelines) {
    let masses: MassTerm = masses.into();
    let t = std::time::Instant::now();
    let p = src.build(device, tier, walk, shape, masses);
    let what = match tier {
        TrapTier::Base => "the base",
        TrapTier::Waves => "the trap waves'",
        TrapTier::Drum => "the drum's",
        TrapTier::Chladni => "the square plate's",
        TrapTier::Polygon => "the vibrating polygon's",
        TrapTier::Outline => "the trap outline's",
        TrapTier::Extra => "the trap shapes'",
    };
    let with = match (walk, shape) {
        (true, true) => " with the period's walk and the orbit's shape",
        (true, false) => " with the period's walk",
        (false, true) => " with the orbit's shape",
        (false, false) => "",
    };
    let masses = [
        "",
        " and the masses",
        " and the masses and the mirrors and lenses",
        " and the masses and the mirrors' and lenses' hop",
    ][masses.index()];
    eprintln!("[fd-gpu] {what} iterate pipelines{with}{masses} built on {on} in {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    p
}

/// Build the live renderer's pipelines for the trap shapes of F4 part 3 on a worker, so the first
/// frame that draws one finds them ready. Compiled only into the frames that use them (their
/// presence cost the others 2-3%), they are a second pair of the biggest pipelines, and cold, the
/// driver's cache empty after an update, that is seconds: 8.4 s on the RTX 3080 (2026-11-24), a
/// frozen window and a frame the stall guards read as a GPU pass. A frame that needs them sooner
/// waits for this worker ([`prepare_trap_shapes_now`]). Not on OpenGL: a worker holding the context
/// that long panics the thread waiting for it (see [`compile_custom_async`]); there the app builds
/// them when a frame first needs them.
pub fn warm_trap_shapes(render_state: &egui_wgpu::RenderState) {
    if render_state.adapter.get_info().backend == wgpu::Backend::Gl {
        return;
    }
    let (src, extra, waves, drum, plate, polygon, outline, period, shape, walks) = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else { return };
        let tier = |t, w, s| r.iter_tiers[iter_slot(t, w, s, false)].clone();
        (
            r.iter_src.clone(),
            tier(TrapTier::Extra, false, false),
            tier(TrapTier::Waves, false, false),
            tier(TrapTier::Drum, false, false),
            tier(TrapTier::Chladni, false, false),
            tier(TrapTier::Polygon, false, false),
            tier(TrapTier::Outline, false, false),
            tier(TrapTier::Base, true, false),
            tier(TrapTier::Base, false, true),
            r.chunk_layout4.clone().map(|l| (l, r.trap_walk.clone())),
        )
    };
    let device = render_state.device.clone();
    // The Extra pair first, then the waves' (the sinc, the square wave, an overlaid sine wave): left
    // to its first use, the waves' cold build stalled the RX 6800 XT 3.5 s inside the method sheet's
    // Sinc cell, and the walk captured the sheet before a cell had calculated (PLUTO dev.11,
    // 2026-11-26). Built here it also warms the driver's cache the exports' own builds hit. Then the
    // outline's: left to a view's first outline, its cold build froze the window 27 s on the RTX 3070
    // (PLUTO dev.18, 2026-11-26). Warm, the three take milliseconds.
    // Then the pair with the period's walk (coloring plan D3), for a frame whose inside is colored by
    // the period: its first frame would otherwise build it in the paint callback.
    let _ = std::thread::Builder::new()
        .name("fd-trap-shapes".into())
        .spawn(move || {
            extra.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Extra, false, false, false)
            });
            waves.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Waves, false, false, false)
            });
            // The drum's and the vibrating polygon's (coloring plan §12), which the method sheet's
            // cells draw.
            drum.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Drum, false, false, false)
            });
            plate.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Chladni, false, false, false)
            });
            polygon.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Polygon, false, false, false)
            });
            outline.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Outline, false, false, false)
            });
            period.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Base, true, false, false)
            });
            // And the pair with the orbit's shape (F3), for the first frame colored by it.
            shape.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Base, false, true, false)
            });
            // Then the trap windows' chunk pipelines, which only exports build: left to the first trap
            // export, cold, the RTX 3070's method sheet waited 1-12 s a cell (2026-12-04).
            export::warm_trap_chunks(&device);
            // Then the live trap walks' (2026-12-08), the outline's tier alone (only a frame that
            // draws the outline walks: `MandelbrotParams::trap_walks`): the df32 and direct ones are the
            // exports' just built, on this renderer's layout; the floatexp ones are new to the driver.
            if let Some((layout, walks)) = walks {
                for fe in [false, true] {
                    walks[trap_walk_slot(TrapTier::Outline, fe, false)].get_or_init(|| {
                        build_trap_walk(
                            &device,
                            &src.shader,
                            &layout,
                            TrapTier::Outline,
                            fe,
                            false,
                            "a worker",
                        )
                    });
                }
            }
        });
}

/// Build the live view's color pipeline with Binary decomposition and the rays compiled in
/// ([`angle_lines`]) on a worker after start-up, so the frame that first draws one finds it ready
/// rather than compiling it in the paint callback. Not on OpenGL, for the reason
/// [`warm_trap_shapes`] gives; there the frame that first needs it builds it.
pub fn warm_color_lines(render_state: &egui_wgpu::RenderState) {
    if render_state.adapter.get_info().backend == wgpu::Backend::Gl {
        return;
    }
    let pair = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else { return };
        r.color.clone()
    };
    let device = render_state.device.clone();
    let _ = std::thread::Builder::new().name("fd-color-lines".into()).spawn(move || {
        pair.get(&device, true, "a worker");
    });
}

/// Build the live renderer's pipelines for the trap outline (coloring plan F4, part 4) on a worker,
/// once, so the frame that first draws a view's outline finds them ready: the app calls this as the
/// shape Outline is picked (its SVG file dialog opens meanwhile) and whenever a view has an outline;
/// after the first call it only reads a flag. [`warm_trap_shapes`] builds them too, last, after the
/// start-up's other two pairs (seconds cold): this worker is for an outline sooner than that, built
/// beside that worker rather than behind it; whichever reaches them first builds them, once. Not on
/// OpenGL, for the reason there.
pub fn warm_trap_outline(render_state: &egui_wgpu::RenderState) {
    if render_state.adapter.get_info().backend == wgpu::Backend::Gl {
        return;
    }
    let (src, pair, walks) = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else { return };
        let pair = &r.iter_tiers[iter_slot(TrapTier::Outline, false, false, false)];
        if pair.get().is_some()
            || r.outline_warming
                .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        let walks = r.chunk_layout4.clone().map(|l| {
            (
                l,
                [false, true]
                    .map(|fe| r.trap_walk[trap_walk_slot(TrapTier::Outline, fe, false)].clone()),
            )
        });
        (r.iter_src.clone(), pair.clone(), walks)
    };
    let device = render_state.device.clone();
    let _ = std::thread::Builder::new()
        .name("fd-trap-outline".into())
        .spawn(move || {
            pair.get_or_init(|| {
                build_trap_shapes(&device, &src, "a worker", TrapTier::Outline, false, false, false)
            });
            // ...and the outline's live walks, which its first deep or many-iteration frame runs.
            if let Some((layout, walks)) = walks {
                for (fe, w) in [false, true].into_iter().zip(walks) {
                    w.get_or_init(|| {
                        build_trap_walk(
                            &device,
                            &src.shader,
                            &layout,
                            TrapTier::Outline,
                            fe,
                            false,
                            "a worker",
                        )
                    });
                }
            }
        });
}

/// Build the live renderer's deep pipelines with the mirrors and lenses (design/optics.md §15) on a worker,
/// once, while a frame with elements is shallow: its own pipelines carry their hop alone
/// ([`MassTerm::HOP`], seconds cold), but the first deep frame needs the deep step's (`MassTerm::OPTICS`:
/// the iterate pair for `tier`, `walk` and `shape`, and the walk's chunk passes in df32 and floatexp),
/// over two minutes cold on the RTX 3080, which the window would wait for on the UI thread. A frame that
/// needs them before this worker is done waits for it. After the first call this reads a flag. Not on
/// OpenGL, for the reason [`warm_trap_shapes`] gives.
pub fn warm_optics(render_state: &egui_wgpu::RenderState, tier: TrapTier, walk: bool, shape: bool) {
    if render_state.adapter.get_info().backend == wgpu::Backend::Gl {
        return;
    }
    let (src, pair, chunks) = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else {
            return;
        };
        if r.optics_warming
            .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        let pair = r.iter_tiers[iter_slot(tier, walk, shape, MassTerm::OPTICS)].clone();
        let chunks: Vec<_> = [false, true]
            .into_iter()
            .filter_map(|fe| {
                let layout = if fe {
                    r.chunk_layout4.clone()
                } else {
                    r.chunk_layout3.clone()
                }?;
                Some((
                    fe,
                    layout,
                    r.masses_chunk[masses_chunk_slot(fe, MassTerm::OPTICS)].clone(),
                ))
            })
            .collect();
        (r.iter_src.clone(), pair, chunks)
    };
    let device = render_state.device.clone();
    let _ = std::thread::Builder::new()
        .name("fd-optics".into())
        .spawn(move || {
            pair.get_or_init(|| {
                build_trap_shapes(
                    &device,
                    &src,
                    "a worker",
                    tier,
                    walk,
                    shape,
                    MassTerm::OPTICS,
                )
            });
            for (fe, layout, chunk) in chunks {
                chunk.get_or_init(|| {
                    build_masses_chunk(
                        &device,
                        src.chunk_module(&device, MassTerm::OPTICS),
                        &layout,
                        fe,
                        MassTerm::OPTICS,
                        "a worker",
                    )
                });
            }
        });
}

/// Have the live renderer's pipelines for the trap shapes of `tier`, the period's walk with `walk`
/// ([`MandelbrotParams::period_walk`]) and the orbit's shape with `shape`
/// ([`MandelbrotParams::shape_pipelines`]), ready before a frame that draws one reaches the paint
/// callback: waiting for [`warm_trap_shapes`]'s worker (its six tiers, the base's walk and the
/// base's shape), or building them here (OpenGL, the first time a frame draws one).
/// `true` when they were not ready and the caller's thread waited, so the app can leave the time out
/// of the frame's price, as for a custom formula ([`prepare_custom_now`]). The base tier without the
/// walk or the shape is always ready.
pub fn prepare_trap_shapes_now(
    render_state: &egui_wgpu::RenderState,
    tier: TrapTier,
    walk: bool,
    shape: bool,
    masses: MassTerm,
) -> bool {
    if tier == TrapTier::Base && !walk && !shape && !masses.on() {
        return false;
    }
    let (src, pair) = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else { return false };
        let pair = &r.iter_tiers[iter_slot(tier, walk, shape, masses)];
        if pair.get().is_some() {
            return false;
        }
        (r.iter_src.clone(), pair.clone())
    };
    pair.get_or_init(|| {
        build_trap_shapes(
            &render_state.device,
            &src,
            "the UI thread",
            tier,
            walk,
            shape,
            masses,
        )
    });
    true
}

impl CustomPipelines {
    /// The `fs_iterate` pair for a frame, with the trap shapes of its tier compiled in when it draws
    /// one above the base, and the orbit's shape with `shape` (built then, once).
    pub(crate) fn iter_pair(
        &self,
        device: &wgpu::Device,
        tier: TrapTier,
        shape: bool,
    ) -> (&wgpu::RenderPipeline, &wgpu::RenderPipeline) {
        if tier == TrapTier::Base && !shape {
            return (&self.iter, &self.iter_split);
        }
        // A custom formula has no period (`period_holo`): never the walk; and it writes its own step:
        // never the masses.
        let x = self.extra[tier as usize + TIERS * usize::from(shape) - 1].get_or_init(|| {
            let c = iter_constants(false, tier, false, shape, false);
            let tag = format!("{}{}", tier_tag(tier), if shape { ".shape" } else { "" });
            (
                fullscreen_pipeline_c(device, &self.module, &self.layout, "fs_iterate", &[ITER_FORMAT, ITER_FORMAT], &format!("fractadyne.custom.iter_pipeline{tag}"), c),
                raster_pipeline_c(
                    device, &self.module, &self.layout, "vs_split_tiles", "fs_iterate", &[ITER_FORMAT, ITER_FORMAT],
                    &format!("fractadyne.custom.iter_split_pipeline{tag}"), c,
                ),
            )
        });
        (&x.0, &x.1)
    }

    pub(crate) fn new(
        device: &wgpu::Device,
        iter_bgl: &wgpu::BindGroupLayout,
        state_bgl: &wgpu::BindGroupLayout,
        state_bgl4: &wgpu::BindGroupLayout,
        shader: &custom::CustomShader,
    ) -> Self {
        let module = shader_module_for(device, Some(shader));
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fractadyne.custom.iter_layout"),
            bind_group_layouts: &[iter_bgl],
            push_constant_ranges: &[],
        });
        let iter = fullscreen_pipeline(
            device, &module, &layout, "fs_iterate", &[ITER_FORMAT, ITER_FORMAT],
            "fractadyne.custom.iter_pipeline",
        );
        let iter_split = raster_pipeline(
            device, &module, &layout, "vs_split_tiles", "fs_iterate", &[ITER_FORMAT, ITER_FORMAT],
            "fractadyne.custom.iter_split_pipeline",
        );
        let chunk = (device.limits().max_color_attachment_bytes_per_sample >= 48).then(|| {
            let chunk_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("fractadyne.custom.chunk_layout"),
                bind_group_layouts: &[iter_bgl, state_bgl],
                push_constant_ranges: &[],
            });
            (
                fullscreen_pipeline(
                    device, &module, &chunk_layout, "fs_iterate_chunk",
                    &[ITER_FORMAT, ITER_FORMAT, ITER_FORMAT], "fractadyne.custom.chunk_pipeline",
                ),
                fullscreen_pipeline(
                    device, &module, &chunk_layout, "fs_resolve", &[ITER_FORMAT, ITER_FORMAT],
                    "fractadyne.custom.resolve_pipeline",
                ),
            )
        });
        // Mode 2 only ever runs a perturbable formula (the app's `render_mode`).
        let chunk_fe = (shader.perturbation.is_ok() && device.limits().max_color_attachment_bytes_per_sample >= 64)
            .then(|| {
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("fractadyne.custom.chunk_fe_layout"),
                    bind_group_layouts: &[iter_bgl, state_bgl4],
                    push_constant_ranges: &[],
                });
                (
                    fullscreen_pipeline(
                        device, &module, &layout, "fs_iterate_chunk_fe",
                        &[ITER_FORMAT, ITER_FORMAT, ITER_FORMAT, ITER_FORMAT], "fractadyne.custom.chunk_fe_pipeline",
                    ),
                    fullscreen_pipeline(
                        device, &module, &layout, "fs_resolve", &[ITER_FORMAT, ITER_FORMAT],
                        "fractadyne.custom.resolve_fe_pipeline",
                    ),
                )
            });
        CustomPipelines { key: shader.key, iter, iter_split, chunk, chunk_fe, module, layout, extra: Default::default() }
    }
}
