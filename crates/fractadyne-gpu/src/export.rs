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

mod waits;
pub(crate) use waits::*;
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
pub(crate) fn readback_step(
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
pub(crate) fn recv_readback_outcome(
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

/// Starts mapping `buf` for reading and returns the channel its completion lands on, for
/// [`await_readback`]: the four lines every readback site wrote out (hygiene stage 4a, GPU-06).
pub(crate) fn map_read(buf: &wgpu::Buffer) -> std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>> {
    let (tx, rx) = std::sync::mpsc::channel();
    buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    rx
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
