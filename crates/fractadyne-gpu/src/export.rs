//! Offscreen high-resolution export: render a whole frame (perturbation, all modes) to a
//! texture and read it back to the CPU. `render_export` (colored image), `render_iter` (raw
//! iteration data as EXR), and `color_iter_buffer` (color a CPU-side iteration buffer — the
//! glitch-correction path). Uses the shared pipeline/uniform scaffolding from the crate root.

use crate::{
    color_bind_group_layout, fullscreen_pipeline, iter_bind_group_layout, make_color_bg,
    make_iter_bg, make_iter_texture, make_orbit_buffer, shader_module,
    ColorUniforms, IterUniforms, RefOffset, Vignette, ITER_FORMAT,
};
use egui_wgpu::wgpu;
use std::sync::Arc;

/// The harnesses' ways into the renderer: harness code, filed under `src/harness/`, attached here
/// for this module's private passes and re-exported, so every caller names it as before.
#[path = "harness/export/testkit.rs"]
mod testkit;
pub use testkit::*;

const EXPORT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;

/// Failure modes of the offscreen GPU render / readback path. `Canceled`'s `Display` is exactly
/// `"canceled"` (load-bearing: callers may still string-compare it) and `Readback` folds the mpsc
/// / `map_async` readback failures — neither of which any caller distinguishes further.
#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    /// The caller's cancel flag was set mid-render (a tiled export aborts between tiles).
    #[error("canceled")]
    Canceled,
    /// A GPU buffer readback failed — the mpsc channel dropped or `map_async` reported an error.
    #[error("GPU readback failed: {0}")]
    Readback(String),
    /// The reference orbit + BLA (one storage-buffer binding) exceed this GPU's binding-size limit.
    /// Guards a pathological export (an interior reference at a very high iteration count) from
    /// panicking in `create_bind_group`; the caller shows this and the render is skipped.
    #[error("reference orbit too large for this GPU: {bytes} B exceeds the {limit} B storage-buffer binding limit (reduce iterations)")]
    OrbitTooLarge { bytes: u64, limit: u64 },
    /// The device was lost (or the readback callback was dropped without firing) while a bounded
    /// wait was polling for completion. Distinct from [`GpuError::Readback`] so a caller — export
    /// worker, shutdown, correction — can react to a lost device rather than folding it into a
    /// generic readback string. The unbounded `poll(Wait)` this replaced would have hung here.
    #[error("GPU device lost or wedged during readback")]
    DeviceLost,
    /// A bounded readback wait exceeded its deadline. Only produced when a caller passes an explicit
    /// deadline; the normal export/live paths pass none (a legitimate deep tile may take a long
    /// time, and capping the wait by time — rather than by cancellation or a real device-loss
    /// signal — would wrongly abort honest work).
    #[error("GPU readback exceeded its deadline")]
    Deadline,
    /// Zoom-video assembly could not make a frame: a strip missing from the window, or a window
    /// this GPU cannot hold (`assemble.rs`).
    #[error("zoom-video assembly: {0}")]
    Assembly(String),
    /// The self-test's slow-GPU guard refused a pass before submitting it (`dispatch_guard`): on
    /// this card it is priced past the limit one pass may take.
    #[error("not run: one pass would take up to {est_ms:.0} ms on this GPU, over the {limit_ms:.0} ms the self-test allows a pass")]
    TooSlowForThisGpu { est_ms: f64, limit_ms: f64 },
    /// A request with masses that would run in ONE pass per tile (a family without resumable passes,
    /// Burning Ship's, or a device without their state targets) at more iterations than one pass with
    /// masses may hold: its chain is latency bound (`masses_serial_ms`), so no tile size bounds it.
    #[error("not run: with masses this view's {iters} iterations would run in one pass, which holds at most {most} here (the family has no passes that split its iterations)")]
    MassesTooLong { iters: u32, most: u32 },
    /// A deep frame with mirrors or lenses whose reference came without its whole record after it
    /// ([`crate::optics_record_whole`]): its pixels would read zeros for the steps past its end.
    #[error("not run: the reference's record of what its orbit met is incomplete (an internal fault, please report it)")]
    OpticsRecordShort,
}

/// Guard the reference-orbit storage binding against the GPU's max binding size. The orbit and its
/// BLA tree share one storage buffer — `(orbit_len + bla_len) * 16` bytes — and an interior reference
/// at a very high `max_iter` can exceed `max_storage_buffer_binding_size` (128 MB default ⇒ ~932k
/// orbit samples once the BLA is included), which panics in `create_bind_group`. Returning an error
/// lets the export fail cleanly instead of crashing the app.
fn check_orbit_binding(device: &wgpu::Device, orbit_len: usize, bla_len: usize) -> Result<(), GpuError> {
    let bytes = (orbit_len + bla_len).max(1) as u64 * 16;
    let limit = device.limits().max_storage_buffer_binding_size as u64;
    if bytes > limit {
        return Err(GpuError::OrbitTooLarge { bytes, limit });
    }
    Ok(())
}

/// How a bounded GPU-completion wait ended. Every offscreen readback in this module resolves to one
/// of these instead of blocking forever inside `device.poll(Maintain::Wait)` + `Receiver::recv()`.
#[derive(Debug, PartialEq)]
pub(crate) enum ReadbackWait {
    /// The mapped buffer (or submitted work) completed successfully — proceed.
    Ready,
    /// The caller's cancel flag was observed set — unwind cleanly (shutdown / superseded export).
    Canceled,
    /// The optional deadline passed before completion. Only reachable when a deadline was supplied.
    Deadline,
    /// The `map_async`/submission callback was dropped without firing — the device was lost or the
    /// resource was destroyed under us. The unbounded wait this replaced would have hung here.
    DeviceLost,
    /// The callback fired with an error (a real map failure). Carried string is the wgpu message.
    MapError(String),
}

impl ReadbackWait {
    /// Fold a completed wait into the caller's `Result`. `Ready` → `Ok`; everything else is the
    /// matching terminal [`GpuError`]. Keeps the call sites to `wait.into_result()?`.
    pub(crate) fn into_result(self) -> Result<(), GpuError> {
        match self {
            ReadbackWait::Ready => Ok(()),
            ReadbackWait::Canceled => Err(GpuError::Canceled),
            ReadbackWait::Deadline => Err(GpuError::Deadline),
            ReadbackWait::DeviceLost => Err(GpuError::DeviceLost),
            ReadbackWait::MapError(s) => Err(GpuError::Readback(s)),
        }
    }
}

/// Spin `device.poll(Maintain::Poll)` until `check` returns a terminal outcome, honoring `cancel`
/// and `deadline` between polls. This is the one place the module waits on the GPU; both the
/// buffer-readback and submitted-work-done waits are expressed through it.
///
/// **Why not `Maintain::Wait`.** wgpu 24 has no *timed* wait, so a plain `poll(Wait)` on a lost or
/// wedged device blocks the calling worker thread forever — the exact hang the device-lost callback
/// in `main.rs` force-`exit(2)`s the whole process to escape (see its comment). Polling in a loop
/// keeps the wait cancellable and lets a dropped callback surface as [`ReadbackWait::DeviceLost`],
/// so the caller can fail the tile and unwind instead of hanging, and shutdown can reclaim the
/// worker.
///
/// **Latency.** The common case (small/fast readbacks — counters, timestamps, cheap tiles) is
/// caught during a short busy-poll window with ~zero added latency versus `Wait`; only a genuinely
/// long wait falls back to sleeping `POLL_STEP` between polls, which bounds CPU while a deep tile
/// finishes. Worst-case added latency over `Wait` is one `POLL_STEP`.
fn poll_until(
    device: &wgpu::Device,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    deadline: Option<std::time::Instant>,
    mut check: impl FnMut() -> Option<ReadbackWait>,
) -> ReadbackWait {
    // Busy-poll (no sleep) for this long so quick readbacks return with essentially no added
    // latency, then back off to sleeping to stop burning a core on a long deep tile.
    const SPIN_WINDOW: std::time::Duration = std::time::Duration::from_millis(2);
    const POLL_STEP: std::time::Duration = std::time::Duration::from_micros(200);
    let start = std::time::Instant::now();
    loop {
        let _ = device.poll(wgpu::Maintain::Poll);
        if let Some(outcome) = readback_step(&mut check, cancel, deadline) {
            return outcome;
        }
        if start.elapsed() < SPIN_WINDOW {
            std::hint::spin_loop();
        } else {
            std::thread::sleep(POLL_STEP);
        }
    }
}

/// One poll iteration's terminal decision, factored out of [`poll_until`]'s loop so the
/// completion / cancel / deadline PRECEDENCE is unit-testable without a GPU device. Order is
/// load-bearing: a completed readback (or a real map error / lost-callback signal from `check`) is
/// reported even when cancel is also set — a finished result must never be discarded as "canceled".
/// `None` = nothing terminal yet, keep polling.
fn readback_step(
    check: &mut impl FnMut() -> Option<ReadbackWait>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    deadline: Option<std::time::Instant>,
) -> Option<ReadbackWait> {
    use std::sync::atomic::Ordering::Relaxed;
    if let Some(outcome) = check() {
        return Some(outcome);
    }
    // Cancellation and device-loss take precedence over the (usually absent) time deadline.
    if cancel.is_some_and(|c| c.load(Relaxed)) {
        return Some(ReadbackWait::Canceled);
    }
    if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
        return Some(ReadbackWait::Deadline);
    }
    None
}

/// Map a readback channel's `try_recv` to a terminal [`ReadbackWait`] (or `None` = not ready).
/// Factored out of [`await_readback`] so the device-loss (dropped-callback → `Disconnected`) and
/// map-error mappings are unit-testable without a device.
fn recv_readback_outcome(
    r: Result<Result<(), wgpu::BufferAsyncError>, std::sync::mpsc::TryRecvError>,
) -> Option<ReadbackWait> {
    match r {
        Ok(Ok(())) => Some(ReadbackWait::Ready),
        Ok(Err(e)) => Some(ReadbackWait::MapError(e.to_string())),
        // Sender dropped without sending = the callback was discarded (device lost / buffer gone).
        // A real completion always delivers its `Ok`/`Err` value first, so we never miss it here.
        Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(ReadbackWait::DeviceLost),
        Err(std::sync::mpsc::TryRecvError::Empty) => None,
    }
}

/// Bounded wait for a mapped-buffer readback: poll until the `map_async` callback delivers `rx`'s
/// result (or the wait is canceled / deadlined / the device is lost). Replaces
/// `device.poll(Maintain::Wait); rx.recv()`.
pub(crate) fn await_readback(
    device: &wgpu::Device,
    rx: &std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    deadline: Option<std::time::Instant>,
) -> ReadbackWait {
    poll_until(device, cancel, deadline, || recv_readback_outcome(rx.try_recv()))
}

/// Bounded barrier: wait until all queue-submitted work so far has completed, without a readback
/// buffer. Replaces a bare `device.poll(Maintain::Wait)` used only to fence between passes
/// (per-chunk-window timing barriers). Uses `Queue::on_submitted_work_done` as the completion
/// signal so it is cancellable and device-loss-aware like [`await_readback`].
pub(crate) fn await_submitted(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    deadline: Option<std::time::Instant>,
) -> ReadbackWait {
    let (tx, rx) = std::sync::mpsc::channel();
    queue.on_submitted_work_done(move || {
        let _ = tx.send(());
    });
    poll_until(device, cancel, deadline, || match rx.try_recv() {
        Ok(()) => Some(ReadbackWait::Ready),
        Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(ReadbackWait::DeviceLost),
        Err(std::sync::mpsc::TryRecvError::Empty) => None,
    })
}

/// Everything needed to render one frame offscreen at an arbitrary resolution.
/// Mirrors the live view's parameters (the app fills it from the current view).
#[derive(Clone)]
pub struct ExportRequest {
    pub width: u32,
    pub height: u32,
    pub ss: u32,
    /// Complex span *mantissa* (`span · 2^-delta_exp`, O(1)) — see [`fractadyne_core::GpuScale`].
    pub span_mantissa: fractadyne_core::SpanMantissa,
    pub center: [f32; 4],
    pub ref_offset: RefOffset,
    pub delta_exp: i32,
    /// Series-approximation skip (0 = none) + order-3 coeffs (complex df32 mantissa × 2^exp).
    pub sa_skip: u32,
    /// 1 = flag Pauldelbrot-glitched pixels with a `-2` sentinel in the iteration texture's `r`
    /// channel (multi-reference correction passes read this back). 0 for normal rendering.
    pub glitch_on: u32,
    /// Spotlight vignette (guided-tour exports); `on == 0` disables it.
    pub vignette: Vignette,
    pub sa_a: [f32; 4],
    pub sa_a_exp: i32,
    pub sa_b: [f32; 4],
    pub sa_b_exp: i32,
    pub sa_c: [f32; 4],
    pub sa_c_exp: i32,
    /// THE RENORMALIZED STEP for this reference and view ([`crate::Renorm`]; default = off).
    pub rn: crate::Renorm,
    /// The u-space BLA ([`fractadyne_core::renorm_bla_gpu`]) for `rn`; empty = plain u-steps.
    pub rn_bla: Arc<Vec<[f32; 4]>>,
    /// Where the texels go: the affine grid (default), or an exponential-map strip
    /// ([`crate::StripMap`]; `--render-expmap`).
    pub map: crate::StripMap,
    pub julia_c: [f32; 4],
    pub orbit: Arc<Vec<[f32; 4]>>,
    pub orbit_len: u32,
    /// A Julia view's critical orbit ([`crate::MandelbrotParams::crit`]); empty = none.
    pub crit: Arc<Vec<[f32; 4]>>,
    /// BLA tree (flattened) appended after the orbit; `bla_on = 1` enables the traversal.
    pub bla: Arc<Vec<[f32; 4]>>,
    pub bla_on: u32,
    /// The masses' momentum's `V` samples ([`crate::MandelbrotParams::masses_v`]), where the tree
    /// would go; empty = none.
    pub masses_v: Arc<Vec<[f32; 4]>>,
    pub max_iter: u32,
    pub mode: u32,
    pub formula: u32,
    /// A custom formula's generated shader module ([`crate::custom::build`]), rendered with
    /// `formula == fractadyne_core::formula::CUSTOM` in direct mode (1). `None` for the built-ins.
    pub custom: Option<Arc<crate::custom::CustomShader>>,
    /// A coloring hook ([`crate::color_hook`], coloring plan B10) the color pass colors through,
    /// and its parameters `p1`..`p4`. `None` for the method's own colors.
    pub color_hook: Option<Arc<crate::color_hook::ColorHook>>,
    pub hook_params: [f32; 4],
    /// The palette's Wrap (`Wrap::gpu_id`) and Steps (0: none), coloring plan C2.
    pub wrap: u32,
    pub steps: f32,
    /// The band texture — see `MandelbrotParams::band_texture`.
    pub band_texture: crate::BandTexturing,
    /// The statistic layer — see `MandelbrotParams::stat_layer`.
    pub stat_layer: crate::StatLayering,
    /// The statistic bump — see `MandelbrotParams::stat_bump`.
    pub stat_bump: crate::StatBump,
    /// The gloss — see `MandelbrotParams::stat_gloss`.
    pub stat_gloss: crate::StatGloss,
    /// The statistics' fit to the picture — see `MandelbrotParams::stat_fit`. A frame from the live
    /// view takes the screen's fit; an offline render measures its own picture first (the app's
    /// `fit_layer_to_frame`).
    pub stat_fit: crate::StatFits,
    /// Where the export's iterate bins the statistics' histograms ([`crate::CTR_STAT_HIST`], in
    /// `ExportResult::counters`); none by default. For a check of the live view's readings
    /// against a frame's own values (the self-test's `stat-layer-fit`).
    pub stat_hist: crate::StatHistRange,
    /// The angle colorings — see `MandelbrotParams::angle`.
    pub angle: crate::AngleColoring,
    /// Edge shading (coloring plan C3).
    pub edge: crate::EdgeShade,
    /// Equipotential lines (coloring plan C10).
    pub grid: crate::GridLines,
    /// The relief light's surface and highlight (coloring plan C5).
    pub relief: crate::ReliefLight,
    pub julia: u32,
    pub cycle: f32,
    pub offset: f32,
    /// Palette-range mapping: 0 = linear (`cycle`/`offset` alone), 1 = log about `norm_lo`.
    pub norm_mode: u32,
    pub norm_lo: f32,
    /// A dissolve from another palette map ([`crate::PaletteFade`]); none for an export.
    pub palette_fade: crate::PaletteFade,
    /// The map's histogram equalization ([`crate::Equalize`], coloring plan C6); none by default.
    pub equalize: Option<crate::Equalize>,
    /// Analytic palette anti-aliasing ([`crate::PaletteAa`]; `palette_box` in the shader). `Off` =
    /// point sample. Set identically to the live path so an export matches the view.
    pub aa_palette: crate::PaletteAa,
    /// The progressive supersampling sample this render is, for a sample a second device renders
    /// ([`crate::MandelbrotParams::aa_sample`]); 0 for an export.
    pub aa_sample: u32,
    /// The baked palette LUT and its fetch mode — see [`crate::RenderParams::lut`].
    /// ⚠Both `ColorU` definitions consume this; an export that kept the old shape would silently
    /// render through a different palette than the live view.
    pub lut: Arc<Vec<[f32; 4]>>,
    pub lut_smooth: bool,
    pub light: u32,
    pub light_angle: f32,
    pub light_height: f32,
    pub de_on: u32,
    pub de_strength: f32,
    pub de_width: f32,
    pub de_phase: f32,
    /// The method the color pass shows (`ColorMethod::gpu_id`).
    pub color_method: u32,
    /// The orbit statistics the iteration accumulates — see `MandelbrotParams::orbit_stats`; the
    /// iteration takes this and what `color_method` reads ([`Self::iter_stats`]).
    pub orbit_stats: fractadyne_core::coloring::StatSet,
    pub stripe_freq: f32,
    /// Stripe average over the tail only — see `MandelbrotParams::stripe_tail`.
    pub stripe_tail: bool,
    pub stripe_tail_len: u32,
    /// The orbit's shape's kind — see `MandelbrotParams::shape_kind`.
    pub shape_kind: fractadyne_core::coloring::ShapeKind,
    pub trap_type: u32,
    /// Where the trap sits, turned and sized — see `MandelbrotParams::trap_place`.
    pub trap_place: fractadyne_core::coloring::TrapPlace,
    /// The inside's own trap — see `MandelbrotParams::trap_in`.
    pub trap_in: Option<(fractadyne_core::coloring::TrapType, fractadyne_core::coloring::TrapPlace)>,
    /// The view's trap outline (coloring plan F4, part 4), when a trap of the render measures from it.
    pub outline: Option<std::sync::Arc<crate::OutlineGpu>>,
    /// The trap's tail — see `MandelbrotParams::trap_tail`.
    pub trap_tail: u32,
    pub aa_filter: u32,
    pub interior_col: [f32; 4],
    /// What else may color the inside (coloring plan B5); the default, the method's own interior.
    pub interior: crate::InteriorShade,
    /// Per-tile nominal-work cap (`tile²·ss²·max_iter`) overriding the default `TILE_WORK_BUDGET`.
    /// `None` keeps the export default; a smaller value forces smaller tiles so no single GPU
    /// submission runs long enough to trip the OS watchdog. The offline tour path sets this
    /// (a shallow keyframe asking millions of iterations would otherwise issue one multi-second
    /// dispatch and lose the device — the live path bounds this via `fe_budget`, the tour didn't).
    /// With occupancy-sized tiles (`OCC_TILE_SAMPLES`) it bounds each chunk DISPATCH instead.
    pub work_budget: Option<u64>,
    /// The wall each pass is sized for, ms: `None` = the export's own sizing (step-bounded passes
    /// for [`STEP_TARGET_MS`], chunk windows held between `CHUNK_CHEAP_MS` and `CHUNK_HOT_MS`, the
    /// tile work budget where the iterate cannot chunk). The live view's second device sets it short
    /// for its settle samples (`WORKER_PASS_MS`): one pass is one draw the GPU does not interrupt, so
    /// on a card that also draws the window or the desktop a long pass holds up their presents.
    /// Where the passes split never changes a pixel (step caps and chunk windows), so neither does
    /// this.
    pub pass_ms: Option<f64>,
    /// Sub-pixel sample offset in DISPLAY pixels (`[0, 0]` = pixel centers), as the live view's
    /// `MandelbrotParams::jitter` — the progressive-supersampling sample position, so a sample
    /// rendered here on another device lands where the live view would place it. Honored by
    /// [`render_export`] (each tile's `px_offset` = its origin + `jitter · ss`, in texels).
    pub jitter: [f32; 2],
    /// The view's rotation, degrees, positive turning the picture counterclockwise
    /// ([`crate::MandelbrotParams::rotation`]). 0: unturned.
    pub rotation: f64,
    /// The cycle a Julia view's inside settles onto, or the parameter plane's
    /// ([`crate::MandelbrotParams::basin`]).
    pub basin: Option<crate::Basin>,
    /// The early stop for a Julia view's inside ([`crate::MandelbrotParams::cycle_stop`]).
    pub cycle_stop: Option<[f64; 3]>,
    /// The masses ([`crate::MandelbrotParams::masses`]): `None` or none active, the fractal's own
    /// step bit for bit ([`ExportRequest::masses_pipelines`]).
    pub masses: Option<fractadyne_core::masses::Masses>,
    /// Test hook: the largest tile side, output px, the tiled loops may use. `None` in production.
    /// The selftest's tile-loop cases pin the pre-occupancy tile with it, so a 220-px frame still
    /// runs several tiles — a single tile cannot exercise cross-tile state or mix entry points.
    pub tile_px_max: Option<u32>,
    /// How far below its value each escape count is stored ([`crate::CountBase`], coloring plan
    /// D2): `Auto` (the default) lets [`render_export`] and [`render_lanes`] measure the frame
    /// first when its counts can pass [`crate::COUNT_BASE_MIN`]; the raw planes read `Auto` as 0.
    pub count_base: crate::CountBase,
}

impl ExportRequest {
    /// The base this request's passes store the counts at: a `Fixed` one, or 0 for `Auto` (which
    /// [`render_export`] and [`render_lanes`] resolve before any pass runs).
    pub fn count_base_fixed(&self) -> u32 {
        match self.count_base {
            crate::CountBase::Fixed(b) if self.count_base_applies() => b,
            _ => 0,
        }
    }

    /// Whether this frame's counts may be stored less a base (coloring plan D2): the Smooth method,
    /// whose colors are the count's value, with a built-in escape-time formula (a custom formula's
    /// module writes its own count, and Newton's is a count of steps to a root), no coloring hook
    /// (its code reads the count as it is), on the affine grid (a zoom-video strip keeps its exact
    /// count in lanes of its own). Anywhere else the count is stored as it always was.
    pub fn count_base_applies(&self) -> bool {
        self.color_method == fractadyne_core::coloring::ColorMethod::Smooth.gpu_id()
            && self.custom.is_none()
            && self.color_hook.is_none()
            && self.formula != fractadyne_core::formula::NEWTON
            && self.map.mode == 0
    }

    /// `(offset, lo, fade offset, fade lo)`: the palette map's and the dissolve's, for the counts as
    /// this request's passes store them ([`Self::count_base_fixed`], [`crate::count_rebased_map`];
    /// an equalized map is one the shader equalizes, `eq_words`). Base 0: the request's own words.
    pub(crate) fn count_map_words(&self) -> (f32, f32, f32, f32) {
        let b = self.count_base_fixed();
        let eq = |e: Option<&crate::Equalize>| e.is_some_and(|e| e.share > 0.0 && e.sweeps > 0.0);
        let (o, lo) = crate::count_rebased_map(self.norm_mode, eq(self.equalize.as_ref()), self.cycle, self.offset, self.norm_lo, self.wrap, b);
        let f = &self.palette_fade;
        let (fo, flo) = crate::count_rebased_map(f.mode, eq(f.equalize.as_ref()), f.cycle, f.offset, f.lo, self.wrap, b);
        (o, lo, fo, flo)
    }

    /// What this frame's iteration accumulates ([`crate::iter_stats`]).
    pub fn iter_stats(&self) -> fractadyne_core::coloring::StatSet {
        crate::iter_stats(self.orbit_stats, self.color_method)
    }

    /// Whether the picture reads the final angle beside its method (coloring plan D1): the angle
    /// colorings, or rays that are drawn (with a distance estimate).
    pub fn draws_angle(&self) -> bool {
        self.angle.draws() || (self.grid.rays && self.grid.draws() && crate::aa_ln_p(self.formula) > 0.0)
    }

    /// Whether this request's color pass needs Binary decomposition and the rays compiled in
    /// ([`crate::angle_lines`], of the words [`color_uniforms_for`] gives its uniforms).
    pub(crate) fn angle_lines(&self) -> bool {
        crate::angle_lines(self.angle.gpu_binary(), self.grid.gpu_on())
    }

    /// Which trap shapes this request's iterate pipeline needs compiled in ([`crate::trap_tier`]).
    pub fn trap_tier(&self) -> fractadyne_core::coloring::TrapTier {
        crate::trap_tier(self.iter_stats(), self.trap_type, self.trap_place, self.trap_in)
    }

    /// Whether this request's iterate pipelines need the period's walk compiled in (`PERIOD_WALK`,
    /// coloring plan D3), as [`crate::MandelbrotParams::period_walk`] says for a live frame: its inside
    /// colored by the period or by the parameter plane's basins, on the fixed module.
    pub fn period_walk(&self) -> bool {
        self.walks_period() && self.custom.is_none()
    }

    /// Whether this request's iterate pipelines need the orbit's shape compiled in (`SHAPE`, coloring
    /// plan F3), as [`crate::MandelbrotParams::shape_pipelines`] says for a live frame.
    pub fn shape_pipelines(&self) -> bool {
        self.iter_stats()
            .has(fractadyne_core::coloring::Stat::Shape)
    }

    /// Whether this request's iterate pipelines need the masses' term compiled in (`MASSES`,
    /// design/masses.md), as [`crate::MandelbrotParams::masses_pipelines`] says for a live frame.
    /// ⛔Such a request iterates its tiles in one pass each: the chunk passes have no term
    /// ([`crate::chunk_constants`]).
    pub fn masses_pipelines(&self) -> bool {
        self.masses.as_ref().is_some_and(fractadyne_core::masses::Masses::active) && self.custom.is_none()
    }

    /// Which of the masses' terms this request's pipelines compile in ([`crate::MassTerm`]).
    pub fn mass_term(&self) -> crate::MassTerm {
        crate::MassTerm::of(self.masses.as_ref(), self.custom.is_some(), self.mode)
    }

    /// What one of this request's steps costs in the card's direct steps for its masses
    /// ([`masses_direct_steps`]): 1 without.
    pub fn masses_weight(&self) -> f64 {
        if self.masses_pipelines() {
            masses_direct_steps(self.mode, self.masses.as_ref())
        } else {
            1.0
        }
    }

    /// Whether an interior pixel's period is found ([`crate::MandelbrotParams::walks_period`]).
    pub fn walks_period(&self) -> bool {
        self.interior.shading.walks() || self.basin.is_some_and(|b| b.plane)
    }

    /// Whether its custom formula's settled orbits write their lanes ([`crate::settled_lanes`]).
    pub fn settled_lanes(&self) -> bool {
        crate::settled_lanes(self.custom.as_deref(), self.interior.shading)
    }

    /// Whether the trap's tail reaches the shader: set, and the trap accumulated, the rule of
    /// [`crate::trap_tail_row`]. ⛔Never the setting alone: a tail left on from an Orbit trap drawing
    /// stays in the request whatever the method, and a period frame that chose its passes by it took
    /// the plain windows, which keep no repeat check, and drew its inside black (main 8485,
    /// 2026-12-12).
    pub fn trap_tail_on(&self) -> bool {
        self.trap_tail != 0 && self.iter_stats().has(fractadyne_core::coloring::Stat::Trap)
    }

    /// ⭐A trap frame whose tiles iterate in windows (2026-12-03, local plan trap-windows-2026-12-03):
    /// the trap is the only statistic accumulated as the orbit runs, so a chunk pass carries its
    /// running values in the fourth state target (`CHUNK_AUX` in the shader). Such a frame was one
    /// dispatch a tile over every iteration, and one pixel's chain bounded the pass whatever the tile's
    /// area: an outline's worst step cost ~14 us of it on an RTX 3080, ~1.4 s a trap at 100,000
    /// iterations, and a headless render lost the device. Not with the trap's tail (the single pass
    /// works its end out in closed form where it finds an orbit's repeat, which a pass split elsewhere
    /// finds later), a custom formula (its module replaces the chunk bodies), or the inside's own trap
    /// and the basins together (one slot for both; the app never has both).
    pub fn trap_chunks(&self) -> bool {
        self.iter_stats().accumulates_trap_alone()
            && !self.trap_tail_on()
            && self.custom.is_none()
            && !(self.trap_in.is_some() && self.basin.is_some())
    }

    /// A frame whose inside is colored by the period (coloring plan D3) iterates in windows through
    /// the same four-target passes as a trap frame: their fourth target keeps the repeat check
    /// between passes (`chunk_exp_kept` in the shader), which three targets have no room for, and a
    /// cycle longer than one pass is found as the single pass finds it. Direct and df32 only (mode 2
    /// has no repeat check and no period), not a custom formula's, and not with the trap's tail
    /// ([`Self::trap_tail_on`]).
    pub fn period_chunks(&self) -> bool {
        self.walks_period()
            && self.mode != 2
            && self.custom.is_none()
            && !self.trap_tail_on()
            && (!self.iter_stats().accumulates() || self.iter_stats().accumulates_trap_alone())
    }

    /// Whether this request's windows run through the four-target passes: a trap frame's
    /// ([`Self::trap_chunks`]) or a period frame's ([`Self::period_chunks`]).
    pub fn aux_chunks(&self) -> bool {
        self.trap_chunks() || self.period_chunks()
    }

