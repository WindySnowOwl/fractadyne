//! Crash & hang visibility + unified tracing (design/diagnostics.md phases D1/D4).
//!
//! Everything here is built around one observation from the failure catalog: for a
//! GUI-subsystem launch on Windows stderr goes nowhere, so a panic, a device loss, or a
//! wedged frame loop is indistinguishable from "the app closed" unless the app writes its
//! own record. The pieces:
//!
//! - **Log file** — every diagnostic line is teed to `<config>/logs/fractadyne.log`
//!   (rotated once past ~5 MB). Disable with `FRACTADYNE_LOG=0`. Written by its own thread
//!   ([`log_writer`]): the thread that logs only stamps the line and hands it over, because one
//!   write that waited 12 s for PLUTO's disk froze the window for all of it.
//! - **Console gate** — the same lines reach stderr only when [`console_on`]. ON whenever there is
//!   any command-line argument (so every headless mode, harness and validation script keeps its
//!   output), OFF for a bare GUI launch, and overridable by `--console` / `--no-console`,
//!   `FRACTADYNE_CONSOLE`, or the checkbox in the Diagnostics window. ⚠**The file is written
//!   either way** — the gate decides who is *told*, never what is *recorded* — and a panic always
//!   prints.
//! - **Breadcrumb** — a global "current activity" cell, written at phase transitions
//!   (reference build, export tile, glitch pass, tour frame). Costs one mutex store per
//!   transition; read by the panic hook and the watchdog so a dead or hung process names
//!   what it was doing.
//! - **Panic hook** — writes `<config>/logs/crash-<stamp>.txt` with the panic message,
//!   backtrace, breadcrumb, last render manifest, and version, then falls through to the
//!   default hook. Installed for every mode (GUI and CLI) from `main()`.
//! - **Watchdog** — a thread that logs `possible hang` (with the breadcrumb) when nothing
//!   has stamped liveness for >10 s. The GUI stamps every `update()`; long CLI phases stamp
//!   via breadcrumbs and the export progress pump.
//! - **Trace categories** — `FRACTADYNE_TRACE=req,ref,gpu,tile,idle` selects categories
//!   (`1`/empty = all); each line is stamped `[+12.345s]` and teed to the log file.
//!
//! The wgpu error/device-lost callbacks (installed in `FractadyneApp::new`) also report
//! through [`log_line`], so a device loss lands in the same file as everything else.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Process start, for the `[+12.345s]` stamps. Set once by [`init`].
static START: OnceLock<Instant> = OnceLock::new();
/// `<config>/logs` once resolved (None = file logging unavailable/disabled).
static LOG_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
/// The resolved log-file path; also serializes the direct appends made when there is no writer.
static LOG_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
/// The log file's writer thread, started by [`init`] once the file is chosen ([`log_writer`]).
static WRITER: OnceLock<log_writer::LogWriter> = OnceLock::new();
/// Set once a line found the writer thread stopped (so that is said once, not per line).
static WRITER_GONE: AtomicBool = AtomicBool::new(false);
/// How long a slow frame waits for the log and the frame record to reach the disk
/// ([`sync_to_disk`]). A sync of the log measured 1.3 ms median, 3.6 ms worst of 100 on the
/// development machine's SSD (2026-10-27); a disk that has not answered in this long is stuck, and
/// the frame goes on without it.
const SYNC_WAIT: Duration = Duration::from_millis(100);
/// The "current activity" cell: what the process is doing right now.
static BREADCRUMB: Mutex<String> = Mutex::new(String::new());
/// Last render manifest ([`set_manifest`]) — the request a crash was working on.
static MANIFEST: Mutex<String> = Mutex::new(String::new());
/// The last few frame-budget DECISIONS, for the crash report ([`budget_note`]).
///
/// ⭐⭐**A device loss is decided by what the budget controller was told, and until 2026-09-21 a
/// crash report could not say.** The RX 6800 XT loss of that date ran twenty frames of 200–1027 ms
/// with the learned budget frozen at 1.515e11, and the always-on lethal-band line never fired —
/// so the controller was never handed a slow reading at all. Which of "no reading arrived" and
/// "a reading arrived saying the pass was fast" was true could not be told from the log, because
/// the readings are only traced under `FRACTADYNE_TRACE=gpu` and nobody runs a fourteen-minute
/// session with tracing on waiting for a crash that may not come. This ring is always on, costs
/// one short string per accepted or discarded reading, and is dumped into the report.
static BUDGET_LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// How many budget decisions the ring keeps. Enough to cover the seconds before a loss (both
/// recorded losses show three or four fatal frames after the first warning sign) without turning
/// the report into a log file.
const BUDGET_LOG_CAP: usize = 24;
/// `fractadyne.log` rotates past this size into `.1` … `.3` — checked WHILE RUNNING as well as at
/// startup. The single-slot, startup-only rotation let one long session write 20 MB into one file
/// (measured on the development machine's own log), and overwrite its own head the next launch.
const LOG_ROTATE_BYTES: u64 = 5_000_000;
const LOG_SLOTS: u32 = 4;
/// Bytes appended directly ([`write_direct`]) since the log's size was last checked — checked every
/// ~256 KB, not every line. The writer thread counts its own ([`log_writer::FileSink`]).
static LOG_SINCE_CHECK: AtomicU64 = AtomicU64::new(0);
/// This startup rotated the previous session's log into `.1`, so that is where the unclean-exit
/// report must look for the dead session's last lines. ⚠It used to read the NEW, empty file: a
/// dead session with a log past 5 MB was reported with no last lines at all.
static ROTATED_AT_START: AtomicBool = AtomicBool::new(false);
/// Liveness stamp (ms since START), fed by `update()`, breadcrumbs, and progress pumps.
static ALIVE_MS: AtomicU64 = AtomicU64::new(0);
/// True once the watchdog thread is running (so tests/multiple inits don't double-spawn).
static WATCHDOG_ON: AtomicBool = AtomicBool::new(false);
/// Where the window's frame loop is ([`Loop`] as a byte): in a frame (also the state of a run
/// with no frame loop, so a command-line render is judged as before), or between frames.
static LOOP: AtomicU8 = AtomicU8::new(Loop::InFrame as u8);
/// Whether the last frame to end asked for another (`egui::Context::has_requested_repaint`).
static LAST_FRAME_ASKED: AtomicBool = AtomicBool::new(true);
/// The shortest delay the frame now running asked for through [`repaint_after`], µs (`u64::MAX`:
/// none), and the same for the last frame to end.
static FRAME_DELAY_US: AtomicU64 = AtomicU64::new(u64::MAX);
static LAST_FRAME_DELAY_US: AtomicU64 = AtomicU64::new(u64::MAX);
/// Monotonic suffix for crash-report filenames (collision-proofs same-second panics).
static CRASH_SEQ: AtomicU64 = AtomicU64::new(0);
/// Set once an allocation failure has been reported — the reporting path itself allocates, so a
/// second failure inside it must fall straight through to the runtime's abort instead of
/// recursing.
static OOM_REPORTED: AtomicBool = AtomicBool::new(false);
/// Emergency allocation held from startup and released on the FIRST allocation failure, so the
/// report (which formats strings and captures a backtrace) has room to run in a process that has
/// just been told there is none. Stored as a `usize` because the pointer crosses a static.
static OOM_RESERVE: AtomicU64 = AtomicU64::new(0);
/// Size of that reserve. Big enough for a backtrace capture and the report string; small enough
/// that holding it costs nothing worth measuring.
const OOM_RESERVE_BYTES: usize = 8 << 20;

/// Process working set / peak, for a breadcrumb. Cheap (one Win32 call), so it can sit on phase
/// transitions — but NOT on anything per-frame.
pub(crate) fn memory_summary() -> String {
    memory_line()
}

/// Process working set / peak, and committed memory where the platform says (what runs a machine
/// out: 2026-11-21's report read "rss 2 MB" at a 31 GB peak, Windows having trimmed the working set
/// of a process that still held its memory), formatted for a report line.
fn memory_line() -> String {
    match crate::sysinfo::process_memory_detail() {
        (0, 0, _, _) => "unavailable".to_string(),
        (ws, peak, 0, _) => format!("rss {} MB, peak {} MB", ws >> 20, peak >> 20),
        (ws, peak, commit, peak_commit) => {
            format!("rss {} MB, peak {} MB, commit {} MB (peak {} MB)", ws >> 20, peak >> 20, commit >> 20, peak_commit >> 20)
        }
    }
}

/// Reserve the emergency block. Called once from [`init`], before anything large runs.
fn arm_oom_reserve() {
    use std::alloc::{GlobalAlloc, Layout, System};
    let Ok(layout) = Layout::from_size_align(OOM_RESERVE_BYTES, 16) else {
        return;
    };
    // SAFETY: a plain sized allocation from the system allocator; the pointer is only ever
    // handed back to `System.dealloc` with this same layout, in `release_oom_reserve`.
    let p = unsafe { System.alloc(layout) };
    if !p.is_null() {
        OOM_RESERVE.store(p as usize as u64, Ordering::SeqCst);
    }
}

/// Give the reserve back to the allocator so the report below can allocate.
fn release_oom_reserve() {
    use std::alloc::{GlobalAlloc, Layout, System};
    let p = OOM_RESERVE.swap(0, Ordering::SeqCst);
    if p == 0 {
        return;
    }
    let Ok(layout) = Layout::from_size_align(OOM_RESERVE_BYTES, 16) else {
        return;
    };
    // SAFETY: `p` came from `System.alloc` with this exact layout in `arm_oom_reserve`, and the
    // swap above guarantees only one caller ever frees it.
    unsafe { System.dealloc(p as usize as *mut u8, layout) };
}

/// An allocation just returned null; the runtime is about to `abort()`. Leave a record first.
/// Called from the global allocator ([`crate::alloc::ReportingAlloc`]) — see that module for why
/// this is the only place it can be done on stable Rust.
pub(crate) fn on_alloc_fail(bytes: usize) {
    if OOM_REPORTED.swap(true, Ordering::SeqCst) {
        return; // already reporting (or re-entered from inside the report) — let it abort
    }
    release_oom_reserve();
    let msg = format!(
        "out of memory: allocation of {bytes} bytes failed ({})",
        memory_line()
    );
    write_crash_report_at(&msg, "<allocator>");
    log_line("oom", &msg);
    // The runtime aborts as this returns: give the log's writer a moment to write the line.
    flush_log_within(Duration::from_secs(1));
}

/// Seconds since process start (0.0 before [`init`]).
pub(crate) fn elapsed_s() -> f64 {
    START.get().map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0)
}

fn stamp() -> String {
    format!("[+{:9.3}s]", elapsed_s())
}

