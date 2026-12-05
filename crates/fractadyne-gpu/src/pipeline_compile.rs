//! What compiling pipelines costs: the account the app's watchdog and the self-test read.
//!
//! A pipeline creation is one blocking driver call that shows no progress. While the driver's own
//! shader cache answers it costs ~7 ms; when the cache misses, the driver compiles, and the big
//! iterate shaders take seconds. Measured on the RTX 3080 (2026-10-16) with NVIDIA's Vulkan cache at
//! its 1 GB cap: the gather pipeline ~7.5 s each of the 6 times the self-test creates it, a u-space BLA
//! iterate pipeline up to 9.5 s. The self-test went from 164 s to 400-450 s, and two such compiles
//! back to back with no other progress tripped the watchdog's 10 s `possible hang`. Its log check
//! failed a run that was compiling, not hung.
//!
//! So the watchdog reads [`compiles_done`]: a compile that finished is work, as a reference build's
//! steps are. It also reads [`compile_in_flight_ms`]: a compile still running is not a hang until
//! it has run far longer than any measured. [`compile_ms_total`] and [`compile_ms_max`] say what
//! compiling cost the process, which `--selftest` prints.
//!
//! ⭐**A DRIVER CACHE THAT DOES NOT KEEP SHADERS IS NAMED** ([`driver_cache_not_keeping`]). A
//! repeat of a pipeline this process has already compiled (same shader source, entry point,
//! constants and formats, on the same card: [`set_adapter`]) is answered by a working driver cache
//! in milliseconds. A repeat that takes [`SLOW_REPEAT_MS`] or more means the cache did not keep it,
//! usually because it is full.
//! From the [`SLOW_REPEATS_TO_REPORT`]th such repeat on, the app is told (the slowest, and how
//! many): one could be a disk stall, and a full cache makes dozens a self-test (2026-10-16). The
//! source is in the key, because each custom formula is a new shader that legitimately compiles
//! slowly once.
//!
//! ⚠Not done here: compiling each pipeline once per device rather than once per export (every
//! export creates its pipelines again; the self-test makes ~1,480 of ~18 shapes beside the custom
//! formulas). A `wgpu::PipelineCache` kept per device would do it, but wgpu 24 has no device
//! identity that is unique across instances. A device's id is per instance, and the app opens
//! each headless device on its own instance, so a cache looked up by `wgpu::Device` was handed to a
//! same-card twin whose instance has no such cache (wgpu-core panic, `PipelineCache[Id(0,1)] does
//! not exist`, 2026-10-16). It needs the cache passed in by whoever owns the device, or every
//! device on one instance. A thread that owns its device and renders many exports on it keeps their
//! module and pipelines so (`export::ExportCache`: the method sheet's worker and the second card's,
//! 2026-12-04); every other export still builds its own.

use std::cell::Cell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// A repeat compile this slow means the driver's shader cache did not keep the pipeline: a
/// working cache answers one in ~7 ms (cold, the big iterate shaders take 5-10 s).
pub const SLOW_REPEAT_MS: u64 = 1_000;
/// Slow repeats seen before the driver's cache is reported as not keeping shaders.
pub const SLOW_REPEATS_TO_REPORT: u32 = 2;

/// The slowest pipeline the driver compiled again although this process had compiled it before,
/// and how many such slow repeats there were.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlowRepeat {
    /// Its label and fragment entry point, e.g. `export.iter_pipeline fs_iterate`.
    pub pipeline: String,
    /// How long the repeat took, ms.
    pub ms: u64,
    /// Slow repeats so far, this one included.
    pub count: u32,
}

static SEEN: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static SLOWEST: Mutex<Option<SlowRepeat>> = Mutex::new(None);

thread_local! {
    /// The shader source the pipelines this thread creates next are built from: 0 for the fixed
    /// shader, a custom formula's key for its generated one ([`set_source`]).
    static SOURCE: Cell<u64> = const { Cell::new(0) };
    /// The card the pipelines this thread creates next are compiled for: 0 for the window's (the
    /// main thread, and any thread not told otherwise), else [`adapter_tag`] ([`set_adapter`]).
    static ADAPTER: Cell<u64> = const { Cell::new(0) };
}