    /// The traps one step measures, each as its scan's worst count of segments: an outline's longest
    /// cell list, 0 for any other shape (an outline without one measures as the point).
    fn trap_scans(&self) -> impl Iterator<Item = u32> + '_ {
        use fractadyne_core::coloring::TrapType;
        let longest = self.outline.as_deref().map_or(0, |o| o.longest);
        let scan = move |gpu_id: u32| if gpu_id == TrapType::Outline.gpu_id() { longest } else { 0 };
        let outside = self.iter_stats().has(fractadyne_core::coloring::Stat::Trap).then(|| scan(self.trap_type));
        let inside = self.trap_in.map(|(t, _)| scan(t.gpu_id()));
        outside.into_iter().chain(inside)
    }

    /// The most one iteration of a trap frame's chunk pass may cost along ONE pixel's chain, ms: what
    /// opens its first window (`ChunkPricer::with_serial`). The plain floor (`CHUNK_SERIAL_FLOOR_IPMS`)
    /// and each trap's worst: `TRAP_SEG_SERIAL_MS` a segment of an outline's longest list, else
    /// `TRAP_SHAPE_SERIAL_MS`.
    pub(crate) fn trap_serial_ms(&self) -> f64 {
        1.0 / CHUNK_SERIAL_FLOOR_IPMS
            + self
                .trap_scans()
                .map(|n| if n > 0 { f64::from(n) * TRAP_SEG_SERIAL_MS } else { TRAP_SHAPE_SERIAL_MS })
                .sum::<f64>()
    }

    /// The most one iteration with this request's masses may cost along ONE pixel's chain, ms
    /// ([`masses_serial_ms`]); 0 without.
    pub(crate) fn masses_serial_ms(&self) -> f64 {
        if self.masses_pipelines() {
            masses_serial_ms(self.mode, self.masses.as_ref())
        } else {
            0.0
        }
    }

    /// What a chunk pass's first window opens from (`ChunkPricer::with_serial`): a trap frame's
    /// traps ([`Self::trap_serial_ms`]) and the masses, whichever costs more along one chain.
    pub(crate) fn chunk_serial_ms(&self, trap: bool) -> f64 {
        let traps = if trap { self.trap_serial_ms() } else { 0.0 };
        traps.max(self.masses_serial_ms())
    }

    /// ⛔The guard for a request with masses that runs WHOLE (`chunked` false: one pass per tile over
    /// every iteration): `Err` when one pixel's chain could pass [`CHUNK_HOT_MS`] at
    /// [`masses_serial_ms`], whatever the tile. Without masses, or chunked, nothing to guard.
    pub(crate) fn masses_whole_guard(&self, chunked: bool) -> Result<(), GpuError> {
        let serial = self.masses_serial_ms();
        if chunked || serial <= 0.0 {
            return Ok(());
        }
        let most = (CHUNK_HOT_MS / serial) as u32;
        if self.max_iter > most {
            return Err(GpuError::MassesTooLong {
                iters: self.max_iter,
                most,
            });
        }
        Ok(())
    }

    /// The card's measured cost of one pixel-step in this request's mode (`card_step_ms`), with the
    /// most a trap frame's traps add to it: `TRAP_SEG_STEPS` of the card's direct steps a segment of an
    /// outline's longest list, else `TRAP_SHAPE_STEPS`. Plain where the frame does not chunk its trap.
    pub(crate) fn card_step_ms_priced(&self, trap: bool) -> Option<f64> {
        // With masses, the card's direct step times what one of theirs costs in it (`masses_weight`),
        // and every trap's extra: the mode's own measured step may be a BLA frame's, far below the
        // full steps a frame with masses runs (design/masses.md §13).
        if self.masses_pipelines() {
            let direct = card_step_ms(1)?;
            let traps: f64 = self
                .trap_scans()
                .map(|n| {
                    if n > 0 {
                        f64::from(n) * TRAP_SEG_STEPS
                    } else {
                        TRAP_SHAPE_STEPS
                    }
                })
                .sum();
            return Some(direct * (self.masses_weight() + traps));
        }
        let c = card_step_ms(self.mode)?;
        if !trap {
            return Some(c);
        }
        let direct = card_step_ms(1).unwrap_or(c);
        let steps: f64 = self.trap_scans().map(|n| if n > 0 { f64::from(n) * TRAP_SEG_STEPS } else { TRAP_SHAPE_STEPS }).sum();
        Some(c + steps * direct)
    }

    /// What goes right after the orbit: the masses' momentum's `V` samples, or else the BLA tree
    /// ([`crate::MandelbrotParams`]'s `after_orbit`: a frame with momentum takes no tree).
    fn after_orbit(&self) -> &[[f32; 4]] {
        if self.masses_v.is_empty() {
            self.bla.as_slice()
        } else {
            self.masses_v.as_slice()
        }
    }

    /// Where the trap outline starts in the reference buffer ([`Self::upload_reference`]): last.
    fn outline_base(&self) -> usize {
        let rn_bla = if self.rn_bla_k() > 0 { self.rn_bla.len() } else { 0 };
        self.orbit.len() + self.after_orbit().len() + rn_bla + self.crit_span()[1] as usize
    }

    /// The outline's uniform row ([`crate::outline_row`]).
    fn outline_row(&self) -> [u32; 4] {
        crate::outline_row(self.outline_base(), self.outline.as_deref(), true)
    }

    /// The modes of this request's round drums with two modes ([`crate::drum_table_modes`]).
    fn drum_table_modes(&self) -> [Option<([u32; 2], [u32; 2])>; 2] {
        crate::drum_table_modes(
            self.trap_type,
            self.trap_place,
            self.trap_in,
            self.iter_stats().has(fractadyne_core::coloring::Stat::Trap),
        )
    }

    /// Where their radial tables start in the reference buffer: after the outline, last.
    fn drum_tables_base(&self) -> usize {
        self.outline_base() + self.outline.as_deref().map_or(0, |o| o.data.len())
    }

    /// The reference storage buffer: the orbit, its BLA tree from index `orbit.len()`, then the
    /// u-space tree ([`Self::rn_uniform`] points the shader at it), then a Julia view's critical
    /// orbit ([`Self::crit_span`]; neither tree exists for one).
    fn upload_reference(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<wgpu::Buffer, GpuError> {
        let rn_bla: &[[f32; 4]] = if self.rn_bla_k() > 0 { self.rn_bla.as_slice() } else { &[] };
        let crit = self.crit_span();
        let outline = self.outline.as_deref().map_or(&[][..], |o| o.data.as_slice());
        // The two-mode round drums' radial tables after the outline (coloring plan §12, step 8).
        let tables = crate::drum_tables(self.drum_table_modes());
        let after = self.after_orbit();
        // ⛔A record cut short reads as zeros past its end: every pixel there loses its meetings.
        if self.mode != 1
            && self.mass_term().optics()
            && !crate::optics_record_whole(after, self.orbit.len(), self.masses.as_ref())
        {
            return Err(GpuError::OpticsRecordShort);
        }
        let tail = after.len() + rn_bla.len() + crit[1] as usize + outline.len() + tables.len();
        check_orbit_binding(device, self.orbit.len(), tail)?;
        let orbit_buf = make_orbit_buffer(device, (self.orbit.len() + tail).max(1) as u32);
        if !self.orbit.is_empty() {
            queue.write_buffer(&orbit_buf, 0, bytemuck::cast_slice(self.orbit.as_slice()));
        }
        if !after.is_empty() {
            let off = (self.orbit.len() * 16) as u64;
            queue.write_buffer(&orbit_buf, off, bytemuck::cast_slice(after));
        }
        if !rn_bla.is_empty() {
            let off = ((self.orbit.len() + after.len()) * 16) as u64;
            queue.write_buffer(&orbit_buf, off, bytemuck::cast_slice(rn_bla));
        }
        if crit[1] > 0 {
            let off = crit[0] as u64 * 16;
            queue.write_buffer(&orbit_buf, off, bytemuck::cast_slice(&self.crit[..crit[1] as usize]));
        }
        if !outline.is_empty() {
            queue.write_buffer(&orbit_buf, self.outline_base() as u64 * 16, bytemuck::cast_slice(outline));
        }
        if !tables.is_empty() {
            queue.write_buffer(
                &orbit_buf,
                self.drum_tables_base() as u64 * 16,
                bytemuck::cast_slice(tables.as_slice()),
            );
        }
        Ok(orbit_buf)
    }

    /// Where the critical orbit goes in this request's reference buffer ([`crate::crit_span`]). No
    /// device limit here: `upload_reference` checks the whole buffer against the binding
    /// (`check_orbit_binding`), and the uniform's words must not depend on the device.
    fn crit_span(&self) -> [u32; 2] {
        let rn_bla = if self.rn_bla_k() > 0 {
            self.rn_bla.len()
        } else {
            0
        };
        crate::crit_span(
            self.julia,
            self.orbit.len(),
            self.after_orbit().len() + rn_bla,
            self.crit.len(),
            u64::MAX,
        )
    }

    /// The uniform's fold row: mode 0's fold of this request's reference, `[fold_end, period]`
    /// (`ref_fold` in the crate root; zeros in any other mode, or when the reference does not
    /// repeat), then the critical orbit's `[crit_at, crit_len]` in any mode ([`Self::crit_span`]).
    pub fn ref_fold(&self) -> [u32; 4] {
        let fold = if self.mode != 0 { [0; 4] } else { crate::ref_fold(&self.orbit, self.orbit_len, self.max_iter) };
        let crit = self.crit_span();
        [fold[0], fold[1], crit[0], crit[1]]
    }

    /// `K` of the u-space tree, or 0 when there is none for this orbit (see [`crate::rn_bla_k`]).
    fn rn_bla_k(&self) -> u32 {
        crate::rn_bla_k(self.rn.len, self.orbit_len, self.rn_bla.len())
    }

    /// The renormalized step's uniform, pointing at the u-space tree [`Self::upload_reference`]
    /// placed after the BLA tree (relative to `orbit_len`, where the shader's BLA base is).
    pub(crate) fn rn_uniform(&self) -> crate::Renorm {
        let mut rn = self.rn;
        let k = self.rn_bla_k();
        rn.bla_k = k;
        rn.bla_off = if k > 0 {
            1 + (self.orbit.len() + self.after_orbit().len())
                .saturating_sub(self.orbit_len as usize) as u32
        } else {
            0
        };
        rn
    }

    /// Whether the resumable chunk pass may iterate this frame: the formula family's capability,
    /// and for a custom formula its own shader's — one with Fractint's sections (an init section,
    /// variables kept from step to step) has state the chunk pass neither starts nor carries.
    pub fn resumable(&self) -> bool {
        // With masses too (design/masses.md step 4): an export's chunk passes compile their term in
        // (`chunk_constants`), carry no derivative, and the resolve writes no distance for them. A
        // frame with masses is latency bound, so only its iteration windows bound a dispatch.
        fractadyne_core::formula::caps(self.formula).resumable_passes
            && self.custom.as_ref().is_none_or(|s| s.resumable)
    }
}

/// The actual `(width, height)` an export produced after clamping to the GPU's
/// max texture dimension, plus the effective supersampling used.
pub struct ExportResult {
    pub width: u32,
    pub height: u32,
    pub ss: u32,
    /// Linear RGBA, row-major, `width*height*4` floats.
    pub pixels: Vec<f32>,
    /// The count base the frame was stored at ([`crate::CountBase`], coloring plan D2): a raw
    /// plane's or a G-buffer's count lane holds each count less this; 0 = the counts themselves.
    pub count_base: u32,
    /// Pure-GPU iterate-pass time summed across tiles (ms; 0.0 when TIMESTAMP_QUERY is
    /// unavailable). Unconditional since D3.1 — the export throughput metric.
    pub iterate_ms: f64,
    /// Pure-GPU color-pass time summed across tiles (ms; 0.0 when unavailable).
    pub color_ms: f64,
    /// Shader event counters for the whole render (D3.3): indices `CTR_*` in the crate
    /// root — rebases, extended-sample decodes, glitch flags, BLA skips, max-iter
    /// exhaustions. All zero when the readback failed. **u64**: the GPU-side slots are u32
    /// atomics, but a deep multi-tile export accumulates billions of events — `render_export`
    /// zeroes + reads them PER TILE and sums into these u64s so the whole-render total does
    /// not wrap (a single tile stays well under u32 by the tile work budget).
    pub counters: [u64; crate::COUNTER_SLOTS],
    /// Longest single GPU submission this render made, wall-clock ms (chunked paths measure per
    /// iteration window; unchunked tiled paths report the whole tile incl. readback as an upper
    /// bound; 0.0 = not measured on this path). The TDR-forensics figure: a render that stayed
    /// bounded shows a few hundred ms here no matter how long it ran in total.
    pub max_dispatch_ms: f64,
    /// Largest work bound any one iterate dispatch of the tiled loops was given: `samples ×
    /// iteration window` (nominal) for window passes and unchunked tiles, `samples × step_cap`
    /// (pixel-steps) for the step-bounded mode-2 passes. 0 = not a tiled path. The selftest checks
    /// the step-bounded case against `STEP_MAX_PX_STEPS`, the ceiling that bounds those passes.
    pub max_dispatch_work: u64,
    /// Chunk passes the tiled loops issued, summed over tiles (0 = nothing chunked). Above
    /// `tiles_chunked` it proves some tile needed more than one pass, i.e. that a step-bounded or
    /// windowed pass really stopped and resumed.
    pub chunk_passes: u32,
    /// Tiles this render issued, and how many of them took the CHUNKED entry point.
    ///
    /// ⭐**The invariant is `tiles_chunked == 0 || tiles_chunked == tiles_total`.** `fs_iterate`
    /// and `fs_iterate_chunk` are separately compiled entry points, and this backend does not fold
    /// them into identical arithmetic (measured: 279 differing pixels at corpus 06, and 378 with
    /// the chunk path forced into a single window — see the note on `chunker` in
    /// `render_export_impl`). A frame that MIXES the two is therefore a frame whose pixels depend
    /// on the tile budget and on where its expensive region happened to sit. `render_export`
    /// decides once, up front, from `chunk_scope` alone; these counters are how the selftest
    /// asserts it. `0/0` on the paths that do not tile.
    ///
    /// ⚠`render_iter_tiled` still builds its chunker LAZILY and so can still report a MIXED
    /// render here — deliberately, pending a cheaper way to hoist the setup out of the
    /// corrector's ~64 calls per render. The counters are what makes that visible.
    pub tiles_total: u32,
    pub tiles_chunked: u32,
    /// Times a step-bounded tile PACKED its running pixels into a dense grid (`Packer`), summed over
    /// tiles; a tile that packs twice has written its first grid back and packed again. The proof
    /// the selftest's packed-against-unpacked gate asserts. 0 = none.
    pub packs: u32,
    /// The AUX target, `width*height*4` floats like `pixels`: read back only by
    /// [`render_iter_tiled`] for an exponential-map strip (`req.map`), where it holds the exact
    /// count, its fraction and the final z's angle (`StripMap`); by [`render_lanes`], the statistics
    /// the frame asks for; and by [`render_iter_tiled_aux`], the final angle alone. Empty otherwise.
    pub aux: Vec<f32>,
}

/// Render `req` offscreen and read the colored image back to the CPU. Synchronous
/// (blocks until the GPU finishes). Single-texture for now, so the result is clamped
/// to the device's max 2D texture dimension (e.g. 8192); supersampling is reduced if
/// `resolution × ss` would exceed it.
/// Wall-priced tile cap for the NEXT export tile (design/mode2-chunking.md §12, offline
/// flavor). The static tile bound prices work NOMINALLY (`tile²·ss²·iter`), and nominal is not
/// real: at a wrap-storm view (BLA skips nothing, rebases every few hundred iterations) a
/// nominally-budgeted tile runs seconds — crash-1787194989 was 64²-px thumbnail tiles at
/// 6.55e10 nominal racing the live walk. Every tile's WALL time is already observable (the loop
/// polls Wait per tile), so the next tile halves when this one ran hot and doubles back when
/// clearly cheap — bounded oscillation-free by the [16, static-bound] clamp. The FIRST tile of a
/// render is still nominal-priced (no observation yet): that single opening overshoot is the
/// recorded residual, and it is one tile, not a sustained sequence.
pub(crate) fn export_tile_cap(cap: u32, wall_ms: f64, ceiling: u32) -> u32 {
    /// Past this, halve: comfortably under the ~900 ms band even if the NEXT (halved) tile is
    /// as mispriced as this one was.
    const HOT_MS: f64 = 500.0;
    /// Under this, double: a clearly-cheap region should not pay 4× the tile count forever.
    const CHEAP_MS: f64 = 100.0;
    let next = if !wall_ms.is_finite() || wall_ms < 0.0 {
        cap
    } else if wall_ms > HOT_MS {
        cap / 2
    } else if wall_ms < CHEAP_MS {
        cap.saturating_mul(2)
    } else {
        cap
    };
    next.clamp(16, ceiling.max(16))
}

/// [`export_tile_cap`] for a whole render, with a memory of what halving bought.
///
/// ⭐**A tile's wall is not always its area's.** Where every pixel runs a long chain of iterations
/// (a minibrot's interior at 200,000), a tile takes as long as ONE pixel's chain, whatever its size,
/// until the tile is big enough to fill the card. Halving such a tile does not shorten it; it only
/// doubles how many the frame pays. The RTX 3070 at the coloring matrix's 9.3e78 minibrot with
/// Decomposition (no BLA): a chain of ~550 ms, just past [`export_tile_cap`]'s 500 ms, so its tiles
/// halved from 132 to 16 px, each still ~550 ms, 462 tiles where 2 would do: 28.7-30.2 s against the
/// plain CLI render's 1.8 s on the same card (2026-11-15). The RTX 3080's chain sits under 500 ms, so
/// it never halved: the "20x slower card" was this cliff. So when a hot tile's successor, at most
/// half its area, is not even a quarter faster, the cap goes back to the larger tile and does not
/// halve below it again: those tiles were no slower and no less safe. A tile in the lethal band
/// ([`SERIAL_MAX_MS`]) still halves whatever the floor, as before.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TileCap {
    pub(crate) cap: u32,
    ceiling: u32,
    /// Halving below this was seen not to help (16 until then).
    floor: u32,
    /// The last tile, when it ran hot: its area (px), its wall (ms) and the cap it was cut at.
    last_hot: Option<(u64, f64, u32)>,
}

/// Past this a tile halves whatever [`TileCap`] has learned: the lethal band's edge (the app's
/// `TDR_LETHAL_MS`, 0.9 s), where no "it would be no faster" argument is worth the watchdog.
pub(crate) const SERIAL_MAX_MS: f64 = 900.0;

impl TileCap {
    pub(crate) fn new(ceiling: u32) -> Self {
        Self { cap: ceiling, ceiling, floor: 16, last_hot: None }
    }

    /// One tile of `area` px, cut at the current cap, took `wall_ms`: set the cap for the next.
    pub(crate) fn observe(&mut self, area: u64, wall_ms: f64) {
        const HOT_MS: f64 = 500.0;
        let was = self.cap;
        let hot = wall_ms.is_finite() && wall_ms > HOT_MS;
        if hot && wall_ms < SERIAL_MAX_MS {
            if let Some((pa, pw, pcap)) = self.last_hot {
                if pcap > was && area.saturating_mul(2) <= pa && wall_ms >= 0.75 * pw {
                    self.floor = self.floor.max(pcap.min(self.ceiling));
                    self.cap = self.floor;
                    self.last_hot = None;
                    return;
                }
            }
        }
        let next = export_tile_cap(was, wall_ms, self.ceiling);
        self.cap = if wall_ms >= SERIAL_MAX_MS { next } else { next.max(self.floor) };
        self.last_hot = hot.then_some((area, wall_ms, was));
    }
}

/// One-time gate for the export tile trace: `FRACTADYNE_TRACE` containing `tile` prints one
/// stderr line per export tile (origin, size, wall, cap) — the offline counterpart of the app's
/// live `tile` trace category, so a tile-cost curve can be captured without a debugger.
pub(crate) fn tile_trace_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("FRACTADYNE_TRACE")
            .map(|v| v.split(',').any(|c| c.trim() == "tile"))
            .unwrap_or(false)
    })
}

#[cfg(test)]
#[path = "../tests/unit/export/tile_cap.rs"]
mod tile_cap;
#[cfg(test)]
#[path = "../tests/unit/export/tile_apron.rs"]
mod tile_apron;

/// Iteration-window pricing for the per-tile chunked iterate — the actuator the area cap cannot
/// be (crash-1787292746): a dwell-bound tile is LATENCY-bound, so its wall is
/// `max_dwell / serial_chain_rate` regardless of tile area (measured: a 20x20 tile cost the same
/// 0.5 s as the 50x50 beside it). Only splitting the ITERATION range bounds the dispatch. Windows
/// are wall-priced like the area cap (halve hot, double cheap), and every tile OPENS at a window
/// bounded by the worst serial cost observed so far this render (`worst_ms_per_iter`, a
/// high-water mark seeded from a pessimistic 1M iters/s serial floor) — so the first tile of a
/// dwell cliff can overshoot the target band at most by the ratio of the true serial rate to the
/// worst observed one, instead of arbitrarily (the "first tile is nominal-priced" hole, closed).
const CHUNK_HOT_MS: f64 = 400.0;
/// Under this, the next window doubles — a settled-cheap tile sweeps its range in a few passes.
const CHUNK_CHEAP_MS: f64 = 100.0;
/// Opening-window serial-rate floor, iters/ms (1M iters/s). Pessimistic on purpose: on hardware
/// where the true serial chain rate is lower, the FIRST hot chunk halves the window and raises
/// the high-water mark, so subsequent openings tighten; the exposure is one bounded overshoot.
const CHUNK_SERIAL_FLOOR_IPMS: f64 = 1000.0;
/// A trap frame's chunk pass (`ExportRequest::trap_chunks`): what one segment of an outline's
/// scan may add to an iteration along one pixel's chain, ms. Measured 2026-12-03 on the RTX 3080 where
/// every step scans a full 192-entry list: ~14 us a step at 1k, 4k and 16k px alike, ~0.073 us a
/// segment; 0.5 us leaves ~7x for slower cards, and every later window is priced from measured walls.
const TRAP_SEG_SERIAL_MS: f64 = 5.0e-4;
/// The same for any other trap shape: the circle measured ~0.3 us a step a trap there.
const TRAP_SHAPE_SERIAL_MS: f64 = 2.0e-3;
/// What one segment of an outline's scan adds to a pixel-step at full occupancy, in the card's direct
/// steps: measured ~0.53 there (a full 192-entry scan 5.5e-7 ms a step at 512x512, the calibrated
/// direct step 5.35e-9).
const TRAP_SEG_STEPS: f64 = 1.0;
/// The same for any other trap shape, in an export's chunk pass (`card_step_ms_priced`): a guard on a
/// pass's length, not an estimate (two circles measured ~2.4 direct steps with the step itself). The
/// live view prices each shape at its measured cost instead ([`trap_shape_steps`]).
const TRAP_SHAPE_STEPS: f64 = 8.0;
/// Window floor in the NORMAL cost regime: keeps the pass count bounded (a 4M ask is at most
/// ~244 passes) — per-pass fixed overhead is ~1 ms, so the floor bounds chunking overhead well
/// under the serial work it prices.
///
/// ⚠⚠**This is a SOFT floor — it yields to the hot budget** (see [`ChunkPricer::window_floor`]).
/// Device loss 2026-09-12: at a deep rebase-heavy interior view (mode 0, ~5.2M iters, 5K×ss4) the
/// serial cost hit ~0.107 ms/iter, so even the minimum 16,384-iter window cost **~1,750 ms** — 4.4×
/// the 400 ms target and past the ~2 s driver watchdog. The pricer had correctly computed a
/// ~3,700-iter window from the observed rate, but `.max(CHUNK_MIN_ITERS)` inflated it back to the
/// lethal 16,384 every pass, and the device was lost after ~500 s of ~1.8 s chunks (reproduced
/// headlessly, exit-2, twice). A fixed iteration floor is a fixed floor on cost only if the
/// per-iteration cost is bounded, and it is not. The floor now drops below 16,384 exactly when the
/// worst observed serial rate says 16,384 iters would exceed `CHUNK_HOT_MS`.
const CHUNK_MIN_ITERS: u32 = 16_384;
/// The HARD floor: the window never drops below this however hot the location, so the pass count
/// stays bounded even in a pathological interior (a 5.2M ask is then at most ~20k passes). If a
/// single 256-iter dispatch still exceeds the watchdog, only lowering the RESOLUTION can help, and
/// that is the frame-cost controller's job, not the chunker's.
const CHUNK_ABS_MIN: u32 = 256;

/// ⭐⭐OCCUPANCY-SIZED, STEP-BOUNDED MODE-2 TILES (beta.150). The tiled loops sized a tile so that
/// `tile² · ss² · max_iter` fit the work budget, i.e. as if every pixel ran every iteration. At
/// 1.2e148 (800k iterations) that is a 158-px tile, 25k pixels, against the ~262k this card needs in
/// flight to be busy; the tiles run one after another, and each cost ~25 ms whatever its area,
/// because a tile's wall is its slowest pixel's chain of dependent steps. Measured on the RTX 3080
/// at 1080p, same steps, same pixels: 56/79/112/158-px tiles took 16.9/9.0/5.3/2.4 s of GPU iterate.
///
/// Growing the tile needs another bound on a dispatch, and in mode 2 an iteration window is not
/// one: BLA skips ~250 iterations a step at that view, so a window's nominal work says little about
/// its cost, and a window sized for the worst case (no skipping; measured ~0.1 ns per floatexp step
/// on a busy card) would split a frame into thousands of passes. Mode-2 tiles therefore grow to
/// [`OCC_TILE_SAMPLES`] per side and run STEP-BOUNDED passes ([`TileChunker::run_tile_steps`]):
/// each pixel stops after `step_cap` executed steps, and passes repeat until none is running. One
/// step's cost has a ceiling, so `area × step_cap` bounds a pass whatever BLA does, and
/// [`StepPricer`] keeps passes in the `CHUNK_CHEAP_MS`..`CHUNK_HOT_MS` band from their measured
/// walls. Where the passes split never changes a pixel (the note at `step_cap` in the shader), and
/// mode 2's chunked and single-pass entry points agree bit for bit, so `render_iter_tiled`, which
/// picks its entry point lazily, can use it too. Modes 0/1 have no BLA, their nominal work is close
/// to their real work, and they keep their tiles.
///
/// ⭐2048, not the first 1024: once a thinning tile packs its running pixels ([`Packer`]), what a
/// tile still pays for being a tile is its last few pixels — one chain of dependent steps, run
/// once per tile and one tile after another — and every pass's fixed submit-and-read cost. Fewer,
/// larger tiles pay both fewer times. Measured at 4K on the RTX 3080 (packing on, 12 tiles of
/// 960×720 against 4 of 1920×1080, same images): 1.2e148 2.99 → 2.54 s of iterate, 4.2e275
/// 0.71 → 0.56 s, the ladder's period-951,094 minibrot 9.16 → 9.05 s, the longest pass 176 ms
/// either way. The tile state is allocated at the tile's own size, not a square of this side
/// (`render_export` and `render_iter_tiled`): 265 MB at 1920×1080, where a 2048² square would
/// take 537.
const OCC_TILE_SAMPLES: u32 = 2048;

/// Row height (or column width) that splits `extent` into equal parts no larger than `tile`. The
/// tile loops' own rule — `tile`-sized from the origin, the remainder last, and no tile wider than
/// its row is tall — left a 1080-px frame at 1024-px tiles with a 56-px last row cut into 35 tiles
/// of 56², each as latency-bound as the small tiles this replaces (37 tiles, measured). Equal
/// parts give that frame four 960×540 tiles.
fn balanced_extent(extent: u32, tile: u32) -> u32 {
    let parts = extent.div_ceil(tile.max(1)).max(1);
    extent.div_ceil(parts).max(1)
}

/// Tile side, output px, for a step-bounded render: never smaller than the nominal-work tile.
fn occupancy_tile(by_work: u32, ss: u32) -> u32 {
    by_work.max(OCC_TILE_SAMPLES / ss.max(1))
}

/// ⭐THE CARD'S MEASURED COST OF ONE PIXEL-STEP, ms, per precision mode (direct, df32, floatexp;
/// f64 bits, 0 = unknown): the app's start-up speed check and dispatch ceiling
/// (`set_card_step_ms`). An export sizes its tiles ([`export_plan`]) and the first passes of its
/// pricers from it, so that on a slow card one pass stays near [`CHUNK_HOT_MS`].
///
/// Why (Eris, Intel HD Graphics 4400, OpenGL, 2026-11-10): the export's own sizing assumed a fast
/// card. The tile is bounded by a nominal-work budget of 2e10 steps (~112 s at that card's 5.6e-6 ms
/// a df32 step), the chunked iterate's window by a SERIAL cost per iteration and never below
/// [`CHUNK_ABS_MIN`] iterations, and the step-bounded passes by a 1.5 ns prior and
/// [`STEP_MAX_PX_STEPS`] (~3.4 s at 5.6 ns). A 3840x5841 2x-supersampled dual export there ran passes
/// the log priced at 2.7-2.9 s; it came back all black, and the window's next frame then waited in the
/// driver forever (dev.13-dev.16, `--shot … --export-live`). On a fast card the tile bound is above
/// every tile the nominal-work budget already allows; the opening window changes only for a tile at
/// that budget, priced worse than one window can hold (df32 on the RTX 3080: two windows, not one).
static CARD_STEP_MS: [std::sync::atomic::AtomicU64; 3] =
    [std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0)];

/// Record the card's measured worst cost of one pixel-step in `mode` (0 df32, 1 direct, 2 floatexp:
/// the app's `RenderMode` numbers), ms; 0 or anything not finite and positive forgets it.
pub fn set_card_step_ms(mode: u32, ms: f64) {
    if let Some(slot) = CARD_STEP_MS.get(mode as usize) {
        let v = if ms.is_finite() && ms > 0.0 { ms } else { 0.0 };
        slot.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }
}

/// The card's cost of one pixel-step in `mode`, ms, where the app has measured it.
pub fn card_step_ms(mode: u32) -> Option<f64> {
    let v = f64::from_bits(CARD_STEP_MS.get(mode as usize)?.load(std::sync::atomic::Ordering::Relaxed));
    (v.is_finite() && v > 0.0).then_some(v)
}

/// ⭐What one step of a frame that measures traps costs, in steps of the same frame without them, on
/// this card in `mode` (the live half of the trap windows, 2026-12-08): 1, plus what each trap adds
/// in the card's direct steps (`steps`: each trap's [`trap_steps`]), over the card's step in `mode`.
/// A trap's distance is the same f32 arithmetic in every mode, so a deep frame's dearer step makes the
/// trap a smaller share of it. The live view prices each of a trap frame's pixels as this many and the
/// twin prices its walks the same, so a pass is sized for the trap's cost and its readings stay in
/// plain steps. Before the card is measured a direct or df32 step counts as one direct step, the
/// dearest guess, and a floatexp step as [`TRAP_FE_DIRECT_STEPS`].
pub fn trap_step_weight(mode: u32, steps: impl IntoIterator<Item = f64>) -> f64 {
    trap_step_weight_of(mode, steps.into_iter().sum())
}

/// What one trap adds to a step, in the card's direct steps, for [`trap_step_weight`]: an outline whose
/// step reads up to `scan` segments (its longest cell list, the most a step reads) at
/// [`TRAP_SEG_STEPS`] each; any other shape, and an outline with no drawing (which measures as the
/// point), its measured cost placed at `place` ([`trap_place_steps`]).
pub fn trap_steps(
    shape: fractadyne_core::coloring::TrapType,
    place: fractadyne_core::coloring::TrapPlace,
    scan: u32,
) -> f64 {
    if shape == fractadyne_core::coloring::TrapType::Outline && scan > 0 {
        f64::from(scan) * TRAP_SEG_STEPS
    } else {
        trap_place_steps(shape, place)
    }
}

/// What `shape` placed at `place` adds to a step, in the card's direct steps: its measured cost with
/// its count ([`trap_shape_steps`]), and the square plate's own, one mode or two (its settings are the
/// placement's, not the count's).
pub fn trap_place_steps(
    shape: fractadyne_core::coloring::TrapType,
    place: fractadyne_core::coloring::TrapPlace,
) -> f64 {
    use fractadyne_core::coloring::{DrumShape, TrapType};
    if shape == TrapType::Drum && place.waves.drum == DrumShape::Square {
        // Eight sines and cosines a mode, measured as the others in its own tier (2026-12-10, six rounds
        // against Smooth's 61): one mode 1.41 (147.5 ms), two 1.63 (161.0).
        if place.waves.mode2.is_some() {
            1.8
        } else {
            1.5
        }
    } else if shape == TrapType::Drum && place.waves.mode2.is_some() {
        // The round drum with two modes: two table reads, an atan2 and four sines and cosines, measured
        // 2.11 the same way (192.3 ms against Smooth's 62, six rounds, 2026-12-10).
        2.5
    } else {
        trap_shape_steps(shape, place.count(shape))
    }
}

/// What an outline trap whose step reads `segments` of its lists on average adds to a step, in the
/// card's direct steps (the call itself, its cell's lookup and its transform, then each segment), for
/// [`trap_step_weight_of`].
pub fn trap_outline_steps(segments: f64) -> f64 {
    TRAP_OUTLINE_CALL_STEPS + segments.max(0.0) * TRAP_SEG_STEPS
}

/// What an outline trap's step costs before it reads a segment, in the card's direct steps: its
/// transform, its cell's lookup and the first bound, the steps that read none. Measured on the RTX
/// 3080 (2026-12-08, direct exports, the trefoil on both traps, iterate against Smooth's): the user's
/// 12-03 view at 942x735, 12,894 iterations, 8.3 plain steps a step, where this prices 10.7 from its
/// sample orbits; the seahorse valley at 2e6x, 320x200, 9.5 at 100,000 iterations and 12 at 20,000,
/// where it prices 7.9. Within a third either way; the live budget learns the rest.
const TRAP_OUTLINE_CALL_STEPS: f64 = 2.0;