/// One-time setup: start clock, open the log file (with rotation), install the panic
/// hook, start the watchdog. Called first thing in `main()`; cheap and infallible —
/// any file-system failure just disables file logging.
pub(crate) fn init(args: &[String]) {
    let _ = START.set(Instant::now());
    alive();
    // ⚠**First**, before anything can call `log_line` — the start banner below is the very output
    // this decides the fate of.
    set_console(console_default(
        args,
        std::env::var("FRACTADYNE_CONSOLE").ok().as_deref(),
        std::env::var("FRACTADYNE_TRACE").ok().as_deref(),
    ));
    // A console window made for this launch says whose it is, before anything else prints in it.
    console_banner();

    // FRACTADYNE_LOG=0 disables the file (stderr behavior is unchanged either way).
    let file_log_on = std::env::var("FRACTADYNE_LOG").map_or(true, |v| v != "0");
    // `--log-dir DIR` / FRACTADYNE_LOG_DIR redirect the LOGS ONLY (log file, crash reports,
    // perf.jsonl, session.running) — the session and settings stay in the config dir. Built for
    // pointing validation-run logs at a network share without also making the run hermetic the
    // way FRACTADYNE_CONFIG_DIR does. The flag wins over the variable.
    let (over, over_src) = log_dir_override(
        args,
        std::env::var("FRACTADYNE_LOG_DIR").ok().as_deref(),
    );
    let mut start_notes: Vec<String> = Vec::new();
    let explicit = over.is_some();
    let dir = if file_log_on {
        match over {
            // An explicitly requested dir that cannot be created must not SILENTLY become "no
            // file logging" — a validation run that quietly logs nowhere is the harness lesson
            // all over again. Fall back to the default location and say so in it.
            Some(d) => {
                if std::fs::create_dir_all(&d).is_ok() {
                    start_notes.push(format!("logs directed to {} ({over_src})", d.display()));
                    Some(d)
                } else {
                    start_notes.push(format!(
                        "log dir {} ({over_src}) is not writable — using the config dir instead",
                        d.display()
                    ));
                    fractadyne_state::config_dir().map(|d| d.join("logs"))
                }
            }
            None => fractadyne_state::config_dir().map(|d| d.join("logs")),
        }
    } else {
        None
    };
    let dir = dir.filter(|d| std::fs::create_dir_all(d).is_ok());
    // ⚠A GUEST in a running session's log folder — a child the app started (a Render tour, a
    // Diagnostics test), a second copy of the app, a script asking `--version` — logs to a folder
    // of its own, `guests/<mode>`. Sharing the folder, a guest rotated the session's log out from
    // under it, truncated its frame record (`frames.bin`: the evidence a hard crash leaves, which
    // the session goes on writing into) and, before 2026-10-04, took its crash marker. An
    // explicit `--log-dir` / FRACTADYNE_LOG_DIR is left as given.
    let dir = match dir {
        Some(d) if !explicit => match guest_of(&d) {
            Some(pid) => {
                let g = d.join("guests").join(crate::task_mode_of(args).unwrap_or("app"));
                if std::fs::create_dir_all(&g).is_ok() {
                    start_notes.push(format!("a Fractadyne session (pid {pid}) is running against {}; this process logs to {}", d.display(), g.display()));
                    Some(g)
                } else {
                    Some(d)
                }
            }
            None => Some(d),
        },
        d => d,
    };
    let _ = LOG_DIR.set(dir.clone());
    if let Some(dir) = dir {
        let path = dir.join("fractadyne.log");
        // Past ~5 MB the old log shifts into .1 (and .1 → .2 → .3).
        if std::fs::metadata(&path).map(|m| m.len() > LOG_ROTATE_BYTES).unwrap_or(false) {
            rotate_log(&dir);
            ROTATED_AT_START.store(true, Ordering::Relaxed);
        }
        *LOG_FILE.lock().unwrap() = Some(path.clone());
        if let Some(w) = log_writer::LogWriter::start(
            log_writer::FileSink::new(path, LOG_ROTATE_BYTES),
            log_writer::Config::log_file(),
        ) {
            let _ = WRITER.set(w);
        }
    }
    // BEFORE this process logs anything, so the "last log lines" it quotes belong to the dead
    // session. (With the start notes written first, they were quoted as the dead session's.)
    report_unclean_previous_session();
    if log_path().is_some() {
        for n in &start_notes {
            log_line("start", n);
        }
    }
    arm_oom_reserve();
    log_line(
        "start",
        &format!(
            "fractadyne {} — {} — args: {}",
            crate::sysinfo::version_string(),
            crate::sysinfo::now_utc_string(),
            args.iter().skip(1).cloned().collect::<Vec<_>>().join(" "),
        ),
    );
    // What this BUILD contains, which is a compile-time fact and the only backend statement that
    // can honestly be made before anything has iterated. Which backend actually *ran* is a
    // separate question, answered by `backend_status_line()` in the crash report and `--selftest`.
    log_line(
        "start",
        &format!("bignum backends compiled in: {}", fractadyne_core::built_in_backends()),
    );

    install_panic_hook();
    // ⭐And the crashes that are not panics (an access violation in a graphics driver): see
    // `native_crash`.
    native_crash::install();
    install_console_ctrl_handler();
    // The watchdog is NOT started here: the pre-GUI CLI modes (--crosscheck-f3,
    // --validate-deep, …) do minutes of legitimate silent bignum work and would trip it.
    // `FractadyneApp::new` starts it for every update()-driven mode (GUI and CLI renders).
}

/// Shift `fractadyne.log` → `.1` → `.2` → `.3`, dropping the oldest. (`rename` replaces an
/// existing target on every platform std supports, Windows included.)
fn rotate_log(dir: &std::path::Path) {
    for n in (1..LOG_SLOTS).rev() {
        let from = if n == 1 {
            dir.join("fractadyne.log")
        } else {
            dir.join(format!("fractadyne.log.{}", n - 1))
        };
        let _ = std::fs::rename(from, dir.join(format!("fractadyne.log.{n}")));
    }
}

/// Flush the log file and the frame record's files to the DISK, not just the OS cache — for the
/// moments before a possible machine hang (called on every slow frame). A process crash leaves the
/// OS cache to write them; a machine hang does not, and on 2026-09-27 PLUTO's log, `frames.bin` and
/// `frames.jsonl` came back as zeros after one. Never panics; errors are ignored (best effort).
///
/// The log's writer thread does the syncing; the caller (the UI thread, on a slow frame) waits for
/// it at most [`SYNC_WAIT`], and not at all while an earlier sync is unfinished or the writer is
/// stuck. Only a writer thread that has STOPPED leaves it to this thread.
pub(crate) fn sync_to_disk() {
    if let Some(w) = WRITER.get() {
        if w.sync_within(SYNC_WAIT) != log_writer::Synced::Gone {
            return;
        }
    }
    let path = LOG_FILE.lock().ok().and_then(|g| g.clone());
    if let Some(p) = path {
        if let Ok(f) = std::fs::OpenOptions::new().append(true).open(&p) {
            let _ = f.sync_data();
        }
    }
    frame_record::sync_to_disk();
}

/// Wait up to `limit` for every line logged so far to reach the log file: for a reader in this
/// process, a clean exit and the panic hook. `true` when there is no writer thread (every line was
/// written as it was logged).
pub(crate) fn flush_log_within(limit: Duration) -> bool {
    WRITER.get().is_none_or(|w| w.flush_within(limit))
}

/// [`flush_log_within`] with room for a slow disk. Not for the UI thread.
pub(crate) fn flush_log() -> bool {
    flush_log_within(Duration::from_secs(5))
}

/// This session's `fractadyne.log` with every line logged so far: for a harness checking its own
/// log. Waits for the writer ([`flush_log`]), so not for the UI thread.
pub(crate) fn own_log_text() -> Option<String> {
    flush_log();
    std::fs::read_to_string(logs_dir()?.join("fractadyne.log")).ok()
}

/// Append one line to the log file (no-op when file logging is off). Never panics, and never waits
/// for the disk: the writer thread writes it ([`log_writer`]).
fn file_line(text: &str) {
    match WRITER.get().map(|w| w.send(text)) {
        Some(log_writer::Sent::Queued | log_writer::Sent::Dropped) => {}
        Some(log_writer::Sent::Gone(line)) => {
            if !WRITER_GONE.swap(true, Ordering::Relaxed) {
                write_direct(&format!(
                    "{} [fd-log] the log's writer thread has stopped; lines are written as they are logged from here on\n",
                    stamp()
                ));
            }
            write_direct(&line);
        }
        None => write_direct(&format!("{} {text}\n", stamp())),
    }
}

/// Open the log, append `line` (stamped, with its newline) and close it, on the calling thread:
/// only when there is no writer thread.
fn write_direct(line: &str) {
    let guard = match LOG_FILE.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    if let Some(path) = guard.as_ref() {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = f.write_all(line.as_bytes());
        }
        // Mid-run rotation, under the same lock as every write, so no line lands in a file being
        // renamed. The next write reopens `fractadyne.log` fresh.
        let since = LOG_SINCE_CHECK.fetch_add(line.len() as u64, Ordering::Relaxed);
        if since > 256 * 1024 {
            LOG_SINCE_CHECK.store(0, Ordering::Relaxed);
            if std::fs::metadata(path).map(|m| m.len() > LOG_ROTATE_BYTES).unwrap_or(false) {
                if let Some(dir) = path.parent() {
                    rotate_log(dir);
                }
            }
        }
    }
}

/// Rate-limits one always-on log line that marks a TRANSITION of a predicate that can flap: the
/// first occurrence prints, repeats within `gap_ms` are held back and counted, and the next line
/// that prints says how many were. A flapping predicate must stay VISIBLE — the count says so, and
/// the frame record counts every transition — but it must not drown the log: `[fd-accum] begin`
/// once made up ~65% of a crashing session's 1.06 MB, restarting ~31 times a second.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LineLimiter {
    last_ms: Option<u64>,
    held: u32,
}

impl LineLimiter {
    /// `Some(held_back_since_last_print)` when this occurrence should print; `None` when held.
    pub(crate) fn admit(&mut self, now_ms: u64, gap_ms: u64) -> Option<u32> {
        match self.last_ms {
            Some(t) if now_ms.saturating_sub(t) < gap_ms => {
                self.held = self.held.saturating_add(1);
                None
            }
            _ => {
                self.last_ms = Some(now_ms);
                Some(std::mem::take(&mut self.held))
            }
        }
    }
}

/// Milliseconds since process start, for [`LineLimiter`].
pub(crate) fn elapsed_ms() -> u64 {
    (elapsed_s() * 1000.0) as u64
}

/// A diagnostic event: stderr + log file. `cat` becomes the `[fd-cat]` prefix.
///
/// The stderr write is non-panicking (`writeln!` on a locked handle, error ignored): a
/// broken pipe — e.g. `fractadyne … 2>&1 | head` closing early — must NOT panic here. This
/// runs inside the panic hook, where an `eprintln!` that panics on EPIPE would trigger a
/// double-panic abort and lose the crash report entirely (the exact automation scenario D1
/// targets).
/// The log file this process writes, once `init` has chosen it.
pub(crate) fn log_path() -> Option<PathBuf> {
    LOG_FILE.lock().ok().and_then(|g| g.clone())
}

/// A harness's verdict line: to stderr, where its operator reads it, and to the log as
/// `[fd-verdict] <line>`, where `--logcheck` requires it (`validation/logcheck-rules.toml`
/// `[[harness]]`) — a verdict only on stderr cannot tell a run that stopped from one that passed.
pub(crate) fn verdict(line: &str) {
    eprintln!("{line}");
    file_line(&format!("[fd-verdict] {line}"));
}

pub(crate) fn log_line(cat: &str, msg: &str) {
    // ⭐**The FILE always gets the line; only the console is gated.** That is what makes quiet-by-
    // default safe: Help ▸ recent log, the crash report's tail and a bug reporter's attachment are
    // all unchanged, so nothing is lost — it is just not shouted at someone who did not ask.
    if console_on() || cat == "panic" {
        let _ = writeln!(std::io::stderr(), "[fd-{cat}] {} {msg}", stamp());
    }
    file_line(&format!("[fd-{cat}] {msg}"));
}

/// Whether `[fd-*]` diagnostics reach stderr. See [`console_default`] for how it is chosen.
///
/// ⚠An `AtomicBool` rather than a `OnceLock` because the Diagnostics window can turn it on and off
/// while the app runs — the third of the three ways the user asked for.
static CONSOLE: AtomicBool = AtomicBool::new(true);

pub(crate) fn console_on() -> bool {
    CONSOLE.load(Ordering::Relaxed)
}

pub(crate) fn set_console(on: bool) {
    CONSOLE.store(on, Ordering::Relaxed);
}

/// Should `[fd-*]` diagnostics go to the console this run?
///
/// ⭐⭐**Quiet for a bare launch, verbose the moment there is an argument.** Someone who
/// double-clicks the app or starts it from a shortcut did not ask for a running commentary; someone
/// who typed `fractadyne --render …` is at a terminal and the output is the point.
///
/// ⚠⚠**"Any argument" rather than a list of CLI modes, deliberately.** Three gates parse this
/// banner off stderr — `validation/crosscheck_backends.py` reads *"backends compiled in"* to prove
/// it is running the build under test, `validation/corpus/generate_corpus.py` reads *"session:"* to
/// prove the staged session actually loaded, and `scripts/gpu-validate.ps1` folds stderr into every
/// step log — and all three invoke fractadyne WITH arguments. A hand-maintained list of headless
/// modes would silently drop one the day a mode was added, and the failure would look like a gate
/// that stopped checking rather than one that broke. There is no list to fall out of date.
///
/// Precedence, most explicit first:
/// 1. `--console` / `--no-console` on the command line.
/// 2. `FRACTADYNE_CONSOLE` (`0` off, anything else on).
/// 3. `FRACTADYNE_TRACE` set to anything live implies **on** — a trace whose output goes nowhere is
///    the [probe-whose-reading-is-discarded] failure, and it would look like the tracing is broken.
/// 4. Otherwise: on if there is any argument past the program name.
pub(crate) fn console_default(
    args: &[String],
    env_console: Option<&str>,
    env_trace: Option<&str>,
) -> bool {
    if args.iter().any(|a| a == "--no-console") {
        return false;
    }
    if args.iter().any(|a| a == "--console") {
        return true;
    }
    if let Some(v) = env_console {
        return v != "0";
    }
    // Matches `trace_cats`: unset, or "0", is off.
    if env_trace.is_some_and(|v| v != "0") {
        return true;
    }
    args.len() > 1
}

/// Trace category set parsed from FRACTADYNE_TRACE: `None` = tracing off,
/// `Some(vec![])` = all categories, `Some(cats)` = only those.
fn trace_cats() -> Option<&'static Vec<String>> {
    static CATS: OnceLock<Option<Vec<String>>> = OnceLock::new();
    CATS.get_or_init(|| match std::env::var("FRACTADYNE_TRACE") {
        Err(_) => None,
        Ok(v) if v == "0" => None,
        Ok(v) if v.is_empty() || v == "1" => Some(Vec::new()),
        Ok(v) => Some(v.split(',').map(|s| s.trim().to_ascii_lowercase()).collect()),
    })
    .as_ref()
}

/// Is trace category `cat` enabled? (`FRACTADYNE_TRACE=1` enables all.)
pub(crate) fn trace_on(cat: &str) -> bool {
    match trace_cats() {
        None => false,
        Some(cats) => cats.is_empty() || cats.iter().any(|c| c == cat),
    }
}

