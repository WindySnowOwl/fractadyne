//! Bounded GPU-completion waits: `ReadbackWait`, the polling loop, `map_read`, `await_readback` and `await_submitted`.

use super::*;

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