/// ⭐What a trap shape other than the outline adds to a step, in the card's direct steps, drawn with
/// `count` (`TrapPlace::count`: the square wave's harmonics, the sine wave's overlaid ones). Measured
/// on the RTX 3080 (2026-12-08: direct exports of the neck between the cardioid and the period-2 bulb
/// at 1e3x, 800x500, 50,000 iterations, nearly every pixel a whole orbit, each shape's iterate time
/// against Smooth's, three times interleaved): 0.37 to 0.43 the point, circle, cross, line and sine;
/// 0.47 to 0.52 the square, hexagon and star; 0.61 the S curve; 0.76 the sinc; the square wave 0.9 +
/// 0.096 a harmonic (1.38 at 5, 3.96 at 32); the sine with harmonics overlaid 0.72 + 0.117 a harmonic
/// (0.95 at 2, 4.4 at 32). A point trap with the inside's own beside it measured 0.53 for the two.
/// Each price is a fifth or so above its measurement. ⛔Not the export guard's 8 a trap
/// ([`TRAP_SHAPE_STEPS`]): priced at that, a point trap with the inside's own was 17 steps a step
/// before the card's calibration where it costs 1.5, and dev.65 cut such frames into many small
/// passes (PLUTO's RTX 3070 had not drawn the walk's method-cost-df32-trap step by its 3 s cap,
/// 2026-12-08).
pub fn trap_shape_steps(shape: fractadyne_core::coloring::TrapType, count: u32) -> f64 {
    use fractadyne_core::coloring::TrapType;
    let n = f64::from(count.max(1));
    match shape {
        TrapType::SquareWave => 1.0 + 0.12 * n,
        TrapType::Sine if count > 1 => 0.9 + 0.14 * n,
        TrapType::Sinc => 0.9,
        // The vibrating ring (coloring plan §12): its atan2, sine and cosine measured 1.34 the same way
        // (2026-12-10: 146 ms against Smooth's 62.5, three rounds interleaved; the circle 0.37 in the
        // same runs, as above), whatever its lobes.
        TrapType::RingWave => 1.5,
        // The ripples: measured 0.80 the same way (112 ms against Smooth's 62, six rounds), whatever
        // their rings; with their code in the tier the square wave's frames +0.1%, the ring's +1.3%.
        TrapType::Ripples => 0.9,
        // The vibrating polygon: an atan2 and two edges' sines and cosines, measured 2.65 the same way
        // (224 ms against Smooth's 61, six rounds).
        TrapType::PolygonWave => 3.0,
        // The round drum in one mode: an atan2 and a sine, measured 1.38 the same way (149.9 ms against
        // Smooth's 63, six rounds, 2026-12-10), whatever its mode.
        TrapType::Drum => 1.5,
        TrapType::SCurve => 0.75,
        TrapType::Square | TrapType::Hexagon | TrapType::Star => 0.6,
        _ => 0.5,
    }
}

/// ⭐What the masses add to a step, in the card's direct steps (design/masses.md step 3): 0 without
/// one that moves an orbit. Measured on the RTX 3080 (2026-12-10: direct exports of an all-interior
/// view, the exact-repeat check off, 800x500 at 4,000 iterations, three rounds interleaved, masses far
/// off with tiny pulls so the picture stays the plain one's): 1, 2, 3 and 4 masses cost 1.22, 1.71,
/// 2.22 and 2.71 plain steps a step under 1/r, and 1.32, 1.93, 2.55 and 3.14 under 1/r² (its square
/// root). Priced a little above.
pub fn masses_steps(masses: Option<&fractadyne_core::masses::Masses>) -> f64 {
    use fractadyne_core::masses::Falloff;
    let pull = match masses.filter(|m| m.pulls()) {
        None => 0.0,
        Some(m) => {
            let k = m.list().len().clamp(1, 4) - 1;
            match m.falloff {
                Falloff::Plane => [0.25, 0.75, 1.25, 1.75][k],
                Falloff::Space => [0.35, 1.0, 1.6, 2.2][k],
            }
        }
    };
    pull + optics_steps(masses)
}

/// How many mirrors and lenses turn the orbits (0 to 4).
fn optics_count(masses: Option<&fractadyne_core::masses::Masses>) -> usize {
    masses.map_or(0, |m| m.optics().geoms().len())
}

/// ⭐What the mirrors and lenses add to a direct step, in the card's direct steps (design/optics.md
/// step 3): 0 without an active element. Measured on the RTX 3080 (2026-12-14, `price_optics.sh`: direct
/// renders of the all-inside view, 800x500 at 4,000 iterations, the exact-repeat check off, three rounds
/// interleaved; plain 13.9 ms): an element no orbit reaches costs its tests, 1.2 to 1.4 plain steps a
/// step for a line, arc or lens and 2.6 for a parabola, four 5.5; a line through the point the orbits
/// spiral into, met nearly every step, 2.7; four such 12.1. Priced a little above the worst.
pub fn optics_steps(masses: Option<&fractadyne_core::masses::Masses>) -> f64 {
    match optics_count(masses) {
        0 => 0.0,
        n => [4.0, 7.0, 10.0, 13.0][n.min(4) - 1],
    }
}

/// ⭐What one step with `masses` costs in mode `mode`'s own plain steps (the live budget's unit): 1
/// without one that moves an orbit. Direct mode's is [`masses_steps`] as a trap's extra is priced
/// ([`trap_step_weight_of`]). ⛔Not that conversion in the perturbation modes: ΔF (`masses_delta_df`,
/// `masses_delta_fe`) is arithmetic in the mode's own number form, and a direct step's extra scaled
/// down by the card's step ratio priced a floatexp ΔF at almost nothing. Measured on the RTX 3080
/// (2026-12-10, design/masses.md §13): an all-inside Julia view (every pixel runs every step: the
/// exact-repeat check and the cycle stop off), plain without BLA, the df32 tail or the renormalized
/// step, against masses far off with tiny pulls; cost per EXECUTED step. df32 (mode 0): plain 0.043
/// ns, 1 mass 0.34, 4 masses 0.98; floatexp (mode 2): plain 0.10, 1 mass 0.40, 4 masses 1.08 (either
/// falloff). Priced a little above, linear in the count between.
pub fn masses_step_weight(mode: u32, masses: Option<&fractadyne_core::masses::Masses>) -> f64 {
    let Some(m) = masses.filter(|m| m.active()) else {
        return 1.0;
    };
    if mode == 1 {
        return trap_step_weight_of(1, masses_steps(Some(m)));
    }
    let k = m.list().len().clamp(1, 4) - 1;
    let pull = match mode {
        _ if !m.pulls() => 1.0,
        0 => [8.5, 13.5, 18.5, 23.5][k],
        _ => [4.25, 6.5, 8.75, 11.0][k],
    };
    pull + optics_deep_steps(mode, Some(m))
}

/// ⭐What the mirrors and lenses add to a step in the perturbation modes, in the mode's own plain
/// steps (design/optics.md §13): 0 without an active element. Measured on the RTX 3080 (2026-12-15,
/// `price4b2.sh`, as the masses' were: an all-inside Julia view at 1e10x and 1e40x, every pixel every
/// step, per EXECUTED step; plain 0.044 ns in df32, 0.10 in floatexp): elements no orbit nears cost
/// 0.25 and 0.46 ns (the clearance's skip, but a pipeline carrying the whole step: most of it is
/// that); a line met nearly every step (`price4b.sh`'s line through the attracting point) 9.2 times
/// the skip in df32 and 6.3 in floatexp, four 15.4 and 13.2: 53 and 88 plain steps in df32, 28 and
/// 59 in floatexp. Priced at the met case, a little above.
pub fn optics_deep_steps(mode: u32, masses: Option<&fractadyne_core::masses::Masses>) -> f64 {
    match optics_count(masses) {
        0 => 0.0,
        n if mode == 0 => [55.0, 68.0, 80.0, 92.0][n.min(4) - 1],
        n => [30.0, 40.0, 50.0, 62.0][n.min(4) - 1],
    }
}

/// ⭐What one iteration with `masses` may cost along ONE pixel's chain in mode `mode`, ms: what opens a
/// chunk pass's first window ([`ExportRequest::chunk_serial_ms`]). A frame with masses is latency
/// bound like a trap frame: on the RTX 3080 a 16x16 render (about one warp group) of an all-inside
/// view costs per step, with 1 and 4 masses, 1.5 and 2.0 us direct, 5.6 and 15 us in df32, 8.7 and
/// 23 us in floatexp (plain: 0.33, 1.0 and 2.5), against the plain opening's 1 us. Four times that,
/// as the trap shapes' leave room for slower cards; every later window is priced from measured walls.
pub fn masses_serial_ms(mode: u32, masses: Option<&fractadyne_core::masses::Masses>) -> f64 {
    let Some(m) = masses.filter(|m| m.active()) else {
        return 0.0;
    };
    let k = m.list().len().clamp(1, 4) - 1;
    // The mirrors and lenses along one chain, direct (2026-12-14, `price2.sh`: a 16x16 render of the
    // all-inside view at 200,000 iterations, per step): plain 0.13 us, a parabola no orbit reaches 1.0,
    // a line met nearly every step 1.06, four met 7.0. Four times that, as the masses' are.
    let optics = match mode {
        1 => [5.0e-3, 1.2e-2, 2.0e-2, 2.8e-2][optics_count(Some(m)).clamp(1, 4) - 1],
        // Deep (2026-12-15, a 16x16 render of the all-inside view at 50,000 iterations, per step): a line
        // met nearly every step 22.6 us in df32 and 26.0 in floatexp, four met 41.8 and 55.5. Four
        // times that.
        0 => [9.0e-2, 1.2e-1, 1.45e-1, 1.7e-1][optics_count(Some(m)).clamp(1, 4) - 1],
        _ => [1.05e-1, 1.45e-1, 1.85e-1, 2.25e-1][optics_count(Some(m)).clamp(1, 4) - 1],
    };
    let optics = if optics_count(Some(m)) == 0 {
        0.0
    } else {
        optics
    };
    if !m.pulls() {
        return optics;
    }
    optics
        + match mode {
            1 => [6.0e-3, 6.7e-3, 7.3e-3, 8.0e-3][k],
            0 => [2.2e-2, 3.5e-2, 4.8e-2, 6.1e-2][k],
            _ => [3.5e-2, 5.3e-2, 7.2e-2, 9.0e-2][k],
        }
}

/// ⭐What one step with `masses` costs in the card's DIRECT steps (`card_step_ms(1)`: the dispatch
/// ceiling's calibrated direct step, 5.35e-9 ms on the RTX 3080), the unit of the nominal tile
/// budget and the card's tile bound: 1 without. Measured on the RTX 3080 at full occupancy
/// (1024x768, an all-inside Julia view, every pixel every step, design/masses.md §13): one mass
/// 0.052 ns a step direct, 0.29 in df32, 0.23 in floatexp; four masses about 1.2, 2.9 and 2.7 times
/// that (the 320x200 readings' ratios). ⛔At the nominal budget's 2e10 steps, a floatexp tile with
/// four masses priced as one direct step a step would run about 13 s; an export chunks such a frame
/// (its windows bound a dispatch), and this prices its windows' throughput.
pub fn masses_direct_steps(mode: u32, masses: Option<&fractadyne_core::masses::Masses>) -> f64 {
    let Some(m) = masses.filter(|m| m.active()) else {
        return 1.0;
    };
    let k = m.list().len().clamp(1, 4) - 1;
    let optics = match (mode, optics_count(Some(m))) {
        (_, 0) => 0.0,
        (1, _) => optics_steps(Some(m)),
        // Deep: the met case's cost per step above (2.3 and 3.9 ns in df32, 2.9 and 6.1 in floatexp, for
        // one and four) in the unit the masses' prices imply (0.29 ns in df32 = 60 direct steps).
        (0, n) => [500.0, 600.0, 700.0, 820.0][n.min(4) - 1],
        (_, n) => [620.0, 840.0, 1060.0, 1300.0][n.min(4) - 1],
    };
    if !m.pulls() {
        return 1.0 + optics;
    }
    optics
        + match mode {
            1 => [11.0, 11.5, 12.5, 13.0][k],
            0 => [60.0, 95.0, 130.0, 165.0][k],
            _ => [48.0, 75.0, 100.0, 125.0][k],
        }
}

/// [`trap_step_weight`] for traps that add `extra` of the card's direct steps to a step between them
/// ([`trap_outline_steps`], [`trap_shape_steps`]).
pub fn trap_step_weight_of(mode: u32, extra: f64) -> f64 {
    if !extra.is_finite() || extra <= 0.0 {
        return 1.0;
    }
    let ratio = match (card_step_ms(1), card_step_ms(mode)) {
        (Some(direct), Some(step)) => (direct / step).min(1.0),
        _ if mode == 2 => 1.0 / TRAP_FE_DIRECT_STEPS,
        _ => 1.0,
    };
    1.0 + extra * ratio
}

/// A floatexp step in direct steps where the card's own cost was never measured, which is every card
/// with a calibration entry (`set_card_step_ms`: the start-up's speed check runs only on the others):
/// far under the ~1,300 the self-test's speed check reads on the RTX 3080 (all interior, BLA and the
/// series off), so a deep trap step is priced dear, never cheap. At one direct step, the guess for
/// the other modes, a 1000-segment ring's deep step priced at 385 plain steps where it costs one or
/// two, and every deep pass of it would have been hundreds of times too short.
const TRAP_FE_DIRECT_STEPS: f64 = 64.0;

/// The tile side, output px, at which one pass of `window` iterations over the tile's samples costs
/// [`CHUNK_HOT_MS`] at `ms_per_step` (at least 16 px).
pub(crate) fn card_tile_side(ms_per_step: f64, window: u32, ss: u32) -> u32 {
    let samples = (CHUNK_HOT_MS / (ms_per_step * f64::from(window.max(1)))).max(1.0);
    ((samples.sqrt() as u32) / ss.max(1)).max(16)
}

/// The wall a step-bounded pass is sized for, at the worst per-step cost seen so far.
const STEP_TARGET_MS: f64 = 200.0;
/// The per-step cost assumed before any pass is measured, ns per active pixel-step: well above the
/// worst the RTX 3080 has shown (0.42 all-floatexp with BLA off, 0.77 in a BLA pass that included
/// the pipeline's first use, 0.13–0.5 typical at 1.2e148), so the first pass of a render — the
/// unobserved one — runs ~100 ms or less there and has room for a slower card.
const STEP_PRIOR_NS: f64 = 1.5;
/// Pixel-steps (`running × step_cap`) no pass may exceed, whatever was measured: the bound on a pass
/// whose steps turn out costlier than every step before it (a new tile, a new kind of step). At the
/// worst cost measured, 0.77 ns, it is ~460 ms. Public for the selftest, which holds
/// `max_dispatch_work` to it.
pub const STEP_MAX_PX_STEPS: f64 = 6.0e8;
/// The most steps a FOLLOWING pass ([`StepPricer::cap_for`]) may ask of a pixel. A thin tail is one
/// chain of dependent steps at 2–7 µs a step whatever its pixel count, so [`STEP_MAX_PX_STEPS`] over
/// a few running pixels bounds nothing; 32,768 such steps are ~230 ms at the slowest chain measured.
/// The ladder's period-951,094 minibrot asked at most ~10,000 (4K, RTX 3080, 2026-10-19).
const STEP_MAX_FOLLOW_CAP: f64 = 32_768.0;
/// A pass's step cap is never below this: a bounded pass count even on a pathological card.
const STEP_MIN_CAP: u32 = 16;
/// The floor under a pass target (`ExportRequest::pass_ms`, [`StepPricer::cap_for`]): on the RX
/// 6800 XT a 16-step pass over a busy 9.3e78× tile took 15 ms at p90 and 30 at p99 against an 8 ms
/// target (PLUTO, 2026-10-09), so the export's floor was itself the stall.
const STEP_MIN_CAP_TARGET: u32 = 2;
/// A pass prices steps only when this many pixels were active in it. With fewer, the card is not
/// busy and the wall is one pixel's chain, not per-step cost (measured up to 1,500 ns per
/// pixel-step at a few hundred active pixels), which would shrink every later cap for nothing.
const STEP_PRICE_MIN_ACTIVE: u64 = 131_072;

/// Cross-render-tile pricing for the step-bounded passes: the worst observed cost per ACTIVE
/// pixel-step (it only rises), and the cap that puts a pass at [`STEP_TARGET_MS`] at that cost.
/// Priced per pixel-step rather than per pass so a new tile, whose pixels are all active again,
/// opens at the cost the last busy pass showed instead of at whatever its nearly-finished tail
/// happened to allow. A worker GPU's mode-2 walks are priced by one too (`LiveTwin::walk`).
#[derive(Clone, Debug)]
pub(crate) struct StepPricer {
    worst_ns: f64,
    measured: bool,
    /// The wall a pass is sized for, ms ([`STEP_TARGET_MS`] unless `ExportRequest::pass_ms`).
    target_ms: f64,
    /// Under a pass target: the last [`STEP_RECENT`] priced passes, whose MEDIAN prices the next
    /// one instead of the worst ever seen. A pass's wall runs from its submission to its readback,
    /// so on a card shared with the window it includes waiting behind the window's frames: on the
    /// RTX 3080 (2026-10-09) one cold first pass read 9.2 ns a step and the rest 0.15 with a 10 ms
    /// wait every few passes, and the worst-ever price held a 9.3e78× sample at the 16-step floor
    /// for 14,400 passes. The worst-ever rule is a margin against the watchdog for passes sized in
    /// hundreds of ms; a pass target is milliseconds, where even a 20× underprice stays far from it.
    recent: Option<Vec<f64>>,
    /// Under a pass target: the last pass's cap and wall, which size the next pass of the same
    /// tile ([`Self::cap_for`]).
    last: Option<(u32, f64)>,
    /// The most pixel-steps one pass may ask: [`STEP_MAX_PX_STEPS`], lower on a card measured slow
    /// ([`Self::with_card`]).
    max_px_steps: f64,
}

/// Passes in the median a pass target prices from ([`StepPricer::recent`]).
const STEP_RECENT: usize = 9;

impl StepPricer {
    pub(crate) fn new() -> Self {
        Self::for_pass(None)
    }
    /// Passes sized for `pass_ms` (`ExportRequest::pass_ms`), else for [`STEP_TARGET_MS`].
    pub(crate) fn for_pass(pass_ms: Option<f64>) -> Self {
        let target = pass_ms.filter(|m| m.is_finite() && *m > 0.0);
        let target_ms = target.map_or(STEP_TARGET_MS, |m| m.min(STEP_TARGET_MS));
        Self {
            worst_ns: STEP_PRIOR_NS,
            measured: false,
            target_ms,
            recent: target.map(|_| Vec::new()),
            last: None,
            max_px_steps: STEP_MAX_PX_STEPS,
        }
    }
    /// The card's measured cost per pixel-step (`card_step_ms`), where there is one: the first pass
    /// is priced at it if it is above [`STEP_PRIOR_NS`] (the prior is replaced by the first
    /// measurement either way), and no pass asks more than [`CHUNK_HOT_MS`] of steps at it.
    pub(crate) fn with_card(mut self, ms_per_step: Option<f64>) -> Self {
        if let Some(c) = ms_per_step.filter(|c| c.is_finite() && *c > 0.0) {
            self.worst_ns = self.worst_ns.max(c * 1.0e6);
            self.max_px_steps = self.max_px_steps.min(CHUNK_HOT_MS / c);
        }
        self
    }
    /// Size passes for `pass_ms` from here on (as [`Self::for_pass`]; a garbage target changes
    /// nothing).
    pub(crate) fn set_pass_ms(&mut self, pass_ms: f64) {
        if pass_ms.is_finite() && pass_ms > 0.0 {
            self.target_ms = pass_ms.min(STEP_TARGET_MS);
            if self.recent.is_none() {
                self.recent = Some(Vec::new());
            }
        }
    }
    /// The cost a pass is priced at, ns per active pixel-step.
    fn price_ns(&self) -> f64 {
        match &self.recent {
            Some(r) if r.len() >= 3 => {
                let mut v = r.clone();
                v.sort_by(|a, b| a.total_cmp(b));
                v[v.len() / 2]
            }
            _ => self.worst_ns,
        }
    }
    /// The step cap for a pass over `area` samples.
    fn cap(&self, area: u64) -> u32 {
        let px_steps = (self.target_ms * 1.0e6 / self.price_ns()).min(self.max_px_steps);
        (px_steps / area.max(1) as f64).clamp(STEP_MIN_CAP as f64, u32::MAX as f64) as u32
    }
    /// The step cap for the next pass over a tile of `area` samples, `active` of them still
    /// running; `fresh` = its first pass. A tile's first pass is priced over the whole area (all of
    /// it runs), and every later pass FOLLOWS the one before: `cap × target / wall`, at most
    /// doubling. One model cannot price both ends of a tile: a busy pass costs its running pixels'
    /// steps, a thinning tail one pixel's chain of dependent steps, whatever few pixels run (sized
    /// by its running pixels, a 9.3e78× tail asked ~27,000 steps and took 100–220 ms, RTX 3080,
    /// 2026-10-09). The last wall measures whichever it is.
    ///
    /// Without a pass target (the export): every pass is [`Self::cap`], the worst price seen,
    /// until the tile's TAIL — fewer than [`STEP_PRICE_MIN_ACTIVE`] pixels running, the card no
    /// longer busy — which follows from the pass before, with [`STEP_MAX_PX_STEPS`] held against
    /// its running pixels and at most [`STEP_MAX_FOLLOW_CAP`] steps. A tail is one pixel's chain of
    /// dependent steps whatever its cap, and at the worst price the ladder's period-951,094
    /// minibrot spent ~600 passes of 43–58 steps in its tails (4K: 2.5 s of ~8 on the RX 6800 XT,
    /// 2026-10-19). Following everywhere was tried first and lost while the card is busy: on the
    /// RX 6800 XT a pass of 289 steps cost 0.20–0.22 ns a step against 0.16 at 135 (1.2e148, 4K),
    /// and a long pass in which half the tile escapes runs unpacked to its end, so 1.2e148 took 5%
    /// longer. Following cannot run away: the pixels still running ran the whole last cap, so a
    /// pass that doubles it does at most twice their work. Under a target the floor is
    /// [`STEP_MIN_CAP_TARGET`].
    pub(crate) fn cap_for(&self, area: u64, active: u64, fresh: bool) -> u32 {
        if self.recent.is_none() {
            return match self.last {
                Some((cap, wall)) if !fresh && active < STEP_PRICE_MIN_ACTIVE && wall.is_finite() && wall > 0.0 => {
                    let floor = STEP_MIN_CAP as f64;
                    let ceiling = (self.max_px_steps / active.max(1) as f64).min(STEP_MAX_FOLLOW_CAP).max(floor);
                    (cap as f64 * (self.target_ms / wall).min(2.0)).clamp(floor, ceiling) as u32
                }
                _ => self.cap(area),
            };
        }
        let floor = STEP_MIN_CAP_TARGET as f64;
        match self.last {
            Some((cap, wall)) if !fresh && wall.is_finite() && wall > 0.0 => {
                (cap as f64 * (self.target_ms / wall).min(2.0)).clamp(floor, u32::MAX as f64) as u32
            }
            _ => {
                let px_steps = (self.target_ms * 1.0e6 / self.price_ns()).min(self.max_px_steps);
                (px_steps / area.max(1) as f64).clamp(floor, u32::MAX as f64) as u32
            }
        }
    }
    /// Record a pass: `active` pixels ran up to `cap` steps in `wall_ms`. The first measurement
    /// REPLACES the prior (the prior is a guess, not evidence); later ones can only raise it.
    pub(crate) fn observe(&mut self, wall_ms: f64, active: u64, cap: u32) {
        if wall_ms.is_finite() && wall_ms > 0.0 && cap > 0 {
            self.last = Some((cap, wall_ms)); // any pass, busy or a tail (`cap_for`)
        }
        if !wall_ms.is_finite() || wall_ms <= 0.0 || active < STEP_PRICE_MIN_ACTIVE || cap == 0 {
            return;
        }
        let ns = wall_ms * 1.0e6 / (active as f64 * cap as f64);
        self.worst_ns = if self.measured { self.worst_ns.max(ns) } else { ns };
        self.measured = true;
        if let Some(r) = self.recent.as_mut() {
            r.push(ns);
            if r.len() > STEP_RECENT {
                r.remove(0);
            }
        }
    }
}

/// Cross-tile pricing state for the chunked iterate. One per render; both tiled loops carry it.
pub(crate) struct ChunkPricer {
    /// High-water mark of observed `wall_ms / window_iters` — an upper bound on the serial cost
    /// per iteration. Only ever rises: a cheap (BLA-skipping, parallel-bound) chunk must never
    /// re-widen the openings that protect the next dwell-bound tile.
    worst_ms_per_iter: f64,
    /// The band a window is held in, ms: [`CHUNK_HOT_MS`] and [`CHUNK_CHEAP_MS`], or twice and half
    /// `ExportRequest::pass_ms`.
    hot_ms: f64,
    cheap_ms: f64,
}

impl ChunkPricer {
    pub(crate) fn new() -> Self {
        Self::for_pass(None)
    }
    /// Windows held around `pass_ms` (`ExportRequest::pass_ms`), else in the export's own band.
    pub(crate) fn for_pass(pass_ms: Option<f64>) -> Self {
        let (hot_ms, cheap_ms) = match pass_ms.filter(|m| m.is_finite() && *m > 0.0) {
            Some(m) => ((2.0 * m).min(CHUNK_HOT_MS), (0.5 * m).min(CHUNK_CHEAP_MS)),
            None => (CHUNK_HOT_MS, CHUNK_CHEAP_MS),
        };
        Self { worst_ms_per_iter: 1.0 / CHUNK_SERIAL_FLOOR_IPMS, hot_ms, cheap_ms }
    }
    /// The card's measured cost per pixel-step (`card_step_ms`) over a tile of `tile_samples`: one
    /// iteration of the whole tile costs at least that on a card whose throughput, not one pixel's
    /// chain, bounds the pass, so the opening window is priced from it where it is the higher.
    /// A trap frame's worst serial cost of one iteration (`ExportRequest::trap_serial_ms`), where it
    /// is the higher: the first window opens no wider than that allows.
    pub(crate) fn with_serial(mut self, ms_per_iter: f64) -> Self {
        if ms_per_iter.is_finite() && ms_per_iter > 0.0 {
            self.worst_ms_per_iter = self.worst_ms_per_iter.max(ms_per_iter);
        }
        self
    }
    pub(crate) fn with_card(mut self, ms_per_step: Option<f64>, tile_samples: u64) -> Self {
        if let Some(c) = ms_per_step.filter(|c| c.is_finite() && *c > 0.0) {
            self.worst_ms_per_iter = self.worst_ms_per_iter.max(c * tile_samples as f64);
        }
        self
    }
    /// The window floor for the current worst observed rate. Normally [`CHUNK_MIN_ITERS`], but
    /// when the worst serial rate says that many iters would exceed [`CHUNK_HOT_MS`] it yields
    /// down to the hot-budget window — never below the hard [`CHUNK_ABS_MIN`]. This is what lets a
    /// deep interior view price a sub-16k window instead of pinning at a lethal floor (device loss
    /// 2026-09-12). In the normal cost regime `hot_window >= CHUNK_MIN_ITERS`, so the floor is
    /// exactly `CHUNK_MIN_ITERS` and every window size — and therefore every rendered pixel — is
    /// unchanged (`render_iter_chunked` is bit-identical for any window; the IterChunk goldens
    /// pin that).
    fn window_floor(&self) -> u32 {
        let hot_window = (self.hot_ms / self.worst_ms_per_iter) as u32;
        CHUNK_MIN_ITERS.min(hot_window).max(CHUNK_ABS_MIN)
    }
    /// Opening window for a tile: the largest window that stays under `CHUNK_HOT_MS` even if some
    /// pixel runs it fully serial at the worst rate seen so far. No `CHUNK_MIN_ITERS` floor here —
    /// `w` already IS that budget window, and flooring it UP is precisely what made a hot location
    /// lethal; the hard `CHUNK_ABS_MIN` still bounds the pass count.
    pub(crate) fn open(&self, max_iter: u32) -> u32 {
        let w = (self.hot_ms / self.worst_ms_per_iter) as u32;
        w.max(CHUNK_ABS_MIN).min(max_iter.max(1))
    }
    /// Record a chunk's measured wall. Garbage walls (NaN/negative) are ignored.
    pub(crate) fn observe(&mut self, window: u32, wall_ms: f64) {
        if window > 0 && wall_ms.is_finite() && wall_ms > 0.0 {
            self.worst_ms_per_iter = self.worst_ms_per_iter.max(wall_ms / window as f64);
        }
    }
    /// Next window within the same tile: halve hot, double cheap, hold the band between. Doubling
    /// past the opening bound is allowed on purpose — within one tile the pixels are the same, so
    /// a cheap chunk is direct evidence the survivors are skipping, not grinding. The floor is the
    /// rate-aware [`window_floor`](Self::window_floor) — `run_tile` calls `observe` before `next`,
    /// so the worst rate is current — which is what actually lets a hot chunk shrink below 16,384
    /// instead of halving down and being floored straight back up.
    pub(crate) fn next(&self, window: u32, wall_ms: f64, max_iter: u32) -> u32 {
        let next = if !wall_ms.is_finite() || wall_ms < 0.0 {
            window
        } else if wall_ms > self.hot_ms {
            window / 2
        } else if wall_ms < self.cheap_ms {
            window.saturating_mul(2)
        } else {
            window
        };
        next.max(self.window_floor().min(max_iter.max(1))).min(max_iter.max(1))
    }
}

#[cfg(test)]
#[path = "../tests/unit/export/chunk_pricer.rs"]
mod chunk_pricer;

#[cfg(test)]
#[path = "../tests/unit/export/step_pricer.rs"]
mod step_pricer;

#[cfg(test)]
#[path = "../tests/unit/export/trap_price.rs"]
mod trap_price;

#[cfg(test)]
#[path = "../tests/unit/export/readback.rs"]
mod readback;

#[cfg(test)]
#[path = "../tests/unit/export/multi_grid.rs"]
mod multi_grid;