/// A trace event: printed (stderr + file) only when its category is enabled.
/// Prefer `if diag::trace_on("x") { diag::trace("x", format!(..)) }` at call sites so the
/// format cost is only paid when tracing.
pub(crate) fn trace(cat: &str, msg: String) {
    if trace_on(cat) {
        log_line(cat, &msg);
    }
}

/// `FRACTADYNE_PERF=1` enables the JSONL perf log (D3.2).
pub(crate) fn perf_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("FRACTADYNE_PERF").is_ok_and(|v| v != "0"))
}

/// Resolve a log-directory override from the command line and environment: `--log-dir DIR`
/// wins, `FRACTADYNE_LOG_DIR` is the fallback, and no override means the default
/// `<config>/logs`. Pure so the precedence and the malformed-flag case are pinned by test.
/// A `--log-dir` whose value is missing (end of line, or the next token is another option)
/// yields no override here — the CLI guard exits fatally on it, and this resolver must not
/// guess a directory in the meantime.
pub(crate) fn log_dir_override(
    args: &[String],
    env: Option<&str>,
) -> (Option<PathBuf>, &'static str) {
    if let Some(i) = args.iter().position(|a| a == "--log-dir") {
        if let Some(v) = args.get(i + 1) {
            if !v.starts_with('-') {
                return (Some(PathBuf::from(v)), "--log-dir");
            }
        }
        return (None, "--log-dir");
    }
    match env.filter(|v| !v.is_empty()) {
        Some(v) => (Some(PathBuf::from(v)), "FRACTADYNE_LOG_DIR"),
        None => (None, ""),
    }
}

#[cfg(test)]
#[path = "../tests/unit/diag/log_dir.rs"]
mod log_dir;

#[cfg(test)]
#[path = "../tests/unit/diag/console_tests.rs"]
mod console_tests;

#[cfg(test)]
#[path = "../tests/unit/diag/device_loss_hint_tests.rs"]
mod device_loss_hint_tests;

/// The always-on per-frame record (design/live-render-robustness.md W1).
pub(crate) mod frame_record;

/// `fractadyne.log`'s own thread.
pub(crate) mod log_writer;

/// The diagnostics bundle (Help ▸ Diagnostics ▸ Save diagnostics bundle…).
pub(crate) mod bundle;

/// Crashes that are not panics (an access violation, in a graphics driver above all).
pub(crate) mod native_crash;
pub(crate) mod hang_stack;

#[cfg(test)]
#[path = "../tests/unit/diag/native_crash_tests.rs"]
mod native_crash_tests;

/// What a fatal error tells the person beyond the error itself: what happened, when, on which
/// graphics card, and what to check or try.
pub(crate) mod advice;
/// The memory timeline: a reading a minute, logged and kept for the crash report (2026-11-21).
pub(crate) mod mem_timeline;
#[cfg(test)]
#[path = "../tests/unit/diag/mem_timeline_tests.rs"]
mod mem_timeline_tests;

#[cfg(test)]
#[path = "../tests/unit/diag/advice_tests.rs"]
mod advice_tests;

/// How far the program had got (`advice::Phase`), for a fatal error's account.
static PHASE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// The graphics card the window's device was opened on.
static GPU_SEEN: OnceLock<advice::Gpu> = OnceLock::new();

/// Start-up has reached `p` (also `Running`, when it is over). The session marker says so too: a
/// driver that crashes the process at start-up leaves only that file behind, and the next launch
/// reads how far start-up got, and on which card and API (`gpu_choice::fallback::after_unclean_start`).
pub(crate) fn set_phase(p: advice::Phase) {
    if PHASE.swap(p as u8, Ordering::Relaxed) != p as u8 {
        rewrite_marker();
    }
}

/// How far start-up has got.
pub(crate) fn phase() -> advice::Phase {
    advice::Phase::from_u8(PHASE.load(Ordering::Relaxed))
}

/// The graphics card start-up chose (`note_gpu`), once it has.
pub(crate) fn gpu_seen() -> Option<&'static advice::Gpu> {
    GPU_SEEN.get()
}

/// The window's graphics card, as a fatal error's account names it. The first one only: that is
/// the window's; an export's or a worker's device comes later.
pub(crate) fn note_gpu(name: &str, backend: eframe::wgpu::Backend, vendor_id: u32, driver: &str, driver_info: &str) {
    let first = GPU_SEEN
        .set(advice::Gpu {
            name: name.trim().to_string(),
            api: advice::api_name(backend),
            driver: advice::driver_text(driver, driver_info),
            vendor: advice::vendor_name(vendor_id, name),
        })
        .is_ok();
    if first {
        rewrite_marker();
    }
}

/// Whether this is a Remote Desktop session (Windows: `SM_REMOTESESSION`).
#[cfg(windows)]
fn remote_session() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetSystemMetrics(index: i32) -> i32;
    }
    const SM_REMOTESESSION: i32 = 0x1000;
    // SAFETY: a documented Win32 query with no pointers.
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}

#[cfg(not(windows))]
fn remote_session() -> bool {
    false
}

/// Replace the user's home directory with `~` everywhere in `s` — for anything that leaves the
/// machine (the issue report). Issues are public, and on every desktop OS the home path contains
/// the account name.
pub(crate) fn redact_home(s: &str) -> String {
    match directories::BaseDirs::new() {
        Some(b) => redact_path(s, &b.home_dir().to_string_lossy()),
        None => s.to_string(),
    }
}

/// [`redact_home`] with the home path given — pure, so it is pinned by test. Matches the path with
/// either separator and with JSON-escaped backslashes, ASCII-case-insensitively (Windows paths are
/// case-insensitive and logs are not consistent about it). A path shorter than four characters is
/// left alone: a home of `/` or `C:\` would redact half the report.
pub(crate) fn redact_path(s: &str, home: &str) -> String {
    let home = home.trim_end_matches(['\\', '/']);
    if home.len() < 4 {
        return s.to_string();
    }
    let mut variants = vec![
        home.to_string(),
        home.replace('\\', "/"),
        home.replace('/', "\\"),
        home.replace('/', "\\").replace('\\', "\\\\"),
    ];
    // Longest first, so the JSON-escaped form is not half-replaced by the plain one.
    variants.sort_by_key(|v| std::cmp::Reverse(v.len()));
    variants.dedup();
    let mut out = s.to_string();
    for v in &variants {
        let needle = v.to_ascii_lowercase();
        let mut result = String::with_capacity(out.len());
        let hay = out.to_ascii_lowercase(); // byte-for-byte the same length as `out`
        let mut last = 0;
        for (i, _) in hay.match_indices(&needle) {
            if i < last {
                continue;
            }
            // The match must END where the path component ends: a home of `C:\Users\rob` is not
            // inside `C:\Users\robin`.
            let end = i + needle.len();
            let next = out[end..].chars().next();
            if next.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.')) {
                continue;
            }
            result.push_str(&out[last..i]);
            result.push('~');
            last = end;
        }
        result.push_str(&out[last..]);
        out = result;
    }
    out
}

/// The resolved logs directory (`<config>/logs`), or `None` if file logging is off/unavailable.
/// Used by the issue reporter to pull the log + crash reports.
pub(crate) fn logs_dir() -> Option<PathBuf> {
    LOG_DIR.get().and_then(|o| o.clone())
}

/// Is `p` on a network share? Best effort: `false` when it cannot tell.
///
/// ⭐Where the logs live is part of what a cost measurement measures: `frames.bin` is written on the
/// UI thread every frame, and the RX 6800 XT's beta.113 battery, run with its logs on a
/// network share, read the share's round trip as the frame record's cost.
pub(crate) fn is_network_path(p: &std::path::Path) -> bool {
    #[cfg(windows)]
    {
        let s = p.to_string_lossy();
        let s = s.replace('/', "\\");
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            // A verbatim path: `\\?\UNC\host\share` is a share, `\\?\C:\` is a drive.
            return rest.get(..4).is_some_and(|u| u.eq_ignore_ascii_case("UNC\\")) || drive_is_remote(rest);
        }
        s.starts_with(r"\\") || drive_is_remote(&s)
    }
    #[cfg(not(windows))]
    {
        // The filesystem type of the longest mount point containing `p`.
        let Ok(p) = p.canonicalize() else { return false };
        let Ok(mounts) = std::fs::read_to_string("/proc/self/mounts") else { return false };
        mounts
            .lines()
            .filter_map(|l| {
                let mut f = l.split_whitespace();
                let (_, at, fstype) = (f.next()?, f.next()?, f.next()?);
                p.starts_with(at).then_some((at.len(), fstype))
            })
            .max_by_key(|(n, _)| *n)
            .is_some_and(|(_, t)| matches!(t, "nfs" | "nfs4" | "cifs" | "smb3" | "smbfs" | "9p" | "fuse.sshfs"))
    }
}

/// `C:…` on a drive Windows calls remote (a mapped share).
#[cfg(windows)]
fn drive_is_remote(s: &str) -> bool {
    const DRIVE_REMOTE: u32 = 4;
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let b = s.as_bytes();
    if b.len() < 2 || b[1] != b':' || !b[0].is_ascii_alphabetic() {
        return false;
    }
    let root = [b[0] as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: a NUL-terminated wide string that outlives the call.
    unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_REMOTE }
}

/// The tail of the current log file (up to `max_bytes`, trimmed to a line boundary), for issue
/// reports. `None` if logging is off or the file can't be read. ⚠Does not wait for the writer
/// thread (the issue report's preview calls this every frame), so a line logged a moment ago may
/// not be in it yet: a caller that needs it calls [`flush_log`] first.
pub(crate) fn recent_log(max_bytes: usize) -> Option<String> {
    let data = std::fs::read(logs_dir()?.join("fractadyne.log")).ok()?;
    let start = data.len().saturating_sub(max_bytes);
    let s = String::from_utf8_lossy(&data[start..]).into_owned();
    // If truncated mid-file, drop the partial first line.
    Some(if start > 0 {
        s.split_once('\n').map(|(_, rest)| rest.to_string()).unwrap_or(s)
    } else {
        s
    })
}

/// Every `crash-*.txt` report currently on disk, by filename.
///
/// A harness takes this before and after its run: a report that appeared DURING the walk is the
/// one that matters, and the difference is the only way to tell it from one a previous session
/// left behind. (Checklist steps 1 and 102 are exactly this question.)
pub(crate) fn crash_report_names() -> Vec<String> {
    let Some(dir) = logs_dir() else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut out: Vec<String> = rd
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("crash-") && n.ends_with(".txt"))
        .collect();
    out.sort();
    out
}

/// The newest `crash-*.txt` report (filename, contents), if any exists.
pub(crate) fn latest_crash() -> Option<(String, String)> {
    let dir = logs_dir()?;
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(&dir).ok()?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("crash-") && name.ends_with(".txt") {
            if let Ok(t) = entry.metadata().and_then(|m| m.modified()) {
                if best.as_ref().is_none_or(|(bt, _)| t > *bt) {
                    best = Some((t, entry.path()));
                }
            }
        }
    }
    let (_, path) = best?;
    let body = std::fs::read_to_string(&path).ok()?;
    Some((path.file_name()?.to_string_lossy().into_owned(), body))
}

/// The newest `crash-view-*.fdn` (filename, contents), if any exists — the exact location a crash
/// happened at, written beside the crash report by [`write_crash_report_at`]. Offered in the issue
/// reporter so a device loss arrives with the coordinates that reproduce it (the crash report's
/// manifest omits them, and after a device-loss relaunch the CURRENT location is Home, not the spot).
pub(crate) fn latest_crash_view() -> Option<(String, String)> {
    let dir = logs_dir()?;
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(&dir).ok()?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("crash-view-") && name.ends_with(".fdn") {
            if let Ok(t) = entry.metadata().and_then(|m| m.modified()) {
                if best.as_ref().is_none_or(|(bt, _)| t > *bt) {
                    best = Some((t, entry.path()));
                }
            }
        }
    }
    let (_, path) = best?;
    let body = std::fs::read_to_string(&path).ok()?;
    Some((path.file_name()?.to_string_lossy().into_owned(), body))
}

/// Append one JSON record to `<config>/logs/perf.jsonl` (no-op unless `FRACTADYNE_PERF=1`).
/// Caller supplies the JSON body; timestamp/version are added here. Regression tracking
/// across builds becomes greppable history instead of memory.
pub(crate) fn perf_jsonl(body_fields: &str) {
    if !perf_on() {
        return;
    }
    let Some(Some(dir)) = LOG_DIR.get() else { return };
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let line = format!(
        "{{\"ts\":{secs},\"version\":\"{}\",{body_fields}}}",
        crate::sysinfo::version_string(),
    );
    if let Ok(mut f) =
        std::fs::OpenOptions::new().create(true).append(true).open(dir.join("perf.jsonl"))
    {
        let _ = writeln!(f, "{line}");
    }
}

/// Stamp liveness (the watchdog resets its stall clock).
pub(crate) fn alive() {
    if let Some(t) = START.get() {
        ALIVE_MS.store(t.elapsed().as_millis() as u64, Ordering::Relaxed);
    }
}

