//! GPU rendering for Fractadyne.
//!
//! Two-pass perturbation: an *iteration pass* renders the smooth escape value per
//! pixel as a δz perturbation of a **reference orbit** (computed on the CPU at
//! arbitrary precision by the app and handed in here), into an offscreen `R32Float`
//! texture; a *coloring pass* samples it and applies the palette (with SSAA).
//!
//! This crate stays pure f32/df64 — all high-precision work happens in the app/core.
//! The reference orbit arrives as an `Arc<Vec<[f32;4]>>` and is uploaded only when
//! its `orbit_id` changes (the app caches it across frames).

use egui_wgpu::wgpu;
use egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};
use std::sync::Arc;
// Which trap shapes a pipeline compiles in (`iter_constants`, `trap_tier`).
pub use fractadyne_core::coloring::TrapTier;

mod assemble;
pub use assemble::*;
mod export;
pub use export::*;
/// The live renderer on a second device (design/multi-gpu-live.md L3).
mod twin;
pub use twin::*;
#[path = "harness/timing.rs"]
pub mod timing;
/// The self-test's cap on one pass's estimated cost, for a card too slow for its renders.
#[path = "harness/dispatch_guard.rs"]
pub mod dispatch_guard;
/// `--gl-link-probe`: the renderer's first pipeline from a given WGSL source (a driver crash hunt).
#[path = "harness/link_probe.rs"]
pub mod link_probe;
/// Each offscreen pass's GPU time as it is measured, for a live instrument on the rendering thread.
pub mod pass_sink;
/// Custom formulas: WGSL generated from the formula IR and spliced into the fixed shader.
pub mod custom;
// A custom coloring hook: the user's WGSL coloring, spliced into the coloring pass (coloring plan B10).
pub mod color_hook;
/// Life-like automata: the tile stepper, the app's first compute pipeline (design/automata.md).
pub mod life;
/// L-systems: the segment pass (design/lsystems.md).
pub mod lsystem;
/// What compiling pipelines costs, for the app's watchdog and the self-test.
pub mod pipeline_compile;
/// The exponential-map strip module (`--render-expmap`).
mod strip;
/// Whether a device's shader compiler fuses `two_prod`'s product (TODO PR-C2): asked once per device.
mod fusion;
/// The iterate pipelines split by precision mode, for a compiler that cannot take them whole (OpenGL).
pub mod iter_split;
/// The palette browser's thumbnails: the view recolored through every palette.
pub mod atlas;
pub use fusion::{detect_product_fusion, product_barrier, FusionVerdict};

mod iter_uniform;
pub use iter_uniform::*;

mod color_uniform;
pub use color_uniform::*;

/// When the iteration pass must re-run.
///
/// NOTE for anyone adding a field: the app's tiled settle (see `MandelbrotParams::tile`) re-renders
/// SCISSORED tiles under an app-side key that must change whenever this key changes — a key change
/// the app misses re-renders only the current tile rect and splices new-output data into an
/// old-output frame. If the new field changes the iterate's OUTPUT, mirror it in the app's
/// `settings_hash` (fractadyne-app/src/render.rs, build_params).
#[derive(Clone, Copy, PartialEq)]
struct IterKey {
    ref_offset: RefOffset,
    center: [f32; 4],
    julia_c: [f32; 4],
    span_mantissa: fractadyne_core::SpanMantissa,
    max_iter: u32,
    size: [u32; 2],
    orbit_id: u64,
    mode: u32,
    formula: u32,
    /// The custom formula's picture key, its parameters' values included (0 for a built-in): every
    /// custom formula is `formula` 1000.
    custom: u64,
    julia: u32,
    delta_exp: i32,
    /// What the iteration accumulates (`iter_stats`), not the method on screen: two methods with
    /// the same statistics (Smooth and Distance, none) recolor without re-iterating. The stripe
    /// and trap parameters below count only while their statistic is accumulated (0 otherwise).
    orbit_stats: u32,
    stripe_freq: f32,
    /// Stripe's tail window (`aux_on_word` bits 1 and up): it changes what the iteration
    /// accumulates, so a toggled tail must re-iterate. ⛔Missing until 2026-11-08: turning on
    /// "Tail only" over a settled view left the frame exactly as it was (`--uitest`
    /// stripe-tail-redraws).
    stripe_tail: bool,
    stripe_tail_len: u32,
    /// The orbit's shape's kind (coloring plan F3, `ShapeKind::gpu_id`) while it is accumulated, 0
    /// otherwise: a kind is another sum, so a switch re-iterates. The tail above is its too then.
    shape_kind: u32,
    trap_type: u32,
    /// The trap's placement (F4, `TrapPlace::bits`): moving the trap re-iterates, while the trap
    /// is accumulated (zeros otherwise), its standing-wave settings as its shape reads them.
    trap_place: [u32; 11],
    /// The inside's own trap, while the trap is accumulated.
    trap_in: Option<(u32, [u32; 11])>,
    /// The trap outline's key (F4 part 4), while the trap is accumulated: a new drawing re-iterates.
    outline: u64,
    /// The trap's tail (F4 part 5), while the trap is accumulated.
    trap_tail: u32,
    sa_skip: u32,
    bla_on: u32,
    /// Sub-pixel jitter (progressive SSAA): a changed jitter is a new sample and must re-iterate,
    /// so it participates in the key even though it only shifts `px_offset`.
    jitter: [f32; 2],
    /// The view's rotation's bits: a turn alone re-iterates.
    rotation: u64,
    /// The basins' rows (D4), as bits: another cycle or none re-iterates.
    basin: [[u32; 4]; 2],
    /// The period's walk after a repeat (D3): on or off re-iterates (an inside pixel's aux lanes
    /// carry the period or not).
    walk: bool,
    /// A Life frame's display key (`LifeRenderer::update`): the cells, the mapping, the texture.
    /// 0 for every escape-time frame.
    life: u64,
    /// An L-system frame's display key (`LSystemRenderer::update`). 0 for every other frame.
    lsystem: u64,
    /// The masses' key ([`fractadyne_core::masses::Masses::key`]): 0 without masses that move an
    /// orbit; any setting changed re-iterates.
    masses: u64,
}

#[cfg(test)]
#[path = "../tests/unit/iter_key_tests.rs"]
mod iter_key_tests;
#[cfg(test)]
#[path = "../tests/unit/de_gate_tests.rs"]
mod de_gate_tests;
#[cfg(test)]
#[path = "../tests/unit/wgsl_portability_tests.rs"]
mod wgsl_portability_tests;
#[cfg(test)]
#[path = "../tests/unit/masses_rows_tests.rs"]
mod masses_rows_tests;
#[cfg(test)]
#[path = "../tests/unit/band_pos_tests.rs"]
mod band_pos_tests;
#[cfg(test)]
#[path = "../tests/unit/coloring_ids_tests.rs"]
mod coloring_ids_tests;
#[cfg(test)]
#[path = "../tests/unit/palette_aa_tests.rs"]
mod palette_aa_tests;

mod pass_timing;
pub use pass_timing::*;