/// The largest side of a packed grid's state textures (see [`Packer`]), which is sized to hold half
/// its tile — a 1920×1080 tile packs at its halfway point into 1,024² — up to this.
const PACK_SIDE_MAX: u32 = 1024;
/// A packed grid this small is not packed again: its passes are bound by one pixel's chain of
/// steps, not by idle lanes, and a repack (a scatter and a gather) would cost more than it saves.
const PACK_MIN_REPACK: u64 = 4096;
/// The largest tile (samples) that packs. A tile's running list can hold every pixel of it, so the
/// two lists cost `16·area` bytes: 64 MB at this size. Only a shallow, low-iteration view gets
/// bigger occupancy tiles, and its tails are short.
const PACK_MAX_TILE_AREA: u64 = 2048 * 2048;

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
struct PackedGrid {
    n: u32,
    w: u32,
    rows: u32,
    list: usize,
    read: usize,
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
struct Packer {
    pass_pipeline: wgpu::RenderPipeline,
    gather_pipeline: wgpu::RenderPipeline,
    scatter_pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    lists: [wgpu::Buffer; 2],
    /// `bg[k]` reads `lists[k]` (`pk_cur`) and writes `lists[1 - k]` (`pk_next`).
    bg: [wgpu::BindGroup; 2],
    state: [Vec<wgpu::TextureView>; 2],
    state_bg: [wgpu::BindGroup; 2],
    /// The packed grid's side: it holds `side²` pixels.
    side: u32,
    /// The tile state textures' size, where the scatter places its points.
    tex: [f32; 2],
}

/// A [`Packer`]'s pipelines and its lists' layout: they depend on neither the export's size nor its
/// view, only on the constants and the chunker's state layout, so an [`ExportCache`] keeps them beside
/// the chunker's.
#[derive(Clone)]
struct PackPipelines {
    bgl: wgpu::BindGroupLayout,
    pass: wgpu::RenderPipeline,
    gather: wgpu::RenderPipeline,
    scatter: wgpu::RenderPipeline,
}

impl PackPipelines {
    fn build(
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
    fn new(device: &wgpu::Device, pipes: PackPipelines, state_bgl: &wgpu::BindGroupLayout, tile_size: [u32; 2]) -> Self {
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
    fn write(&self, queue: &wgpu::Queue, grid: Option<&PackedGrid>) {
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
    fn gather(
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
    fn scatter(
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

/// Per-render plumbing for the chunked per-tile iterate: the resumable chunk pipeline, the
/// state->G-buffer resolve pipeline, and one max-tile-sized pair of ping-pong state texture sets
/// shared by every tile (chunk 0 of each tile initializes from scratch, so no cross-tile state
/// survives; passes are scissored to the tile's sample rect so out-of-tile texels neither burn
/// iterations nor pollute the per-tile event counters).
/// What a [`TileChunker`]'s pipelines are built from beside the device and the fixed shader: the key
/// an [`ExportCache`] keeps them by.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct ChunkKey {
    fe: bool,
    rn_bla: bool,
    aux: Option<fractadyne_core::coloring::TrapTier>,
    /// The period's walk (`PERIOD_WALK`), in a period frame's four-target passes alone.
    walk: bool,
    /// The masses' term (`MASSES`, design/masses.md step 4), with the mirrors and lenses' (`OPTICS`).
    masses: crate::MassTerm,
}

impl ChunkKey {
    /// A trap frame's running values ride in the fourth target in every mode (`CHUNK_AUX`).
    fn targets(self) -> usize {
        if self.fe || self.aux.is_some() {
            4
        } else {
            3
        }
    }
}

/// A [`TileChunker`]'s pipelines: they depend on neither the export's size nor its view.
#[derive(Clone)]
struct ChunkPipelines {
    chunk: wgpu::RenderPipeline,
    resolve: wgpu::RenderPipeline,
    state_bgl: wgpu::BindGroupLayout,
}

impl ChunkPipelines {
    fn build(device: &wgpu::Device, shader: &wgpu::ShaderModule, iter_bgl: &wgpu::BindGroupLayout, key: ChunkKey) -> Self {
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
struct ExportBase {
    shader: wgpu::ShaderModule,
    iter_bgl: wgpu::BindGroupLayout,
    color_bgl: wgpu::BindGroupLayout,
    iter_layout: wgpu::PipelineLayout,
    color_layout: wgpu::PipelineLayout,
}

impl ExportBase {
    /// The fixed shader's, or a custom formula's when given.
    fn new(device: &wgpu::Device, custom: Option<&crate::custom::CustomShader>) -> Self {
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
    fn serves(&self, device: &wgpu::Device) -> bool {
        self.device == *device
    }

    /// The module with the period's walk ([`crate::walk_shader_module`]), made the first time.
    fn walk_shader(&self) -> wgpu::ShaderModule {
        // As making the module says: the pipelines built next are the walk's.
        crate::pipeline_compile::set_source(crate::WALK_SOURCE);
        self.walk_shader.get_or_init(|| crate::walk_shader_module(&self.device)).clone()
    }

    /// The module with the mirrors and lenses ([`crate::optics_shader_module`]), or the hop's for
    /// `masses` ([`crate::MassTerm::hop`]), made the first time.
    fn optics_shader(&self, masses: crate::MassTerm) -> wgpu::ShaderModule {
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
    fn chunker(&self, key: ChunkKey, build: impl FnOnce() -> ChunkPipelines) -> (ChunkPipelines, bool) {
        kept_or_built(&self.chunkers, key, build, (&self.built, &self.found))
    }

    /// The packed tails' pipelines of a floatexp chunker with the constants `key` (u-space BLA, trap
    /// tier), built by `build` the first time; and whether they were found.
    fn packer(
        &self,
        key: PackKey,
        build: impl FnOnce() -> PackPipelines,
    ) -> (PackPipelines, bool) {
        kept_or_built(&self.packers, key, build, (&self.packs_built, &self.packs_found))
    }

    /// The fixed shader's module and layouts, made the first time.
    fn base(&self) -> ExportBase {
        // As making the module says (`shader_module`): the pipelines built next are the fixed shader's.
        crate::pipeline_compile::set_source(0);
        self.base.get_or_init(|| ExportBase::new(&self.device, None)).clone()
    }

    /// The iterate pipelines of the constants `rn_bla`, `tier`, `walk`, `shape` and `masses`
    /// (`iter_constants`), built by `build` the first time.
    fn iter(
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
    fn color(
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

struct TileChunker {
    chunk_pipeline: wgpu::RenderPipeline,
    resolve_pipeline: wgpu::RenderPipeline,
    state: [Vec<wgpu::TextureView>; 2],
    state_bg: [wgpu::BindGroup; 2],
    /// Packed tails for the step-bounded tiles (see [`Packer`]); `None` when this render's tiles
    /// are not step-bounded, or packing is off (`TILE_PACK`).
    pack: Option<Packer>,
}

impl TileChunker {
    /// `max_size` is the largest sample grid any tile can ask for (static tile bound x ss).
    /// `steps`: the tiles will run as step-bounded passes ([`Self::run_tile_steps`]). `rn_bla`: the
    /// iterate compiles in the renormalized step's u-space BLA ([`crate::iter_constants`]).
    /// `walk`: a period frame's passes, with the period's walk compiled in (`PERIOD_WALK`; with `aux`
    /// alone, whose fourth target keeps its repeat check).
    /// `cache`: the pipelines kept for the device's exports ([`ExportCache`]), where the caller keeps
    /// them and the export's shader is the fixed one. `masses`: the masses' term compiled in
    /// (`ExportRequest::masses_pipelines`); never with `steps`.
    #[allow(clippy::too_many_arguments)]
    fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        iter_bgl: &wgpu::BindGroupLayout,
        fe: bool,
        max_size: [u32; 2],
        steps: bool,
        rn_bla: bool,
        aux: Option<fractadyne_core::coloring::TrapTier>,
        walk: bool,
        masses: crate::MassTerm,
        cache: Option<&ExportCache>,
    ) -> Self {
        let t = std::time::Instant::now();
        debug_assert!(
            !(masses.on() && steps),
            "a frame with masses takes no step-bounded tiles"
        );
        let key = ChunkKey {
            fe,
            rn_bla,
            aux,
            walk: walk && aux.is_some(),
            masses,
        };
        let build = || ChunkPipelines::build(device, shader, iter_bgl, key);
        let (pipes, found) = match cache {
            Some(c) if c.serves(device) => c.chunker(key, build),
            Some(_) => {
                eprintln!("[fd-export] an export cache was handed another device: its chunker is built afresh");
                (build(), false)
            }
            None => (build(), false),
        };
        let targets = key.targets();
        let state = [
            crate::make_state_textures(device, max_size, targets),
            crate::make_state_textures(device, max_size, targets),
        ];
        let state_bg = [
            crate::make_state_bg(device, &pipes.state_bgl, &state[0]),
            crate::make_state_bg(device, &pipes.state_bgl, &state[1]),
        ];
        // The packed tails' pipelines, kept beside the chunker's where the caller keeps those.
        let mut pack_found = None;
        let pack = (fe
            && steps
            && crate::tile_pack_on()
            && max_size[0] as u64 * max_size[1] as u64 <= PACK_MAX_TILE_AREA)
            .then(|| {
                let build = || PackPipelines::build(device, shader, iter_bgl, &pipes.state_bgl, rn_bla, aux);
                let (pp, kept) = match cache {
                    Some(c) if c.serves(device) => c.packer((rn_bla, aux), build),
                    _ => (build(), false),
                };
                pack_found = Some(kept);
                Packer::new(device, pp, &pipes.state_bgl, max_size)
            });
        if tile_trace_on() {
            let kept = |k: bool| if k { "kept from an earlier export" } else { "built" };
            eprintln!(
                "[fd-export] chunker ready in {:.1} ms ({:?}; its pipelines {}{})",
                t.elapsed().as_secs_f64() * 1000.0,
                key,
                kept(found),
                pack_found.map_or(String::new(), |k| format!(", its packer's {}", kept(k)))
            );
        }
        Self { chunk_pipeline: pipes.chunk, resolve_pipeline: pipes.resolve, state, state_bg, pack }
    }

    /// Run one tile's iterate as bounded chunk passes over `[0, max_iter)`, one submission each
    /// (polled to completion, so every dispatch the watchdog sees is one priced window). The
    /// caller's `iu` must already describe the tile (res/px_offset/step); its iteration range is
    /// overwritten per pass and left at the final range, exactly as `render_iter_chunked` leaves
    /// it for the resolve. Returns `(passes, read_set, max_chunk_ms)`; the caller resolves from
    /// `state_bg[read_set]`. `wall_sum_ms` collects the summed chunk walls (the iterate-time
    /// figure for chunked tiles — GPU timestamps would cost a readback per pass for <1% accuracy).
    /// `max_work` records the largest `window × area` issued (nominal work).
    #[allow(clippy::too_many_arguments)]
    fn run_tile(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        iter_bg: &wgpu::BindGroup,
        counters_buf: &wgpu::Buffer,
        iu: &mut IterUniforms,
        iter_uniform: &wgpu::Buffer,
        grid: [u32; 2],
        max_iter: u32,
        pricer: &mut ChunkPricer,
        cancel: Option<&std::sync::atomic::AtomicBool>,
        deadline: Option<std::time::Instant>,
        wall_sum_ms: &mut f64,
        max_work: &mut u64,
    ) -> Result<(u32, usize, f64), GpuError> {
        let area = grid[0] as u64 * grid[1] as u64;
        let mut window = pricer.open(max_iter);
        let mut read_set = 0usize;
        let mut passes = 0u32;
        let mut max_chunk_ms = 0.0f64;
        let mut s = 0u32;
        while s < max_iter {
            if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
                return Err(GpuError::Canceled);
            }
            if passes > 0 && deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                // Between chunks, like the tile loop between tiles; never before the first pass
                // (a tile that starts must settle, or the caller would merge an unresolved tile).
                return Err(GpuError::Canceled);
            }
            let e = s.saturating_add(window).min(max_iter);
            crate::dispatch_guard::admit(iu.mode, iu.formula, area * (e - s) as u64)?;
            *max_work = (*max_work).max(area * (e - s) as u64);
            iu.start_iter = s;
            iu.end_iter = e;
            queue.write_buffer(iter_uniform, 0, bytemuck::bytes_of(iu));
            let write_set = 1 - read_set;
            let t = std::time::Instant::now();
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("export.tilechunk_enc"),
            });
            if passes == 0 {
                // The tile's counter epoch starts with its first chunk; later passes accumulate.
                enc.clear_buffer(counters_buf, 0, None);
            }
            {
                let attach = |v| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                });
                let attachments: Vec<_> = self.state[write_set].iter().map(|v| attach(v)).collect();
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("export.tilechunk_pass"),
                    color_attachments: &attachments,
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&self.chunk_pipeline);
                pass.set_bind_group(0, iter_bg, &[]);
                pass.set_bind_group(1, &self.state_bg[read_set], &[]);
                pass.set_scissor_rect(0, 0, grid[0], grid[1]);
                pass.draw(0..3, 0..1);
            }
            queue.submit(std::iter::once(enc.finish()));
            // Bounded barrier: fence this chunk (for its wall measurement and before the next)
            // while honoring the cancel flag and escaping a lost device. `deadline` stays enforced
            // between chunks above (returning `Canceled`), so the wait itself takes no deadline —
            // a single chunk is already `CHUNK_HOT_MS`-bounded when healthy.
            await_submitted(device, queue, cancel, None).into_result()?;
            let wall = t.elapsed().as_secs_f64() * 1000.0;
            if tile_trace_on() {
                eprintln!("[fd-export] chunk [{s},{e}) wall={wall:.1}ms");
            }
            *wall_sum_ms += wall;
            // ⭐**AND INTO THE PROFILER'S ACCUMULATOR.** `wall_sum_ms` reaches
            // `ExportResult::iterate_ms`, but `timing::capture` — what `--profile`'s `gpu-it`
            // column and every "Gsteps/s" figure read — only ever saw the TIMESTAMPED
            // `export.iter_pass`, and on a chunked tile that pass runs the cheap `fs_resolve`,
            // not the iterate. So the one instrument you would reach for to ask "is the GPU
            // saturated" reported the settle, not the work: measured 2026-09-17 at 1024² ×
            // 20,000 iterations, `gpu-it` read **0.14 ms** for a render whose iterate really
            // costs ~90 ms — off by ~600×, and in the flattering direction. Each chunk is
            // already fenced (`await_submitted` right above), so its wall IS its GPU time to
            // well under the 1% the doc comment quotes.
            crate::timing::accumulate(wall, 0.0);
            crate::pass_sink::report(wall);
            max_chunk_ms = max_chunk_ms.max(wall);
            pricer.observe(e - s, wall);
            window = pricer.next(window, wall, max_iter);
            read_set = write_set;
            passes += 1;
            s = e;
        }
        Ok((passes, read_set, max_chunk_ms))
    }

    /// Run one MODE-2 tile as STEP-BOUNDED passes (see [`OCC_TILE_SAMPLES`]): every pass spans the
    /// whole `[0, max_iter)` and stops each pixel after `step_cap` executed steps, and passes repeat
    /// until the shader reports no pixel still running (`CTR_CHUNK_RUNNING`, cleared before and read
    /// after each pass — the read is also the pass's fence). Pass 0 starts from scratch; later
    /// passes set `start_iter = 1`, which the chunk shader reads only as "resume from state". Same
    /// return and accounting as [`Self::run_tile`]; `max_work` records the largest
    /// `running × step_cap`, the pixel-steps a pass was allowed, and `packs` counts the times the tile
    /// packed ([`Packer`]).
    #[allow(clippy::too_many_arguments)]
    fn run_tile_steps(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        iter_bg: &wgpu::BindGroup,
        counters_buf: &wgpu::Buffer,
        running_read: &wgpu::Buffer,
        iu: &mut IterUniforms,
        iter_uniform: &wgpu::Buffer,
        grid: [u32; 2],
        max_iter: u32,
        steps: &mut StepPricer,
        cancel: Option<&std::sync::atomic::AtomicBool>,
        deadline: Option<std::time::Instant>,
        wall_sum_ms: &mut f64,
        max_work: &mut u64,
        packs: &mut u32,
    ) -> Result<(u32, usize, f64), GpuError> {
        let area = grid[0] as u64 * grid[1] as u64;
        let slot = (crate::CTR_CHUNK_RUNNING * 4) as u64;
        let mut read_set = 0usize;
        let mut passes = 0u32;
        let mut max_chunk_ms = 0.0f64;
        let mut active = area; // pixels still running when this pass starts
        // The tile trace's running totals of sampled loop trips, full steps and df32 full steps.
        let mut seen = [0u64; 3];
        // The packed grid this tile's passes run over once it has packed (see `Packer`).
        let mut packed: Option<PackedGrid> = None;
        loop {
            if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
                return Err(GpuError::Canceled);
            }
            if passes > 0 && deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                return Err(GpuError::Canceled);
            }
            let cap = steps.cap_for(area, active, passes == 0);
            crate::dispatch_guard::admit(iu.mode, iu.formula, active * cap as u64)?;
            *max_work = (*max_work).max(active * cap as u64);
            iu.start_iter = u32::from(passes > 0);
            iu.end_iter = max_iter;
            iu.tail[1] = cap;
            queue.write_buffer(iter_uniform, 0, bytemuck::bytes_of(iu));
            if let Some(pk) = &self.pack {
                pk.write(queue, packed.as_ref());
            }
            let t = std::time::Instant::now();
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("export.tilesteps_enc"),
            });
            if passes == 0 {
                // The tile's counter epoch starts with its first pass; later passes accumulate.
                enc.clear_buffer(counters_buf, 0, None);
            } else {
                enc.clear_buffer(counters_buf, slot, Some(4));
            }
            {
                let attach = |v| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                });
                // A packed tile runs over its grid; a whole tile over its own state. With a packer,
                // the whole-tile passes run the packed entry point too and list their running
                // pixels in `lists[0]` (bind group 1 writes it).
                let (write, read_bg, scissor) = match (&self.pack, &packed) {
                    (Some(pk), Some(g)) => (&pk.state[1 - g.read], &pk.state_bg[g.read], [g.w, g.rows]),
                    _ => (&self.state[1 - read_set], &self.state_bg[read_set], grid),
                };
                let attachments: Vec<_> = write.iter().map(|v| attach(v)).collect();
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("export.tilesteps_pass"),
                    color_attachments: &attachments,
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                match &self.pack {
                    Some(pk) => {
                        pass.set_pipeline(&pk.pass_pipeline);
                        pass.set_bind_group(2, &pk.bg[packed.map_or(1, |g| g.list)], &[]);
                    }
                    None => pass.set_pipeline(&self.chunk_pipeline),
                }
                pass.set_bind_group(0, iter_bg, &[]);
                pass.set_bind_group(1, read_bg, &[]);
                pass.set_scissor_rect(0, 0, scissor[0], scissor[1]);
                pass.draw(0..3, 0..1);
            }
            let first = (crate::CTR_STEP_PX * 4) as u64;
            enc.copy_buffer_to_buffer(counters_buf, first, running_read, 0, (RUNNING_READ_WORDS * 4) as u64);
            queue.submit(std::iter::once(enc.finish()));
            let (tx, rx) = std::sync::mpsc::channel();
            running_read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            // Bounded, cancel- and device-loss-aware, like every other wait here.
            await_readback(device, &rx, cancel, None).into_result()?;
            let words: Vec<u32> = {
                let mapped = running_read.slice(..).get_mapped_range();
                let v = mapped.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
                drop(mapped);
                running_read.unmap();
                v
            };
            let running = words[RUNNING_READ_WORDS - 1];
            let wall = t.elapsed().as_secs_f64() * 1000.0;
            if tile_trace_on() {
                // Sampled loop trips so far this tile (1 px in 64); the pass's share is the delta.
                let w = |i: usize| words[i - crate::CTR_STEP_PX] as u64 | (words[i - crate::CTR_STEP_PX + 1] as u64) << 32;
                let now = [w(crate::CTR_STEP_EXEC), w(crate::CTR_STEP_FULL), w(crate::CTR_STEP_BIG)];
                let [px_steps, full, big] = [0, 1, 2].map(|i| 64 * now[i].saturating_sub(seen[i]));
                seen = now;
                eprintln!(
                    "[fd-export] steps pass {passes} cap={cap} wall={wall:.1}ms running={running} active={active} \
px_steps={px_steps} ns_per={:.3} packed={} full={full} full_df32={big}",
                    wall * 1.0e6 / px_steps.max(1) as f64,
                    packed.map_or(0, |g| g.n)
                );
            }
            *wall_sum_ms += wall;
            // Into the profiler's accumulator too — see the note in `run_tile`.
            crate::timing::accumulate(wall, 0.0);
            crate::pass_sink::report(wall);
            max_chunk_ms = max_chunk_ms.max(wall);
            steps.observe(wall, active, cap);
            active = running as u64;
            passes += 1;
            match &mut packed {
                Some(g) => g.read = 1 - g.read,
                None => read_set = 1 - read_set,
            }
            let Some(pk) = &self.pack else {
                if running == 0 {
                    break;
                }
                continue;
            };
            // The pass listed its running pixels in the list its bind group writes.
            let listed = packed.map_or(0, |g| 1 - g.list);
            let space = packed.map_or(area, |g| g.n as u64);
            let pack_now = running > 0
                && running as u64 * 2 <= space
                && running as u64 <= pk.side as u64 * pk.side as u64
                && (packed.is_none() || space > PACK_MIN_REPACK);
            if running == 0 || pack_now {
                // The grid's pixels, settled and running, back into the tile before it repacks or
                // resolves. (Queued behind the pass; the next pass's read is the fence.)
                if let Some(g) = packed.take() {
                    pk.scatter(device, queue, iter_bg, &self.state[read_set], &g);
                }
            }
            if running == 0 {
                break;
            }
            if pack_now {
                packed = Some(pk.gather(device, queue, iter_bg, &self.state_bg[read_set], running, listed));
                *packs += 1;
            }
        }
        // Leave the uniform as a plain chunk pass would: the resolve reads no cap, but nothing
        // after this tile should inherit one.
        iu.tail[1] = 0;
        Ok((passes, read_set, max_chunk_ms))
    }
}

pub fn render_export(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    progress: &std::sync::atomic::AtomicU32,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<ExportResult, GpuError> {
    render_export_impl(device, queue, req, progress, cancel, true, None)
}

/// [`render_export`] with the chunkers' pipelines kept in `cache` between the exports of `device` (see
/// [`ExportCache`]): for a thread that renders many on one device it owns.
pub fn render_export_cached(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    progress: &std::sync::atomic::AtomicU32,
    cancel: &std::sync::atomic::AtomicBool,
    cache: &ExportCache,
) -> Result<ExportResult, GpuError> {
    render_export_impl(device, queue, req, progress, cancel, true, Some(cache))
}

/// What every tile of one export shares, decided once from the request and the device limits: the
/// tile size, whether the iterate is chunked, and whether mode 2 runs step-bounded occupancy tiles
/// (and so the fixed equal grid `row_h`×`col_w`). A multi-device render plans from the SMALLEST
/// limits among its devices, so every device can render every tile.
#[derive(Clone, Copy, Debug)]
struct ExportPlan {
    w: u32,
    h: u32,
    ss: u32,
    /// The nominal tile side (output px), and the occupancy grid's row height and column width.
    tile: u32,
    row_h: u32,
    col_w: u32,
    fe: bool,
    chunk_scope: bool,
    occupancy: bool,
    rn_bla: bool,
    /// A trap frame whose tiles iterate in windows (`ExportRequest::trap_chunks`): its trap tier.
    aux: Option<fractadyne_core::coloring::TrapTier>,
    state_size: [u32; 2],
    /// Output pixels each tile iterates past every side that has a neighboring tile (its apron):
    /// 1 for a lit export, whose relief reads a 3x3 neighborhood, or one with a statistic bump (E4),
    /// which reads the next pixels' statistic; else 0 (`apron_plan`).
    apron: u32,
}

/// The samples one tile of `plan` holds (its state's area).
fn plan_tile_samples(plan: &ExportPlan) -> u64 {
    u64::from(plan.state_size[0]) * u64::from(plan.state_size[1])
}

/// The plan of a request's tiles; a lit export's tiles take an apron (`ExportPlan::apron`).
fn export_plan(limits: &wgpu::Limits, req: &ExportRequest, allow_chunking: bool) -> ExportPlan {
    // A statistic bump (E4) reads the next pixels' statistic as the relief reads their normals.
    export_plan_with(
        limits,
        req,
        allow_chunking,
        req.light == 1
            || crate::stat_bump_words(req.color_method, req.stat_bump, &req.stat_fit).0 != 0,
    )
}

/// The tile, the occupancy grid and the chunk state's size with an apron of `apron` output pixels
/// (0 or 1) around each tile, from the `tile` the bounds allow: the tile gives up those pixels,
/// so the area it iterates is the planned one and every bound (texture, buffer, work, card) holds
/// as without; the state has room for the wall-adaptive cap's floor of 16 px (`export_tile_cap`,
/// which can lift a smaller planned tile to it) and the apron around it. `(tile, row_h, col_w,
/// state_size)`; with no apron exactly the plan as before. The state is no larger than the frame.
fn apron_plan(tile: u32, w: u32, h: u32, ss: u32, occupancy: bool, apron: u32) -> (u32, u32, u32, [u32; 2]) {
    let tile = if apron > 0 { tile.saturating_sub(2 * apron).max(1) } else { tile };
    let (row_h, col_w) = (balanced_extent(h, tile), balanced_extent(w, tile));
    // ⭐**NO LARGER THAN THE FRAME.** No tile is, nor its apron, which stops at the frame's edges
    // (`tile_apron_sides`), but the nominal tile is: 2048 for a 55x41 export, whose state was then a
    // 2048-px square, ~537 MB for a trap frame's two sets of four targets. Made for each export, it
    // cost each trap cell of the method sheet ~11 ms on the RTX 3080 before its first window, the
    // export's next submission waiting for it (2026-12-04).
    let frame = [w * ss, h * ss];
    let state_size = if occupancy {
        [(col_w + 2 * apron) * ss, (row_h + 2 * apron) * ss]
    } else if apron > 0 {
        let side = (tile.max(16) + 2 * apron) * ss;
        [side.min(frame[0]), side.min(frame[1])]
    } else {
        [(tile * ss).min(frame[0]), (tile * ss).min(frame[1])]
    };
    (tile, row_h, col_w, state_size)
}

/// The apron of the tile at `(tx0, ty0)`, `tw`x`th` output px, of a `w`x`h` frame: `apron` on each
/// side that has a neighboring tile, 0 at the frame's edges (which clamp, as a frame in one
/// piece does). `[left, top, right, bottom]`.
fn tile_apron_sides(tx0: u32, ty0: u32, tw: u32, th: u32, w: u32, h: u32, apron: u32) -> [u32; 4] {
    [
        if tx0 > 0 { apron } else { 0 },
        if ty0 > 0 { apron } else { 0 },
        if tx0 + tw < w { apron } else { 0 },
        if ty0 + th < h { apron } else { 0 },
    ]
}

/// The spotlight (`Vignette`: its center in the frame's uv, its radius and softness as fractions
/// of the frame's height) in the coordinates of the tile at `(tx0, ty0)`, `tw`x`th` output px, of a
/// `w`x`h` frame, which the color pass measures it in (its own uv, its own height). Exact: the
/// shader's distance in tile heights is the frame's scaled by h / th, and so are both edges of its
/// smoothstep. (2026-11-26: a tiled export, a 4K tour frame say, drew a spotlight in every tile.)
/// `(center, radius, soft)`.
fn tile_vignette(center: [f32; 2], radius: f32, soft: f32, tx0: u32, ty0: u32, tw: u32, th: u32, w: u32, h: u32) -> ([f32; 2], f32, f32) {
    let (tw, th) = (tw.max(1) as f32, th.max(1) as f32);
    let c = [(center[0] * w as f32 - tx0 as f32) / tw, (center[1] * h as f32 - ty0 as f32) / th];
    let k = h as f32 / th;
    (c, radius * k, soft * k)
}

/// [`tile_apron_sides`] packed for `ColorU.tile_apron`, a byte a side.
fn pack_tile_apron(s: [u32; 4]) -> u32 {
    s[0] | (s[1] << 8) | (s[2] << 16) | (s[3] << 24)
}

fn export_plan_with(limits: &wgpu::Limits, req: &ExportRequest, allow_chunking: bool, apron: bool) -> ExportPlan {
    let max_dim = limits.max_texture_dimension_2d;
    let max_buf = limits.max_buffer_size;
    let w = req.width.max(1);
    let h = req.height.max(1);
    let ss = req.ss.max(1);
    // Tile size (output px): keep tile×ss within the texture cap and the per-tile
    // readback buffer (tile²·16 B) within the buffer-size limit. Tiling lets exports
    // exceed the single-texture/buffer limits without crashing. Also bound each tile by
    // *iteration work* (tile²·ss²·iter) so a single GPU submission can't run long enough
    // to trip the OS watchdog (TDR ≈ 2 s → device-lost) or monopolize the shared device
    // and freeze the live UI — the render stays responsive across many short tiles.
    const TILE_WORK_BUDGET: u64 = 20_000_000_000;
    // A caller may cap per-tile work below the default (the tour path does). A smaller budget also
    // lowers the tile-size floor so the cap is actually honored — at extreme `max_iter` a 64²
    // floor tile could still exceed a small budget, so drop the floor to 16² when one is set.
    let budget = req.work_budget.unwrap_or(TILE_WORK_BUDGET);
    let fe = req.mode == 2;
    // A trap frame carries its running values in a fourth state target (`trap_chunks`), and a period
    // frame its kept repeat check (`period_chunks`).
    let trap = req.aux_chunks();
    let chunk_scope = allow_chunking
        && (req.mode == 1 || req.mode == 0 || req.mode == 2)
        && req.resumable()
        // Not with statistics accumulated as the orbit runs, but the trap's: the chunk state carries
        // no others. The final angle alone chunks, the resolve writing it from the state's z (B8).
        && (!req.iter_stats().accumulates() || trap)
        && limits.max_color_attachment_bytes_per_sample >= if fe || trap { 64 } else { 48 };
    let aux = (chunk_scope && trap).then(|| req.trap_tier());
    // A pass target (`ExportRequest::pass_ms`) prices chunk windows and step caps; where the
    // iterate cannot chunk, the tile is the pass, and only a smaller work budget shortens it.
    let budget = match req.pass_ms.filter(|m| m.is_finite() && *m > 0.0) {
        Some(m) if !chunk_scope && req.work_budget.is_none() => {
            ((budget as f64) * (m / CHUNK_HOT_MS).min(1.0)) as u64
        }
        _ => budget,
    };
    let by_tex = (max_dim / ss).max(1);
    let by_buf = (((max_buf / 16) as f64).sqrt() as u32).max(256);
    // A step with masses costs many plain ones (`masses_weight`, in direct steps). Chunked, its
    // windows bound each dispatch (priced by the card's bound and the pricer), and weighing the tile
    // by the whole ask only made it small: each small tile then cost its slowest chain's wall, ~27
    // tiles of ~86 ms for 0.4 s of work (design/masses.md §13 item 7). Whole, the tile is the pass.
    let masses_w = if chunk_scope {
        1.0
    } else {
        req.masses_weight()
    };
    let work_per_px =
        ((ss as u64 * ss as u64 * req.max_iter.max(1) as u64) as f64 * masses_w).ceil() as u64;
    // ⚠The 64² efficiency floor may NEVER override the work budget upward — it did, and at an
    // extreme ask the floor tile was 3.3× the budget: a bookmark thumbnail (which had inherited
    // the export dialog's ss=2 on top of an explicit 4,000,000) dispatched 64²-px tiles of
    // 6.55e10 nominal each at a view where nominal ≈ real, racing the live session's settle walk
    // on the same queue — device lost (crash-1787194989, beta.109). The floor drops to 16²
    // whenever the budget asks for less than 64²; readback-overhead efficiency is a luxury the
    // watchdog budget outranks. (Nominal pricing itself is still the residual here: a wall-
    // adaptive tile loop — the §12 design, offline flavor — is the recorded follow-up.)
    let by_work_raw = ((budget / work_per_px.max(1)) as f64).sqrt() as u32;
    let by_work = by_work_raw.max(if by_work_raw < 64 { 16 } else { 64 });
    // Chunked per-tile iterate (crash-1787292746, the export-TDR fix): when the request fits the
    // resumable chunk shaders' scope, every tile's iterate runs as wall-priced iteration windows
    // (see `ChunkPricer`) instead of one unbounded dispatch — a dwell-bound tile is LATENCY-bound
    // (wall = max dwell / serial chain rate, independent of area), so the area cap below cannot
    // price it. Out of scope (aux coloring, non-holomorphic formulas, or a device without the
    // state-attachment width) keeps the single-dispatch path unchanged. Glitch detection IS in
    // scope since beta.124 (`ST_GLITCHED`).
    // Mode 2 in chunk scope: occupancy-sized tiles run as step-bounded passes (see
    // `OCC_TILE_SAMPLES`). Everything else keeps the nominal-work tile, which is its bound.
    // ⛔Not a trap frame's: a step-bounded pass is sized from a prior of ~1.5 ns a pixel-step, and an
    // outline's worst step costs ~550 ns at full occupancy (RTX 3080): its windows are priced instead.
    // Nor one with masses, whose chain is latency bound too (`masses_serial_ms`).
    let occupancy =
        chunk_scope && fe && crate::tile_occupancy_on() && aux.is_none() && !req.masses_pipelines();
    let tile_work = if occupancy { occupancy_tile(by_work, ss) } else { by_work };
    // The card's own bound (`CARD_STEP_MS`): one pass of the fewest iterations a pass can hold
    // (a step-bounded pass's floor, a chunk window's floor, or the whole ask where the tile is the
    // pass) over the tile costs about `CHUNK_HOT_MS` at the card's measured cost per step; a trap
    // frame's at the trap's worst step.
    let by_card = req.card_step_ms_priced(aux.is_some()).map_or(u32::MAX, |c| {
        let window = if occupancy {
            STEP_MIN_CAP
        } else if chunk_scope {
            req.max_iter.min(CHUNK_ABS_MIN)
        } else {
            req.max_iter
        };
        card_tile_side(c, window, ss)
    });
    let tile = by_tex
        .min(by_buf)
        .min(tile_work)
        .min(by_card)
        .min(req.tile_px_max.unwrap_or(u32::MAX))
        .clamp(1, 2048);
    // Step-bounded tiles split the frame into EQUAL rows and columns (see `balanced_extent`), and
    // their state is allocated at that size; the others are at most `tile` square.
    let apron = u32::from(apron);
    let (tile, row_h, col_w, state_size) = apron_plan(tile, w, h, ss, occupancy, apron);
    ExportPlan { w, h, ss, tile, row_h, col_w, fe, chunk_scope, occupancy, rn_bla: req.rn_bla_k() > 0, aux, state_size, apron }
}

/// One tile's output and what it cost (see [`ExportResult`] for the meaning of each figure).
struct TileOut {
    x0: u32,
    y0: u32,
    w: u32,
    h: u32,
    /// Linear RGBA, row-major, `w*h*4` floats.
    rgba: Vec<f32>,
    /// An iterate-only tile's aux target the same way, where its frame carries the final angle
    /// (coloring plan D1); else empty.
    aux: Vec<f32>,
    counters: [u64; crate::COUNTER_SLOTS],
    iterate_ms: f64,
    color_ms: f64,
    wall_ms: f64,
    /// `Some(passes)` when the tile took the chunked entry point.
    chunked: Option<u32>,
    max_dispatch_ms: f64,
    max_work: u64,
    packs: u32,
}

/// One device's means of rendering tiles of one export: its pipelines, its copy of the reference,
/// the uniforms, and the pricers that size its chunk windows and step passes (which change how a
/// tile is dispatched, never a pixel: "bit-identical for any window", see `ChunkPricer`).
struct TileRenderer<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    req: &'a ExportRequest,
    plan: ExportPlan,
    /// `fs_iterate`, whole or split by precision mode (`iter_split`).
    iter_pipeline: crate::iter_split::ModePipelines,
    color_pipeline: wgpu::RenderPipeline,
    color_bgl: wgpu::BindGroupLayout,
    chunker: Option<TileChunker>,
    pricer: ChunkPricer,
    steps: StepPricer,
    running_read: wgpu::Buffer,
    iter_uniform: wgpu::Buffer,
    color_uniform: wgpu::Buffer,
    counters_buf: wgpu::Buffer,
    counters_read: wgpu::Buffer,
    iter_bg: wgpu::BindGroup,
    lut_buf: wgpu::Buffer,
    /// The reference (orbit, BLA, u-space BLA) on this device, bound in `iter_bg`.
    _orbit_buf: wgpu::Buffer,
    /// The full-resolution step (hi, lo per axis) and iteration resolution.
    step: [f32; 4],
    full: [f32; 2],
    /// [`ExportRequest::ref_fold`], scanned once for every tile.
    fold: [u32; 4],
    /// The color uniforms every tile shares, but for its apron (`tile_apron`), written per tile.
    cu: ColorUniforms,
    /// Read back each tile's ITERATION values (the G-buffer `fs_iterate` writes) instead of its
    /// colors: [`render_iter_multi`], whose caller colors the whole frame once it knows the frame's
    /// escape range (a normalized export). Requires `ss = 1`, so a tile's iteration texture is the
    /// tile's own size.
    iter_only: bool,
}