/// Where the window's frame loop is, for the watchdog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Loop {
    /// Inside a frame (`update`), or no frame loop at all.
    InFrame = 0,
    /// Between frames, the last having asked for another: one is due.
    Due = 1,
    /// Between frames, the last having asked for none: the app waits for input. An idle window
    /// is not a hung one (the maintainer's logs, 2026-10-25 to 11-01: 50 `possible hang`
    /// episodes, up to 1,491 s, each ended by the next input).
    Idle = 2,
}

/// A frame of the window's loop, from the start of `update` until this is dropped (at its end,
/// early returns included): it stamps liveness both ways and records whether the frame asked for
/// another, which is what the time to the next frame means (work, or waiting for input).
pub(crate) struct Frame {
    ctx: eframe::egui::Context,
}

pub(crate) fn frame_begin(ctx: &eframe::egui::Context) -> Frame {
    LOOP.store(Loop::InFrame as u8, Ordering::Relaxed);
    FRAME_DELAY_US.store(u64::MAX, Ordering::Relaxed);
    alive();
    Frame { ctx: ctx.clone() }
}

/// `ctx.request_repaint_after(delay)`, recording the delay as part of what this frame asked for:
/// the interval to the next frame then includes a sleep the app chose, which the budget tripwire
/// must not read as a stalled GPU ([`planned_sleep_ms`]). Every delayed repaint goes through here
/// (`repaint_after_sites_tests` fails on a bare one).
pub(crate) fn repaint_after(ctx: &eframe::egui::Context, delay: std::time::Duration) {
    ctx.request_repaint_after(delay);
    let us = u64::try_from(delay.as_micros()).unwrap_or(u64::MAX - 1);
    FRAME_DELAY_US.fetch_min(us, Ordering::Relaxed);
}

/// How much of the interval up to the frame now running was a sleep the app ASKED for, ms: 0 when
/// the last frame asked for an immediate repaint (`egui::Context::requested_repaint_last_pass`, its
/// final delay 0) or asked no delay through [`repaint_after`] (an ask of egui's own, of unknown
/// length, is judged as owed, as before); otherwise the shortest delay it asked.
///
/// ⭐⭐**THE SETTLED BEAT IS A PLANNED SLEEP, NOT A STALL.** A view that is not yet quiescent redraws
/// on `render::walk_repaint_ms`'s beat, 4× the frame EMA held to 250–1000 ms, and the EMA counts
/// the beat itself and any idle wait, so after a pause the beat is 1 s at once (and it climbs there
/// on its own: 234 → 300 → 387 → … ms). `has_requested_repaint` is true for a delayed ask too, so
/// the tripwire took each ~985–1,040 ms beat frame for a frame due that came a second late, past
/// the 0.9 s lethal band: BLIND and a DEAD-MAN reset of both views' budgets to the bootstrap, 36 of
/// the 54 BLIND events in the maintainer's log of 2026-11-01..18, up to 24 a session, each one
/// re-rendering a settled view from the opening budget.
pub(crate) fn planned_sleep_ms(last_ask_was_immediate: bool) -> f64 {
    if last_ask_was_immediate {
        return 0.0;
    }
    match LAST_FRAME_DELAY_US.load(Ordering::Relaxed) {
        u64::MAX => 0.0,
        us => us as f64 / 1000.0,
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        let asked = self.ctx.has_requested_repaint();
        LAST_FRAME_ASKED.store(asked, Ordering::Relaxed);
        LAST_FRAME_DELAY_US.store(FRAME_DELAY_US.swap(u64::MAX, Ordering::Relaxed), Ordering::Relaxed);
        LOOP.store(if asked { Loop::Due } else { Loop::Idle } as u8, Ordering::Relaxed);
        alive();
    }
}

/// Whether the last frame to end asked for another: whether the interval up to the frame now
/// running was owed (a frame due), rather than spent waiting for input. Read inside a frame, it
/// is the PREVIOUS frame's request (this one's is recorded when it ends).
pub(crate) fn last_frame_asked() -> bool {
    LAST_FRAME_ASKED.load(Ordering::Relaxed)
}

fn loop_state() -> Loop {
    match LOOP.load(Ordering::Relaxed) {
        1 => Loop::Due,
        2 => Loop::Idle,
        _ => Loop::InFrame,
    }
}

/// The watchdog's verdict after `stale_s` seconds with no liveness stamp, the frame loop at
/// `state`: `None`, or what the silence is (for the log line). Between frames with none asked for,
/// the app is waiting for input, however long; in a frame, or with one due and not arriving, it
/// is stuck.
pub(crate) fn watch_verdict(stale_s: u64, state: Loop) -> Option<&'static str> {
    const STALL_S: u64 = 10;
    if stale_s < STALL_S {
        return None;
    }
    match state {
        Loop::InFrame => Some(""),
        Loop::Due => Some(" (between frames, the next one due: blocked presenting, or the window not drawn)"),
        Loop::Idle => None,
    }
}

/// Record what the process is doing right now. Written at phase transitions; read by the
/// panic hook and watchdog. Also stamps liveness and tees to the log file.
///
/// This is a single process-global slot, so when phases on different threads overlap (a GUI
/// export worker + a live recompute worker, say) the last writer wins and the panic hook /
/// watchdog may name a *concurrent* activity rather than the failing thread's own. It is
/// therefore tagged with the writing thread's name: the crash report also records the
/// panicking thread separately (`thread:`), so a reader can see when the breadcrumb came
/// from a different thread and treat it as context, not cause. Per-thread breadcrumbs (a
/// thread-local registry snapshotted in the hook) are the full fix — deferred as a larger,
/// deliberate change; the full-timeline `[crumb]` log lines below already disambiguate.
pub(crate) fn breadcrumb(msg: String) {
    crumb(msg, true);
}

/// A breadcrumb: the slot the panic hook and the watchdog read is always set; the log gets the
/// line when `to_log`.
fn crumb(msg: String, to_log: bool) {
    alive();
    let thread = std::thread::current().name().unwrap_or("?").to_string();
    if to_log {
        file_line(&format!("[crumb] ({thread}) {msg}"));
    }
    if let Ok(mut b) = BREADCRUMB.lock() {
        *b = format!("{msg} [{thread}]");
    }
}

/// ⭐**A SMALL REFERENCE BUILD IS RATE-LIMITED IN THE LOG, NEVER IN THE CRASH SLOT.** W10's exit
/// criterion, measured on the maintainer's own sessions (2026-10-16): 300 to 1,450 KB per 14
/// minutes, 70-86% of it `building reference` / `reference built` crumbs: four to eight builds a
/// second of a few hundred samples each while zooming at shallow depth. Such a build is routine. A
/// large one is what an out-of-memory abort dies inside (2026-08-08: `iter=10000000 prec=380` was
/// the last line of the log), and an abort leaves only the log, so a build of at least
/// `QUIET_BUILD_BIT_STEPS` (iterations x precision bits) always logs both lines. A smaller one logs
/// its pair at most once per `QUIET_BUILD_GAP_MS` per thread, and the next start line printed says
/// how many it held. Replayed over the logs that measured it: 167-257 KB per 14 minutes.
pub(crate) const QUIET_BUILD_BIT_STEPS: f64 = 1.0e8;
pub(crate) const QUIET_BUILD_GAP_MS: u64 = 5000;

thread_local! {
    /// Whether this thread's last `building reference` crumb was held, so its `reference built`
    /// crumb is too: the pair stays a pair.
    static BUILD_CRUMB_HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// One limiter per build thread (`fd-ref-live`, `fd-ref-lookahead`, ...): the threads are spawned
/// per build, so the limiter cannot live on the thread itself.
static BUILD_CRUMB_LINES: Mutex<Vec<(String, LineLimiter)>> = Mutex::new(Vec::new());

/// Whether a build of `iter` iterations at `prec` bits is small enough to be rate-limited.
pub(crate) fn quiet_build(iter: u64, prec: usize) -> bool {
    (iter as f64) * (prec as f64) < QUIET_BUILD_BIT_STEPS
}

/// The `building reference` crumb (see [`QUIET_BUILD_BIT_STEPS`]).
pub(crate) fn build_crumb_start(msg: String, iter: u64, prec: usize) {
    let mut note = String::new();
    let held = quiet_build(iter, prec) && {
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        let mut lines = BUILD_CRUMB_LINES.lock().unwrap_or_else(|e| e.into_inner());
        let i = match lines.iter().position(|(t, _)| *t == thread) {
            Some(i) => i,
            None => {
                lines.push((thread, LineLimiter::default()));
                lines.len() - 1
            }
        };
        match lines[i].1.admit(elapsed_ms(), QUIET_BUILD_GAP_MS) {
            None => true,
            Some(n) => {
                if n > 0 {
                    note = format!(" - and {n} more small build(s) on this thread since the last line like this (rate-limited)");
                }
                false
            }
        }
    };
    BUILD_CRUMB_HELD.with(|c| c.set(held));
    crumb(format!("{msg}{note}"), !held);
}

/// The `reference built` crumb: in the log exactly when its `building reference` crumb was.
pub(crate) fn build_crumb_done(msg: String) {
    let held = BUILD_CRUMB_HELD.with(|c| c.replace(false));
    crumb(msg, !held);
}

/// Current breadcrumb (empty string when none was set yet).
pub(crate) fn current_breadcrumb() -> String {
    BREADCRUMB.lock().map(|b| b.clone()).unwrap_or_default()
}

/// Record the effective render manifest (center/zoom/iter/mode). Kept for crash reports;
/// also the D4.2 anti-F8 record of what a render was *actually* asked to do.
pub(crate) fn set_manifest(msg: String) {
    if let Ok(mut m) = MANIFEST.lock() {
        *m = msg;
    }
}

/// Record one frame-budget decision for the crash report (see [`BUDGET_LOG`]). Cheap and
/// always on: a handful of these per second, bounded to [`BUDGET_LOG_CAP`].
///
/// ⚠Note what a caller must put in the line: the SOURCE of the reading, the measured ms, the
/// dispatch's nominal steps, the budget it was judged against, and the verdict. The verdict alone
/// is not enough — "discarded" and "accepted, no change" look identical afterwards, and telling
/// them apart is the whole question.
pub(crate) fn budget_note(line: String) {
    if let Ok(mut v) = BUDGET_LOG.lock() {
        if v.len() == BUDGET_LOG_CAP {
            v.remove(0);
        }
        v.push(format!("{:8.3}s {line}", elapsed_s()));
    }
}

/// The recorded decisions, oldest first, for the crash report. `None` when nothing was recorded
/// (a crash before any frame priced) so the report can say that rather than print an empty block.
pub(crate) fn budget_history() -> Option<String> {
    let v = BUDGET_LOG.lock().ok()?;
    if v.is_empty() {
        return None;
    }
    Some(v.iter().map(|l| format!("          {l}")).collect::<Vec<_>>().join("\n"))
}

/// Compose and persist a crash report (the durable artifact — written even if stderr is
/// broken). A process-wide counter in the name prevents two reports in the same wall-clock
/// second (realistic on a device loss: the uncaptured-error callback reports on one thread
/// while an export worker's next wgpu call panics on another) from clobbering each other via
/// same-second `crash-<secs>.txt` overwrite. `loc` is the code location when known ("" = none).
/// Used by the panic hook AND by the device-lost handler, which restarts instead of panicking
/// but must leave the same forensic trail.
pub(crate) fn write_crash_report(msg: &str) -> Option<PathBuf> {
    write_crash_report_at(msg, "<device-lost handler>")
}

/// The crash-report `hint:` line for a GPU device-loss crash, or `""` for any other crash. A device
/// loss can be a DRIVER bug — the 2026-09-11 parabolic-point loss was deterministic on NVIDIA
/// Vulkan 596.21 and gone on 616.92, no code change — but not always: the 2026-09-12 loss during a
/// 5K×ss4 export at 5.2M iterations happened ON 616.92 (nvlddmkm Event 153, no TDR recovery). So the
/// hint asks for a current driver AND for the report either way, rather than "update first" — a
/// loss on a current driver is exactly the capture issue #1 needs. A panic or OOM gets no such
/// line (it would be noise).
pub(crate) fn device_loss_hint(msg: &str) -> &'static str {
    let m = msg.to_ascii_lowercase();
    // Real device-loss crashes always carry the wgpu wrapper "device lost" (main.rs), but match the
    // vendor spellings too (DXGI is `DEVICE_REMOVED`, underscore) so the hint is robust to rewording.
    if m.contains("device lost")
        || m.contains("device is lost")
        || m.contains("devicelost")
        || m.contains("device removed")
        || m.contains("device_removed")
        || m.contains("deviceremoved")
    {
        "hint    : This is a GPU device loss. Some of these are graphics-driver bugs (one was \
         fixed by a driver update alone), so make sure your driver is current — but not all are, \
         and a loss on a current driver is exactly the capture we need. Either way, please attach \
         this report and the crash-view .fdn beside it to \
         https://github.com/WindySnowOwl/fractadyne/issues/1\n"
    } else {
        ""
    }
}

