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
/// `--gputest`'s subgroup report (TODO PR-A3): offered, accepted as WGSL, and what a fragment pass
/// gets. Nothing in the renderer uses subgroups.
#[path = "harness/subgroups.rs"]
pub mod subgroups;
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
/// The step between neighboring pixels, measured on a finished picture.
mod pixel_step;

mod grid_tally;
pub use grid_tally::GridTally;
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
    /// A settle grid's count so far in `counters_buf` (`grid_tally`); `None` between grids.
    tally: Option<grid_tally::Tally>,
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
    /// The panel the texture's frame was drawn for (`MandelbrotParams::display_res`), which a frozen
    /// frame is fitted by when the panel has changed shape since (`held_fit`).
    last_panel: [u32; 2],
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
    /// How many times a pass has written this view's iteration texture.
    writes: u64,
    /// Which picture the texture last held whole, and whether it holds it still: what tells the
    /// palette browser and the method sheet that their thumbnails are out of date, and when they
    /// can be drawn again (`atlas::view_picture`).
    picture: ViewPicture,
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
    /// What this frame's `paint` draws around the hold snapshot ([`Under`]; set by `prepare`).
    under: Option<Under>,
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
    /// The panel the snapshot's frame was drawn for (its texture's `last_panel` when it was taken).
    panel: [u32; 2],
    /// The snapshot's count base (its texture's `last_count_base` when it was taken).
    count_base: u32,
    /// The snapshot's pixels were wholly the view the app named for them (`hold_stamp`) when it was
    /// taken: the display gate serves nothing else.
    stamp_ok: bool,
}

/// ⭐The live texture, drawn where the hold snapshot does not reach while a settle grid's tiles land in
/// it: a window made larger, or a view zoomed out, leaves the last picture in the middle, and what is
/// around it was filled with one color until the last tile (15 s and more for a grid of many tiles,
/// 2026-12-25), the tiles already there and unseen. Only a texture wholly of the view on screen.
struct Under {
    /// The live texture's planes with a color uniform of their own: placed as a live frame is.
    bg: wgpu::BindGroup,
    /// The snapshot's place on the panel ([`held_rect`]).
    place: [f32; 4],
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
    /// The workers' builds of the pipelines above the base, for the frames that wait for them and ahead
    /// of those that will ([`shader_builds`]).
    builds: std::sync::Arc<ShaderBuilds>,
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
    /// The pass that measures the step between neighboring pixels, created on the first still
    /// one-pass frame on a device that can run it (`pixel_step::available`).
    pixel_step: Option<pixel_step::PixelStep>,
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

mod pipelines;
pub use pipelines::*;

mod shader_builds;
pub use shader_builds::*;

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

mod shader_variants;
pub use shader_variants::*;

mod layouts;
pub(crate) use layouts::*;
pub use layouts::ViewPicture;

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
            builds: Default::default(),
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
            pixel_step: None,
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
            tally: None,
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
            last_panel: [0, 0],
            last_count_base: 0,
            last_cu: None,
            last_hook: None,
            writes: 0,
            picture: ViewPicture::default(),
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
            under: None,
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
    /// `panel`: the one it was drawn for.
    fn hold_of(&self, device: &wgpu::Device, color_bgl: &wgpu::BindGroupLayout, f: &AdoptFrame, panel: [u32; 2]) -> HoldState {
        let bg = make_color_bg(device, color_bgl, &self.color_uniform, &self.lut_buf, &f.iter, &f.aux);
        // A whole frame, checked on the worker and named by the app as it adopts it.
        HoldState { bg, size: [f.width, f.height], ss: f.ss, panel, count_base: f.count_base, stamp_ok: true }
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
            // app-side orbit-length cap (`orbit_len_cap_for`) leaves the rounded size landing exactly
            // on the limit. Measured: at 128 MiB and 1 GiB the buffer is exactly the limit; at
            // 768 MiB it rounds to 1 GiB (33% over) and at 640 MiB likewise (60% over). Some
            // Intel/Mesa stacks do report non-power-of-two limits, so the coincidence is not a
            // guarantee. ⛔A clamped buffer is shorter than what was asked for: whoever fills it must
            // clip to `orbit_cap` (`prepare`'s `put`), or the write past its end is that same panic.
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