impl<'a> TileRenderer<'a> {
    /// `cache`: the device's kept shader and pipelines ([`ExportCache`]); a custom formula's are never kept.
    fn new(
        device: &'a wgpu::Device,
        queue: &'a wgpu::Queue,
        req: &'a ExportRequest,
        plan: ExportPlan,
        cache: Option<&ExportCache>,
    ) -> Result<Self, GpuError> {
        let (w, h, ss) = (plan.w, plan.h, plan.ss);
        // The fixed shader's module, layouts and pipelines from the cache the device's owner keeps
        // (`ExportCache`); without one, or for a custom formula, this export builds its own.
        let cache = match cache.filter(|_| req.custom.is_none()) {
            Some(c) if !c.serves(device) => {
                eprintln!("[fd-export] an export cache was handed another device: this export builds its own pipelines");
                None
            }
            c => c,
        };
        let ExportBase { shader, iter_bgl, color_bgl, iter_layout, color_layout } =
            cache.map_or_else(|| ExportBase::new(device, req.custom.as_deref()), ExportCache::base);
        // A frame whose inside is colored by the period iterates with the walk's module, its four-target
        // chunk passes too; its color pass, and every other frame's pipelines, with the fixed one
        // (`renderer_wgsl`: the walk's calls cost every module that has them ~20% of a cold compile).
        let walk = req.period_walk();
        let chunk_walk = walk && plan.aux.is_some();
        // A frame with an active element, the mirrors' module (`renderer_wgsl_optics`), its chunk passes too.
        let term = req.mass_term();
        let optics = term.optics();
        let walk_shader = if optics {
            Some(cache.map_or_else(
                || crate::optics_module_for(device, term),
                |c| c.optics_shader(term),
            ))
        } else {
            walk.then(|| {
                cache.map_or_else(
                    || crate::walk_shader_module(device),
                    ExportCache::walk_shader,
                )
            })
        };
        let iter_shader = walk_shader.as_ref().unwrap_or(&shader);
        // The u-space BLA is compiled into every iterate pipeline of a render whose request carries a
        // tree — the single-pass control included, so the two agree as they do without one.
        // Split on OpenGL (`iter_split`); a custom formula's module keeps its own, leaner mode 2.
        let build_iter = || {
            let split = match req.custom {
                None => crate::iter_split::SplitModules::new(
                    device,
                    crate::renderer_wgsl_for(walk, term),
                    "export.shader",
                ),
                Some(_) => None,
            };
            crate::iter_split::SplitModules::build(split.as_ref(), iter_shader, |m, half| {
                crate::fullscreen_pipeline_c(
                    device,
                    m,
                    &iter_layout,
                    "fs_iterate",
                    &[ITER_FORMAT, ITER_FORMAT],
                    &format!("export.iter_pipeline{half}"),
                    crate::iter_constants(
                        plan.rn_bla,
                        req.trap_tier(),
                        req.period_walk(),
                        req.shape_pipelines(),
                        req.mass_term(),
                    ),
                )
            })
        };
        let iter_pipeline = match cache {
            Some(c) => c.iter(
                plan.rn_bla,
                req.trap_tier(),
                req.period_walk(),
                req.shape_pipelines(),
                req.mass_term(),
                build_iter,
            ),
            None => build_iter(),
        };
        // The color pass is the fixed module's (`pipeline_compile`: each module's pipelines under its
        // own source).
        if walk {
            crate::pipeline_compile::set_source(0);
        }
        let lines = req.angle_lines();
        let build_color = || {
            crate::color_hook::color_pipeline(
                device, &shader, &color_layout, EXPORT_FORMAT, "export.color_pipeline", req.color_hook.as_deref(), lines,
            )
        };
        let color_pipeline = match cache {
            Some(c) => c.color(req.color_hook.as_deref(), lines, build_color),
            None => build_color(),
        };

        // ⚠BUILT UP FRONT WHEN IN SCOPE, NOT LAZILY — and that is a CORRECTNESS requirement, not a
        // preference. `fs_iterate` and `fs_iterate_chunk` are separate entry points compiled
        // independently, and on this backend they do NOT produce identical arithmetic: measured on the
        // corpus's 06-seahorse-1e24 at ss=2, chunked against unchunked differs on 279 pixels and 47
        // rebases out of 30.8M, and it still differs (378 px, 67 rebases) when the chunked path is
        // forced to run in ONE window with no state round-trip at all. So the divergence is the
        // COMPILED PROGRAM, not the boundary — the same NVIDIA folding family as the df32 EFTs.
        //
        // Building lazily meant a single frame mixed both programs: `pricer.observe` runs on unchunked
        // tiles too (deliberately — a hot tile must be able to teach the pricer), so the first hot tile
        // flipped the rest of the render onto the other entry point. The rendered image therefore
        // depended on the tile budget, the adaptive cap, and where in the frame the expensive region
        // sat. Measured: budgets 10e9/20e9/40e9 gave 57- and 40-pixel disagreements against the
        // reference. With one entry point for the whole render, the same three budgets give ZERO.
        //
        // The cost the old note worried about is still respected: a tile that does not need splitting
        // runs ONE window, i.e. the same single dispatch it always did, plus one `fs_resolve` pass.
        // What we now pay unconditionally within scope is the two pipelines and the ping-pong state
        // textures (the pipelines once per device where its owner keeps an `ExportCache`, as the method
        // sheet's and the second card's workers do). The corrector's loop (`render_iter_tiled`) keeps its lazy build for now — it calls
        // in up to 64 times per render, where that setup was measured at ~7 s (bench scene 04,
        // 14.3 s -> 21.7 s).
        if optics {
            crate::pipeline_compile::set_source(term.source());
        } else if chunk_walk {
            crate::pipeline_compile::set_source(crate::WALK_SOURCE);
        }
        let chunker: Option<TileChunker> = if plan.chunk_scope {
            Some(TileChunker::new(
                device,
                if chunk_walk || optics {
                    iter_shader
                } else {
                    &shader
                },
                &iter_bgl,
                plan.fe,
                plan.state_size,
                plan.occupancy,
                plan.rn_bla,
                plan.aux,
                chunk_walk,
                req.mass_term(),
                cache,
            ))
        } else {
            None
        };
        let running_read = make_running_read(device);

        let uniform = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let iter_uniform = uniform("export.iter_uniform", std::mem::size_of::<IterUniforms>() as u64);
        let color_uniform = uniform("export.color_uniform", std::mem::size_of::<ColorUniforms>() as u64);

        let orbit_buf = req.upload_reference(device, queue)?;
        let counters_buf = crate::make_counters_buf(device);
        let counters_read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("export.counters_read"),
            size: (crate::COUNTER_SLOTS * 4) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let iter_bg = make_iter_bg(device, &iter_bgl, &iter_uniform, &orbit_buf, &counters_buf);

        // Coloring uniform is constant across tiles; step is the full-resolution step. So is the
        // palette LUT beside it — one write, then every tile colors through the same table.
        let lut_buf = crate::make_lut_buffer(device);
        let (lut_len, lut_smooth) = crate::write_lut(queue, &lut_buf, &req.lut, req.lut_smooth);
        let iw = req.interior.upload(queue, &lut_buf);
        let eqw = crate::eq_words(req.equalize.as_ref(), req.palette_fade.equalize.as_ref());
        // The map about the frame's count base (coloring plan D2; base 0: the request's words).
        let (map_offset, map_lo, fade_offset, fade_lo) = req.count_map_words();
        let cu = ColorUniforms {
            lut_len,
            cycle: req.cycle,
            offset: map_offset,
            ss,
            light: req.light,
            light_angle: req.light_angle,
            light_height: req.light_height,
            de_on: req.de_on,
            de_strength: req.de_strength,
            de_width: req.de_width,
            de_phase: req.de_phase,
            color_method: req.color_method,
            aa_filter: req.aa_filter.max(1),
            reproject: 0,
            uv_offset: [0.0, 0.0],
            uv_scale: 1.0,
            vig_on: req.vignette.on,
            vig_dim: req.vignette.dim,
            vig_soft: req.vignette.soft,
            vig_center: req.vignette.center,
            vig_radius: req.vignette.radius,
            lut_smooth,
            interior_col: req.interior_col,
            out_res: [w as f32, h as f32],
            norm_mode: req.norm_mode,
            norm_lo: map_lo,
            aa_palette: req.aa_palette.gpu_word(),
            fade_weight: req.palette_fade.weight,
            fade_mode: req.palette_fade.mode,
            fade_lo,
            fade_cycle: req.palette_fade.cycle,
            fade_offset,
            // Each tile is the texture's own base (`w·ss` samples across `w` pixels).
            display_w: 0.0,
            interior_mode: iw.mode,
            lut2_len: iw.lut2_len,
            lut2_smooth: iw.lut2_smooth,
            interior_cycle: iw.cycle,
            interior_offset: iw.offset,
            aa_ln_p: crate::aa_ln_p(req.formula),
            aa_scale: crate::aa_scale(req.aa_sample),
            tap_stride: 0,
            band_tex_center: crate::band_texture_words(req.color_method, req.band_texture).2,
            hook_p: req.hook_params,
            wrap: req.wrap,
            steps: req.steps,
            edge_mode: req.edge.mode,
            edge_curve: req.edge.curve,
            edge_px: req.edge.width,
            edge_strength: req.edge.strength,
            band_tex: crate::band_texture_words(req.color_method, req.band_texture).0,
            band_tex_amount: crate::band_texture_words(req.color_method, req.band_texture).1,
            edge_col: [req.edge.color[0], req.edge.color[1], req.edge.color[2], 1.0],
            grid_on: req.grid.gpu_on(),
            grid_spacing: req.grid.spacing,
            grid_width: req.grid.width,
            grid_strength: req.grid.strength,
            grid_col: req.grid.gpu_color(),
            relief_steep_px: req.relief.gpu_steep_px(),
            relief_highlight: req.relief.gpu_highlight(),
            relief_shininess: req.relief.shininess,
            tile_apron: 0,
            relief_hl_col: req.relief.gpu_color(),
            eq: eqw.row,
            eq_knots: eqw.knots,
            fade_eq_knots: eqw.fade_knots,
            band_tex_near: crate::band_texture_words(req.color_method, req.band_texture).3,
            layer_stat: crate::stat_layer_words(req.color_method, req.stat_layer, &req.stat_fit).0,
            layer_blend: crate::stat_layer_words(req.color_method, req.stat_layer, &req.stat_fit).1,
            layer_contrast: crate::stat_layer_words(
                req.color_method,
                req.stat_layer,
                &req.stat_fit,
            )
            .2,
            layer_opacity: crate::stat_layer_words(req.color_method, req.stat_layer, &req.stat_fit)
                .3,
            layer_center: crate::stat_layer_words(req.color_method, req.stat_layer, &req.stat_fit)
                .4,
            uv_turn: [0.0; 2],
            bump_stat: crate::stat_bump_words(req.color_method, req.stat_bump, &req.stat_fit).0,
            bump_height: crate::stat_bump_words(req.color_method, req.stat_bump, &req.stat_fit).1,
            bump_center: crate::stat_bump_words(req.color_method, req.stat_bump, &req.stat_fit).2,
            period_strength: iw.period_strength,
            gloss_stat: crate::stat_gloss_words(req.color_method, req.stat_gloss, &req.stat_fit).0,
            gloss_amount: crate::stat_gloss_words(req.color_method, req.stat_gloss, &req.stat_fit)
                .1,
            gloss_center: crate::stat_gloss_words(req.color_method, req.stat_gloss, &req.stat_fit)
                .2,
            count_base: req.count_base_fixed() as f32,
            angle_phase: req.angle.gpu_phase(),
            binary_strength: req.angle.gpu_binary(),
            angle_nu_floor: crate::angle_form_words(req.formula).0,
            ray_base: crate::angle_form_words(req.formula).1,
            period_trap_lo: iw.period_trap[0],
            period_trap_k: iw.period_trap[1],
            bump_contrast: crate::stat_bump_words(req.color_method, req.stat_bump, &req.stat_fit).3,
            gloss_contrast: crate::stat_gloss_words(
                req.color_method,
                req.stat_gloss,
                &req.stat_fit,
            )
            .3,
            shape_kind: req.shape_kind.gpu_id(),
            settles: u32::from(req.settled_lanes()),
            _pad_shape: [0; 2],
        };
        queue.write_buffer(&color_uniform, 0, bytemuck::bytes_of(&cu));
        let split = |v: f64| -> (f32, f32) {
            let hi = v as f32;
            (hi, (v - hi as f64) as f32)
        };
        // Step mantissa = span_mantissa (already × 2^-delta_exp) / texdim — O(1), no overflow.
        let (sxh, sxl) = split(req.span_mantissa.x / (w as f64 * ss as f64));
        let (syh, syl) = split(req.span_mantissa.y / (h as f64 * ss as f64));
        Ok(Self {
            device,
            queue,
            req,
            plan,
            iter_pipeline,
            color_pipeline,
            color_bgl,
            chunker,
            pricer: ChunkPricer::for_pass(req.pass_ms)
                .with_card(req.card_step_ms_priced(plan.aux.is_some()), plan_tile_samples(&plan))
                .with_serial(req.chunk_serial_ms(plan.aux.is_some())),
            steps: StepPricer::for_pass(req.pass_ms).with_card(card_step_ms(req.mode)),
            running_read,
            iter_uniform,
            color_uniform,
            counters_buf,
            counters_read,
            iter_bg,
            lut_buf,
            _orbit_buf: orbit_buf,
            step: [sxh, sxl, syh, syl],
            full: [w as f32 * ss as f32, h as f32 * ss as f32],
            fold: req.ref_fold(),
            cu,
            iter_only: false,
        })
    }

    /// Render the tile at output pixel `(tx0, ty0)`, `tw`×`th`.
    fn tile(&mut self, tx0: u32, ty0: u32, tw: u32, th: u32, cancel: &std::sync::atomic::AtomicBool) -> Result<TileOut, GpuError> {
        let (device, queue, req) = (self.device, self.queue, self.req);
        let ss = self.plan.ss;
        let t_tile = std::time::Instant::now();
        let (mut iterate_ms, mut color_ms, mut max_dispatch_ms, mut max_work, mut packs) = (0.0f64, 0.0f64, 0.0f64, 0u64, 0u32);
        // A lit export's apron (`ExportPlan::apron`): output pixels past each side that has a
        // neighboring tile, iterated with the tile so the color pass reads the frame's pixels
        // there. Never for an iterate-only tile, whose texture is read back as the tile.
        let apron = if self.iter_only { 0 } else { self.plan.apron };
        let sides = tile_apron_sides(tx0, ty0, tw, th, self.plan.w, self.plan.h, apron);
        let [al, at, ar, ab] = sides;
        let iw = (tw + al + ar) * ss;
        let ih = (th + at + ab) * ss;
        // The color uniforms' per-tile words: the apron, and a spotlight in the tile's own
        // coordinates (`tile_vignette`).
        let spot = self.cu.vig_on == 1;
        if apron > 0 || spot {
            let mut cu = ColorUniforms { tile_apron: pack_tile_apron(sides), ..self.cu };
            if spot {
                let (c, r, s) = tile_vignette(self.cu.vig_center, self.cu.vig_radius, self.cu.vig_soft, tx0, ty0, tw, th, self.plan.w, self.plan.h);
                (cu.vig_center, cu.vig_radius, cu.vig_soft) = (c, r, s);
            }
            queue.write_buffer(&self.color_uniform, 0, bytemuck::bytes_of(&cu));
        }
        let [sxh, sxl, syh, syl] = self.step;

        let mut iu = IterUniforms {
            step: [sxh, sxl, syh, syl],
            ref_offset: req.ref_offset.to_array(),
            center: req.center,
            julia_c: req.julia_c,
            res: self.full,
            px_offset: [((tx0 - al) * ss) as f32 + req.jitter[0] * ss as f32, ((ty0 - at) * ss) as f32 + req.jitter[1] * ss as f32],
            max_iter: req.max_iter,
            orbit_len: req.orbit_len,
            mode: req.mode,
            formula: req.formula,
            julia: req.julia,
            delta_exp: req.delta_exp,
            orbit_stats: req.iter_stats().bits(),
            stripe_freq: req.stripe_freq,
            trap_type: req.trap_type,
            aux_on: crate::aux_on_word(
                req.iter_stats().accumulates(),
                req.stripe_tail,
                req.stripe_tail_len,
                req.shape_kind.gpu_id(),
            ),
            sa_skip: req.sa_skip,
            glitch_on: req.glitch_on,
            sa_a: req.sa_a,
            sa_b: req.sa_b,
            sa_c: req.sa_c,
            sa_a_exp: req.sa_a_exp,
            sa_b_exp: req.sa_b_exp,
            sa_c_exp: req.sa_c_exp,
            bla_on: req.bla_on,
            start_iter: 0,
            end_iter: 0,
            gather: [0; 2],
            tail: crate::tail_word(
                req.walks_period(),
                req.interior.shading.walks_distance(),
                req.settled_lanes(),
            ),
            rn: req.rn_uniform(),
            map: req.map,
            fold: self.fold,
            trap: crate::trap_uniform(req.trap_place),
            trap_in: crate::trap_in_uniform(req.trap_type, req.trap_place, req.trap_in, req.iter_stats().has(fractadyne_core::coloring::Stat::Trap)).0,
            trap_in_row: crate::trap_in_uniform(req.trap_type, req.trap_place, req.trap_in, req.iter_stats().has(fractadyne_core::coloring::Stat::Trap)).1,
            outline_row: req.outline_row(),
            trap_tail: crate::trap_tail_row(req.trap_tail, req.iter_stats().has(fractadyne_core::coloring::Stat::Trap)),
            count_row: crate::count_row(req.count_base_fixed()),
            view_rot: crate::view_rot_row(req.rotation),
            basin_a: crate::basin_rows(req.basin.as_ref()).0,
            basin_k: crate::basin_rows(req.basin.as_ref()).1,
            cparam: crate::custom::uniform_params(req.custom.as_deref()),
            cycle_stop: crate::cycle_stop_row(req.cycle_stop),
            stat_hist: req.stat_hist.row(),
            trap_wave: crate::trap_wave_rows(
                req.trap_type,
                req.trap_place,
                req.trap_in,
                req.iter_stats().has(fractadyne_core::coloring::Stat::Trap),
                req.drum_tables_base(),
            )
            .0,
            trap_in_wave: crate::trap_wave_rows(
                req.trap_type,
                req.trap_place,
                req.trap_in,
                req.iter_stats().has(fractadyne_core::coloring::Stat::Trap),
                req.drum_tables_base(),
            )
            .1,
            mass_head: crate::mass_rows(req.masses.as_ref()).0,
            mass_rows: crate::mass_rows(req.masses.as_ref()).1,
            optic_head: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).0,
            optic_soft: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).1,
            optic_rows: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).2,
        };
        queue.write_buffer(&self.iter_uniform, 0, bytemuck::bytes_of(&iu));

        // An iterate-only tile reads its iteration texture back, so that one can be copied from;
        // every other tile keeps the plain one.
        let iter_tex = self.iter_only.then(|| {
            debug_assert_eq!((iw, ih), (tw, th), "an iterate-only tile needs ss = 1");
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("export.iter_tex_read"),
                size: wgpu::Extent3d { width: iw.max(1), height: ih.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::ITER_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        });
        let iter_view = match &iter_tex {
            Some(t) => t.create_view(&wgpu::TextureViewDescriptor::default()),
            None => make_iter_texture(device, [iw, ih]),
        };
        // ...and its aux target too where the frame carries the final angle (coloring plan D1): a
        // normalized export colors from both, and a split read only the iteration values, so such
        // an export rendered on one card.
        let aux_tex = (self.iter_only && !req.iter_stats().is_empty()).then(|| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("export.aux_tex_read"),
                size: wgpu::Extent3d { width: iw.max(1), height: ih.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::ITER_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        });
        let aux_view = match &aux_tex {
            Some(t) => t.create_view(&wgpu::TextureViewDescriptor::default()),
            None => make_iter_texture(device, [iw, ih]),
        };
        let color_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("export.color_tex"),
            size: wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: EXPORT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let color_bg =
            make_color_bg(device, &self.color_bgl, &self.color_uniform, &self.lut_buf, &iter_view, &aux_view);

        let bpp = 16u32; // Rgba32Float
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let unpadded_bpr = tw * bpp;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let out_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("export.readback"),
            size: (padded_bpr * th) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let aux_buf = aux_tex.as_ref().map(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("export.aux_readback"),
                size: (padded_bpr * th) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });

        // Per-pass GPU timestamps — unconditional since D3.1 (the tile already blocks on
        // poll(Wait), so the extra 32-byte map is marginal). Four queries: iterate
        // begin/end (0,1) and color begin/end (2,3), resolved and read after the poll.
        let ts = if device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            let set = device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("export.timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count: 4,
            });
            let resolve = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("export.ts_resolve"),
                size: 256, // >= 4*8 bytes and a multiple of QUERY_RESOLVE_BUFFER_ALIGNMENT
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let read = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("export.ts_read"),
                size: 32,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            Some((set, resolve, read))
        } else {
            None
        };

        // Chunked tiles iterate BEFORE the main encoder: each window is its own polled
        // submission (that is the whole point), and the first window clears the counters.
        let chunked = match self.chunker.as_ref() {
            Some(ch) if self.plan.occupancy => {
                let (passes, read_set, max_chunk) = ch.run_tile_steps(
                    device, queue, &self.iter_bg, &self.counters_buf, &self.running_read, &mut iu,
                    &self.iter_uniform, [iw, ih], req.max_iter, &mut self.steps, Some(cancel), None,
                    &mut iterate_ms, &mut max_work, &mut packs,
                )?;
                max_dispatch_ms = max_dispatch_ms.max(max_chunk);
                Some((passes, read_set))
            }
            Some(ch) => {
                let (passes, read_set, max_chunk) = ch.run_tile(
                    device, queue, &self.iter_bg, &self.counters_buf, &mut iu, &self.iter_uniform,
                    [iw, ih], req.max_iter, &mut self.pricer, Some(cancel), None,
                    &mut iterate_ms, &mut max_work,
                )?;
                max_dispatch_ms = max_dispatch_ms.max(max_chunk);
                Some((passes, read_set))
            }
            None => None,
        };
        if chunked.is_none() {
            // The classic single-dispatch iterate below runs the whole ask in one pass.
            crate::dispatch_guard::admit(req.mode, req.formula, iw as u64 * ih as u64 * req.max_iter as u64)?;
        }
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("export.encoder"),
        });
        if chunked.is_none() {
            // Zero the event counters before THIS tile's iterate pass, so each tile's counts
            // are read back independently and summed in u64 (no cross-tile u32 wrap). On a
            // chunked tile the first window's encoder already did this.
            enc.clear_buffer(&self.counters_buf, 0, None);
        }
        {
            let attach = |v| Some(wgpu::RenderPassColorAttachment {
                view: v,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            });
            // Chunked: settle the ping-pong state into the tile's G-buffer (`fs_resolve`),
            // so the color pass below is oblivious to how the iterate was dispatched.
            // Unchunked: the classic single-dispatch iterate. Either way the pass writes
            // iter/aux and the iterate timestamps bracket it.
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("export.iter_pass"),
                color_attachments: &[attach(&iter_view), attach(&aux_view)],
                depth_stencil_attachment: None,
                timestamp_writes: ts.as_ref().map(|(set, _, _)| {
                    wgpu::RenderPassTimestampWrites {
                        query_set: set,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }
                }),
                occlusion_query_set: None,
            });
            match (self.chunker.as_ref(), chunked) {
                (Some(ch), Some((_, read_set))) => {
                    pass.set_pipeline(&ch.resolve_pipeline);
                    pass.set_bind_group(0, &self.iter_bg, &[]);
                    pass.set_bind_group(1, &ch.state_bg[read_set], &[]);
                    pass.draw(0..3, 0..1);
                }
                _ => {
                    pass.set_pipeline(self.iter_pipeline.for_mode(self.req.mode));
                    pass.set_bind_group(0, &self.iter_bg, &[]);
                    pass.draw(0..3, 0..1);
                }
            }
        }
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("export.color_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: ts.as_ref().map(|(set, _, _)| {
                    wgpu::RenderPassTimestampWrites {
                        query_set: set,
                        beginning_of_pass_write_index: Some(2),
                        end_of_pass_write_index: Some(3),
                    }
                }),
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.color_pipeline);
            pass.set_bind_group(0, &color_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        if let Some((set, resolve, read)) = &ts {
            enc.resolve_query_set(set, 0..4, resolve, 0);
            enc.copy_buffer_to_buffer(resolve, 0, read, 0, 32);
        }
        enc.copy_buffer_to_buffer(
            &self.counters_buf, 0, &self.counters_read, 0, (crate::COUNTER_SLOTS * 4) as u64,
        );
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                // The colors, or for an iterate-only tile the iteration values (same format, same
                // size at ss = 1). The color pass above still runs: it keeps the timestamp layout.
                texture: iter_tex.as_ref().unwrap_or(&color_tex),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &out_buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(th),
                },
            },
            wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
        );
        if let (Some(tex), Some(buf)) = (&aux_tex, &aux_buf) {
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                wgpu::TexelCopyBufferInfo {
                    buffer: buf,
                    layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded_bpr), rows_per_image: Some(th) },
                },
                wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
            );
        }
        queue.submit(std::iter::once(enc.finish()));

        let slice = out_buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        // The aux readback is driven by the same submission: the poll that completes the one above
        // has fired its callback too.
        let aux_rx = aux_buf.as_ref().map(|buf| {
            let (atx, arx) = std::sync::mpsc::channel();
            buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                let _ = atx.send(r);
            });
            arx
        });
        let ts_rx = ts.as_ref().map(|(_, _, read)| {
            let (ttx, trx) = std::sync::mpsc::channel();
            read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                let _ = ttx.send(r);
            });
            trx
        });
        let (ctx_, ctr_rx) = std::sync::mpsc::channel();
        self.counters_read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = ctx_.send(r);
        });
        // Bounded wait for THIS tile's output readback instead of an unbounded `poll(Wait)`:
        // honors the export's cancel flag (shutdown / superseded) and surfaces a lost device
        // rather than hanging the export worker. The counter/timestamp `recv()`s below are
        // driven by the same submission, so the poll that completes this one has already fired
        // their callbacks — they no longer block.
        await_readback(device, &rx, Some(cancel), None).into_result()?;

        // This tile's event counts (u64: the caller sums them across tiles).
        let mut counters = [0u64; crate::COUNTER_SLOTS];
        if ctr_rx.recv().map(|r| r.is_ok()).unwrap_or(false) {
            let mapped = self.counters_read.slice(..).get_mapped_range();
            let tile_ctr: &[u32] = bytemuck::cast_slice(&mapped[..crate::COUNTER_SLOTS * 4]);
            for (sum, &c) in counters.iter_mut().zip(tile_ctr) {
                *sum += c as u64;
            }
            drop(mapped);
            self.counters_read.unmap();
        }

        // Resolved timestamps → pure-GPU iterate/color ms (ticks × the queue's timestamp
        // period), accumulated into the active `timing::capture` scope.
        if let (Some((_, _, read)), Some(ts_rx)) = (&ts, &ts_rx) {
            if ts_rx.recv().map(|r| r.is_ok()).unwrap_or(false) {
                let mapped = read.slice(..).get_mapped_range();
                let t: &[u64] = bytemuck::cast_slice(&mapped[..32]);
                let period = queue.get_timestamp_period() as f64; // ns per tick
                let it_ms = t[1].saturating_sub(t[0]) as f64 * period / 1.0e6;
                let co_ms = t[3].saturating_sub(t[2]) as f64 * period / 1.0e6;
                drop(mapped);
                read.unmap();
                iterate_ms += it_ms;
                color_ms += co_ms;
                crate::timing::accumulate(it_ms, co_ms);
                crate::pass_sink::report(it_ms + co_ms);
            }
        }

        let data = slice.get_mapped_range();
        let row_floats = (tw * 4) as usize;
        let mut rgba = vec![0.0_f32; row_floats * th as usize];
        for r in 0..th as usize {
            let src = r * padded_bpr as usize;
            let src_row: &[f32] = bytemuck::cast_slice(&data[src..src + unpadded_bpr as usize]);
            rgba[r * row_floats..(r + 1) * row_floats].copy_from_slice(src_row);
        }
        drop(data);
        out_buf.unmap();
        let mut aux = Vec::new();
        if let (Some(buf), Some(arx)) = (&aux_buf, aux_rx) {
            if !arx.recv().map(|r| r.is_ok()).unwrap_or(false) {
                return Err(GpuError::Readback("the tile's aux plane could not be read back".into()));
            }
            let data = buf.slice(..).get_mapped_range();
            aux = vec![0.0_f32; row_floats * th as usize];
            for r in 0..th as usize {
                let src = r * padded_bpr as usize;
                let src_row: &[f32] = bytemuck::cast_slice(&data[src..src + unpadded_bpr as usize]);
                aux[r * row_floats..(r + 1) * row_floats].copy_from_slice(src_row);
            }
            drop(data);
            buf.unmap();
        }

        let wall_ms = t_tile.elapsed().as_secs_f64() * 1000.0;
        if chunked.is_none() {
            max_dispatch_ms = max_dispatch_ms.max(wall_ms);
            max_work = max_work.max(iw as u64 * ih as u64 * req.max_iter as u64);
            // An UNCHUNKED tile is still evidence: it ran the full ask in `wall_ms`, so it
            // prices the serial chain exactly as a window would. Feeding it in is what keeps
            // the lazy trigger honest — a render whose ask fits one opening window but whose
            // tiles turn out slow anyway will raise the high-water mark here, shrink the
            // opening below the ask, and start chunking from the next tile on. (The wall
            // includes readback and the color pass, so it over-prices slightly — the safe
            // direction: chunking engages sooner, never later.)
            self.pricer.observe(req.max_iter, wall_ms);
        }
        Ok(TileOut {
            x0: tx0,
            y0: ty0,
            w: tw,
            h: th,
            rgba,
            aux,
            counters,
            iterate_ms,
            color_ms,
            wall_ms,
            chunked: chunked.map(|(p, _)| p),
            max_dispatch_ms,
            max_work,
            packs,
        })
    }
}