/// Build the crash report text. Separate from writing it so a test can assert the report actually
/// CARRIES what a reader is told to look for — the budget section exists because a field device
/// loss could not be diagnosed without it, and a section that silently stopped being emitted would
/// be discovered at the worst possible moment, namely the next device loss.
///
/// `frames` is the pre-rendered `frames:` section ([`frame_record::crash_section`]): the live
/// ring's for a crash in this process, the recovered `frames.bin`'s for a previous session's.
/// The worker GPU's walk pass in flight at the crash, or its last one (`fractadyne_gpu::TwinPass`).
/// crash-1792627197 (2026-10-21) lost the device after ~1 s of GPU work its frame record could not
/// attribute, with a worker on the same card — whose passes report nothing until they return.
fn worker_pass_line() -> String {
    match fractadyne_gpu::last_twin_pass() {
        None => "no worker pass this session".to_string(),
        Some(p) => {
            let what = if p.step_cap > 0 {
                format!("up to {} steps a sample over {} samples, skip {}", p.step_cap, p.samples, p.skip)
            } else {
                format!("iterations [{}, {}) over {} samples, skip {}", p.range[0], p.range[1], p.samples, p.skip)
            };
            let age = p.started.elapsed().as_secs_f64() * 1000.0;
            match p.ms {
                None => format!("a pass IN FLIGHT for {age:.0} ms: {what}"),
                Some(ms) => format!("the last pass took {ms:.1} ms, started {age:.0} ms ago: {what}"),
            }
        }
    }
}

/// Set by [`native_crash_report`] before it writes the report on its helper thread: the thread
/// that crashed and its native stack, which the report shows in place of the writing thread's.
static NATIVE_CRASH: OnceLock<(String, String)> = OnceLock::new();

/// The pipeline compiles running at the crash ([`fractadyne_gpu::pipeline_compile::compiling_now`]):
/// a driver that dies compiling a shader takes the process with it.
fn compiling_line() -> String {
    let now = fractadyne_gpu::pipeline_compile::compiling_now();
    if now.is_empty() { "no pipeline compile in flight".to_string() } else { now.join("; ") }
}

/// Write the report for a crash that is not a panic ([`native_crash`]), from its helper thread:
/// `reason` says what and where, `loc` is the faulting module+offset, `thread` the crashed thread
/// and `stack` its native stack. Marks the session as crashed (no second report on the next
/// launch) and logs the line, as the panic hook does.
pub(crate) fn native_crash_report(reason: &str, loc: &str, thread: &str, stack: &str) -> Option<PathBuf> {
    let _ = NATIVE_CRASH.set((thread.to_string(), stack.to_string()));
    let report = write_crash_report_at(reason, loc);
    mark_panicked(report.as_deref(), reason);
    frame_record::flush_jsonl_within(Duration::from_millis(250));
    let line = format!("{reason} at {loc} — activity: {}; compiling: {}", current_breadcrumb(), compiling_line());
    log_line("fatal", &line);
    if thread == log_writer::THREAD {
        // The log's own thread is the one that crashed: nothing will write what it was handed.
        write_direct(&format!("{} [fd-fatal] {line}\n", stamp()));
    } else {
        flush_log_within(Duration::from_secs(1));
    }
    report
}

fn compose_crash_report(msg: &str, loc: &str, frames: &str) -> String {
    let gpu_hint = device_loss_hint(msg);
    let native = NATIVE_CRASH.get();
    let thread = native.map(|n| n.0.clone()).unwrap_or_else(|| std::thread::current().name().unwrap_or("<unnamed>").to_string());
    let backtrace = match native {
        Some((_, stack)) => format!("native stack of the crashed thread (module+offset; the exception dispatch first):\n{stack}"),
        None => format!(
            "backtrace (debug symbols are disabled in this build; addresses only):\n{}",
            std::backtrace::Backtrace::force_capture()
        ),
    };
    format!(
        "fractadyne crash report\n\
         version : {}\n\
         session : {:016x}\n\
         time    : {}\n\
         uptime  : {:.1}s\n\
         panic   : {msg}\n\
         at      : {loc}\n\
         memory  : {}\n\
         activity: {}\n\
         manifest: {}\n\
         tunables: {}\n\
         bignum  : {}\n\
         thread  : {thread}\n\
         worker  : {}\n\
         compiling: {}\n\
         {}{}{frames}{}\n\
         {backtrace}\n",
        crate::sysinfo::version_string(),
        frame_record::session_id(),
        crate::sysinfo::now_utc_string(),
        elapsed_s(),
        memory_line(),
        current_breadcrumb(),
        MANIFEST.lock().map(|m| m.clone()).unwrap_or_default(),
        // Always printed, `stock` included: a report that says nothing about tunables cannot be
        // told apart from one written by a build that predates the override mechanism — and a
        // report from an overridden run must never be read as stock behavior.
        crate::tunables::status_line(),
        // Same reasoning as the tunables line, and sourced the same way: from what actually ran.
        // A deep-zoom crash report whose arithmetic backend is unknown cannot be compared with
        // any other report, and `none` is itself informative (nothing had iterated yet).
        fractadyne_core::backend_status_line(),
        worker_pass_line(),
        compiling_line(),
        // The frame-budget decisions leading up to this, oldest first. On a device loss this is
        // the section to read first: it says whether the controller was handed a slow reading and
        // ignored it, or was never handed one at all.
        budget_history().map_or_else(
            || "budget  : no frame-budget decision was recorded before the crash\n".to_string(),
            |h| format!("budget  : the last frame-budget decisions (oldest first)\n{h}\n"),
        ),
        // How the memory went, a reading a minute: whether it grew, how fast, and in what.
        mem_timeline::report_section(&mem_timeline::history()),
        gpu_hint,
    )
}

pub(crate) fn write_crash_report_at(msg: &str, loc: &str) -> Option<PathBuf> {
    write_crash_report_frames(msg, loc, None)
}

/// Write a crash report whose `frames:` section comes from `recovered` — a previous session's
/// `frames.bin` as `(its header, its records)` — or, when `None`, from this process's live ring.
/// Either way the WHOLE set goes to a companion `crash-<stamp>-frames.jsonl` beside the report
/// (the report itself prints only the last few): that file is the one that can cover an entire
/// slow episode, where the 24-entry decision ring above held about 1.4 s of a 33 s one.
fn write_crash_report_frames(msg: &str, loc: &str, recovered: Option<(String, Vec<frame_record::FrameRecord>)>) -> Option<PathBuf> {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let n = CRASH_SEQ.fetch_add(1, Ordering::Relaxed);
    let (header, records) = recovered.unwrap_or_else(|| (frame_record::header(), frame_record::snapshot()));
    let dir = LOG_DIR.get().cloned().flatten();
    let companion = match &dir {
        Some(dir) if !records.is_empty() => {
            let name = format!("crash-{secs}-{n}-frames.jsonl");
            frame_record::write_jsonl(&dir.join(&name), &header, &records).ok().map(|_| name)
        }
        _ => None,
    };
    let report = compose_crash_report(msg, loc, &frame_record::crash_section(&records, companion.as_deref()));
    let mut written = None;
    if let Some(dir) = dir {
        let path = dir.join(format!("crash-{secs}-{n}.txt"));
        if std::fs::write(&path, &report).is_ok() {
            let _ = writeln!(std::io::stderr(), "[fd-panic] crash report written: {}", path.display());
            written = Some(path);
        }
        // Beside the report, the crashing VIEW as a loadable `.fdn` — the full-precision coordinates
        // the manifest line omits. This is what turns a field device loss into a reproducible case:
        // `fractadyne --deviceloss-repro --center <center_re> <center_im> --zoom-log2 <log2mag>`, or
        // just File ▸ Open on the file. Formatting happens HERE (once), not on the hot path.
        if let Some(fdn) = crate::crash_view_fdn() {
            let vpath = dir.join(format!("crash-view-{secs}-{n}.fdn"));
            if std::fs::write(&vpath, &fdn).is_ok() {
                let _ = writeln!(std::io::stderr(), "[fd-panic] crash view written: {}", vpath.display());
            }
        }
    }
    written
}

/// `<logs>/session.running` — present only while the GUI event loop is running.
fn marker_path() -> Option<PathBuf> {
    LOG_DIR.get().cloned().flatten().map(|d| d.join("session.running"))
}

/// Arm the unclean-exit marker. Called immediately before the GUI event loop starts.
///
/// This is the backstop for the death classes nothing else can see. The panic hook covers
/// panics and the allocator wrapper covers OOM, but a `__fastfail` abort from anywhere else, an
/// access violation (`0xc0000005`, one of which is on record here unexplained), or an outright
/// kill all leave no trace at all — the process is simply gone and the log stops mid-sentence.
///
/// Armed around the GUI ONLY, and every deliberate exit routes through [`crate::exit`] which
/// disarms it, so a normal shutdown can never look like a crash. That matters more than
/// coverage: a false crash report would teach everyone to ignore real ones.
/// This process armed the marker: only it may disarm it (see [`end_session`]).
static MARKER_ARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The second graphics device the live view has open (`gpu_worker`), as its status names it: what
/// a session that ends without a clean shutdown, or loses its card, was running beside the window.
/// Written into the marker, and passed to the process a device loss relaunches.
static SECOND_DEVICE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
/// When this session armed its marker (the marker is rewritten when the second device changes).
static MARKER_STARTED: std::sync::OnceLock<String> = std::sync::OnceLock::new();
/// The previous session's second device, read from its marker when it ended unclean.
static PREV_SECOND_DEVICE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
/// Set on the process a device loss relaunches when a second device was open (`set_second_device`).
pub(crate) const LOST_WITH_SECOND_DEVICE_ENV: &str = "FRACTADYNE_LOST_WITH_SECOND_DEVICE";

/// Record the second device the live view has open (`None` when there is none).
pub(crate) fn set_second_device(desc: Option<&str>) {
    let changed = match SECOND_DEVICE.lock() {
        Ok(mut g) if g.as_deref() != desc => {
            *g = desc.map(str::to_string);
            true
        }
        _ => false,
    };
    if changed {
        rewrite_marker();
    }
}

/// Write the marker again with what this session knows now. Only a marker this process armed.
/// (A crash's lines, `mark_panicked`, are appended as the process dies, after the last rewrite.)
fn rewrite_marker() {
    if let Some(p) = marker_path().filter(|_| MARKER_ARMED.load(Ordering::Relaxed)) {
        let _ = std::fs::write(p, marker_body());
    }
}

/// `s` on one line: its words with single spaces (a marker line must not break).
fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The second device the live view has open, if any.
pub(crate) fn second_device() -> Option<String> {
    SECOND_DEVICE.lock().ok().and_then(|g| g.clone())
}

/// The second device the previous session had open when it ended without a clean shutdown, or lost
/// its card (the relaunch carries it in [`LOST_WITH_SECOND_DEVICE_ENV`]).
pub(crate) fn previous_session_second_device() -> Option<String> {
    PREV_SECOND_DEVICE
        .get()
        .cloned()
        .or_else(|| std::env::var(LOST_WITH_SECOND_DEVICE_ENV).ok().filter(|s| !s.trim().is_empty()))
}

fn marker_body() -> String {
    let mut body = format!(
        "{}\nstarted {}\npid {}\n",
        crate::sysinfo::version_string(),
        MARKER_STARTED.get().cloned().unwrap_or_default(),
        std::process::id()
    );
    if let Some(d) = second_device() {
        body.push_str(&format!("second-device {d}\n"));
    }
    // ⭐How far start-up got, on which card and API, and whether that API was this run's own
    // choice: all a driver that crashes the process at start-up leaves for the next launch to act on
    // (`gpu_choice::fallback::judge`).
    body.push_str(&format!("phase {}\n", phase().key()));
    if let Some(g) = GPU_SEEN.get() {
        body.push_str(&format!("api {}\ncard {}\n", g.api, one_line(&g.name)));
    }
    if let Some(v) = crate::gpu_choice::fallback::backend_chosen_by_person() {
        body.push_str(&format!("backend-env {}\n", one_line(&v)));
    }
    if crate::gpu_choice::fallback::in_force() {
        body.push_str("vulkan-left-out\n");
    }
    body
}

pub(crate) fn begin_gui_session() {
    if let Some(p) = marker_path() {
        // ⚠Not over a LIVE session's marker. A windowed task the GUI starts (`--render-tour` runs
        // in an event loop too) shares its log folder; arming here overwrote the running
        // session's marker with the task's own and then removed it at the task's exit (measured
        // 2026-10-04) — leaving the session unwatched for the rest of its life.
        if let Some(owner) = std::fs::read_to_string(&p).ok().as_deref().and_then(marker_pid).filter(|&pid| pid != std::process::id() && fractadyne_alive(pid)) {
            log_line("start", &format!("the session marker belongs to the running pid {owner}; this process does not arm it"));
            return;
        }
        MARKER_ARMED.store(true, Ordering::Relaxed);
        // The pid lets any other process that starts against this log folder while the session is
        // alive (a Render tour or farm child, a second instance, a script asking `--version`) see
        // the marker is live, not left behind — see `report_unclean_previous_session`.
        let _ = MARKER_STARTED.set(crate::sysinfo::now_utc_string());
        let _ = std::fs::write(p, marker_body());
    }
}