/// Per-view GPU resources (one set per on-screen panel, keyed by `view_id`). Each
/// view owns its offscreen iteration texture, uniforms, orbit buffer, and caching
/// state so two panels (e.g. Mandelbrot + Julia) can render without clobbering.
struct ViewResources {
    /// GPU timing for the live iterate pass: a ring of [`TIMER_RING`] timers, of which
    /// [`MandelbrotParams::timer_slots`] may be armed; empty when the device lacks `TIMESTAMP_QUERY`.
    /// The first is THE iterate timer, armed whenever it is idle exactly as when it was the only
    /// one; the others time the passes it is too busy for, into their own sinks (`extra_ms`).
    timing: Vec<IterTiming>,
    /// A second timer for LIVE-REFRESH passes only ([`MandelbrotParams::live_timing`]).
    live_timing: Option<IterTiming>,
    /// The diagnostic pass clock, created on the first frame that asks for it
    /// ([`MandelbrotParams::pass_clock`]); `None` otherwise, or without `TIMESTAMP_QUERY`.
    pass_clock: Option<PassClock>,
    /// The tile rect rendered last (base px), alongside `last_iter_key`: a tiled settle re-renders
    /// when the RECT advances even though the key (view/orbit/size) is unchanged.
    last_tile: Option<[u32; 4]>,
    iter_uniform: wgpu::Buffer,
    color_uniform: wgpu::Buffer,
    iter_bg: wgpu::BindGroup,
    orbit_buf: wgpu::Buffer,
    /// Event-counter atomics (D3.3) — bound at iterate binding 2. The live path zeroes it
    /// before each FULL-frame iterate and reads the MAXITER slot back asynchronously
    /// (`counter_read`) to feed the app's adaptive iteration budget; export paths have their own.
    counters_buf: wgpu::Buffer,
    /// Async counters readback state (see [`CounterRead`]).
    counter_read: CounterRead,
    orbit_cap: u32,
    /// The baked palette LUT (color binding 3). Fixed capacity, rewritten each frame like the
    /// color uniform beside it — 16 KB a frame is nothing next to the iterate pass, and a
    /// dirty-flag would have to track the random-palette animator, the editor and every preset
    /// swap to save it.
    lut_buf: wgpu::Buffer,
    color_bg: wgpu::BindGroup,
    tex_view: wgpu::TextureView,
    aux_view: wgpu::TextureView,
    size: [u32; 2],
    /// Supersampling factor the current iteration texture was rendered at. Needed so a pan
    /// reprojection colors the frozen texture with the ss it was built with (not the live ss).
    last_ss: u32,
    /// The count base the texture's counts are stored at (coloring plan D2): what every pass colors
    /// it with, a held or reprojected frame included, whatever base the app asks for now
    /// ([`MandelbrotParams::count_base`]).
    last_count_base: u32,
    /// The coloring this view's frame was last drawn with: what the palette browser's
    /// thumbnails color the same iteration texture with (`atlas::render_palette_atlas`), so a
    /// thumbnail differs from the view only in its palette.
    last_cu: Option<ColorUniforms>,
    /// The coloring hook ([`color_hook`]) that frame was colored through, by its key, if any: the
    /// thumbnails color through it too.
    last_hook: Option<u64>,
    /// How many times a pass has written this view's iteration texture: what tells the palette
    /// browser its thumbnails are out of date (`atlas::view_writes`).
    writes: u64,
    /// The iteration texture holds a real render (set after the first iterate, cleared on resize).
    /// Reprojection needs this rather than `last_iter_key.is_some()`: the key is cleared whenever a
    /// new orbit is uploaded, but the texture still holds the last good frame — so a freeze can
    /// keep showing it instead of falling through and re-iterating a stale reference (black frame).
    rendered: bool,
    last_orbit_id: u64,
    /// [`ref_fold`] of the orbit this view last iterated, keyed by `(orbit_id, orbit_len,
    /// max_iter)`: a scan of the whole orbit, which a settle grid would otherwise repeat every tile.
    fold_cache: Option<((u64, u32, u32), [u32; 4])>,
    /// The BLA tree in `orbit_buf` (its `Arc` address; 0 = none) — see the upload in `prepare`.
    last_bla_ptr: usize,
    /// The critical orbit in `orbit_buf` (its `Arc` address; 0 = none), as `last_bla_ptr`.
    last_crit_ptr: usize,
    /// The outline last written, by key, and where (0: none).
    last_outline: (u64, usize),
    /// The two-mode round drums' radial tables last written, by key, and where (`drum_tables_key`).
    last_drum_tables: (u64, usize),
    last_iter_key: Option<IterKey>,
    /// Iteration-range tiling: ping-pong per-pixel state (z / dz / info ×2) + bind groups, created
    /// lazily on the first chunked frame and dropped when a normal frame renders (they are ~96
    /// bytes/px — significant VRAM, only held while a chunked progression is actually running).
    chunk_state: Option<ChunkState>,
    /// The chunk range rendered last — a chunked progression re-encodes when the RANGE advances
    /// even though the key (view/orbit/size) is unchanged (same idea as `last_tile`).
    last_chunk: Option<[u32; 2]>,
    /// The budget-climb probe nonce rendered last (see `MandelbrotParams::probe_nonce`).
    last_probe: u32,
    /// The split pass rendered last (see `MandelbrotParams::split`).
    last_split: [u32; 2],
    /// Present-gating hold: a snapshot of the iteration G-buffer (tex, aux) taken at compose
    /// start, plus the (size, ss) it was built at — the color pass samples it while a composite
    /// builds invisibly in the live buffer. Dropped when a normal (ungated) frame renders.
    hold: Option<HoldState>,
    /// Progressive on-settle supersampling accumulator (deep-zoom despeckle). `None` until the
    /// first accumulating frame; dropped when a non-accumulating frame renders.
    accum: Option<AccumState>,
    /// ⭐⭐**PROVENANCE OF THE PIXELS, not of the view.** The app's ghost guards all ask about the
    /// FRAME (`accum_fold_clean`: was it reprojected, held, pinned, mid-grid) and its identity
    /// check asks about the VIEWPORT (`⚠FOLD AT ANOTHER VIEW`). Neither asks where the pixels in
    /// the texture came from, and a frame can pass every one of those while rendering into a
    /// texture that still holds an earlier view's content — which is what a user sees as "a
    /// transparent overlay of another location" (field reports 2026-09-16 and 2026-09-17, the
    /// second with the viewport tripwire silent through 41 accumulation runs from 2^38 to 2^120).
    ///
    /// `content_stamp` is the view this texture's newest writes were made at; `content_foreign`
    /// says older pixels may still be under them. Together they answer the one question the other
    /// guards cannot: is every pixel here from the view we are about to average?
    content_stamp: Option<u64>,
    content_foreign: bool,
    /// ⭐W6: the view the texture's PIXELS wholly are, whatever is displayed from them — `None` when
    /// they are blank (cleared), or mixed (a tile over another view). Not `content_stamp`, which
    /// asks about the DISPLAYED frame against the current viewport (a reprojection makes that
    /// foreign while the pixels are untouched). A hold snapshot is taken of exactly these pixels and
    /// displayed under the app's transform from the view it believes they are (`hold_stamp`), so a
    /// snapshot is shown only when the two agree (`HoldState::stamp_ok`); the app reads it back
    /// (`pixels_stamp_out`) for the reuse-hold, which reprojects them directly (U20, U42).
    pixels_stamp: Option<u64>,
    /// ⭐⭐**THE COLORED PICTURE, KEPT while nothing it is made from changes** (2026-11-21). The
    /// color pass reads every supersample of the G-buffer for every output pixel: two panes at ss 4
    /// on a 5048-pixel-wide window are ~5 GB of reads a frame, and the orbit overlay's animation
    /// repaints ~90 times a second, so a finished, still view kept the card ~80% busy for as long as
    /// the overlay ran (the user's 2026-11-20 session, 21 minutes of it). A frame whose color inputs
    /// ([`color_inputs_sig`] with the bound textures and the pipeline) match the frame before's is
    /// colored ONCE into this texture and then only blitted; egui's overlay draws over either.
    /// `FRACTADYNE_NO_COLOR_KEEP` turns it off ([`MandelbrotParams::color_keep`]).
    color_keep: Option<ColorKeep>,
    /// The color inputs' signature last frame: a frame that repeats it may show the kept picture.
    color_sig_last: Option<u64>,
    /// This frame's `paint` blits `color_keep` (set by `prepare`).
    keep_shown: bool,
    /// The viewport the last `paint` drew into, physical pixels, `w << 32 | h` (0: none yet). The
    /// kept picture is made at exactly this size, so its blit is 1:1; at any other it is not shown.
    paint_px: std::sync::atomic::AtomicU64,
}

/// A view's kept colored picture (see `ViewResources::color_keep`).
struct ColorKeep {
    view: wgpu::TextureView,
    /// `view` bound for the present pipeline (binding 2).
    bg: wgpu::BindGroup,
    size: [u32; 2],
    /// The signature it was colored at; `None` until it has been.
    sig: Option<u64>,
}

/// What the live color pass makes its picture from, hashed, but for WHICH textures and pipeline it
/// binds (`prepare` adds those: wgpu hashes them by identity, so a resize, a seed, a hold snapshot
/// or an adopted frame, each of which binds new textures, changes the signature): the uniforms,
/// both palettes' entries (the LUT buffer is rewritten every frame from them), the number of passes
/// that have written the G-buffer, and the size the picture is drawn at. Two frames with the same
/// signature color every pixel the same, so the second may show the first's picture.
///
/// ⛔**Anything the color pass comes to read must join this**, or a kept picture goes stale: a
/// palette that changes on screen only when the view moves.
pub(crate) fn color_inputs_sig(
    cu: &ColorUniforms,
    lut: &[[f32; 4]],
    lut_smooth: bool,
    interior: &InteriorShade,
    writes: u64,
    size: [u32; 2],
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    h.write(bytemuck::bytes_of(cu));
    h.write(bytemuck::cast_slice(lut));
    lut_smooth.hash(&mut h);
    match interior.lut.as_deref() {
        Some(v) => {
            1u8.hash(&mut h);
            h.write(bytemuck::cast_slice(v.as_slice()));
        }
        None => 0u8.hash(&mut h),
    }
    interior.lut_smooth.hash(&mut h);
    writes.hash(&mut h);
    size.hash(&mut h);
    h.finish()
}

#[cfg(test)]
#[path = "../tests/unit/color_keep_tests.rs"]
mod color_keep_tests;

/// Snapshot bind group for present-gated composition (see `MandelbrotParams::hold_copy`).
/// The bind group owns the snapshot textures (wgpu keeps bound resources alive).
struct HoldState {
    bg: wgpu::BindGroup,
    size: [u32; 2],
    ss: u32,
    /// The snapshot's count base (its texture's `last_count_base` when it was taken).
    count_base: u32,
    /// The snapshot's pixels were wholly the view the app named for them (`hold_stamp`) when it was
    /// taken: the display gate serves nothing else.
    stamp_ok: bool,
}

/// Progressive on-settle supersampling accumulator (see `MandelbrotParams::accum_*`). While the
/// view is settled, each idle frame re-renders it jittered and folds the shaded color into a
/// running average, converging to the anti-aliased (de-speckled) image. `frame` holds this frame's
/// color (surface format, the `fs_color` target); `avg[0..2]` ping-pong the running average
/// (`ITER_FORMAT` for headroom); `latest` is the buffer holding the current average. Lazily built /
/// resized in `ensure_accum`, dropped when a non-accumulating frame renders.
struct AccumState {
    frame: wgpu::TextureView,
    /// A sample rendered on ANOTHER device (`MandelbrotParams::accum_external`): uploaded here,
    /// written into its own `frame`-format target, and folded like `frame`. Made on first use at
    /// the accumulator's size.
    ext: Option<ExtSlot>,
    avg: [wgpu::TextureView; 2],
    /// `accum_bg[dst]` folds into `avg[dst]`, reading `avg[1 - dst]` at binding 2 + `frame` at 1.
    accum_bg: [wgpu::BindGroup; 2],
    /// `present_bg[i]` binds `avg[i]` at binding 2 for the present pass.
    present_bg: [wgpu::BindGroup; 2],
    uniform: wgpu::Buffer,
    size: [u32; 2],
    count: u32,
    latest: usize,
}