/// The running totals of a render's tiles, and the image they are assembled into.
struct TileSum {
    w: u32,
    pixels: Vec<f32>,
    /// The aux plane the same way, from tiles that read theirs back ([`TileOut::aux`]); else empty.
    aux: Vec<f32>,
    ctr_sum: [u64; crate::COUNTER_SLOTS],
    iterate_ms: f64,
    color_ms: f64,
    max_dispatch_ms: f64,
    max_work: u64,
    tiles_total: u32,
    tiles_chunked: u32,
    chunk_passes: u32,
    packs: u32,
    done_px: u64,
}

impl TileSum {
    fn new(w: u32, h: u32) -> Self {
        Self {
            w,
            pixels: vec![0.0_f32; (w as usize) * (h as usize) * 4],
            aux: Vec::new(),
            ctr_sum: [0; crate::COUNTER_SLOTS],
            iterate_ms: 0.0,
            color_ms: 0.0,
            max_dispatch_ms: 0.0,
            max_work: 0,
            tiles_total: 0,
            tiles_chunked: 0,
            chunk_passes: 0,
            packs: 0,
            done_px: 0,
        }
    }

    fn add(&mut self, t: &TileOut) {
        let row_floats = (t.w * 4) as usize;
        for r in 0..t.h {
            let dst = (((t.y0 + r) * self.w + t.x0) * 4) as usize;
            self.pixels[dst..dst + row_floats].copy_from_slice(&t.rgba[r as usize * row_floats..(r as usize + 1) * row_floats]);
        }
        if !t.aux.is_empty() {
            if self.aux.is_empty() {
                self.aux = vec![0.0_f32; self.pixels.len()];
            }
            for r in 0..t.h {
                let dst = (((t.y0 + r) * self.w + t.x0) * 4) as usize;
                self.aux[dst..dst + row_floats].copy_from_slice(&t.aux[r as usize * row_floats..(r as usize + 1) * row_floats]);
            }
        }
        for (sum, &c) in self.ctr_sum.iter_mut().zip(&t.counters) {
            *sum += c;
        }
        self.iterate_ms += t.iterate_ms;
        self.color_ms += t.color_ms;
        self.max_dispatch_ms = self.max_dispatch_ms.max(t.max_dispatch_ms);
        self.max_work = self.max_work.max(t.max_work);
        self.tiles_total += 1;
        self.tiles_chunked += u32::from(t.chunked.is_some());
        self.chunk_passes += t.chunked.unwrap_or(0);
        self.packs += t.packs;
        self.done_px += (t.w as u64) * (t.h as u64);
    }

    fn finish(self, h: u32, ss: u32) -> ExportResult {
        ExportResult {
            count_base: 0,
            width: self.w,
            height: h,
            ss,
            pixels: self.pixels,
            iterate_ms: self.iterate_ms,
            color_ms: self.color_ms,
            counters: self.ctr_sum,
            max_dispatch_ms: self.max_dispatch_ms,
            max_dispatch_work: self.max_work,
            chunk_passes: self.chunk_passes,
            tiles_total: self.tiles_total,
            tiles_chunked: self.tiles_chunked,
            packs: self.packs,
            aux: self.aux,
        }
    }
}

/// The tile budget of the pass that measures a frame's lowest count ([`measure_count_base`]): the
/// app's correction passes' (`CORRECT_WORK_BUDGET`), which tile a raw plane for the same safety.
const COUNT_BASE_PASS_BUDGET: u64 = 2_000_000_000;

/// The base a frame's counts are stored at when its request leaves it to the render
/// ([`crate::CountBase::Auto`], coloring plan D2): 0 where a base cannot apply
/// ([`ExportRequest::count_base_applies`]) or the budget stops short of [`crate::COUNT_BASE_MIN`];
/// else measured. `None`: the request's own base, already fixed.
fn resolve_count_base(device: &wgpu::Device, queue: &wgpu::Queue, req: &ExportRequest) -> Result<Option<ExportRequest>, GpuError> {
    if req.count_base != crate::CountBase::Auto {
        return Ok(None);
    }
    let base = if req.count_base_applies() && req.max_iter >= crate::COUNT_BASE_MIN { measure_count_base(device, queue, req)? } else { 0 };
    Ok(Some(ExportRequest { count_base: crate::CountBase::Fixed(base), ..req.clone() }))
}

/// A frame's count base from its lowest escape count ([`crate::count_base_for`]), read from the
/// raw plane of the same view at a quarter of its size, one sample a pixel, at base 0: a sixteenth
/// of the samples, and the base sits a whole [`crate::COUNT_BASE_STEP`] below what it found, room
/// for the lower counts between its samples.
fn measure_count_base(device: &wgpu::Device, queue: &wgpu::Queue, req: &ExportRequest) -> Result<u32, GpuError> {
    let pre = ExportRequest {
        width: (req.width / 4).max(16),
        height: (req.height / 4).max(16),
        ss: 1,
        jitter: [0.0, 0.0],
        tile_px_max: None,
        count_base: crate::CountBase::Fixed(0),
        ..req.clone()
    };
    let r = render_iter_tiled(device, queue, &pre, COUNT_BASE_PASS_BUDGET, None, None, None)?;
    let min = r.pixels.chunks_exact(4).map(|p| p[0]).filter(|v| *v >= 0.0).fold(f32::INFINITY, f32::min);
    Ok(crate::count_base_for(min.is_finite().then_some(f64::from(min))))
}

/// Whether a frame rendered at the base its render chose must be rendered again at 0: a pixel
/// escaped below the base (`CTR_BELOW_BASE`), which the measuring pass's samples missed. Its colors
/// are then the frame's as before D2, never worse.
fn below_count_base(auto: bool, out: &ExportResult) -> bool {
    let below = out.counters[crate::CTR_BELOW_BASE];
    if auto && out.count_base > 0 && below > 0 {
        eprintln!("[fd-export] count base {}: {below} samples escaped below it; rendered again at 0", out.count_base);
        return true;
    }
    false
}

fn render_export_impl(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    progress: &std::sync::atomic::AtomicU32,
    cancel: &std::sync::atomic::AtomicBool,
    allow_chunking: bool,
    cache: Option<&ExportCache>,
) -> Result<ExportResult, GpuError> {
    let auto = req.count_base == crate::CountBase::Auto;
    let resolved = resolve_count_base(device, queue, req)?;
    let req = resolved.as_ref().unwrap_or(req);
    let out = render_export_at(device, queue, req, progress, cancel, allow_chunking, cache)?;
    if below_count_base(auto, &out) {
        let again = ExportRequest { count_base: crate::CountBase::Fixed(0), ..req.clone() };
        return render_export_at(device, queue, &again, progress, cancel, allow_chunking, cache);
    }
    Ok(out)
}

/// [`render_export_impl`] at the request's own base (`count_base_fixed`).
fn render_export_at(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    progress: &std::sync::atomic::AtomicU32,
    cancel: &std::sync::atomic::AtomicBool,
    allow_chunking: bool,
    cache: Option<&ExportCache>,
) -> Result<ExportResult, GpuError> {
    use std::sync::atomic::Ordering::Relaxed;
    let plan = export_plan(&device.limits(), req, allow_chunking);
    // A frame with masses that cannot chunk runs whole: only so many iterations (`masses_whole_guard`).
    req.masses_whole_guard(plan.chunk_scope)?;
    let (w, h, ss, tile) = (plan.w, plan.h, plan.ss, plan.tile);
    let mut renderer = TileRenderer::new(device, queue, req, plan, cache)?;
    let mut sum = TileSum::new(w, h);

    // Wall-adaptive cap (see `export_tile_cap`, `TileCap`): starts at the nominal bound, then prices
    // every subsequent tile from the last one's measured wall time. Progress is by PIXELS because the
    // tile count is no longer fixed.
    let mut tcap = TileCap::new(tile);
    let total_px = (w as u64).saturating_mul(h as u64).max(1);

    let mut ty0 = 0u32;
    while ty0 < h {
        let th = if plan.occupancy { plan.row_h.min(h - ty0) } else { tcap.cap.min(h - ty0) };
        let mut tx0 = 0u32;
        while tx0 < w {
            if cancel.load(Relaxed) {
                return Err(GpuError::Canceled);
            }
            let cap = tcap.cap;
            let tw = if plan.occupancy { plan.col_w.min(w - tx0) } else { cap.min(w - tx0).min(th.max(16)) };
            let out = renderer.tile(tx0, ty0, tw, th, cancel)?;
            sum.add(&out);
            progress.store(((sum.done_px.saturating_mul(1000)) / total_px) as u32, Relaxed);
            let chunk_passes = out.chunked.unwrap_or(0);
            if tile_trace_on() {
                eprintln!(
                    "[fd-export] tile {tx0},{ty0} {tw}x{th} ss={ss} wall={:.1}ms \
cap={cap} chunks={chunk_passes} steps={}", out.wall_ms, plan.occupancy
                );
            }
            // Step-bounded tiles keep their size: the step cap bounds each pass, and shrinking the
            // area would only give back the occupancy the tile exists for.
            if chunk_passes <= 1 && !plan.occupancy {
                tcap.observe(tw as u64 * th as u64, out.wall_ms);
            }
            // else: serial regime — the wall is dwell-chain time, which shrinking the AREA cannot
            // reduce (it only multiplies how many chains the frame pays; the same wrong-actuator
            // retreat as the home-from-deep device loss). The chunk windows already bound every
            // dispatch, so the area cap holds its value here.
            tx0 += tw;
        }
        ty0 += th;
    }
    let mut out = sum.finish(h, ss);
    out.count_base = req.count_base_fixed();
    Ok(out)
}

/// The fixed tile grid of a multi-device render, in raster order. Step-bounded (occupancy) tiles
/// are the grid a single device uses too, so a split render is that render's tiles exactly; the
/// others are `tile` squares laid out as the single-device loop lays them before its wall-adaptive
/// cap has moved (a split render has no one device's wall time to adapt to).
fn multi_tile_rects(plan: &ExportPlan) -> Vec<[u32; 4]> {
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

/// The readback the step-bounded runner reads after every pass: the step accounting
/// (`CTR_STEP_PX` up to and including `CTR_CHUNK_RUNNING`), so the tile trace can price each pass
/// by the steps it executed. Its last word is the running count the loop stops on.
const RUNNING_READ_WORDS: usize = crate::CTR_CHUNK_RUNNING - crate::CTR_STEP_PX + 1;

fn make_running_read(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("export.running_read"),
        size: (RUNNING_READ_WORDS * 4) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Tiled variant of [`render_iter`]: renders the raw iteration texture in **bounded per-tile
/// dispatches** (each ≈ `work_budget` nominal steps) and reassembles the full `width×height`
/// RGBA32F buffer. The point is that no single GPU submission runs long enough to trip the OS
/// watchdog or to hang uninterruptibly on the deep-interior "dark dendrite core" pixels that no
/// acceleration (SA/BLA) can skip — the pathology that made multi-reference glitch correction run
/// for hours. `deadline` is checked between tiles: once it passes, the render returns
/// `GpuError::Canceled`, so the correction loop can keep whatever it has already merged and stop
/// instead of blocking. `ss = 1` (the correction path never supersamples); emits the iteration
/// texture (not a colored image) so the caller can find glitched pixels (`smooth_iter < -1.5`).
///
/// ⭐`roi` (region of interest) is a `width*height` mask of the pixels the caller will actually
/// READ; tiles containing none of them are skipped entirely and their pixels are left ZERO. This
/// exists because the multi-reference corrector re-rendered the WHOLE FRAME once per extra
/// reference to repair a handful of pixels — measured at 1.3e6×, passes 5..64 each re-iterated
/// all 2,073,600 pixels to resolve one or two, and correction ate 10.2 s of an 11.1 s render.
/// Restricting each pass to the tiles that still contain glitched pixels changes NO output (the
/// caller adopts only the pixels it asked for) and removes almost all of that cost. `None`
/// renders the full frame.
///
/// ⚠A skipped tile's pixels read back as 0.0, which is a *valid-looking* escape value — so a
/// caller passing `roi` must never read outside its own mask.
/// Reusable, size-independent iterate scaffolding for [`render_iter_tiled`]: the WGSL module, the
/// iterate bind-group layout, and the `fs_iterate` pipeline. Building these costs a WGSL compile
/// (~9 ms) plus pipeline creation, and it is IDENTICAL for every call on a given device — nothing
/// here depends on the request, tile size, or ROI. The multi-reference corrector calls
/// `render_iter_tiled` up to 64 times per render (once for the base pass, once per ROI correction
/// pass), so hoisting this out of the per-call path — the same move [`GatherPass`] already makes —
/// removes that repeated setup (measured at ~7 s over a correction-heavy render, 14.3 → 21.7 s).
///
/// Pass `Some(&scaffold)` to reuse it; `None` makes `render_iter_tiled` build a private one, exactly
/// as it always did. The chunker's own pipelines are still built per call, but from this cached
/// shader rather than a fresh compile.
pub struct IterScaffold {
    shader: wgpu::ShaderModule,
    iter_bgl: wgpu::BindGroupLayout,
    /// `fs_iterate`, whole or split by precision mode (`iter_split`).
    iter_pipeline: crate::iter_split::ModePipelines,
}

impl IterScaffold {
    pub fn new(device: &wgpu::Device) -> Self {
        Self::new_for(
            device,
            None,
            fractadyne_core::coloring::TrapTier::Base,
            false,
            false,
            false,
        )
    }

    /// For a custom formula's module (`None` = the fixed one).
    /// `tier`: with the trap shapes up to it compiled in ([`ExportRequest::trap_tier`]); `walk`: with
    /// the period's walk ([`ExportRequest::period_walk`]); `shape`: with the orbit's shape
    /// ([`ExportRequest::shape_pipelines`]); `masses`: with the masses' term
    /// ([`ExportRequest::masses_pipelines`]).
    fn new_for(
        device: &wgpu::Device,
        custom: Option<&crate::custom::CustomShader>,
        tier: fractadyne_core::coloring::TrapTier,
        walk: bool,
        shape: bool,
        masses: impl Into<crate::MassTerm>,
    ) -> Self {
        // Split on OpenGL (`iter_split`); a custom formula's module keeps its own, leaner mode 2. A
        // period frame's, the walk's module (`renderer_wgsl_walk`); a frame with an element's, the
        // mirrors' (`renderer_wgsl_optics`).
        let masses: crate::MassTerm = masses.into();
        let split = custom
            .is_none()
            .then_some(crate::renderer_wgsl_for(walk, masses));
        let shader = if masses.optics() {
            crate::optics_module_for(device, masses)
        } else if walk {
            crate::walk_shader_module(device)
        } else {
            crate::shader_module_for(device, custom)
        };
        Self::from_shader(device, shader, split, tier, walk, shape, masses)
    }

    /// For an exponential-map strip: the strip module ([`crate::strip`]), which every pipeline of a
    /// strip's render — its chunk passes, packed passes and resolve — is built from.
    fn new_strip(device: &wgpu::Device) -> Self {
        let src = crate::strip::source().expect("the strip module's slots");
        Self::from_shader(
            device,
            crate::strip::module(device),
            Some(&src),
            fractadyne_core::coloring::TrapTier::Base,
            false,
            false,
            false,
        )
    }

    /// `split_src`: the source `shader` was made from, when its iterate pipeline may be split.
    fn from_shader(
        device: &wgpu::Device,
        shader: wgpu::ShaderModule,
        split_src: Option<&str>,
        tier: fractadyne_core::coloring::TrapTier,
        walk: bool,
        shape: bool,
        masses: impl Into<crate::MassTerm>,
    ) -> Self {
        let masses: crate::MassTerm = masses.into();
        let iter_bgl = iter_bind_group_layout(device);
        let iter_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("itertiled.layout"),
            bind_group_layouts: &[&iter_bgl],
            push_constant_ranges: &[],
        });
        let split = split_src
            .and_then(|src| crate::iter_split::SplitModules::new(device, src, "itertiled.shader"));
        let iter_pipeline =
            crate::iter_split::SplitModules::build(split.as_ref(), &shader, |m, half| {
                crate::fullscreen_pipeline_c(
                    device,
                    m,
                    &iter_layout,
                    "fs_iterate",
                    &[ITER_FORMAT, ITER_FORMAT],
                    &format!("itertiled.pipeline{half}"),
                    crate::iter_constants(false, tier, walk, shape, masses),
                )
            });
        Self {
            shader,
            iter_bgl,
            iter_pipeline,
        }
    }
}

/// The raw iteration plane of `req`, tiled by `work_budget` (`--render-iter`, the corrector's
/// passes, the audits, the exponential-map strips): `pixels` = (smooth iteration, normal.x,
/// normal.y, log2 distance), one sample a pixel. It accumulates NO orbit statistics, whatever the
/// method (a strip's own aux excepted): see [`render_lanes`] for the frame an aux method colors.
#[allow(clippy::too_many_arguments)]
pub fn render_iter_tiled(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    work_budget: u64,
    deadline: Option<std::time::Instant>,
    roi: Option<&[bool]>,
    scaffold: Option<&IterScaffold>,
) -> Result<ExportResult, GpuError> {
    render_iter_tiled_impl(device, queue, req, work_budget, deadline, roi, scaffold, Carry::Nothing)
}

/// Which of a frame's statistics ([`ExportRequest::iter_stats`]) a raw render takes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Carry {
    /// None: the main plane alone.
    Nothing,
    /// What is read off the final z (the final angle, coloring plan B8), if that is all the frame
    /// asks for: the main plane is then the one without it.
    AtEscape,
    /// All of them.
    All,
}

impl Carry {
    fn of(self, req: &ExportRequest) -> fractadyne_core::coloring::StatSet {
        let asked = req.iter_stats();
        match self {
            Carry::All => asked,
            Carry::AtEscape if !asked.accumulates() => asked,
            _ => fractadyne_core::coloring::StatSet::NONE,
        }
    }
    /// Whether the aux plane comes back: a statistic [`Carry::of`] carries, or an inside colored by
    /// the period (coloring plan D3), whose lanes an interior pixel writes at its repeat with no
    /// statistic at all (`period_aux` in the shader). ⛔Asked of the statistics alone, a corrected,
    /// normalized or lanes render of such a frame read no aux plane, and its inside came out one
    /// color (the self-test `period-inside`, 2026-12-06).
    fn reads_aux(self, req: &ExportRequest) -> bool {
        !self.of(req).is_empty() || (!matches!(self, Carry::Nothing) && req.interior.shading.walks())
    }
}

/// [`render_iter_tiled`], and when the frame carries the final angle alone (Decomposition, or an
/// angle coloring over another method: coloring plan D1) the angle in `aux` (else `aux` is empty):
/// what the corrected and the normalized exports iterate by. The main plane is
/// [`render_iter_tiled`]'s, which an angle written at escape does not change.
#[allow(clippy::too_many_arguments)]
pub fn render_iter_tiled_aux(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    work_budget: u64,
    deadline: Option<std::time::Instant>,
    roi: Option<&[bool]>,
    scaffold: Option<&IterScaffold>,
) -> Result<ExportResult, GpuError> {
    render_iter_tiled_impl(device, queue, req, work_budget, deadline, roi, scaffold, Carry::AtEscape)
}

/// Every lane of `req`'s G-buffer (`--render-lanes`, coloring plan B9): the main plane as
/// [`render_iter_tiled`] has it, and with the orbit statistics the frame accumulates
/// ([`ExportRequest::iter_stats`]: the method's own and any asked for) accumulated as the colored
/// export accumulates them (the same uniforms and entry point, never chunked: the chunk state
/// carries no statistics) and the aux plane read back into `aux` (stripe, triangle, trap, angle;
/// `AUX_NONE`'s values in a lane nothing accumulated). With no statistic it is
/// [`render_iter_tiled`]'s frame bit for bit and `aux` is empty. With one, the main plane can
/// differ from [`render_iter_tiled`]'s on pixels whose count is unstable, as a stripe export's
/// does: the statistics block the series and change BLA's walk (coloring plan B1b).
pub fn render_lanes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    work_budget: u64,
) -> Result<ExportResult, GpuError> {
    // The count lane at the base a colored export of the request would take (coloring plan D2),
    // which the result carries (`ExportResult::count_base`).
    let auto = req.count_base == crate::CountBase::Auto;
    let resolved = resolve_count_base(device, queue, req)?;
    let req = resolved.as_ref().unwrap_or(req);
    let out = render_iter_tiled_impl(device, queue, req, work_budget, None, None, None, Carry::All)?;
    if below_count_base(auto, &out) {
        let again = ExportRequest { count_base: crate::CountBase::Fixed(0), ..req.clone() };
        return render_iter_tiled_impl(device, queue, &again, work_budget, None, None, None, Carry::All);
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn render_iter_tiled_impl(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    work_budget: u64,
    deadline: Option<std::time::Instant>,
    roi: Option<&[bool]>,
    scaffold: Option<&IterScaffold>,
    carry: Carry,
) -> Result<ExportResult, GpuError> {
    let max_dim = device.limits().max_texture_dimension_2d;
    let max_buf = device.limits().max_buffer_size;
    let w = req.width.max(1);
    let h = req.height.max(1);

    // Tile size (output px): bound by the texture cap, the per-tile readback buffer
    // (tile²·16 B ≤ max_buf), and — the whole point — the ITERATION WORK per dispatch.
    // work_per_px = max_iter (ss = 1). A `work_budget` smaller than the export path's keeps
    // tiles small enough that even a tile full of ~50×-cost, BLA-unskippable dark-core pixels
    // finishes well inside the TDR window, so the loop stays interruptible between tiles.
    let by_tex = max_dim.max(1);
    let by_buf = (((max_buf / 16) as f64).sqrt() as u32).max(256);
    // ⛔**MEASURED-FALSE, 2026-08-21: do not shrink the tile when an `roi` is set.** The idea was
    // that a big tile defeats ROI twice over — it catches a scattered glitch almost everywhere
    // (10/11 tiles wanted at 816 px) and allocates ~32 MB of textures + readback to repair a
    // handful of pixels. Tried at 128 px: skipping improved (58/155 tiles) and output was
    // byte-identical, but correction got SLOWER — 138 → 161 ms per pass, 9.0 → 10.6 s total.
    // The extra submissions cost more than the allocation they save, so per-tile FIXED overhead
    // dominates, not bytes. The way out is fewer, smaller dispatches — i.e. the gather pass in
    // the TODO — not a different tile size.
    // Chunked per-tile iterate, same rule and reason as `render_export`. ⭐Glitch detection is
    // IN scope since beta.124 (`ST_GLITCHED`), which is what matters here: this is the multi-
    // reference corrector's own base pass, whose BLA-less dark-core tiles are the most
    // latency-bound dispatches the app issues, and its 120 s deadline is only checked BETWEEN
    // tiles — so before chunking, one such tile could still overrun the watchdog inside it.
    // What the frame carries ([`Carry`]): all it asks for in a lanes render, the final angle alone for
    // the corrected and normalized exports, else nothing. A strip's aux is its own (`StripMap`), never
    // this.
    let strip = req.map.mode != 0;
    let stats = if strip { fractadyne_core::coloring::StatSet::NONE } else { carry.of(req) };
    // Statistics accumulated as the orbit runs; the final angle alone is written at escape (B8).
    let accum = stats.accumulates();
    // Not with those, as `render_export`: the chunk state carries none of them.
    let chunk_scope = (req.mode == 1 || req.mode == 0 || req.mode == 2)
        && req.resumable()
        && !accum
        // ...nor a period frame's kept repeat check (D3), which only the colored export's four-target
        // passes have room for: here its tiles are single passes, as a trap frame's are.
        && !req.interior.shading.walks()
        && device.limits().max_color_attachment_bytes_per_sample
            >= if req.mode == 2 { 64 } else { 48 };
    // A frame with masses that cannot chunk runs whole: only so many iterations (`masses_whole_guard`).
    req.masses_whole_guard(chunk_scope)?;
    // The work per pixel, as `export_plan` weighs it (masses whole only).
    let masses_w = if chunk_scope {
        1.0
    } else {
        req.masses_weight()
    };
    let work_per_px = (req.max_iter.max(1) as f64 * masses_w).ceil() as u64;
    let by_work = (((work_budget / work_per_px.max(1)) as f64).sqrt() as u32).max(16);
    // Occupancy-sized, step-bounded tiles (see `OCC_TILE_SAMPLES`), mode 2 only as in
    // `render_export`. They always chunk, which is safe here because mode 2's two entry points
    // agree bit for bit. Not for the corrector's ROI passes, whose wanted pixels are scattered and
    // whose tile size was measured on its own (the note above). Nor with masses, as `export_plan`.
    let occupancy = chunk_scope
        && req.mode == 2
        && roi.is_none()
        && crate::tile_occupancy_on()
        && !req.masses_pipelines();
    // An exponential-map STRIP renders with the strip module ([`crate::strip`]: every pipeline below,
    // the chunk passes and the resolve included), reads its aux target back too, and chunks from
    // its FIRST tile: the lazy chunker below could otherwise leave a strip's first tiles on
    // `fs_iterate`, whose arithmetic is not the chunk path's bit for bit (`tiles_chunked`), and
    // only the chunked resolve writes a strip's count, fraction and angle.
    let tile_work = if occupancy {
        occupancy_tile(by_work, 1)
    } else {
        by_work
    };
    // The card's own bound, as in `export_plan` (`CARD_STEP_MS`; with masses, theirs).
    let by_card = req.card_step_ms_priced(false).map_or(u32::MAX, |c| {
        let window = if occupancy {
            STEP_MIN_CAP
        } else if chunk_scope {
            req.max_iter.min(CHUNK_ABS_MIN)
        } else {
            req.max_iter
        };
        card_tile_side(c, window, 1)
    });
    let tile = by_tex
        .min(by_buf)
        .min(tile_work)
        .min(by_card)
        .min(req.tile_px_max.unwrap_or(u32::MAX))
        .clamp(1, 2048);

    let t_setup = std::time::Instant::now();
    // Reuse the caller's scaffold (the corrector hoists one across its up-to-64 passes) or build a
    // private one — same shader/layout/pipeline either way, so output is byte-identical. A caller's
    // scaffold holds the FIXED module, so a custom formula always builds its own.
    let local_scaffold;
    // Nor a request that draws a trap shape above the base, walks to the period, accumulates the
    // orbit's shape or has masses: it builds its own.
    let sc = match scaffold.filter(|_| {
        req.custom.is_none()
            && !strip
            && req.trap_tier() == fractadyne_core::coloring::TrapTier::Base
            && !req.period_walk()
            && !req.shape_pipelines()
            && !req.masses_pipelines()
    }) {
        Some(s) => s,
        None => {
            local_scaffold = if strip {
                IterScaffold::new_strip(device)
            } else {
                IterScaffold::new_for(
                    device,
                    req.custom.as_deref(),
                    req.trap_tier(),
                    req.period_walk(),
                    req.shape_pipelines(),
                    req.mass_term(),
                )
            };
            &local_scaffold
        }
    };
    let shader = &sc.shader;
    let iter_bgl = &sc.iter_bgl;
    // The half for this render's mode, when split; its uniforms carry the same `mode`.
    let iter_pipeline = sc.iter_pipeline.for_mode(req.mode);
    let setup_ms = t_setup.elapsed().as_secs_f64() * 1000.0;

    // Lazy for the same reason as `render_export` — and it matters most HERE, since the
    // multi-reference corrector calls this once per pass (up to 64).
    let mut chunker: Option<TileChunker> = None;
    let mut pricer = ChunkPricer::new()
        .with_card(
            req.card_step_ms_priced(false),
            u64::from(tile) * u64::from(tile),
        )
        .with_serial(req.chunk_serial_ms(false));
    let mut steps = StepPricer::new().with_card(card_step_ms(req.mode));
    let running_read = make_running_read(device);
    let mut max_dispatch_ms = 0.0f64;
    let mut max_work = 0u64;
    let (mut tiles_total, mut tiles_chunked, mut chunk_passes) = (0u32, 0u32, 0u32);
    let mut packs = 0u32;
    // Pure-GPU iterate time, same accounting as `render_export`: an unchunked tile's timestamped
    // pass, plus a chunked tile's fenced window walls (`run_tile`) and its timestamped resolve.
    // Until beta.149 this path reported 0.0, so every normalized export's `gpu_iterate` read
    // zero — exactly the deep scenes a profile most wants split.
    let mut sum_iterate_ms = 0.0f64;
    let ts_on = device.features().contains(wgpu::Features::TIMESTAMP_QUERY);
    // ROI effectiveness, reported under the `tile` trace: skipping depends entirely on whether
    // the wanted pixels CLUSTER, and tile size falls out of the work budget, so "how much did
    // this actually save" is not something to reason about — measure it.
    let (mut roi_skipped, mut roi_total) = (0u32, 0u32);

    let iter_uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("itertiled.uniform"),
        size: std::mem::size_of::<IterUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let orbit_buf = req.upload_reference(device, queue)?;
    let counters_buf = crate::make_counters_buf(device);
    let counters_read = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("itertiled.counters_read"),
        size: (crate::COUNTER_SLOTS * 4) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let iter_bg = make_iter_bg(device, iter_bgl, &iter_uniform, &orbit_buf, &counters_buf);
    // Iterate begin/end timestamps (queries 0, 1). One set for the whole call, not one per tile
    // as in `render_export`: every tile is awaited before the next is encoded, so reuse is safe,
    // and the corrector calls this up to 64× where per-tile fixed cost is what dominates.
    let ts = ts_on.then(|| {
        let set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("itertiled.timestamps"),
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        });
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("itertiled.ts_resolve"),
            size: 256, // >= 2*8 bytes and a multiple of QUERY_RESOLVE_BUFFER_ALIGNMENT
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("itertiled.ts_read"),
            size: 16,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        (set, resolve, read)
    });

    let split = |v: f64| -> (f32, f32) {
        let hi = v as f32;
        (hi, (v - hi as f64) as f32)
    };
    // Step mantissa is per full-resolution pixel (ss = 1); px_offset places each tile in the
    // full frame, exactly as `render_export` does — so no per-tile reference arithmetic.
    let (sxh, sxl) = split(req.span_mantissa.x / w as f64);
    let (syh, syl) = split(req.span_mantissa.y / h as f64);
    let fold = req.ref_fold(); // once, not per tile

    let bpp = 16u32;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let mut pixels = vec![0.0_f32; (w as usize) * (h as usize) * 4];
    // Any statistic, the final angle alone included: since the angle is written at escape (B8)
    // rather than accumulated, a lanes render of Decomposition, or of `--lanes angle`, asked for an
    // aux plane this did not read ("buffer/size mismatch: expected N, got 0", 2026-11-28).
    let read_aux = strip || carry.reads_aux(req);
    let mut aux_pixels = if read_aux { vec![0.0_f32; (w as usize) * (h as usize) * 4] } else { Vec::new() };
    let mut ctr_sum = [0u64; crate::COUNTER_SLOTS];

    // Wall-adaptive cap, same rule as `render_export` (see `export_tile_cap`): the correction
    // loop's budget is nominal too, and its dark-core tiles are exactly where nominal != real.
    let mut tcap = TileCap::new(tile);
    // Step-bounded tiles split the frame into EQUAL rows and columns (see `balanced_extent`), and
    // their state is allocated at that size; the others are at most `tile` square, and no larger than
    // the frame (`apron_plan`'s note).
    let (row_h, col_w) = (balanced_extent(h, tile), balanced_extent(w, tile));
    let state_size = if occupancy { [col_w, row_h] } else { [tile.min(w), tile.min(h)] };
    let mut ty0 = 0u32;
    while ty0 < h {
        let th = if occupancy { row_h.min(h - ty0) } else { tcap.cap.min(h - ty0) };
        let mut tx0 = 0u32;
        while tx0 < w {
            let t_tile = std::time::Instant::now();
            if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                return Err(GpuError::Canceled);
            }
            let cap = tcap.cap;
            let tw = if occupancy { col_w.min(w - tx0) } else { cap.min(w - tx0).min(th.max(16)) };
            roi_total += 1;
            // Region of interest: skip a tile the caller will not read from. The scan is O(tile
            // area) of plain bools against a GPU dispatch over the same area, so it pays for
            // itself the first time it says "no".
            if let Some(mask) = roi {
                let wanted = (ty0..ty0 + th).any(|y| {
                    let row = (y as usize) * (w as usize);
                    mask[row + tx0 as usize..row + (tx0 + tw) as usize].iter().any(|&m| m)
                });
                if !wanted {
                    roi_skipped += 1;
                    tx0 += tw;
                    continue;
                }
            }
            let mut iu = IterUniforms {
                step: [sxh, sxl, syh, syl],
                ref_offset: req.ref_offset.to_array(),
                center: req.center,
                julia_c: req.julia_c,
                res: [w as f32, h as f32],
                px_offset: [tx0 as f32, ty0 as f32],
                max_iter: req.max_iter,
                orbit_len: req.orbit_len,
                mode: req.mode,
                formula: req.formula,
                julia: req.julia,
                delta_exp: req.delta_exp,
                orbit_stats: stats.bits(),
                stripe_freq: if accum { req.stripe_freq } else { 1.0 },
                trap_type: if accum {
                    req.trap_type
                } else {
                    fractadyne_core::coloring::TrapType::Point.gpu_id()
                },
                aux_on: if accum {
                    crate::aux_on_word(
                        true,
                        req.stripe_tail,
                        req.stripe_tail_len,
                        req.shape_kind.gpu_id(),
                    )
                } else {
                    0
                },
                sa_skip: req.sa_skip,
                glitch_on: req.glitch_on,
                sa_a: req.sa_a,
                sa_b: req.sa_b,
                sa_c: req.sa_c,
                sa_a_exp: req.sa_a_exp,
                sa_b_exp: req.sa_b_exp,
                sa_c_exp: req.sa_c_exp,
                bla_on: req.bla_on,
                start_iter: 0,
                end_iter: 0,
                gather: [0; 2],
                tail: crate::tail_word(
                    req.walks_period(),
                    req.interior.shading.walks_distance(),
                    req.settled_lanes(),
                ),
                rn: req.rn_uniform(),
                map: req.map,
                fold,
                trap: if accum { crate::trap_uniform(req.trap_place) } else { crate::TrapU::default() },
                trap_in: crate::trap_in_uniform(req.trap_type, req.trap_place, req.trap_in, accum && req.iter_stats().has(fractadyne_core::coloring::Stat::Trap)).0,
                trap_in_row: crate::trap_in_uniform(req.trap_type, req.trap_place, req.trap_in, accum && req.iter_stats().has(fractadyne_core::coloring::Stat::Trap)).1,
                outline_row: req.outline_row(),
                trap_tail: crate::trap_tail_row(req.trap_tail, accum && req.iter_stats().has(fractadyne_core::coloring::Stat::Trap)),
                count_row: crate::count_row(req.count_base_fixed()),
                view_rot: crate::view_rot_row(req.rotation),
                basin_a: crate::basin_rows(req.basin.as_ref()).0,
                basin_k: crate::basin_rows(req.basin.as_ref()).1,
                cparam: crate::custom::uniform_params(req.custom.as_deref()),
                cycle_stop: crate::cycle_stop_row(req.cycle_stop),
                stat_hist: req.stat_hist.row(),
                trap_wave: crate::trap_wave_rows(
                    req.trap_type,
                    req.trap_place,
                    req.trap_in,
                    accum && req.iter_stats().has(fractadyne_core::coloring::Stat::Trap),
                    req.drum_tables_base(),
                )
                .0,
                trap_in_wave: crate::trap_wave_rows(
                    req.trap_type,
                    req.trap_place,
                    req.trap_in,
                    accum && req.iter_stats().has(fractadyne_core::coloring::Stat::Trap),
                    req.drum_tables_base(),
                )
                .1,
                mass_head: crate::mass_rows(req.masses.as_ref()).0,
                mass_rows: crate::mass_rows(req.masses.as_ref()).1,
                optic_head: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).0,
                optic_soft: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).1,
                optic_rows: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).2,
            };
            queue.write_buffer(&iter_uniform, 0, bytemuck::bytes_of(&iu));

            let mk = |label| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: ITER_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                })
            };
            let main_tex = mk("itertiled.main");
            let aux_tex = mk("itertiled.aux");
            let main_view = main_tex.create_view(&wgpu::TextureViewDescriptor::default());
            let aux_view = aux_tex.create_view(&wgpu::TextureViewDescriptor::default());

            let unpadded_bpr = tw * bpp;
            let padded_bpr = unpadded_bpr.div_ceil(align) * align;
            let out_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("itertiled.readback"),
                size: (padded_bpr * th) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let aux_buf = read_aux.then(|| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("itertiled.readback_aux"),
                    size: (padded_bpr * th) as u64,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            });

            // Same lazy trigger as `render_export`; step-bounded tiles and strips chunk from the
            // first tile.
            if chunk_scope
                && chunker.is_none()
                && (occupancy || strip || pricer.open(req.max_iter) < req.max_iter)
            {
                chunker = Some(TileChunker::new(
                    device,
                    shader,
                    iter_bgl,
                    req.mode == 2,
                    state_size,
                    occupancy,
                    occupancy && req.rn_bla_k() > 0,
                    None,
                    false,
                    req.mass_term(),
                    None,
                ));
            }
            // Chunked tiles iterate BEFORE the main encoder, one polled submission per window;
            // the first window clears the counters. The deadline is honored between windows.
            let chunked = match chunker.as_ref() {
                Some(ch) if occupancy => {
                    let (passes, read_set, max_chunk) = ch.run_tile_steps(
                        device, queue, &iter_bg, &counters_buf, &running_read, &mut iu,
                        &iter_uniform, [tw, th], req.max_iter, &mut steps, None, deadline,
                        &mut sum_iterate_ms, &mut max_work, &mut packs,
                    )?;
                    max_dispatch_ms = max_dispatch_ms.max(max_chunk);
                    Some((passes, read_set))
                }
                Some(ch) => {
                    let (passes, read_set, max_chunk) = ch.run_tile(
                        device, queue, &iter_bg, &counters_buf, &mut iu, &iter_uniform,
                        [tw, th], req.max_iter, &mut pricer, None, deadline,
                        &mut sum_iterate_ms, &mut max_work,
                    )?;
                    max_dispatch_ms = max_dispatch_ms.max(max_chunk);
                    Some((passes, read_set))
                }
                None => None,
            };
            tiles_total += 1;
            tiles_chunked += u32::from(chunked.is_some());
            chunk_passes += chunked.map_or(0, |(p, _)| p);
            if chunked.is_none() {
                crate::dispatch_guard::admit(req.mode, req.formula, tw as u64 * th as u64 * req.max_iter as u64)?;
            }
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("itertiled.enc"),
            });
            if chunked.is_none() {
                // Zero counters before THIS tile so per-tile u32 counts can't wrap; summed in
                // u64. On a chunked tile the first window's encoder already did this.
                enc.clear_buffer(&counters_buf, 0, None);
            }
            {
                let attach = |v| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                });
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("itertiled.iter_pass"),
                    color_attachments: &[attach(&main_view), attach(&aux_view)],
                    depth_stencil_attachment: None,
                    timestamp_writes: ts.as_ref().map(|(set, _, _)| {
                        wgpu::RenderPassTimestampWrites {
                            query_set: set,
                            beginning_of_pass_write_index: Some(0),
                            end_of_pass_write_index: Some(1),
                        }
                    }),
                    occlusion_query_set: None,
                });
                match (chunker.as_ref(), chunked) {
                    (Some(ch), Some((_, read_set))) => {
                        pass.set_pipeline(&ch.resolve_pipeline);
                        pass.set_bind_group(0, &iter_bg, &[]);
                        pass.set_bind_group(1, &ch.state_bg[read_set], &[]);
                        pass.draw(0..3, 0..1);
                    }
                    _ => {
                        pass.set_pipeline(iter_pipeline);
                        pass.set_bind_group(0, &iter_bg, &[]);
                        pass.draw(0..3, 0..1);
                    }
                }
            }
            if let Some((set, resolve, read)) = &ts {
                enc.resolve_query_set(set, 0..2, resolve, 0);
                enc.copy_buffer_to_buffer(resolve, 0, read, 0, 16);
            }
            enc.copy_buffer_to_buffer(
                &counters_buf, 0, &counters_read, 0, (crate::COUNTER_SLOTS * 4) as u64,
            );
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &main_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &out_buf,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_bpr),
                        rows_per_image: Some(th),
                    },
                },
                wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
            );
            if let Some(ab) = &aux_buf {
                enc.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        texture: &aux_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: ab,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(padded_bpr),
                            rows_per_image: Some(th),
                        },
                    },
                    wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 },
                );
            }
            queue.submit(std::iter::once(enc.finish()));

            let slice = out_buf.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            let aux_rx = aux_buf.as_ref().map(|ab| {
                let (atx, arx) = std::sync::mpsc::channel();
                ab.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                    let _ = atx.send(r);
                });
                arx
            });
            let (ctx_, ctr_rx) = std::sync::mpsc::channel();
            counters_read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                let _ = ctx_.send(r);
            });
            let ts_rx = ts.as_ref().map(|(_, _, read)| {
                let (ttx, trx) = std::sync::mpsc::channel();
                read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                    let _ = ttx.send(r);
                });
                trx
            });
            // Bounded readback: escapes a lost device rather than blocking here forever. This path
            // has no cancel flag yet (the deadline stays enforced between tiles); the counter and
            // timestamp `recv()`s below share this submission, so they are complete once we return.
            await_readback(device, &rx, None, None).into_result()?;
            if ctr_rx.recv().map(|r| r.is_ok()).unwrap_or(false) {
                let mapped = counters_read.slice(..).get_mapped_range();
                let tile_ctr: &[u32] = bytemuck::cast_slice(&mapped[..crate::COUNTER_SLOTS * 4]);
                for (sum, &c) in ctr_sum.iter_mut().zip(tile_ctr) {
                    *sum += c as u64;
                }
                drop(mapped);
                counters_read.unmap();
            }
            if let (Some((_, _, read)), Some(ts_rx)) = (&ts, &ts_rx) {
                if ts_rx.recv().map(|r| r.is_ok()).unwrap_or(false) {
                    let mapped = read.slice(..).get_mapped_range();
                    let t: &[u64] = bytemuck::cast_slice(&mapped[..16]);
                    let period = queue.get_timestamp_period() as f64; // ns per tick
                    let iterate_ms = t[1].saturating_sub(t[0]) as f64 * period / 1.0e6;
                    drop(mapped);
                    read.unmap();
                    sum_iterate_ms += iterate_ms;
                    crate::timing::accumulate(iterate_ms, 0.0);
                    crate::pass_sink::report(iterate_ms);
                }
            }
            let data = slice.get_mapped_range();
            let row_floats = (tw * 4) as usize;
            for r in 0..th {
                let src = (r * padded_bpr) as usize;
                let src_row: &[f32] =
                    bytemuck::cast_slice(&data[src..src + unpadded_bpr as usize]);
                let dst = (((ty0 + r) * w + tx0) * 4) as usize;
                pixels[dst..dst + row_floats].copy_from_slice(src_row);
            }
            drop(data);
            out_buf.unmap();
            // The aux copy shares the submission the main readback just awaited.
            if let (Some(ab), Some(arx)) = (&aux_buf, &aux_rx) {
                if !arx.recv().map(|r| r.is_ok()).unwrap_or(false) {
                    return Err(GpuError::Readback("the aux target".into()));
                }
                let adata = ab.slice(..).get_mapped_range();
                for r in 0..th {
                    let src = (r * padded_bpr) as usize;
                    let src_row: &[f32] = bytemuck::cast_slice(&adata[src..src + unpadded_bpr as usize]);
                    let dst = (((ty0 + r) * w + tx0) * 4) as usize;
                    aux_pixels[dst..dst + row_floats].copy_from_slice(src_row);
                }
                drop(adata);
                ab.unmap();
            }
            let wall_ms = t_tile.elapsed().as_secs_f64() * 1000.0;
            let chunk_passes = chunked.map_or(0, |(p, _)| p);
            if chunked.is_none() {
                max_dispatch_ms = max_dispatch_ms.max(wall_ms);
                max_work = max_work.max(tw as u64 * th as u64 * req.max_iter as u64);
                pricer.observe(req.max_iter, wall_ms); // see `render_export` — keeps lazy honest
            }
            if tile_trace_on() {
                eprintln!(
                    "[fd-export] itile {tx0},{ty0} {tw}x{th} wall={wall_ms:.1}ms cap={cap} \
chunks={chunk_passes} steps={occupancy}"
                );
            }
            // Step-bounded tiles keep their size (see `render_export`).
            if chunk_passes <= 1 && !occupancy {
                tcap.observe(tw as u64 * th as u64, wall_ms);
            }
            // else: serial regime — hold the area cap (see `render_export`; same reasoning).
            tx0 += tw;
        }
        ty0 += th;
    }
    if roi.is_some() && tile_trace_on() {
        eprintln!(
            "[fd-export] roi: {roi_skipped}/{roi_total} tiles skipped (tile={tile}px) setup={setup_ms:.0}ms total={:.0}ms",
            t_setup.elapsed().as_secs_f64() * 1000.0
        );
    }
    Ok(ExportResult {
        count_base: req.count_base_fixed(),
        width: w,
        height: h,
        ss: 1,
        pixels,
        iterate_ms: sum_iterate_ms,
        color_ms: 0.0,
        counters: ctr_sum,
        max_dispatch_ms,
        max_dispatch_work: max_work,
        chunk_passes,
        tiles_total,
        tiles_chunked,
        packs,
        aux: aux_pixels,
    })
}