/// The pid of a RUNNING Fractadyne session (not this process) that owns the log folder `dir`.
pub(crate) fn guest_of(dir: &std::path::Path) -> Option<u32> {
    let m = std::fs::read_to_string(dir.join("session.running")).ok()?;
    marker_pid(&m).filter(|&pid| pid != std::process::id() && fractadyne_alive(pid))
}

/// The `pid N` line of a session marker (markers written before it carried one have none).
pub(crate) fn marker_pid(marker: &str) -> Option<u32> {
    marker.lines().find_map(|l| l.strip_prefix("pid ")?.trim().parse().ok())
}

/// Is `pid` a running Fractadyne process? The name check keeps a dead session's recycled pid,
/// now some other program, from passing for it. `false` where the platform cannot say.
pub(crate) fn fractadyne_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
        const STILL_ACTIVE: u32 = 259;
        unsafe extern "system" {
            fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
            fn GetExitCodeProcess(h: isize, code: *mut u32) -> i32;
            fn QueryFullProcessImageNameW(h: isize, flags: u32, name: *mut u16, size: *mut u32) -> i32;
            fn CloseHandle(h: isize) -> i32;
        }
        // SAFETY: plain Win32 calls on a handle we open and close here; the name buffer and its
        // length are ours and outlive the call.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h == 0 {
                return false;
            }
            let mut code = 0u32;
            let running = GetExitCodeProcess(h, &mut code) != 0 && code == STILL_ACTIVE;
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let named = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0
                && String::from_utf16_lossy(&buf[..len as usize])
                    .rsplit(['\\', '/'])
                    .next()
                    .is_some_and(|n| n.to_ascii_lowercase().starts_with("fractadyne"));
            CloseHandle(h);
            running && named
        }
    }
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim().starts_with("fractadyne"))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = pid;
        false
    }
}

/// Disarm the marker. Idempotent; called from [`crate::exit`] and after the event loop returns.
pub(crate) fn end_session() {
    // ⚠Only the process that ARMED it. Every process exits through here, and a child the GUI
    // started (a Render tour, a farm process) shares its log folder: disarming unconditionally,
    // that child deleted the running session's marker as it quit (measured 2026-10-04, after the
    // start-up check had already been taught to leave a live marker alone).
    if let Some(p) = marker_path().filter(|_| MARKER_ARMED.load(Ordering::Relaxed)) {
        let _ = std::fs::remove_file(p);
    }
    // `frames.jsonl` is written by its own thread, which `process::exit` does not wait for: give
    // the rows already queued a moment to land. Bounded — a dead share must not hang a quit.
    frame_record::flush_jsonl_within(std::time::Duration::from_millis(500));
    // So is `fractadyne.log`, whose last lines (the exit code, a harness's verdict) are the ones a
    // reader looks for first. Longer, for the same reason, and still bounded.
    flush_log_within(std::time::Duration::from_secs(2));
}

/// If the previous GUI session left its marker behind, it never shut down cleanly. Report it,
/// naming what it was doing — the log's last breadcrumb is the only evidence such a death leaves.
/// Deliberately worded as "no clean shutdown" rather than asserting a crash: a hard kill (Task
/// Manager, a `Stop-Process` from a test harness, a power loss) lands here too.
/// Did the PREVIOUS session end without a clean shutdown? Set during `init` by
/// `report_unclean_previous_session`, so the UI can offer to send the report it just wrote.
///
/// The `session.running` marker covers both shapes: a panic (whose own crash report was written by
/// the dying process) and a hard kill or device loss that never reached the panic hook. Either way
/// the marker survives, which is exactly the signal a user cares about — "it didn't come back
/// cleanly last time".
pub(crate) fn previous_session_unclean() -> bool {
    PREV_UNCLEAN.load(std::sync::atomic::Ordering::Relaxed)
}
static PREV_UNCLEAN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn report_unclean_previous_session() {
    let Some(p) = marker_path() else { return };
    let Ok(prev) = std::fs::read_to_string(&p) else { return };
    // ⚠A LIVE session's marker, not a dead one's: this process started against the log folder of
    // a GUI that is still running. Every child the GUI starts did exactly that — a Render tour
    // child (reproduced 2026-10-04) deleted the running session's marker, so its own later crash
    // could no longer be noticed, and filed a crash report for a session that was alive.
    if let Some(pid) = marker_pid(&prev).filter(|&pid| pid != std::process::id() && fractadyne_alive(pid)) {
        log_line("start", &format!("a Fractadyne session (pid {pid}) is running against this log folder; its marker is left alone"));
        return;
    }
    let _ = std::fs::remove_file(&p);
    if let Some(d) = prev.lines().find_map(|l| l.strip_prefix("second-device ")).map(str::trim).filter(|d| !d.is_empty()) {
        let _ = PREV_SECOND_DEVICE.set(d.to_string());
    }
    // ⭐A session that died at start-up on Vulkan: this run may start on OpenGL. Decided here,
    // before anything chooses the graphics APIs (`gpu_choice::backends`).
    crate::gpu_choice::fallback::after_unclean_start(&prev);
    // ⭐A session that PANICKED wrote its own report, and said so in its marker (`mark_panicked`).
    // Filing a second one here said "no panic, no crash report" about a session that had both:
    // the 2026-11-08 laptop crash at start-up left one such duplicate per launch, beside each real
    // report. The session still ended unclean, so the prompt to send its report still comes.
    if let Some(report) = marker_panicked(&prev) {
        log_line("unclean", &format!("the previous session ended in a crash; its report is {report}"));
        PREV_UNCLEAN.store(true, std::sync::atomic::Ordering::Relaxed);
        return;
    }
    // The dead session's log: rotated into `.1` if this startup rotated it (see ROTATED_AT_START).
    let dead_log = if ROTATED_AT_START.load(Ordering::Relaxed) { "fractadyne.log.1" } else { "fractadyne.log" };
    let tail = LOG_DIR
        .get()
        .cloned()
        .flatten()
        .map(|d| d.join(dead_log))
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|s| {
            // Last six lines in CHRONOLOGICAL order — `rev().take()` alone reads newest-first,
            // which is exactly backwards for following what the process was doing as it died.
            let mut last: Vec<&str> = s.lines().rev().take(6).collect();
            last.reverse();
            last.join("\n  ")
        })
        .unwrap_or_default();
    // ⭐The dead session's own frame record, if its `frames.bin` survived. This is the death class
    // that file exists for: a `__fastfail` or an access violation never reaches the panic hook, so
    // until now all that was left of the session was the six log lines above. Read HERE, before
    // this session records a frame and truncates the file.
    let recovered = frame_record::previous_session_frames();
    let frames_note = match &recovered {
        Some(b) => format!(
            " | its frame record survived: session {:016x}, {} records{}",
            b.session,
            b.records.len(),
            if b.torn > 0 { format!(", {} torn slot(s) — the last write was interrupted", b.torn) } else { String::new() }
        ),
        None => " | no frame record survived".to_string(),
    };
    let msg = format!(
        "previous session ended without a clean shutdown (no panic, no crash report) — \
         {}{frames_note} | last log lines:\n  {}",
        prev.lines().collect::<Vec<_>>().join(", "),
        tail
    );
    log_line("unclean", &msg);
    write_crash_report_frames(&msg, "<previous session>", recovered.map(|b| (b.header, b.records)));
    PREV_UNCLEAN.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Treat a console-initiated shutdown as a clean one.
///
/// ⭐⭐**Closing the terminal window is not a crash, and saying it was devalues the times it is.**
/// The GUI arms a `session.running` marker that only [`end_session`] disarms, so any death that
/// skips it is reported on the next launch — with a crash report file written for it. That backstop
/// is right for the deaths nothing else can see (a `__fastfail`, an access violation, a device
/// loss), but the console window hosting a console-subsystem GUI is something a user closes **on
/// purpose**, and it was landing in the same bucket (user-reported, 2026-09-06). A user who is told
/// "it crashed" every time they close a window stops reading the message that matters.
///
/// ⚠**Windows tells us first.** `CTRL_CLOSE_EVENT` arrives with a grace period (seconds) before the
/// process is terminated, which is ample for one `remove_file` — so this is a real distinction we
/// can draw, not a guess. ⚠**A hard kill still reports**, and must: `TerminateProcess` (Task
/// Manager, `Stop-Process -Force`, a harness cleaning up) delivers no event, so the marker survives
/// and the next launch says so. That is the honest split — *we were told* versus *we were shot*.
///
/// ⚠Returns FALSE from the handler on purpose: the cleanup is done, and the default handler should
/// go on terminating the process exactly as it did before. This changes what is RECORDED, not what
/// happens.
#[cfg(windows)]
fn install_console_ctrl_handler() {
    const CTRL_C_EVENT: u32 = 0;
    const CTRL_BREAK_EVENT: u32 = 1;
    const CTRL_CLOSE_EVENT: u32 = 2;
    const CTRL_LOGOFF_EVENT: u32 = 5;
    const CTRL_SHUTDOWN_EVENT: u32 = 6;

    unsafe extern "system" {
        fn SetConsoleCtrlHandler(
            handler: Option<unsafe extern "system" fn(u32) -> i32>,
            add: i32,
        ) -> i32;
    }

    unsafe extern "system" fn on_ctrl(event: u32) -> i32 {
        let what = match event {
            CTRL_C_EVENT => "Ctrl+C",
            CTRL_BREAK_EVENT => "Ctrl+Break",
            CTRL_CLOSE_EVENT => "console window closed",
            CTRL_LOGOFF_EVENT => "session logoff",
            CTRL_SHUTDOWN_EVENT => "system shutdown",
            _ => return 0,
        };
        // The log still tells the whole story — this is not pretending nothing happened, it is
        // recording what DID happen instead of guessing "crash".
        log_line("exit", &format!("{what} — shutting down (not a crash)"));
        end_session();
        0
    }

    // SAFETY: a plain Win32 registration of a `extern "system"` fn with no arguments of ours; the
    // handler runs on an OS-injected thread and only removes a file and appends a log line, both of
    // which take their own locks.
    unsafe {
        SetConsoleCtrlHandler(Some(on_ctrl), 1);
    }
}

#[cfg(not(windows))]
fn install_console_ctrl_handler() {}

/// ⭐**Say whose console window this is** (user, 2026-11-25: "In the console panel that opens, can
/// you add an initial message that this is a fractadyne window?"). Fractadyne is a console program,
/// so that a command line keeps its output, and Windows gives a launch from Explorer, the Start menu
/// or a shortcut a console window of its own beside the app's. A bare launch prints nothing to it
/// ([`console_default`]), so it was a blank window named after the program's path. When the console
/// was made for this process alone it gets a title and a first line saying what it is. A terminal
/// the program was started from is the person's own and is left as it was, and so is output going
/// to a file or a pipe, which a script reads.
///
/// English, as the command line is in every language (the Languages window says so).
fn console_banner() {
    use std::io::IsTerminal;
    if !own_console() || !std::io::stderr().is_terminal() {
        return;
    }
    set_console_title("Fractadyne console");
    eprintln!("{}", console_banner_text(&crate::sysinfo::version_string()));
}

/// The console window's first lines ([`console_banner`]), for `version` (`sysinfo::version_string`).
pub(crate) fn console_banner_text(version: &str) -> String {
    format!(
        "Fractadyne v{version} started.\n\
         This is its console window: Fractadyne writes its error messages here, and closing this \
         window closes Fractadyne too.\n"
    )
}

/// Whether this process's console was made for it alone: the only process attached to it. A
/// terminal's shell is attached to its console too, and a process started without one has none.
#[cfg(windows)]
fn own_console() -> bool {
    unsafe extern "system" {
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    }
    let mut pids = [0u32; 2];
    // SAFETY: a buffer of `pids.len()` ids, which the call fills at most (it returns the count,
    // larger than the buffer when more are attached, and 0 when there is no console).
    unsafe { GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) == 1 }
}

#[cfg(not(windows))]
fn own_console() -> bool {
    false
}

/// Name the console window (its title bar, its taskbar button, a terminal's tab). Best-effort.
#[cfg(windows)]
fn set_console_title(title: &str) {
    unsafe extern "system" {
        fn SetConsoleTitleW(title: *const u16) -> i32;
    }
    let wide: Vec<u16> = title.encode_utf16().chain([0]).collect();
    // SAFETY: a string ended by a 0, valid for the call, which copies it.
    unsafe {
        SetConsoleTitleW(wide.as_ptr());
    }
}

#[cfg(not(windows))]
fn set_console_title(_title: &str) {}

/// The exit code when stdout or stderr was closed by its reader: 128 + SIGPIPE, what a shell
/// reports for a Unix program its pipe killed.
pub(crate) const CLOSED_PIPE_EXIT: i32 = 141;