/// Ping-pong state for a live chunked progression (see `MandelbrotParams::chunk_range`).
struct ChunkState {
    tex: [Vec<wgpu::TextureView>; 2],
    bg: [wgpu::BindGroup; 2],
    size: [u32; 2],
    /// 3 for direct/mode-0, 4 for mode 2 — part of the identity, not just the shape: switching
    /// mode mid-progression must rebuild the state, not reinterpret the old channels.
    targets: usize,
    /// A trap walk's ([`MandelbrotParams::trap_walks`]): four targets in every mode, the fourth the
    /// trap's, so it is part of the identity too.
    aux: bool,
}

struct Renderer {
    /// What the iterate pipelines are built from, kept for [`Self::iter_extra`].
    iter_src: std::sync::Arc<IterSrc>,
    /// The pair below with the trap shapes above the base compiled in, one for each tier
    /// ([`TrapTier`]; `TRAP_EXTRA`, then `TRAP_WAVES`, `TRAP_NODAL`, `TRAP_CHLADNI`, `TRAP_EDGE_WAVES`
    /// and `TRAP_DRAWING` too), for a frame that draws one ([`MandelbrotParams::trap_tier`]): all six
    /// built by a worker after
    /// start-up ([`warm_trap_shapes`]), the Outline pair sooner by one of its own when a view has an
    /// outline first ([`warm_trap_outline`]); any built when the app first needs it
    /// ([`prepare_trap_shapes_now`]). Then every tier with the period's walk compiled in
    /// (`PERIOD_WALK`, [`MandelbrotParams::period_walk`]), the base's built by that worker too, then
    /// with the orbit's shape, then with both; then all of those with the masses' term, built when a
    /// frame with masses first needs one ([`iter_slot`]).
    iter_tiers: [std::sync::Arc<TrapShapePipelines>; ITER_SLOTS],
    /// [`warm_trap_outline`] has started its worker: it starts one once.
    outline_warming: std::sync::atomic::AtomicBool,
    /// [`warm_optics`] has started its worker: it starts one once.
    optics_warming: std::sync::atomic::AtomicBool,
    /// `fs_iterate`, whole or split by precision mode ([`iter_split`]).
    iter_pipeline: iter_split::ModePipelines,
    /// `fs_iterate` over a split refresh's tile geometry (`vs_split_tiles`; see
    /// `MandelbrotParams::split`).
    iter_split_pipeline: iter_split::ModePipelines,
    /// The color pass, and its twin with Binary decomposition and the rays compiled in
    /// ([`angle_lines`]), which a worker builds after start-up ([`warm_color_lines`]) or the frame
    /// that first needs it.
    color: std::sync::Arc<ColorPair>,
    /// The color pass's pipeline layout, kept to build a coloring hook's pipeline against.
    color_layout: wgpu::PipelineLayout,
    /// The coloring hook's color pipeline ([`color_hook`], `MandelbrotParams::color_hook`): the app
    /// prepares it when the hook changes ([`prepare_color_hook_now`]); a frame whose hook it is not
    /// builds it itself.
    hook: Option<HookPipeline>,
    /// Nearest-neighbor upscale of the old iteration/aux textures into a resized pair — runs once
    /// when a tiled settle grows the texture, so the display never drops to black mid-refine.
    seed_pipeline: wgpu::RenderPipeline,
    iter_bgl: wgpu::BindGroupLayout,
    color_bgl: wgpu::BindGroupLayout,
    /// Iteration-range tiling (direct mode): the resumable chunk pass, the state→G-buffer resolve,
    /// and the state-texture bind-group layout. `None` when the device couldn't grant the 48-byte
    /// color-attachment limit the three state targets need — the app then falls back to clamping.
    chunk_pipeline: Option<wgpu::RenderPipeline>,
    resolve_pipeline: Option<wgpu::RenderPipeline>,
    state_bgl: wgpu::BindGroupLayout,
    /// The same three, widened to FOUR state targets for mode-2 (floatexp) chunking — floatexp
    /// state is 13 floats and three targets hold 12 (see `chunking_mode2_available`). `None` when
    /// the device couldn't grant the 64-byte color-attachment limit; mode-0 chunking above keeps
    /// working at 48 either way, which is why these are separate and not one capability.
    /// `resolve_fe_pipeline` is the *same* `fs_resolve` entry point compiled against the 4-entry
    /// layout — resolve reads bindings 0..2 in both, but a bind group must match its pipeline's
    /// layout exactly, so the wider state cannot be fed to the narrow pipeline.
    chunk_fe_pipeline: Option<wgpu::RenderPipeline>,
    resolve_fe_pipeline: Option<wgpu::RenderPipeline>,
    state_bgl4: wgpu::BindGroupLayout,
    /// The four-target chunk layout (`iter_bgl`, `state_bgl4`), kept to build a trap walk's pairs
    /// against; `None` where the device did not grant the 64 bytes.
    chunk_layout4: Option<wgpu::PipelineLayout>,
    /// The three-target chunk layout (`iter_bgl`, `state_bgl`), kept to build the masses' chunk pass
    /// against; `None` where the device did not grant the 48 bytes.
    chunk_layout3: Option<wgpu::PipelineLayout>,
    /// A trap walk's chunk and resolve pipelines ([`MandelbrotParams::trap_walks`]), one pair a trap
    /// tier in df32 and direct, then a pair a tier in floatexp, then all of those with the masses'
    /// term ([`trap_walk_slot`]): built by the start-up's worker ([`warm_trap_shapes`]), or the
    /// outline's sooner ([`warm_trap_outline`]), or when the app first needs one
    /// ([`prepare_trap_walk_now`]).
    trap_walk: [std::sync::Arc<TrapWalkPipelines>; 8 * TIERS],
    /// The masses' chunk pass for a live walk without a trap (design/masses.md §14): `fs_iterate_chunk`
    /// with their term in df32 and direct, `fs_iterate_chunk_fe` in floatexp (indexed by `fe`). Its
    /// resolve is the plain one, as an export's is. Built when the app first needs one
    /// ([`prepare_masses_chunk_now`]).
    masses_chunk: [std::sync::Arc<std::sync::OnceLock<wgpu::RenderPipeline>>; 6],
    /// 4-byte u32::MAX source for seeding the escape-range MIN counter slot per frame.
    esc_min_seed: wgpu::Buffer,
    /// Progressive on-settle supersampling: the fold pass (`fs_accum` → `ITER_FORMAT` average) and
    /// the blit-to-surface pass (`fs_present` → `target_format`), plus their bind-group layouts and
    /// the surface format needed to (re)build a view's `frame` accumulator texture.
    accum_pipeline: wgpu::RenderPipeline,
    present_pipeline: wgpu::RenderPipeline,
    accum_bgl: wgpu::BindGroupLayout,
    present_bgl: wgpu::BindGroupLayout,
    target_format: wgpu::TextureFormat,
    views: std::collections::HashMap<u32, ViewResources>,
    /// The iterate pipelines of the custom formula last drawn (`MandelbrotParams::custom`), built on
    /// first use and kept until another formula replaces them. Built on the render thread: ~0.1 s
    /// cold on the RTX 3080 (design/custom-formulas.md §4.5), paid once per formula.
    custom: Option<CustomPipelines>,
    /// The Life universe and its display pass, created on the first Life frame on a device that
    /// runs compute shaders (`life::life_available`).
    life: Option<life::LifeRenderer>,
    /// The L-system segment pass, created on the first L-system frame.
    lsystem: Option<lsystem::LSystemRenderer>,
}

/// A color pipeline (`fs_color`) and its twin with Binary decomposition and the rays compiled in
/// ([`angle_lines`], [`color_constants`]), the twin built the first time a frame needs it: the live
/// view's fixed pair, and a coloring hook's.
struct ColorPair {
    module: wgpu::ShaderModule,
    /// The module's source for the compile account ([`pipeline_compile::set_source`]): 0 for the
    /// fixed shader, a hook's key for its own.
    source: u64,
    layout: wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    label: &'static str,
    base: wgpu::RenderPipeline,
    lines: std::sync::OnceLock<wgpu::RenderPipeline>,
}

impl ColorPair {
    fn new(
        device: &wgpu::Device,
        module: wgpu::ShaderModule,
        source: u64,
        layout: wgpu::PipelineLayout,
        format: wgpu::TextureFormat,
        label: &'static str,
    ) -> Self {
        let base = fullscreen_pipeline_c(device, &module, &layout, "fs_color", &[format], label, color_constants(false));
        ColorPair { module, source, layout, format, label, base, lines: std::sync::OnceLock::new() }
    }