/// Raw iteration data for a **list of pixels** rather than a rectangle — the result of
/// [`render_iter_gather`].
pub struct GatherResult {
    /// RGBA32F per requested coordinate, **in the caller's order** — `coords.len() * 4` floats.
    /// Same channel layout as `render_iter_tiled`'s `pixels`: `(smooth_iter, normal.x, normal.y,
    /// DE_log2)`, with `r = -1` interior and `r = -2` glitched.
    pub pixels: Vec<f32>,
    /// The aux target the same way, when the frame carries the final angle alone
    /// ([`render_iter_tiled_aux`]); else empty.
    pub aux: Vec<f32>,
    /// Shader event counters summed over every batch (`CTR_*` in the crate root).
    pub counters: [u64; crate::COUNTER_SLOTS],
    /// Longest single batch, wall-clock ms including readback — the TDR-forensics figure.
    pub max_dispatch_ms: f64,
}

/// Is a whole `0..max_iter` chain safe to run as ONE dispatch — i.e. does the gather pass apply?
///
/// A gather batch renders a handful of pixels, so it cannot be split along the iteration axis the
/// way `render_iter_tiled` splits a tile (the resumable chunk entry points carry their state in
/// full-size textures). Its dispatch length is therefore one pixel's entire dependent chain, and no
/// batch size can shorten it — 500 pixels and 5 cost the same wall. This is exactly the question
/// [`ChunkPricer::open`] already answers for a tile, priced by the same assumed serial floor, so ask
/// it rather than inventing a second threshold that would drift from the one the device-loss work
/// calibrated.
///
/// Above the limit the caller must keep to the tiled + ROI path, which does chunk. Never with masses:
/// the gather pass has no term for them, and their chain is latency bound (`masses_serial_ms`).
pub fn gather_dispatch_safe(req: &ExportRequest) -> bool {
    !req.masses_pipelines() && ChunkPricer::new().open(req.max_iter) >= req.max_iter.max(1)
}

/// Render the iteration pass for an arbitrary **scattered list of pixels** and read back exactly
/// those pixels — the multi-reference glitch corrector's natural pass shape.
///
/// ⭐**Why this exists.** Correction wants "iterate exactly these N pixels", and N is a few hundred
/// out of two million; asking for whole frames is what made it the offline render's dominant cost.
/// Measured at 1.3e6× / 3,000 iter / 1920×1080: correction was **9.9 s of an 11.1 s render** and
/// repaired **197 pixels**, because passes 5..64 each re-iterated all 2,073,600 to resolve one or
/// two. Skipping tiles that hold no glitched pixel (the first fix) is capped by tile granularity —
/// scattered glitches touch 10 of 11 tiles — and leaves the ~33 MB/pass of allocate-copy-map
/// untouched. This removes both: one small dispatch, and a readback proportional to N.
///
/// Output is **bit-identical** to the same pixels rendered full-frame: `fs_iterate_gather` and
/// `fs_iterate` share `iterate_at` verbatim and are handed the same texel-center coordinate, so
/// this is a pure cost removal — no quality trade, no policy decision.
///
/// ⚠Precondition: [`gather_dispatch_safe`]. Coordinates are absolute texels in the full
/// `req.width × req.height` grid; duplicates are allowed but wasteful. `work_budget` bounds one
/// batch's nominal work exactly as it bounds a tile's, and `deadline` is honored **between**
/// batches.
pub fn render_iter_gather(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    coords: &[[u32; 2]],
    work_budget: u64,
    deadline: Option<std::time::Instant>,
) -> Result<GatherResult, GpuError> {
    GatherPass::new(device).run(device, queue, req, coords, work_budget, deadline)
}

/// The gather pass's device-level scaffolding, built ONCE and reused across correction passes.
///
/// ⭐Hoisted because the economics inverted. Rebuilding the shader module + pipeline per call was
/// measured at **12 ms of a 138 ms tiled pass — 8%**, and caching it was written off as unable to
/// pay for itself. Once the gather turned the pass itself into a **3 ms** dispatch, that same 11 ms
/// became the LARGEST single cost in the loop: 63 passes × 11 ms ≈ 0.7 s of a 1.3 s correction.
/// Nothing about the setup changed — the thing it was 8% *of* did. ⚠A cost measured as a FRACTION
/// expires the moment its denominator moves.
///
/// Built lazily by the corrector, same reason as the lazy `TileChunker`: a render whose base pass
/// comes back clean must not pay for a pipeline it never dispatches.
pub struct GatherPass {
    /// Owned so the pipeline's module outlives it; never read again.
    _shader: wgpu::ShaderModule,
    iter_bgl: wgpu::BindGroupLayout,
    gather_bgl: wgpu::BindGroupLayout,
    /// `fs_iterate_gather`, whole or split by precision mode (`iter_split`).
    pipeline: crate::iter_split::ModePipelines,
    iter_uniform: wgpu::Buffer,
    counters_buf: wgpu::Buffer,
    counters_read: wgpu::Buffer,
}

impl GatherPass {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = shader_module(device);
        let iter_bgl = iter_bind_group_layout(device);
        let gather_bgl = crate::gather_bind_group_layout(device);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("gather.layout"),
            bind_group_layouts: &[&iter_bgl, &gather_bgl],
            push_constant_ranges: &[],
        });
        let split = crate::iter_split::SplitModules::new(device, crate::renderer_wgsl(), "gather.shader");
        let pipeline = crate::iter_split::SplitModules::build(split.as_ref(), &shader, |m, half| {
            fullscreen_pipeline(device, m, &layout, "fs_iterate_gather", &[ITER_FORMAT, ITER_FORMAT], &format!("gather.pipeline{half}"))
        });
        let iter_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gather.uniform"),
            size: std::mem::size_of::<IterUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let counters_buf = crate::make_counters_buf(device);
        let counters_read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gather.counters_read"),
            size: (crate::COUNTER_SLOTS * 4) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            _shader: shader,
            iter_bgl,
            gather_bgl,
            pipeline,
            iter_uniform,
            counters_buf,
            counters_read,
        }
    }

    /// One gather pass — see [`render_iter_gather`] for what it does and why. `self` carries only
    /// device scaffolding, so each call may bring a different reference orbit and pixel list.
    pub fn run(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        req: &ExportRequest,
        coords: &[[u32; 2]],
        work_budget: u64,
        deadline: Option<std::time::Instant>,
    ) -> Result<GatherResult, GpuError> {
        // Glitch correction is a perturbation-mode repair; custom formulas render direct-only, and
        // this pass's pipeline is built from the fixed module.
        debug_assert!(req.custom.is_none(), "gather pass asked to render a custom formula");
        let n_total = coords.len();
        let mut out = GatherResult {
            // Pre-filled with the GLITCH sentinel, not zero. Every entry is overwritten on the success
            // path, but the failure mode matters: the corrector adopts any pixel whose `r >= -1.5`, and
            // a stray 0.0 is a perfectly plausible escape value it would take. Seeded at -2 an entry
            // that somehow went unwritten stays glitched and is simply retried by the next pass.
            // (The tiled path gets this structurally — a skipped ROI tile's zeros are never read.)
            pixels: vec![-2.0_f32; n_total * 4],
            aux: Vec::new(),
            counters: [0u64; crate::COUNTER_SLOTS],
            max_dispatch_ms: 0.0,
        };
        if n_total == 0 {
            return Ok(out);
        }
        let stats = Carry::AtEscape.of(req);
        let read_aux = Carry::AtEscape.reads_aux(req);
        if read_aux {
            out.aux = vec![0.0_f32; n_total * 4];
        }
        let max_dim = device.limits().max_texture_dimension_2d.max(1) as u64;
        let max_buf = device.limits().max_buffer_size;
        let w = req.width.max(1);
        let h = req.height.max(1);

        // Batch ceiling, in PIXELS. Same currency and the same reason as `render_iter_tiled`'s tile:
        // `work_budget` caps one dispatch's nominal iteration work (`n · max_iter`) so the OS watchdog
        // never sees a long submission, bounded further by what a square-ish texture and its readback
        // can hold.
        // ⭐The floor behaves differently here than for tiles: a few hundred pixels do not fill the GPU,
        // so a gather dispatch is latency-bound by ONE pixel's dependent chain and its wall time is
        // nearly flat in `n` until `n` reaches thousands. Shrinking a batch therefore buys
        // interruptibility, not speed — which is exactly what the deadline wants from it.
        let by_work = (work_budget / req.max_iter.max(1) as u64).max(16);
        let by_tex = max_dim * max_dim;
        let by_buf = (max_buf / 32).max(16); // 16 B/texel + row-padding headroom
        let ceiling = by_work
            .min(by_tex)
            .min(by_buf)
            .min(n_total as u64)
            .clamp(1, u32::MAX as u64) as u32;

        // Per-pass only: a fresh reference orbit + BLA tree, and the coordinate list. Everything else
        // (shader, layouts, pipeline, uniform, counters) lives on `self` - see the struct's note.
        let orbit_buf = req.upload_reference(device, queue)?;
        let iter_bg = make_iter_bg(
            device,
            &self.iter_bgl,
            &self.iter_uniform,
            &orbit_buf,
            &self.counters_buf,
        );

        // One coordinate buffer for the whole render: batches are a fixed `ceiling` wide (see below).
        let coords_cap = ceiling.max(1) as u64;
        let coords_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gather.coords"),
            size: coords_cap * 8,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let gather_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gather.bg"),
            layout: &self.gather_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 4,
                resource: coords_buf.as_entire_binding(),
            }],
        });

        let split = |v: f64| -> (f32, f32) {
            let hi = v as f32;
            (hi, (v - hi as f64) as f32)
        };
        // Step mantissa is per full-resolution pixel of the FULL frame — the gather texture's own size
        // is irrelevant to the arithmetic, since every coordinate is absolute (`px_offset` stays 0).
        let (sxh, sxl) = split(req.span_mantissa.x / w as f64);
        let (syh, syl) = split(req.span_mantissa.y / h as f64);
        let fold = req.ref_fold(); // once, not per pass

        let bpp = 16u32;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        // ⛔The batch size is FIXED, deliberately — do not add `export_tile_cap` here. That actuator is
        // an AREA one: it halves a hot tile because a tile's cost is dominated by how many pixels it
        // covers. A gather batch's is not. Its wall is `max(one pixel's chain, n / throughput)`, the
        // chain term is bounded by `gather_dispatch_safe` and the area term by `work_budget` — so
        // halving a hot batch cannot shorten the chain, and in the latency-bound regime (n below the
        // GPU's width, i.e. exactly where this pass lives) it leaves the wall unchanged while doubling
        // the batch COUNT. Applied repeatedly to the floor that turns a 20-batch pass into a
        // 6,000-batch one at the same wall each — the >1 h pathology, rebuilt.
        let mut done = 0usize;
        while done < n_total {
            if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                return Err(GpuError::Canceled);
            }
            let t_batch = std::time::Instant::now();
            let n = (ceiling as usize).min(n_total - done);
            crate::dispatch_guard::admit(req.mode, req.formula, n as u64 * req.max_iter as u64)?;
            // Square-ish, so neither dimension reaches the texture cap before the other. The last row is
            // padded out; those texels return before iterating (see `fs_iterate_gather`), so they cost
            // nothing and — importantly — do not inflate the shared event counters.
            let gw = ((n as f64).sqrt().ceil() as u32).clamp(1, max_dim as u32);
            let gh = (n as u32).div_ceil(gw);
            queue.write_buffer(
                &coords_buf,
                0,
                bytemuck::cast_slice(&coords[done..done + n]),
            );

            let iu = IterUniforms {
                step: [sxh, sxl, syh, syl],
                ref_offset: req.ref_offset.to_array(),
                center: req.center,
                julia_c: req.julia_c,
                res: [w as f32, h as f32],
                px_offset: [0.0, 0.0], // unused: gather coordinates are already absolute
                max_iter: req.max_iter,
                orbit_len: req.orbit_len,
                mode: req.mode,
                formula: req.formula,
                julia: req.julia,
                delta_exp: req.delta_exp,
                orbit_stats: stats.bits(),
                stripe_freq: 1.0,
                trap_type: fractadyne_core::coloring::TrapType::Point.gpu_id(),
                aux_on: 0,
                sa_skip: req.sa_skip,
                glitch_on: req.glitch_on,
                sa_a: req.sa_a,
                sa_b: req.sa_b,
                sa_c: req.sa_c,
                sa_a_exp: req.sa_a_exp,
                sa_b_exp: req.sa_b_exp,
                sa_c_exp: req.sa_c_exp,
                bla_on: req.bla_on,
                start_iter: 0,
                end_iter: 0,
                gather: [gw, n as u32],
                tail: crate::tail_word(
                    req.walks_period(),
                    req.interior.shading.walks_distance(),
                    req.settled_lanes(),
                ),
                rn: req.rn_uniform(),
                map: req.map,
                fold,
                trap: crate::TrapU::default(),
                trap_in: crate::TrapU::default(),
                trap_in_row: [0; 4],
                outline_row: [0; 4],
                trap_tail: crate::trap_tail_row(0, false),
                count_row: crate::count_row(req.count_base_fixed()),
                view_rot: crate::view_rot_row(req.rotation),
                basin_a: crate::basin_rows(req.basin.as_ref()).0,
                basin_k: crate::basin_rows(req.basin.as_ref()).1,
                cparam: crate::custom::uniform_params(req.custom.as_deref()),
                cycle_stop: crate::cycle_stop_row(req.cycle_stop),
                stat_hist: req.stat_hist.row(),
                // No trap in this pass (its trap rows are the defaults above).
                trap_wave: [0; 4],
                trap_in_wave: [0; 4],
                mass_head: [0; 4],
                mass_rows: [[0.0; 4]; 12],
                optic_head: [0; 4],
                optic_soft: [0.0; 4],
                optic_rows: [[0.0; 4]; crate::OPTIC_ROWS],
            };
            queue.write_buffer(&self.iter_uniform, 0, bytemuck::bytes_of(&iu));

            let mk = |label| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: gw,
                        height: gh,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: ITER_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                })
            };
            let main_tex = mk("gather.main");
            let aux_tex = mk("gather.aux"); // read back only for the final angle
            let main_view = main_tex.create_view(&wgpu::TextureViewDescriptor::default());
            let aux_view = aux_tex.create_view(&wgpu::TextureViewDescriptor::default());

            let unpadded_bpr = gw * bpp;
            let padded_bpr = unpadded_bpr.div_ceil(align) * align;
            let out_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gather.readback"),
                size: (padded_bpr * gh) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let aux_buf = read_aux.then(|| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("gather.readback_aux"),
                    size: (padded_bpr * gh) as u64,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            });

            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("gather.enc"),
            });
            // Zero the counters before THIS batch so the per-batch u32 slots can't wrap; summed in u64.
            enc.clear_buffer(&self.counters_buf, 0, None);
            {
                let attach = |v| {
                    Some(wgpu::RenderPassColorAttachment {
                        view: v,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })
                };
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("gather.iter_pass"),
                    color_attachments: &[attach(&main_view), attach(&aux_view)],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(self.pipeline.for_mode(req.mode));
                pass.set_bind_group(0, &iter_bg, &[]);
                pass.set_bind_group(1, &gather_bg, &[]);
                pass.draw(0..3, 0..1);
            }
            enc.copy_buffer_to_buffer(
                &self.counters_buf,
                0,
                &self.counters_read,
                0,
                (crate::COUNTER_SLOTS * 4) as u64,
            );
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &main_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &out_buf,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_bpr),
                        rows_per_image: Some(gh),
                    },
                },
                wgpu::Extent3d {
                    width: gw,
                    height: gh,
                    depth_or_array_layers: 1,
                },
            );
            if let Some(ab) = &aux_buf {
                enc.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        texture: &aux_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: ab,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(padded_bpr),
                            rows_per_image: Some(gh),
                        },
                    },
                    wgpu::Extent3d { width: gw, height: gh, depth_or_array_layers: 1 },
                );
            }
            queue.submit(std::iter::once(enc.finish()));

            let slice = out_buf.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            let aux_rx = aux_buf.as_ref().map(|ab| {
                let (atx, arx) = std::sync::mpsc::channel();
                ab.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                    let _ = atx.send(r);
                });
                arx
            });
            let (ctx_, ctr_rx) = std::sync::mpsc::channel();
            self.counters_read
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |r| {
                    let _ = ctx_.send(r);
                });
            // Bounded readback (device-loss-aware); the deadline stays enforced between batches.
            await_readback(device, &rx, None, None).into_result()?;
            if ctr_rx.recv().map(|r| r.is_ok()).unwrap_or(false) {
                let mapped = self.counters_read.slice(..).get_mapped_range();
                let batch_ctr: &[u32] = bytemuck::cast_slice(&mapped[..crate::COUNTER_SLOTS * 4]);
                for (sum, &c) in out.counters.iter_mut().zip(batch_ctr) {
                    *sum += c as u64;
                }
                drop(mapped);
                self.counters_read.unmap();
            }
            let data = slice.get_mapped_range();
            for r in 0..gh {
                let base = (r * gw) as usize; // index of this row's first entry within the batch
                let take = (n - base).min(gw as usize); // the last row is partly padding
                let src = (r * padded_bpr) as usize;
                let row: &[f32] = bytemuck::cast_slice(&data[src..src + unpadded_bpr as usize]);
                let dst = (done + base) * 4;
                out.pixels[dst..dst + take * 4].copy_from_slice(&row[..take * 4]);
            }
            drop(data);
            out_buf.unmap();
            // The aux copy shares the submission the main readback just awaited.
            if let (Some(ab), Some(arx)) = (&aux_buf, &aux_rx) {
                if !arx.recv().map(|r| r.is_ok()).unwrap_or(false) {
                    return Err(GpuError::Readback("the gather's aux target".into()));
                }
                let adata = ab.slice(..).get_mapped_range();
                for r in 0..gh {
                    let base = (r * gw) as usize;
                    let take = (n - base).min(gw as usize);
                    let src = (r * padded_bpr) as usize;
                    let row: &[f32] = bytemuck::cast_slice(&adata[src..src + unpadded_bpr as usize]);
                    let dst = (done + base) * 4;
                    out.aux[dst..dst + take * 4].copy_from_slice(&row[..take * 4]);
                }
                drop(adata);
                ab.unmap();
            }

            let wall_ms = t_batch.elapsed().as_secs_f64() * 1000.0;
            out.max_dispatch_ms = out.max_dispatch_ms.max(wall_ms);
            if tile_trace_on() {
                eprintln!("[fd-export] gather {n}px {gw}x{gh} wall={wall_ms:.1}ms of {n_total}");
            }
            done += n;
        }
        Ok(out)
    }
}

/// Copy the event-counter atomics to a MAP_READ staging buffer and read them back
/// (blocking; every caller is already synchronous), widened to u64. Zeros on any failure.
/// Used by the single-pass `render_iter` (one texture, no cross-tile accumulation, so the
/// u32 slots can't wrap); the tiled `render_export` sums per tile inline instead.
fn read_counters(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    counters_buf: &wgpu::Buffer,
    counters_read: &wgpu::Buffer,
) -> [u64; crate::COUNTER_SLOTS] {
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("export.counters_copy"),
    });
    enc.copy_buffer_to_buffer(counters_buf, 0, counters_read, 0, (crate::COUNTER_SLOTS * 4) as u64);
    queue.submit(std::iter::once(enc.finish()));
    let slice = counters_read.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    // Bounded wait (device-loss-aware); on anything but success the counters stay zero, as the old
    // `recv().is_ok()` guard already did.
    let ready = matches!(await_readback(device, &rx, None, None), ReadbackWait::Ready);
    let mut out = [0u64; crate::COUNTER_SLOTS];
    if ready {
        let mapped = slice.get_mapped_range();
        let raw: &[u32] = bytemuck::cast_slice(&mapped[..crate::COUNTER_SLOTS * 4]);
        for (o, &c) in out.iter_mut().zip(raw) {
            *o = c as u64;
        }
        drop(mapped);
        counters_read.unmap();
    }
    out
}