/// Whether a panic is `println!`/`eprintln!` finding its reader gone: "failed printing to stdout:
/// The pipe is being closed. (os error 232)" on Windows (109 is the other broken-pipe code),
/// "… Broken pipe (os error 32)" elsewhere. `fractadyne --help | Select-Object -First 5`, or
/// `| head`, closes the pipe after the lines it wants; the program has nothing left to say to
/// anyone, which is not a crash.
pub(crate) fn closed_pipe_panic(msg: &str) -> bool {
    let Some(rest) = msg.strip_prefix("failed printing to stdout: ").or_else(|| msg.strip_prefix("failed printing to stderr: "))
    else {
        return false;
    };
    let code = rest
        .rsplit_once("(os error ")
        .and_then(|(_, tail)| tail.strip_suffix(')'))
        .and_then(|n| n.parse::<i32>().ok());
    matches!(code, Some(n) if if cfg!(windows) { n == 232 || n == 109 } else { n == 32 })
}

fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "<non-string panic payload>".into());
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "<unknown>".into());
        // A print whose reader has gone (`--help | head`): end as a Unix program does on SIGPIPE,
        // quietly. It used to write a crash report into the profile (three of them, 2026-11-01 to
        // 11-03, each a command line piped into a reader that stopped early) and exit 101. Only
        // for a command line or a script: a person's own window keeps the crash path, where such a
        // panic on a worker thread ends that thread and not the window.
        if closed_pipe_panic(&msg) && !CRASH_DIALOG_ON.load(Ordering::Relaxed) {
            log_line("exit", &format!("{msg} — the reader stopped reading; exiting {CLOSED_PIPE_EXIT} (not a crash)"));
            end_session();
            std::process::exit(CLOSED_PIPE_EXIT);
        }
        // Write the crash FILE first — see `write_crash_report_at`.
        let report = write_crash_report_at(&msg, &loc);
        mark_panicked(report.as_deref(), &format!("a panic: {msg}"));
        // Then let the `frames.jsonl` writer catch up (bounded: the panic may be ON that thread).
        frame_record::flush_jsonl_within(std::time::Duration::from_millis(250));
        // Then the log line (non-panicking stderr; also teed to the log file), and a bounded wait for
        // the log's writer to write it: a panic on the main thread ends the process, writer and all.
        let line = format!("{msg} at {loc} — activity: {}", current_breadcrumb());
        log_line("panic", &line);
        if std::thread::current().name() == Some(log_writer::THREAD) {
            // The writer is the thread that panicked: nothing will write what it was just handed.
            write_direct(&format!("{} [fd-panic] {line}\n", stamp()));
        } else {
            flush_log_within(std::time::Duration::from_secs(1));
        }
        // ⭐Then say so, before the window goes (user, 2026-11-08: a window that vanishes tells
        // nobody what happened, where the report is or what to do with it). Only for the main
        // thread, whose panic ends the program; only for a person's own launch (`enable_crash_dialog`).
        if std::thread::current().name() == Some("main") {
            show_fatal_dialog(&advice::Failure::Panic(msg.clone()), &crash_reason(&msg), report.as_deref());
        }
        default(info);
    }));
}

/// Note in the session marker that this session panicked, and which report it wrote, so the next
/// launch does not file a second report about it ([`marker_panicked`]). Only a marker this process
/// armed; best-effort, as everything in a dying process is. `what` is the crash in one line ("a
/// native crash: …", "a panic: …"): what a start-up crash's fallback names (`gpu_choice::fallback`).
fn mark_panicked(report: Option<&Path>, what: &str) {
    let Some(p) = marker_path().filter(|_| MARKER_ARMED.load(Ordering::Relaxed)) else { return };
    let name = report.and_then(|r| r.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "(not written)".into());
    let what: String = one_line(what).chars().take(300).collect();
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(&p) {
        let _ = writeln!(f, "panicked {name}\nwhat {what}");
    }
}

/// The report a previous session's marker says it wrote as it panicked, if it panicked.
pub(crate) fn marker_panicked(marker: &str) -> Option<&str> {
    marker.lines().find_map(|l| l.strip_prefix("panicked ")).map(str::trim).filter(|r| !r.is_empty())
}

// ---- the crash dialog -------------------------------------------------------------------------

/// What the crash dialog says, in the language in use. Built by `ui::dialogs::crash_dialog_text`,
/// which owns the translations, and handed over at start-up and on a language change
/// ([`set_crash_text`]), so the panic hook only fills in two strings and never calls into the
/// translation system while the program is dying (a second panic there would abort, dialog and all).
pub(crate) struct CrashText {
    pub(crate) title: String,
    /// The message, with `{what}` where the account of what happened goes, `{reason}` the error,
    /// `{tips}` what to check or try and `{path}` the report's path, ending on a yes/no question:
    /// open the folder that holds the report?
    pub(crate) body: String,
    /// The account's and the tips' phrases (`advice::compose`).
    pub(crate) phrases: advice::Phrases,
}

static CRASH_TEXT: std::sync::Mutex<Option<CrashText>> = std::sync::Mutex::new(None);
static CRASH_DIALOG_ON: AtomicBool = AtomicBool::new(false);

/// Use `t` for the crash dialog from now on.
pub(crate) fn set_crash_text(t: CrashText) {
    if let Ok(mut g) = CRASH_TEXT.lock() {
        *g = Some(t);
    }
}

/// Allow the crash dialog (main, for a person's own launch: [`interactive_launch`]).
pub(crate) fn enable_crash_dialog(on: bool) {
    CRASH_DIALOG_ON.store(on, Ordering::Relaxed);
}

/// The flags a person passes to the app themselves. Any other `--` flag means a script, a harness
/// or a task is driving it, and a modal dialog would hang it until someone came by.
const PERSON_FLAGS: &[&str] = &["--adapter", "--language"];

/// Whether this launch is a person at the window: every `--` flag is one of [`PERSON_FLAGS`] (a
/// file to open is not a flag), and `FRACTADYNE_NO_CRASH_DIALOG` is not set.
pub(crate) fn interactive_launch<S: AsRef<str>>(args: &[S]) -> bool {
    std::env::var_os("FRACTADYNE_NO_CRASH_DIALOG").is_none() && persons_flags_only(args)
}

/// The flag half of [`interactive_launch`]. `args[0]` is the program.
pub(crate) fn persons_flags_only<S: AsRef<str>>(args: &[S]) -> bool {
    args.iter()
        .skip(1)
        .map(|a| a.as_ref())
        .filter(|a| a.starts_with("--"))
        .all(|a| PERSON_FLAGS.contains(&a.split('=').next().unwrap_or(a)))
}

/// The error, short enough to read in a dialog: its first four non-empty lines, at most 400
/// characters.
pub(crate) fn crash_reason(msg: &str) -> String {
    let s = msg.lines().map(str::trim).filter(|l| !l.is_empty()).take(4).collect::<Vec<_>>().join("\n");
    if s.chars().count() > 400 {
        format!("{}…", s.chars().take(399).collect::<String>())
    } else {
        s
    }
}

/// What the program was doing, for a fatal error's account: the breadcrumb without its thread.
/// `try_lock`: the crashed thread may hold it.
fn activity_now() -> Option<String> {
    let b = BREADCRUMB.try_lock().ok()?.clone();
    let b = match b.rfind(" [") {
        Some(i) if b.ends_with(']') => b[..i].to_string(),
        _ => b,
    };
    Some(b).filter(|b| !b.is_empty())
}

/// The crash dialog's message for `failure`: the account of what happened (when, on which card),
/// the error, what to check or try and the report's path, in the language in use. `None` before
/// its text was prepared, or while another thread holds it.
pub(crate) fn fatal_message(failure: &advice::Failure, reason: &str, report_shown: &str) -> Option<(String, String)> {
    // `try_lock`: a dying program must not wait on a lock it may itself be holding.
    let g = CRASH_TEXT.try_lock().ok()?;
    let t = g.as_ref()?;
    let compiling = fractadyne_gpu::pipeline_compile::compiling_now();
    let activity = activity_now();
    let phase = phase();
    let situation = advice::Situation {
        failure,
        phase,
        compiling: &compiling,
        gpu: GPU_SEEN.get(),
        activity: activity.as_deref(),
        remote_session: remote_session(),
        // The marker this process armed is what the next launch reads.
        next_start_opengl: MARKER_ARMED.load(Ordering::Relaxed)
            && crate::gpu_choice::fallback::next_start_on_opengl(failure, phase, GPU_SEEN.get()),
    };
    let account = advice::compose(&situation, &t.phrases);
    let body = t
        .body
        .replace("{what}", &account.what)
        .replace("{tips}", &account.tips)
        .replace("{reason}", reason)
        .replace("{path}", report_shown);
    Some((t.title.clone(), body))
}

/// Tell the person that Fractadyne has to close: what happened, when, on which graphics card, the
/// error, what to check or try and where the report is. On the console always (a launch from a
/// terminal reads it there); in a dialog for a person's own launch ([`enable_crash_dialog`]),
/// waiting until they have read it, where Yes opens the folder that holds the report.
///
/// ⚠Yes and No, not named buttons: rfd names its buttons only with its `common-controls-v6`
/// feature, a task dialog that needs the version-6 common controls declared in the program's
/// manifest; without it, custom names come out as a plain OK and Cancel. Windows labels Yes and No
/// in its own language.
pub(crate) fn show_fatal_dialog(failure: &advice::Failure, reason: &str, report: Option<&Path>) {
    let folder = report.and_then(|r| r.parent().map(Path::to_path_buf)).or_else(logs_dir);
    let shown = report
        .map(|r| r.display().to_string())
        .or_else(|| folder.as_ref().map(|f| f.display().to_string()))
        .unwrap_or_default();
    let Some((title, body)) = fatal_message(failure, reason, &shown) else {
        return;
    };
    // The console's copy: the message without its closing question, which only the dialog asks.
    let console = match body.trim_end().rsplit_once("\n\n") {
        Some((head, last)) if last.trim_end().ends_with('?') => head.trim_end().to_string(),
        _ => body.trim_end().to_string(),
    };
    let _ = writeln!(std::io::stderr(), "\nfractadyne: {title}\n{console}\n");
    if !CRASH_DIALOG_ON.load(Ordering::Relaxed) {
        return;
    }
    // ⭐⭐**FROM A LAUNCH OF ITS OWN, so this one can end** (2026-11-21). Shown here, the dialog held
    // the crashed process, and everything it had, until someone answered: the user's session of
    // 2026-11-20 ran out of memory at a 33 GB peak and then sat on all of it behind the dialog until
    // the machine was reset. A second launch of the program shows it and this process goes on to
    // exit. Only if that launch cannot be made is it shown here, as before.
    if show_in_helper(&title, &body, folder.as_deref()) {
        return;
    }
    let answer = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title)
        .set_description(body)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    if answer == rfd::MessageDialogResult::Yes {
        if let Some(f) = folder {
            let _ = crate::ui::open_in_file_manager(&f);
        }
    }
}

/// The environment of a launch that shows a crash dialog and nothing else ([`crash_dialog_helper`]).
const HELPER_TITLE_ENV: &str = "FRACTADYNE_CRASH_DIALOG_TITLE";
const HELPER_BODY_ENV: &str = "FRACTADYNE_CRASH_DIALOG_BODY";
const HELPER_FOLDER_ENV: &str = "FRACTADYNE_CRASH_DIALOG_FOLDER";

/// Launch this program to show a crash dialog (see [`show_fatal_dialog`]): `true` when it started.
fn show_in_helper(title: &str, body: &str, folder: Option<&Path>) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let mut cmd = std::process::Command::new(exe);
    cmd.env(HELPER_TITLE_ENV, title)
        .env(HELPER_BODY_ENV, body)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    match folder {
        Some(f) => {
            cmd.env(HELPER_FOLDER_ENV, f);
        }
        None => {
            cmd.env_remove(HELPER_FOLDER_ENV);
        }
    }
    cmd.spawn().is_ok()
}

/// A launch [`show_in_helper`] made: show the dialog it was handed, open the report's folder on Yes,
/// and say to end (`Some(exit code)`). `None` for every other launch. `main` asks first thing, before
/// the log, the session marker or the window exist, so the helper touches nothing of any session.
pub(crate) fn crash_dialog_helper() -> Option<i32> {
    let body = std::env::var(HELPER_BODY_ENV).ok()?;
    let title = std::env::var(HELPER_TITLE_ENV).unwrap_or_else(|_| "Fractadyne".into());
    let folder = std::env::var_os(HELPER_FOLDER_ENV).map(PathBuf::from);
    // `FRACTADYNE_CRASH_DIALOG_TO=FILE` (with `FRACTADYNE_PANIC_AT_START`): write what the dialog
    // would say to FILE instead of showing it, so the hand-over can be tested without a dialog on
    // anyone's screen (an ownerless dialog opens on the primary monitor).
    if let Some(to) = std::env::var_os("FRACTADYNE_CRASH_DIALOG_TO") {
        let shown = folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default();
        let _ = std::fs::write(PathBuf::from(to), format!("{title}\n\n{body}\n\nfolder: {shown}\n"));
        return Some(0);
    }
    let answer = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title)
        .set_description(body)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    if answer == rfd::MessageDialogResult::Yes {
        if let Some(f) = folder {
            let _ = crate::ui::open_in_file_manager(&f);
        }
    }
    Some(0)
}

// ---- native modal dialogs ---------------------------------------------------------------------