    /// The pipeline for a frame that draws Binary decomposition or the rays (`lines`, [`angle_lines`])
    /// or neither, the twin built here if it is not yet; `on` says where, for the log.
    fn get(&self, device: &wgpu::Device, lines: bool, on: &str) -> &wgpu::RenderPipeline {
        if !lines {
            return &self.base;
        }
        self.lines.get_or_init(|| {
            let t = std::time::Instant::now();
            pipeline_compile::set_source(self.source);
            let label = format!("{}.angle_lines", self.label);
            let p = fullscreen_pipeline_c(device, &self.module, &self.layout, "fs_color", &[self.format], &label, color_constants(true));
            eprintln!("[fd-gpu] {label} built on {on} in {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
            p
        })
    }

    /// [`Self::get`] where nothing can be built (the paint callback, which has no device): the frame's
    /// prepare step got it, so the twin is there; were it not, the pass without the lines.
    fn built(&self, lines: bool) -> &wgpu::RenderPipeline {
        let p = if lines { self.lines.get() } else { None };
        debug_assert!(!lines || p.is_some(), "the color pass's twin with the angle's lines was not built");
        p.unwrap_or(&self.base)
    }
}

/// A coloring hook's color pipelines, for the surface's format.
struct HookPipeline {
    key: u64,
    pair: ColorPair,
}

impl HookPipeline {
    fn new(device: &wgpu::Device, layout: &wgpu::PipelineLayout, format: wgpu::TextureFormat, hook: &color_hook::ColorHook) -> Self {
        let pair = ColorPair::new(device, hook.module(device), hook.key, layout.clone(), format, "fractadyne.color_hook_pipeline");
        HookPipeline { key: hook.key, pair }
    }
}

impl Renderer {
    /// The color pipelines for a frame colored through the hook `key` (`None`: no hook): the hook's
    /// when it is the one built, else the fixed ones.
    fn color_pair_for(&self, key: Option<u64>) -> &ColorPair {
        match (&self.hook, key) {
            (Some(h), Some(k)) if h.key == k => &h.pair,
            _ => &self.color,
        }
    }
}

/// A custom formula's iterate pipelines, from its generated module (`custom::build`) and the fixed
/// layouts: the `fs_iterate` pair (full-screen and split-tile), the resumable chunk pass with its
/// resolve, and — for a perturbable formula — the four-target mode-2 (floatexp) pair (each `None`
/// where the device lacks the state targets, as for the built-ins).
struct CustomPipelines {
    key: u64,
    iter: wgpu::RenderPipeline,
    iter_split: wgpu::RenderPipeline,
    /// The module and layout the pair above came from, and the pair for each trap tier above the base
    /// ([`TrapTier`]), built when a frame first draws one of its shapes.
    module: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    /// The pairs above the base: the tiers above it, then every tier with the orbit's shape
    /// ([`Self::iter_pair`]).
    extra: [std::sync::OnceLock<(wgpu::RenderPipeline, wgpu::RenderPipeline)>; 2 * TIERS - 1],
    chunk: Option<(wgpu::RenderPipeline, wgpu::RenderPipeline)>,
    chunk_fe: Option<(wgpu::RenderPipeline, wgpu::RenderPipeline)>,
}

/// What the live iterate pipelines are built from: the module, its halves where the device splits
/// them ([`iter_split`]) and the layout; and the walk's module and halves ([`walk_shader_module`]),
/// made when a pair with the period's walk is first built.
struct IterSrc {
    shader: wgpu::ShaderModule,
    split: Option<iter_split::SplitModules>,
    layout: wgpu::PipelineLayout,
    walk: std::sync::OnceLock<(wgpu::ShaderModule, Option<iter_split::SplitModules>)>,
    /// The mirrors' module and halves ([`optics_shader_module`]), made when a pair with an element is first
    /// built.
    optics: std::sync::OnceLock<(wgpu::ShaderModule, Option<iter_split::SplitModules>)>,
    /// The hop's ([`hop_shader_module`]), made when a direct pair with an element is first built.
    hop: std::sync::OnceLock<(wgpu::ShaderModule, Option<iter_split::SplitModules>)>,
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
    fn chunk_module(&self, device: &wgpu::Device, masses: MassTerm) -> &wgpu::ShaderModule {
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
    fn build(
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
type TrapShapePipelines = std::sync::OnceLock<(iter_split::ModePipelines, iter_split::ModePipelines)>;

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
const TIERS: usize = TrapTier::ALL.len();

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

    fn index(self) -> usize {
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
fn iter_slot(tier: TrapTier, walk: bool, shape: bool, masses: impl Into<MassTerm>) -> usize {
    tier as usize
        + TIERS * usize::from(walk)
        + 2 * TIERS * usize::from(shape)
        + 4 * TIERS * masses.into().index()
        - 1
}

/// How many pairs `iter_tiers` holds ([`iter_slot`]'s largest, plus one).
const ITER_SLOTS: usize = 16 * TIERS - 1;

/// A live trap walk's chunk pipeline and its resolve, once built.
type TrapWalkPipelines = std::sync::OnceLock<(wgpu::RenderPipeline, wgpu::RenderPipeline)>;

/// The paint callback has said once that it refused a walk its passes could not carry.
static WALK_REFUSED_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Where the live renderer keeps a trap walk's pair in `trap_walk`: by tier, floatexp's after the rest,
/// then all of those again with each of the masses' terms ([`MassTerm`]).
fn trap_walk_slot(tier: TrapTier, fe: bool, masses: impl Into<MassTerm>) -> usize {
    tier as usize + TIERS * usize::from(fe) + 2 * TIERS * masses.into().index()
}

/// Build a live trap walk's pair: an export's trap windows' entry points and constants
/// (`fs_iterate_chunk_aux`, or `fs_iterate_chunk_fe` in floatexp, then `fs_resolve_aux`, with
/// `CHUNK_AUX` and the trap's tier, and the masses' term with `masses`), on the live renderer's own
/// four-target layout, which its state bind groups match.
fn build_trap_walk(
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
fn build_masses_chunk(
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
fn masses_chunk_slot(fe: bool, masses: MassTerm) -> usize {
    usize::from(fe) + 2 * masses.index().saturating_sub(1)
}

/// Build the live iterate pair with a tier's trap shapes compiled in, the period's walk with `walk`,
/// the orbit's shape with `shape` and the masses' term with `masses`, and say how long it took and
/// where.
fn build_trap_shapes(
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
    fn iter_pair(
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

    fn new(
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

pub(crate) fn make_iter_texture(device: &wgpu::Device, size: [u32; 2]) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fractadyne.iter_tex"),
        size: wgpu::Extent3d {
            width: size[0].max(1),
            height: size[1].max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: ITER_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

/// A render-attachment + sampleable texture of an arbitrary format (used for the progressive-SSAA
/// accumulator: the `frame` target is the surface format, the `avg` pair is `ITER_FORMAT`).
pub(crate) fn make_target_texture(
    device: &wgpu::Device,
    size: [u32; 2],
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fractadyne.accum_tex"),
        size: wgpu::Extent3d {
            width: size[0].max(1),
            height: size[1].max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

pub(crate) fn make_orbit_buffer(device: &wgpu::Device, capacity: u32) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("fractadyne.orbit_buf"),
        size: (capacity.max(1) as u64) * 16, // df64 vec4<f32> = 16 bytes
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

pub(crate) fn make_iter_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    iter_uniform: &wgpu::Buffer,
    orbit_buf: &wgpu::Buffer,
    counters_buf: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("fractadyne.iter_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: iter_uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: orbit_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: counters_buf.as_entire_binding() },
        ],
    })
}

mod counters;
pub use counters::*;

pub(crate) fn make_counters_buf(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("fractadyne.counters_buf"),
        size: (COUNTER_SLOTS * 4) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

pub(crate) fn make_color_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    color_uniform: &wgpu::Buffer,
    lut_buf: &wgpu::Buffer,
    tex_view: &wgpu::TextureView,
    aux_view: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("fractadyne.color_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: color_uniform.as_entire_binding() },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(tex_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(aux_view),
            },
            wgpu::BindGroupEntry { binding: 3, resource: lut_buf.as_entire_binding() },
        ],
    })
}

/// Storage buffer for the baked palette LUT, sized for the largest table we bake.
///
/// Fixed size rather than sized-to-fit: the buffer lives in a bind group, and resizing it would
/// mean rebuilding every bind group that holds it whenever the palette changed length — a preset
/// swap should not touch GPU object lifetimes. 16 KB is negligible and `lut_len` bounds the reads.
pub(crate) fn make_lut_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("fractadyne.palette_lut"),
        // Two slots of `LUT_SLOT` entries: the outside palette and the interior one (B5), each the
        // baked LUT then its cyclic prefix sum (`LUT_SIZE + 1` entries) for the analytic palette
        // anti-aliasing box filter — see `write_lut`. ~64 KB, still negligible. COPY_SRC: an atlas
        // copies the view's interior slot into its own buffers (`atlas::render_atlas`).
        size: (LUT_SLOT * 2 * 16) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

/// Entries in one slot of the LUT buffer: a baked palette and its prefix sum. The interior palette
/// (coloring plan B5) is the second slot, at this offset (`LUT2_BASE` in the shader).
pub(crate) const LUT_SLOT: usize = fractadyne_color::segment::LUT_SIZE * 2 + 1;

/// Upload the interior palette into the LUT buffer's second slot ([`write_lut`]'s layout), or
/// nothing for `None`. Returns `(len, smooth)` for the uniform: a length of 0 tells the shader to
/// use the outside palette.
pub(crate) fn write_lut2(queue: &wgpu::Queue, buf: &wgpu::Buffer, lut: Option<&[[f32; 4]]>, smooth: bool) -> (u32, u32) {
    match lut {
        Some(entries) if !entries.is_empty() => write_lut_at(queue, buf, LUT_SLOT, entries, smooth),
        _ => (0, 0),
    }
}

/// Upload a baked LUT, truncated to what the buffer holds, followed by its cyclic PREFIX SUM
/// (the running integral, `n + 1` entries, at offset `n`) so the color pass can box-average the
/// palette over a pixel's footprint (analytic anti-aliasing; `palette_box` in the shader). The
/// prefix sum is the exact companion to `Lut::sample` — same formula as `Lut::prefix_sum`, kept
/// inline here to avoid rebuilding a `Lut`. Returns `(len, smooth)` for the uniform, so the count
/// the shader bounds its reads with can never disagree with what was actually written.
pub(crate) fn write_lut(
    queue: &wgpu::Queue,
    buf: &wgpu::Buffer,
    entries: &[[f32; 4]],
    smooth: bool,
) -> (u32, u32) {
    write_lut_at(queue, buf, 0, entries, smooth)
}

/// [`write_lut`] into the slot starting at entry `base`.
fn write_lut_at(queue: &wgpu::Queue, buf: &wgpu::Buffer, base: usize, entries: &[[f32; 4]], smooth: bool) -> (u32, u32) {
    let base = (base * 16) as u64;
    let n = entries.len().min(fractadyne_color::segment::LUT_SIZE);
    if n > 0 {
        queue.write_buffer(buf, base, bytemuck::cast_slice(&entries[..n]));
        // Cyclic running integral: psum[0]=0, psum[k]=Σ entries[0..k], psum[n]=total.
        let mut ps: Vec<[f32; 4]> = Vec::with_capacity(n + 1);
        let mut acc = [0.0f32; 4];
        ps.push(acc);
        for e in &entries[..n] {
            for c in 0..4 {
                acc[c] += e[c];
            }
            ps.push(acc);
        }
        queue.write_buffer(buf, base + (n * 16) as u64, bytemuck::cast_slice(&ps));
    }
    (n as u32, smooth as u32)
}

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

mod layouts;
pub(crate) use layouts::*;
/// A fragment-visible uniform buffer at `binding` 0 — shared by both bind-group layouts.
fn uniform_bgl_entry() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 0,
        // The vertex stage too: a split refresh's tile geometry (`vs_split_tiles`) reads the
        // resolution and the split from the iterate uniform.
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// Bind-group layout for the **iterate** pass: uniforms (0) + the read-only reference/BLA orbit
/// storage buffer (1) + the event-counter atomics (2). Identical for the live view and every
/// export path.
pub(crate) fn iter_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.iter_bgl"),
        entries: &[
            uniform_bgl_entry(),
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

/// Bind-group layout for the **color** pass: uniforms (0) + the iteration texture (1) + the aux
/// statistics texture (2) + the baked palette LUT (3). Identical for the live view and every
/// export path — and shared with the seed pass, which binds all four and reads only the textures.
pub(crate) fn color_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.color_bgl"),
        entries: &[
            uniform_bgl_entry(),
            tex_entry(1),
            tex_entry(2),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

/// Bind-group layout for the **scattered-gather** iterate pass: the pixel-coordinate list the
/// tiny gather texture indexes, at `@group(1) @binding(4)`.
///
/// ⚠It shares `@group(1)` with the chunk-state textures (bindings 0..2, plus 3 for mode 2) but
/// declares only binding 4, because a pipeline layout need cover only what its entry point reads —
/// `fs_iterate_gather` reads no state texture and no chunk entry point reads the coordinate list.
/// Group 0, which every iterate pipeline in the app shares (live view included), stays untouched.
pub(crate) fn gather_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.gather_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 4,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// May a resized iteration texture be SEEDED from the content it already holds, rather than
/// cleared? Only when that content is this same view at another size.
///
/// Seeding exists so a resolution change mid-settle refines in place instead of against black.
/// Across a VIEW change it instead copies another location into the texture the settle is about to
/// refine, and the tiles that follow overwrite only what they cover — so whatever they miss stays
/// on screen and is then folded into the progressive average at full weight as sample 0. Pure so
/// the test pins it; see [`ViewResources::content_stamp`] for the field report behind it.
pub(crate) fn seed_allowed(
    rendered: bool,
    tiled: bool,
    content_stamp: Option<u64>,
    content_foreign: bool,
    view_stamp: u64,
) -> bool {
    rendered && tiled && content_stamp == Some(view_stamp) && !content_foreign
}

/// The texture's provenance after a frame: which view its newest pixels were drawn at, and whether
/// anything older may still sit under them.
///
/// "Foreign" means pixels from ANOTHER VIEW may remain, not that the frame is unfinished — whether
/// a tiled settle has finished is the app's question and it already answers it with `tile_pending`.
/// Keeping the two apart is what lets a deep view accumulate at all: a cleared texture is blank,
/// not foreign, so the tiles that fill it stay clean and the app folds once its grid drains.
///
/// A FULL-frame pass rewrites every pixel, so nothing older survives it. A TILE rewrites only its
/// rect, so it inherits whatever it did not cover: blank or this same view stays clean, another
/// view stays foreign. A REPROJECTION is the previous view's pixels warped to fit this one — the
/// viewport is current, the pixels are not — so it is foreign by construction, which is exactly the
/// combination the viewport tripwire cannot see.
pub(crate) fn content_after_frame(
    prev_stamp: Option<u64>,
    prev_foreign: bool,
    view_stamp: u64,
    whole_frame: bool,
    reproject: bool,
) -> (Option<u64>, bool) {
    if reproject {
        return (Some(view_stamp), true);
    }
    if whole_frame {
        return (Some(view_stamp), false);
    }
    match prev_stamp {
        // Blank, or more of the same view: the tile exposes nothing that is not ours.
        None => (Some(view_stamp), prev_foreign),
        Some(s) if s == view_stamp => (prev_stamp, prev_foreign),
        // Another view is still under what this tile did not cover.
        Some(_) => (Some(view_stamp), true),
    }
}

/// W6: which view a texture's PIXELS wholly are after an iterate pass (`ViewResources::pixels_stamp`).
/// A full-frame pass (a chunk pass resolves the whole frame too) makes them wholly this view. A tile
/// rewrites only its rect: over this same view they stay wholly it; over blank or another view they
/// are mixed. A reprojection does not write them and is not a pass.
pub(crate) fn pixels_after_pass(prev: Option<u64>, view_stamp: u64, whole_frame: bool) -> Option<u64> {
    if whole_frame {
        Some(view_stamp)
    } else {
        prev.filter(|&s| s == view_stamp)
    }
}

/// Does the display serve the hold snapshot? Only while the app asks for it (`display_hold`), the app
/// verified it as a picture (`hold_verified`), and a snapshot exists whose pixels were the view the app
/// named for them (`stamp_ok`: `None` = no snapshot). Otherwise the display shows the live texture. The ONE
/// rule: the frame's gate (its uniforms and `hold_out`), the kept picture's inputs and `paint` all ask it.
/// ⛔`paint` and the kept picture asked only for a snapshot and `display_hold`, so a snapshot the app had
/// stopped verifying stayed on screen while the rest of the frame was set up for the live texture: stage 3's
/// reveal, which un-verifies the walk at rest's coarse value picture once the walk has converged, never
/// showed, and on PLUTO's RTX 3070 the coarse picture stood ~24 s after let-go (2026-12-02).
pub(crate) fn serves_hold(display_hold: bool, hold_verified: bool, stamp_ok: Option<bool>) -> bool {
    display_hold && hold_verified && stamp_ok == Some(true)
}

/// Does this pass resume a walk whose per-pixel state the view does not hold ([`ran_why::NO_STATE`])?
/// A walk's first pass starts at 0 and makes its own state; every later one, its empty tail too,
/// loads what the pass before it stored. `fits`: a state of this pass's size and kind is there.
pub(crate) fn resumes_without_state(range: Option<[u32; 2]>, fits: bool) -> bool {
    range.is_some_and(|[start, _]| start > 0) && !fits
}

#[cfg(test)]
#[path = "../tests/unit/content_stamp_tests.rs"]
mod content_stamp_tests;
#[cfg(test)]
#[path = "../tests/unit/resume_state_tests.rs"]
mod resume_state_tests;
#[cfg(test)]
#[path = "../tests/unit/hold_gate_tests.rs"]
mod hold_gate_tests;

/// Bind-group layout for the progressive-SSAA **accumulate** pass (`fs_accum`): the running-mean
/// uniform (0), this frame's freshly-shaded color (1), and the previous running average (2).
pub(crate) fn accum_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.accum_bgl"),
        entries: &[uniform_bgl_entry(), tex_entry(1), tex_entry(2)],
    })
}

/// Bind-group layout for the **present** pass (`fs_present`): the running-average texture to blit,
/// at binding 2 — the slot `fs_present` reuses from `fs_accum`'s `accum_prev`.
pub(crate) fn present_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("fractadyne.present_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    })
}

/// Bind-group layout for the iteration-range state inputs (`@group(1)` in the chunk/resolve
/// entries): the per-pixel state textures a resumable pass reads. `targets == 3` is the
/// direct/mode-0 layout — z (df32), dz (df32), and (iter, status, smit); `targets == 4` adds the
/// floatexp derivative exponent mode-2 chunking needs (see `chunking_mode2_available`). Bound
/// alongside the normal iterate group(0).
///
/// ⚠A pipeline layout may declare bindings its entry point never reads, but not the reverse — and
/// a bind GROUP must match its pipeline's layout exactly. So `fs_resolve` is compiled against both
/// widths (it reads bindings 0..2 either way) rather than the 4-target chunk state being rebound
/// through a narrower group.
pub(crate) fn state_bind_group_layout_n(device: &wgpu::Device, targets: u32) -> wgpu::BindGroupLayout {
    let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let entries: Vec<wgpu::BindGroupLayoutEntry> = (0..targets).map(tex_entry).collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(if targets >= 4 { "fractadyne.state_bgl4" } else { "fractadyne.state_bgl" }),
        entries: &entries,
    })
}

/// The three-target layout (direct + mode-0 chunking) — what every existing caller wants.
pub(crate) fn state_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    state_bind_group_layout_n(device, 3)
}

/// One set of iteration-range state textures (z / dz / info, plus the mode-2 exponent target when
/// `targets == 4`), sized to the iteration grid. Written as render attachments by the chunk entry
/// points, read via `textureLoad` by the next chunk and by `fs_resolve` — the same
/// attachment+sampled ping-pong `seeded_resize` uses (no STORAGE_BINDING, so no extra device
/// features).
///
/// ⚠These are ping-ponged, so a set costs `W·H·16·targets·2` bytes: at 4K, 796 MB at three targets
/// and 1,062 MB at four. That is why mode 2 gets its own entry point instead of every mode paying
/// for a fourth target it never reads.
pub(crate) fn make_state_textures(
    device: &wgpu::Device,
    size: [u32; 2],
    targets: usize,
) -> Vec<wgpu::TextureView> {
    // ⭐⭐**THE HEIGHT IS ROUNDED UP TO EVEN, AND IT IS WORTH ~23×.** An ODD row count on these
    // attachments costs a fixed ~21 ms per chunk pass on this backend — measured with
    // `--chunk-sweep`'s parity axis at 320×275, 219 passes: **4601.9 ms unpadded → 199.3 ms
    // padded**, while its even twin 320×274 is ~200 ms either way. The penalty is
    // PER-PASS, not per-pixel: quadrupling `chunk_iters` (a quarter the passes) cut the odd total
    // ~4× while the worst single window stayed ~40 ms regardless of how much work it contained,
    // and the odd cost barely moved across a 16× span in AREA. That is the shape of a driver
    // fast-clear/compression path that an odd row count disqualifies, forcing every window to
    // clear and store these targets the slow way.
    //
    // ⭐Padding is safe BY CONSTRUCTION here, which is why it belongs in this helper rather than at
    // the call sites: these textures are only ever ping-pong STATE. Nothing resolves or reads them
    // back at their own size — the resolve pass renders into separate `w×h` targets and the
    // readback copies `w×h` — so the extra row/column is written and never observed. The image is
    // unchanged, which the bit-identity selftests and the F3 corpus both gate.
    //
    // ⚠This does NOT round the RENDER resolution. Rounding live resolutions to even would hide the
    // defect while leaving every other consumer of odd targets slow, which the TODO entry
    // explicitly forbids; this changes only the scratch attachments' allocation.
    // ⭐⭐**BOTH dimensions are padded to even, and WIDTH is worth the same ~200×.** Only HEIGHT
    // was padded originally (only height parity had been measured); the 2026-09-11 period-3 bulb
    // crawl ran a **1441-wide** render target and paid it. `--deviceloss-repro`'s parity axis at
    // the field geometry, 1003 floor windows: **1440×1102 = 4.5 ms/pass, 1441×1102 = 948 ms/pass,
    // 1442×1102 = 5.1 ms** — the odd-WIDTH penalty is the same driver fast-clear disqualification
    // as the odd-HEIGHT one. Padding width is safe for the same reason height is: the extra column
    // at x=w is written by the pad fragment but never read (the resolve reads only [0,w)).
    let size = state_texture_size(size);
    let mk = |label: &str| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ITER_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default())
    };
    const LABELS: [&str; 4] = [
        "fractadyne.state_z",
        "fractadyne.state_dz",
        "fractadyne.state_info",
        "fractadyne.state_exp",
    ];
    (0..targets.min(LABELS.len())).map(|i| mk(LABELS[i])).collect()
}

/// The size [`make_state_textures`] allocates for a `size` grid: both sides rounded up to even.
pub(crate) fn state_texture_size(size: [u32; 2]) -> [u32; 2] {
    [size[0].max(1).next_multiple_of(2), size[1].max(1).next_multiple_of(2)]
}

/// The bind group for one side of the ping-pong. `state.len()` must equal the `targets` the
/// layout was built with — 3 for direct/mode-0, 4 for mode 2.
pub(crate) fn make_state_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    state: &[wgpu::TextureView],
) -> wgpu::BindGroup {
    let entries: Vec<wgpu::BindGroupEntry> = state
        .iter()
        .enumerate()
        .map(|(i, v)| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: wgpu::BindingResource::TextureView(v),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("fractadyne.state_bg"),
        layout,
        entries: &entries,
    })
}