/// Render only the **iteration pass** for a single (clamped) tile and read back the raw
/// iteration texture — RGBA32F per pixel: `(smooth_iter, normal.x, normal.y, DE_log2)`,
/// with `smooth_iter < 0` marking interior. For validation (`--selftest`): comparing raw
/// dwell across render modes is far more sensitive than comparing final colors. Always
/// `ss = 1`; size is clamped to the device's max 2D texture dimension.
pub fn render_iter(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
) -> Result<ExportResult, GpuError> {
    render_iter_passes(device, queue, req, None, None, None)
}

/// [`render_iter`], warmed and timed: the pass once untimed, then `reps` times, each in a submission
/// of its own, waited for and timed both ways (`[GPU timestamp ms, wall ms]`, the timestamp NaN
/// without `TIMESTAMP_QUERY`; in a queue other threads also use, the wall includes the work queued
/// ahead of it and only the timestamp is the pass's own), then once more for the image returned. A driver
/// may compile a pipeline at its first use, not its creation, and a COLD pass — all `render_iter`
/// ever times — is not its own cost: the RX 6800 XT's timestamps read a 1024² pass at 1.75 ms whose
/// warmed twin took ~190. For the live view's pre-switch floatexp probe, which prices a mode from
/// these on a worker thread.
pub fn render_iter_timed(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    reps: u32,
) -> Result<(ExportResult, Vec<[f64; 2]>), GpuError> {
    let mut out = Vec::new();
    let r = render_iter_passes(device, queue, req, None, Some((reps, &mut out)), None)?;
    Ok((r, out))
}

/// [`render_iter_timed`] for the start-up speed probe: through the live renderer's own iterate
/// pipeline (`live`, from [`crate::live_iter_pipeline`]), so nothing compiles, and with the
/// exact-repeat check OFF for these passes alone, so every interior pixel runs every step.
///
/// ⚠Both matter on a slow card. A compile of the iterate shader took 12–26 s on OpenGL on Intel HD
/// Graphics 4400 (2026-11-09), every launch, which a probe of its own would add to start-up; and
/// with the check on, an all-interior view stops each pixel once its orbit repeats bit for bit
/// (~24 steps at the calibration views), so the pass would time a fraction of the steps it is
/// charged for and read the card as faster than it is: the wrong side for a safety measurement.
/// The check stays on for every other dispatch (it is per pass here, not the process-wide switch).
pub fn render_iter_probe(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    reps: u32,
    live: &crate::LiveIterPipeline,
) -> Result<(ExportResult, Vec<[f64; 2]>), GpuError> {
    let mut out = Vec::new();
    let r = render_iter_passes(device, queue, req, None, Some((reps, &mut out)), Some(live))?;
    Ok((r, out))
}

fn render_iter_passes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    sets: Option<(u32, Option<u32>)>,
    timed: Option<(u32, &mut Vec<[f64; 2]>)>,
    live: Option<&crate::LiveIterPipeline>,
) -> Result<ExportResult, GpuError> {
    // Always whole: a frame with masses only to so many iterations (`masses_whole_guard`).
    req.masses_whole_guard(false)?;
    let max_dim = device.limits().max_texture_dimension_2d;
    let w = req.width.clamp(1, max_dim);
    let h = req.height.clamp(1, max_dim);
    // Every submission here is the whole ask in one pass, or one of `k` split sets (about 1/k of
    // the tiles) at the whole ask.
    let per_pass_px = (w as u64 * h as u64).div_ceil(sets.map_or(1, |(k, _)| k.max(1)) as u64);
    crate::dispatch_guard::admit(req.mode, req.formula, per_pass_px * req.max_iter as u64)?;

    // A lent live pipeline is the whole-frame one (`fs_iterate` from `vs_main`), never the split-set
    // geometry, and the built-in module's, never a custom formula's.
    debug_assert!(live.is_none() || (sets.is_none() && req.custom.is_none()));
    // ...and without the trap shapes above the base or the period's walk: a request that draws one, or
    // walks, builds its own.
    let live = live.filter(|_| {
        req.trap_tier() == fractadyne_core::coloring::TrapTier::Base
            && !req.period_walk()
            && !req.shape_pipelines()
    });
    let own;
    let (iter_pipeline, iter_bgl) = match live {
        Some(l) => (&l.pipeline, l.iter_bgl.clone()),
        None => {
            // A period frame's with the walk's module (`renderer_wgsl_walk`).
            let shader = if req.mass_term().optics() {
                crate::optics_module_for(device, req.mass_term())
            } else if req.period_walk() {
                crate::walk_shader_module(device)
            } else {
                crate::shader_module_for(device, req.custom.as_deref())
            };
            let iter_bgl = iter_bind_group_layout(device);
            let iter_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("selftest.iter_layout"),
                bind_group_layouts: &[&iter_bgl],
                push_constant_ranges: &[],
            });
            // Split on OpenGL (`iter_split`); a custom formula's module keeps its own, leaner mode 2.
            let split = match req.custom {
                None => crate::iter_split::SplitModules::new(
                    device,
                    crate::renderer_wgsl_for(req.period_walk(), req.mass_term()),
                    "selftest.shader",
                ),
                Some(_) => None,
            };
            own = crate::iter_split::SplitModules::build(split.as_ref(), &shader, |m, half| {
                if sets.is_some() {
                    crate::raster_pipeline_c(
                        device,
                        m,
                        &iter_layout,
                        "vs_split_tiles",
                        "fs_iterate",
                        &[ITER_FORMAT, ITER_FORMAT],
                        &format!("selftest.iter_split_pipeline{half}"),
                        crate::iter_constants(
                            false,
                            req.trap_tier(),
                            req.period_walk(),
                            req.shape_pipelines(),
                            req.mass_term(),
                        ),
                    )
                } else {
                    crate::fullscreen_pipeline_c(
                        device, m, &iter_layout, "fs_iterate", &[ITER_FORMAT, ITER_FORMAT],
                        &format!("selftest.iter_pipeline{half}"),
                        crate::iter_constants(
                            false,
                            req.trap_tier(),
                            req.period_walk(),
                            req.shape_pipelines(),
                            req.mass_term(),
                        ),
                    )
                }
            });
            // The half for this run's mode, when split; its uniforms carry the same `mode`.
            (own.for_mode(req.mode), iter_bgl)
        }
    };

    let iter_uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("selftest.iter_uniform"),
        size: std::mem::size_of::<IterUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let orbit_buf = req.upload_reference(device, queue)?;
    let counters_buf = crate::make_counters_buf(device);
    let counters_read = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("selftest.counters_read"),
        size: (crate::COUNTER_SLOTS * 4) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let iter_bg = make_iter_bg(device, &iter_bgl, &iter_uniform, &orbit_buf, &counters_buf);

    let split = |v: f64| -> (f32, f32) {
        let hi = v as f32;
        (hi, (v - hi as f64) as f32)
    };
    let (sxh, sxl) = split(req.span_mantissa.x / w as f64);
    let (syh, syl) = split(req.span_mantissa.y / h as f64);
    let mut iu = IterUniforms {
        step: [sxh, sxl, syh, syl],
        ref_offset: req.ref_offset.to_array(),
        center: req.center,
        julia_c: req.julia_c,
        res: [w as f32, h as f32],
        px_offset: [0.0, 0.0],
        max_iter: req.max_iter,
        orbit_len: req.orbit_len,
        mode: req.mode,
        formula: req.formula,
        julia: req.julia,
        delta_exp: req.delta_exp,
        orbit_stats: fractadyne_core::coloring::StatSet::NONE.bits(),
        stripe_freq: 1.0,
        trap_type: fractadyne_core::coloring::TrapType::Point.gpu_id(),
        aux_on: 0,
        sa_skip: req.sa_skip,
        glitch_on: req.glitch_on,
        sa_a: req.sa_a,
        sa_b: req.sa_b,
        sa_c: req.sa_c,
        sa_a_exp: req.sa_a_exp,
        sa_b_exp: req.sa_b_exp,
        sa_c_exp: req.sa_c_exp,
        bla_on: req.bla_on,
        start_iter: 0,
        end_iter: 0,
        gather: [0; 2],
        tail: crate::tail_word(
            req.walks_period(),
            req.interior.shading.walks_distance(),
            req.settled_lanes(),
        ),
        rn: req.rn_uniform(),
        map: req.map,
        fold: req.ref_fold(),
        trap: crate::TrapU::default(),
        trap_in: crate::TrapU::default(),
        trap_in_row: [0; 4],
        outline_row: [0; 4],
        trap_tail: crate::trap_tail_row(0, false),
        count_row: crate::count_row(req.count_base_fixed()),
        view_rot: crate::view_rot_row(req.rotation),
        basin_a: crate::basin_rows(req.basin.as_ref()).0,
        basin_k: crate::basin_rows(req.basin.as_ref()).1,
        cparam: crate::custom::uniform_params(req.custom.as_deref()),
        cycle_stop: crate::cycle_stop_row(req.cycle_stop),
        stat_hist: req.stat_hist.row(),
        // No trap in this pass (its trap rows are the defaults above).
        trap_wave: [0; 4],
        trap_in_wave: [0; 4],
        // The masses, as its pipelines have their term (`masses_pipelines` above).
        mass_head: crate::mass_rows(req.masses.as_ref()).0,
        mass_rows: crate::mass_rows(req.masses.as_ref()).1,
        optic_head: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).0,
        optic_soft: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).1,
        optic_rows: crate::optic_rows(req.masses.as_ref(), req.orbit.len()).2,
    };
    // The speed probe's passes (`render_iter_probe`) run the exact-repeat check OFF (bit 1).
    if live.is_some() {
        iu.tail[0] |= 2;
    }
    queue.write_buffer(&iter_uniform, 0, bytemuck::bytes_of(&iu));

    let tex = |label| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ITER_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default())
    };
    let aux_view = tex("selftest.iter_aux");
    let main_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("selftest.iter_main"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: ITER_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let main_copy_view = main_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let bpp = 16u32;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let unpadded_bpr = w * bpp;
    let padded_bpr = unpadded_bpr.div_ceil(align) * align;
    let out_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("selftest.readback"),
        size: (padded_bpr * h) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    // Iterate-pass timestamps (D3.1/F14): render_iter is the primitive under the
    // multi-reference glitch loop — the app's worst historical time sink ran on a path
    // with zero instrumentation.
    // GPU timestamps for the one-pass render only; a split render is timed by wall clock below.
    let ts = if (sets.is_none() || timed.is_some()) && device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
        let set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("selftest.timestamps"),
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        });
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("selftest.ts_resolve"),
            size: 256,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("selftest.ts_read"),
            size: 16,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Some((set, resolve, read))
    } else {
        None
    };
    // `time_iter_pass`: the same pass `reps` + 1 times, each alone in the queue and timed both ways;
    // the first only warms the pipeline (a driver may compile it at its first use, not its creation).
    if let Some((reps, out)) = timed {
        if sets.is_some() {
            iu.tail[2] = 1;
            iu.tail[3] = 0;
            queue.write_buffer(&iter_uniform, 0, bytemuck::bytes_of(&iu));
        }
        for rep in 0..=reps {
            let mut e = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("selftest.timed_enc"),
            });
            {
                let attach = |v| Some(wgpu::RenderPassColorAttachment {
                    view: v,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                });
                let mut pass = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("selftest.timed_pass"),
                    color_attachments: &[attach(&main_copy_view), attach(&aux_view)],
                    depth_stencil_attachment: None,
                    timestamp_writes: ts.as_ref().map(|(set, _, _)| wgpu::RenderPassTimestampWrites {
                        query_set: set,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }),
                    occlusion_query_set: None,
                });
                pass.set_pipeline(iter_pipeline);
                pass.set_bind_group(0, &iter_bg, &[]);
                if sets.is_some() {
                    pass.draw(0..6, 0..w.div_ceil(16) * h.div_ceil(16));
                } else {
                    pass.draw(0..3, 0..1);
                }
            }
            if let Some((set, resolve, read)) = &ts {
                e.resolve_query_set(set, 0..2, resolve, 0);
                e.copy_buffer_to_buffer(resolve, 0, read, 0, 16);
            }
            let t0 = std::time::Instant::now();
            queue.submit(std::iter::once(e.finish()));
            let _ = device.poll(wgpu::Maintain::Wait);
            let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let mut ts_ms = f64::NAN;
            if let Some((_, _, read)) = &ts {
                let (ttx, trx) = std::sync::mpsc::channel();
                read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                    let _ = ttx.send(r);
                });
                let _ = device.poll(wgpu::Maintain::Wait);
                if trx.recv().map(|r| r.is_ok()).unwrap_or(false) {
                    let mapped = read.slice(..).get_mapped_range();
                    let t: &[u64] = bytemuck::cast_slice(&mapped[..16]);
                    ts_ms = t[1].saturating_sub(t[0]) as f64 * queue.get_timestamp_period() as f64 / 1.0e6;
                    drop(mapped);
                    read.unmap();
                }
            }
            if rep > 0 {
                out.push([ts_ms, wall_ms]);
            }
        }
    }
    let mut enc =
        device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("selftest.enc") });
    let mut split_wall_ms = 0.0f64;
    match sets {
        None => {
            let attach = |v| Some(wgpu::RenderPassColorAttachment {
                view: v,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            });
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("selftest.iter_pass"),
                color_attachments: &[attach(&main_copy_view), attach(&aux_view)],
                depth_stencil_attachment: None,
                timestamp_writes: ts.as_ref().map(|(set, _, _)| wgpu::RenderPassTimestampWrites {
                    query_set: set,
                    beginning_of_pass_write_index: Some(0),
                    end_of_pass_write_index: Some(1),
                }),
                occlusion_query_set: None,
            });
            pass.set_pipeline(iter_pipeline);
            pass.set_bind_group(0, &iter_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        Some((k, only)) => {
            // One submission per set: the uniform carries the set, and a queued write lands before
            // the submission after it (the readback encoder above is submitted after all of them).
            let tiles = w.div_ceil(16) * h.div_ceil(16);
            let sets: Vec<u32> = only.map_or_else(|| (0..k).collect(), |j| vec![j]);
            for (n, j) in sets.into_iter().enumerate() {
                iu.tail[2] = k;
                iu.tail[3] = j;
                queue.write_buffer(&iter_uniform, 0, bytemuck::bytes_of(&iu));
                let mut e = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("selftest.split_enc"),
                });
                {
                    let load = if n == 0 {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    } else {
                        wgpu::LoadOp::Load
                    };
                    let attach = |v| Some(wgpu::RenderPassColorAttachment {
                        view: v,
                        resolve_target: None,
                        ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                    });
                    let mut pass = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("selftest.iter_split_pass"),
                        color_attachments: &[attach(&main_copy_view), attach(&aux_view)],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(iter_pipeline);
                    pass.set_bind_group(0, &iter_bg, &[]);
                    pass.draw(0..6, 0..tiles);
                }
                // Alone in the queue from submission to completion: that interval is its cost.
                let t0 = std::time::Instant::now();
                queue.submit(std::iter::once(e.finish()));
                let _ = device.poll(wgpu::Maintain::Wait);
                split_wall_ms += t0.elapsed().as_secs_f64() * 1000.0;
            }
        }
    }
    if let Some((set, resolve, read)) = &ts {
        enc.resolve_query_set(set, 0..2, resolve, 0);
        enc.copy_buffer_to_buffer(resolve, 0, read, 0, 16);
    }
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &main_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &out_buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bpr),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit(std::iter::once(enc.finish()));

    let slice = out_buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    let ts_rx = ts.as_ref().map(|(_, _, read)| {
        let (ttx, trx) = std::sync::mpsc::channel();
        read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = ttx.send(r);
        });
        trx
    });
    // Bounded readback (device-loss-aware). The timestamp `recv()` below shares this submission, so
    // it is already complete once this returns.
    await_readback(device, &rx, None, None).into_result()?;
    let mut iterate_ms = split_wall_ms;
    if let (Some((_, _, read)), Some(ts_rx)) = (&ts, &ts_rx) {
        if ts_rx.recv().map(|r| r.is_ok()).unwrap_or(false) {
            let mapped = read.slice(..).get_mapped_range();
            let t: &[u64] = bytemuck::cast_slice(&mapped[..16]);
            iterate_ms = t[1].saturating_sub(t[0]) as f64
                * queue.get_timestamp_period() as f64
                / 1.0e6;
            drop(mapped);
            read.unmap();
        }
    }

    let data = slice.get_mapped_range();
    let mut pixels = vec![0.0_f32; (w as usize) * (h as usize) * 4];
    let row_floats = (w * 4) as usize;
    for r in 0..h {
        let src = (r * padded_bpr) as usize;
        let src_row: &[f32] = bytemuck::cast_slice(&data[src..src + unpadded_bpr as usize]);
        let dst = (r as usize) * row_floats;
        pixels[dst..dst + row_floats].copy_from_slice(src_row);
    }
    drop(data);
    out_buf.unmap();

    let counters = read_counters(device, queue, &counters_buf, &counters_read);
    Ok(ExportResult {
        count_base: req.count_base_fixed(),
        width: w, height: h, ss: 1, pixels, iterate_ms, color_ms: 0.0, counters,
        max_dispatch_ms: 0.0, max_dispatch_work: 0, chunk_passes: 0, tiles_total: 0, tiles_chunked: 0,
        packs: 0,
        aux: Vec::new(),
    })
}

/// The color pass's uniform for coloring a `w × h` image from an `ss`-supersampled main target
/// with `req`'s coloring and an uploaded LUT of `lut_len` entries: no reprojection, the
/// one-tap filter. [`color_iter_buffer_ss`]'s, and the zoom-video assembler's, so a frame
/// assembled from strips is colored exactly as a buffer handed to it would be.
pub(crate) fn color_uniforms_for(req: &ExportRequest, ss: u32, w: u32, h: u32, lut_len: u32, lut_smooth: u32, iw: crate::InteriorWords) -> ColorUniforms {
    let eqw = crate::eq_words(req.equalize.as_ref(), req.palette_fade.equalize.as_ref());
    // The map about the frame's count base (coloring plan D2; base 0: the request's words).
    let (map_offset, map_lo, fade_offset, fade_lo) = req.count_map_words();
    ColorUniforms {
        lut_len,
        cycle: req.cycle,
        offset: map_offset,
        ss,
        light: req.light,
        light_angle: req.light_angle,
        light_height: req.light_height,
        de_on: req.de_on,
        de_strength: req.de_strength,
        de_width: req.de_width,
        de_phase: req.de_phase,
        color_method: req.color_method,
        aa_filter: 1,
        reproject: 0,
        uv_offset: [0.0, 0.0],
        uv_scale: 1.0,
        vig_on: req.vignette.on,
        vig_dim: req.vignette.dim,
        vig_soft: req.vignette.soft,
        vig_center: req.vignette.center,
        vig_radius: req.vignette.radius,
        lut_smooth,
        interior_col: req.interior_col,
        out_res: [w as f32, h as f32],
        norm_mode: req.norm_mode,
        norm_lo: map_lo,
        aa_palette: req.aa_palette.gpu_word(),
        fade_weight: req.palette_fade.weight,
        fade_mode: req.palette_fade.mode,
        fade_lo,
        fade_cycle: req.palette_fade.cycle,
        fade_offset,
        // The image is the texture's own base (`w·ss` samples across `w` pixels).
        display_w: 0.0,
        interior_mode: iw.mode,
        lut2_len: iw.lut2_len,
        lut2_smooth: iw.lut2_smooth,
        interior_cycle: iw.cycle,
        interior_offset: iw.offset,
        aa_ln_p: crate::aa_ln_p(req.formula),
        aa_scale: crate::aa_scale(req.aa_sample),
        tap_stride: 0,
        band_tex_center: crate::band_texture_words(req.color_method, req.band_texture).2,
        hook_p: req.hook_params,
        wrap: req.wrap,
        steps: req.steps,
        edge_mode: req.edge.mode,
        edge_curve: req.edge.curve,
        edge_px: req.edge.width,
        edge_strength: req.edge.strength,
        band_tex: crate::band_texture_words(req.color_method, req.band_texture).0,
        band_tex_amount: crate::band_texture_words(req.color_method, req.band_texture).1,
        edge_col: [req.edge.color[0], req.edge.color[1], req.edge.color[2], 1.0],
        grid_on: req.grid.gpu_on(),
        grid_spacing: req.grid.spacing,
        grid_width: req.grid.width,
        grid_strength: req.grid.strength,
        grid_col: req.grid.gpu_color(),
        relief_steep_px: req.relief.gpu_steep_px(),
        relief_highlight: req.relief.gpu_highlight(),
        relief_shininess: req.relief.shininess,
        tile_apron: 0,
        relief_hl_col: req.relief.gpu_color(),
        eq: eqw.row,
        eq_knots: eqw.knots,
        fade_eq_knots: eqw.fade_knots,
        band_tex_near: crate::band_texture_words(req.color_method, req.band_texture).3,
        layer_stat: crate::stat_layer_words(req.color_method, req.stat_layer, &req.stat_fit).0,
        layer_blend: crate::stat_layer_words(req.color_method, req.stat_layer, &req.stat_fit).1,
        layer_contrast: crate::stat_layer_words(req.color_method, req.stat_layer, &req.stat_fit).2,
        layer_opacity: crate::stat_layer_words(req.color_method, req.stat_layer, &req.stat_fit).3,
        layer_center: crate::stat_layer_words(req.color_method, req.stat_layer, &req.stat_fit).4,
        uv_turn: [0.0; 2],
        bump_stat: crate::stat_bump_words(req.color_method, req.stat_bump, &req.stat_fit).0,
        bump_height: crate::stat_bump_words(req.color_method, req.stat_bump, &req.stat_fit).1,
        bump_center: crate::stat_bump_words(req.color_method, req.stat_bump, &req.stat_fit).2,
        period_strength: iw.period_strength,
        gloss_stat: crate::stat_gloss_words(req.color_method, req.stat_gloss, &req.stat_fit).0,
        gloss_amount: crate::stat_gloss_words(req.color_method, req.stat_gloss, &req.stat_fit).1,
        gloss_center: crate::stat_gloss_words(req.color_method, req.stat_gloss, &req.stat_fit).2,
        count_base: req.count_base_fixed() as f32,
        angle_phase: req.angle.gpu_phase(),
        binary_strength: req.angle.gpu_binary(),
        angle_nu_floor: crate::angle_form_words(req.formula).0,
        ray_base: crate::angle_form_words(req.formula).1,
        period_trap_lo: iw.period_trap[0],
        period_trap_k: iw.period_trap[1],
        bump_contrast: crate::stat_bump_words(req.color_method, req.stat_bump, &req.stat_fit).3,
        gloss_contrast: crate::stat_gloss_words(req.color_method, req.stat_gloss, &req.stat_fit).3,
        shape_kind: req.shape_kind.gpu_id(),
        settles: u32::from(req.settled_lanes()),
        _pad_shape: [0; 2],
    }
}

/// Color an already-computed iteration buffer (main target, `w*h*4` floats: smooth-iter, normal.x,
/// normal.y, DE) into a linear-RGBA image. The multi-reference glitch corrector merges several
/// `render_iter` passes into one glitch-free buffer, then hands it here to be colored. Supports the
/// non-aux coloring methods (smooth / distance / relief / glow — everything that reads only the
/// main target), and with [`color_iter_aux_ss`] those that read the final angle; a method with a
/// running statistic (stripe/TIA/trap) needs what the merged buffer doesn't carry, so the caller
/// renders those uncorrected.
pub fn color_iter_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    iter_pixels: &[f32],
) -> Result<ExportResult, GpuError> {
    color_iter_buffer_ss(device, queue, req, iter_pixels, 1)
}

/// [`color_iter_buffer`] for a SUPERSAMPLED iteration buffer: `iter_pixels` is
/// `(req.width·ss) × (req.height·ss)` texels and the image comes back at `req.width × req.height`,
/// colored by the same `fs_color` taps as [`render_export`] — each output pixel shades its `ss×ss`
/// texels with one palette footprint and averages them, and lighting reads the averaged slope.
/// ⛔The glitch corrector used to color at `ss = 1` and drop the export's supersampling without a
/// word, for every view it corrects (the non-holomorphic families, and every Julia view): a
/// `--ss 3` Burning Ship came out at one sample a pixel. A CPU box-average of a 1× coloring is not
/// the same picture (the palette footprint and the relief neighborhood are sized per OUTPUT
/// pixel), which is why the supersampled buffer is colored here rather than downsampled after.
pub fn color_iter_buffer_ss(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    iter_pixels: &[f32],
    ss: u32,
) -> Result<ExportResult, GpuError> {
    color_planes(device, queue, req, iter_pixels, None, ss)
}

/// [`color_iter_buffer_ss`] with the final angle in `aux_pixels` when the frame carries it (as
/// [`render_iter_tiled_aux`] reads it back; empty, as it is otherwise, for none).
pub fn color_iter_aux_ss(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    iter_pixels: &[f32],
    aux_pixels: &[f32],
    ss: u32,
) -> Result<ExportResult, GpuError> {
    color_planes(device, queue, req, iter_pixels, (!aux_pixels.is_empty()).then_some(aux_pixels), ss)
}

/// [`color_iter_buffer`] with the aux plane too (`aux_pixels`, as [`render_lanes`] reads it back):
/// what an aux method colors, so a frame's lanes colored here are its export (coloring plan B9's
/// check that the lanes are the numbers the picture is made of).
pub fn color_lanes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    iter_pixels: &[f32],
    aux_pixels: &[f32],
) -> Result<ExportResult, GpuError> {
    color_planes(device, queue, req, iter_pixels, Some(aux_pixels), 1)
}

fn color_planes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    req: &ExportRequest,
    iter_pixels: &[f32],
    aux_pixels: Option<&[f32]>,
    ss: u32,
) -> Result<ExportResult, GpuError> {
    let w = req.width.max(1);
    let h = req.height.max(1);
    let ss = ss.max(1);
    // The iteration input, `ss` texels to an output pixel along each axis.
    let (iw, ih) = (w * ss, h * ss);
    assert_eq!(iter_pixels.len(), (iw as usize) * (ih as usize) * 4, "iteration buffer is not (w·ss)×(h·ss)");
    assert!(aux_pixels.is_none_or(|a| a.len() == iter_pixels.len()), "the aux plane is not the iteration plane's size");
    let shader = shader_module(device);
    let color_bgl = color_bind_group_layout(device);
    let color_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("coloriter.layout"),
        bind_group_layouts: &[&color_bgl],
        push_constant_ranges: &[],
    });
    let color_pipeline = crate::color_hook::color_pipeline(
        device, &shader, &color_layout, EXPORT_FORMAT, "coloriter.pipeline", req.color_hook.as_deref(), req.angle_lines(),
    );

    let color_uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("coloriter.uniform"),
        size: std::mem::size_of::<ColorUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let lut_buf = crate::make_lut_buffer(device);
    let (lut_len, lut_smooth) = crate::write_lut(queue, &lut_buf, &req.lut, req.lut_smooth);
    let interior = req.interior.upload(queue, &lut_buf);
    let cu = color_uniforms_for(req, ss, w, h, lut_len, lut_smooth, interior);
    queue.write_buffer(&color_uniform, 0, bytemuck::bytes_of(&cu));

    // Upload the merged iteration buffer into a sampled texture, and the aux plane when one is given;
    // otherwise a zeroed aux (unused for the supported non-aux methods) satisfies the color bind group.
    let make_input = |label| device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: iw, height: ih, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: ITER_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let write = |tex: &wgpu::Texture, data: &[f32]| {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(data),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(iw * 16),
                rows_per_image: Some(ih),
            },
            wgpu::Extent3d { width: iw, height: ih, depth_or_array_layers: 1 },
        );
    };
    let iter_tex = make_input("coloriter.iter");
    write(&iter_tex, iter_pixels);
    let aux_tex = make_input("coloriter.aux");
    match aux_pixels {
        Some(a) => write(&aux_tex, a),
        None => write(&aux_tex, &vec![0.0_f32; (iw as usize) * (ih as usize) * 4]),
    }
    let iter_view = iter_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let aux_view = aux_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let color_bg =
        make_color_bg(device, &color_bgl, &color_uniform, &lut_buf, &iter_view, &aux_view);

    let color_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("coloriter.out"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: EXPORT_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let bpp = 16u32;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let unpadded_bpr = w * bpp;
    let padded_bpr = unpadded_bpr.div_ceil(align) * align;
    let out_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("coloriter.readback"),
        size: (padded_bpr * h) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    // Color begin/end timestamps, so the normalized and corrected exports (which color here)
    // report `gpu_color` like `render_export` does instead of 0.0.
    let ts = device.features().contains(wgpu::Features::TIMESTAMP_QUERY).then(|| {
        let set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("coloriter.timestamps"),
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        });
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("coloriter.ts_resolve"),
            size: 256, // >= 2*8 bytes and a multiple of QUERY_RESOLVE_BUFFER_ALIGNMENT
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("coloriter.ts_read"),
            size: 16,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        (set, resolve, read)
    });

    let mut enc =
        device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("coloriter.enc") });
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("coloriter.pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &color_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: ts.as_ref().map(|(set, _, _)| wgpu::RenderPassTimestampWrites {
                query_set: set,
                beginning_of_pass_write_index: Some(0),
                end_of_pass_write_index: Some(1),
            }),
            occlusion_query_set: None,
        });
        pass.set_pipeline(&color_pipeline);
        pass.set_bind_group(0, &color_bg, &[]);
        pass.draw(0..3, 0..1);
    }
    if let Some((set, resolve, read)) = &ts {
        enc.resolve_query_set(set, 0..2, resolve, 0);
        enc.copy_buffer_to_buffer(resolve, 0, read, 0, 16);
    }
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &color_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &out_buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bpr),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit(std::iter::once(enc.finish()));

    let slice = out_buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    let ts_rx = ts.as_ref().map(|(_, _, read)| {
        let (ttx, trx) = std::sync::mpsc::channel();
        read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = ttx.send(r);
        });
        trx
    });
    // Bounded readback (device-loss-aware) — the glitch-correction coloring path. The timestamp
    // map shares this submission, so its `recv()` below no longer blocks.
    await_readback(device, &rx, None, None).into_result()?;
    let mut color_ms = 0.0f64;
    if let (Some((_, _, read)), Some(ts_rx)) = (&ts, &ts_rx) {
        if ts_rx.recv().map(|r| r.is_ok()).unwrap_or(false) {
            let mapped = read.slice(..).get_mapped_range();
            let t: &[u64] = bytemuck::cast_slice(&mapped[..16]);
            color_ms = t[1].saturating_sub(t[0]) as f64 * queue.get_timestamp_period() as f64 / 1.0e6;
            drop(mapped);
            read.unmap();
            crate::timing::accumulate(0.0, color_ms);
            crate::pass_sink::report(color_ms);
        }
    }

    let data = slice.get_mapped_range();
    let mut pixels = vec![0.0_f32; (w as usize) * (h as usize) * 4];
    let row_floats = (w * 4) as usize;
    for r in 0..h {
        let src = (r * padded_bpr) as usize;
        let src_row: &[f32] = bytemuck::cast_slice(&data[src..src + unpadded_bpr as usize]);
        let dst = (r as usize) * row_floats;
        pixels[dst..dst + row_floats].copy_from_slice(src_row);
    }
    drop(data);
    out_buf.unmap();

    Ok(ExportResult {
        count_base: req.count_base_fixed(),
        width: w,
        height: h,
        ss,
        pixels,
        iterate_ms: 0.0,
        color_ms,
        counters: [0u64; crate::COUNTER_SLOTS],
        max_dispatch_ms: 0.0,
        max_dispatch_work: 0,
        chunk_passes: 0,
        tiles_total: 0,
        tiles_chunked: 0,
        packs: 0,
        aux: Vec::new(),
    })
}
