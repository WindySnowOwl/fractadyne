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
    /// A request with masses, mirrors or lenses that runs in ONE pass per tile (a coloring that adds up
    /// along the orbit, stripes say; a family without resumable passes, Burning Ship's; a device without
    /// their state targets) at more iterations than one such pass may hold: its chain is latency bound
    /// (`masses_serial_ms`), so no tile size bounds it. An export refuses only where a point it reached
    /// needs them (`TileRenderer::tile_climbing`).
    #[error("not run: with a mass, mirror or lens, some points here need more iterations in one pass than this graphics card can safely run ({iters} are set). Set Iterations to {most} or fewer, or remove the masses, mirrors and lenses")]
    MassesTooLong { iters: u32, most: u32 },
    /// A deep frame with mirrors or lenses whose reference came without its whole record after it
    /// ([`crate::optics_record_whole`]): its pixels would read zeros for the steps past its end.
    #[error("not run: the reference's record of what its orbit met is incomplete (an internal fault, please report it)")]
    OpticsRecordShort,
}

/// Guard the reference-orbit storage binding against the GPU's max binding size. The orbit and its
/// BLA tree share one storage buffer — `(orbit_len + bla_len) * 16` bytes — and an interior reference
/// at a very high `max_iter` can exceed `max_storage_buffer_binding_size` (128 MB default ⇒ ~762k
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

mod waits;
pub(crate) use waits::*;

mod request;
pub use request::*;

mod pricing;
pub use pricing::*;

#[cfg(test)]
#[path = "../tests/unit/export/readback.rs"]
mod readback;

#[cfg(test)]
#[path = "../tests/unit/export/multi_grid.rs"]
mod multi_grid;

mod pack;
pub(crate) use pack::*;

mod cache;
pub use cache::*;

mod chunker;
pub(crate) use chunker::*;

mod plan;
pub use plan::*;

mod tile;
pub(crate) use tile::*;

mod multi;
pub use multi::*;

mod tiled;
pub use tiled::*;

mod gather;
pub use gather::*;

mod iter;
pub use iter::*;

mod color;
pub use color::*;