impl Renderer {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, target_format: wgpu::TextureFormat) -> Self {
        let shader = shader_module(device);
        let iter_bgl = iter_bind_group_layout(device);
        let color_bgl = color_bind_group_layout(device);

        let iter_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fractadyne.iter_layout"),
            bind_group_layouts: &[&iter_bgl],
            push_constant_ranges: &[],
        });
        let color_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fractadyne.color_layout"),
            bind_group_layouts: &[&color_bgl],
            push_constant_ranges: &[],
        });

        // On OpenGL, two pipelines per iterate entry point, one per half of the module (`iter_split`).
        let split = iter_split::SplitModules::new(device, renderer_wgsl(), "fractadyne.shader");
        let iter_src = std::sync::Arc::new(IterSrc {
            shader: shader.clone(),
            split,
            layout: iter_layout.clone(),
            walk: std::sync::OnceLock::new(),
            optics: std::sync::OnceLock::new(),
            hop: std::sync::OnceLock::new(),
        });
        let (iter_pipeline, iter_split_pipeline) =
            iter_src.build(device, TrapTier::Base, false, false, false);
        let color = std::sync::Arc::new(ColorPair::new(
            device, shader.clone(), 0, color_layout.clone(), target_format, "fractadyne.color_pipeline",
        ));
        // Upscale-copy for a tiled settle's resize (see `MandelbrotParams::tile`). Shares the color
        // pass's layout: fs_seed reads only the two texture bindings.
        let seed_pipeline = fullscreen_pipeline(
            device, &shader, &color_layout, "fs_seed", &[ITER_FORMAT, ITER_FORMAT],
            "fractadyne.seed_pipeline",
        );

        // Iteration-range tiling (see `MandelbrotParams::chunk_range`). The chunk pass writes three
        // Rgba32Float state attachments = 48 bytes/sample; only build the pipelines when the device
        // granted that limit (requested at creation; a lesser device leaves these `None` and the
        // caller clamps instead).
        let state_bgl = state_bind_group_layout(device);
        // Kept for the masses' chunk pass too (`masses_chunk`), built when first needed.
        let chunk_layout3 =
            (device.limits().max_color_attachment_bytes_per_sample >= 48).then(|| {
                device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("fractadyne.chunk_layout"),
                    bind_group_layouts: &[&iter_bgl, &state_bgl],
                    push_constant_ranges: &[],
                })
            });
        let (chunk_pipeline, resolve_pipeline) = match chunk_layout3.as_ref() {
            Some(chunk_layout) => (
                Some(fullscreen_pipeline(
                    device,
                    &shader,
                    chunk_layout,
                    "fs_iterate_chunk",
                    &[ITER_FORMAT, ITER_FORMAT, ITER_FORMAT],
                    "fractadyne.chunk_pipeline",
                )),
                Some(fullscreen_pipeline(
                    device,
                    &shader,
                    chunk_layout,
                    "fs_resolve",
                    &[ITER_FORMAT, ITER_FORMAT],
                    "fractadyne.resolve_pipeline",
                )),
            ),
            None => (None, None),
        };

        // Mode-2 (floatexp) chunking: the same pair over FOUR state targets = 64 bytes/sample.
        // Built whenever the device granted 64 even though `chunk_over` does not yet route mode 2
        // here — so naga validates `fs_iterate_chunk_fe` on every startup rather than the first
        // time a deep view happens to need it.
        let state_bgl4 = state_bind_group_layout_n(device, 4);
        // Kept for a trap walk's pairs too (`trap_walk`), built when first needed.
        let chunk_layout4 =
            (device.limits().max_color_attachment_bytes_per_sample >= 64).then(|| {
                device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("fractadyne.chunk_fe_layout"),
                    bind_group_layouts: &[&iter_bgl, &state_bgl4],
                    push_constant_ranges: &[],
                })
            });
        let (chunk_fe_pipeline, resolve_fe_pipeline) = match chunk_layout4.as_ref() {
            Some(chunk_layout) => (
                Some(fullscreen_pipeline(
                    device,
                    &shader,
                    chunk_layout,
                    "fs_iterate_chunk_fe",
                    &[ITER_FORMAT, ITER_FORMAT, ITER_FORMAT, ITER_FORMAT],
                    "fractadyne.chunk_fe_pipeline",
                )),
                Some(fullscreen_pipeline(
                    device,
                    &shader,
                    chunk_layout,
                    "fs_resolve",
                    &[ITER_FORMAT, ITER_FORMAT],
                    "fractadyne.resolve_fe_pipeline",
                )),
            ),
            None => (None, None),
        };

        // 4-byte constant source used to seed the escape-range MIN counter slot to u32::MAX via an
        // in-encoder copy each frame (the per-frame clear zeroes it, and a zero floor would make
        // the shader's atomicMin a no-op).
        let esc_min_seed = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fractadyne.esc_min_seed"),
            size: 4,
            usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&esc_min_seed, 0, &u32::MAX.to_le_bytes());

        // Progressive on-settle supersampling passes.
        let accum_bgl = accum_bind_group_layout(device);
        let present_bgl = present_bind_group_layout(device);
        let accum_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fractadyne.accum_layout"),
            bind_group_layouts: &[&accum_bgl],
            push_constant_ranges: &[],
        });
        let present_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fractadyne.present_layout"),
            bind_group_layouts: &[&present_bgl],
            push_constant_ranges: &[],
        });
        let accum_pipeline = fullscreen_pipeline(
            device, &shader, &accum_pl, "fs_accum", &[ITER_FORMAT], "fractadyne.accum_pipeline",
        );
        let present_pipeline = fullscreen_pipeline(
            device, &shader, &present_pl, "fs_present", &[target_format],
            "fractadyne.present_pipeline",
        );

        Self {
            iter_src,
            // (`from_fn`: `Default` is only for arrays of 32 or fewer.)
            iter_tiers: std::array::from_fn(|_| Default::default()),
            outline_warming: Default::default(),
            optics_warming: Default::default(),
            iter_pipeline,
            iter_split_pipeline,
            color,
            color_layout,
            hook: None,
            seed_pipeline,
            iter_bgl,
            color_bgl,
            chunk_pipeline,
            resolve_pipeline,
            state_bgl,
            chunk_fe_pipeline,
            resolve_fe_pipeline,
            state_bgl4,
            chunk_layout4,
            chunk_layout3,
            trap_walk: std::array::from_fn(|_| Default::default()),
            masses_chunk: Default::default(),
            esc_min_seed,
            accum_pipeline,
            present_pipeline,
            accum_bgl,
            present_bgl,
            target_format,
            views: std::collections::HashMap::new(),
            custom: None,
            life: None,
            lsystem: None,
        }
    }
}