/// A card's tag for [`set_adapter`]: its name and backend, hashed (FNV-1a), never 0 (the window's).
pub fn adapter_tag(name: &str, backend: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.bytes().chain([0]).chain(backend.bytes()) {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    h.max(1)
}

/// Compile this thread's next pipelines for card `tag` ([`adapter_tag`], 0 = the window's). Each
/// card, and each graphics API on one card, has its own driver shader cache, so a pipeline another
/// card compiled is a first compile here, not a repeat: without the tag, the second card of a
/// two-card machine compiling the window's pipelines cold would read as a cache that does not keep
/// shaders. A device on the window's own card and API passes 0: it shares the window's cache.
pub fn set_adapter(tag: u64) {
    ADAPTER.with(|a| a.set(tag));
}

static EPOCH: OnceLock<Instant> = OnceLock::new();
static DONE: AtomicU64 = AtomicU64::new(0);
static IN_FLIGHT: AtomicU64 = AtomicU64::new(0);
/// The start, in ms since [`EPOCH`] plus one (0 = none), of the compile running since none was.
static OLDEST_START: AtomicU64 = AtomicU64::new(0);
static MS_TOTAL: AtomicU64 = AtomicU64::new(0);
static MS_MAX: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Run one pipeline creation `f`, accounted (see the module docs).
pub(crate) fn compiling<T>(f: impl FnOnce() -> T) -> T {
    let start = now_ms();
    let started = Started::new(start);
    let out = f();
    drop(started);
    let ms = now_ms().saturating_sub(start);
    MS_TOTAL.fetch_add(ms, Ordering::Relaxed);
    MS_MAX.fetch_max(ms, Ordering::Relaxed);
    DONE.fetch_add(1, Ordering::SeqCst);
    out
}

/// Record the shader source the next pipelines on this thread are built from (`shader_module_for`
/// calls it as it makes the module, just before the pipelines that use it).
pub(crate) fn set_source(key: u64) {
    SOURCE.with(|s| s.set(key));
}

/// [`compiling`] for a pipeline that a repeat can be recognized by: `name` (label and entry point)
/// and `shape` (constants and formats), with this thread's shader source and card.
pub(crate) fn compiling_keyed<T>(name: &str, shape: &str, f: impl FnOnce() -> T) -> T {
    let start = now_ms();
    let named = Named::new(name, start);
    let out = compiling(f);
    drop(named);
    let ms = now_ms().saturating_sub(start);
    note_compile(repeat_key(name, shape), name, ms);
    out
}

/// What recognizes a repeat: the pipeline (`name`, `shape`) with this thread's shader source and card.
fn repeat_key(name: &str, shape: &str) -> String {
    format!("{name}|{shape}|{:016x}|{:016x}", SOURCE.with(|s| s.get()), ADAPTER.with(|a| a.get()))
}

/// Account one keyed compile of `ms`; true when it was a slow repeat (and so recorded).
fn note_compile(key: String, name: &str, ms: u64) -> bool {
    let repeat = {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        !seen.get_or_insert_with(HashSet::new).insert(key)
    };
    let slow = slow_repeat(repeat, ms);
    if slow {
        let mut slowest = SLOWEST.lock().unwrap_or_else(|e| e.into_inner());
        *slowest = Some(worse(slowest.take(), name, ms));
    }
    slow
}

/// The record after one more slow repeat of `name` taking `ms`: the slowest kept, the count up.
pub fn worse(was: Option<SlowRepeat>, name: &str, ms: u64) -> SlowRepeat {
    match was {
        Some(w) if w.ms >= ms => SlowRepeat { count: w.count + 1, ..w },
        Some(w) => SlowRepeat { pipeline: name.to_string(), ms, count: w.count + 1 },
        None => SlowRepeat { pipeline: name.to_string(), ms, count: 1 },
    }
}

/// Whether a compile says the driver's cache is not keeping shaders: a repeat that was slow.
pub fn slow_repeat(repeat: bool, ms: u64) -> bool {
    repeat && ms >= SLOW_REPEAT_MS
}

/// The slowest pipeline the driver compiled again slowly, once there have been
/// [`SLOW_REPEATS_TO_REPORT`] such repeats this process (see the module docs).
pub fn driver_cache_not_keeping() -> Option<SlowRepeat> {
    SLOWEST
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .filter(|r| r.count >= SLOW_REPEATS_TO_REPORT)
}

/// In flight from construction to drop, so a panicking compile does not stay "in flight".
struct Started;

impl Started {
    fn new(start_ms: u64) -> Self {
        if IN_FLIGHT.fetch_add(1, Ordering::SeqCst) == 0 {
            OLDEST_START.store(start_ms + 1, Ordering::SeqCst);
        }
        Started
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        if IN_FLIGHT.fetch_sub(1, Ordering::SeqCst) == 1 {
            OLDEST_START.store(0, Ordering::SeqCst);
        }
    }
}

/// Pipeline creations finished in this process.
pub fn compiles_done() -> u64 {
    DONE.load(Ordering::SeqCst)
}

/// How long the compile now running has run, ms; `None` when none is. With several running at
/// once (a twin and this device), the age of the one started while none was.
pub fn compile_in_flight_ms() -> Option<u64> {
    if IN_FLIGHT.load(Ordering::SeqCst) == 0 {
        return None;
    }
    match OLDEST_START.load(Ordering::SeqCst) {
        0 => None,
        s => Some(now_ms().saturating_sub(s - 1)),
    }
}

/// The named compiles running now ([`compiling_keyed`]): id, name, start (ms since [`EPOCH`]) and
/// the thread compiling it.
static NAMED: Mutex<Vec<(u64, String, u64, String)>> = Mutex::new(Vec::new());
static NEXT_NAMED: AtomicU64 = AtomicU64::new(1);

/// In [`NAMED`] from construction to drop, so a panicking compile does not stay listed.
struct Named(u64);

impl Named {
    fn new(name: &str, start_ms: u64) -> Self {
        let id = NEXT_NAMED.fetch_add(1, Ordering::Relaxed);
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        NAMED.lock().unwrap_or_else(|e| e.into_inner()).push((id, name.to_string(), start_ms, thread));
        Named(id)
    }
}

impl Drop for Named {
    fn drop(&mut self) {
        NAMED.lock().unwrap_or_else(|e| e.into_inner()).retain(|n| n.0 != self.0);
    }
}

/// The named pipeline compiles running now, each as `label entry (on THREAD, N.N s)`: what a crash
/// report says the driver was compiling when the process died (a driver that crashes compiling a
/// shader takes the process with it, Eris 2026-11-09). Empty when none is; `["(busy)"]` when the
/// list is locked, since a dying process must not wait on a lock.
pub fn compiling_now() -> Vec<String> {
    let now = now_ms();
    let list = match NAMED.try_lock() {
        Ok(g) => g.clone(),
        Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner().clone(),
        Err(std::sync::TryLockError::WouldBlock) => return vec!["(busy)".to_string()],
    };
    list.iter()
        .map(|(_, name, start, thread)| format!("{name} (on {thread}, {:.1} s)", now.saturating_sub(*start) as f64 / 1000.0))
        .collect()
}

/// Wall time spent creating pipelines in this process, ms.
pub fn compile_ms_total() -> u64 {
    MS_TOTAL.load(Ordering::Relaxed)
}

/// The longest single pipeline creation in this process, ms.
pub fn compile_ms_max() -> u64 {
    MS_MAX.load(Ordering::Relaxed)
}

#[cfg(test)]
#[path = "../tests/unit/pipeline_compile/tests.rs"]
mod tests;