/// Native modal dialogs open now: a file picker runs the system's own message loop on the UI thread.
static MODAL_OPEN: AtomicU64 = AtomicU64::new(0);
/// Microseconds spent in them since the frame loop last took the total ([`take_modal_ms`]).
static MODAL_US: AtomicU64 = AtomicU64::new(0);

/// Run a native modal dialog (a file picker) on the UI thread. `f` blocks until the person
/// chooses, for as long as they take, and the window draws no frame meanwhile. Neither the watchdog
/// nor the frame budget may read that as the app stalling: in the maintainer's own sessions
/// (2026-11-14 to 11-16) a Save dialog left open 26 s and 38 s logged `possible hang` (the UI
/// thread's stack in `comdlg32`) and reset BOTH views' learned budgets to the bootstrap through the
/// dead-man, since the frame that held the dialog read as one 38 s GPU frame. While one is open
/// the watchdog waits, and its time joins the frame's `offscreen_ms`, the app's own blocking work
/// that `render::tripwire_dt` takes out of the interval it judges.
pub(crate) fn modal<T>(f: impl FnOnce() -> T) -> T {
    struct Open(Instant);
    impl Drop for Open {
        fn drop(&mut self) {
            MODAL_US.fetch_add(self.0.elapsed().as_micros() as u64, Ordering::Relaxed);
            MODAL_OPEN.fetch_sub(1, Ordering::Relaxed);
            alive();
        }
    }
    MODAL_OPEN.fetch_add(1, Ordering::Relaxed);
    alive();
    let _open = Open(Instant::now());
    f()
}

/// Milliseconds spent in native modal dialogs since the last call (the frame loop's, once a frame).
pub(crate) fn take_modal_ms() -> f64 {
    MODAL_US.swap(0, Ordering::Relaxed) as f64 / 1000.0
}

/// Whether a native modal dialog is open now.
pub(crate) fn modal_open() -> bool {
    MODAL_OPEN.load(Ordering::Relaxed) > 0
}

/// Watchdog: logs `possible hang` with the breadcrumb when nothing stamped liveness for over
/// 10 s, then re-warns every 30 s while the stall persists. It cannot distinguish a hang
/// from a long uninstrumented compute — that ambiguity is the point: either way the log
/// names the phase that went silent. Started once from `FractadyneApp::new` (update()-driven
/// modes stamp liveness every frame; long phases stamp via breadcrumbs/progress pumps).
/// Between frames it judges only while one is due (`watch_verdict`): a window waiting for input
/// stamps nothing, and is not hung.
pub(crate) fn start_watchdog() {
    if WATCHDOG_ON.swap(true, Ordering::SeqCst) {
        return;
    }
    // Called on the UI thread: the one whose stack a warning records (`hang_stack`).
    hang_stack::note_ui_thread();
    std::thread::Builder::new()
        .name("fd-watchdog".into())
        .spawn(|| {
            // (The stall threshold, 10 s, is `watch_verdict`'s.)
            const REWARN_S: u64 = 30;
            // ⚠`None` until the first warning. It used to start at 0 — i.e. "warned at process
            // start" — so the re-warn spacing suppressed EVERY hang in a process's first 30 s:
            // found when `--recordtest` wedged its UI thread for 13 s at +6 s and the watchdog
            // said nothing at all.
            // A pipeline compile is one blocking driver call with no progress inside it: with the
            // driver's shader cache cold or full, 5-10 s each (`fractadyne_gpu::pipeline_compile`).
            // One that FINISHED is work, as a reference build's steps are; one still running is not
            // a hang until it has run this long, far past any measured. ⚠It was 60 s, and the four-card
            // check of the farm fixes (2026-12-16, a new build, the driver's cache cold) measured the
            // optics showcase's deep pipeline at about 83 s on the RTX 3080 and 88 s on the RTX 3070,
            // compiling side by side: each first deep frame logged `possible hang` and one run's log
            // check failed a render that was fine. A compile stuck past this is still reported.
            const COMPILE_GRACE_S: u64 = 300;
            let mut last_warn_ms: Option<u64> = None;
            let mut compiles_seen = fractadyne_gpu::pipeline_compile::compiles_done();
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let Some(t) = START.get() else { continue };
                let compiles = fractadyne_gpu::pipeline_compile::compiles_done();
                if compiles != compiles_seen {
                    compiles_seen = compiles;
                    alive();
                }
                let compiling_ms = fractadyne_gpu::pipeline_compile::compile_in_flight_ms();
                let now_ms = t.elapsed().as_millis() as u64;
                let alive_ms = ALIVE_MS.load(Ordering::Relaxed);
                let stale_s = now_ms.saturating_sub(alive_ms) / 1000;
                if compiling_ms.is_some_and(|ms| ms < COMPILE_GRACE_S * 1000) {
                    continue;
                }
                // A file picker waits for a person, however long they take (`modal`).
                if modal_open() {
                    continue;
                }
                let Some(between) = watch_verdict(stale_s, loop_state()) else { continue };
                if last_warn_ms.is_none_or(|w| now_ms.saturating_sub(w) >= REWARN_S * 1000) {
                    last_warn_ms = Some(now_ms);
                    // Into the frame record too, from THIS thread: the record's only other writer
                    // is the UI thread, which is the one that has stopped. A wedge becomes a row
                    // with a length instead of a gap somebody has to notice.
                    frame_record::record_stall(now_ms.saturating_sub(alive_ms));
                    log_line(
                        "watch",
                        &format!(
                            "possible hang: no activity for {stale_s}s{between} — last activity: {}{}",
                            {
                                let b = current_breadcrumb();
                                if b.is_empty() { "<none recorded>".into() } else { b }
                            },
                            compiling_ms.map_or(String::new(), |ms| format!(
                                " (a pipeline compile has run {} s)",
                                ms / 1000
                            ))
                        ),
                    );
                    // Where the UI thread is, innermost first (`hang_stack`; worded so the log
                    // check's `possible hang` count stays one per warning).
                    if let Some(stack) = hang_stack::ui_thread_stack() {
                        log_line(
                            "watch",
                            &match stack {
                                Ok(frames) => format!("the UI thread at that moment: {}", frames.join(" < ")),
                                Err(e) => format!("the UI thread's stack could not be read: {e}"),
                            },
                        );
                    }
                }
            }
        })
        .ok();
}

/// Spawn a CLI progress pump: prints `\r<label> N%` to stderr every ~2 s from a permille
/// progress atomic (the `render_export` contract), stamps liveness, and stops when the
/// returned guard is dropped. Prints nothing for renders that finish inside the first tick.
///
/// Liveness comes from two kinds of progress: a tile finishing, and the reference build advancing
/// ([`fractadyne_core::reference_steps`]). A deep reference is one blocking call that finishes no
/// tile for minutes, and before the second kind counted, a 6-minute build at 1e10000 logged 12
/// `possible hang` lines and the log check failed a render that was fine.
pub(crate) struct ProgressPump {
    stop: std::sync::Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

pub(crate) fn progress_pump(
    label: &str,
    progress: std::sync::Arc<std::sync::atomic::AtomicU32>,
) -> ProgressPump {
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let label = label.to_string();
    let thread = std::thread::Builder::new()
        .name("fd-progress".into())
        .spawn(move || {
            let mut printed = false;
            let mut last_p = u32::MAX;
            let mut last_ref = fractadyne_core::reference_steps();
            let mut last_pass = fractadyne_gpu::pass_sink::passes();
            let mut last_ref_line = std::time::Instant::now();
            'outer: while !stop2.load(Ordering::Relaxed) {
                // ~2 s cadence, but check `stop` every 100 ms so Drop never stalls.
                for _ in 0..20 {
                    std::thread::sleep(Duration::from_millis(100));
                    if stop2.load(Ordering::Relaxed) {
                        break 'outer;
                    }
                }
                let p = progress.load(Ordering::Relaxed).min(1000);
                // Stamp liveness ONLY when a tile actually finished. Stamping every tick
                // (the original bug) made the watchdog blind to a wedged render: a hung
                // render_export froze `p` but liveness kept advancing, so `possible hang`
                // never fired. Now a frozen `p` lets the stall clock run out — the log then
                // shows this frozen line followed by the watchdog's warnings (the exact
                // "slow vs hung" signal DIAGNOSTICS.md tells the reader to look for). A slow
                // single-tile render also freezes `p`; the watchdog's warning there is the
                // documented, acceptable can't-tell-hang-from-long-compute ambiguity.
                //
                // The reference build is the other progress that counts: its steps are counted as
                // they happen, so an advancing count is work, and a frozen one still lets the stall
                // clock run out exactly as a frozen `p` does.
                let r = fractadyne_core::reference_steps();
                // …and so is a GPU pass finishing (`pass_sink::PASSES`): a deep export's tile can
                // take seconds as many bounded passes, and its thousandths of progress minutes.
                let n = fractadyne_gpu::pass_sink::passes();
                let passed = n != last_pass;
                last_pass = n;
                if p != last_p {
                    alive();
                    last_p = p;
                    // Tee to the log file so a post-mortem sees progression, not just stderr.
                    file_line(&format!("[progress] {label} {}%", p / 10));
                } else if r != last_ref {
                    alive();
                    // Every 30 s, not every tick: a 30-minute build would otherwise write 900 lines.
                    if last_ref_line.elapsed() >= Duration::from_secs(30) {
                        last_ref_line = std::time::Instant::now();
                        file_line(&format!("[progress] {label} {}% (reference: {r} steps)", p / 10));
                    }
                }
                last_ref = r;
                if passed {
                    alive();
                }
                let _ = write!(std::io::stderr(), "\r[fd-progress] {} {label} {:3}%", stamp(), p / 10);
                let _ = std::io::stderr().flush();
                printed = true;
            }
            if printed {
                let _ = writeln!(std::io::stderr());
            }
        })
        .ok();
    ProgressPump { stop, thread }
}

impl Drop for ProgressPump {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A tour render's sign of life between its frames' lines: stamps liveness whenever a GPU pass or
/// a reference build's step finishes, and prints nothing (a tour says which frame it is on; a
/// progress line per frame would be 30,000 lines in a film). ⚠Without it every deep frame that took
/// longer than the watchdog's 10 s — 30-45 s each at the optics showcase's end (2026-12-15) — logged
/// `possible hang`, and the run's log check turned a finished render's exit 0 into 1: 20 lines in a
/// plain `--render-tour` on the RTX 3080, 278 in one farm card's child. A deep frame is many bounded
/// passes (`TOUR_WORK_BUDGET`), each counted as it is read back, so a frame that is working moves the
/// count; a wedged dispatch freezes it, and the watchdog still sees that.
pub(crate) fn liveness_pump() -> ProgressPump {
    liveness_pump_with(
        || fractadyne_gpu::pass_sink::passes().wrapping_add(fractadyne_core::reference_steps()),
        alive,
        Duration::from_secs(1),
    )
}

/// [`liveness_pump`] with its counter, its stamp and its cadence given (`count` only ever rises:
/// a change is work done).
pub(crate) fn liveness_pump_with(
    count: impl Fn() -> u64 + Send + 'static,
    stamp: impl Fn() + Send + 'static,
    every: Duration,
) -> ProgressPump {
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let thread = std::thread::Builder::new()
        .name("fd-liveness".into())
        .spawn(move || {
            let mut last = count();
            let mut next = std::time::Instant::now() + every;
            while !stop2.load(Ordering::Relaxed) {
                // Check `stop` often, so dropping the pump never waits a whole period.
                std::thread::sleep(Duration::from_millis(20).min(every));
                if std::time::Instant::now() < next {
                    continue;
                }
                next += every;
                let n = count();
                if n != last {
                    stamp();
                    last = n;
                }
            }
        })
        .ok();
    ProgressPump { stop, thread }
}

#[cfg(test)]
#[path = "../tests/unit/diag/crash_dialog_tests.rs"]
mod crash_dialog_tests;
#[cfg(test)]
#[path = "../tests/unit/diag/liveness_pump_tests.rs"]
mod liveness_pump_tests;
#[cfg(test)]
#[path = "../tests/unit/diag/closed_pipe_tests.rs"]
mod closed_pipe_tests;
#[cfg(test)]
#[path = "../tests/unit/diag/modal_tests.rs"]
mod modal_tests;
#[cfg(test)]
#[path = "../tests/unit/diag/modal_sites_tests.rs"]
mod modal_sites_tests;
#[cfg(test)]
#[path = "../tests/unit/diag/repaint_after_tests.rs"]
mod repaint_after_tests;
#[cfg(test)]
#[path = "../tests/unit/diag/session_marker_tests.rs"]
mod session_marker_tests;

#[cfg(test)]
#[path = "../tests/unit/diag/log_hygiene_tests.rs"]
mod log_hygiene_tests;

#[cfg(test)]
#[path = "../tests/unit/diag/redact_tests.rs"]
mod redact_tests;

#[cfg(test)]
#[path = "../tests/unit/diag/network_path_tests.rs"]
mod network_path_tests;

#[cfg(test)]
#[path = "../tests/unit/diag/budget_log_tests.rs"]
mod budget_log_tests;

#[cfg(test)]
#[path = "../tests/unit/diag/watch_tests.rs"]
mod watch_tests;