impl ViewResources {
    fn new(
        device: &wgpu::Device,
        iter_bgl: &wgpu::BindGroupLayout,
        color_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let uniform = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let iter_uniform =
            uniform("fractadyne.iter_uniform", std::mem::size_of::<IterUniforms>() as u64);
        let color_uniform =
            uniform("fractadyne.color_uniform", std::mem::size_of::<ColorUniforms>() as u64);

        let orbit_cap = 1024u32;
        let orbit_buf = make_orbit_buffer(device, orbit_cap);
        let counters_buf = make_counters_buf(device);
        let iter_bg = make_iter_bg(device, iter_bgl, &iter_uniform, &orbit_buf, &counters_buf);

        let size = [1u32, 1u32];
        let tex_view = make_iter_texture(device, size);
        let aux_view = make_iter_texture(device, size);
        let lut_buf = make_lut_buffer(device);
        let color_bg =
            make_color_bg(device, color_bgl, &color_uniform, &lut_buf, &tex_view, &aux_view);

        Self {
            timing: (0..TIMER_RING).filter_map(|_| IterTiming::new(device)).collect(),
            live_timing: IterTiming::new(device),
            pass_clock: None,
            counter_read: CounterRead::new(device),
            last_tile: None,
            iter_uniform,
            color_uniform,
            iter_bg,
            orbit_buf,
            counters_buf,
            orbit_cap,
            lut_buf,
            color_bg,
            tex_view,
            aux_view,
            size,
            last_ss: 1,
            last_count_base: 0,
            last_cu: None,
            last_hook: None,
            writes: 0,
            rendered: false,
            last_orbit_id: u64::MAX,
            fold_cache: None,
            last_bla_ptr: 0,
            last_crit_ptr: 0,
            last_outline: (0, 0),
            last_drum_tables: (0, 0),
            last_iter_key: None,
            chunk_state: None,
            last_chunk: None,
            last_probe: 0,
            last_split: [0, 0],
            hold: None,
            accum: None,
            content_stamp: None,
            content_foreign: false,
            pixels_stamp: None,
            color_keep: None,
            color_sig_last: None,
            keep_shown: false,
            paint_px: std::sync::atomic::AtomicU64::new(0),
        }
    }

    fn resize(
        &mut self,
        device: &wgpu::Device,
        color_bgl: &wgpu::BindGroupLayout,
        size: [u32; 2],
    ) {
        self.tex_view = make_iter_texture(device, size);
        self.aux_view = make_iter_texture(device, size);
        self.color_bg = make_color_bg(
            device, color_bgl, &self.color_uniform, &self.lut_buf, &self.tex_view, &self.aux_view,
        );
        self.size = size;
        self.last_iter_key = None;
        self.last_tile = None;
        self.chunk_state = None; // state textures are size-matched; a resized view restarts
        self.last_chunk = None;
        self.rendered = false; // the new texture is blank until re-iterated
        // Blank is not foreign: there is nothing under the next writes to bleed through.
        self.content_stamp = None;
        self.content_foreign = false;
        // …but blank is not a picture of any view.
        self.pixels_stamp = None;
    }

    /// Build (or resize) the progressive-SSAA accumulator at `size` display pixels: a `frame`
    /// target (surface format, the color pass writes here) + a ping-pong `avg` pair
    /// (`ITER_FORMAT`, the running average) + their bind groups. An existing accumulator of the
    /// right size is kept, so a running average survives the frames that render each sample.
    fn ensure_accum(
        &mut self,
        device: &wgpu::Device,
        accum_bgl: &wgpu::BindGroupLayout,
        present_bgl: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        size: [u32; 2],
    ) {
        if self.accum.as_ref().is_some_and(|a| a.size == size) {
            return;
        }
        let frame = make_target_texture(device, size, format);
        let avg = [
            make_target_texture(device, size, ITER_FORMAT),
            make_target_texture(device, size, ITER_FORMAT),
        ];
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fractadyne.accum_uniform"),
            size: std::mem::size_of::<AccumU>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tex = |v| wgpu::BindingResource::TextureView(v);
        // accum_bg[dst] folds into avg[dst], reading the uniform (0), the frame (1), avg[1-dst] (2).
        let accum_bg = [
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fractadyne.accum_bg0"),
                layout: accum_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: tex(&frame) },
                    wgpu::BindGroupEntry { binding: 2, resource: tex(&avg[1]) },
                ],
            }),
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fractadyne.accum_bg1"),
                layout: accum_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: tex(&frame) },
                    wgpu::BindGroupEntry { binding: 2, resource: tex(&avg[0]) },
                ],
            }),
        ];
        // present_bg[i] binds avg[i] (2) for the blit-to-surface pass.
        let present_bg = [
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fractadyne.present_bg0"),
                layout: present_bgl,
                entries: &[wgpu::BindGroupEntry { binding: 2, resource: tex(&avg[0]) }],
            }),
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fractadyne.present_bg1"),
                layout: present_bgl,
                entries: &[wgpu::BindGroupEntry { binding: 2, resource: tex(&avg[1]) }],
            }),
        ];
        self.accum = Some(AccumState {
            frame,
            ext: None,
            avg,
            accum_bg,
            present_bg,
            uniform,
            size,
            count: 0,
            latest: 0,
        });
    }

    /// Resize for a tiled settle: like [`resize`](Self::resize), but seed the new textures with a
    /// nearest-neighbor upscale of the old ones before any tile lands. The refine then happens in
    /// place — coarse everywhere, sharpening tile by tile — instead of against a black texture.
    /// `rendered` stays true: the seeded content is real (just coarse), so reprojection and the
    /// color pass may keep using it mid-grid.
    fn seeded_resize(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        color_bgl: &wgpu::BindGroupLayout,
        seed_pipeline: &wgpu::RenderPipeline,
        size: [u32; 2],
    ) {
        let old_tex = std::mem::replace(&mut self.tex_view, make_iter_texture(device, size));
        let old_aux = std::mem::replace(&mut self.aux_view, make_iter_texture(device, size));
        self.color_bg = make_color_bg(
            device, color_bgl, &self.color_uniform, &self.lut_buf, &self.tex_view, &self.aux_view,
        );
        // fs_seed reads only the texture bindings; the uniform and LUT slots are filled to satisfy
        // the shared layout.
        let seed_bg = make_color_bg(
            device, color_bgl, &self.color_uniform, &self.lut_buf, &old_tex, &old_aux,
        );
        {
            let attach = |v| Some(wgpu::RenderPassColorAttachment {
                view: v,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fractadyne.seed_pass"),
                color_attachments: &[attach(&self.tex_view), attach(&self.aux_view)],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(seed_pipeline);
            pass.set_bind_group(0, &seed_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        self.size = size;
        self.last_iter_key = None;
        self.last_tile = None;
        self.chunk_state = None; // state textures are size-matched; a resized view restarts
        self.last_chunk = None;
    }

    /// Install a frame rendered elsewhere (`MandelbrotParams::adopt`): draw its uploaded planes into
    /// this view's textures with the seed pipeline, the exact `textureLoad` copy (the live textures
    /// take no `COPY_DST`). The caller records the frame's key.
    fn adopt(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        color_bgl: &wgpu::BindGroupLayout,
        seed_pipeline: &wgpu::RenderPipeline,
        f: &AdoptFrame,
    ) {
        let size = [f.width, f.height];
        if size != self.size {
            self.resize(device, color_bgl, size);
        }
        let seed_bg = make_color_bg(device, color_bgl, &self.color_uniform, &self.lut_buf, &f.iter, &f.aux);
        {
            let attach = |v| Some(wgpu::RenderPassColorAttachment {
                view: v,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fractadyne.adopt_pass"),
                color_attachments: &[attach(&self.tex_view), attach(&self.aux_view)],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(seed_pipeline);
            pass.set_bind_group(0, &seed_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        // A whole frame replaces whatever walk was under way, its counts at its own base.
        self.chunk_state = None;
        self.last_chunk = None;
        self.last_count_base = f.count_base;
    }

    /// A hold snapshot that IS `f` (`MandelbrotParams::adopt_hold`): its planes bound for the color
    /// pass, as `hold_copy`'s copy is.
    fn hold_of(&self, device: &wgpu::Device, color_bgl: &wgpu::BindGroupLayout, f: &AdoptFrame) -> HoldState {
        let bg = make_color_bg(device, color_bgl, &self.color_uniform, &self.lut_buf, &f.iter, &f.aux);
        // A whole frame, checked on the worker and named by the app as it adopts it.
        HoldState { bg, size: [f.width, f.height], ss: f.ss, count_base: f.count_base, stamp_ok: true }
    }

    fn ensure_orbit_capacity(
        &mut self,
        device: &wgpu::Device,
        iter_bgl: &wgpu::BindGroupLayout,
        samples: u32,
    ) {
        if samples > self.orbit_cap {
            // ⚠CLAMP THE ROUNDING TO THE GRANT. `next_power_of_two` can overshoot the device's
            // `max_storage_buffer_binding_size`, and the entire-buffer bind then fails validation →
            // uncaptured error → panic. It happens to be safe on POWER-OF-TWO grants only, where the
            // app-side orbit-length cap (limit/16/9 − 4096) leaves the rounded size landing exactly
            // on the limit. Measured: at 128 MiB and 1 GiB the buffer is exactly the limit; at
            // 768 MiB it rounds to 1 GiB (33% over) and at 640 MiB likewise (60% over). Some
            // Intel/Mesa stacks do report non-power-of-two limits, so the coincidence is not a
            // guarantee. A clamp costs nothing and turns a hard crash into a bounded buffer — and
            // WGSL storage reads are bounds-checked, so the worst case downstream is wrong pixels
            // rather than undefined behavior (and the app-side cap should keep us short of it).
            let limit_slots =
                (device.limits().max_storage_buffer_binding_size as u64 / 16).max(1) as u32;
            self.orbit_cap = samples.next_power_of_two().min(limit_slots);
            self.orbit_buf = make_orbit_buffer(device, self.orbit_cap);
            self.iter_bg =
                make_iter_bg(device, iter_bgl, &self.iter_uniform, &self.orbit_buf, &self.counters_buf);
        }
    }
}

mod params;
pub use params::*;

mod paint_callback;

/// Whether this device can run the live chunked (iteration-range) path — it granted the 48-byte
/// color-attachment limit the three state targets need. The app gates `chunk_range` on this;
/// below it, `prepare` clamps a chunk-requesting dispatch to its per-frame step instead.
pub fn chunking_available(device: &wgpu::Device) -> bool {
    device.limits().max_color_attachment_bytes_per_sample >= 48
}

/// Can the MODE-2 (floatexp) chunked path run here? It needs a FOURTH `Rgba32Float` state target,
/// because floatexp chunk state does not fit in three: δz mantissa (4 floats) + δz exponent (1) +
/// derivative mantissa (4) + derivative exponent (1) + status/iter (2) + `ref_n` (1) = 13 against the
/// 12 that three targets hold. Mode 2 does not need to store full `z` (it is reconstructible as
/// `reference[ref_n] + δz`), which frees one target — but the two floatexp exponents still compete
/// for a single free channel, and they cannot share one: an f32 holds integers exactly only to 2^24,
/// so two fields get 12 bits each, while at 1e1105 the binary exponent is already ≈ −3670 and needs
/// 13. Hence four targets, 64 bytes/sample.
///
/// Separate from [`chunking_available`] on purpose: a device that can do the 48-byte direct/mode-0
/// path but not 64 keeps that path and loses only this one, rather than losing both.
pub fn chunking_mode2_available(device: &wgpu::Device) -> bool {
    device.limits().max_color_attachment_bytes_per_sample >= 64
}

/// Storage buffers the renderer binds in one shader stage: the iteration pass's reference orbit and
/// counters, the color pass's two. A device that offers fewer cannot build the renderer (the app
/// checks before it tries, and says so: an OpenGL device asked for WebGL2's limits offered 0, the
/// 2026-11-08 laptop crash).
pub const STORAGE_BUFFERS_PER_STAGE: u32 = 2;

/// The live renderer with its pipelines built, by [`prepare_renderer`], for [`install_prepared_renderer`].
pub struct PreparedRenderer(Renderer);

/// Build the live renderer: its pipelines are most of start-up's time, seconds when the driver's
/// shader cache is cold (10 s on the RTX 3080 and the RX 6800 XT after an update). Any thread but
/// OpenGL's may call it (see [`compile_custom_async`]), so the window can show itself meanwhile.
/// The product-fusion probe ([`detect_product_fusion`]) must have run on this device first.
pub fn prepare_renderer(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> PreparedRenderer {
    PreparedRenderer(Renderer::new(device, queue, format))
}

/// Give the window the renderer [`prepare_renderer`] built: from here on its paint callbacks draw.
pub fn install_prepared_renderer(render_state: &egui_wgpu::RenderState, prepared: PreparedRenderer) {
    render_state.renderer.write().callback_resources.insert(prepared.0);
}

/// A custom formula's pipelines, compiled off the render thread by [`compile_custom_async`].
pub struct PreparedCustom(CustomPipelines);

impl PreparedCustom {
    /// The shader key the pipelines were built from (`CustomShader::key`).
    pub fn key(&self) -> u64 {
        self.0.key
    }
}

/// The live renderer's whole-frame iterate pipeline for one precision mode, lent with the bind-group
/// layout it was built against, so the start-up speed probe can time passes through it
/// ([`render_iter_probe`]) instead of compiling its own.
#[derive(Clone)]
pub struct LiveIterPipeline {
    pub(crate) pipeline: wgpu::RenderPipeline,
    pub(crate) iter_bgl: wgpu::BindGroupLayout,
}

/// [`LiveIterPipeline`] for `mode` (the half that serves it where the pipelines are split by
/// precision mode, `iter_split`); `None` before the renderer is installed.
pub fn live_iter_pipeline(render_state: &egui_wgpu::RenderState, mode: u32) -> Option<LiveIterPipeline> {
    let guard = render_state.renderer.read();
    let r = guard.callback_resources.get::<Renderer>()?;
    Some(LiveIterPipeline { pipeline: r.iter_pipeline.for_mode(mode).clone(), iter_bgl: r.iter_bgl.clone() })
}

/// Compile `shader`'s pipelines on a worker thread, against the live renderer's own bind-group
/// layouts, and deliver them on the returned channel. The render thread otherwise builds them on
/// the first frame that draws the formula — ~0.8 s on the RTX 3080 before mode 2 (`fs_iterate`,
/// the chunk pass and its resolve; design/custom-formulas.md §5.1), more with the floatexp chunk
/// pair, a frozen window on every Apply. Another parameter value is the same module, compiled once
/// ([`custom_ready`]). `None` when the renderer is not installed yet, on OpenGL (see
/// the body), or the thread could not start (the render thread's own build still covers it).
pub fn compile_custom_async(
    render_state: &egui_wgpu::RenderState,
    shader: std::sync::Arc<custom::CustomShader>,
) -> Option<std::sync::mpsc::Receiver<PreparedCustom>> {
    // ⛔Not on OpenGL. wgpu's OpenGL backend holds one context behind a lock for every call and
    // PANICS when a thread waits more than a second for it (wgpu-hal 24, CONTEXT_LOCK_TIMEOUT_SECS),
    // and a worker linking these pipelines holds it for seconds on a slow driver: on Intel HD
    // Graphics 4400 the UI walk's formula-apply-async step died with "Could not lock adapter
    // context" (2026-11-10). There the render thread compiles them, as with no renderer installed
    // (the app's update, `prepare_custom_now`: 2.6 s on that card, a frozen window but no crash).
    if render_state.adapter.get_info().backend == wgpu::Backend::Gl {
        return None;
    }
    let (iter_bgl, state_bgl, state_bgl4) = {
        let guard = render_state.renderer.read();
        let r = guard.callback_resources.get::<Renderer>()?;
        (r.iter_bgl.clone(), r.state_bgl.clone(), r.state_bgl4.clone())
    };
    let device = render_state.device.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("fd-custom-compile".into())
        .spawn(move || {
            let _ = tx.send(PreparedCustom(CustomPipelines::new(&device, &iter_bgl, &state_bgl, &state_bgl4, &shader)));
        })
        .ok()?;
    Some(rx)
}

/// Whether the renderer already holds `shader`'s pipelines: it drew this formula last, with
/// whatever parameter values.
pub fn custom_ready(render_state: &egui_wgpu::RenderState, shader: &custom::CustomShader) -> bool {
    let guard = render_state.renderer.read();
    guard.callback_resources.get::<Renderer>().is_some_and(|r| r.custom.as_ref().map(|p| p.key) == Some(shader.key))
}

/// Make sure the renderer holds `shader`'s pipelines, compiling them HERE, on the caller's thread,
/// if it does not — `true` when it compiled. For the ways into a custom formula that switch the
/// view at once (a saved session, a view file, `--formula`): the app calls this in its update and
/// knows the time was a compile, where the paint callback's own fallback build is an unexplained
/// ~1.4 s frame that the live renderer's stall guards read as a GPU pass in the lethal band.
pub fn prepare_custom_now(render_state: &egui_wgpu::RenderState, shader: &custom::CustomShader) -> bool {
    let layouts = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else { return false };
        if r.custom.as_ref().map(|p| p.key) == Some(shader.key) {
            return false;
        }
        (r.iter_bgl.clone(), r.state_bgl.clone(), r.state_bgl4.clone())
    };
    let built = CustomPipelines::new(&render_state.device, &layouts.0, &layouts.1, &layouts.2, shader);
    if let Some(r) = render_state.renderer.write().callback_resources.get_mut::<Renderer>() {
        r.custom = Some(built);
    }
    true
}

/// Make sure the live renderer holds `hook`'s color pipeline, building it HERE, on the caller's
/// thread, if it does not: `true` when it built. The app calls this in its update when the hook
/// changes (a load, a save of the file), so the paint callback never compiles. A color-only module:
/// milliseconds, not the iterate pipelines' seconds.
pub fn prepare_color_hook_now(render_state: &egui_wgpu::RenderState, hook: &color_hook::ColorHook) -> bool {
    let (layout, format) = {
        let guard = render_state.renderer.read();
        let Some(r) = guard.callback_resources.get::<Renderer>() else { return false };
        if r.hook.as_ref().map(|p| p.key) == Some(hook.key) {
            return false;
        }
        (r.color_layout.clone(), r.target_format)
    };
    let built = HookPipeline::new(&render_state.device, &layout, format, hook);
    if let Some(r) = render_state.renderer.write().callback_resources.get_mut::<Renderer>() {
        r.hook = Some(built);
    }
    true
}

/// Hand pipelines from [`compile_custom_async`] to the renderer: the next frame that draws that
/// formula uses them instead of compiling. They replace the renderer's current custom pipelines,
/// so install them in the same update that switches the view to their formula.
pub fn install_custom(render_state: &egui_wgpu::RenderState, prepared: PreparedCustom) {
    if let Some(r) = render_state.renderer.write().callback_resources.get_mut::<Renderer>() {
        r.custom = Some(prepared.0);
    }
}

pub fn add_mandelbrot(painter: &egui::Painter, rect: egui::Rect, params: MandelbrotParams) {
    painter.add(egui_wgpu::Callback::new_paint_callback(rect, params));
}

