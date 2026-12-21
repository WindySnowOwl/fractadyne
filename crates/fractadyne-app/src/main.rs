//! Fractadyne — native fractal explorer (the desktop binary).
//!
//! # Where things live (crate layering)
//!
//! The workspace separates the logical layers into crates (so the numerics and GPU code are
//! reusable and testable independently of the UI):
//!
//! - `fractadyne-core`  — numerics: arbitrary-precision [`Viewport`], reference orbits,
//!   perturbation/`FloatExp` scale, series approximation, minibrot finder, parsers.
//! - `fractadyne-gpu`   — wgpu pipelines + the WGSL shader (`mandelbrot.wgsl`); the live
//!   paint callback and the offscreen `render_export` / `render_iter`.
//! - `fractadyne-color` — palette presets / gradient sampling.
//! - `fractadyne-state` — session persistence (TOML).
//! - `fractadyne-export`— PNG / OpenEXR encode + decode.
//! - `fractadyne-app`   — *this crate*: the window, input, egui UI, and the glue that
//!   drives the above. The `fractadyne` binary.
//!
//! # This crate's modules
//!
//! Extracted modules (cohesive units lifted out to keep `main.rs` navigable):
//! - [`cli`]      — the CLI surface: the headless commands (`--find-minibrot`, `--discover`,
//!   `--reset-state`, …), the render and benchmark mode state (`BenchState`/`RenderCli`), and
//!   `update()`'s mode ladder — `fn main` stays dispatch + window setup.
//! - [`render`]   — the render-request builders: reference orbit, series-skip, mode select,
//!   the staged `build_params` (frame budget → chunk walk → present gate → params), and
//!   `ExportRequest` assembly (the performance-critical bridge to the GPU).
//! - [`export`]   — render-to-file (PNG/EXR), the reloadable view-metadata blob, Open-view.
//! - [`autopilot`]— the hands-free auto-zoom dive.
//! - [`fractal`]  — the [`FractalKind`] domain enum (families, formula ids, descriptions).
//! - [`help`]     — the in-app Help window content.
//! - [`theme`]    — branding colors, dark/light visuals, fonts, wordmark, window icon.
//! - [`tunables`] — every frame-cost constant, centralized; `--set NAME=VALUE` overrides.
//! - [`sysinfo`]  — version string, UTC formatter, CPU/VRAM/RAM probes.
//! - UI draw surfaces under `ui/`.
//! - [`harness`]  — the test harnesses and developer tools that ship in the binary
//!   (`--selftest`, `--uitest`, `--gputest`, `--livetest`, …), their mode state and the hooks
//!   `update()` drives them through; `harness.rs` is the index.
//!
//! `main.rs` itself holds, in banner-sectioned reading order: `fn main` + startup; the
//! render-regime/perf bookkeeping types (`Perf`, `RenderMode`); coloring + palette types;
//! readout formatting; locations; export/gallery and issue-report helpers; UI geometry;
//! the app-state types; and [`FractadyneApp`] — its behavior split across topical `impl`
//! blocks (construction, persistence, bookmarks, navigation, features, coloring, windows,
//! measurement), ending in the `eframe::App` frame loop.
//!
//! Modularization is ongoing — navigation, scripting, and coloring remain extraction
//! candidates. Moving items between modules in one crate has no runtime cost (no added
//! indirection; inlining is unaffected) — purely an organization/readability change.
//!
//! Test layout: nothing under `src/` is test code. The unit tests for `src/<path>.rs` live in
//! `tests/unit/<path>/`, each declared at the bottom of the file it tests with
//! `#[cfg(test)] #[path = "…"] mod name;` (this file's own are at the top of `tests/unit/`), so
//! they stay children of the code they test while `src/` stays the product. See CONTRIBUTING.md.

use eframe::egui;
use fractadyne_core::Viewport;
use fractadyne_gpu::add_mandelbrot;

// First: `tr!`, the interface's messages in the language in use, is used by the modules below.
#[macro_use]
mod i18n;
mod alloc;
mod animating;
mod extras;
mod autopilot;
mod blinken;
mod cli;
mod diag;
mod color_picker;
mod cpu_spread;
mod error;
mod exec_resolve;
mod file_url;
mod known_points;
mod assemble;
mod expmap_kf;
mod expmap_render;
mod eyedropper;
mod export;
mod farm;
mod harness;
mod custom_formula;
mod formula_library;
mod formula_slice;
mod formula_sliders;
mod fractal;
mod life_view;
mod mass_markers;
mod mass_motion;
mod orbit_marks;
mod masses_text;
pub(crate) use life_view::UiPointer;
use mass_motion::{MassPlay, MassTrackEntry};
mod lsystem_view;
mod driver_cache;
mod gpu_choice;
mod gpu_worker;
mod motion_worker;
mod help;
mod icons;
#[cfg(test)]
#[path = "../tests/unit/icons_coverage.rs"]
mod icons_coverage;
mod refcache_persist;
mod render;
mod update;
mod video_pipe;
mod coloring_fields;
mod coloring_hook;
mod layer_fit;
mod startup_shaders;
mod trap_cycle;
mod trap_fit;
mod trap_outline;
mod trap_text;
mod view_coloring;
mod scripting;
mod session_outcome;
mod session_sanitize;
mod machine;
mod palette_preview;
mod power_state;
mod sysinfo;
mod theme;
mod tone;
mod calibration;
mod other_work;
mod timing_witness;
mod tunables;
mod txt_location;
mod ui;
mod zoom_snap;
mod startup;
pub(crate) use startup::*;
mod crash_guard;
pub(crate) use crash_guard::*;
mod window_policy;
pub(crate) use window_policy::*;
mod session;
pub(crate) use session::*;
mod app_windows;
pub(crate) use app_windows::*;
mod perf_state;
pub(crate) use perf_state::*;
mod accum;
pub(crate) use accum::*;
mod worker_pump;
pub(crate) use worker_pump::*;
mod coloring_state;
pub(crate) use coloring_state::*;
mod gradient_tools;
pub(crate) use gradient_tools::*;
mod gradient_editor;
pub(crate) use gradient_editor::*;
mod palette_io;
pub(crate) use palette_io::*;
mod readouts;
pub(crate) use readouts::*;
mod locations;
pub(crate) use locations::*;
mod minimap;
pub(crate) use minimap::*;
mod export_job;
pub(crate) use export_job::*;
mod libraries;
pub(crate) use libraries::*;
mod report;
pub(crate) use report::*;
mod navigation;
pub(crate) use navigation::*;
mod nav_history;
pub(crate) use nav_history::*;
mod home_anim;
pub(crate) use home_anim::*;
mod feature_solve;
pub(crate) use feature_solve::*;
mod central_input;
pub(crate) use central_input::*;
mod share;
pub(crate) use share::*;
mod app_state;
pub(crate) use app_state::*;
mod construct;
pub(crate) use construct::*;
mod cli_render;
pub(crate) use cli_render::*;
mod frame_readings;
pub(crate) use frame_readings::*;
mod perf_hud;
pub(crate) use perf_hud::*;
mod frame_loop;
pub(crate) use frame_loop::*;

// ⭐The tunables live in ONE module now (a user requirement — see `tunables.rs`), and are
// re-exported from here and from `render` so that every existing `crate::NAME` /
// `crate::render::NAME` call site is unchanged. The move is therefore provably behavior-neutral:
// the compiler resolves the same names to the same values, and nothing outside `tunables.rs` had
// to be edited to make it so.
pub(crate) use tunables::*;
pub(crate) use fractal::FractalKind;
pub(crate) use scripting::{BenchDepth, BenchRes, Playback, StdBench};
pub(crate) use sysinfo::*;
pub(crate) use theme::*;
use std::time::Instant;

/// An allocation failure aborts without running the panic hook, so the app's crash reporting is
/// blind to it — this wrapper reports the null return first. See `alloc.rs`.
#[global_allocator]
static GLOBAL: alloc::ReportingAlloc = alloc::ReportingAlloc;

// ================================================================================================
// Entry: process launch, argv expansion, session restore, relaunch
// ================================================================================================

/// Set once at startup when the accelerated build could not find its MPFR libraries and fell back
/// to astro-float; the GUI reads it on the first frame and shows a notice. Headless runs never
/// read it (they got the message on stderr and in the log). See `resolve_startup_backend`.
static STARTUP_BACKEND_NOTICE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Re-probe state after an accelerated build fell back to astro-float because MPFR was missing:
/// throttles the `LoadLibrary` check that notices the DLLs appearing later, and remembers once it
/// has told the user, so the "found" message shows exactly once.
struct MpfrRecovery {
    next_probe: std::time::Instant,
    announced: bool,
}

fn main() -> eframe::Result<()> {
    // A launch that only shows the crash dialog of a session that has ended (`diag::show_fatal_dialog`
    // hands it over so the crashed process can exit and give its memory back).
    if let Some(code) = diag::crash_dialog_helper() {
        std::process::exit(code);
    }
    env_logger::init();
    // Expand `@response-file` args and `--args-file FILE` so the whole command line can live in a
    // text file (see `expand_arg_files`). Do it once, up front, so every consumer sees the result.
    let args = match expand_arg_files(&std::env::args().collect::<Vec<_>>()) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("fractadyne: {e}");
            crate::exit(2);
        }
    };
    let _ = EFFECTIVE_ARGS.set(args.clone());
    // Crash/hang visibility (design/diagnostics.md D1): log file, panic hook, watchdog.
    // Before run_headless so even the pre-GUI CLI modes get crash reports.
    diag::init(&args);
    // The crash dialog, for a person's own launch only (`diag::interactive_launch`): a window that
    // just vanishes tells nobody what happened or where the report is. English until the session's
    // language is loaded, below.
    diag::enable_crash_dialog(diag::interactive_launch(&args));
    diag::set_crash_text(crate::ui::crash_dialog_text());
    // The live view's reference work runs below normal priority, and every thread it spawns with
    // it (`fractadyne_core::worker_priority`): on an 8-thread CPU, two lookahead picks at once left
    // the frames at the end of a zoom waiting 20-57 ms to present.
    fractadyne_core::worker_priority::install(render::lower_this_thread_priority);
    // A split reference walk's threads on separate physical cores (`fractadyne_core::cpu_spread`):
    // left to the scheduler on a 3950X, they shared cores and the 1e30000 path's reference took
    // 43 s instead of 37.
    fractadyne_core::cpu_spread::install(fractadyne_core::cpu_spread::Hooks {
        spread: cpu_spread::spread_this_thread,
        restore: cpu_spread::restore_this_thread,
    });
    // ⭐ARBITRARY-PRECISION BACKEND (`--bignum auto|astro|rug`, or FRACTADYNE_BIGNUM).
    //
    // Chosen here — after logging exists, before ANY mode runs — so a headless `--render`, a
    // self-test and the GUI all iterate in the same arithmetic, and the choice lands in the log a
    // bug report will carry.
    //
    // ⚠The ENV VAR is the one to use for a batch or gate run. Harnesses (`--torture` per rung, the
    // corpus script per location) launch fractadyne as CHILD processes, so a flag on the parent
    // never reaches them — the same reason `FRACTADYNE_NO_SOUND` exists. An explicit flag outranks
    // the env var without unsetting it.
    //
    // ⚠A backend this build does not contain is FATAL, never a quiet fall back to astro-float: a
    // silent downgrade would let a benchmark report numbers for arithmetic it never ran.
    {
        let flag = args
            .iter()
            .position(|a| a == "--bignum")
            .and_then(|i| args.get(i + 1).map(String::as_str))
            .or_else(|| args.iter().find_map(|a| a.strip_prefix("--bignum=")));
        let env = std::env::var("FRACTADYNE_BIGNUM").ok();
        // The explicit request (`--bignum` / env), or None to take the build default.
        let requested = match flag.map(str::to_string).or(env) {
            Some(spec) => match fractadyne_core::parse_backend_choice(&spec) {
                Ok(choice) => Some(choice),
                Err(e) => {
                    eprintln!("fractadyne: --bignum: {e}");
                    crate::exit(2);
                }
            },
            None => None,
        };
        // ⭐Resolve to what this build can actually run RIGHT NOW. On a Windows accelerated build
        // whose MPFR libraries are missing, the DLLs are delay-loaded so the process has started at
        // all; this returns astro-float plus a message rather than letting the first reference orbit
        // hit a delay-load failure. Selection happens once, here, so the log has one line for it.
        let (choice, mpfr_fell_back) = fractadyne_core::resolve_startup_backend(requested);
        if let Err(e) = fractadyne_core::select_backend(choice) {
            eprintln!("fractadyne: {e}");
            crate::exit(2);
        }
        diag::log_line("start", &format!("bignum backend selected: {}", choice.name()));
        if mpfr_fell_back {
            // Build the message HERE so it can name the directory the program is running from — the
            // exact place the user must drop the DLLs.
            let exe_dir = std::env::current_exe().ok();
            let msg = fractadyne_core::mpfr_missing_message(exe_dir.as_deref().and_then(|p| p.parent()));
            diag::log_line("start", "bignum: MPFR libraries not found — fell back to astro-float");
            eprintln!("fractadyne: {msg}");
            // The GUI surfaces this as a dedicated notice on the first frame (see `FractadyneApp::new`),
            // and re-probes so it can say if the DLLs appear later; headless runs already have it on
            // stderr and in the log.
            let _ = STARTUP_BACKEND_NOTICE.set(msg);
        }
    }
    // ⭐DEBUG TUNABLE OVERRIDES (`--set NAME=VALUE`, repeatable). Applied here — after logging
    // exists, before ANY mode runs — so a headless `--render`, a self-test and the GUI all get the
    // same values, and so the startup line lands in the log file that a bug report will carry.
    // A bad name or value is FATAL: a typo'd knob that silently did nothing would send a field
    // diagnosis chasing a change that never happened.
    {
        let mut pairs = Vec::new();
        let mut it = args.iter().skip(1);
        while let Some(a) = it.next() {
            let kv = if a == "--set" {
                it.next().map(String::as_str)
            } else {
                a.strip_prefix("--set=")
            };
            if let Some(kv) = kv {
                match kv.split_once('=') {
                    Some((k, v)) => pairs.push((k.to_string(), v.to_string())),
                    None => {
                        eprintln!("fractadyne: --set expects NAME=VALUE (got '{kv}')");
                        crate::exit(2);
                    }
                }
            }
        }
        if !pairs.is_empty() {
            if let Err(e) = tunables::apply_overrides(&pairs) {
                eprintln!("fractadyne: {e}");
                crate::exit(2);
            }
            // Loud, and in the log: every later reading in this process is off-stock.
            diag::log_line("start", &format!("⚠TUNABLES {}", tunables::status_line()));
            eprintln!(
                "fractadyne: ⚠tunable override(s) in effect — {}\n\
                 fractadyne: ⚠this is a DEBUGGING build state; the shipped defaults are the only \
                 tested path, and this run's results describe no released configuration.",
                tunables::status_line()
            );
        }
        // The GPU crate's process-wide copies of the df32 tail-phase switch (`TAIL_DF32`) and the
        // occupancy-sized export tiles (`TILE_OCCUPANCY`).
        fractadyne_gpu::set_tail_df32(tunables::cost().tail_df32 == 1);
        fractadyne_gpu::set_cycle_check(tunables::cost().cycle_check == 1);
        fractadyne_gpu::set_honest_step(tunables::cost().honest_step == 1);
        fractadyne_gpu::set_tile_occupancy(tunables::cost().tile_occupancy == 1);
        fractadyne_gpu::set_tile_pack(tunables::cost().tile_pack == 1);
        fractadyne_core::set_orbit_schedule(tunables::cost().orbit_schedule == 1);
        // A tour renders hundreds of frames against one reference: its series walk once, not each.
        // So does a strip dive (`--render-expmap`): every strip's reference is the dive's center,
        // and each replays the one walk for its own radius. Anything else records only short
        // walks (`SA_TRACE_LIVE_STEPS`): a live dive rebuilds one point's reference many times,
        // and a long orbit's record would be large.
        let tour = args.iter().any(|a| a == "--render-tour" || a == "--render-expmap" || a == "--render-zoom-video");
        if tour {
            fractadyne_core::set_sa_trace_cache(tunables::cost().sa_trace == 1);
        } else {
            fractadyne_core::set_sa_trace_cache_limited(
                u32::try_from(tunables::cost().sa_trace_live_steps).unwrap_or(u32::MAX),
            );
        }
    }
    // `--oomtest`: force a real allocation failure, to prove the OOM path actually writes a crash
    // report. It cannot be verified any other way — an out-of-memory abort skips the panic hook,
    // which is the whole reason this machinery exists, and waiting for a genuine OOM means waiting
    // for the deep reference build to die again.
    if args.iter().any(|a| a == "--oomtest") {
        harness::oomtest::run();
    }
    // A task run says what it is and what it runs under, in the log, before anything can fail: the
    // line `--logcheck` needs to tell a harness that never started, or never reached its verdict
    // (no `[fd-exit]`), from one that passed — and the only record of an INSTRUMENT, which arms
    // from the environment and prints nothing at startup on its own.
    if let Some(mode) = task_mode() {
        harness::logcheck::harness_begin(mode, &tunables::status_line());
    }
    if cli::run_headless(&args) {
        // A headless task that returns rather than exiting still owes its `[fd-exit]` line.
        if task_mode().is_some() {
            crate::exit(0);
        }
        return Ok(());
    }

    // `--selftest-filter NAME` only narrows `--selftest`. Alone it was ignored, and the app opened
    // as an ordinary window that waited for input: a release gate sat 2.5 h on one (2026-10-24),
    // its watchdog logging "no activity". Say what was meant instead, before any window opens.
    if args.iter().any(|a| a == "--selftest-filter") && !args.iter().any(|a| a == "--selftest" || a == "--selftest-list") {
        let name = args.iter().position(|a| a == "--selftest-filter").and_then(|i| args.get(i + 1)).map_or("NAME", String::as_str);
        eprintln!("fractadyne: --selftest-filter narrows the self-test, so it needs --selftest: fractadyne --selftest --selftest-filter {name}");
        crate::exit(2);
    }

    // `--window WxH`: the window's starting inner size in logical POINTS (the `[fd-dpi]` line's
    // `pt` column; physical pixels are that times the display scale). For a harness that has to
    // reproduce a field window: the 2026-09-21 RX 6800 XT loss rendered 1676x1295 px, and
    // the render size is what a dispatch costs. A value it cannot use is an error, not the default.
    let window_pt = match args.iter().position(|a| a == "--window") {
        None => [1280.0, 800.0],
        Some(i) => {
            let v = args.get(i + 1).map(String::as_str).unwrap_or("");
            match parse_size(v) {
                (Some(w), Some(h)) if (640..=16384).contains(&w) && (400..=16384).contains(&h) => {
                    [w as f32, h as f32]
                }
                _ => {
                    eprintln!("fractadyne: --window: expected WIDTHxHEIGHT in points, at least 640x400, got \"{v}\"");
                    crate::exit(2);
                }
            }
        }
    };

    // `--adapter`: render on the graphics adapter it names (`gpu_choice.rs`). Resolved here, before
    // the window opens, so a spec that names none is an error that lists them, not a failed start.
    let adapter_spec = match gpu_choice::spec(&args) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("fractadyne: {e}");
            crate::exit(2);
        }
    };
    // Before anything enumerates: a Vulkan loader too old to list cards through crashes the app
    // natively (Venus, 2026-11-10), so it is left out of every instance this run makes.
    gpu_choice::log_loader();
    if let Some(s) = &adapter_spec {
        match gpu_choice::check(s) {
            Ok(line) => diag::log_line("wgpu", &format!("--adapter {s}: {line}")),
            Err(e) => {
                eprintln!("fractadyne: {e}");
                crate::exit(2);
            }
        }
    }

    let native_options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        // Bound frames-in-flight to 1 so a slow deep-zoom frame can't accumulate a growing present
        // queue — the swapchain backpressure that hung the UI thread on continuous df32 zoom-out.
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            desired_maximum_frame_latency: Some(1),
            // Request GPU timestamp queries when the adapter supports them, so the profiling
            // harness can time the iterate vs color passes in pure GPU time (see fractadyne_gpu::
            // timing). Replicates egui-wgpu's default device_descriptor, adding only the one feature
            // — the app degrades cleanly (CPU-timed columns only) on adapters that lack it.
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(
                eframe::egui_wgpu::WgpuSetupCreateNew {
                    // PIN the backend set to the one this build is validated on. eframe's default
                    // is `PRIMARY | GL`, which includes DX12 — and since the app now compiles the
                    // DX12 backend in (for `--gputest`, see Cargo.toml), leaving the default would
                    // let a routine `cargo build` silently move every user onto a different shader
                    // compiler and a different driver path. Everything cost-related is calibrated
                    // against the current stack: the TDR step budgets, the dispatch caps, the
                    // blessed goldens and livetest baselines. Switching backends is a deliberate,
                    // re-measured decision, not a side effect. `WGPU_BACKEND` still overrides for
                    // experiments, and `--gputest` grades every compiled-in backend regardless.
                    instance_descriptor: eframe::wgpu::InstanceDescriptor {
                        backends: gpu_choice::backends(),
                        ..Default::default()
                    },
                    // None (no `--adapter`) leaves the choice to wgpu, as always.
                    native_adapter_selector: adapter_spec.map(gpu_choice::selector),
                    device_descriptor: std::sync::Arc::new(|adapter: &eframe::wgpu::Adapter| {
                        let info = adapter.get_info();
                        let adapter_limits = adapter.limits();
                        // ⭐Name the card before anything can fail on it: the 2026-11-08 laptop
                        // crash log said nothing about which card or API it ran on.
                        crate::diag::log_line(
                            "gpu",
                            &format!(
                                "adapter: {} ({:?}, {:?}), driver {} {}; storage buffers per shader stage {}",
                                info.name,
                                info.backend,
                                info.device_type,
                                info.driver,
                                info.driver_info,
                                adapter_limits.max_storage_buffers_per_shader_stage
                            ),
                        );
                        crate::diag::breadcrumb(format!(
                            "start-up: the graphics device on {} ({:?}), then the window's own pipelines",
                            info.name, info.backend
                        ));
                        // For a fatal error's account: when, and on which card (`diag::advice`).
                        crate::diag::set_phase(crate::diag::advice::Phase::StartingDevice);
                        crate::diag::note_gpu(&info.name, info.backend, info.vendor, &info.driver, &info.driver_info);
                        // ⛔⭐**Not WebGL2's limits on OpenGL.** egui-wgpu's default asks an OpenGL
                        // adapter for `downlevel_webgl2_defaults` (written for a browser), and this
                        // copy did too: they allow NO storage buffers, which the renderer needs
                        // (`STORAGE_BUFFERS_PER_STAGE`), so every machine that lands on OpenGL (no
                        // Vulkan driver) died 0.3 s into start-up building the iteration pass's bind
                        // group layout (a laptop, 2026-11-08; reproduced with `WGPU_BACKEND=gl`).
                        // A native OpenGL driver states its real limits; asking for exactly those is
                        // always granted, and `attach_gpu` says plainly when they are too small.
                        let base_limits = if info.backend == eframe::wgpu::Backend::Gl {
                            adapter_limits.clone()
                        } else {
                            eframe::wgpu::Limits::default()
                        };
                        let mut features = eframe::wgpu::Features::empty();
                        // `FRACTADYNE_NO_TIMESTAMPS=1` declines the feature even where the adapter
                        // offers it. Not a user setting — it is the only way to exercise the
                        // no-TIMESTAMP_QUERY path on a dev box whose GPU has it, and that path had
                        // a reproducible bug (budget stuck at bootstrap → ~1/3 resolution forever)
                        // that was invisible here for exactly that reason. Older Intel iGPUs, some
                        // Mesa/RADV/ANV combinations, and the GL backend all land on it for real.
                        let no_ts = std::env::var("FRACTADYNE_NO_TIMESTAMPS")
                            .is_ok_and(|v| v != "0" && !v.is_empty());
                        if !no_ts
                            && adapter
                                .features()
                                .contains(eframe::wgpu::Features::TIMESTAMP_QUERY)
                        {
                            features |= eframe::wgpu::Features::TIMESTAMP_QUERY;
                        }
                        // `FRACTADYNE_FAIL_VULKAN_START=1` (a test hook): on a Vulkan adapter, ask
                        // for a feature it lacks, so the device is refused and the window cannot
                        // open: the start-up fallback's path (`gpu_choice::fallback`) on a card
                        // whose Vulkan works.
                        if info.backend == eframe::wgpu::Backend::Vulkan
                            && crate::tunables::dev_knobs()
                            && std::env::var("FRACTADYNE_FAIL_VULKAN_START").is_ok_and(|v| v == "1")
                        {
                            let missing = eframe::wgpu::Features::all().difference(adapter.features());
                            let bits = missing.bits();
                            features |= eframe::wgpu::Features::from_bits_truncate(bits & bits.wrapping_neg());
                        }
                        // Reference-orbit headroom: the default 128 MB storage-binding limit caps
                        // the orbit+BLA buffer at ~928k samples — a wall the Misiurewicz spar
                        // family hits by ~1e82× (its reference needs >928k iterations to escape,
                        // so the view renders black there while shallower spar depths resolve).
                        // Ask the ADAPTER for up to 1 GiB (≈7.4M samples); a lesser adapter grants
                        // what it has, and `init_orbit_len_cap` sizes the cap from whatever was
                        // actually granted, so nothing here assumes a big GPU.
                        let want_binding: u32 = 1 << 30;
                        let binding = adapter_limits.max_storage_buffer_binding_size.min(want_binding);
                        let buffer = adapter_limits.max_buffer_size.min(want_binding as u64);
                        // Iteration-range tiling writes Rgba32Float state attachments per chunk
                        // pass: THREE for direct/mode-0 (48 bytes/sample; the wgpu default limit is
                        // 32), and FOUR for mode-2, whose floatexp state does not fit in three —
                        // δz mantissa (4) + δz exponent (1) + derivative mantissa (4) + derivative
                        // exponent (1) + status/iter (2) + ref_n (1) = 13 floats against 12, and the
                        // two exponents cannot share one f32 channel at our depths (at 1e1105 the
                        // binary exponent is ≈ −3670, so two fields need 13 bits each = 26 > the 24
                        // an f32 holds exactly). So ask for 64.
                        //
                        // ⚠MEASURED before choosing this: the RTX 3080 reports 128 AVAILABLE while we
                        // were requesting only 48, so the old ceiling was self-imposed, not hardware.
                        // A lesser adapter grants what it has and the affected chunk path gates itself
                        // off (`chunking_available` / `chunking_mode2_available`) — nothing here
                        // assumes a big GPU.
                        let attach_bytes = adapter_limits.max_color_attachment_bytes_per_sample.min(64);
                        eframe::wgpu::DeviceDescriptor {
                            label: Some("fractadyne device"),
                            required_features: features,
                            required_limits: eframe::wgpu::Limits {
                                // ⭐⭐**Ask for what the adapter HAS, not a self-imposed 8192.**
                                // Three monitor-drag crashes died on `Surface::configure` refusing a
                                // window the growth bug had inflated — at 9374 and 11441 px — and
                                // the limit they hit was **ours**: this line said 8192 while the
                                // RTX 3080 that refused them reports 16384. Both would have fitted.
                                // ⚠A limit is a REQUEST, not an allocation — raising it costs no
                                // memory; it only stops us validating against a ceiling below the
                                // hardware's.
                                // ⛔This does NOT fix the growth, which is unbounded — it removes
                                // one artificial cliff the growth kept falling off.
                                max_texture_dimension_2d: requested_texture_dim(
                                    adapter_limits.max_texture_dimension_2d,
                                ),
                                max_storage_buffer_binding_size: binding.max(base_limits.max_storage_buffer_binding_size),
                                max_buffer_size: buffer.max(base_limits.max_buffer_size),
                                max_color_attachment_bytes_per_sample: attach_bytes
                                    .max(base_limits.max_color_attachment_bytes_per_sample),
                                ..base_limits
                            },
                            memory_hints: eframe::wgpu::MemoryHints::default(),
                        }
                    }),
                    ..Default::default()
                },
            ),
            ..Default::default()
        },
        viewport: {
            let mut vp = egui::ViewportBuilder::default()
                .with_inner_size(window_pt)
                .with_title(window_title())
                .with_icon(brand_icon());
            // `--deviceloss-repro` is a non-interactive measurement harness (it builds a reference
            // and times GPU submissions for minutes); keep its window off the user's desktop. It
            // still gets a real wgpu device — visibility is orthogonal to the surface/device.
            // ⚠Measured 2026-10-04 (eframe 0.31): this holds only until the first frame is painted —
            // eframe's `post_rendering` then calls `set_visible(true)` unconditionally. `--farm-child`
            // re-hides its window with a viewport command instead (`cli_mode_ladder`).
            if args.iter().any(|a| a == "--deviceloss-repro") {
                vp = vp.with_visible(false);
            }
            // ⚠⚠**THE ONE UNTESTED HYPOTHESIS THAT IS OURS, now switchable without a rebuild.**
            // `with_min_inner_size` is specified in logical POINTS, and winit applies min/max
            // constraints while handling `WM_DPICHANGED` — a stale-factor conversion there is
            // exactly the shape that turns a one-off mis-scale into monotonic growth, which is what
            // the monitor-drag reports describe. It has been recorded as untested since 2026-09-04
            // because reproducing it needs two monitors at different scaling.
            //
            // ⭐Set `FRACTADYNE_NO_MIN_SIZE=1` to drop the constraint and repeat the drag. If the
            // growth stops, the cause is ours and this line is it; if it continues, the hypothesis
            // is dead and the remaining suspects are all upstream. Either answer is progress — the
            // point is that ONE run now distinguishes them. `FRACTADYNE_TRACE=dpi` is no longer
            // needed for the evidence: window geometry changes are logged unconditionally.
            if std::env::var_os("FRACTADYNE_NO_MIN_SIZE").is_none() {
                vp = vp.with_min_inner_size([640.0, 400.0]);
            }
            vp
        },
        ..Default::default()
    };

    // Arm the unclean-exit marker around the event loop only (see `diag::begin_gui_session`).
    // Every deliberate exit goes through `crate::exit`, which disarms it, so a clean shutdown can
    // never be mistaken for a crash.
    diag::begin_gui_session();
    // ⭐The app's STATE is built before eframe creates the window and GPU device, and the GPU is
    // attached in eframe's creation callback. The split exists for `--render`: its reference
    // build is CPU work that needs only the state, so it starts here and runs while the window
    // and device come up (~0.7 s of a 3.1 s 4K render at 4.6e1105×).
    let mut app = FractadyneApp::new_state(&args);
    // The session's language is loaded now: the crash dialog speaks it from here on.
    diag::set_crash_text(crate::ui::crash_dialog_text());
    app.start_early_cli_reference();
    diag::set_phase(diag::advice::Phase::OpeningWindow);
    diag::breadcrumb("start-up: opening the window and its graphics device".into());
    let r = eframe::run_native(
        "Fractadyne",
        native_options,
        Box::new(move |cc| {
            app.attach_gpu(cc);
            Ok(Box::new(app))
        }),
    );
    // ⭐eframe could not open the window or its graphics device (no adapter, a refused device, a
    // surface that would not configure). Before, this error went to the console only, which a
    // window launched from Explorer closes as the program ends: the laptop's dev.2 run
    // (2026-11-08) died with nothing in its log and no dialog. Log it, write a report, and say so.
    if let Err(e) = &r {
        let reason = e.to_string();
        diag::log_line("fatal", &format!("the window could not open: {reason}"));
        // ⭐On a Vulkan adapter this run chose by itself: remembered, and (outside a task) started
        // again at once on OpenGL, which explains itself (`gpu_choice::fallback`).
        if gpu_choice::fallback::after_window_failure(&reason) {
            diag::end_session();
            crate::exit(0);
        }
        let report = diag::write_crash_report_at(&format!("the window could not open: {reason}"), "<start-up: eframe>");
        diag::show_fatal_dialog(&diag::advice::Failure::WindowOpen, &crate::diag::crash_reason(&reason), report.as_deref());
    }
    // A windowed task that ended by closing its window (`--chunk-sweep` does) still owes its
    // `[fd-exit]` line and its log check.
    if task_mode().is_some() {
        if let Err(e) = &r {
            eprintln!("fractadyne: {e}");
        }
        crate::exit(if r.is_ok() { 0 } else { 1 });
    }
    diag::end_session();
    r
}









// ================================================================================================
// Render regimes + frame/perf bookkeeping
// ================================================================================================







// ================================================================================================
// Coloring methods, palettes, palette animation
// ================================================================================================

// ---- coloring methods / orbit-trap shapes ----
// One table each in `fractadyne_core::coloring` (coloring plan A10): the persisted key, the GPU
// number for this build (`gpu_id`, never stored), and what each needs (`reads`, `bounded_value`,
// `needs_distance_estimate`). The GPU crate and the shader read the same table.
//
// ⭐**What a frame accumulates is not what it shows** (B2): every rule about the ITERATION (series
// approximation, BLA, the chunked walk, the band's BLA, the corrector, the normalized export, the
// reference's aggregates, the iteration keys) asks `ColoringConfig::orbit_stats` (a `StatSet`, a
// set of orbit statistics); every rule about the PICTURE (the color pass, strips, zoom video, the
// fit range, the menus) asks the method (`ColorMethod::reads_aux`).
//
// ⛔⭐**Why one table.** The sets used to be written out here, in the GPU crate and as numbers in
// the shader. The orbit trap was missing from `needs_aux` until 2026-11-06, because that predicate
// also chose the palette rate, where the trap belongs with the unbounded methods: the live view
// handed trap frames to the chunked walk and the band's BLA, which compute no trap, and every pixel
// read the "no statistics" value (one flat color). The rate now asks `bounded_value`.
pub(crate) use fractadyne_core::coloring::{
    Capability, ColorMethod, InteriorMode, InteriorShading, PeriodShade, Stat, StatSet, Trap,
    TrapPlace, TrapType,
};




// ================================================================================================
// Readouts + number/coordinate formatting (status bar, share, exports)
// ================================================================================================


// ================================================================================================
// Locations + points of interest
// ================================================================================================

/// Curated famous Mandelbrot locations: (name, center_x, center_y, magnification).
/// Coordinates are full-precision strings so deep entries land exactly.
pub(crate) const FAMOUS: &[(&str, &str, &str, f64)] = &[
    ("Seahorse Valley", "-0.74364388703", "0.13182590421", 2.667e3),
    ("Elephant Valley", "0.2925755", "-0.0149977", 2.0e3),
    ("Triple Spiral", "-0.088643135", "0.654461185", 1.6e3),
    ("Double Spiral", "-0.7470837", "0.1080358", 4.0e3),
    ("Spiral Galaxy", "-0.7269", "0.1889", 2.667e3),
    ("Mini Mandelbrot", "-1.7687788", "0.0017388", 8.0e3),
    ("Deep Seahorse", "-0.743643887037151", "0.131825904205330", 1.333e7),
    // A genuine deep dive: the period-998 minibrot at the bottom of Seahorse Valley, framed at
    // its own atom size (~1.6e15×, ATOM_FILL of the height). The last entry above stops at 1.3e7×
    // — a depth any renderer reaches — so this is the one famous-locations jump that actually
    // exercises the perturbation engine. Coordinates are the Newton-refined nucleus (the deep
    // test battery's NX/NY, carried to full precision); the `curated-poi` self-test re-solves it
    // to period 998 on every run, so a typo here fails the gate rather than landing on blank space.
    (
        "Seahorse minibrot ·998",
        "-0.7436438870371588707780645434936425750476099623212550602141",
        "0.1318259042053122928210973548747672652629885996790429749374",
        1.597e15,
    ),
];

/// The one deep [`FAMOUS`] entry that carries a claimed period, so the `curated-poi` self-test can
/// re-derive it: `(famous_index, seed_log2_mag, period)`. Split out (rather than widening the whole
/// `FAMOUS` tuple with a mostly-unused period column) because only minibrot nuclei have a period —
/// the valleys and spirals above are regions, not atoms.
pub(crate) const FAMOUS_DEEP_NUCLEI: &[(usize, f64, u32)] = &[(7, 50.5, 998)];

/// Curated well-known Misiurewicz points of interest: (name, center_re, center_im, magnification).
/// Every center is an exact pre-periodic point (verified by Newton solve); the name carries its
/// `(preperiod, period)`. Selecting one jumps there — and the parameterized finder re-derives any
/// such point near the current view to arbitrary precision. Mandelbrot only.
pub(crate) const MISIUREWICZ_POI: &[(&str, &str, &str, f64)] = &[
    ("Antenna tip — Misiurewicz (2,1)", "-2.0", "0.0", 8.0),
    ("Upper boundary c=i — Misiurewicz (2,2)", "0.0", "1.0", 8.0),
    (
        "Three-spar — Misiurewicz (4,1)",
        "-0.101096363845622161025785445739",
        "0.95628651080914150077109605773",
        1.0e5,
    ),
    (
        "Elephant spiral — Misiurewicz (7,1)",
        "0.424512719050039642442472214172",
        "0.207530228166745302506073482244",
        1.0e4,
    ),
    (
        "North antenna — Misiurewicz (4,3)",
        "-0.173006716092090164776138289468",
        "1.06275228084924256023519761268",
        1.0e4,
    ),
];

/// Curated points given as EXACT coordinate expressions rather than decimals — the showcase for
/// coordinate-expression preservation: `(name, center_re_expr, center_im_expr, magnification)`.
///
/// These are the ROOTS OF THE MAIN-CARDIOID BULBS. The cardioid boundary is `c(θ) = e^{iθ}/2 −
/// e^{2iθ}/4`, and the period-`q` bulb attached at internal angle `p/q` has its root at `θ = 2π·p/q`
/// (`tau` = 2π in the evaluator), so:
///   `center_re = cos(θ)/2 − cos(2θ)/4`,  `center_im = sin(θ)/2 − sin(2θ)/4`.
/// For `q ≥ 3` those are transcendental (a cosine of a rational multiple of 2π), so a fixed decimal
/// would truncate — the expression is re-derived at the view's precision instead, staying exactly on
/// the root at any depth. The two rational cases (`θ = 0` cusp → ¼, `θ = π` period-2 → −¾) are
/// written as the plain fractions they are. Mandelbrot only; jumped to via [`goto_expression`], which
/// preserves the expression (unlike [`goto_location`], whose entries are fixed decimals).
pub(crate) const EXPRESSION_POI: &[(&str, &str, &str, f64)] = &[
    ("Cardioid cusp (c = 1/4)", "1/4", "0", 20.0),
    ("Period-2 root (c = -3/4)", "-3/4", "0", 20.0),
    (
        "Period-3 bulb root",
        "cos(tau/3)/2 - cos(2*tau/3)/4",
        "sin(tau/3)/2 - sin(2*tau/3)/4",
        50.0,
    ),
    (
        "Period-4 bulb root",
        "cos(tau/4)/2 - cos(2*tau/4)/4",
        "sin(tau/4)/2 - sin(2*tau/4)/4",
        120.0,
    ),
    (
        "Period-5 bulb root (1/5)",
        "cos(tau/5)/2 - cos(2*tau/5)/4",
        "sin(tau/5)/2 - sin(2*tau/5)/4",
        300.0,
    ),
    (
        "Period-5 bulb root (2/5)",
        "cos(2*tau/5)/2 - cos(4*tau/5)/4",
        "sin(2*tau/5)/2 - sin(4*tau/5)/4",
        300.0,
    ),
    (
        "Period-7 bulb root (1/7)",
        "cos(tau/7)/2 - cos(2*tau/7)/4",
        "sin(tau/7)/2 - sin(2*tau/7)/4",
        1000.0,
    ),
];

/// How deep a feature solve will go, in octaves. Not an arithmetic limit any more — the solver
/// works in log magnification — but a sanity bound: its working precision grows with the ask, so
/// a mistyped 1e1000000× would grind for hours producing a point no renderer could use. 200,000
/// octaves is ~1e60000×, past anything this app has rendered.
pub(crate) const MAX_SOLVE_OCTAVES: f64 = 200_000.0;

/// Pick a detail-rich location: bisect between an interior anchor and a random exterior
/// direction to land ON the set boundary, then choose a magnification in 1e2..1e6. Returns
/// `(center_x, center_y, magnification)`.
///
/// Boundary points are always detail-rich, which is the whole promise of the Random location
/// menu item — so the failure mode is a seed that lands somewhere blank, and that is only
/// findable by rendering several. Taking the seed as an argument (rather than reading the UI
/// clock inside) is what lets the self-test do exactly that, and makes any bad seed it finds
/// reproducible instead of a once-seen screenshot.
pub(crate) fn random_boundary_location(seed: u64) -> (f64, f64, f64) {
    let mut s = (seed ^ 0x9E37_79B9_7F4A_7C15) | 1;
    let mut rnd = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / ((1u64 << 53) as f64)
    };
    let theta = rnd() * std::f64::consts::TAU;
    // Interior anchor (inside the main cardioid) → exterior point along θ.
    let (mut ix, mut iy) = (-0.5_f64, 0.0_f64);
    let (mut ox, mut oy) = (ix + 3.0 * theta.cos(), iy + 3.0 * theta.sin());
    for _ in 0..64 {
        let (mx, my) = ((ix + ox) * 0.5, (iy + oy) * 0.5);
        if mandel_escapes(mx, my, 3000).is_some() {
            ox = mx;
            oy = my;
        } else {
            ix = mx;
            iy = my;
        }
    }
    let mag = 10f64.powf(2.0 + rnd() * 4.0); // 1e2 .. 1e6
    ((ix + ox) * 0.5, (iy + oy) * 0.5, mag)
}

/// Whether untrusted text may be handed to `load_view_metadata` as a location, and why not when
/// it may not. One gate for all three doors — the Share dialog's Apply, File ▸ Open on a `.fdn`,
/// and a dropped file — so a location the app itself wrote can never be accepted by one and
/// refused by another.
///
/// The content test is deliberately loose: our own tag OR a center field, because a location
/// hand-edited down to just the coordinates is still a location. What it excludes is arbitrary
/// text, which `load_view_metadata` would silently accept as "no recognized keys" and apply as a
/// no-op jump, leaving the user staring at an unchanged view with no error.
pub(crate) fn location_text_verdict(t: &str) -> Result<(), String> {
    let t = t.trim();
    if t.is_empty() || t.len() > SHARE_MAX {
        return Err(tr!(app_location_empty));
    }
    if meta_get(t, "app") != "Fractadyne" && meta_get(t, "center_re").is_empty() {
        return Err(tr!(app_location_not_fractadyne));
    }
    Ok(())
}

// ---- minimap overview ----
/// Fixed complex region the minimap thumbnail covers (center + half-extents), so the
/// "you are here" marker projects consistently regardless of the screen aspect.
const MINIMAP_CX: f64 = -0.5;

const MINIMAP_CY: f64 = 0.0;

const MINIMAP_HX: f64 = 1.6;

const MINIMAP_HY: f64 = 1.2;

/// Thumbnail render resolution (display size is scaled down in the overlay).
const MINIMAP_TW: u32 = 240;

const MINIMAP_TH: u32 = 180;

// ================================================================================================
// Export + gallery helpers
// ================================================================================================

/// The embedded view thumbnail. 4:3 at 128×96 — big enough to recognize a place, small enough
/// that a `.fdn` stays a file you can open in a text editor.
///
/// ⚠**Deep fractals are close to incompressible**: measured at 1e30×, a clean 128×96 PNG is
/// ~35 KB and base64 adds a third on top. That is the real cost of this feature and it is why
/// the size is not larger.
pub(crate) const VIEW_THUMB_W: u32 = 128;
pub(crate) const VIEW_THUMB_H: u32 = 96;
/// Refuse to embed a thumbnail past this; a pathological view should not produce a file nobody
/// can paste. Generous against the ~35 KB measurement, so it only ever catches the pathological.
pub(crate) const VIEW_THUMB_MAX_BYTES: usize = 128 * 1024;

/// Fixed export aspect ratios (key, width ÷ height). "window" (not listed) matches the live view.
///
/// The keys are EXACT ratios, not marketing names, because [`aspect_key_for`] has to reproduce a
/// preset's stated height to within half a pixel. "21:9" is the trap: no ultrawide display is
/// actually 21:9 (2.333) — 2560×1080 is 64:27 (2.370) and 3440×1440 is 43:18 (2.389) — so a single
/// "21:9" entry would render both at the wrong height. They get one key each, and the friendly
/// names live in [`STANDARD_SIZES`] where users actually pick a size.
const EXPORT_ASPECTS: [(&str, f64); 12] = [
    ("16:9", 16.0 / 9.0),
    ("16:10", 16.0 / 10.0),
    ("3:2", 3.0 / 2.0),
    ("4:3", 4.0 / 3.0),
    ("1:1", 1.0),
    ("2:3", 2.0 / 3.0),
    ("9:16", 9.0 / 16.0),
    ("2:1", 2.0),
    ("64:27", 64.0 / 27.0),   // 21:9 ultrawide — 2560×1080, 3840×1620
    ("43:18", 43.0 / 18.0),   // 21:9 ultrawide — 3440×1440 (UWQHD)
    ("32:9", 32.0 / 9.0),     // super ultrawide — 5120×1440
    ("256:135", 256.0 / 135.0), // DCI cinema — 2048×1080, 4096×2160
];

/// Standard output sizes offered by the export and tour-render dialogs: (label, width, height).
///
/// Every entry's ratio matches an [`EXPORT_ASPECTS`] key, because the image dialog stores a width
/// plus an aspect and derives the height — a preset whose ratio it cannot express would silently
/// render at a different size than its own label claims. [`aspect_key_for`] is what enforces that,
/// and the `export-sizes` selftest fails if a row is ever added that breaks it.
pub(crate) const STANDARD_SIZES: &[(&str, u32, u32)] = &[
    ("HD 720p — 1280×720", 1280, 720),
    ("Full HD 1080p — 1920×1080", 1920, 1080),
    ("WUXGA — 1920×1200", 1920, 1200),
    ("QHD 1440p — 2560×1440", 2560, 1440),
    ("WQXGA — 2560×1600", 2560, 1600),
    ("4K UHD — 3840×2160", 3840, 2160),
    ("5K — 5120×2880", 5120, 2880),
    ("8K UHD — 7680×4320", 7680, 4320),
    ("UXGA 4:3 — 1600×1200", 1600, 1200),
    ("3:2 — 1920×1280", 1920, 1280),
    ("Square — 2048×2048", 2048, 2048),
    ("Portrait 9:16 — 1080×1920", 1080, 1920),
    ("UW-UXGA 21:9 — 2560×1080", 2560, 1080),
    ("UWQHD 21:9 — 3440×1440", 3440, 1440),
    ("UW4K 21:9 — 3840×1620", 3840, 1620),
    ("Super ultrawide 32:9 — 5120×1440", 5120, 1440),
    ("DCI 2K — 2048×1080", 2048, 1080),
    ("DCI 4K — 4096×2160", 4096, 2160),
];

/// A [`STANDARD_SIZES`] label as the pickers show it: the format's standard name (HD 720p, WUXGA,
/// DCI 4K) stays as it is, and the three that are described in words are in the language in use.
/// The table's own labels are keys (the selftest names them) and stay English.
pub(crate) fn size_preset_label(label: &str) -> String {
    match label {
        "Square — 2048×2048" => tr!(size_preset_square, size = "2048×2048"),
        "Portrait 9:16 — 1080×1920" => tr!(size_preset_portrait, ratio = "9:16", size = "1080×1920"),
        "Super ultrawide 32:9 — 5120×1440" => tr!(size_preset_super_ultrawide, ratio = "32:9", size = "5120×1440"),
        other => other.to_string(),
    }
}

/// The height of an export `width` px wide at the aspect `aspect` (an [`EXPORT_ASPECTS`] key, or
/// "window") from a `view_w`×`view_h`-px view: "window", and a key not in the table, take the view's
/// own aspect ([`FractadyneApp::export_height`]).
pub(crate) fn export_height_for(width: u32, aspect: &str, view_w: f64, view_h: f64) -> u32 {
    let ratio = if aspect == "window" {
        (view_w / view_h.max(1.0)).max(1.0e-6)
    } else {
        EXPORT_ASPECTS.iter().find(|(k, _)| *k == aspect).map(|(_, r)| *r).unwrap_or(view_w / view_h.max(1.0))
    };
    ((width as f64) / ratio).round().max(1.0) as u32
}

/// The [`EXPORT_ASPECTS`] key matching `w × h`, or `None` when no listed ratio reproduces it.
/// The tolerance is half a pixel of height at this width: that is exactly the condition for the
/// dialog's `round()`-ed height to come back as `h`, so a `Some` here is a promise the preset
/// renders at its stated size. It is looser than exact equality on purpose: 1366×768 is not 16:9
/// (1.7786 vs 1.7778) yet 1366/(16/9) rounds to exactly 768, so it IS reproducible and rejecting
/// it would be wrong. A true mismatch — 3440×1440, whose 21:9 no key expresses — still fails.
pub(crate) fn aspect_key_for(w: u32, h: u32) -> Option<&'static str> {
    let (w, h) = (w as f64, h.max(1) as f64);
    EXPORT_ASPECTS
        .iter()
        .find(|(_, r)| ((w / r) - h).abs() < 0.5)
        .map(|(k, _)| *k)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ExportFormat {
    Png,
    Exr,
    /// Lossy, at `ExportState::jpeg_quality`.
    Jpeg,
    /// Lossy, at `ExportState::avif_quality`.
    Avif,
    /// A palette of `ExportState::gif_colors` colors, dithered or not.
    Gif,
}

impl ExportFormat {
    /// Every format, in the order the export dialog offers them.
    pub(crate) const ALL: [ExportFormat; 5] = [ExportFormat::Png, ExportFormat::Jpeg, ExportFormat::Avif, ExportFormat::Gif, ExportFormat::Exr];

    /// The file extension, and the session's key for it.
    pub(crate) fn ext(self) -> &'static str {
        match self {
            ExportFormat::Png => "png",
            ExportFormat::Exr => "exr",
            ExportFormat::Jpeg => "jpg",
            ExportFormat::Avif => "avif",
            ExportFormat::Gif => "gif",
        }
    }

    /// The name the dialogs show (a format's own name, not translated).
    pub(crate) fn label(self) -> &'static str {
        match self {
            ExportFormat::Png => "PNG",
            ExportFormat::Exr => "OpenEXR",
            ExportFormat::Jpeg => "JPG",
            ExportFormat::Avif => "AVIF",
            ExportFormat::Gif => "GIF",
        }
    }

    /// The format of a file extension (or a session key), case aside; PNG for any other.
    pub(crate) fn from_ext(ext: &str) -> ExportFormat {
        match ext.to_ascii_lowercase().as_str() {
            "exr" => ExportFormat::Exr,
            "jpg" | "jpeg" => ExportFormat::Jpeg,
            "avif" => ExportFormat::Avif,
            "gif" => ExportFormat::Gif,
            _ => ExportFormat::Png,
        }
    }
}

/// How the dual view is exported.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DualExport {
    /// Both panels stitched into one image (Mandelbrot | Julia).
    SideBySide,
    /// Two files (`…_map` and `…_julia`).
    Separate,
    /// Just the main/left panel.
    ActiveOnly,
}

/// A render+write job handed to the background export worker.
pub(crate) enum ExportJob {
    Single(fractadyne_gpu::ExportRequest),
    SideBySide(fractadyne_gpu::ExportRequest, fractadyne_gpu::ExportRequest),
    Separate(fractadyne_gpu::ExportRequest, fractadyne_gpu::ExportRequest),
}

/// Stitch two rendered images horizontally (left | right) into one RGBA buffer.
pub(crate) fn stitch_side_by_side(
    a: &fractadyne_gpu::ExportResult,
    b: &fractadyne_gpu::ExportResult,
) -> (u32, u32, Vec<f32>) {
    let h = a.height.max(b.height);
    let w = a.width + b.width;
    let mut px = vec![0.0f32; (w as usize) * (h as usize) * 4];
    for i in (3..px.len()).step_by(4) {
        px[i] = 1.0; // opaque black background (for any height mismatch)
    }
    let blit = |dst: &mut [f32], src: &[f32], sw: u32, sh: u32, x0: u32| {
        let row = sw as usize * 4;
        for y in 0..sh as usize {
            let s = y * row;
            let d = (y * w as usize + x0 as usize) * 4;
            dst[d..d + row].copy_from_slice(&src[s..s + row]);
        }
    };
    blit(&mut px, &a.pixels, a.width, a.height, 0);
    blit(&mut px, &b.pixels, b.width, b.height, a.width);
    (w, h, px)
}

/// Derive `…_map` / `…_julia` sibling paths for a "separate" dual export.
pub(crate) fn separate_paths(path: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("export");
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png");
    let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    (
        dir.join(format!("{stem}_map.{ext}")),
        dir.join(format!("{stem}_julia.{ext}")),
    )
}

/// Read one `key=value` line out of an embedded metadata blob.
fn meta_get(meta: &str, key: &str) -> String {
    meta.lines()
        .find_map(|l| {
            l.split_once('=')
                .filter(|(k, _)| k.trim() == key)
                .map(|(_, v)| v.trim().to_string())
        })
        .unwrap_or_default()
}

/// The name a snapshot (Ctrl+S) or a default export is written under:
/// `fractadyne_<Formula>_<YYYYMMDD_HHMMSS>.<ext>`.
///
/// The formula name has its spaces removed rather than kept or replaced: "Burning Ship" would
/// otherwise put a space in every snapshot filename, which survives on Windows but makes the path
/// awkward everywhere a name is pasted unquoted. The timestamp is deliberately sortable, so a
/// folder of snapshots reads in the order they were taken.
pub(crate) fn export_file_name(fractal: &str, secs: u64, ext: &str) -> String {
    format!("fractadyne_{}_{}.{ext}", fractal.replace(' ', ""), FractadyneApp::file_stamp(secs))
}

/// A location file's text for the `.kfr` importer: the `.txt` reader (bounded, encoding inferred,
/// binary refused — `txt_location`), a failure saying why (the size and the limit, where the binary
/// data is and what it looks like, or the system's error).
pub(crate) fn read_location_file(path: &std::path::Path) -> Result<crate::txt_location::Decoded, crate::error::AppError> {
    crate::txt_location::read_location_text(path).map_err(|e| {
        crate::error::AppError::Message(crate::txt_location::read_error_message(&e, &crate::txt_location::shown_path(path)))
    })
}

/// A location text file the app could not load on its own, held unapplied (as [`PendingView`] is)
/// for `draw_txt_choice_dialog`: it parses as both formats (`ask`: the user chooses), or as
/// neither (the window says why, with what was inferred).
pub(crate) struct PendingTxt {
    pub(crate) text: String,
    /// The file's path as shown (`txt_location::shown_path`), for the window and the messages.
    pub(crate) source: String,
    /// How the bytes were read: the encoding and the line endings inferred.
    pub(crate) info: crate::txt_location::TextInfo,
    /// Each format's verdict.
    pub(crate) findings: crate::txt_location::Findings,
    /// Both formats fit: offer the choice. Neither: explain, and only Close.
    pub(crate) ask: bool,
}

/// A view text whose checksum failed, waiting on the user's answer.
pub(crate) struct PendingView {
    pub(crate) text: String,
    /// Where it came from, for the prompt — a path, or "pasted text".
    pub(crate) source: String,
    pub(crate) found: String,
    pub(crate) computed: String,
}

/// One exported image discovered by the gallery browser.
struct GalleryEntry {
    path: std::path::PathBuf,
    meta: String,
    fractal: String,
    zoom: String,
    saved: String,
    notes: String,
    app_version: String,
    thumb: Option<egui::TextureHandle>,
    thumb_tried: bool,
}

/// Scan a folder for exported images carrying Fractadyne view metadata: `(path, metadata blob)`,
/// newest first. Everything else in the folder — other apps' images, plain files, an export whose
/// metadata failed to write — is skipped rather than listed as an entry that cannot be opened.
///
/// Split out of `scan_gallery` so the filtering and the ordering can be tested against real files
/// on disk; what remains there is turning a blob into display strings.
pub(crate) fn scan_gallery_dir(dir: &std::path::Path) -> Vec<(std::path::PathBuf, String)> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(std::path::PathBuf, String)> = Vec::new();
    for path in rd.flatten().map(|e| e.path()) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let meta = match ext.as_str() {
            "png" => fractadyne_export::read_png_metadata(&path).ok().flatten(),
            "exr" => fractadyne_export::read_exr_metadata(&path).ok().flatten(),
            "jpg" | "jpeg" => fractadyne_export::read_jpeg_metadata(&path).ok().flatten(),
            "avif" => fractadyne_export::read_avif_metadata(&path).ok().flatten(),
            "gif" => fractadyne_export::read_gif_metadata(&path).ok().flatten(),
            // ⭐⭐**A saved view IS its own metadata.** Until this, the gallery listed only
            // exported images, so a folder of `.fdn` locations — the deep ones, the ones worth
            // keeping — was invisible to the one screen built for browsing places.
            //
            // ⚠Bounded read: `.fdn` is a text file and `SHARE_MAX` is what every other reader
            // of one already enforces. A folder scan must not be a way to make the app read a
            // gigabyte off disk because something with the wrong extension is sitting in it.
            // Decoded as File ▸ Open decodes it (`txt_location`): a UTF-16 `.fdn` opened there and was
            // missing here (review 2026-11-16, finding 18).
            "fdn" => crate::txt_location::read_bounded(&path, SHARE_MAX as u64).ok().map(|d| d.text),
            _ => None,
        };
        let Some(m) = meta else { continue };
        if meta_get(&m, "app") != "Fractadyne" {
            continue;
        }
        out.push((path, m));
    }
    // Newest first. A missing/unparseable `saved_unix` sorts as 0 (oldest) rather than dropping
    // the entry — the file is still openable, it just cannot claim a place in the ordering.
    out.sort_by_key(|(_, m)| std::cmp::Reverse(meta_get(m, "saved_unix").parse::<u64>().unwrap_or(0)));
    out
}

// ================================================================================================
// Issue reporting (Help -> Report an issue)
// ================================================================================================

/// Where the issue reporter sends to (Help → Report an issue…). The project's own support mailbox
/// as of 2026-08-15, confirmed live before this was changed — a dead support address is worse than
/// none, which is why the TODO entry for it waited on the mailbox actually existing.
pub(crate) const REPORT_EMAIL: &str = "feedback@fractadyne.org";

/// GitHub issue tracker — the PRIMARY reporting channel (public, searchable, and other users can
/// confirm/subscribe); email stays as the private fallback.
pub(crate) const ISSUES_URL: &str = "https://github.com/WindySnowOwl/fractadyne/issues";

/// Minimal percent-encoding for a `mailto:` subject/body component (keeps RFC 3986 unreserved).
pub(crate) fn mailto_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// What kind of issue is being reported (drives the report header + email subject).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum IssueKind {
    Crash,
    Rendering,
    Performance,
    Ui,
    Feature,
    Other,
}

impl IssueKind {
    pub(crate) const ALL: [IssueKind; 6] = [
        IssueKind::Crash,
        IssueKind::Rendering,
        IssueKind::Performance,
        IssueKind::Ui,
        IssueKind::Feature,
        IssueKind::Other,
    ];
    /// The kind in the language in use, for the report window.
    pub(crate) fn ui_label(self) -> String {
        match self {
            IssueKind::Crash => tr!(issue_kind_crash),
            IssueKind::Rendering => tr!(issue_kind_rendering),
            IssueKind::Performance => tr!(issue_kind_performance),
            IssueKind::Ui => tr!(issue_kind_ui),
            IssueKind::Feature => tr!(issue_kind_feature),
            IssueKind::Other => tr!(issue_kind_other),
        }
    }
    /// The kind in English, as the report sent to the maintainer names it.
    pub(crate) fn label(self) -> &'static str {
        match self {
            IssueKind::Crash => "Application crash / freeze",
            IssueKind::Rendering => "Incorrect rendering",
            IssueKind::Performance => "Performance issue",
            IssueKind::Ui => "UI / usability issue",
            IssueKind::Feature => "Feature request",
            IssueKind::Other => "Other",
        }
    }
}

/// Optional severity for triage (`Unspecified` = omitted from the report).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Severity {
    Unspecified,
    Low,
    Medium,
    High,
    Blocking,
}

impl Severity {
    pub(crate) const ALL: [Severity; 5] = [
        Severity::Unspecified,
        Severity::Low,
        Severity::Medium,
        Severity::High,
        Severity::Blocking,
    ];
    /// The severity in the language in use, for the report window.
    pub(crate) fn ui_label(self) -> String {
        match self {
            Severity::Unspecified => "—".to_string(),
            Severity::Low => tr!(severity_low),
            Severity::Medium => tr!(severity_medium),
            Severity::High => tr!(severity_high),
            Severity::Blocking => tr!(severity_blocking),
        }
    }
    /// The severity in English, as the report names it.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Severity::Unspecified => "—",
            Severity::Low => "Low",
            Severity::Medium => "Medium",
            Severity::High => "High",
            Severity::Blocking => "Blocking",
        }
    }
}

/// How reproducible the issue is (`Unspecified` = omitted from the report).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Repro {
    Unspecified,
    Always,
    Sometimes,
    Once,
    Cannot,
}

impl Repro {
    pub(crate) const ALL: [Repro; 5] =
        [Repro::Unspecified, Repro::Always, Repro::Sometimes, Repro::Once, Repro::Cannot];
    /// How reproducible, in the language in use, for the report window.
    pub(crate) fn ui_label(self) -> String {
        match self {
            Repro::Unspecified => "—".to_string(),
            Repro::Always => tr!(repro_always),
            Repro::Sometimes => tr!(repro_sometimes),
            Repro::Once => tr!(repro_once),
            Repro::Cannot => tr!(repro_cannot),
        }
    }
    /// The same in English, as the report names it.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Repro::Unspecified => "—",
            Repro::Always => "Always",
            Repro::Sometimes => "Sometimes",
            Repro::Once => "Happened once",
            Repro::Cannot => "Can't reproduce",
        }
    }
}

/// The GitHub new-issue URL for a report with `subject`. The report body itself rides the
/// clipboard, not the URL (length limits), so the body here is only a paste hint.
pub(crate) fn issue_new_url(subject: &str) -> String {
    format!(
        "{ISSUES_URL}/new?title={}&body={}",
        mailto_encode(subject),
        mailto_encode(
            "<!-- The full report is on your clipboard — paste it here (Ctrl+V). \
             Screenshots can be dragged in. -->\n\n"
        ),
    )
}

/// The `mailto:` fallback for reporters without a GitHub account, addressed to [`REPORT_EMAIL`].
pub(crate) fn issue_mailto_url(subject: &str) -> String {
    format!(
        "mailto:{REPORT_EMAIL}?subject={}&body={}",
        mailto_encode(subject),
        mailto_encode(
            "The full report has been copied to your clipboard — paste it here (Ctrl+V). \
             You can also attach a saved report file.\n\n"
        ),
    )
}

// ================================================================================================
// UI geometry + interaction helpers
// ================================================================================================

/// The window's regions as laid out on the last frame. `None` = the region did not draw (the
/// control panel when hidden, or anything on a frame that never reached it).
///
/// ⚠FOUR, not the five the checklist names: the menu bar and the toolbar share ONE wrapped
/// `TopBottomPanel`, so on screen they are two rows a person can see and to the layout they are
/// one rect. The human row still says five; the machine can only vouch for four.
#[derive(Default, Clone, Copy)]
pub(crate) struct LayoutRects {
    /// The whole window, in the same point space as the regions — so "inside the window" is a
    /// comparison between two recorded rects rather than a conversion between points and pixels.
    pub(crate) window: Option<egui::Rect>,
    pub(crate) top_bar: Option<egui::Rect>,
    pub(crate) central: Option<egui::Rect>,
    pub(crate) right_panel: Option<egui::Rect>,
    pub(crate) status_bar: Option<egui::Rect>,
    /// The Coloring section's Cycle slider (its track and number), when it drew wholly inside the
    /// panel's visible area: `--uitest`'s `slider-*` steps click and double-click its track.
    pub(crate) cycle_slider: Option<egui::Rect>,
    /// The Quality section's Iterations row, when it drew wholly inside the panel's visible area:
    /// `--uitest`'s right-panel check expects it on screen without scrolling, the reason Quality
    /// sits above Coloring (design/command-palette.md §4.6).
    pub(crate) iterations_row: Option<egui::Rect>,
    /// The track of the first of a custom formula's sliders, likewise: `--uitest`'s
    /// `formula-slider*` steps drag it.
    pub(crate) formula_track: Option<egui::Rect>,
    /// The Controls panel's scroll area, which `--uitest`'s `formula-slider*` steps scroll down
    /// before they show their formula.
    pub(crate) panel_scroll: Option<egui::Id>,
    /// The Effects section's light dial, when it drew wholly inside the panel's visible area:
    /// `--uitest`'s `light-dial-*` steps press, drag and double-click on it.
    pub(crate) light_dial: Option<egui::Rect>,
    /// The Navigate section's rotation dial (design/view-rotation.md R4), likewise: `--uitest`'s
    /// `turned-dial*` steps press and double-click on it.
    pub(crate) view_dial: Option<egui::Rect>,
    /// The line under the Angle phase slider that says it is on (coloring plan D1), likewise, and the
    /// slider's track above it: `--uitest`'s `angle-note-click` step clicks the line, then expects it
    /// gone with the slider still on screen, and its `angle-phase-drag` step drags the track.
    pub(crate) phase_note: Option<egui::Rect>,
    pub(crate) angle_track: Option<egui::Rect>,
    /// The panel's "Normalize deep colors" and "Always fit range", likewise (the `normalize-boxes-*`
    /// steps click both).
    pub(crate) normalize_box: Option<egui::Rect>,
    pub(crate) fit_range_box: Option<egui::Rect>,
    /// The panel's Scale list, likewise, and whether it is open (the `tip-scale-*` and
    /// `scale-click-*` steps).
    pub(crate) scale_box: Option<egui::Rect>,
    pub(crate) scale_open: bool,
    /// The dual view's two panes, the set's then the Julia pane, as the last dual frame laid them
    /// out: `--uitest`'s `julia-linked*` steps read the color at each one's center.
    pub(crate) dual_panes: Option<[egui::Rect; 2]>,
    /// The Settings window as it last drew, and whether its rows all fit without scrolling:
    /// `--uitest`'s `settings-window` step expects it wholly on screen with every row in view.
    pub(crate) settings_window: Option<(egui::Rect, bool)>,
    /// Whether the top bar's last item, the language menu, drew on the bar's first row: `--uitest`'s
    /// `home` step expects one row at 1280 px (the language menu shrinks to its icon to fit).
    pub(crate) top_bar_one_row: Option<bool>,
    /// What the top bar's row held apart from its gaps, as the last frame tallied it: the next frame
    /// chooses its gaps from it (`ui::TopBarFit`).
    pub(crate) top_bar_fit: crate::ui::TopBarFit,
    /// The row as the last frame drew it, beside its tally, when it was one row (the
    /// `top-bar-tally` check).
    pub(crate) top_bar_measure: Option<crate::ui::TopBarMeasure>,
    /// The status bar's Animating item while it shows (stage B10): `--uitest`'s `animating-*` steps
    /// expect it while something is on.
    pub(crate) animating_item: Option<egui::Rect>,
    /// The Masses section's header rows (stage B8): each mass's and each mirror's or lens's name,
    /// where the last drawing of the section put it; and whose rows it showed. Cleared each time
    /// the panel draws the section's header.
    pub(crate) mass_heads: [Option<egui::Rect>; fractadyne_core::masses::MASSES_MAX],
    pub(crate) element_heads: [Option<egui::Rect>; fractadyne_core::optics::ELEMENTS_MAX],
    pub(crate) masses_rows: Option<crate::ui::mass_pick::Pick>,
    /// The menu bar's titles, File to Help, where the last frame drew them; and the menu whose items
    /// it drew (`--uitest`'s `menu-*` steps, stage A3).
    pub(crate) menu_titles: [Option<egui::Rect>; MENU_COUNT],
    pub(crate) menu_open: Option<usize>,
    /// The menu item `--uitest` aims at (`Harness::uitest_menu_target`), where it was last drawn.
    pub(crate) menu_item: Option<egui::Rect>,
}

/// The menu bar's menus: File, Fractal, View, Color, Tools, Navigate, Help.
pub(crate) const MENU_COUNT: usize = 7;

impl LayoutRects {
    /// Where the last frame drew a control of the panel, when wholly on screen.
    pub(crate) fn spot(&self, spot: crate::life_view::PanelSpot) -> Option<egui::Rect> {
        use crate::life_view::PanelSpot;
        use crate::ui::mass_pick::Pick;
        match spot {
            PanelSpot::PhaseNote => self.phase_note,
            PanelSpot::Normalize => self.normalize_box,
            PanelSpot::FitRange => self.fit_range_box,
            PanelSpot::Scale => self.scale_box,
            PanelSpot::Head(Pick::Mass(i)) => self.mass_heads.get(i).copied().flatten(),
            PanelSpot::Head(Pick::Element(i)) => self.element_heads.get(i).copied().flatten(),
            PanelSpot::MenuTitle(i) => self.menu_titles.get(i).copied().flatten(),
            PanelSpot::MenuItem => self.menu_item,
        }
    }
}

impl LayoutRects {
    /// `(name, rect)` for every region that drew this frame.
    pub(crate) fn present(&self) -> Vec<(&'static str, egui::Rect)> {
        [
            ("top bar", self.top_bar),
            ("central", self.central),
            ("control panel", self.right_panel),
            ("status bar", self.status_bar),
        ]
        .into_iter()
        .filter_map(|(n, r)| r.map(|r| (n, r)))
        .collect()
    }
}

/// The two panel WIDTHS, in pixels, for an offline dual render at `width`.
///
/// The right panel is DERIVED from the left rather than rounded independently: an odd frame width
/// rounded twice silently loses or gains a column against the size that was asked for, and the
/// stitched frame then does not match the requested export size.
pub(crate) fn dual_panel_widths(width: u32, split: f32) -> (u32, u32) {
    let split = split.clamp(DUAL_SPLIT_MIN, DUAL_SPLIT_MAX);
    let lw = ((width as f32 * split).round() as u32).clamp(1, width.saturating_sub(1).max(1));
    (lw, width.saturating_sub(lw).max(1))
}

/// Whether the welcome / quick-start modal opens on this launch.
///
/// Two rules, and the second is load-bearing: it is shown once on a fresh profile and never again
/// (dismissal persists as `welcome_seen`), and it is NEVER shown in front of a harness — a modal
/// there blocks the run, which is how `--livetest` once sat behind this dialog rendering frames
/// and never starting its tour.
pub(crate) fn welcome_should_open(welcome_seen: bool, launched_for_a_task: bool) -> bool {
    !welcome_seen && !launched_for_a_task
}

/// Which picture the selected formula is drawn as — the "Show" axis of the fractal picker.
///
/// A Julia set is not a different fractal; it is one POINT of the parameter plane, drawn as its
/// own picture. A new user has no way to know that, and the app's own best explanation of it —
/// the linked dual view — was buried as a checkbox called "Dual view". Modeling the three states
/// as one choice is what lets the picker say so.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ShowMode {
    /// The parameter plane: the Mandelbrot-type set for this formula.
    Set,
    /// The Julia set for the current `c`, filling the window.
    Julia,
    /// Both, linked: the parameter plane on the left, the Julia of the cursor's point on the right.
    Both,
}

/// Which picture a `(dual, julia_mode)` pair actually puts on screen.
///
/// `dual` wins: the dual path draws both panes regardless of `julia_mode`, so a stale `true`
/// underneath it must still READ as `Both` or the picker would show a state the renderer is not
/// in. (`set_show_mode` normalizes the flag away, but sessions written by older builds carry it.)
pub(crate) fn show_mode_of(dual: bool, julia_mode: bool) -> ShowMode {
    if dual {
        ShowMode::Both
    } else if julia_mode {
        ShowMode::Julia
    } else {
        ShowMode::Set
    }
}

/// The `(dual, julia_mode)` a mode means — the inverse of [`show_mode_of`] over the three legal
/// states. Kept as a pair of functions rather than open-coded at the call sites so the mapping
/// cannot be written one way in the picker and another way in a script or a session load.
pub(crate) fn show_mode_flags(m: ShowMode) -> (bool, bool) {
    match m {
        ShowMode::Set => (false, false),
        ShowMode::Julia => (false, true),
        ShowMode::Both => (true, false),
    }
}

/// Dual-view divider bounds: the fraction of the width the LEFT (Mandelbrot) panel may take.
/// Neither panel may collapse — a zero-width panel still costs a render and shows nothing. The
/// drag handle, the session restore, and the scripted `dual_split` keyframe field all clamp here,
/// so a script cannot reach a state the viewer cannot drag back out of.
pub(crate) const DUAL_SPLIT_MIN: f32 = 0.15;

pub(crate) const DUAL_SPLIT_MAX: f32 = 0.85;

const EASE_TAU: f64 = 0.15; // ease-in/out time constant (seconds)

/// The zoom factors the click-to-zoom tool offers (Settings ▸ Navigation). Named rather than
/// written inline at the one control that draws them, because checklist step 17 asks a tester to
/// try each one by name: the row, the buttons and the test that pins their arithmetic all have to
/// be talking about the same list.
const CLICK_ZOOM_FACTORS: [f32; 6] = [2.0, 4.0, 10.0, 25.0, 50.0, 100.0];

/// The toolbar magnifier buttons' step, as a `zoom_at` factor (< 1 zooms IN). Exact reciprocals,
/// so in-then-out returns to the magnification you started at rather than drifting a little
/// deeper on every pair of clicks.
const TOOLBAR_ZOOM_IN_FACTOR: f64 = 0.5;

const TOOLBAR_ZOOM_OUT_FACTOR: f64 = 2.0;

/// An in-progress **zoom box** (Shift+drag): rubber-band rectangle from `start` to `end`
/// (egui points) that, on release, zooms so the box fills the panel. `is_julia` tags which
/// panel it belongs to (dual view).
struct ZoomBox {
    start: egui::Pos2,
    end: egui::Pos2,
    is_julia: bool,
}

/// Constrain a free drag (`start`→`end`) to the panel's aspect ratio, anchored at `start` and
/// clamped inside `rect`, so the resulting box zooms to fill without distortion.
fn aspect_zoom_box(start: egui::Pos2, end: egui::Pos2, rect: egui::Rect) -> egui::Rect {
    let aspect = (rect.width() / rect.height().max(1.0)).max(1e-3);
    let (dx, dy) = ((end.x - start.x).abs(), (end.y - start.y).abs());
    let sx = if end.x >= start.x { 1.0 } else { -1.0 };
    let sy = if end.y >= start.y { 1.0 } else { -1.0 };
    // Enclose the drag, then clamp to what fits inside `rect` from `start` (keeping aspect).
    let maxw = if sx > 0.0 { rect.max.x - start.x } else { start.x - rect.min.x };
    let maxh = if sy > 0.0 { rect.max.y - start.y } else { start.y - rect.min.y };
    let w = dx.max(dy * aspect).min(maxw.max(0.0)).min(maxh.max(0.0) * aspect);
    let corner = egui::pos2(start.x + sx * w, start.y + sy * (w / aspect));
    egui::Rect::from_two_pos(start, corner)
}

// ================================================================================================
// The state FractadyneApp stores (field types, grouped by domain)
// ================================================================================================

/// "Zoom home" animation pacing: seconds per octave-ish of zoom-out, clamped so a
/// shallow view still glides and an extreme one doesn't take forever.
const HOME_SECONDS_PER_LOGMAG: f64 = 0.45;

/// The natural-log magnification a Home glide starts from, taken in LOG space. `magnification()`
/// is an `f64` and overflows to ∞ past ~1e308× (2^1024); from `ln(∞)` every frame of the glide
/// set the scale to 2^(−∞), which `mul_pow2` makes NaN, while the center stayed finite
/// (1 − e^(−∞) = 1). The view guard restored the last view and the glide poisoned it again, every
/// frame for its whole 9 s, then the view jumped to Home: the user's 2026-10-25 session, Home
/// clicked at 2^1214 during an auto-zoom dive; reproduced from 2^1663. Never below Home (0), and 0
/// for an unusable view, which Home then simply resets.
pub(crate) fn home_start_logmag(vp: &fractadyne_core::Viewport) -> f64 {
    let l2 = vp.log2_magnification();
    if l2.is_finite() { l2.max(0.0) * std::f64::consts::LN_2 } else { 0.0 }
}

#[cfg(test)]
#[path = "../tests/unit/home_glide.rs"]
mod home_glide;

const HOME_MIN_SECONDS: f64 = 1.5;

const HOME_MAX_SECONDS: f64 = 9.0;

/// How long a Home glide over `logmag` (natural log of the magnification) takes.
fn home_glide_seconds(logmag: f64) -> f64 {
    (logmag * HOME_SECONDS_PER_LOGMAG).clamp(HOME_MIN_SECONDS, HOME_MAX_SECONDS)
}

/// ⭐A STEPPED HOME. Deeper than this (log₂ of the magnification, ≈1.8e19×) Home makes stops on
/// the way out ([`home_stops`]) and glides only from [`HOME_SMOOTH_LOG2`]. A glide is at most
/// [`HOME_MAX_SECONDS`], and from 1e4850× that is ~1,800 octaves a second: every frame is a new
/// view whose walk has just begun, shown with no pixel finished, and the held picture shrinks to a
/// speck in its average color — 9 s of solid panels of color (the user's recording, 2026-10-26).
/// No renderer draws that depth at that rate; a stop is a still view, which renders.
pub(crate) const HOME_STEP_FROM_LOG2: f64 = 64.0;

/// Where the stops end and the glide takes over (≈4,096×). Measured on PLUTO's RTX 3070 (dev.46,
/// 2^1663 at 4M auto iterations): a glide from 2^128 showed no live frame and finished no refresh
/// until ~2^13 — 7 s of the last stop's picture shrinking into its average color.
pub(crate) const HOME_SMOOTH_LOG2: f64 = 12.0;

/// The most stops a stepped Home makes.
pub(crate) const HOME_MAX_STOPS: usize = 12;

/// The longest a stop waits for its picture, and how long a finished one stays on screen. On PLUTO
/// uncapped, stops between 2^1088 and 2^128 took 0.9–1.5 s; deeper ones need longer.
pub(crate) const HOME_STOP_MAX_SECONDS: f64 = 3.0;
pub(crate) const HOME_STOP_SHOW_SECONDS: f64 = 0.5;

/// The depths (log₂ magnification) a Home from `start_l2` stops at on the way out, deepest first:
/// evenly spaced in the LOG of the depth — each about half the last, so few stops where they are
/// costly and more where they are cheap — at most [`HOME_MAX_STOPS`], the last at
/// [`HOME_SMOOTH_LOG2`] where the glide takes over. None from [`HOME_STEP_FROM_LOG2`] or shallower
/// (or for no number): those glide as before.
pub(crate) fn home_stops(start_l2: f64) -> Vec<f64> {
    if !(start_l2 > HOME_STEP_FROM_LOG2) {
        return Vec::new();
    }
    let n = ((start_l2 / HOME_SMOOTH_LOG2).log2().round() as usize).clamp(1, HOME_MAX_STOPS);
    let r = (HOME_SMOOTH_LOG2 / start_l2).powf(1.0 / n as f64);
    (1..=n).map(|k| if k == n { HOME_SMOOTH_LOG2 } else { start_l2 * r.powi(k as i32) }).collect()
}

/// Whether a stop reached at `arrived` is done at `now`: its picture (finished at `finished`) has
/// been on screen [`HOME_STOP_SHOW_SECONDS`], or none came in [`HOME_STOP_MAX_SECONDS`] and the
/// previous one, still held, gives way.
pub(crate) fn home_stop_done(now: f64, arrived: f64, finished: Option<f64>) -> bool {
    match finished {
        Some(f) => now - f >= HOME_STOP_SHOW_SECONDS,
        None => now - arrived >= HOME_STOP_MAX_SECONDS,
    }
}

/// An in-progress zoom-out to the home view (started by the Home button): the stops of a stepped
/// Home, if any, then a smooth glide.
struct HomeAnim {
    start_time: f64,
    duration: f64,
    /// Mandelbrot/main view: center when the animation began + its ln(magnification).
    m_start_center: (fractadyne_core::BigFloat, fractadyne_core::BigFloat),
    m_start_logmag: f64,
    /// The views' rotations when Home was pressed: they turn back to 0 along the way.
    m_start_rot: f64,
    j_start_rot: f64,
    /// Dual Julia view (only used when `dual`).
    j_start_center: (fractadyne_core::BigFloat, fractadyne_core::BigFloat),
    j_start_logmag: f64,
    dual: bool,
    /// The share of the start's log magnification the glide starts from: 1, or the last stop's
    /// after a stepped Home (the center still lerps from the start's, so the two phases join).
    glide_from: f64,
    /// A stepped Home's stops still to make (`None` once the glide has begun).
    steps: Option<HomeSteps>,
}

/// The stops of a stepped Home ([`home_stops`]): each a still view the app renders before the next.
struct HomeSteps {
    /// The deepest of the two views' log₂ magnifications at the start, and the stops (log₂, deepest
    /// first); each view stops at its own share of the start's depth.
    deepest_l2: f64,
    stops: Vec<f64>,
    /// The stop on screen, or next.
    next: usize,
    /// When the view reached it and the frame that rendered it first: a picture of the stop is a
    /// render tagged at or after that frame.
    arrived: Option<(f64, u64)>,
    /// When that picture was complete.
    finished: Option<f64>,
}

/// Cache key for the interactive orbit (recompute only when these change).
#[derive(Clone, PartialEq)]
struct OrbitKey {
    px: f64,
    py: f64,
    cx: f64,
    cy: f64,
    upp: f64,
    /// The view's rotation: the cursor's pixel is another plane point on a turned view.
    rot: f64,
    julia: bool,
    formula: u32,
    /// The custom formula's key (0 for a built-in): every custom formula is `formula` 1000.
    custom: u64,
    jcx: f64,
    jcy: f64,
    /// The masses the orbit is bent by (`Masses::key`; 0 for none).
    masses: u64,
}

struct OrbitCacheEntry {
    key: OrbitKey,
    pts: Vec<(f64, f64)>,
    /// Each step's corners, where mirrors and lenses turned it (design/optics.md step 7; none without them,
    /// and none for a deep orbit, which the arbitrary-precision reference gives without them).
    corners: Vec<Vec<(f64, f64)>>,
}

/// Which parameterized feature the Go-to dialog's finder solves for (Mandelbrot only).
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum FeatureKind {
    /// Pre-periodic branch/spiral center — Newton on `Z_{k+p}=Z_k` (preperiod `k`, period `p`).
    #[default]
    Misiurewicz,
    /// Nearest minibrot nucleus — `Z_n=0`, period auto-detected (same as the M-key snap).
    Minibrot,
}

/// The angle unit for the Go-to dialog's polar entry. The coordinate GRAMMAR is radians-only (and
/// stays small and total); this is a UI convenience that composes the right radian expression.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum AngleUnit {
    #[default]
    Degrees,
    Radians,
    Turns,
}

impl AngleUnit {
    /// The unit's name in the language in use.
    fn label(self) -> String {
        match self {
            AngleUnit::Degrees => tr!(angle_degrees),
            AngleUnit::Radians => tr!(angle_radians),
            AngleUnit::Turns => tr!(angle_turns),
        }
    }
    pub(crate) const ALL: [AngleUnit; 3] = [AngleUnit::Degrees, AngleUnit::Radians, AngleUnit::Turns];
}

/// What the Snapshot button (toolbar camera, File ▸ Snapshot, Ctrl+S) does. `Ask` until the user
/// has chosen: the first press opens a dialog offering the two, with "don't ask again"; File ▸
/// Settings ▸ Snapshot changes it later. Persisted as a string in the session file.
///
/// ⭐Why a choice at all: "Snapshot" used to be a silent full export at the Export dialog's last
/// settings. Field case 2026-09-12: a camera-icon press on a 4.4e21× view with 5K×ss4 EXR
/// remembered from a tour render started a 1.7e15-step export on the main thread — seven minutes of
/// "Not Responding" and then a device loss. A camera icon promises a capture of what is on screen;
/// the full render is the other, expensive thing, and the user should pick it knowingly.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum SnapshotMode {
    #[default]
    Ask,
    /// Save the central view exactly as shown, at screen resolution (a window screenshot cropped
    /// to the fractal panel — zero render work, WYSIWYG including overlays).
    Screen,
    /// A full export at the Export dialog's settings (size, supersampling, format), in the
    /// background with progress and cancel in File ▸ Export image…
    Render,
}

impl SnapshotMode {
    pub(crate) const ALL: [SnapshotMode; 3] = [SnapshotMode::Ask, SnapshotMode::Screen, SnapshotMode::Render];
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            SnapshotMode::Ask => "ask",
            SnapshotMode::Screen => "screen",
            SnapshotMode::Render => "render",
        }
    }
    /// Unknown spellings (a newer file, a hand edit) fall back to asking — the only value that
    /// cannot silently do the expensive thing.
    pub(crate) fn from_str(s: &str) -> Self {
        match s {
            "screen" => SnapshotMode::Screen,
            "render" => SnapshotMode::Render,
            _ => SnapshotMode::Ask,
        }
    }
    /// The choice's name in the language in use.
    pub(crate) fn label(self) -> String {
        match self {
            SnapshotMode::Ask => tr!(snapshot_mode_ask),
            SnapshotMode::Screen => tr!(snapshot_mode_screen),
            SnapshotMode::Render => tr!(snapshot_mode_render),
        }
    }
}

/// Compose a polar center entry — `x0, y0` offset plus radius `r` at angle `θ` — into the pair of
/// REAL coordinate EXPRESSIONS the Go-to evaluator already understands: `re = x0 + r·cos θ`,
/// `im = y0 + r·sin θ`, with `θ` converted to radians for the unit. The fields may themselves be
/// expressions (`r = 1/2`), so each is parenthesised; empty fields read as 0. The math lives in the
/// one evaluator (no duplicate trig here) — this only builds the string it evaluates, which is what
/// keeps the grammar small and total while the UI stays discoverable.
pub(crate) fn compose_polar(x0: &str, y0: &str, r: &str, theta: &str, unit: AngleUnit) -> (String, String) {
    // Parenthesise a field, or read empty as 0 — so a blank offset or a `1/2` radius both compose.
    let f = |s: &str| -> String {
        let t = s.trim();
        if t.is_empty() { "0".to_string() } else { format!("({t})") }
    };
    let theta_rad = match unit {
        AngleUnit::Radians => f(theta),
        AngleUnit::Degrees => format!("{}*pi/180", f(theta)),
        AngleUnit::Turns => format!("{}*tau", f(theta)),
    };
    let re = format!("{} + {}*cos(({}))", f(x0), f(r), theta_rad);
    let im = format!("{} + {}*sin(({}))", f(y0), f(r), theta_rad);
    (re, im)
}

/// Polar entry is checked FIELD BY FIELD before it is composed, so a mistake is reported as
/// "r: … (at character 3)" — a position in what the user typed — and never as a position inside
/// the composed `(x0) + (r)*cos(((θ))*pi/180)` string they never saw. An empty field reads as 0
/// (see [`compose_polar`]) and is not an error. `None` means every field evaluates.
pub(crate) fn polar_field_error(x0: &str, y0: &str, r: &str, theta: &str) -> Option<String> {
    let mut lines = Vec::new();
    for (label, text) in [("x0", x0), ("y0", y0), ("r", r), ("θ", theta)] {
        if text.trim().is_empty() {
            continue;
        }
        if let Err(e) = fractadyne_core::parse_real_expr(text, 64) {
            lines.push(format!("{label}: {e}"));
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The Go-to dialog's verdict when a jump cannot be made: one line per input that failed, each
/// naming the field and quoting the evaluator's reason (which carries the character position) —
/// so the message says WHAT to fix, where "Invalid input" used to make the user guess. `zoom` is
/// the zoom text when THAT failed, `None` when it read fine.
fn goto_error_message(
    re: Option<&fractadyne_core::ExprError>,
    im: Option<&fractadyne_core::ExprError>,
    zoom: Option<&str>,
) -> String {
    let mut lines = Vec::new();
    if let Some(e) = re {
        lines.push(tr!(app_goto_error_re, error = e.to_string()));
    }
    if let Some(e) = im {
        // Only Im can be refused for HAVING an imaginary part (a complex value in Re is the
        // whole-value form and is accepted), so the fix is specific and worth stating.
        if e.pos.is_none() && e.reason.contains("imaginary part") {
            lines.push(tr!(app_goto_error_im_real, error = e.to_string()));
        } else {
            lines.push(tr!(app_goto_error_im, error = e.to_string()));
        }
    }
    if let Some(z) = zoom {
        let z = z.trim();
        lines.push(if z.is_empty() {
            tr!(app_goto_error_zoom_empty)
        } else {
            tr!(app_goto_error_zoom, zoom = format!("{z:?}"))
        });
    }
    if lines.is_empty() {
        // Unreachable by construction (a failed jump has at least one failed input); kept so the
        // dialog can never show an empty verdict.
        return tr!(app_goto_error_invalid);
    }
    lines.join("\n")
}

/// A view center entered as an EXPRESSION rather than a fixed decimal — kept so the exact point can
/// be RE-DERIVED to whatever precision a deeper zoom demands. A saved decimal is capped at the digits
/// it was written with; `-0.5 + 0.25*cos(pi/4)` is not, so it stays exact at any depth. Dropped the
/// moment the center is moved off the expression's point (a pan, drag, or feature jump), detected by
/// comparing the live center to the value this last produced — no need to instrument every move site.
pub(crate) struct CenterExpr {
    re: String,
    im: String,
    /// The last values this expression produced — equal to the viewport center until the user moves
    /// it (a pure zoom leaves the center untouched; a pan/jump replaces it).
    res_re: fractadyne_core::BigFloat,
    res_im: fractadyne_core::BigFloat,
    /// The working precision `res_*` were derived at; re-derived when the view comes to need more.
    prec: usize,
}

impl CenterExpr {
    /// Keep the entered expression strings alongside the center they resolved to — but only if at
    /// least one field is a genuine expression, since a pair of plain decimals cannot gain precision
    /// and is not worth preserving. `res_*` are the LIVE viewport center (not a re-parse), so the
    /// on-point check ([`FractadyneApp::refresh_center_expr`]) matches immediately.
    pub(crate) fn capture(
        re: &str,
        im: &str,
        res_re: fractadyne_core::BigFloat,
        res_im: fractadyne_core::BigFloat,
        prec: usize,
    ) -> Option<Self> {
        let (re, im) = (re.trim(), im.trim());
        if fractadyne_core::is_decimal_literal(re) && fractadyne_core::is_decimal_literal(im) {
            return None;
        }
        Some(CenterExpr { re: re.to_string(), im: im.to_string(), res_re, res_im, prec })
    }

    /// Reconstruct from a loaded `.fdn`: the expression strings plus the anchor they resolved to at
    /// the view's precision. Any saved offset has already been folded into the live center by the
    /// caller, so `res_*` are the ANCHOR — an on-point check then reads true only when the file was
    /// saved right on the point (zero offset), which is exactly when a deeper zoom should re-derive.
    pub(crate) fn loaded(
        re: String,
        im: String,
        res_re: fractadyne_core::BigFloat,
        res_im: fractadyne_core::BigFloat,
        prec: usize,
    ) -> Self {
        CenterExpr { re, im, res_re, res_im, prec }
    }
}

/// Diameter of the precision reticle, in physical pixels. Kept modest: it is rendered live at the
/// post-click magnification, and it has to be cheap enough to follow a moving cursor.
const RETICLE_PX: u32 = 224;

/// How many frames at the opening of a glide report what was actually presented
/// ([`Perf::glide_probe_left`]) — about a third of a second at 60 fps, which is the window the
/// "goes black when pressing space" report is about.
const GLIDE_PROBE_FRAMES: u32 = 20;

/// How much of the hand's movement the reticle's aim point takes while Shift is held: a quarter, so
/// aiming is 4× finer than the cursor.
///
/// ⛔**The OS pointer speed is not ours to change.** The 2026-09-17 pass asked to "slow mouse
/// acceleration when the reticle is shown", and the literal reading — `SystemParametersInfo` with
/// `SPI_SETMOUSESPEED` — is a machine-wide setting belonging to the user's desktop, which an app
/// must not reach into for its own convenience (and would leave altered if we crashed while it was
/// held). What actually needs to slow down is the AIM, not the cursor, so the aim is mapped from
/// the cursor instead: `aim = anchor + (cursor − anchor) × GAIN`, re-anchored each time Shift goes
/// down. ⭐Absolute rather than accumulated on purpose — an integrating version drifts away from
/// the hand and can never be walked back, while this one is exactly reversible: return the cursor
/// to where Shift was pressed and the aim returns with it.
const RETICLE_AIM_GAIN: f32 = 0.25;

/// What part of the reticle's crosshair a pixel belongs to. `Core` and `Outline` take OPPOSITE
/// inks, so the mark contrasts with its own edge as well as with the fractal under it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ReticleMark {
    None,
    Core,
    Outline,
}

/// Classify one reticle pixel, at `(dx, dy)` from the center in physical pixels, against a reticle
/// of radius `r`. Four arms that stop short of the center, plus a ring marking the exact point.
///
/// ⭐**The arms stop at `GAP` so the pixel under test is never painted over.** The whole purpose of
/// the reticle is to show what is at that point; a crosshair that covers it defeats the feature.
/// The ring is what marks it, which is also why the ring is worth having at all.
fn reticle_mark(dx: f32, dy: f32, r: f32) -> ReticleMark {
    const GAP: f32 = 9.0; // arms start here
    const RING: f32 = 5.0; // radius of the ring around the exact point
    const CORE: f32 = 1.0; // half-thickness of the mark (≈2 px wide)
    const EDGE: f32 = 2.2; // half-thickness including the contrast outline
    let end = (r - 10.0).max(GAP + 4.0); // stop short of the rim stroke
    let (ax, ay) = (dx.abs(), dy.abs());
    let d = (dx * dx + dy * dy).sqrt();
    // An arm runs `along` one axis and is thin `across` the other; `t` widens it in BOTH
    // directions, so the tips and the gap ends get an outline cap too rather than a bare cut.
    let arm = |along: f32, across: f32, t: f32| {
        along >= GAP - t && along <= end + t && across <= t
    };
    let hit = |t: f32| arm(ax, ay, t) || arm(ay, ax, t) || (d - RING).abs() <= t;
    if hit(CORE) {
        ReticleMark::Core
    } else if hit(EDGE) {
        ReticleMark::Outline
    } else {
        ReticleMark::None
    }
}

#[cfg(test)]
#[path = "../tests/unit/reticle_mark_tests.rs"]
mod reticle_mark_tests;

/// What the draw phase saw under the cursor, for the update phase to render a reticle from.
#[derive(Clone)]
struct ReticleAt {
    /// Full-precision complex point under the cursor. An f64 center is useless past ~1e240×, and
    /// the whole point of this feature is aiming at depth.
    cx: fractadyne_core::BigFloat,
    cy: fractadyne_core::BigFloat,
    /// Magnification to render the reticle AT — the view's, times the click factor, so what the
    /// reticle shows is literally what the click is about to give you.
    log2mag: f64,
    precision: usize,
    /// The AIM point in egui points — the damped position the click will take, which the bubble is
    /// placed beside and the connector line runs to.
    screen: egui::Pos2,
    /// Where the hand actually is. Kept separately because [`RETICLE_AIM_GAIN`] holds the two
    /// apart, and a magnifier that does not show the user which of the two it obeys is a trap.
    cursor: egui::Pos2,
}

/// A nucleus solve started by a snapping click-to-zoom. Deliberately NOT [`FeatureSolve`]: that one
/// is owned by the Go-to dialog, is abandoned when the dialog closes, and writes its failures into
/// the dialog's message line. A click has no dialog to report into and must never block, so it gets
/// its own channel and fails silently — the user keeps the view the click gave them, which is a
/// perfectly good answer, just not a snapped one.
struct SnapSolve {
    rx: std::sync::mpsc::Receiver<Option<fractadyne_core::Nucleus>>,
    /// The view the click landed on. If the user has moved since, the answer is stale and is
    /// dropped rather than yanking them somewhere they have already left.
    at_sig: u64,
    started: Instant,
}

/// A feature solve (Go-to ▸ nearest minibrot / Misiurewicz) running OFF the UI thread.
///
/// ⭐These are arbitrary-precision Newton solves whose cost grows with depth, and at depth they
/// are not "slow", they are *seconds to minutes*: a field report at 2.63e58899× (precision 195,724
/// bits) froze the window hard enough for Windows to paint "(Not Responding)" on the title bar. A
/// modal that stops repainting cannot even show progress, so the work has to leave the UI thread.
///
/// The worker runs only the pure `fractadyne-core` calls; everything that needs `&self` — the
/// Newton-Raphson zoom target, the label, the navigation — happens on the main thread when the
/// result arrives.
struct FeatureSolve {
    rx: std::sync::mpsc::Receiver<FeatureOutcome>,
    started: Instant,
    /// The zoom the user asked to land at, carried across so the reply does not have to re-parse.
    zoom_to: Option<f64>,
    /// Set when the requested depth is past what the solver can express, so the reply can say so
    /// instead of navigating to a depth the answer is not accurate for.
    depth_capped: Option<f64>,
    /// The formula the search ran against, so the reply sizes the atom with the same family it was
    /// found in rather than with whatever is selected when it lands.
    formula: u32,
    /// Whether the Go-to dialog is waiting for this answer.
    ///
    /// ⛔**A solve with no dialog must not be judged by the dialog's state.** `poll_feature_solve`
    /// abandons a solve whose dialog has closed — correct for a dialog request, and fatal for the
    /// `M` key, whose request never opens one: the answer was dropped on arrival, every time, with
    /// no jump and no message. It also decides where a FAILURE goes, since there is no message line
    /// to write into when nobody opened the dialog.
    from_dialog: bool,
}

/// What a [`FeatureSolve`] worker computed.
enum FeatureOutcome {
    Nucleus(Option<fractadyne_core::Nucleus>),
    Misiurewicz {
        /// The pair used: detected from the orbit when the user left the boxes blank.
        k: u32,
        p: u32,
        /// Whether that pair was auto-detected (so the UI can fill the boxes in).
        detected: bool,
        outcome: Result<fractadyne_core::Misiurewicz, fractadyne_core::MisiurewiczMiss>,
    },
    /// Auto-detection found no pair at all, so there was nothing to solve for.
    NoPairDetected,
}

/// State of the "Go to location" dialog (transient — not persisted). One of the field groups
/// (from the completed refactor) that break up the flat `FractadyneApp` struct.
#[derive(Default)]
struct GotoDialog {
    open: bool,
    x: String,
    y: String,
    zoom: String,
    msg: Option<String>,
    /// Polar entry mode: the center is composed from `x0, y0 + r∠θ` instead of typed as x/y. The
    /// `x`/`y` fields above still receive the resolved expression on Go, so Copy / apply are unchanged.
    polar: bool,
    polar_x0: String,
    polar_y0: String,
    polar_r: String,
    polar_theta: String,
    polar_unit: AngleUnit,
    /// Feature-finder inputs (parameterized "go to feature").
    feat_kind: FeatureKind,
    feat_k: String,
    feat_p: String,
}

/// State of the "Share location" (`.fdn`) dialog (transient).
#[derive(Default)]
struct ShareDialog {
    open: bool,
    text: String,
    msg: Option<String>,
    /// Embed a thumbnail of the view. ⭐ON by default: the whole reason to want one is a folder
    /// of deep locations you cannot tell apart, and that is the default situation, not an
    /// advanced one. Off is for someone who wants a small file or a pasteable-in-a-chat one.
    include_thumb: bool,
}

/// Benchmark-configuration dialog state (transient).
struct BenchConfig {
    standard: bool,
    res: BenchRes,
    depth: BenchDepth,
    burnin: bool,
    passes: u32,
}

impl Default for BenchConfig {
    fn default() -> Self {
        Self {
            standard: true,
            res: BenchRes::P1080,
            depth: BenchDepth::Standard,
            burnin: false,
            passes: 10,
        }
    }
}

/// State for the "Render script…" dialog and the render it launches.
///
/// The render runs as a CHILD PROCESS (`--render-tour`), not on a thread: a tour render mutates
/// app state per frame — viewport, fractal, iteration budget — so moving it to a worker would mean
/// extracting all of that first. A separate process also gets its own GPU device, which matters
/// here specifically: a deep tour render is the heaviest thing this app does, and the failure mode
/// on record is losing the device. In a child, that kills the render and leaves the editor alive.
pub(crate) struct TourRenderUi {
    pub(crate) open: bool,
    /// The tour, captured when the dialog opens: its script, name, length in seconds and chapters.
    /// ⚠Read from the player on every frame, the dialog closed itself the moment the player did
    /// — with a render still running and its menu item disabled until a tour was played again —
    /// and the UI walk, which plays no tour, photographed an empty screen and passed.
    pub(crate) script: Option<std::path::PathBuf>,
    pub(crate) tour_name: String,
    pub(crate) total: f64,
    pub(crate) chapters: Vec<(String, f64, f64)>,
    pub(crate) out: String,
    pub(crate) prefix: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Size dropdown is on "Custom…" — see `ExportState::custom_size` for why it is sticky.
    pub(crate) custom_size: bool,
    pub(crate) fps: f64,
    pub(crate) ss: u32,
    /// 0 = the whole tour; otherwise 1-based into the script's `[[segment]]` chapters.
    pub(crate) segment: usize,
    pub(crate) mp4: bool,
    pub(crate) overwrite: bool,
    /// Keep frames already on disk and render only what's missing (`--resume`).
    pub(crate) resume: bool,
    /// Render order (`--order`): sequential (the default), progressive (keyframes first, then the
    /// largest gaps bisected — the whole tour previewed early) or deepest first.
    pub(crate) order: crate::scripting::FrameOrder,
    /// Render on every graphics card of this machine (`--gpus all`, `farm::local`). Offered only
    /// when `cards` (counted by a `--list-adapters` child when the dialog opens) is two or more.
    pub(crate) all_gpus: bool,
    pub(crate) cards: Option<usize>,
    pub(crate) cards_rx: Option<std::sync::mpsc::Receiver<usize>>,
    /// Latest line from the child (its "frame N/M …" progress), and the finished-run summary.
    pub(crate) progress: String,
    /// `(done, planned)` parsed from the latest progress line — drives the progress BAR; the raw
    /// line stays underneath for the elapsed/left/fps detail. `None` until the first frame line
    /// (or when a line doesn't parse — the bar simply holds its last state).
    pub(crate) progress_frames: Option<(u64, u64)>,
    /// First error line the child wrote to stderr — the reason a render stopped.
    pub(crate) error: Option<String>,
    pub(crate) status: Option<String>,
    pub(crate) child: Option<std::process::Child>,
    pub(crate) rx: Option<std::sync::mpsc::Receiver<crate::ui::tour_render::RenderLine>>,
}

impl Default for TourRenderUi {
    fn default() -> Self {
        Self {
            open: false,
            script: None,
            tour_name: String::new(),
            total: 0.0,
            chapters: Vec::new(),
            out: "frames".to_string(),
            prefix: String::new(),
            width: 1920,
            height: 1080,
            custom_size: false,
            fps: 30.0,
            ss: 2,
            segment: 0,
            mp4: false,
            overwrite: true,
            resume: false,
            order: crate::scripting::FrameOrder::Sequential,
            all_gpus: false,
            cards: None,
            cards_rx: None,
            progress: String::new(),
            progress_frames: None,
            error: None,
            status: None,
            child: None,
            rx: None,
        }
    }
}

/// Per-view cached perturbation reference orbit (arbitrary precision).
///
/// ⭐`Clone` is cheap — the orbit is an `Arc` — and exists so `--selftest` can SNAPSHOT the
/// cache around a check that has to perturb it. Clearing it instead leaked into the live-budget
/// checks, which key their chunk progression on the orbit identity.
#[derive(Clone)]
struct RefCache {
    ref_pt: Option<[fractadyne_core::BigFloat; 2]>,
    /// What the reference was built for (`RecomputeResult::custom`: a custom formula's values, else
    /// 0). With `VALUE_REFRESH` it outlives a change of the values set, so it has to say
    /// (`render::value_refresh`).
    ref_values: u64,
    orbit: std::sync::Arc<Vec<[f32; 4]>>,
    orbit_len: u32,
    /// A Julia view's critical orbit, built with `orbit` (`render::critical_orbit`); empty otherwise.
    crit: std::sync::Arc<Vec<[f32; 4]>>,
    /// With the masses' momentum, the velocity beside each of `orbit`'s samples (design/masses.md
    /// §17), built with it; empty otherwise.
    masses_v: std::sync::Arc<Vec<[f32; 4]>>,
    /// Bumped whenever `orbit` changes (tells the GPU to re-upload).
    orbit_id: u64,
    /// Precision / iteration count the cached orbit was computed at.
    orbit_prec: usize,
    orbit_iter: u32,
    /// True while the cached orbit is a TRUNCATED (coarse) reference from a progressive cold start —
    /// the render caps iterations to its length so it never rebases past it. Cleared when the full
    /// reference installs.
    partial: bool,
    /// Full-precision running state at the end of the cached orbit (`Z`, `Z_prev`, escaped flag), so a
    /// deeper rebuild at the SAME reference point can EXTEND this orbit instead of recomputing every
    /// step — the deep-dive reuse win (the bignum orbit build dominates a deep frame). `None` only
    /// on a cold start: every built orbit carries one, including those the on-disk cache restores.
    orbit_tail: Option<fractadyne_core::OrbitTail>,
    /// When the orbit was last recomputed (throttles refresh during interaction).
    last_recompute: Option<Instant>,
    /// Cached series-approximation skip + coefficients for this reference, and the
    /// `(orbit_id, eff_iter)` it was computed for (recompute only when that changes — the
    /// bignum coefficient iteration is as costly as the reference orbit itself).
    sa: fractadyne_core::SeriesSkip,
    /// The worst-case log₂ |δc| `sa` was validated for at its build (`render::sa_log2_max_dc`:
    /// the reference's offset from the build view's center plus its half-diagonal); `NEG_INFINITY`
    /// without a series. A view that asks more of it is refused it (`render::series_fits`).
    sa_log2_dc: f64,
    /// Whether `sa` keeps to the orbit's shape's cap at `sa_log2_dc` (`fractadyne_core::shape_series_holds`,
    /// coloring plan F3): a frame that accumulates the shape takes the series only then.
    sa_shape_ok: bool,
    sa_key: (u64, u32),
    /// THE RENORMALIZED STEP for this orbit (set with it at install; `None` = off).
    rn: Option<fractadyne_core::RenormStep>,
    /// Cached BLA tree (GPU-packed) for this reference, the `orbit_id` it was built for, and the
    /// `log2` of the worst-case `|δc|` (`dc_max`) it was built with. Rebuilt only when the orbit
    /// changes or the view zooms out enough that a larger `dc_max` is needed — so BLA doesn't pay a
    /// per-frame tree rebuild (panning within a reference reuses it). Empty = none/not built.
    bla: std::sync::Arc<Vec<[f32; 4]>>,
    bla_id: u64,
    bla_dc_max_log2: f64,
    /// Stripe-average frequency the cached BLA tree's `agg_stripe` lane was built with. Stripe's
    /// aggregate is frequency-specific, so the tree is rebuilt when the live frequency drifts from
    /// this (only while the stripe method is active). `NEG_INFINITY` = never built / unknown.
    bla_stripe_freq: f64,
    /// Stripe tail's α the cached tree's `agg_stripe` lane was built with (0 = the plain sum, see
    /// `fractadyne_core::merge_stripe`): rebuilt or patched when the tail or its length changes.
    bla_stripe_tail: f64,
    /// The trap (shape and placement) the cached BLA tree's `agg_trap` lane was built with. The
    /// trap aggregate is the trap's own, so the tree is patched when the live trap changes (only
    /// while the trap is accumulated). `None` = never built / unknown.
    bla_trap: Option<Trap>,
    /// View (center + log2 magnification) the last PERTURBATION frame was rendered at (or the pin or
    /// worker frame adopted since). A freeze uses this to zoom-reproject the frozen frame —
    /// scaling/panning it to follow the dive until a fresh reference lands (see `build_params`) —
    /// unless a direct frame has drawn the texture since ([`Self::drawn_view`]). `None` until the
    /// first real render.
    frozen_center: Option<[fractadyne_core::BigFloat; 2]>,
    frozen_l2: f64,
    /// …and its rotation (design/view-rotation.md): a held frame at another angle than the view is
    /// shown turned by the difference (`frame_plan::hold_turn`).
    frozen_rot: f64,
    /// The view a DIRECT frame last drew the texture at, until a perturbation frame, a pin or a
    /// worker frame is latched over it. Apart from `frozen_*`, which also paces the reuse hold, the
    /// pins and the refresh clock, so a direct frame moves none of it; without this a held picture
    /// was placed by the last DEEP frame's view whatever had been drawn since (2026-11-29).
    direct_view: Option<DrawnView>,
    /// The values of a custom formula the last picture drawn is of (`CustomShader::picture`; 0: no
    /// custom formula), taken wherever its view is, a direct frame's too. `None`: not known. There
    /// is none yet, or it is the second graphics card's. Only recorded (`render::value_refresh`).
    shown_values: Option<u64>,
    /// When the frozen frame was rendered — ages the reuse-hold so a SLOW dive still refreshes
    /// real detail on a time floor (`REFRESH_MAX_SECS`), not just every `REFRESH_OCTAVES` of zoom.
    frozen_at: Option<Instant>,
    /// log2(units-per-pixel) of THIS DEVICE's last refresh — the resize-invariant ZOOM signal the
    /// time floor gates on (`log2mag` follows the window height, so a resize drifts it without any
    /// zoom; re-iterating an un-zoomed held frame on every resize tick caused the "squashed
    /// resize" judder). Part of the local refresh clock below: a worker frame leaves it.
    frozen_upp_l2: f64,
    /// The CAPTURE frame of the frame on screen (`frame_idx` of the params it was rendered from):
    /// a real frame's own, a pin's start, a worker frame's ticket (`motion_worker`).
    frozen_frame: u64,
    /// log2 of the frame on screen's texels across the panel's width (resolution × ss over the
    /// panel), and whether it came from the second GPU: with `frozen_l2`, what `frame_quality`
    /// compares a worker frame or a pin against (`motion_worker`).
    frozen_res: f64,
    frozen_by_worker: bool,
    /// THIS DEVICE's last refresh, view and time: the reuse hold's refresh clock. The same as
    /// `frozen_l2`/`frozen_at` except that a worker frame does not move it, so the window's own
    /// refreshes keep their cadence while the worker's interleave (`motion_worker`).
    local_l2: f64,
    local_at: Option<Instant>,
    /// Octaves the view has zoomed IN past the cached BLA's validity (recomputed each frame in
    /// `build_params`; 0 when not in the deep floatexp regime). This is the "reference pipeline is
    /// behind the dive" signal — script playback reads it to DILATE the tour clock (slow the dive)
    /// instead of zooming into an ever-staler reprojection (the deep-dive monocolor blur).
    last_depth_lag: f64,
    /// The reference is truncated (`partial`) below the iterations this view asks for, and only a
    /// SETTLED view may grow it (`render::live_orbit_cap`), or a dive holding still for it
    /// (`render::holding_for_reference`): pixels are clamped short of their escape, so a frame can
    /// read all-interior over real detail. Recomputed each frame beside `last_depth_lag`; the
    /// autopilot reads it before calling a blank view a dead end.
    growth_deferred: bool,
}

/// Where a picture was drawn: its center, its magnification (log2) and its angle.
#[derive(Clone, PartialEq)]
struct DrawnView {
    center: [fractadyne_core::BigFloat; 2],
    l2: f64,
    rot: f64,
}

impl RefCache {
    /// The view the last picture was drawn at, whichever arithmetic drew it: what every held
    /// picture is placed by (`FractadyneApp::place_held`). `None` before the first.
    fn drawn_view(&self) -> Option<DrawnView> {
        self.direct_view.clone().or_else(|| {
            let center = self.frozen_center.clone()?;
            Some(DrawnView { center, l2: self.frozen_l2, rot: self.frozen_rot })
        })
    }

    /// Has anything been drawn ([`Self::drawn_view`])?
    fn has_drawn(&self) -> bool {
        self.direct_view.is_some() || self.frozen_center.is_some()
    }
}

impl Default for RefCache {
    fn default() -> Self {
        Self {
            ref_pt: None,
            ref_values: 0,
            orbit: std::sync::Arc::new(Vec::new()),
            orbit_len: 0,
            crit: std::sync::Arc::new(Vec::new()),
            masses_v: std::sync::Arc::new(Vec::new()),
            orbit_id: 0,
            orbit_prec: 0,
            orbit_iter: 0,
            partial: false,
            orbit_tail: None,
            last_recompute: None,
            sa: fractadyne_core::SeriesSkip::NONE,
            sa_log2_dc: f64::NEG_INFINITY,
            sa_shape_ok: true,
            rn: None,
            sa_key: (u64::MAX, u32::MAX),
            bla: std::sync::Arc::new(Vec::new()),
            bla_id: u64::MAX,
            bla_dc_max_log2: f64::NEG_INFINITY,
            bla_stripe_freq: f64::NEG_INFINITY,
            bla_stripe_tail: f64::NEG_INFINITY,
            bla_trap: None,
            frozen_center: None,
            frozen_l2: 0.0,
            frozen_rot: 0.0,
            direct_view: None,
            shown_values: None,
            frozen_at: None,
            frozen_upp_l2: 0.0,
            frozen_frame: 0,
            frozen_res: 0.0,
            frozen_by_worker: false,
            local_l2: 0.0,
            local_at: None,
            last_depth_lag: 0.0,
            growth_deferred: false,
        }
    }
}

/// A saved view (bookmark). `meta` is the same key=value view-metadata blob used by
/// exports, restorable via `load_view_metadata`.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
struct Bookmark {
    name: String,
    meta: String,
    /// Thumbnail id — a small PNG preview lives at `bookmark_thumbs/<thumb>.png`. Empty when
    /// none (older bookmarks, or the render hasn't happened yet).
    #[serde(default)]
    thumb: String,
}

/// Remove bookmark `i`, returning the thumbnail id whose file must now be deleted (`None` when
/// the index is stale or the bookmark had no thumbnail yet).
///
/// Split out of the dialog because the index comes from a DRAWN ROW, and a row index outliving
/// its list is the ordinary way this goes wrong: the old code indexed `self.bookmarks[i]`
/// directly, so a stale index would have panicked rather than been ignored. Returning the
/// thumbnail id rather than deleting the file here keeps the list surgery pure and testable
/// while leaving exactly one caller responsible for the file system.
#[cfg(test)]
#[path = "../tests/unit/bookmark_thumb_crop.rs"]
mod bookmark_thumb_crop;

/// The screenshot crop for a bookmark thumbnail: the central-panel rect clamped into the shot,
/// falling back to the WHOLE shot when the rect is degenerate. The fallback is the pin against
/// the 1x1 class: before 0.2.41-beta.3 a dual-view session never wrote `central_rect_px`, and
/// the old inline clamp turned [0,0,0,0] into a 1x1 crop of the window's top-left chrome pixel
/// -- an invisible thumbnail. A whole-window thumb is imperfect; a 1x1 one is a lie.
fn thumb_crop(rect: [u32; 4], iw: u32, ih: u32) -> (u32, u32, u32, u32) {
    let [cx, cy, cw, chh] = rect;
    if cw == 0 || chh == 0 || iw == 0 || ih == 0 {
        return (0, 0, iw.max(1), ih.max(1));
    }
    let x0 = cx.min(iw.saturating_sub(1));
    let y0 = cy.min(ih.saturating_sub(1));
    (x0, y0, cw.min(iw - x0).max(1), chh.min(ih - y0).max(1))
}

/// What identifies a bookmark while a thumbnail capture is in flight: its name and its view. Its
/// index moves when another bookmark is deleted or merged in (review finding 17).
type BookmarkKey = (String, String);

fn bookmark_key(b: &Bookmark) -> BookmarkKey {
    (b.name.clone(), b.meta.clone())
}

/// Where the bookmark `k` is in `list` now.
fn bookmark_index(list: &[Bookmark], k: &BookmarkKey) -> Option<usize> {
    list.iter().position(|b| b.name == k.0 && b.meta == k.1)
}

/// Whether `id` can name a thumbnail file: the app's own ids are digits and a dash. Anything else —
/// a hand-edited or damaged bookmarks file — must never become a path, or deleting the bookmark
/// would delete `..\..\x.png` (review finding 19).
fn sane_thumb_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A library file of `[[key]]` entries read at startup: every entry that reads, and — when the file
/// did not read whole (an entry that does not, bytes that are not UTF-8, or not TOML at all) — a
/// copy of it kept beside it (`<name>.unreadable.toml`) before any save can replace it, and the
/// notice for the user: `partial(dropped)` or `unreadable()`, with where the copy is.
///
/// ⛔Review finding 1 (2026-11-16): bookmarks and gradients were read `.ok()…unwrap_or_default()`,
/// so one entry missing a field, or one byte an editor saved in the system's code page, read as an
/// EMPTY library — and the next bookmark added replaced the user's whole file with that one.
///
/// A file that exists but cannot be read at all right now (locked) reads as empty and is left
/// alone: nothing is lost, because each save merges with the file as it is then, and refuses to
/// write over a file it cannot read.
fn load_library<T: serde::de::DeserializeOwned>(
    path: Option<std::path::PathBuf>,
    key: &str,
    partial: impl Fn(usize) -> String,
    unreadable: impl Fn() -> String,
) -> (Vec<T>, Option<String>) {
    let Some(path) = path else {
        return (Vec::new(), None);
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Vec::new(), None),
        Err(e) => {
            crate::diag::log_line("start", &format!("{} could not be read now ({e}); left as it is", path.display()));
            return (Vec::new(), None);
        }
    };
    let (text, lossy) = fractadyne_state::durable::text_of(&bytes);
    let (entries, notice) = match fractadyne_state::durable::salvage_entries::<T>(&text, key) {
        Some((entries, 0)) => (entries, None),
        Some((entries, dropped)) => (entries, Some(partial(dropped))),
        None => (Vec::new(), Some(unreadable())),
    };
    if notice.is_none() && !lossy {
        return (entries, None);
    }
    let kept = fractadyne_state::durable::keep_copy(&path, "unreadable");
    crate::diag::log_line(
        "start",
        &format!(
            "{} did not read whole{}: {} entries kept; the file as it was {}",
            path.display(),
            if lossy { " (not UTF-8)" } else { "" },
            entries.len(),
            match &kept {
                Ok(k) => format!("is kept as {}", k.display()),
                Err(e) => format!("could NOT be copied aside ({e})"),
            }
        ),
    );
    let notice = match (notice, &kept) {
        (Some(n), Ok(k)) => Some(format!("{n} {}", tr!(app_state_kept, path = k.display().to_string()))),
        (n, _) => n,
    };
    (entries, notice)
}

/// What each library file held when this copy of the app last read or wrote it: the base of the
/// three-way merge each save does with the file on disk (`fractadyne_state::durable::merge3`), so
/// two running copies do not erase each other's bookmarks, gradients or formulas (finding 16).
#[derive(Default)]
pub(crate) struct LibraryBase {
    bookmarks: Vec<Bookmark>,
    gradients: Vec<SavedGradient>,
    pub(crate) formulas: Vec<formula_library::SavedFormula>,
}

impl LibraryBase {
    pub(crate) fn clear(&mut self) {
        *self = LibraryBase::default();
    }
}

pub(crate) fn take_bookmark(list: &mut Vec<Bookmark>, i: usize) -> Option<String> {
    if i >= list.len() {
        return None;
    }
    let b = list.remove(i);
    (!b.thumb.is_empty()).then_some(b.thumb)
}

/// TOML wrapper for the bookmarks file (`[[bookmark]]` array).
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct BookmarkFile {
    #[serde(default)]
    bookmark: Vec<Bookmark>,
}

/// One entry in the user's gradient library.
///
/// ⭐**Stored as SEGMENTS, never as stops.** A stop list cannot hold a midpoint, a blend curve or
/// a hue sweep, so saving one would silently flatten exactly the gradients worth saving — the same
/// trap `custom_segments` exists to avoid. `PaletteSegment` already round-trips through a session
/// file, so the library inherits that guarantee rather than inventing a second encoding.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
struct SavedGradient {
    name: String,
    #[serde(default)]
    segment: Vec<fractadyne_state::PaletteSegment>,
    /// The tags the user gave it — words from `fractadyne_color::tags::TAGS` or their own — on top
    /// of the ones its colors earn (`tags::computed_tags`, measured, never stored). Absent in a
    /// library saved before tags, and in this build's file when there are none, so an older build
    /// reads the file as it always did.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
}

/// TOML wrapper for the gradient library (`[[gradient]]` array), beside `bookmarks.toml`.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct GradientFile {
    #[serde(default)]
    gradient: Vec<SavedGradient>,
}

/// Everything **Cancel** puts back — the gradient exactly as it stood when the editor opened.
///
/// ⚠It has to carry the palette MODE too (`use_custom`, `use_duotone`, `use_binary`): opening the
/// editor on a preset, the duotone ramp or Binary copies it in as a custom gradient, so restoring
/// only the gradient would leave the view on a custom palette the user had canceled out of.
#[derive(Clone)]
struct GradientBaseline {
    segments: Vec<fractadyne_state::PaletteSegment>,
    palette: Vec<[f32; 4]>,
    flat: bool,
    use_custom: bool,
    use_duotone: bool,
    use_binary: bool,
    name: String,
}

/// A navigation history entry (location only) for undo/redo.
#[derive(Clone)]
struct ViewSnapshot {
    cx: fractadyne_core::BigFloat,
    cy: fractadyne_core::BigFloat,
    upp: fractadyne_core::FloatExp,
    prec: usize,
    /// The view's rotation (design/view-rotation.md): undo turns the picture back too.
    rot: f64,
}

/// Navigation history for undo/redo of view changes (transient).
///
/// The stack arithmetic lives here rather than on the app, so checklist step 21 ("undo steps back
/// through the previous views; redo returns forward") can be pinned without a window or a GPU.
/// The app keeps what needs a viewport: taking a snapshot and applying one.
#[derive(Default)]
struct NavHistory {
    undo: Vec<ViewSnapshot>,
    redo: Vec<ViewSnapshot>,
    was_interacting: bool,
}

impl NavHistory {
    /// Deepest history. Snapshots hold a full-precision center, so an unbounded stack at extreme
    /// depth is a slow memory leak; 256 locations is far more than anyone backs out through.
    const LIMIT: usize = 256;

    /// Record a location, deduped against the top of the stack, and drop the redo branch.
    ///
    /// Deduping matters because this is called on every settle: without it, sitting still would
    /// fill the stack with copies of one view and Backspace would appear to do nothing. Returns
    /// whether the location was actually new.
    fn record(&mut self, snap: ViewSnapshot) -> bool {
        let dup = self
            .undo
            .last()
            .is_some_and(|t| t.upp == snap.upp && t.cx == snap.cx && t.cy == snap.cy && t.rot == snap.rot);
        if dup {
            return false;
        }
        self.undo.push(snap);
        if self.undo.len() > Self::LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }

    /// Step back one location. The CURRENT view is the top of the undo stack, so stepping back
    /// needs two entries and returns the one beneath — with one entry there is nowhere to go.
    fn undo(&mut self) -> Option<ViewSnapshot> {
        if self.undo.len() < 2 {
            return None;
        }
        let cur = self.undo.pop()?;
        self.redo.push(cur);
        self.undo.last().cloned()
    }

    /// Step forward into the branch `undo` set aside.
    fn redo(&mut self) -> Option<ViewSnapshot> {
        let s = self.redo.pop()?;
        self.undo.push(s.clone());
        Some(s)
    }
}

/// Gallery-browser dialog state (transient): open flag, scanned folder, and its entries.
#[derive(Default)]
struct GalleryState {
    open: bool,
    dir: std::path::PathBuf,
    entries: Vec<GalleryEntry>,
}

/// Export-dialog state: the dialog's options, the in-flight background export, and the persisted
/// target folder. Grouped from the former flat `export_*` fields (Phase 2a).
struct ExportState {
    open: bool,
    width: u32,
    ss: u32,
    format: ExportFormat,
    /// A JPG's quality, 1 to 100 (persisted; `--jpeg-quality`).
    jpeg_quality: u8,
    /// An AVIF's quality, 1 to 100 (persisted; `--avif-quality`).
    avif_quality: u8,
    /// A GIF's palette size, 2 to 256, and its dither (persisted; `--gif-colors`, `--gif-no-dither`).
    gif_colors: u16,
    gif_dither: bool,
    dual_mode: DualExport,
    /// Aspect ratio: "window" (match the live view) or a fixed key ("16:9", "1:1", …).
    aspect: String,
    /// The size dropdown is on "Custom…", so the width/aspect fields are shown for direct editing.
    /// Sticky rather than derived: a custom size that happens to equal a preset would otherwise
    /// snap the dialog back to preset mode mid-edit and hide the field being typed into.
    custom_size: bool,
    notes: String,
    status: Option<String>,
    /// In-flight background export; receives the final status message when done.
    /// A background export's outcome: the notice to show, as `Ok` when the file was written.
    task: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// Deep single-view export whose reference orbit is building off-thread (before the render).
    prep: Option<crate::export::ExportPrep>,
    /// An export waiting to render on the UI thread (OpenGL, `run_export_work`).
    on_ui_thread: Option<crate::export::OnUiThread>,
    /// Progress in permille (0–1000) and a cooperative cancel flag.
    progress: std::sync::Arc<std::sync::atomic::AtomicU32>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Last directory an export was saved to (persisted; defaults the Save dialog).
    last_dir: Option<std::path::PathBuf>,
    /// When the in-flight export began (deep exports: at the reference build). Drives the live
    /// "elapsed" readout and the final total-time report.
    started: Option<std::time::Instant>,
    /// Open the finished image in the system viewer once the export succeeds (persisted).
    open_after: bool,
    /// Render on every graphics card of this machine (persisted; off by default): the export's
    /// thread opens the other cards and splits the image by tile (`render_export_multi`).
    all_gpus: bool,
    /// Where the in-flight export is being written. ⭐Captured at START, not parsed back out
    /// of the status message — the message is prose for a human and its shape is free to
    /// change; the path is the fact.
    dest: Option<std::path::PathBuf>,
    /// A finished file waiting to be handed to the system viewer. ⚠The completion hook runs
    /// where there is no `egui::Context`, and `open_url` needs one, so the request parks here
    /// and the export window spends it on the next frame.
    pending_open: Option<std::path::PathBuf>,
}

/// Relief-lighting + distance-estimate-glow effect settings (mostly persisted; `de_phase` is
/// runtime animation state). Grouped from the former flat `light_*` / `de_*` fields (Phase 2a).
struct EffectsConfig {
    /// Distance-estimate relief lighting (slope shading from the derivative).
    light: bool,
    light_angle: f32,  // degrees, counterclockwise from the right (radians only for the GPU)
    light_height: f32, // relief strength (smaller = sharper)
    light_anim: bool,  // rotate the light direction over time
    /// The relief's surface and highlight (coloring plan C5): the slope from the distance, 45
    /// degrees `light_steep_px` output pixels from the set; the highlight's strength, shininess and
    /// color (drawn only with the slope from the distance).
    light_steep: bool,
    light_steep_px: f32,
    light_highlight: f32,
    light_shininess: f32,
    light_highlight_color: [f32; 3],
    /// Distance-estimate glow (contour bands near the boundary), + animation.
    de: bool,
    de_strength: f32,
    de_width: f32,
    de_anim: bool,
    de_phase: f32, // runtime (animated)
    /// Edge shading (coloring plan C3): on; toward the inside's color instead of `edge_color`;
    /// its width in output pixels, strength and curve.
    edge: bool,
    edge_inside: bool,
    edge_width: f32,
    edge_strength: f32,
    edge_curve: fractadyne_core::coloring::EdgeCurve,
    edge_color: [f32; 3],
    /// Equipotential lines (coloring plan C10): on; their spacing and width in output pixels, their
    /// strength and color.
    grid: bool,
    grid_spacing: f32,
    grid_width: f32,
    grid_strength: f32,
    grid_color: [f32; 3],
}

impl EffectsConfig {
    /// The edge shading the color pass draws (coloring plan C3).
    fn edge_shade(&self) -> fractadyne_gpu::EdgeShade {
        fractadyne_gpu::EdgeShade {
            mode: match (self.edge, self.edge_inside) {
                (false, _) => fractadyne_gpu::EDGE_OFF,
                (true, false) => fractadyne_gpu::EDGE_COLOR,
                (true, true) => fractadyne_gpu::EDGE_INSIDE,
            },
            curve: self.edge_curve.gpu_id(),
            width: self.edge_width,
            strength: self.edge_strength,
            color: self.edge_color,
        }
    }

    /// The equipotential lines the color pass draws (coloring plan C10), and the `rays` among them
    /// ([`ColoringConfig::rays`], D1).
    fn grid_lines(&self, rays: bool) -> fractadyne_gpu::GridLines {
        fractadyne_gpu::GridLines {
            on: self.grid,
            rays,
            spacing: self.grid_spacing,
            width: self.grid_width,
            strength: self.grid_strength,
            color: self.grid_color,
        }
    }

    /// The relief light's surface and highlight (coloring plan C5): the classic relief (45 degrees
    /// everywhere, no highlight) unless the slope comes from the distance.
    fn relief_light(&self) -> fractadyne_gpu::ReliefLight {
        fractadyne_gpu::ReliefLight {
            steep_px: if self.light_steep { self.light_steep_px } else { 0.0 },
            highlight: self.light_highlight,
            shininess: self.light_shininess,
            color: self.light_highlight_color,
        }
    }
}

/// Auto-zoom autopilot state (transient except `dive_log2`, which is persisted). Grouped from the
/// former flat `autopilot*` fields (Phase 2a).
struct AutopilotState {
    /// Continuously diving toward the detail-richest region.
    active: bool,
    /// Screen-fraction point (0..1) the dive is zooming about; eases onto `goal`. Carried through
    /// every zoom and pan like `goal`, so it stays on its content.
    aim: (f64, f64),
    /// Intermediate point between `goal` and `aim` (two cascaded eases keep the camera's velocity
    /// continuous through a retarget — see `autopilot::glide_step`). Carried like `aim`.
    lead: (f64, f64),
    /// The boundary point being dived toward (screen fraction), carried through every zoom and
    /// pan so it stays on its CONTENT between evaluations; `None` until the first evaluation.
    goal: Option<(f64, f64)>,
    /// Current zoom speed (nepers/s), eased toward the rate the dive wants.
    speed: f64,
    /// App-time of the last retarget to a different region (starts the cooldown).
    retarget_t: f64,
    /// App-time of the last target re-evaluation.
    eval_t: f64,
    /// True during the deep *stepped* dive (past the smooth regime) — see autopilot.rs / render.rs.
    stepping: bool,
    /// The steering cadence and pace in force this frame, recorded because the COST loop sets them
    /// (design/live-render-robustness.md U53): seconds between target re-evaluations (stretched by
    /// slow frames, `autopilot::steering_eval_interval`) and the Quality priority's zoom-speed cap,
    /// nepers/s (`INFINITY` = uncapped: Speed, or nothing measured yet). `cadence_stretched` makes
    /// the stretch a log line once per episode instead of a silent change.
    eval_interval: f64,
    speed_cap: f64,
    cadence_stretched: bool,
    /// Dive limit as log2(magnification); persisted.
    dive_log2: f64,
    /// Speed or Quality first (see `autopilot::AutopilotPriority`); persisted.
    priority: crate::autopilot::AutopilotPriority,
    /// Detail or the nearest Misiurewicz point (see `autopilot::AutopilotTarget`); persisted.
    target: crate::autopilot::AutopilotTarget,
    /// The Misiurewicz point this dive is locked onto (Misiurewicz target, once solved).
    misi: Option<crate::autopilot::MisiTarget>,
    /// The view's rotation and depth (log2 magnification) when the dive locked onto `misi`: its
    /// counter-rotation turns from there (`autopilot::misi_counter_turn`, design/view-rotation.md R4b).
    misi_turn_anchor: Option<(f64, f64)>,
    /// The off-thread search for it, while it runs; the dive holds still meanwhile.
    misi_solve: Option<crate::autopilot::MisiSolve>,
    /// App-time a hold for the reference began (`autopilot::RefWait`): the view read empty while
    /// its reference was clamped (`RefCache::growth_deferred`), so the dive holds still while the
    /// reference grows, instead of calling it a dead end. `None` = diving.
    ref_wait: Option<f64>,
    /// App-time a STEPPED dive began waiting for a frame at its depth (`autopilot::step_stalled`),
    /// and whether that wait has been logged as a stall. `None` = not waiting.
    step_wait: Option<f64>,
    step_wait_logged: bool,
}

/// Transient pointer / zoom / pan interaction state (not persisted): the in-progress zoom-box and
/// box-zoom gestures, pan reprojection, eased continuous-zoom, cursor tracking, and the per-view
/// settle-quality timers.
#[derive(Default)]
struct PointerState {
    /// In-progress Shift+drag zoom box (rubber-band → zoom to fill); `None` when not dragging.
    zoom_box: Option<ZoomBox>,
    /// Box-zoom (right-drag) start position in screen points; `None` when idle.
    box_start: Option<egui::Pos2>,
    /// Pan reprojection: accumulated device-pixel drag offset since the current pan began, and
    /// which view (0 = main/left, 1 = julia) is being panned. While a pan is pending the frozen
    /// iteration texture is translated by `pan_px` instead of re-rendered; cleared on settle.
    pan_px: egui::Vec2,
    pan_view: Option<u32>,
    /// Eased continuous-zoom velocity (log-rate per second; + = in, - = out, 0 = idle).
    zoom_vel: f64,
    /// Last cursor position over the canvas, for cursor-anchored continuous zoom.
    last_cursor: Option<egui::Pos2>,
    /// Complex coordinate under the cursor (for the status bar); `None` when off-canvas.
    pointer_complex: Option<(f64, f64)>,
    /// App-time of the last interaction, **per view** (`[0]` = main/Mandelbrot, `[1]` = Julia); each
    /// view stays at the coarse "moving" quality until `SETTLE_DELAY` after its own last change. Kept
    /// per-view so the dual view's Julia `c` cursor-drag doesn't force the Mandelbrot panel to
    /// re-render at low resolution.
    settle_t: [f64; 2],
    /// Progressive-AA settle stage, per view. On settle the anti-aliasing ramps 1×→2×→4×→… up to the
    /// chosen level over consecutive frames (each schedules the next); reset to 0 while interacting.
    settle_frame: [u32; 2],
    /// Per-view cold-start spinner debounce (see `draw_recompute_spinner`). `spin_since` = app-time
    /// the current contiguous placeholder-build streak began; `spin_last` = the last frame that view
    /// had such a build in flight (a >50 ms gap re-arms the streak). Together they impose a show-delay
    /// so a build too quick to notice never flashes the spinner. Not persisted; `[0.0; 2]` = idle.
    spin_since: [f64; 2],
    spin_last: [f64; 2],
    /// The mouse wheel's recent rate in notches a second, signed by direction (`wheel_rate_step`),
    /// and the app-time it was last advanced: the wheel zooms further per notch the faster it turns
    /// (`wheel_gain`).
    wheel_rate: f64,
    wheel_t: f64,
    /// A mass whose marker is being dragged (design/masses.md §4 point 2; `ui::masses_panel`,
    /// `mass_marker_drag`).
    mass_drag: Option<ui::masses_panel::MassDrag>,
    /// A mirror or lens being dragged (design/optics.md step 6; `ui::optics_panel`,
    /// `element_marker_drag`).
    element_drag: Option<ui::optics_panel::ElementDrag>,
}

/// How the fractal is *computed* (not colored): iteration budget + auto-scale, the perturbation
/// accelerators, continuous-zoom speed, the live work-budget, and anti-aliasing. All persisted —
/// round-trips 1:1 through `SessionState`. Grouped from the former flat compute fields (Phase 2a).
struct RenderConfig {
    /// Iteration budget ceiling.
    max_iter: u32,
    /// Auto-scale iteration count with zoom depth (else use `max_iter` as-is).
    auto_iter: bool,
    /// Series approximation (iteration-skipping) for deep Mandelbrot renders. Default on.
    series_approx: bool,
    /// Multi-reference glitch correction for exports (multi-pass, glitch-free). Default off.
    glitch_correct: bool,
    /// BLA (bilinear approximation): skips iterations throughout the orbit for deep floatexp
    /// Mandelbrot renders. Off by default while it's validated; enable to accelerate.
    use_bla: bool,
    /// Continuous-zoom speed multiplier (1.0 = default `ZOOM_RATE`).
    zoom_rate: f32,
    /// Snap zooming in (wheel and Space) toward a nearby feature (`zoom_snap`). Default on.
    snap_zoom: bool,
    /// Magnification applied per click-to-zoom click (the `click_zoom` tool). 2–100×.
    click_zoom_factor: f32,
    /// Live-render work-budget multiplier (× `WORK_BUDGET`); persisted. Higher = crisper live deep
    /// zoom (fuller resolution) at lower FPS / less GPU-watchdog margin. Exports are unaffected.
    work_budget_scale: f64,
    /// Floor on the adaptive motion resolution (0.30–1.0): the lowest fraction of native resolution
    /// a moving/frozen deep-zoom frame may shrink to. Higher caps blockiness during a continuous
    /// zoom (sharper) at the cost of frame rate. Default 0.30 (matches the old fixed floor).
    min_motion_res: f32,
    /// Prefer detail over motion smoothness while zooming: motion frames REPROJECT the last fully
    /// detailed frame (geometrically tracked — the existing freeze path) instead of re-iterating
    /// at reduced quality; the view re-renders in full when motion pauses. KF-style stepping.
    /// Default off (today's coarse-but-live motion). Stage A of the "prefer detail" mode: the
    /// settle composite is still visible as it lands; present-gating (back-buffer swap) is the
    /// follow-up stage.
    prefer_detail: bool,
    /// Settings ▸ Rendering ▸ Second graphics card: the `--list-adapters` number of another card
    /// that renders some of the settle's supersampling samples (`gpu_worker`), or empty for off (the
    /// default).
    /// Applied by `drive_worker_setting`; `--worker-gpu` overrides it.
    worker_gpu: String,
    /// Draw the elapsed-time overlay over the view (View ▸ Show timestamp, or `--show-timestamp`).
    ///
    /// ⭐It reads the SAME clock the log stamps every line with (`diag::elapsed_s`), which is the
    /// whole point: a phone video or screen capture of a live problem can be lined up against the
    /// log to the frame. Asked for by the user 2026-09-20 while chasing a pan that only shows
    /// itself in motion — "add an option to display a large timestamp on screen and use that when
    /// doing live testing to help isolate issues". Off by default.
    show_timestamp: bool,
    /// Outline the region the auto-zoom is heading into while it runs (View ▸ Show auto-zoom
    /// target, or `--show-zoom-target`): the box that fills the screen after a few more
    /// magnifications, joined corner to corner with the screen, and a ring on the steering goal.
    /// Asked for 2026-09-20 once the dive's motion at extreme depth had become hard to read. Off
    /// by default.
    show_zoom_target: bool,
    /// Supersampling / anti-alias factor (1 = off, 2 = 2×2, 3 = 3×3).
    aa: u32,
    /// Play a sound when a render/export finishes (FRACTINT played a distinct tone; user
    /// request 2026-08-16). Fires on GUI export completion, tour-render completion, and CLI
    /// `--render` — never in harnesses, which don't reach those sites (and the uitest walk is
    /// explicitly excluded where it could).
    finish_sound: bool,
}

/// A rotation drag in progress. See [`ColoringConfig::rot_drag`].
#[derive(Clone)]
struct RotDrag {
    /// Where the pointer was last frame, as a gradient position in `0..1`.
    prev: f32,
    /// Total turn since the press, **unwrapped** — so a drag can go round the ring more than once,
    /// and past the seam in either direction, without the rotation snapping back half a turn.
    accum: f32,
    /// The gradient as it was when the drag began. `accum` is applied to THIS every frame, never to
    /// last frame's result: rotating splits the segment left straddling the seam, so accumulating
    /// would split once per frame.
    base: Vec<fractadyne_state::PaletteSegment>,
}

/// How a pixel is *colored* (not animated): the active palette (preset index / custom gradient /
/// duotone / binary), the cycle-density & offset sliders, the two-color lo/hi endpoints, and the
/// coloring method + its per-method params. `palette_editor_open` / `palette_rev` are the editor's
/// transient UI + cache-invalidation companions; the rest persist via `SessionState`. (Phase 2a.)
struct ColoringConfig {
    /// Selected palette: its position in `fractadyne_color::PRESETS` in THIS build. A runtime
    /// handle only; what is saved is the preset's id (`Palette::id`) and its old number.
    palette_idx: usize,
    /// Color cycle density slider (0..1; mapped to a shader multiplier).
    cycle: f32,
    /// "Divide iterations" (`1..=ITER_DIV_MAX`, 1 = off): the Smooth method's iteration count is
    /// divided by this before coloring. See [`smooth_color_rate`].
    iter_div: u32,
    /// Palette offset slider (0..1).
    offset: f32,
    /// Custom gradient (editor): stops as `[pos, r, g, b]` (DISPLAY-space RGB). When `use_custom_palette`
    /// is set, this overrides the preset selection.
    custom_palette: Vec<[f32; 4]>,
    /// Read `custom_palette` as BANDS (flat, no interpolation) instead of gradient stops — what a
    /// Fractint `.map` import sets. See `fractadyne_color::import::MapPalette::bands`.
    custom_palette_flat: bool,
    /// A full segment gradient (a `.ggr` import), which WINS over `custom_palette` when non-empty.
    /// See `fractadyne_state::PaletteSegment` for why a stop list is not enough.
    ///
    /// ⚠**Every path that sets stops must `.clear()` this** — presets, paste, `.map`, `.ugr`,
    /// adding a stop. Leave it set and the `.ggr` keeps winning, so those edits appear to do
    /// nothing: the UI responds and the picture does not, which is the most confusing failure
    /// available. The editor also refuses to pretend, showing a "Convert to editable stops" button
    /// that says what it discards instead of silently flattening the gradient on the first click.
    custom_segments: Vec<fractadyne_state::PaletteSegment>,
    use_custom_palette: bool,
    /// Palette editor window open (transient UI).
    palette_editor_open: bool,
    /// ⭐⭐**P3′: the selection the whole editor is organized around.** Before it, every parameter
    /// of every segment was resident at once — 6 segments × 3 widgets — so nothing could be drawn
    /// large enough to read, which is what made the editor hard to use. The stop and the segment
    /// are selected separately because they are separately editable (a stop carries a color and a
    /// position; a segment carries a curve, a space and a midpoint), and clicking either one moves
    /// the other to match via `segment_for_stop`.
    /// ⚠Transient, and clamped against the live stop count on every frame — an import can shorten
    /// the gradient under a stale index.
    sel_stop: usize,
    sel_segment: usize,
    /// Which marker the pointer grabbed, for the length of one drag. `None` between drags, and set
    /// only on `drag_started` — re-hit-testing every frame would let a fast drag hand the pointer
    /// to whichever marker it swept past.
    /// ⚠⚠**Latched from the PRESS ORIGIN, not from the pointer position at `drag_started`.** See
    /// `gradient_strip::DRAG_THRESHOLD_PX`: that callback does not fire until the pointer has
    /// already moved — by an unbounded amount, since a flick covers tens of pixels in one frame —
    /// so hit-testing where it currently is grabs the neighboring stop, or, on a gradient with
    /// few widely-spaced stops, nothing at all, which cancels the drag silently. That was the
    /// reported "drag points sometimes hang up where they stop moving".
    drag_stop: Option<usize>,
    /// Which Bézier control point the pointer grabbed on the curve canvas (0 or 1), for the
    /// length of one drag. Latched from the press origin like `drag_stop`, and for the same
    /// reason.
    drag_handle: Option<u8>,
    /// A rotation drag in progress: the gradient position the pointer grabbed, and the segments as
    /// they were when it did.
    ///
    /// ⭐**A drag that grabbed no marker rotates the whole gradient** — in the bar and in the ring
    /// alike. It is a gesture that was doing nothing at all before, so it steals none, and a palette
    /// is cycled, which makes "where does the seam fall" a real question the user can only answer by
    /// moving everything at once.
    ///
    /// ⚠⚠**The baseline is why this stores the segments and not just an angle.** Each
    /// `Gradient::rotate` may split the segment left straddling the seam, so applying one small
    /// rotation per frame would split once per frame and a two-second drag would shred the gradient
    /// into hundreds of segments. Rotating the ORIGINAL by the total delta splits at most once, no
    /// matter how long the drag lasts. ⚠Latched from the PRESS ORIGIN for the same reason
    /// `drag_stop` is.
    rot_drag: Option<RotDrag>,
    /// An eyedropper pick in progress: sample the screen under the OS cursor until the user
    /// clicks or presses Escape. `None` when not picking.
    ///
    /// ⭐The colors people want in a palette are usually somewhere ELSE — a photo, another
    /// fractal program, a palette on a web page — so this reaches outside our own window.
    eyedrop: Option<crate::eyedropper::Pick>,
    /// Which color field asked for the pick, if not the selected stop. The sampled color is
    /// handed back through `Ui` memory at `<id>.with("picked")`.
    eyedrop_into: Option<egui::Id>,
    /// Keep the gradient SEAMLESS: the color at 1.0 held equal to the color at 0.0.
    ///
    /// ⭐The renderer takes `fract()` of the palette coordinate, so 1 and 0 are adjacent pixels on
    /// screen — a mismatch there is a hard edge on every sweep of a cycled palette. Held as an
    /// editing MODE rather than applied once, because any later edit to the first stop would
    /// otherwise re-open the seam silently.
    /// ⚠Transient by design: the fix lives in the COLORS, which persist. A stored flag would
    /// claim authority over a gradient that may since have been edited elsewhere.
    seamless: bool,
    /// Show the gradient as a RING rather than a bar.
    ///
    /// ⭐A palette is *cycled*, so it is topologically a circle: the ring is the only view in which
    /// the seam — the `1.0 → 0.0` join the renderer crosses on every sweep — is visible at all. A
    /// gradient that looks fine on a bar can have a hard edge there.
    ring_view: bool,
    /// The name in the Save field (transient; the saved copy carries its own).
    gradient_name: String,
    /// What **Cancel** restores. Captured the first frame the editor is open and cleared when it
    /// closes, so it is always "as it was when you opened it" rather than "as of some earlier edit".
    editor_baseline: Option<GradientBaseline>,
    /// Gradient editor's "Paste…" section: expanded, the pasted text, and the last result
    /// message. Session-transient by design — a half-typed import is not worth persisting.
    paste_open: bool,
    paste_text: String,
    paste_msg: Option<String>,
    /// Gradients read from an imported `.ugr`, waiting for the user to pick one.
    ///
    /// ⭐A `.ugr` holds MANY named gradients, so import cannot mean "load the gradient" the way
    /// `.map` can — it has to present a list. Transient by design: once a choice is applied it
    /// lives in `custom_palette` like any other, and a half-finished import is not worth
    /// persisting.
    ugr_choices: Vec<fractadyne_color::import::UgrGradient>,
    ugr_file: String,
    /// Bumps on every gradient/duotone edit so caches (e.g. the minimap thumbnail) refresh (transient).
    palette_rev: u32,
    /// The gradient a palette picker is previewing, shown in place of the chosen palette while the
    /// pointer rests on its row (transient). See [`crate::palette_preview`].
    palette_preview: crate::palette_preview::PalettePreview,
    /// The inside's palette the palette browser is previewing while it chooses for the inside
    /// (transient): the screen shows it in place of `interior_palette`, exports never do.
    interior_preview: crate::palette_preview::InsidePreview,
    /// Two-color palette modes sharing the `lo`/`hi` colors (DISPLAY-space RGB), overriding preset/custom:
    /// **duotone** maps the value to a smooth `lo → hi → lo` ramp; **binary** paints a flat `hi`
    /// exterior with a flat `lo` interior (just in-set vs out-of-set).
    use_duotone: bool,
    use_binary: bool,
    duotone_lo: [f32; 3],
    duotone_hi: [f32; 3],
    /// Coloring method (smooth / stripe / triangle-ineq / orbit-trap / distance / decomposition).
    color_method: ColorMethod,
    stripe_freq: f32,
    /// Stripe average over the tail only — an exponential window over the last `stripe_tail_len`
    /// iterations instead of the whole orbit; restores stripe contrast at extreme depth. Persisted.
    stripe_tail: bool,
    stripe_tail_len: u32,
    /// The orbit-shape method's kind (coloring plan F3). Persisted.
    orbit_shape: fractadyne_core::coloring::ShapeKind,
    /// Its tail window, as the stripe's ([`Self::lane_tail`]): the last `shape_tail_len`
    /// iterations weigh most. Off by default. Persisted.
    shape_tail: bool,
    shape_tail_len: u32,
    trap_type: TrapType,
    /// Where the trap sits, turned and sized (coloring plan F4), as set: the panel's rows edit it.
    /// What the iteration measures is [`ColoringConfig::trap`], which drops what the shape ignores.
    /// Persisted.
    trap_place: TrapPlace,
    /// The inside's own trap, when the trap method's inside is colored by a trap: its shape, or
    /// `None` for the method's trap. Effective only then ([`ColoringConfig::inside_trap_on`]).
    /// Persisted, with its placement.
    interior_trap: Option<TrapType>,
    interior_trap_place: TrapPlace,
    /// Cycle the sine wave trap's phase (the method's and the inside's) over time, at the palette's
    /// Speed (`advance_palette_anim`). Persisted.
    trap_phase_anim: bool,
    /// The view's trap outline (coloring plan F4, part 4): the drawing an Outline trap, the
    /// method's or the inside's, measures from ([`ColoringConfig::outline_for`]), the same drawing
    /// packed for the GPU (built once per drawing), and what it was loaded from. Persisted, as
    /// its text and name ([`ColoringConfig::set_outline`]).
    trap_outline: Option<std::sync::Arc<fractadyne_core::outline::Outline>>,
    trap_outline_gpu: Option<std::sync::Arc<fractadyne_gpu::OutlineGpu>>,
    trap_outline_name: String,
    /// The trap's tail (coloring plan F4, part 5): its hits aged by their distance from the orbit's
    /// end, the method's trap and the inside's alike ([`ColoringConfig::trap`]), and its length in
    /// iterations. Persisted.
    trap_tail: bool,
    trap_tail_len: u32,
    /// What colors the inside of the set (coloring plan B5); `None`: the method's own
    /// (`InteriorMode::of_method`: the orbit trap its trap, every other method one color), so a view
    /// that never chose keeps its look whichever method it takes. Persisted.
    interior: Option<InteriorMode>,
    /// The interior palette, a preset; `None`: the outside palette. Persisted by its id.
    interior_palette: Option<usize>,
    /// The color of a solid inside, display-space RGB (C1): every palette's but Duotone's and
    /// Binary's, which keep their dark color there. Persisted.
    interior_color: [f32; 3],
    /// Fit the inside's palette to the trap values measured inside the set (C4, "Fit to the
    /// inside's range"): `Perf::inside_pal`. Persisted.
    interior_fit: bool,
    /// What shades the period's colors when the period colors the inside (coloring plan D3), and
    /// how much, 0 (flat) to 1. Persisted.
    period_shade: PeriodShade,
    period_strength: f32,
    /// Anti-alias the palette (C8): the distance-sized footprint ([`FractadyneApp::palette_aa`]).
    /// Persisted.
    palette_aa: bool,
    /// The palette's brightness, contrast and saturation, applied to every baked palette that
    /// colors a picture ([`FractadyneApp::bake_palette`]). Persisted.
    palette_adjust: fractadyne_color::adjust::PaletteAdjust,
    /// Blend in OKLab (coloring plan C7): every palette that colors a picture baked with its RGB
    /// segments blended in OKLab ([`FractadyneApp::bake_palette`]). Persisted.
    palette_oklab: bool,
    /// The dual view's Julia pane on the Mandelbrot pane's palette map, one iteration on (C11,
    /// [`FractadyneApp::julia_linked`]). Persisted.
    julia_linked: bool,
    /// Auto-normalize the palette cycle to the frame's escape-value range on export (`--normalize`).
    /// At extreme depth the smooth-iter counts are ~1e5–1e6 and a fixed `cycle` aliases a correct
    /// escape field into speckle; normalize maps the range to `cycle`-many palette sweeps. Export
    /// path only (transient; not persisted). See `render_export_normalized`.
    normalize: bool,
    /// LIVE auto-normalization: when a settled deep frame's escaped smooth-iter RANGE (read back
    /// from the GPU escape-range counters) is huge, remap the palette so the range spans
    /// `0.5 + cycle·6` sweeps — the live analog of `--normalize`, killing the "noise pools"
    /// a fixed cycle makes of dense 1e5-scale escape fields. Only active for the Smooth method
    /// and only past a range threshold, so ordinary views keep classic coloring. Persisted.
    normalize_live: bool,
    /// Fit the palette to the measured escape range REGARDLESS of whether the view aliases — the
    /// range-fit half of what users mean by "normalize". `normalize_live` above is a Nyquist
    /// aliasing guard and declines on a smooth view by design; this asks for the remap outright.
    /// Still needs a valid measured range, so it does nothing until a reading lands. Persisted.
    normalize_fit: bool,
    /// The palette map's curve (coloring plan C2), wherever normalization is active (live or
    /// `--normalize`): escape values crowd towards the high end at depth, so a linear map spends
    /// most of the palette on a thin shell. Log is what "Log color scale" was. Persisted.
    transfer: fractadyne_core::coloring::Transfer,
    /// How the palette continues past its end, and the flat bands a palette cycle is cut into (0:
    /// none), coloring plan C2. Persisted.
    wrap: fractadyne_core::coloring::Wrap,
    steps: u32,
    /// The Smooth method's band texture and its strength (coloring plan E1): a statistic of each
    /// orbit moves the band edges along its texture ([`fractadyne_core::coloring::BandTexture`]); the
    /// frame then accumulates it ([`ColoringConfig::orbit_stats_with`]). Persisted.
    band_texture: fractadyne_core::coloring::BandTexture,
    band_texture_amount: f32,
    /// The band texture only near the set (coloring plan E2): the distance in output pixels over
    /// which it fades into plain bands, 0 everywhere. Persisted.
    band_texture_near: f32,
    /// The Smooth method's statistic layer (coloring plan E3): a gray from an orbit statistic merged
    /// over the palette's colors by a blend mode, at a contrast and an opacity
    /// ([`fractadyne_gpu::StatLayering`]); the frame then accumulates the statistic
    /// ([`ColoringConfig::orbit_stats_with`]). Persisted.
    stat_layer: fractadyne_core::coloring::BandTexture,
    stat_layer_blend: fractadyne_core::coloring::BlendMode,
    stat_layer_contrast: f32,
    stat_layer_opacity: f32,
    /// The Smooth method's statistic bump (coloring plan E4): a statistic read as a height, its
    /// slope lit by the relief light ([`fractadyne_gpu::StatBump`]); the frame then accumulates the
    /// statistic. Persisted.
    stat_bump: fractadyne_core::coloring::BandTexture,
    stat_bump_height: f32,
    /// The Smooth method's gloss (coloring plan E5): a statistic's gray scaling the relief light's
    /// highlight ([`fractadyne_gpu::StatGloss`]); the frame then accumulates the statistic, as the
    /// bump's does, whether or not the highlight is drawn. Persisted.
    stat_gloss: fractadyne_core::coloring::BandTexture,
    stat_gloss_amount: f32,
    /// The colorings by the escaping orbit's angle, over any method (coloring plan D1): Angle phase
    /// in palette cycles a turn (0 off), Binary decomposition and how much it darkens its half
    /// ([`Self::angle_coloring`]). Any of them, and the rays, has the frame carry the final angle.
    /// Persisted.
    angle_phase: f32,
    binary_decomposition: bool,
    binary_strength: f32,
    /// The rays among the equipotential lines (coloring plan D1). An effect by its place in the panel
    /// (beside [`EffectsConfig::grid`], whose settings it shares), here because the iteration carries
    /// the final angle for it. Persisted.
    rays: bool,
    /// Equalize colors (coloring plan C6): the share of histogram coloring, 0 to 1, mixed into the
    /// fitted map wherever the Smooth palette is normalized ([`FractadyneApp::norm_map_for`]): each
    /// color then takes about the same area of the picture. 0 is the fitted map alone. Persisted.
    equalize: f32,
    /// What a harness's comparison render accumulates instead of the session's own choice: the
    /// coloring matrix's `gbuffer` check sets it around building ONE request and clears it at once.
    /// The method's own statistic is added regardless ([`Self::orbit_stats`]). Transient: never
    /// stored, never set by the UI.
    orbit_stats_override: Option<StatSet>,
    /// The coloring hook (coloring plan B10): a WGSL `custom_color` colors the view in place of the
    /// method, and the statistics it reads are accumulated whatever the method.
    hook: coloring_hook::HookState,
}

impl ColoringConfig {
    /// The orbit trap the iteration measures: the shape and its placement as the shape uses it
    /// (coloring plan F4). Every key, BLA lane and GPU request takes this, never the raw setting, so
    /// a turn or size the shape ignores re-iterates nothing.
    fn trap(&self) -> Trap {
        let t = Trap::new(self.trap_type, self.trap_place);
        let t = match self.interior_trap {
            Some(shape) if self.inside_trap_on(self.color_method) => t.with_inside(shape, self.interior_trap_place),
            _ => t,
        };
        t.with_outline(self.trap_outline.as_ref().map_or(0, |o| o.key()))
            .with_tail(if self.trap_tail { self.trap_tail_len } else { 0 })
    }

    /// The Smooth method's band texture as the GPU draws it (E1, E2).
    fn band_texturing(&self) -> fractadyne_gpu::BandTexturing {
        fractadyne_gpu::BandTexturing {
            texture: self.band_texture,
            amount: self.band_texture_amount,
            near_px: self.band_texture_near,
        }
    }

    /// The Smooth method's statistic layer as the GPU draws it (E3).
    fn stat_layering(&self) -> fractadyne_gpu::StatLayering {
        fractadyne_gpu::StatLayering {
            statistic: self.stat_layer,
            blend: self.stat_layer_blend,
            contrast: self.stat_layer_contrast,
            opacity: self.stat_layer_opacity,
        }
    }

    /// The Smooth method's statistic bump as the GPU draws it (E4).
    fn stat_bumping(&self) -> fractadyne_gpu::StatBump {
        fractadyne_gpu::StatBump { statistic: self.stat_bump, height: self.stat_bump_height }
    }

    /// The Smooth method's gloss as the GPU draws it (E5).
    fn stat_glossing(&self) -> fractadyne_gpu::StatGloss {
        fractadyne_gpu::StatGloss { statistic: self.stat_gloss, amount: self.stat_gloss_amount }
    }

    /// The angle colorings as the GPU draws them (D1).
    fn angle_coloring(&self) -> fractadyne_gpu::AngleColoring {
        fractadyne_gpu::AngleColoring {
            phase: self.angle_phase,
            binary: if self.binary_decomposition { self.binary_strength } else { 0.0 },
        }
    }

    /// The view's outline, when `trap` (the method's or the inside's) measures from it.
    fn outline_for(&self, trap: Trap) -> Option<std::sync::Arc<fractadyne_core::outline::Outline>> {
        self.trap_outline.clone().filter(|_| trap.uses_outline())
    }
    /// [`Self::outline_for`], packed for the GPU.
    fn outline_gpu_for(&self, trap: Trap) -> Option<std::sync::Arc<fractadyne_gpu::OutlineGpu>> {
        self.trap_outline_gpu.clone().filter(|_| trap.uses_outline())
    }
    /// ⭐What one step of a live frame in `mode` costs in plain steps (the live half of the trap
    /// windows, 2026-12-08; `fractadyne_gpu::trap_step_weight`): the trap's scan when the frame
    /// measures it and the inside's own trap's beside it, as the frame's params price it
    /// (`MandelbrotParams::trap_step_weight`). 1 for a frame without a trap.
    pub(crate) fn trap_price_weight(&self, mode: RenderMode, orbits: &render::SampleOrbits) -> f64 {
        let trap = self.trap();
        let outline = self.outline_for(trap);
        // An outline's step at what it reads on average along the view's sample orbits, under its own
        // placement (`Outline::orbit_scan`); any other shape's at its measured price as placed (its
        // count, the square plate's modes).
        let steps = |shape: TrapType, place: TrapPlace| match (shape, outline.as_deref()) {
            (TrapType::Outline, Some(o)) => {
                fractadyne_gpu::trap_outline_steps(render::outline_orbit_scan(o, place, orbits))
            }
            _ => fractadyne_gpu::trap_place_steps(shape, place),
        };
        let outside = if self.orbit_stats(mode).has(Stat::Trap) { steps(trap.shape, trap.place) } else { 0.0 };
        let inside = trap
            .inside
            .map_or(0.0, |(shape, place)| steps(shape, place));
        fractadyne_gpu::trap_step_weight_of(mode.to_u32(), outside + inside)
    }
    /// Whether the trap the frame measures, or the inside's own, is the view's outline (F4 part 4).
    pub(crate) fn trap_draws_outline(&self) -> bool {
        self.trap_outline.is_some() && self.trap().uses_outline()
    }
    /// Make `outline` the view's, under `name` (a file's or a text's); `None` clears it.
    fn set_outline(&mut self, outline: Option<fractadyne_core::outline::Outline>, name: String) {
        self.trap_outline_gpu = outline.as_ref().map(|o| std::sync::Arc::new(fractadyne_gpu::OutlineGpu::of(o)));
        self.trap_outline = outline.map(std::sync::Arc::new);
        self.trap_outline_name = name;
    }

    /// Whether the inside of `method`'s view has a trap of its own: the trap method, its inside
    /// colored by a trap, and a shape chosen for it. (`trap` drops one equal to the method's.)
    pub(crate) fn inside_trap_on(&self, method: ColorMethod) -> bool {
        method == ColorMethod::OrbitTrap
            && self.interior_trap.is_some()
            && self.interior_of(method) == InteriorMode::Trap
    }
    /// The orbit statistics a frame's iteration accumulates in a band, live and in exports: every
    /// rule about the iteration asks this, never the method (see the note at [`ColorMethod`]'s
    /// import). In floatexp a stripe, triangle or trap frame carries the whole G-buffer, so a switch
    /// among them recolors (`ColorMethod::orbit_stats_at`, coloring plan B3); the bundle changes
    /// none of the frame's rules, but every key and every check of the reference's BLA lanes must
    /// ask with the frame's own band, or a trap-shape change under a stripe frame would leave a
    /// stale trap lane for the switch to find.
    fn orbit_stats(&self, mode: RenderMode) -> StatSet {
        self.orbit_stats_of(self.color_method, mode)
    }
    /// What a frame colored with `method` would accumulate in `mode`, everything else as it is: the
    /// method list asks it of every method to say which switch recolors the frame on screen and which
    /// calculates it again (coloring plan B6, `ui::method_list`). [`Self::orbit_stats`] is this for
    /// the method in use.
    pub(crate) fn orbit_stats_of(&self, method: ColorMethod, mode: RenderMode) -> StatSet {
        self.orbit_stats_with(method, mode, self.interior_of(method))
    }
    /// [`Self::orbit_stats_of`] with the inside colored by `inside` (B5: the Inside list asks it to
    /// say which choice recolors the frame on screen).
    pub(crate) fn orbit_stats_with(&self, method: ColorMethod, mode: RenderMode, inside: InteriorMode) -> StatSet {
        self.orbit_stats_built(method, mode, inside, true)
    }
    /// The statistics an EXPORT of the view accumulates in `mode`: [`Self::orbit_stats`] without the
    /// deep G-buffer bundle ([`ColorMethod::orbit_stats_at`]), which serves only a live frame's switch
    /// between the methods that read it. An export colors with its one method, and each statistic
    /// accumulates on its own (`aux_step`: a lane's value does not depend on what else is
    /// accumulated), so its picture is the same; without the stripe and triangle sums a deep trap
    /// frame's export runs in iteration windows (`ExportRequest::trap_chunks`, 2026-12-03).
    pub(crate) fn export_orbit_stats(&self, mode: RenderMode) -> StatSet {
        self.orbit_stats_built(self.color_method, mode, self.interior_of(self.color_method), false)
    }
    /// [`Self::orbit_stats_with`], with the deep G-buffer bundle where `bundle` (a live frame) and the
    /// tunables allow it.
    fn orbit_stats_built(&self, method: ColorMethod, mode: RenderMode, inside: InteriorMode, bundle: bool) -> StatSet {
        // ⭐Never with an outline trap (2026-12-08): its scan makes each step up to a hundred plain
        // steps and more, so a stripe or triangle frame carrying it would pay that for a switch that
        // may never come, and a trap frame carrying the stripe and triangle sums could not walk
        // (`MandelbrotParams::trap_walks`). A switch among them then calculates the frame again.
        let bundle = bundle && !self.trap_draws_outline();
        let set = match self.orbit_stats_override {
            Some(s) => s.union(method.orbit_stats()),
            None => method.orbit_stats_at(bundle && mode.is_floatexp() && crate::tunables::cost().gbuffer_deep == 1),
        };
        // ...and what a coloring hook reads (B10), whatever the method...
        let set = set.union(self.hook.stats());
        // ...and what textures the Smooth method's bands (E1)...
        let set = match self.band_texture.stat().filter(|_| method == ColorMethod::Smooth) {
            Some(st) => set.with(st),
            None => set,
        };
        // ...and what its statistic layer is made of (E3)...
        let set = match self.stat_layer.stat().filter(|_| method == ColorMethod::Smooth) {
            Some(st) => set.with(st),
            None => set,
        };
        // ...and what its bump is the height of (E4)...
        let set = match self.stat_bump.stat().filter(|_| method == ColorMethod::Smooth) {
            Some(st) => set.with(st),
            None => set,
        };
        // ...and what its gloss is made of (E5)...
        let set = match self.stat_gloss.stat().filter(|_| method == ColorMethod::Smooth) {
            Some(st) => set.with(st),
            None => set,
        };
        // ...and the final angle, for the angle colorings and the rays over any method (D1)...
        let set = if self.rays || self.angle_coloring().draws() { set.with(Stat::Angle) } else { set };
        // ...and what its inside is colored by: an interior colored by the trap needs the trap.
        let set = match inside.reads() {
            Some(st) => set.with(st),
            None => set,
        };
        // ...and the period's shading by the trap (D3), which measures with the trap.
        let set = match self
            .period_shade
            .reads()
            .filter(|_| inside == InteriorMode::Period)
        {
            Some(st) => set.with(st),
            None => set,
        };
        // ...and the orbit's shape takes the stripe's lane (F3): a hook's stripe then reads it.
        set.lanes_resolved()
    }
    /// The tail window of the lane statistic a frame colored with `method` holds, as the GPU's
    /// `stripe_tail` fields carry it: the orbit's shape's under its method or with a hook that reads
    /// it (it takes the stripe's lane, coloring plan F3), else the stripe's.
    pub(crate) fn lane_tail(&self, method: ColorMethod) -> (bool, u32) {
        if method == ColorMethod::OrbitShape || self.hook.stats().has(Stat::Shape) {
            (self.shape_tail, self.shape_tail_len)
        } else {
            (self.stripe_tail, self.stripe_tail_len)
        }
    }
    /// What beside `method` reads a statistic of each orbit as it runs: the Smooth method's band
    /// texture, layer, bump and gloss (coloring plan E1 to E5), an inside colored by one (B5, D4),
    /// and a coloring hook that reads one (B10); [`Self::orbit_stats_built`] adds what they read. A
    /// zoom video's strips keep none of it, so the zoom video window and assembly refuse them
    /// ([`crate::assemble::Unkept`]).
    pub(crate) fn unkept_by_strips(&self, method: ColorMethod) -> Vec<crate::assemble::Unkept> {
        use crate::assemble::Unkept;
        let mut found = Vec::new();
        if method == ColorMethod::Smooth {
            for (texture, what) in [
                (self.band_texture, Unkept::BandTexture),
                (self.stat_layer, Unkept::Layer),
                (self.stat_bump, Unkept::Bump),
                (self.stat_gloss, Unkept::Gloss),
            ] {
                if texture.stat().is_some() {
                    found.push(what);
                }
            }
        }
        let inside = self.interior_of(method);
        if inside.reads().is_some() {
            found.push(Unkept::Inside(inside));
        }
        if self.hook.stats().accumulates() {
            found.push(Unkept::Hook);
        }
        found
    }
    /// What colors the inside of a frame colored by `method` (B5): the view's choice, else the
    /// method's own.
    pub(crate) fn interior_of(&self, method: ColorMethod) -> InteriorMode {
        match self.interior.unwrap_or(InteriorMode::of_method(method)) {
            // ⭐The orbit's shape colors the inside under the Orbit shape method alone, whose measure
            // it is (coloring plan §15): it takes the stripe's lane, which Stripe, Smooth's stripe
            // texture or a hook would need for the outside. Elsewhere one color; the choice is kept,
            // so a return to Orbit shape brings it back.
            InteriorMode::Shape if method != ColorMethod::OrbitShape => InteriorMode::Solid,
            m => m,
        }
    }
    /// Whether the inside of `method`'s view reads the trap: colored by it (B5), or the period's
    /// colors shaded by it (D3). The trap's shape and place then matter to the inside.
    pub(crate) fn inside_reads_trap(&self, method: ColorMethod) -> bool {
        match self.interior_of(method) {
            InteriorMode::Trap => true,
            InteriorMode::Period => self.period_shade == PeriodShade::Trap,
            _ => false,
        }
    }
    /// Whether a live frame in `mode` must iterate whole, not in passes (coloring plan D3): the
    /// period colors the inside (in the direct and df32 loops, where it is found) and the live walk's
    /// three state targets have no room to keep the repeat check between passes, so a cycle longer
    /// than one pass would never be found. It then renders as a frame with statistics does. So does
    /// one whose inside is colored by its distance (G1), which the same walk finds.
    pub(crate) fn period_iterates_whole(&self, mode: RenderMode) -> bool {
        mode != RenderMode::Floatexp && self.interior_of(self.color_method).walks()
    }
    /// Whether a frame accumulates a statistic as the orbit runs ([`StatSet::accumulates`]; not the
    /// final angle alone, read off the final z): the same answer in every band, since the G-buffer
    /// only joins a frame that already accumulates one. The walks in passes and band BLA refuse
    /// such a frame (their state carries no statistics), and so do the corrector and the normalized
    /// export, which patch and read the main lane, and beside it the final angle alone.
    fn accumulates_as_it_runs(&self) -> bool {
        self.orbit_stats(RenderMode::Direct).accumulates()
    }
}

/// Time-varying visual overlays advanced per-frame: the orbit racing-dot (enable / normalize /
/// speed + live phase & hue), `show_orbits` and the tour-scripted `tour_orbit` that feed the same
/// overlay, and palette cycling (mode / speed / ping-pong dir) + the `RandomPalette` morphing
/// generator. Distinct from the static [`ColoringConfig`]. (Phase 2a.)
struct AnimationState {
    /// Draw the iteration orbit of the point under the cursor.
    show_orbits: bool,
    /// A tour-scripted orbit point (complex) to draw when there's no cursor (during playback);
    /// `None` = use the cursor. Set each frame by `advance_playback` (transient).
    tour_orbit: Option<(f64, f64)>,
    /// How the tour draws that orbit, and how many beside it (transient, as the point).
    tour_orbit_look: orbit_marks::OrbitLook,
    /// Fit the orbit into a fixed inset (good view at any zoom) instead of overlaying it on the
    /// fractal through the viewport.
    orbit_normalize: bool,
    /// Animate a dot racing out along the orbit, with a cycling color.
    orbit_anim: bool,
    /// Racing-dot speed (iterates per second along the path).
    orbit_anim_speed: f32,
    /// Position along the orbit path (segment units) and the dot's hue (0..1) — transient.
    orbit_phase: f32,
    orbit_hue: f32,
    /// Palette animation mode + speed (offset cycles/sec), and the ping-pong direction.
    palette_anim: PaletteAnim,
    palette_anim_speed: f32,
    anim_dir: f32,
    /// The other animations' own speeds, cycles per second (stage B5): the relief light's turns
    /// (Rotate light), the distance glow's bands (Animate glow), a trap's phase (Animate the phase).
    /// Until B5 all three ran at `palette_anim_speed`.
    light_spin_speed: f32,
    glow_flow_speed: f32,
    trap_phase_speed: f32,
    /// State for the randomized morphing-gradient palette mode (transient, seeded generator).
    random_palette: RandomPalette,
    /// The trap phase animation's last step: the finished pictures it stepped from (each view's
    /// `Perf::grid_done` then) and when (egui seconds; NaN after Resume: from the next frame). See
    /// `trap_phase_step`.
    phase_stepped: [Option<render::GridKey>; 2],
    phase_step_at: f64,
    /// Pause all (stage B10, `animating`): the animations it holds. Not saved.
    held: animating::Held,
    /// The status bar's Animating list while it is open: what it shows (the ones on, and any it
    /// switched off since it opened, so they can be switched on again there), and the palette
    /// animation's kind when the list turned it off.
    listed: Vec<animating::Animation>,
    listed_palette: Option<PaletteAnim>,
}

/// State for the "Report an issue" dialog: the classification, description, which artifacts to
/// include, and the last status line. The report is assembled on demand from these + live
/// diagnostics ([`FractadyneApp::build_report`]); nothing is sent until the user acts.
struct ReportState {
    open: bool,
    kind: IssueKind,
    severity: Severity,
    repro: Repro,
    description: String,
    include_sysinfo: bool,
    include_location: bool,
    include_log: bool,
    /// Include the frame record: the session header, the last minute of per-second summaries,
    /// and the last 40 frames. The log tail's 48 KB was about 12 s of a failing session.
    include_frames: bool,
    include_crash: bool,
    /// Include the newest `crash-view-*.fdn` — the exact location a crash happened at. Its own
    /// artifact because the crash report omits the coordinates and a device-loss relaunch reopens at
    /// Home, so neither "Current location" nor "Latest crash report" carries the reproducing view.
    include_crash_view: bool,
    /// Include the most recent Diagnostics test result. Off unless a test has actually been run
    /// and the user chose to attach it — an issue that claims a test result it doesn't have is
    /// worse than one that claims nothing.
    include_test: bool,
    msg: Option<String>,
}

impl Default for ReportState {
    fn default() -> Self {
        // Include everything by default (crash auto-drops when there's none); system info is opt-out.
        Self {
            open: false,
            kind: IssueKind::Other,
            severity: Severity::Unspecified,
            repro: Repro::Unspecified,
            description: String::new(),
            include_sysinfo: true,
            include_location: true,
            include_log: true,
            include_frames: true,
            include_crash: true,
            include_crash_view: true,
            include_test: false,
            msg: None,
        }
    }
}

/// Scattered window/panel open-flags plus two small chrome selections — pure UI-visibility state the
/// egui layer reads. Only `right_panel_open` & `minimap` persist; the rest are transient. (Phase 2a.)
/// (`palette_editor_open` stays in [`ColoringConfig`]; the minimap *cache* — `minimap_tex` /
/// `minimap_key` — stays flat; only the minimap enable *toggle* joins here.)
#[derive(Default)]
struct DialogState {
    /// Benchmark *results* window open.
    bench_open: bool,
    /// Benchmark *config* dialog (mode / resolution / burn-in) open.
    bench_dialog_open: bool,
    /// Bookmarks browser open.
    bookmarks_open: bool,
    /// "Reset application state" confirmation dialog open.
    reset_confirm_open: bool,
    /// File ▸ Settings ▸ Reference cache… window open, and whether its inline "delete
    /// everything?" confirmation is showing.
    orbit_cache_open: bool,
    orbit_cache_confirm: bool,
    /// First-run welcome overlay open (shown once on a fresh install; re-openable from Help).
    welcome_open: bool,
    /// Post-crash "send a report?" prompt. Opened at startup when the previous session ended
    /// unclean and the user has not opted out.
    crash_prompt_open: bool,
    /// "Turn off the second graphics device?": the previous session ended unclean, or lost its card,
    /// with this second device open, and the setting still asks for one. Until it is answered no
    /// second device is opened (`drive_worker_setting`). Shown whether or not the crash-report
    /// prompt is silenced; never in front of a harness.
    second_device_prompt: Option<String>,
    /// W7 (§5.7): the iteration setting the previous session ended with, set aside because it did not
    /// end cleanly — the notice that says so and offers it back (`session_outcome::Quarantine`).
    iteration_quarantine: Option<session_outcome::Quarantine>,
    /// A view whose checksum did not match, held UNAPPLIED while the user is asked whether to
    /// load it anyway. ⭐Parked rather than loaded-then-undone: a half-applied view would have
    /// already moved them, and "undo" is not a thing a jump has.
    pending_view: Option<PendingView>,
    /// A `.txt` location the app could not place, held while the user is asked which program
    /// wrote it (File ▸ Open view or location).
    pending_txt: Option<PendingTxt>,
    /// "Accelerated build" dialog open (Help menu).
    accelerated_open: bool,
    /// Open the toolbar's family dropdown on its next draw (the UI test's `fractal-dropdown`
    /// step: a combo box's popup id comes from its parent `Ui`, so it can only be opened there).
    open_fractal_dropdown: bool,
    /// Open the right panel's palette dropdown on its next draw (the UI test's `palette-dropdown`
    /// step), for the same reason.
    open_palette_dropdown: bool,
    /// Open the right panel's method list on its next draw (the UI test's `method-list` steps), for
    /// the same reason.
    open_method_list: bool,
    /// Show this method's tooltip in the open method list without a pointer on it (the UI test's
    /// `method-tooltip` step: the walk never moves the pointer). Cleared when the list closes.
    uitest_method_tooltip: Option<ColorMethod>,
    /// Show the grayed-out auto-zoom button's tooltip in "Both, linked" without a pointer on it
    /// (the UI test's `autopilot-dual-tooltip` step). Cleared by `uitest_close_all`.
    uitest_autopilot_tooltip: bool,
    /// Keyboard/help overlay window open.
    help_open: bool,
    /// Selected Help section index.
    help_section: usize,
    /// Hold the Help pane at the END of its section while the window stays open (the UI test's
    /// `help-acknowledgments` step: the newest credits are below the fold). Held rather than
    /// taken once: the window sizes itself over its first frames, so a single request would
    /// scroll a pane that is about to change.
    help_scroll_to_end: bool,
    /// The first-press Snapshot choice (screen capture vs full render) is showing, and whether
    /// its "remember, don't ask again" box is ticked (on by default — the user asked for a
    /// choice that sticks).
    snapshot_choice_open: bool,
    snapshot_choice_remember: bool,
    /// Accelerated build "MPFR libraries not found" notice: `Some(body)` while shown, plus the
    /// "don't show this again" checkbox state. A dedicated dialog rather than the generic `notice`
    /// because it carries that checkbox.
    backend_notice: Option<String>,
    backend_notice_suppress: bool,
    /// Whether the right-hand control panel is shown (persisted).
    right_panel_open: bool,
    /// The Settings window (File ▸ Settings…, design/command-palette.md §4.1). Not saved.
    settings_open: bool,
    /// `--uitest` only: holds the panel's Effects section open (`Some(true)`, the `no-derivative`
    /// screen), and closes it once as the walk leaves (`Some(false)`): egui remembers a section's
    /// state, and the open section would stand in every later screenshot.
    uitest_effects_open: Option<bool>,
    /// `--uitest` only: scroll the panel to the Effects header while it is held open (the
    /// `edge-shade-panel` screen, whose rows are below the fold otherwise).
    uitest_effects_scroll: bool,
    /// `--uitest` only: hold the Masses section open and scroll the panel to its Motion rows (the
    /// `mass-motion-eight` screen, design/masses.md §18).
    uitest_masses_scroll: bool,
    /// `--uitest` only: scroll the panel to the Inside trap row (the `inside-own-trap` screen).
    uitest_inside_trap_scroll: bool,
    /// `--uitest` only: scroll the panel to the rotation dial in Navigate (the `turned-dial*`
    /// screens: earlier steps leave the panel scrolled down past it).
    uitest_navigate_scroll: bool,
    /// The same for the Coloring section's Angle phase row (the `angle-note-click` and
    /// `angle-phase-drag` steps).
    uitest_angle_scroll: bool,
    /// The same for "Normalize deep colors" (the `normalize-boxes-*`, `tip-*` and `scale-click-*`
    /// steps).
    uitest_normalize_scroll: bool,
    /// Minimap overview enabled (persisted).
    minimap: bool,
    /// "Script to current view" export dialog open, plus its inputs (a notation caption and the
    /// dive duration in seconds — defaulted from the zoom depth when the dialog opens).
    script_export_open: bool,
    script_export_note: String,
    script_export_secs: f64,
    /// A generic titled message dialog: `Some((title, body))` while shown. Used for one-off
    /// notices (e.g. a script that fails to load) that deserve a dialog rather than a fleeting
    /// toast, without borrowing an unrelated window's title.
    notice: Option<(String, String)>,
    /// The speed check's notice, where its re-check stops the window (OpenGL,
    /// `render::speed_probe::recheck`): what is happening, then the result.
    speed_notice: Option<render::speed_probe::SpeedNotice>,
    /// An export is about to render, or rendering, on the UI thread (OpenGL, `run_export_work`).
    export_notice: bool,
}

/// A band texture's strength as read (a session, a view, the command line): in its range, and the
/// default for a value that is not a number.
fn band_texture_amount_of(a: f32) -> f32 {
    let r = slider_range::BAND_TEXTURE_AMOUNT;
    if a.is_finite() { a.clamp(*r.start(), *r.end()) } else { fractadyne_core::coloring::BAND_TEXTURE_AMOUNT_DEFAULT }
}

/// The band texture's distance from the set as read (E2): in its range, and 0 (everywhere) for a
/// value that is not a number.
fn band_texture_near_of(d: f32) -> f32 {
    let r = slider_range::BAND_TEXTURE_NEAR;
    if d.is_finite() { d.clamp(*r.start(), *r.end()) } else { 0.0 }
}

/// The statistic layer's contrast as read (E3): in its range, and the default for a value that is
/// not a number.
fn stat_layer_contrast_of(c: f32) -> f32 {
    let r = slider_range::STAT_LAYER_CONTRAST;
    if c.is_finite() { c.clamp(*r.start(), *r.end()) } else { fractadyne_core::coloring::LAYER_CONTRAST_DEFAULT }
}

/// The statistic bump's height as read (E4): in its range, and the default for a value that is not
/// a number.
fn stat_bump_height_of(h: f32) -> f32 {
    let r = slider_range::STAT_BUMP_HEIGHT;
    if h.is_finite() { h.clamp(*r.start(), *r.end()) } else { fractadyne_core::coloring::BUMP_HEIGHT_DEFAULT }
}

/// The gloss's amount as read (E5): 0 to 1, and the default for a value that is not a number.
fn stat_gloss_amount_of(a: f32) -> f32 {
    let r = slider_range::STAT_GLOSS_AMOUNT;
    if a.is_finite() { a.clamp(*r.start(), *r.end()) } else { fractadyne_core::coloring::GLOSS_AMOUNT_DEFAULT }
}

/// Angle phase as read (D1): within its slider's range, and off for a value that is not a number.
fn angle_phase_of(p: f32) -> f32 {
    let r = slider_range::ANGLE_PHASE;
    if p.is_finite() { p.clamp(*r.start(), *r.end()) } else { 0.0 }
}

/// Binary decomposition's strength as read (D1): 0 to 1, and the default for a value that is not a
/// number.
fn binary_strength_of(s: f32) -> f32 {
    let r = slider_range::BINARY_STRENGTH;
    if s.is_finite() { s.clamp(*r.start(), *r.end()) } else { fractadyne_core::coloring::BINARY_STRENGTH_DEFAULT }
}

/// The period's shading strength (D3), in its range; not a number, the default.
fn period_strength_of(s: f32) -> f32 {
    let r = slider_range::PERIOD_STRENGTH;
    if s.is_finite() {
        s.clamp(*r.start(), *r.end())
    } else {
        fractadyne_core::coloring::PERIOD_STRENGTH_DEFAULT
    }
}

/// The statistic layer's opacity as read (E3): 0 to 1, and 1 for a value that is not a number.
fn stat_layer_opacity_of(o: f32) -> f32 {
    if o.is_finite() { o.clamp(0.0, 1.0) } else { 1.0 }
}

/// The coloring a session restores: at start-up, and a farm child's from its job's session
/// (`fractadyne_farm::RenderSettings::to_session`). Split out of `new_state` so the self-test
/// `round-trip` takes a coloring through this same reader (2026-11-25). The whole session, for the
/// trap phase's animation, kept beside the other animations' switches. `args` for `--normalize`
/// and `--log-palette`.
fn coloring_from_session(s: &fractadyne_state::SessionState, args: &[String]) -> ColoringConfig {
    let c = &s.coloring;
    // The view's outline from its saved text (one that is not one is set aside, logged).
    let outline = crate::trap_outline::outline_from_text(&c.trap_outline, &c.trap_outline_name).map(std::sync::Arc::new);
    ColoringConfig {
        // By id; a session saved before ids (or by a newer build, with a palette this one
        // lacks) falls back to its number, read through the frozen table.
        palette_idx: fractadyne_color::preset_by_id(&c.palette_id)
            .or_else(|| fractadyne_color::preset_by_legacy_number(c.palette_idx))
            .unwrap_or(0),
        cycle: c.cycle,
        iter_div: c.iter_div.clamp(1, fractadyne_state::ITER_DIV_MAX),
        offset: c.offset,
        custom_palette: c.custom_palette.clone(),
        custom_palette_flat: c.custom_palette_flat,
        // ⚠Migrated below by `rebuild_segments_from_palette` when a legacy session
        // carries stops but no segments — see that method.
        custom_segments: c.custom_segments.clone(),
        use_custom_palette: c.use_custom_palette,
        palette_editor_open: false,
        sel_stop: 0,
        sel_segment: 0,
        drag_stop: None,
        rot_drag: None,
        drag_handle: None,
        eyedrop: None,
        eyedrop_into: None,
        seamless: false,
        ring_view: false,
        gradient_name: String::new(),
        editor_baseline: None,
        paste_open: false,
        paste_text: String::new(),
        paste_msg: None,
        ugr_choices: Vec::new(),
        ugr_file: String::new(),
        palette_rev: 0,
        palette_preview: Default::default(),
        interior_preview: Default::default(),
        use_duotone: c.use_duotone,
        use_binary: c.use_binary,
        duotone_lo: c.duotone_lo,
        duotone_hi: c.duotone_hi,
        color_method: ColorMethod::from_key(&c.color_method),
        stripe_freq: c.stripe_freq,
        stripe_tail: c.stripe_tail,
        stripe_tail_len: c.stripe_tail_len.clamp(4, 1 << 20),
        orbit_shape: fractadyne_core::coloring::ShapeKind::parse_key(&c.orbit_shape)
            .unwrap_or_default(),
        shape_tail: c.shape_tail,
        shape_tail_len: c.shape_tail_len.clamp(4, 1 << 20),
        trap_type: TrapType::from_key(&c.trap_type),
        trap_place: trap_place_of(c),
        interior_trap: TrapType::parse_key(&c.interior_trap),
        interior_trap_place: interior_trap_place_of(c),
        trap_phase_anim: s.trap_phase_anim,
        // The same drawing packed for the GPU, once per drawing.
        trap_outline_gpu: outline.as_deref().map(|o| std::sync::Arc::new(fractadyne_gpu::OutlineGpu::of(o))),
        trap_outline: outline,
        trap_outline_name: c.trap_outline_name.clone(),
        trap_tail: c.trap_tail,
        trap_tail_len: c.trap_tail_len.clamp(*slider_range::TRAP_TAIL_LEN.start(), *slider_range::TRAP_TAIL_LEN.end()),
        interior: InteriorMode::parse_key(&c.interior),
        interior_palette: fractadyne_color::preset_by_id(&c.interior_palette),
        interior_color: c.interior_color,
        interior_fit: c.interior_fit,
        period_shade: PeriodShade::parse_key(&c.interior_period_shade).unwrap_or_default(),
        period_strength: period_strength_of(c.interior_period_strength),
        palette_aa: c.palette_aa,
        palette_adjust: fractadyne_color::adjust::PaletteAdjust {
            brightness: c.palette_brightness,
            contrast: c.palette_contrast,
            saturation: c.palette_saturation,
        }
        .clamped(),
        palette_oklab: c.palette_oklab,
        julia_linked: c.julia_linked,
        normalize: args.iter().any(|a| a == "--normalize"),
        normalize_live: c.normalize_live,
        normalize_fit: c.normalize_fit,
        transfer: {
            let asked = args.iter().any(|a| a == "--log-palette");
            // ⚠`--log-palette` only chooses HOW the normalized mapping spreads the
            // palette; with no normalization there is no mapping and it changes nothing.
            // Say so rather than letting a supplied option be silently inert — the same
            // rule the silent-CLI-defaults audit applied to every other option.
            if asked
                && !args.iter().any(|a| a == "--normalize")
                && !c.normalize_live
            {
                eprintln!(
                    "fractadyne: --log-palette has no effect without normalization — \
                     add --normalize (or enable Color ▸ Normalize deep colors)."
                );
            }
            if asked { fractadyne_core::coloring::Transfer::Log } else { transfer_of_spec(c) }
        },
        wrap: fractadyne_core::coloring::Wrap::parse_key(&c.wrap).unwrap_or_default(),
        band_texture: fractadyne_core::coloring::BandTexture::parse_key(&c.band_texture).unwrap_or_default(),
        band_texture_amount: band_texture_amount_of(c.band_texture_amount),
        band_texture_near: band_texture_near_of(c.band_texture_near),
        stat_layer: fractadyne_core::coloring::BandTexture::parse_key(&c.stat_layer).unwrap_or_default(),
        stat_layer_blend: fractadyne_core::coloring::BlendMode::parse_key(&c.stat_layer_blend).unwrap_or_default(),
        stat_layer_contrast: stat_layer_contrast_of(c.stat_layer_contrast),
        stat_layer_opacity: stat_layer_opacity_of(c.stat_layer_opacity),
        stat_bump: fractadyne_core::coloring::BandTexture::parse_key(&c.stat_bump).unwrap_or_default(),
        stat_bump_height: stat_bump_height_of(c.stat_bump_height),
        stat_gloss: fractadyne_core::coloring::BandTexture::parse_key(&c.stat_gloss).unwrap_or_default(),
        stat_gloss_amount: stat_gloss_amount_of(c.stat_gloss_amount),
        angle_phase: angle_phase_of(c.angle_phase),
        binary_decomposition: c.binary_decomposition,
        binary_strength: binary_strength_of(c.binary_decomposition_strength),
        rays: c.equipotential_rays,
        steps: c.steps.min(fractadyne_core::coloring::MAX_STEPS),
        equalize: equalize_of(c.equalize),
        orbit_stats_override: None,
        hook: Default::default(),
    }
}

/// The effects a session restores (see [`coloring_from_session`]).
fn effects_from_session(s: &fractadyne_state::SessionState) -> EffectsConfig {
    EffectsConfig {
        light: s.coloring.light,
        light_angle: s.coloring.light_angle,
        light_height: s.coloring.light_height,
        light_anim: s.light_anim,
        light_steep: s.coloring.light_steep,
        light_steep_px: s.coloring.light_steep_px.clamp(*slider_range::RELIEF_STEEP_PX.start(), *slider_range::RELIEF_STEEP_PX.end()),
        light_highlight: s.coloring.light_highlight.clamp(*slider_range::RELIEF_HIGHLIGHT.start(), *slider_range::RELIEF_HIGHLIGHT.end()),
        light_shininess: s.coloring.light_shininess.clamp(*slider_range::RELIEF_SHININESS.start(), *slider_range::RELIEF_SHININESS.end()),
        light_highlight_color: s.coloring.light_highlight_color,
        de: s.coloring.de,
        de_strength: s.coloring.de_strength,
        de_width: s.coloring.de_width,
        de_anim: s.de_anim,
        de_phase: 0.0,
        edge: s.coloring.edge,
        edge_inside: s.coloring.edge_inside,
        edge_width: s.coloring.edge_width.clamp(*slider_range::EDGE_WIDTH.start(), *slider_range::EDGE_WIDTH.end()),
        edge_strength: s.coloring.edge_strength.clamp(0.0, 1.0),
        edge_curve: fractadyne_core::coloring::EdgeCurve::parse_key(&s.coloring.edge_curve).unwrap_or_default(),
        edge_color: s.coloring.edge_color,
        grid: s.coloring.equipotentials,
        grid_spacing: s.coloring.equipotential_spacing.clamp(*slider_range::GRID_SPACING.start(), *slider_range::GRID_SPACING.end()),
        grid_width: s.coloring.equipotential_width.clamp(*slider_range::GRID_WIDTH.start(), *slider_range::GRID_WIDTH.end()),
        grid_strength: s.coloring.equipotential_strength.clamp(0.0, 1.0),
        grid_color: s.coloring.equipotential_color,
    }
}

/// What the overview map was drawn for: the formula id, the custom formula's key (every custom
/// formula is id 1000), the palette (an index or a sentinel), the method, the palette's revision,
/// the inside's coloring (`inside_coloring_sig`), the palette's adjustments, and the whole coloring
/// (`minimap_coloring_sig`). See `FractadyneApp::minimap_key_now`.
type MinimapKey = (u32, u64, usize, u32, u32, u64, u64, u64);

// ================================================================================================
// FractadyneApp - all application state
// ================================================================================================

struct FractadyneApp {
    viewport: Viewport,
    /// Which fractal is being rendered (single-view mode).
    fractal: FractalKind,
    /// The custom formula `FractalKind::Custom` renders (design/custom-formulas.md). Kept while
    /// another family is shown, so switching back finds it; `fractal` is never `Custom` while this
    /// is `None`.
    custom: Option<std::sync::Arc<custom_formula::CustomFormula>>,
    /// The Life universe `FractalKind::Life` shows, its playback and tools (`life_view.rs`). Kept
    /// while another family is shown, so switching back finds it where it was.
    life: life_view::LifeState,
    /// The L-system `FractalKind::LSystem` shows, and how it is drawn (`lsystem_view.rs`). Kept
    /// while another family is shown.
    lsystem: lsystem_view::LSystemState,
    /// The "Custom formula" dialog's state (`ui/formula_dialog.rs`).
    formula_dialog: ui::formula_dialog::FormulaDialog,
    /// The formula library window's state (`ui/formula_library.rs`).
    formula_library: ui::formula_library::FormulaLibraryWindow,
    /// The saved custom formulas, from `formulas.toml` beside the bookmarks (`formula_library.rs`).
    saved_formulas: Vec<formula_library::SavedFormula>,
    /// Julia constant `c` (complex). In dual view it's driven by the Mandelbrot cursor.
    julia_c: (f64, f64),
    /// Single-view Julia mode: show the Julia set of the current formula for `julia_c`.
    julia_mode: bool,
    /// Click-to-zoom tool (single view): when on, a left-click dives in by
    /// `render_cfg.click_zoom_factor` recentered on the point, right-click backs out. Off by
    /// default; drag still pans and Shift/right-drag still box-zoom (see `click_zoom_at`).
    click_zoom: bool,
    /// Click-to-zoom: settle onto the nearest minibrot nucleus after the jump. The point of the
    /// tool is usually to land ON a feature, and a hand cannot aim well enough for that — a miss
    /// of d pixels leaves the target d × factor pixels off center once the scale shrinks, so at
    /// 50× even a perfect-looking click is a third of a panel out. Solving for the nucleus removes
    /// the aim from the problem entirely.
    click_zoom_snap: bool,
    /// The nucleus solve a snapping click started, if one is running. Off the UI thread because
    /// these are arbitrary-precision Newton solves whose cost grows with depth — see
    /// [`FeatureSolve`], which exists for the same reason and froze a window for minutes before it
    /// did. The view jumps immediately and corrects itself when the answer lands, rather than
    /// making the user wait to find out where they are going.
    snap_solve: Option<SnapSolve>,
    /// The pre-switch floatexp probe running on its own thread, if one is (`pre_switch_probe`).
    pre_switch_job: Option<render::PreSwitchJob>,
    /// The saved start-up speed reading in use, waiting for its background re-check or being
    /// re-checked (`render::speed_probe::recheck`).
    speed_recheck: Option<render::speed_probe::Recheck>,
    /// The start-up speed check's floatexp reading, for the export's tile sizing
    /// (`render::speed_probe::tell_export_card_costs`); `None` where the card was not checked.
    speed_probe_floatexp: Option<render::speed_probe::Finding>,
    /// Dual view: if `Some`, the Julia `c` is pinned to this Mandelbrot point (a marker
    /// is drawn there) instead of following the cursor. Click to pin, click it to release.
    julia_pin: Option<(f64, f64)>,
    /// Dual linked view: Mandelbrot (left) ↔ Julia (right).
    dual: bool,
    /// Dual-view split position (fraction of width) — the draggable separator between panels.
    dual_split: f32,
    /// Borderless fullscreen state (toolbar toggle).
    fullscreen: bool,
    /// `Ui::id` of the menu-bar row (captured each frame in `draw_menu_bar`) — the key egui stores
    /// the bar's open-menu state under. Lets `close_menu_bar` dismiss a still-open menu when the
    /// user starts navigating the fractal view (wheel-zoom doesn't count as a "click elsewhere",
    /// so egui would otherwise leave the dropdown hanging over the canvas).
    menu_bar_id: Option<egui::Id>,
    /// `Some(mode)` when a harness is driving this window: paints a LIVE TEST banner so it can't be
    /// mistaken for an interactive session left open (the 2026-09-09 confusion). `None` = interactive.
    test_banner: Option<String>,
    /// Viewport for the Julia panel in dual view.
    julia_viewport: Viewport,
    /// Pointer / zoom / pan interaction state (zoom box, pan reprojection, eased zoom, settle timers).
    pointer: PointerState,
    /// Snap zoom: the feature a zoom in is pulled toward, and the search for it (`zoom_snap`).
    zoom_snap: zoom_snap::ZoomSnap,
    /// Active smooth "zoom out to home" animation (Home button); `None` when idle.
    home_anim: Option<HomeAnim>,
    /// Auto-zoom autopilot state.
    autopilot: AutopilotState,
    /// Per-frame visual animation: orbit racing-dot, tour-scripted orbit point, palette cycling,
    /// and the randomized morphing-gradient generator.
    anim: AnimationState,
    /// What Color ▸ Turn extras back on puts back (stage B11, `extras`): kept while nothing has
    /// changed since Turn off extras. Not saved.
    extras_undo: Option<extras::ExtrasUndo>,
    /// Cache for the interactive orbit overlay (avoids recomputing the bignum orbit
    /// every frame when the cursor/view haven't moved).
    orbit_cache: std::cell::RefCell<Option<OrbitCacheEntry>>,
    /// The basins' cycle (coloring plan D4, `basin_for`) for the Julia constant and degree it was
    /// found for: found once, not every frame.
    basin_cache: std::cell::RefCell<Option<((u64, u64, u32), Option<fractadyne_gpu::Basin>)>>,
    /// The early stop's cycle point and radius (coloring plan D4 point 3, `cycle_stop_for`) for the
    /// Julia constant and degree they were found for: found once, not every frame.
    cycle_stop_cache: std::cell::RefCell<Option<CycleStopEntry>>,
    /// The masses that pull, push or swirl the orbits (design/masses.md): `None`, the fractal's own
    /// step. Set by the panel, the session, view files, tours and `--mass`. With a motion (§18) these
    /// are where the masses START: every frame iterates with them where the motion has them at its
    /// time ([`Self::masses_moved`]).
    pub(crate) masses: Option<fractadyne_core::masses::Masses>,
    /// The masses' motion's track and the masses at the time last asked (design/masses.md §18): built
    /// once a start, stepped on as the time moves ([`Self::masses_moved`]).
    mass_track: std::cell::RefCell<Option<MassTrackEntry>>,
    /// Whether the masses' motion is playing, and how fast (the Masses section's Motion row).
    pub(crate) mass_play: MassPlay,
    /// The mass or the mirror or lens whose rows the Masses section shows (stage B8, `mass_pick`);
    /// the rest show their header row alone. Not saved.
    pub(crate) masses_selected: Option<crate::ui::mass_pick::Pick>,
    /// The masses `--mass` gave, kept to put back after a harness loads its location file
    /// ([`Self::keep_cli_masses`]): a view file without masses has none (format 9), and the command
    /// line's ask wins.
    cli_masses: Option<fractadyne_core::masses::Masses>,
    /// Active scripted camera tour / benchmark (None when idle).
    playback: Option<Playback>,
    /// The viewer's own iteration budget + coloring, saved while a tour overrides them and
    /// restored when it ends (a script's settings are the script's, not the session's).
    playback_restore: Option<crate::scripting::PlaybackRestore>,
    /// The coloring table's settings as the tour began, `[render.coloring]` on them: what each tour
    /// frame's keyframe coloring starts from (`apply_sampled_settings`, format 6); `None` with no tour.
    tour_coloring_base: Option<fractadyne_state::ColoringSpec>,
    /// Path of the last tour script played (persisted): the toolbar ▶ button and the menu default
    /// to it, so replaying the same tour — the common case — is one click, not a file dialog.
    last_script: Option<std::path::PathBuf>,
    /// Last directory any open/save dialog landed in — the shared fallback so the next dialog
    /// opens where the user last browsed (persisted). Category memories (`export.last_dir`, the
    /// script's own parent) take precedence when set; this catches everything else.
    last_dir: Option<std::path::PathBuf>,
    /// "Render script…" dialog + the child process doing the work (see `TourRenderUi`).
    tour_render: TourRenderUi,
    /// Tools ▸ Render zoom video… (`ui::zoom_video`).
    zoom_video: crate::ui::zoom_video::ZoomVideoUi,
    /// Where the references used since the last tour frame came from (`render::note_ref_source`):
    /// 3 fresh (picked and built), 2 from the on-disk orbit cache, 1 reused (extended from one in
    /// memory), 0 none — the costliest wins. Atomic because the export path that builds a tour
    /// frame's reference holds only `&self`. For the `ref=` field of a `--farm-child` frame line.
    pub(crate) ref_source: std::sync::atomic::AtomicU8,
    /// File ▸ Render client…: this machine as a render-farm client (see `ui::farm_client`).
    farm_client: crate::ui::farm_client::FarmClientUi,
    /// Tools ▸ Render on farm…: the farm controller for a tour (see `ui::farm_controller`).
    farm_controller: crate::ui::farm_controller::FarmControllerUi,
    /// Help → Diagnostics…: run the user-safe tests from the UI (see `ui::diagnostics`).
    diagnostics: crate::ui::diagnostics::DiagnosticsUi,
    /// `--selftest` CLI mode: run/done plus the filter/list/bless flags (see [`harness::modes::SelftestCli`]).
    selftest: harness::modes::SelftestCli,
    /// `--profile` CLI mode: reps, regions file, output path (see [`harness::modes::ProfileCli`]).
    profile: harness::modes::ProfileCli,
    /// `--frametest` CLI mode: the dive shape knobs (see [`harness::modes::FrametestCli`]).
    frametest: harness::modes::FrametestCli,
    /// Benchmarks — the GUI standardized bench plus the `--benchmark` / `--benchmark-std` CLI
    /// drivers (see [`cli::BenchState`]).
    bench: cli::BenchState,
    /// Render-and-exit CLI modes: `--render`, `--render-tour`, `--play` (see [`cli::RenderCli`]).
    render_cli: cli::RenderCli,
    /// One-shot dev-harness modes (`--uitest`, `--livetest`, `--autodive`, `--soak`, …) — every
    /// flag/state pair that exists to drive the app from `update()`'s ladder rather than for a
    /// person (see [`harness::modes::HarnessModes`]).
    harness: harness::modes::HarnessModes,
    /// GPU backend ("Dx12"/"Vulkan"/"Gl") — names the shader-compiler stack for `--gputest`.
    gpu_backend: String,
    /// GPU adapter name (for benchmark reports).
    gpu_name: String,
    /// Host system facts (CPU / cores / cache / VRAM) for benchmark reports.
    sysinfo: SysInfo,
    /// An in-flight feature solve; `Some` means the Go-to dialog is showing its spinner.
    feature_solve: Option<FeatureSolve>,
    /// True only while `draw_central` builds the LIVE view's params: `build_params` may start a
    /// tiled settle only then. The other callers (profiling and benchmark harnesses) time
    /// single-dispatch renders, and a silently tiled frame would corrupt their numbers.
    allow_tiled_settle: bool,
    /// Per-render setup timings (reference / series-skip), recorded by
    /// `current_export_request_for` via a `Cell` and read by the profiler.
    prof: std::cell::Cell<harness::profile::ProfSetup>,
    /// Frame-rate cap (FPS); `None` = uncapped.
    fps_cap: Option<f64>,
    /// Export dialog + in-flight background export state.
    export: ExportState,
    /// Gallery browser state.
    gallery: GalleryState,
    /// The device + queue, refreshed every frame. ⭐Cloned `Arc`s (eframe holds them anyway),
    /// kept so code that runs outside the frame closure — opening a dialog, saving a view —
    /// can render without every one of those paths growing two parameters.
    gpu: Option<(eframe::wgpu::Device, eframe::wgpu::Queue)>,
    /// The window's render state (cloned `Arc`s, refreshed every frame), for work that must reach
    /// the renderer from outside the paint callback — compiling a custom formula's pipelines off
    /// the render thread (`fractadyne_gpu::compile_custom_async`).
    render_state: Option<eframe::egui_wgpu::RenderState>,
    /// The coloring hook revision (`HookState::rev`) the live renderer's hook pipeline was last
    /// prepared for (`poll_coloring_hook`).
    hook_prepared: u64,
    /// Start-up's shader compile while the window shows (`startup_shaders`): until it is done,
    /// `update` draws the start-up screen and nothing else.
    startup_gpu: startup_shaders::StartupGpu,
    /// Color ▸ Browse palettes… (`ui::palette_browser`).
    palette_browser: crate::ui::palette_browser::PaletteBrowser,
    /// The saved gradients' baked tables for the palette lists (`ui::menus::SavedLutCache`).
    palette_luts: crate::ui::menus::SavedLutCache,
    /// The status bar's center text, built again only when the center or its digits change.
    status_center: StatusCenterCache,
    /// The command palette: Ctrl+P (`ui::command_palette`, design/command-palette.md).
    cmd_palette: crate::ui::command_palette::CommandPalette,
    /// The control panel's sections, open or closed, kept in the session (design/command-palette.md
    /// §4.7).
    panel_sections: crate::ui::command_palette::PanelSections,
    /// Color ▸ Preview methods… (`ui::method_sheet`, coloring plan B7).
    method_sheet: crate::ui::method_sheet::MethodSheet,
    /// "Fit to view", beside the orbit trap's Tail only.
    trap_fit: crate::trap_fit::TrapFit,
    /// Color ▸ Custom coloring… (`ui::color_hook_dialog`, coloring plan B10).
    color_hook_dialog: crate::ui::color_hook_dialog::ColorHookDialog,
    /// The outline trap's Text…: an outline from text in a font (`trap_text`, coloring plan F4).
    trap_text_dialog: crate::trap_text::TrapTextDialog,
    /// A second graphics device for the live view (`--worker-gpu`, `design/multi-gpu-live.md`);
    /// `None` = one GPU, as always. Dropped (not fatal) when it is lost.
    gpu_worker: Option<gpu_worker::Worker>,
    /// The largest reference the second device may copy, bytes (`gpu_worker::reference_budget`),
    /// set when it opens.
    worker_ref_budget: u64,
    /// `--render … --gpus SPEC`: the cards a still export renders on beside the window's own
    /// (`gpu_worker::export_extra_cards`), opened at start (`fractadyne_gpu::render_export_multi`).
    export_extra: Vec<gpu_worker::Headless>,
    /// The second card's status line (Settings ▸ Rendering ▸ Second graphics card), and the setting
    /// value `gpu_worker` was started for (`None` before the first decision; see
    /// `drive_worker_setting`). `worker_pinned`: `--worker-gpu` chose it and the setting is not
    /// applied. `worker_start_rx`: a device being opened off the UI thread.
    worker_state: gpu_worker::WorkerState,
    worker_for: Option<String>,
    worker_pinned: bool,
    worker_start_rx: Option<std::sync::mpsc::Receiver<Result<gpu_worker::Worker, String>>>,
    /// The cards the setting can offer (number, name), from a `--list-adapters` child process
    /// started the first time the row is drawn; `None` until it answers.
    worker_cards: Option<Vec<(usize, String)>>,
    worker_cards_rx: Option<std::sync::mpsc::Receiver<Vec<(usize, String)>>>,
    /// Bookmarks (saved views), persisted to the config dir; + window/input state.
    bookmarks: Vec<Bookmark>,
    /// The user's saved gradients, loaded from `gradients.toml` beside the bookmarks.
    saved_gradients: Vec<SavedGradient>,
    bookmark_name: String,
    /// A just-added bookmark whose thumbnail still needs rendering (deferred to `update`,
    /// where the GPU is available and the current view still matches the bookmark).
    ///
    /// ⭐These three hold the bookmark's KEY ([`BookmarkKey`]), not its index (review finding 17):
    /// a delete, or a save that merges another running copy's bookmarks in, moves the indices
    /// while a capture is in flight, and the picture then went to whichever bookmark had moved
    /// into the slot.
    pending_thumb: Option<BookmarkKey>,
    /// Heal-on-jump: a bookmark was jumped to that has no usable thumbnail (empty id, or the
    /// 1x1 chrome-pixel captures the dual-view rect bug wrote before 0.2.41-beta.3); once the
    /// view has SETTLED and is still exactly at the bookmark's coordinates, recapture it.
    /// Holds (bookmark, target center x/y, target log2 magnification); any interaction
    /// moves the viewport off the exact target and disarms it.
    heal_thumb: Option<(BookmarkKey, fractadyne_core::BigFloat, fractadyne_core::BigFloat, f64)>,
    /// A bookmark-thumbnail SCREENSHOT is in flight (the reply lands next frame as
    /// `egui::Event::Screenshot`); holds the bookmark it belongs to.
    thumb_shot: Option<BookmarkKey>,
    /// What each library file held when this copy last read or wrote it: the base of the merge
    /// a save does with the file on disk (review finding 16).
    library_base: LibraryBase,
    /// What the Snapshot button does (persisted; see [`SnapshotMode`]).
    snapshot_mode: SnapshotMode,
    /// A screen-capture snapshot was requested this frame; the shot is fired on the next
    /// `process_pending_snapshot` once no bookmark thumbnail is in flight (they share the one
    /// screenshot reply channel).
    snapshot_request: bool,
    /// A screen-capture snapshot SCREENSHOT is in flight; holds the file it will be written to.
    snapshot_shot: Option<std::path::PathBuf>,
    /// Accelerated build: the "MPFR libraries not found" warning was dismissed with "don't show
    /// again" (persisted). Suppresses the DIALOG only — the fallback, the log and stderr are
    /// unconditional.
    mpfr_warning_suppressed: bool,
    /// Accelerated build: MPFR was missing at startup and we fell back to astro-float. Drives the
    /// re-probe that tells the user if the DLLs appear later. `None` when we started on MPFR (or
    /// this is not the accelerated build), so the probe never runs in the common case.
    mpfr_recovery: Option<MpfrRecovery>,
    /// The MPFR-present state this run will persist, so the NEXT launch can detect a change (see
    /// the state-change popups). Updated to `Some(true)` if the DLLs appear mid-session.
    mpfr_present_last: Option<bool>,
    /// The central fractal panel's rect in PHYSICAL pixels ([x, y, w, h]), stored each frame by
    /// the central draw — what the bookmark thumbnail crops out of the window screenshot.
    central_rect_px: [u32; 4],
    /// Decoded bookmark-thumbnail textures, keyed by thumb id (lazy-loaded for the dialog).
    thumb_cache: std::collections::HashMap<String, egui::TextureHandle>,
    /// Navigation history (location undo/redo) + settle-edge tracking.
    nav: NavHistory,
    /// "Go to location" dialog state.
    goto: GotoDialog,
    /// The Misiurewicz point explorer (gallery + deep solve-and-jump); see
    /// `ui/misiurewicz_explorer.rs`.
    misi: ui::misiurewicz_explorer::MisiExplorer,
    /// Share-location (`.fdn`) dialog: open flag, editable location text, and an error line.
    share: ShareDialog,
    /// Transient status toast (message, time set) — e.g. minibrot-finder result.
    toast: Option<(String, f64)>,
    /// A toast queued from a context without an `egui::Context` (e.g. a bookmark auto-save
    /// failure in `save_bookmarks`); drained into `toast` early in `update()`.
    pending_toast: Option<String>,
    /// The last solved minibrot period and the exact view ([`view_key`]) it was solved at, shown
    /// ambiently in the status bar (§3.1) — not just in the 2-second finder toast. Kept as a
    /// (period, view-key) pair rather than cleared on navigation: the status bar shows it only
    /// while the key still matches what is on screen, so it survives settling (same center/zoom)
    /// and disappears the instant the view moves, with no coupling to the reference lifecycle.
    feature_period: Option<(u32, String)>,
    /// The center entered as an expression, kept so it can be re-derived at a deeper zoom's precision
    /// (see [`CenterExpr`]). `None` once the center is a fixed value the user typed or navigated to.
    center_expr: Option<CenterExpr>,
    /// `max_texture_dimension_2d` this device was created with — the ceiling a window's surface
    /// must stay under. 0 means "unknown".
    max_texture_dim: u32,
    /// While a zoom-video strip renders: the df32 perturbation band (`1e4×` to `PERT_FE_THRESHOLD`)
    /// renders as FLOATEXP perturbation with BLA off (see `render_strip`). Set and cleared there
    /// only; every other render leaves it false.
    strip_floatexp: bool,
    /// Last logged `(width_pt, height_pt, pixels_per_point)`, so the size log records CHANGES
    /// rather than a line per frame.
    last_window_geom: Option<(f32, f32, f32)>,
    /// The last view of each pane (main, Julia) that passed `Viewport::is_usable` at the end of a
    /// frame, and how many times a frame's view failed it ([`FractadyneApp::view_guard`]).
    last_good_view: [Option<Viewport>; 2],
    view_guard_trips: u32,
    view_guard_line: diag::LineLimiter,
    /// The driver's shader cache was found not keeping compiled shaders, and said so (`driver_cache`).
    driver_cache_told: bool,
    /// After a scale-factor change: the logical size to restore, when the scale LAST changed (the
    /// settle clock, refreshed by every flip) and when the anchor was FIRST set (its expiry clock,
    /// which is not — or a burst that never settles would hold an anchor for ever). See the
    /// correction beside the geometry log.
    dpi_hold: Option<(f32, f32, f64, f64)>,
    /// Window/panel open-flags + the right-panel & minimap toggles (see [`DialogState`]).
    dialogs: DialogState,
    /// "Report an issue" dialog state (Help → Report an issue…).
    report: ReportState,
    /// Set after a reset: stop autosaving so we don't recreate the just-deleted state file.
    suppress_autosave: bool,
    /// A one-shot warning to show as a toast on the first frame (e.g. a newer-version session).
    pending_state_warning: Option<String>,
    /// Compute knobs (iteration budget, perturbation accelerators, zoom speed, work-budget, AA).
    render_cfg: RenderConfig,
    /// Draw the discreet "Fd" brand mark in the lower-right of the live view and exports. On by
    /// default; toggleable.
    watermark: bool,
    /// Burn a zoom/coordinate HUD (top-left) into rendered frames. CLI `--show-location`, or a tour
    /// script's `show_location`. Off by default; only applied on the ctx-bearing render paths
    /// (`--render`, `--render-tour`).
    show_location: bool,
    /// Pre-rasterized "Fd" mark for stamping into exports (built lazily from the font atlas on the
    /// main thread; the export worker has no egui context). `None` until first built.
    watermark_overlay: Option<export::WmOverlay>,
    /// UI scale (egui zoom factor): scales the interface fonts + widgets. 1.0 = default.
    ui_scale: f32,
    /// Active UI theme (dark / light); persisted. Applied via `theme::apply_theme`.
    theme: ThemeMode,
    /// Update-check track (Stable / Beta) + whether to check on launch; both persisted.
    update_track: update::UpdateTrack,
    update_check_on_launch: bool,
    /// The interface's language: the one in use, the saved choice, the installed languages
    /// (design/multilingual.md §8).
    language: crate::ui::language::LanguageState,
    /// `max_color_attachment_bytes_per_sample`: (granted, adapter-available).
    ///
    /// ⚠These differ and the difference matters. We REQUEST `min(adapter, 48)` — 48 = the three
    /// Rgba32Float chunk-state targets the iteration-range path writes today — so `device.limits()`
    /// reports 48 by construction and says nothing about the hardware. A fourth attachment (mode-2
    /// chunking) needs 64, and only the ADAPTER limit can answer whether that is available.
    attach_bytes_per_sample: (u32, u32),
    /// The live-render front panel over the view (design/blinkenlights.md; key `B`). Its size,
    /// corner and opacity are persisted.
    blinken: crate::blinken::Overlay,
    /// The last iteration ask a planned frame carried, for the panel's frames that plan nothing.
    blinken_last_iter: u32,
    /// "Don't ask again" for the post-crash report prompt. Persisted.
    crash_prompt_disabled: bool,
    /// In-flight update check (worker → UI) and its last result, and whether the launch check has
    /// fired this session. Not persisted.
    update_rx: Option<std::sync::mpsc::Receiver<update::UpdateStatus>>,
    update_status: Option<update::UpdateStatus>,
    update_launch_checked: bool,
    /// Whether the in-flight check was user-initiated (toast every outcome) vs the silent launch
    /// check (toast only when an update is found).
    update_manual: bool,
    /// Whether the "Update available" prompt (with the GitHub download link) is showing. Opened
    /// when a check finds a newer build; dismissable. Not persisted.
    update_prompt_open: bool,
    /// Minimap overview cache: home-view thumbnail + the key (formula, palette, method) it was
    /// rendered for (re-render on change). The enable *toggle* lives in [`DialogState`].
    minimap_tex: Option<egui::TextureHandle>,
    /// What the map was drawn for ([`MinimapKey`], `minimap_key_now`).
    minimap_key: Option<MinimapKey>,
    /// Precision reticle (hold Shift with click-to-zoom armed): what the DRAW phase saw under the
    /// cursor, handed to the UPDATE phase, which is the only place with a GPU device to render
    /// with. One frame of latency, which a magnifier can afford.
    reticle_want: Option<ReticleAt>,
    /// The rendered reticle and the view it was rendered for, so a resting cursor costs nothing.
    reticle_tex: Option<egui::TextureHandle>,
    reticle_key: Option<(i64, i64, u64, u32)>,
    /// Where the cursor was when Shift armed the reticle, and in which panel: the fixed point that
    /// [`RETICLE_AIM_GAIN`] scales movement around. Cleared on release, so every press re-anchors
    /// under the hand rather than resuming from a stale offset.
    reticle_anchor: Option<(bool, egui::Pos2)>,
    /// Static color mapping: palette selection, custom/duotone/binary, cycle/offset, method + params.
    coloring: ColoringConfig,
    /// Performance/diagnostic tracking + overlay.
    perf: Perf,
    /// Relief lighting + distance-estimate glow effect settings.
    effects: EffectsConfig,
    /// Per-view perturbation reference cache (index 0 = main/left, 1 = dual Julia).
    /// Separate caches let both dual panels use perturbation without thrashing.
    ref_cache: [RefCache; 2],
    /// Size limit of the on-disk reference-orbit cache (`refcache_persist`), in MB. Persisted;
    /// set in File ▸ Settings ▸ Reference cache…
    orbit_cache_mb: u32,
    /// In-flight off-thread reference recompute per view (`None` = idle). Keeps the deep-zoom
    /// bignum recompute off the render thread: the frame keeps using the cached reference until the
    /// worker's result arrives (see `build_params`).
    recompute_rx: [Option<std::sync::mpsc::Receiver<crate::render::RecomputeResult>>; 2],
    /// A progressive cold start's coarse preview, parked between arrival and its usefulness probe
    /// (`probe_pending_coarse`) — never installed sight-unseen; see `RecomputeResult::coarse_stage`.
    pending_coarse: [Option<crate::render::RecomputeResult>; 2],
    /// What each view draws of a custom formula, where that can be other than the one set.
    drawn: [crate::render::value_refresh::DrawnFormula; 2],
    /// A finished reference build parked because installing it would abort a young pinned
    /// refresh (`render::install_recompute`, `PIN_INSTALL_DEFER_FRAMES`); installed the frame the
    /// pin ends. Counts as "in flight" for the reactive spawn gate.
    pending_install: [Option<crate::render::RecomputeResult>; 2],
    /// Script-playback reference LOOKAHEAD queue (view 0): a tour knows its future camera path, so
    /// while the current reference serves the view, workers build the ones the dive is ABOUT to
    /// need (slots spaced ~2 octaves apart along the script). Finished results are held until the
    /// dive reaches each one's depth-validity window, then installed directly (see
    /// `playback_ref_prefetch`). Purely additive — a missed window is dropped and the reactive
    /// rebuild path covers it. Cleared on tour start/end and `invalidate_refs`.
    ref_prefetch: Vec<crate::render::RefPrefetchSlot>,
    /// True while the INTERACTIVE pump (`interactive_ref_prefetch_with`) owns `ref_prefetch` — a
    /// glide/autopilot dive is being predicted; the first frame it is not, the queue is dropped.
    ref_prefetch_interactive: bool,
    /// Dedicated builds (≤2: one ready + one building) for upcoming HOLD keyframes' references
    /// at each hold's own explicit ask and destination precision, started DURING the glide. The
    /// ordinary lookahead deliberately builds with the short motion cap (`LIVE_REF_CAP`), so a
    /// deep hold's 8–90 s reference extension could not even START until the camera arrived and
    /// `interacting` dropped — the hold then spent its whole window clamped at the previous ask
    /// (livetest e82: 20.6 s stale; e94: 100% capped-black at the stale 2M orbit). See
    /// `playback_hold_prefetch`.
    hold_prefetch: Vec<crate::render::HoldPrefetch>,
    /// Last snapshot used for change detection (debounced auto-save).
    last_state: fractadyne_state::SessionState,
    /// The last session save error logged, so a failing save is logged once, not every second.
    session_save_error: Option<String>,
    /// App-time (s) of the last change while unsaved; `None` when clean.
    dirty_since: Option<f64>,
}

// ================================================================================================
// impl FractadyneApp - Construction + applying the parsed CLI
// ================================================================================================

impl FractadyneApp {

    /// Attach the window's GPU and egui context to an app built by [`Self::new_state`]: the
    /// renderer, the device's limits and fault handlers, fonts, theme, and the adapter facts.
    /// Called from eframe's creation callback, once the window and device exist.
    fn attach_gpu(&mut self, cc: &eframe::CreationContext<'_>) {
        // A missing wgpu render state means the GPU backend failed to initialize. Report it
        // plainly and exit cleanly rather than surfacing a Rust panic + backtrace to the user.
        let render_state = match cc.wgpu_render_state.as_ref() {
            Some(rs) => rs,
            None => {
                let reason = tr!(gpu_backend_failed_reason);
                // ⚠A GUI program has no console on Windows: without the dialog this said nothing.
                // (`show_fatal_dialog` also writes the whole account to the console.)
                let report = diag::write_crash_report_at(&format!("no graphics device: {reason}"), "<start-up: graphics device>");
                diag::show_fatal_dialog(&diag::advice::Failure::NoDevice, &reason, report.as_deref());
                crate::exit(1);
            }
        };
        // A session started again on OpenGL because Vulkan could not open the window
        // (`gpu_choice::fallback`) says so, once.
        if let Some(reason) = gpu_choice::fallback::fell_back() {
            diag::log_line("gpu", &format!("started again on OpenGL: Vulkan could not open the window ({reason})"));
            self.dialogs.notice = Some((tr!(gpu_fallback_title), tr!(gpu_fallback_body, reason = reason)));
        } else if let Some(reason) = gpu_choice::fallback::switched_after_crash() {
            // So does a launch on OpenGL because the last start-up on Vulkan died.
            self.dialogs.notice = Some((tr!(gpu_fallback_title), tr!(gpu_fallback_crash_body, reason = reason)));
        }
        // `FRACTADYNE_PANIC_AT_START=1`: a deliberate crash here, the only way to see the crash
        // dialog (`diag::show_fatal_dialog`) on a machine that does not crash.
        if crate::tunables::dev_knobs() && std::env::var_os("FRACTADYNE_PANIC_AT_START").is_some() {
            panic!("a deliberate crash at start-up (FRACTADYNE_PANIC_AT_START)");
        }
        // `FRACTADYNE_NATIVE_CRASH_AT_START=1` (or `=thread`): the same for a crash that is not a
        // panic (`diag::native_crash`), on this thread or on a thread of its own. `=abort`: an end
        // no crash handler sees (a fail-fast), as a driver that replaced ours, or a kill, leaves.
        if let Some(v) = std::env::var_os("FRACTADYNE_NATIVE_CRASH_AT_START").filter(|_| crate::tunables::dev_knobs()) {
            if v == "abort" {
                std::process::abort();
            }
            diag::native_crash::raise_for_test(v == "thread", v == "null");
        }
        // ⭐A device that cannot give the renderer its storage buffers would panic building it: say
        // so in words, with the card, and leave cleanly.
        let have = render_state.device.limits().max_storage_buffers_per_shader_stage;
        if have < fractadyne_gpu::STORAGE_BUFFERS_PER_STAGE {
            let info = render_state.adapter.get_info();
            let reason = tr!(
                gpu_unsupported_reason,
                card = info.name.as_str(),
                api = diag::advice::api_name(info.backend),
                have = have,
                need = fractadyne_gpu::STORAGE_BUFFERS_PER_STAGE
            );
            let report = diag::write_crash_report_at(&format!("unsupported graphics device: {reason}"), "<start-up: graphics device>");
            diag::show_fatal_dialog(&diag::advice::Failure::Unsupported, &reason, report.as_deref());
            crate::exit(1);
        }
        // The shaders: the product-fusion probe, then the renderer's pipelines, most of start-up's
        // time. They are built off this thread (`startup_shaders`, started at the end of this
        // function) while the window shows a screen saying so: built here, they kept the window
        // hidden all that time, 10-16 s with the driver's shader cache cold (2026-11-24). Start-up's
        // last steps run when they arrive (`finish_startup_gpu`).
        diag::set_phase(diag::advice::Phase::PreparingShaders);
        // The memory timeline: this device counted for the whole run, a reading a minute.
        diag::mem_timeline::register_device("main", &render_state.device);
        diag::mem_timeline::start();
        log_iter_split("main", &render_state.device);
        // Record the GPU's storage-buffer binding limit as the reference-orbit length ceiling, so
        // the off-thread live recompute can bound a deep-interior orbit to what the buffer holds
        // (a `.fdn` with auto-iter off + a very high max_iter at an interior view would otherwise
        // build an oversized orbit+BLA and panic in the live bind — the export path already guards
        // this with `OrbitTooLarge`). One-time; the limit is a device constant.
        render::init_orbit_len_cap(render_state.device.limits().max_storage_buffer_binding_size);
        // D1.3: route GPU faults through the diag log. Uncaptured errors keep wgpu's
        // fail-fast semantics (log first, then panic so the hook writes a crash report) —
        // EXCEPT device loss, which gets a graceful auto-restart instead of a hard crash.
        //
        // A lost device (Windows TDR — our own oversized dispatch, a driver reset, sleep/resume,
        // another app wedging the GPU) is unrecoverable in-place under eframe, but it is NOT an
        // app bug the user should experience as a crash: a fresh process restores the whole session
        // (fractal, palette, window) and comes up at Home — deliberately NOT the view that lost the
        // device, because restoring that verbatim re-crashed on it (2026-09-10 field loop, a deep
        // interior minibrot at iter-base 10M). The panic hook still writes the crash report first
        // (durable artifact), then we relaunch — bounded by the generation guard in
        // `relaunch_after_device_loss` so a loss that recurs cannot restart-loop forever.
        // ONE place decides whether a lost device may relaunch, because the two paths below drifted
        // apart in exactly the way that matters: both used `elapsed_s() > 60`, and that conflates
        // "early in this process's life" with "restart loop". FIELD CASE (2026-08-18, build 1675):
        // a deep view + Home glide lost the device at 50.4 s of uptime -- an ordinary user action,
        // not a boot problem -- and the guard suppressed the relaunch, so a loss the app is designed
        // to recover from was experienced as a hard crash.
        //
        // The honest guard counts GENERATIONS instead of reading the clock. The child already
        // carries FRACTADYNE_RESTARTED_AFTER_GPU_LOSS, so it becomes a counter: a genuine
        // relaunch loop still terminates (bounded at 3), while a first loss at any uptime recovers.
        // The clock keeps one narrow job it is actually good for -- if a RESTARTED generation dies
        // again within 15 s, restarting did not help and spinning is pointless.
        fn relaunch_after_device_loss() {
            let gen: u32 = crate::tunables::env_parse("FRACTADYNE_RESTARTED_AFTER_GPU_LOSS", 0);
            if crate::launched_as_task() {
                // Fail visibly instead. A harness or offline job that respawns itself hides the
                // failure it exists to surface, and can leave a window nobody is supervising.
                diag::log_line(
                    "wgpu",
                    "device lost during a task invocation — not relaunching (harnesses must fail loudly)",
                );
                return;
            }
            let Some(next) = crate::relaunch_decision(gen, diag::elapsed_s()) else {
                diag::log_line(
                    "wgpu",
                    &format!(
                        "device lost {:.1}s into generation {gen} — not restarting (relaunch policy)",
                        diag::elapsed_s()
                    ),
                );
                return;
            };
            if let Ok(exe) = std::env::current_exe() {
                diag::log_line("wgpu", &format!("device lost — restarting (generation {next})"));
                let mut cmd = std::process::Command::new(exe);
                cmd.args(std::env::args().skip(1)).env("FRACTADYNE_RESTARTED_AFTER_GPU_LOSS", next.to_string());
                // A session that fell back to OpenGL at start-up said so once; the next one stays
                // on OpenGL (`WGPU_BACKEND` is inherited) without saying it again.
                cmd.env_remove(gpu_choice::fallback::RELAUNCH_ENV);
                // The second device that was open beside the window, so the relaunched session can
                // offer to turn it off; a later generation without one must not inherit the offer.
                match diag::second_device() {
                    Some(d) => {
                        cmd.env(diag::LOST_WITH_SECOND_DEVICE_ENV, d);
                    }
                    None => {
                        cmd.env_remove(diag::LOST_WITH_SECOND_DEVICE_ENV);
                    }
                }
                let _ = cmd.spawn();
            }
        }
        render_state.device.on_uncaptured_error(Box::new(|e| {
            diag::log_line("wgpu", &format!("uncaptured error: {e}"));
            let msg = e.to_string();
            if msg.contains("device is lost") || msg.contains("Device is lost") || msg.contains("DeviceLost") {
                diag::write_crash_report(&format!("wgpu device lost: {msg}"));
                relaunch_after_device_loss();
                crate::exit(2);
            }
            // ⛔⭐⭐**DO NOT make the oversized-surface error survivable here. It was tried in
            // beta.61 and it is WORSE.** Letting `Surface::configure` fail and carrying on leaves
            // the painter with the OLD surface while egui renders at the NEW window size, so the
            // very next frame dies one step further along — measured, beta.61,
            // `crash-1788789479-*`:
            //
            //   -1  RenderPass::end / set_viewport: viewport 8687×5949 not contained in
            //       render target 5784×3947          ← the stale surface, exactly
            //   -2  wgpu-hal: SurfaceSemaphores still in use by a SurfaceTexture (unwinding)
            //   -3  panic in a destructor during cleanup → ABORT
            //
            // A clean panic with a crash report is better than an abort during unwinding, so this
            // stays loud. The fix is not to survive the failure but to never reach it — see
            // `max_window_points`, which caps the window before winit ever asks for the surface.
            panic!("wgpu uncaptured error: {e}");
        }));
        // The device-lost CALLBACK must also restart — not just the uncaptured-error path above.
        // Measured (e21000 experiment, 2026-08-07): after a TDR the main thread can BLOCK inside
        // a wgpu wait on the dead device, so no error ever surfaces, no panic fires, and the app
        // hangs forever with the watchdog barking — the historical "present wedge", finally
        // explained. This callback runs on another thread and is then the ONLY recovery path:
        // write the crash report and relaunch (same generation guard as above). `Destroyed` is the
        // clean-teardown reason — never restart on it.
        render_state.device.set_device_lost_callback(|reason, msg| {
            diag::log_line("wgpu", &format!("DEVICE LOST ({reason:?}): {msg}"));
            if !matches!(reason, eframe::wgpu::DeviceLostReason::Destroyed) {
                diag::write_crash_report(&format!("wgpu device lost ({reason:?}): {msg}"));
                relaunch_after_device_loss();
                crate::exit(2);
            }
        });
        // D1.4: hang watchdog for every update()-driven mode. update() stamps liveness each
        // frame; long blocking phases stamp via breadcrumbs and progress pumps, so a stale
        // stamp really does mean "the app went silent" — the log then names the phase.
        diag::start_watchdog();
        install_fonts(&cc.egui_ctx); // brand typefaces (theme-independent); visuals applied below
        let gpu_name = render_state.adapter.get_info().name;
        // Which BACKEND (and so which shader-compiler stack: DX12 = FXC/DXC-compiled HLSL,
        // Vulkan = SPIR-V) built the running pipelines — a `--gputest` verdict or wrong-render
        // report is uninterpretable without it. Kept separate from `gpu_name`, which baseline
        // `same_gpu` comparisons match on verbatim.
        self.gpu_backend = format!("{:?}", render_state.adapter.get_info().backend);
        self.sysinfo = gather_system_info(Some(&gpu_name));
        self.gpu_name = gpu_name;
        self.max_texture_dim = render_state.device.limits().max_texture_dimension_2d;
        // `--worker-gpu SPEC`: a second device renders some of the settle's supersampling samples
        // (design/multi-gpu-live.md L2). `same` = a twin device on this adapter (the test rig).
        // `--render … --gpus SPEC`: open the other cards a still export splits across.
        if args_have_render_gpus() {
            self.open_export_cards(&render_state.adapter.get_info());
        }
        // The flag overrides Settings ▸ Rendering ▸ Second graphics card (`drive_worker_setting`).
        let worker_spec = effective_args().windows(2).find(|w| w[0] == "--worker-gpu").map(|w| w[1].clone());
        if let Some(spec) = worker_spec {
            self.worker_pinned = true;
            match gpu_worker::Worker::spawn(&spec, &render_state.adapter.get_info()) {
                Ok(w) => {
                    diag::set_second_device(Some(&w.name));
                    self.worker_ref_budget = Self::worker_budget_for(&w, spec == gpu_worker::SAME_CARD);
                    self.worker_state = gpu_worker::WorkerState::Running(w.name.clone());
                    self.gpu_worker = Some(w);
                }
                Err(e) => {
                    diag::log_line("worker", &format!("no worker GPU: {e}"));
                    self.worker_state = gpu_worker::WorkerState::Failed(e);
                }
            }
        }
        // Tell the operator they are watching a harness drive the app, not a person — the title
        // is the one place visible even when the window is behind others.
        if let Some(mode) = &self.test_banner {
            cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
                "{} — LIVE TEST ({mode})",
                crate::window_title()
            )));
        }
        apply_theme(&cc.egui_ctx, self.theme);
        // Last, with the device's error and loss handlers in place: the shaders, off this thread. A
        // one-shot render (`--render` and the modes of its flag) draws no live view, so it gets the
        // product-fusion probe alone, not the window's renderer (`startup_shaders`).
        self.startup_gpu = startup_shaders::StartupGpu::start(render_state, !self.render_cli.run);
    }

    /// The app's STATE: everything except what needs the window's GPU and egui context, which
    /// [`Self::attach_gpu`] adds. `main` builds it BEFORE eframe creates the window and device, so
    /// a `--render` can start its reference build while they come up
    /// ([`Self::start_early_cli_reference`]; window + device creation is ~0.7 s).
    fn new_state(args: &[String]) -> Self {
        // CLI modes (headless, for automation / debugging):
        //   --benchmark [--out PATH]                    run the built-in benchmark, save, quit
        //   --render --out IMG [view options]           render one image, save, quit
        // Render view options: --fractal NAME, --center X Y, --zoom MAG, --size W,
        //   --ss N, --iter N, --julia, --julia-c RE IM, --palette IDX.
        // `args` already has any `@response-file` / `--args-file` expanded (see `main`).
        let out_path = args
            .iter()
            .position(|a| a == "--out" || a == "-o")
            .and_then(|i| args.get(i + 1))
            .map(std::path::PathBuf::from);
        let auto_benchmark = args.iter().any(|a| a == "--benchmark" || a == "--bench");
        // Standardized (pinned-settings) benchmark: --benchmark-std [--res RES] [--burnin N].
        // --burnin/--res on their own also imply it.
        let render_iter_mode = args.iter().any(|a| a == "--render-iter");
        // `--glitch-audit [N]`: an optional count. ABSENT (no value, or the next token is a flag)
        // takes the default; PRESENT but unreadable is an error, never a silent default.
        use crate::harness::glitchaudit::{AuditKind, DEFAULT_SAMPLES};
        let audit_count = |flag: &str| {
            args.iter().position(|a| a == flag).map(|i| match args.get(i + 1).filter(|s| !s.starts_with('-')) {
                None => DEFAULT_SAMPLES,
                Some(s) => crate::arg_parse::<usize>(flag, s, "a whole number of pixels").max(1),
            })
        };
        let audits = [
            (audit_count("--glitch-audit"), AuditKind::Correction),
            (audit_count("--tail-audit"), AuditKind::Tail),
            (audit_count("--renorm-audit"), AuditKind::Renorm),
            (audit_count("--band-audit"), AuditKind::Band),
            (audit_count("--pick-audit"), AuditKind::Pick),
        ];
        let chosen: Vec<_> = audits.iter().filter_map(|(n, k)| n.map(|n| (n, *k))).collect();
        if chosen.len() > 1 {
            eprintln!("fractadyne: --glitch-audit, --tail-audit, --renorm-audit, --band-audit and --pick-audit compare different renders; pass one");
            crate::exit(2)
        }
        let (glitch_audit, audit_kind) = match chosen.first() {
            Some(&(n, k)) => (Some(n), k),
            None => (None, AuditKind::Correction),
        };
        // `--render-lanes DIR`: every lane of the view's G-buffer as `.npy` files (coloring plan B9),
        // with `--lanes LIST` the statistics it accumulates besides the method's own. It takes the
        // view options `--render` does, so it rides on `run` as the strips below do.
        let render_lanes = args
            .iter()
            .position(|a| a == "--render-lanes")
            .map(|i| match args.get(i + 1).filter(|s| !s.starts_with('-')) {
                Some(d) => std::path::PathBuf::from(d),
                None => {
                    eprintln!("fractadyne: --render-lanes needs a folder to write the lanes to");
                    crate::exit(2)
                }
            });
        let lanes_stats = args.iter().position(|a| a == "--lanes").map(|i| {
            let list = args.get(i + 1).map(String::as_str).unwrap_or("");
            cli::lanes_stat_set(list).unwrap_or_else(|why| {
                eprintln!("fractadyne: --lanes {list:?}: {why}");
                crate::exit(2)
            })
        });
        if lanes_stats.is_some() && render_lanes.is_none() {
            eprintln!("fractadyne: --lanes only says what --render-lanes writes; pass --render-lanes DIR too");
            crate::exit(2)
        }
        // `--render-expmap DIR`: a dive as exponential-map strips (`expmap_render`). It takes the
        // same view options as `--render`, read by `apply_cli_render`, so it rides on `run`.
        let render_expmap = args
            .iter()
            .position(|a| a == "--render-expmap")
            .and_then(|i| args.get(i + 1))
            .map(std::path::PathBuf::from);
        // `--assemble DIR`: a zoom video (or frames) from a dive's strips (`assemble`).
        let assemble_dir = args
            .iter()
            .position(|a| a == "--assemble")
            .and_then(|i| args.get(i + 1))
            .map(std::path::PathBuf::from);
        // `--render-zoom-video F`: the dive into the view, as strips assembled into a video in one run.
        let zoom_video = args
            .iter()
            .position(|a| a == "--render-zoom-video")
            .and_then(|i| args.get(i + 1))
            .map(std::path::PathBuf::from);
        let auto_render = args.iter().any(|a| a == "--render")
            || render_iter_mode
            || render_lanes.is_some()
            || glitch_audit.is_some()
            || render_expmap.is_some()
            || assemble_dir.is_some()
            || zoom_video.is_some();
        let selftest = args.iter().any(|a| a == "--selftest" || a == "--selftest-list");
        let profile = args.iter().any(|a| a == "--profile");
        let bench_matrix = args.iter().any(|a| a == "--bench-matrix");
        let coloring_matrix = harness::coloring_matrix::Cli::from_args(args);
        let reusetest = args.iter().any(|a| a == "--reusetest");
        let resizetest = args.iter().any(|a| a == "--resizetest");
        let frametest = args.iter().any(|a| a == "--frametest");
        let val = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
        // Selftest sub-flags from the EXPANDED args (so @response-file works — see field docs).
        let selftest_filter = val("--selftest-filter").map(|s| s.to_ascii_lowercase());
        let selftest_list = args.iter().any(|a| a == "--selftest-list");
        let selftest_bless = args.iter().any(|a| a == "--bless");
        let selftest_bless_new_adapter = args.iter().any(|a| a == "--bless-new-adapter");
        // Standardized benchmark: --benchmark-std, or implied by --res / --burnin.
        let std_res = val("--res")
            .map(|s| arg_token("--res", s, BenchRes::from_token, "720p | 1080p | 4k | 5k"))
            .unwrap_or(BenchRes::P1080);
        // --burnin may carry a pass count (`--burnin 20`) or stand alone (defaults to 10).
        let burnin_flag = args.iter().any(|a| a == "--burnin");
        let std_passes = if burnin_flag {
            val("--burnin")
                .map(|s| arg_parse::<u32>("--burnin", s, "a pass count"))
                .unwrap_or(10)
                .clamp(1, 500)
        } else {
            1
        };
        // Dive depth: --depth <standard|ultra> (or the shorthand --ultra). Also implies a
        // standardized run.
        let ultra_flag = args.iter().any(|a| a == "--ultra");
        let std_depth = val("--depth")
            .map(|s| arg_token("--depth", s, BenchDepth::from_token, "standard | ultra"))
            .unwrap_or(if ultra_flag { BenchDepth::Ultra } else { BenchDepth::Standard });
        let auto_stdbench = args.iter().any(|a| a == "--benchmark-std")
            || burnin_flag
            || ultra_flag
            || args.iter().any(|a| a == "--res" || a == "--depth");
        // --render-tour FILE [--fps N] [--size W] [--height H] [--ss N] [--out DIR] [--mp4 [PATH]]
        let render_tour = val("--render-tour").map(std::path::PathBuf::from);
        // The value of a flag that must have one: `None` when the flag is absent, fatal when it is
        // present but the next token is missing or is itself an option.
        let required_value = |name: &str| -> Option<&String> {
            let i = args.iter().position(|a| a == name)?;
            match args.get(i + 1) {
                Some(v) if !v.starts_with("--") => Some(v),
                _ => {
                    eprintln!("fractadyne: {name} needs a value.");
                    crate::exit(2)
                }
            }
        };
        // Each flag stays OPTIONAL here: unset means the script's [render] block decides
        // (see TourRenderConfig::resolve), so a tour renders as authored with no flags at all.
        // --size accepts a bare width (`1920`) or `WIDTHxHEIGHT` (`5120x2160`); explicit --height
        // overrides the height from --size.
        // Unreadable is FATAL, absent is not — the same rule `--order` below already states.
        // A tour is the long job: silently rendering four hours of frames at the script's size
        // because the `--size` you passed was mistyped is the costliest version of this defect.
        let (size_w, size_h) = val("--size").map(|s| arg_size("--size", s)).unwrap_or((None, None));
        let tour_cli = scripting::TourRenderConfig {
            fps: val("--fps").map(|s| {
                let f = arg_parse::<f64>("--fps", s, "a number");
                if f > 0.0 {
                    f
                } else {
                    eprintln!("fractadyne: --fps must be greater than 0 (got \"{s}\").");
                    crate::exit(2)
                }
            }),
            width: size_w,
            height: val("--height")
                .map(|s| arg_parse::<u32>("--height", s, "a whole number"))
                .or(size_h),
            ss: val("--ss").map(|s| arg_parse::<u32>("--ss", s, "a whole number")),
            out: out_path.clone(),
            prefix: val("--prefix").cloned(),
            // --mp4 [PATH]: presence enables ffmpeg encoding after the render. A following
            // non-flag token is the output path; otherwise `<out-dir>/<prefix>.mp4`.
            mp4: args.iter().position(|a| a == "--mp4").map(|i| {
                args.get(i + 1).filter(|s| !s.starts_with('-')).map(std::path::PathBuf::from)
            }),
            // --segment NAME: render only that chapter, keeping the global frame numbering.
            segment: val("--segment").cloned(),
            // --segments N --segment-index K: shard the timeline for multi-machine rendering.
            // Sharding is the case where a silent default corrupts a DISTRIBUTED job: an
            // unreadable --segments used to mean "no sharding", so one node quietly rendered the
            // WHOLE timeline, and an unreadable --segment-index meant shard 0, so two nodes
            // rendered the same frames and the rest were never rendered at all.
            segments: val("--segments").map(|s| arg_parse::<u32>("--segments", s, "a whole number")),
            segment_index: val("--segment-index")
                .map(|s| arg_parse::<u32>("--segment-index", s, "a whole number")),
            // --dry-run: print the resolved frame plan and exit without rendering.
            dry_run: args.iter().any(|a| a == "--dry-run"),
            // --order sequential|progressive|deepest: which ORDER frames render in (indices
            // unchanged). A typo must not silently fall back to sequential — a farm script would
            // then lose the preview it asked for without a trace.
            order: match val("--order") {
                None => crate::scripting::FrameOrder::Sequential,
                Some(w) => crate::scripting::FrameOrder::parse(w).unwrap_or_else(|| {
                    eprintln!("--order must be `sequential`, `progressive` or `deepest` (got \"{w}\")");
                    crate::exit(2);
                }),
            },
            // --overwrite / -y: replace existing frames without prompting.
            overwrite: args.iter().any(|a| a == "--overwrite" || a == "-y"),
            // --resume: keep already-rendered frames and render only the missing ones (restart).
            resume: args.iter().any(|a| a == "--resume"),
            // The render-farm flags (design/remote-rendering.md, Phase 0). Each takes a value, and
            // present-without-one is FATAL rather than "not given": a trailing `--frames` read as
            // absent would render the whole tour on every machine of the farm.
            frames: required_value("--frames").map(|s| match scripting::parse_frame_range(s) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("fractadyne: {e}");
                    crate::exit(2)
                }
            }),
            norm_anchors: required_value("--norm-anchors").map(std::path::PathBuf::from),
            dump_norm_anchors: required_value("--dump-norm-anchors").map(std::path::PathBuf::from),
            farm_child: args.iter().any(|a| a == "--farm-child"),
            no_reference_reuse: args.iter().any(|a| a == "--no-reference-reuse"),
        };
        // Flags that only mean something to a tour render are refused without one, not ignored:
        // `--frames 0..10` on a plain launch opening the GUI would look like it had worked.
        if render_tour.is_none() {
            // A zoom video's strip run is a farm child too (`--render-expmap DIR --farm-child`).
            let strip_run = args.iter().any(|a| a == "--render-expmap");
            let stray = ["--frames", "--norm-anchors", "--dump-norm-anchors", "--farm-child"]
                .into_iter()
                .filter(|f| !(strip_run && *f == "--farm-child"))
                .find(|f| args.iter().any(|a| a == f));
            if let Some(f) = stray {
                eprintln!("fractadyne: {f} only applies to --render-tour FILE.");
                crate::exit(2);
            }
        }
        if args.iter().any(|a| a == "--expmap-plan") && !args.iter().any(|a| a == "--render-expmap") {
            eprintln!("fractadyne: --expmap-plan only applies to --render-expmap DIR.");
            crate::exit(2);
        }
        let profile_reps = val("--reps").and_then(|s| s.parse().ok()).unwrap_or(5u32);
        let profile_regions = val("--regions").cloned();
        let divetest = val("--divetest").map(std::path::PathBuf::from);
        let livetest = val("--livetest").map(std::path::PathBuf::from);
        // --uitest [DIR]: presence enables the UI walk; a following non-flag token is the output
        // base directory (else the share/logs default). Built lazily so a normal launch pays nothing.
        // --shot LOCATION [--out PATH] [--size WxH]: the published-screenshot regenerator.
        // Fatal on a missing location rather than defaulting to one: this writes a file
        // someone is about to publish.
        let harness::modes::Windowed {
            shot, uitest, soak, recordtest, autodive, motiontest, zoomtest, juliadive, dualsettle, chunk_sweep, deviceloss_repro,
        } = harness::modes::Windowed::from_args(args);
        let play_tour = val("--play").map(std::path::PathBuf::from);
        // Was the app launched to DO something specific, rather than to be explored? If so, no
        // first-run onboarding: a modal is either something nobody will ever click (a headless
        // harness) or something standing in front of the very thing the launch asked for.
        //
        // ⚠`--play` belongs here even though it is a perfectly ordinary windowed run, and leaving
        // it out was a real bug: the 2026-08-15 Radeon repro played its tour with the welcome
        // dialog sitting on top of it. That one did not block the tour — `--play` drives the live
        // view, so the dispatches underneath carried on and the measurement survived — but it
        // obscured the view being investigated, and the same omission against a harness that DOES
        // wait for a clean state is the hang this predicate exists to prevent. The question to ask
        // of a new flag is "did the user ask for a specific outcome?", not "is it headless?".
        let launched_for_a_task = livetest.is_some()
            || recordtest.is_some()
            || shot.is_some()
            || divetest.is_some()
            || uitest.is_some()
            || juliadive.is_some()
            || dualsettle.is_some()
            || autodive.is_some()
            || motiontest.is_some()
            || zoomtest.is_some()
            || chunk_sweep.is_some()
            || deviceloss_repro.is_some()
            || play_tour.is_some()
            || selftest
            || bench_matrix
            || coloring_matrix.is_some()
            || profile
            || reusetest
            || resizetest
            || frametest
            || auto_render
            || auto_benchmark;
        let livetest_quick = args.iter().any(|a| a == "--quick");
        // `--livetest TOUR --method KEY` (coloring plan B1b). An unknown key is fatal: a silent
        // Smooth would pass a method tour that never ran the method.
        let livetest_method = livetest.as_ref().and(val("--method")).map(|m| match ColorMethod::parse_key(m) {
            Some(k) => k,
            None => {
                eprintln!("fractadyne: --method: unknown coloring \"{m}\".");
                crate::exit(2)
            }
        });
        let frametest_steps = val("--steps").and_then(|s| s.parse().ok()).unwrap_or(40u32);
        let frametest_hold = val("--hold").and_then(|s| s.parse().ok()).unwrap_or(4u32);
        let frametest_dive = val("--dive").and_then(|s| s.parse::<f64>().ok()).unwrap_or(30.0);
        // --frametest --center X Y: dive at a custom point (default: the seahorse). Lets the
        // harness measure per-frame live-path costs along a REAL deep-dive line (a 34-digit
        // seahorse is precision-noise past ~1e34×, whose escaped-early references behave nothing
        // like a genuine filament dive's).
        let frametest_center = args
            .iter()
            .position(|a| a == "--center")
            .and_then(|i| match (args.get(i + 1), args.get(i + 2)) {
                (Some(x), Some(y)) => Some((x.clone(), y.clone())),
                _ => None,
            });
        let auto_benchmark_out = out_path.clone();
        let auto_render_out = out_path.clone();

        // ⭐LIVE TEST banner. A harness that drives a real window (livetest, motiontest, uitest, …)
        // is easily mistaken for an interactive session left open — that confusion happened on
        // 2026-09-09. Label such a window: a red banner across the top, on by default whenever this
        // is a windowed task run (`launched_for_a_task`, the same signal that suppresses the welcome
        // modal), overridable with `--test-banner` / `--no-test-banner`. It is a foreground egui
        // overlay OUTSIDE the fractal texture, so — like the toolbar and the Controls panel — it is
        // excluded from everything the goldens, the F3 corpus and `--livetest` compare (those read
        // the render target), and it captures no input, so `--uitest`'s synthetic clicks pass through.
        let test_banner = {
            let force_on = args.iter().any(|a| a == "--test-banner");
            let force_off = args.iter().any(|a| a == "--no-test-banner");
            harness::banner::test_banner_on(launched_for_a_task, force_on, force_off).then(|| {
                // A best-effort specific mode name; the "LIVE TEST" umbrella already distinguishes a
                // harness window from an interactive one, so an unmatched task is simply "harness".
                if livetest.is_some() { "livetest" }
                else if motiontest.is_some() { "motiontest" }
                else if zoomtest.is_some() { "zoomtest" }
                else if uitest.is_some() { "uitest" }
                else if juliadive.is_some() { "juliadive" }
                else if dualsettle.is_some() { "dualsettle" }
                else if autodive.is_some() { "autodive" }
                else if divetest.is_some() { "divetest" }
                else if chunk_sweep.is_some() { "chunk-sweep" }
                else if recordtest.is_some() { "recordtest" }
                else if play_tour.is_some() { "play-tour" }
                else if reusetest { "reusetest" }
                else if resizetest { "resizetest" }
                else if frametest { "frametest" }
                else { "harness" }
                .to_string()
            })
        };
        // The window title carries it too, so alt-tab and the taskbar name a test window even when
        // it is behind others — sent by `attach_gpu`, once there is a window to title.

        // Restore the last session (or defaults). The center comes from the
        // full-precision decimal strings when present (deep-zoom locations survive
        // restart); older session files without them fall back to the f64 fields.
        // ⭐`load_for_app`, not `load_with_status`: a file this build does not take in whole is copied
        // aside BEFORE the autosave can replace it (review 2026-11-16: one bad value cost a user every
        // setting, and a newer build's session was overwritten by an older one).
        // ...with the coloring's choice keys checked: one this build does not know would otherwise
        // load as its default and say nothing (`coloring_fields::unknown_choices`).
        let (mut s, state_load, state_kept) =
            fractadyne_state::load_for_app_with(|s| crate::coloring_fields::unknown_choices(&s.coloring));

        // MPFR (accelerated build) startup state, and whether it CHANGED since the last run. A
        // change — the DLLs appearing or disappearing — is announced even when the recurring
        // "missing" warning has been silenced, because a state change is news, not nagging. Only the
        // accelerated build (`is_accel_build`) records the state; the standard build preserves it.
        let is_accel_build = fractadyne_core::available_backends().len() > 1;
        let mpfr_present_now = is_accel_build && fractadyne_core::mpfr_runtime_available();
        let mpfr_fell_back = STARTUP_BACKEND_NOTICE.get().is_some();
        let mpfr_changed_to_missing = mpfr_fell_back && s.mpfr_present_last == Some(true);
        let mpfr_changed_to_present = mpfr_present_now && s.mpfr_present_last == Some(false);
        // The missing-libraries dialog shows when we fell back AND either it is not silenced OR the
        // state just changed to missing (which overrides the silence).
        let show_mpfr_missing = mpfr_fell_back
            && !launched_for_a_task
            && (!s.mpfr_warning_suppressed || mpfr_changed_to_missing);

        // ⭐WHICH session this run is using, on the record. Every setting with no CLI flag —
        // coloring method, DE/lighting, series approximation, glitch correction — comes from that
        // file, so "which file, and did it actually load" is the first question behind any "why
        // does this render look different" report. It is also what makes a staged session
        // VERIFIABLE: `parse_with_status` falls back to defaults on an unparseable file, so a
        // harness that stages one (the F3 corpus generator) would otherwise render with defaults
        // and never know. `FRACTADYNE_CONFIG_DIR` relocates the file this names.
        crate::diag::log_line(
            "start",
            &format!(
                "session: {} — {}",
                fractadyne_state::state_location_display(),
                match &state_load {
                    fractadyne_state::StateLoad::Ok => "loaded".to_string(),
                    fractadyne_state::StateLoad::Fresh => "none (defaults)".to_string(),
                    fractadyne_state::StateLoad::Unreadable =>
                        "UNREADABLE, ignored (defaults)".to_string(),
                    fractadyne_state::StateLoad::Newer(v) => format!("loaded, newer format v{v}"),
                    fractadyne_state::StateLoad::Partial(keys) if keys.is_empty() =>
                        "loaded, NOT UTF-8 (unreadable bytes replaced)".to_string(),
                    fractadyne_state::StateLoad::Partial(keys) =>
                        format!("loaded PARTLY, back to defaults: {}", keys.join(", ")),
                }
            ),
        );
        if let Some(k) = &state_kept {
            crate::diag::log_line("start", &format!("session: the file as it was is kept as {}", k.display()));
        }
        // ⭐Held to the ranges the app can set before anything below reads it (review finding 9).
        let fixed = session_sanitize::sanitize(&mut s);
        if !fixed.is_empty() {
            crate::diag::log_line("start", &format!("session: out of range or not a number, reset: {}", fixed.join(", ")));
        }
        // ⭐A pre-release build with NO saved choice starts on the Beta update track. The first
        // public announcement points at a beta, and whoever downloads it should hear about the next
        // beta without first finding View ▸ Settings ▸ Updates. Only when the session came back as
        // defaults — a fresh install, or a file that could not be read — because a saved "stable"
        // is a choice and is kept. Written into the state so the session records it explicitly.
        // The launch check itself stays opt-in; this decides only which track a check follows.
        if matches!(
            &state_load,
            fractadyne_state::StateLoad::Fresh | fractadyne_state::StateLoad::Unreadable
        ) {
            let track = update::default_track_for(&update::running_version());
            if track != update::UpdateTrack::from_str(&s.update_track) {
                s.update_track = track.as_str().to_string();
                crate::diag::log_line(
                    "start",
                    &format!(
                        "update track: {} — the default for a pre-release build with no saved session",
                        track.as_str()
                    ),
                );
            }
        }
        // Surface a warning (once the UI is up) if the session file was written by a newer build
        // than this one can fully account for. Worded once `app` is built (below), because the
        // interface's language is chosen while it is.
        let state_load_note = state_load.clone();
        let theme = ThemeMode::from_key(&s.theme);
        // (Applied to the egui context by `attach_gpu`.)
        let mut viewport = Viewport::new(1280.0, 720.0);
        viewport.center_x = fractadyne_core::parse_bf(&s.center_x_str)
            .unwrap_or_else(|| fractadyne_core::BigFloat::from_f64(s.center_x, 64));
        viewport.center_y = fractadyne_core::parse_bf(&s.center_y_str)
            .unwrap_or_else(|| fractadyne_core::BigFloat::from_f64(s.center_y, 64));
        viewport.units_per_pixel = match restored_units_per_pixel(
            s.units_per_pixel,
            s.units_per_pixel_e,
        ) {
            Some(upp) => upp,
            None => {
                diag::log_line(
                    "start",
                    &format!(
                        "session zoom is UNUSABLE (mantissa={}, exp={}) — opening at the default view, keeping the saved center",
                        s.units_per_pixel, s.units_per_pixel_e
                    ),
                );
                Viewport::new(1280.0, 720.0).units_per_pixel
            }
        };
        viewport.precision =
            fractadyne_core::precision_for_octaves(viewport.log2_magnification().max(0.0).ceil() as u64);
        // The view's rotation (design/view-rotation.md); the crash-loop guard's Home below unturns it.
        viewport.rotation = fractadyne_core::wrap_rotation(s.rotation);
        // ⭐⭐**Crash-loop guard companion (see `relaunch_after_device_loss`).** A GPU-loss RELAUNCH
        // must NOT come back up on the exact view that lost the device — restoring it verbatim is the
        // loop the 2026-09-10 field capture hit: a deep interior minibrot rebuilt its 7.45M-sample
        // reference and died again, and the restart kept landing on it. Everything else from the
        // session still applies (fractal, palette, coloring, window); only the VIEW opens at Home,
        // which is trivially renderable, so the restart RECOVERS instead of re-crashing. The lost
        // location is still in the session file and the crash report if the user wants to return to
        // it deliberately. Detected by the same env var the relaunch handler sets on the child.
        // W7 (§5.7): the depth and the iteration setting the previous session was saved with, read
        // before a device-loss relaunch resets the view (`apply_session_outcome`, once the app is built).
        let ended_at_log2mag = viewport.log2_magnification();
        let saved_ask = session_outcome::Ask { max_iter: s.max_iter, auto_iter: s.auto_iter };
        if std::env::var_os("FRACTADYNE_RESTARTED_AFTER_GPU_LOSS").is_some() {
            viewport.reset();
            diag::log_line(
                "start",
                "GPU-loss recovery relaunch — opening at Home, not the view that lost the device (crash-loop guard)",
            );
        }
        // Restore the saved fractal family (so the view you left is fully recreated).
        let mut fractal = FractalKind::from_name(&s.fractal).unwrap_or(FractalKind::Mandelbrot);
        // …and the custom formula, rebuilt from its text. One that no longer compiles is dropped
        // (with a log line), and a view that showed it falls back to Mandelbrot.
        let custom = if s.custom_formula.trim().is_empty() {
            None
        } else {
            let params: Vec<(f64, f64)> = s.custom_params.iter().map(|p| (p[0], p[1])).collect();
            let made = formula_slice::Slice::from_text(&s.custom_slice)
                .and_then(|slice| custom_formula::CustomFormula::compile_sliced(&s.custom_formula, &params, slice));
            match made {
                Ok(c) => Some(std::sync::Arc::new(c)),
                Err(e) => {
                    diag::log_line("start", &format!("saved custom formula dropped: {e}"));
                    None
                }
            }
        };
        if fractal == FractalKind::Custom && custom.is_none() {
            fractal = FractalKind::Mandelbrot;
        }
        if let Some(c) = &custom {
            calibration::set_custom_factor(c.shader.cost_factor);
        }
        // The Life universe and the L-system, restored after the app exists (they are applied
        // through the app).
        let life_text = s.life.clone();
        let lsystem_text = s.lsystem.clone();
        // The masses (design/masses.md §15), as a view file's lines.
        let masses_saved = s.masses.clone();
        // The center's expression and the dual view's Julia pane camera, put back once the app
        // exists (review findings 11 and 8). Not after a GPU-loss relaunch, which opens at Home.
        let center_expr_text = s.center_expr.clone();
        let julia_pane = (s.julia_view_center_re.clone(), s.julia_view_center_im.clone(), s.julia_view_upp_log2, s.julia_view_rotation);
        let restarted_after_gpu_loss = std::env::var_os("FRACTADYNE_RESTARTED_AFTER_GPU_LOSS").is_some();

        // The libraries, each with its notice when it did not read whole (review finding 1). What
        // was read is also each one's merge base (finding 16).
        let (bookmarks, bookmarks_note) = Self::load_bookmarks();
        let (saved_gradients, gradients_note) = Self::load_saved_gradients();
        let mut app = Self {
            viewport,
            fractal,
            custom,
            life: Default::default(),
            lsystem: Default::default(),
            formula_dialog: ui::formula_dialog::FormulaDialog { textbook: s.formula_textbook, ..Default::default() },
            formula_library: Default::default(),
            // Loaded below, where a file that cannot be read can queue its toast.
            saved_formulas: Vec::new(),
            julia_c: (s.julia_c_re, s.julia_c_im),
            julia_mode: s.julia_mode && fractal.supports_julia(),
            click_zoom: s.click_zoom,
            click_zoom_snap: s.click_zoom_snap,
            snap_solve: None,
            pre_switch_job: None,
            speed_recheck: None,
            speed_probe_floatexp: None,
            julia_pin: None,
            dual: s.dual && fractal.supports_julia(),
            dual_split: s.dual_split.clamp(DUAL_SPLIT_MIN, DUAL_SPLIT_MAX),
            fullscreen: false,
            menu_bar_id: None,
            test_banner,
            // Home for now; the saved pane camera is put back once the app exists (review finding 8).
            julia_viewport: {
                let mut v = Viewport::new(800.0, 800.0);
                v.center_x = fractadyne_core::BigFloat::from_f64(0.0, 64);
                v.center_y = fractadyne_core::BigFloat::from_f64(0.0, 64);
                v
            },
            pointer: PointerState::default(),
            zoom_snap: zoom_snap::ZoomSnap::default(),
            home_anim: None,
            autopilot: AutopilotState {
                active: false,
                aim: (0.5, 0.5),
                lead: (0.5, 0.5),
                goal: None,
                speed: 0.0,
                retarget_t: f64::NEG_INFINITY,
                eval_t: 0.0,
                stepping: false,
                eval_interval: 0.0,
                speed_cap: f64::INFINITY,
                cadence_stretched: false,
                dive_log2: s.autopilot_dive_log2,
                priority: crate::autopilot::AutopilotPriority::parse(&s.autopilot_priority)
                    .unwrap_or_default(),
                target: crate::autopilot::AutopilotTarget::parse(&s.autopilot_target)
                    .unwrap_or_default(),
                misi: None,
                misi_turn_anchor: None,
                misi_solve: None,
                ref_wait: None,
                step_wait: None,
                step_wait_logged: false,
            },
            anim: AnimationState {
                show_orbits: s.show_orbits,
                tour_orbit: None,
                tour_orbit_look: orbit_marks::OrbitLook::default(),
                orbit_normalize: s.orbit_normalize,
                orbit_anim: s.orbit_anim,
                orbit_anim_speed: s.orbit_anim_speed,
                orbit_phase: 0.0,
                orbit_hue: 0.0,
                palette_anim: PaletteAnim::from_key(&s.palette_anim),
                palette_anim_speed: s.palette_anim_speed,
                anim_dir: 1.0,
                light_spin_speed: s.anim_speed(s.light_spin_speed),
                glow_flow_speed: s.anim_speed(s.glow_flow_speed),
                trap_phase_speed: s.anim_speed(s.trap_phase_speed),
                random_palette: RandomPalette::new(0x9E37_79B9 ^ BUILD_SEQ.len() as u32),
                phase_stepped: [None, None],
                phase_step_at: 0.0,
                held: animating::Held::default(),
                listed: Vec::new(),
                listed_palette: None,
            },
            extras_undo: None,
            orbit_cache: std::cell::RefCell::new(None),
            basin_cache: std::cell::RefCell::new(None),
            cycle_stop_cache: std::cell::RefCell::new(None),
            masses: None,
            mass_track: std::cell::RefCell::new(None),
            mass_play: MassPlay::default(),
            masses_selected: None,
            cli_masses: None,
            playback: None,
            last_script: s.last_script.clone().map(std::path::PathBuf::from),
            last_dir: s.last_dir.clone().map(std::path::PathBuf::from),
            playback_restore: None,
            tour_coloring_base: None,
            tour_render: TourRenderUi::default(),
            zoom_video: Default::default(),
            ref_source: std::sync::atomic::AtomicU8::new(0),
            farm_client: Default::default(),
            farm_controller: Default::default(),
            diagnostics: Default::default(),
            selftest: harness::modes::SelftestCli {
                run: selftest,
                done: false,
                filter: selftest_filter,
                list: selftest_list,
                bless: selftest_bless,
                bless_new_adapter: selftest_bless_new_adapter,
            },
            profile: harness::modes::ProfileCli {
                run: profile,
                done: false,
                reps: profile_reps,
                regions: profile_regions,
                out: out_path.clone(),
            },
            frametest: harness::modes::FrametestCli {
                run: frametest,
                center: frametest_center,
                steps: frametest_steps,
                hold: frametest_hold,
                dive: frametest_dive,
            },
            bench: cli::BenchState {
                report: None,
                cfg: BenchConfig::default(),
                std: None,
                auto_std: auto_stdbench,
                auto_std_done: false,
                std_res,
                std_passes,
                std_depth,
                auto: auto_benchmark,
                auto_out: auto_benchmark_out,
                auto_done: false,
            },
            render_cli: cli::RenderCli {
                run: auto_render,
                out: auto_render_out,
                done: false,
                iter_mode: render_iter_mode,
                lanes: render_lanes,
                lanes_stats,
                expmap_opts: if render_expmap.is_some() || zoom_video.is_some() {
                    expmap_render::ExpmapCli::from_args(args)
                } else {
                    expmap_render::ExpmapCli::default()
                },
                expmap: render_expmap,
                assemble_opts: if assemble_dir.is_some() || zoom_video.is_some() {
                    assemble::AssembleCli::from_args(args)
                } else {
                    assemble::AssembleCli::default()
                },
                assemble: assemble_dir,
                zoom_video,
                audit: glitch_audit,
                audit_kind,
                tour: render_tour,
                tour_done: false,
                tour_cfg: tour_cli,
                play: play_tour,
                play_done: false,
            },
            harness: harness::modes::HarnessModes {
                bench_matrix,
                bench_matrix_done: false,
                coloring_matrix,
                reusetest,
                reusetest_done: false,
                resizetest,
                divetest,
                livetest,
                livetest_quick,
                livetest_method,
                livetest_dump: args.iter().any(|a| a == "--dump-images"),
                shot,
                uitest,
                uitest_central_w: None,
                uitest_drawn: None,
                uitest_worker_res: None,
                uitest_panel_w: None,
                uitest_held_aa: None,
                uitest_async_key: None,
                uitest_pointer: Default::default(),
                uitest_keys: Default::default(),
                uitest_sections: None,
                uitest_finish_sound: None,
                uitest_animations: None,
                uitest_held_clocks: None,
                uitest_extras: None,
                uitest_click_zoom: None,
                uitest_menu_target: None,
                uitest_slider_times: Vec::new(),
                uitest_dial_seen: None,
                uitest_dial_waits: 0,
                uitest_hold: None,
                uitest_modifiers: egui::Modifiers::NONE,
                uitest_sheet_budget: None,
                uitest_sheet_hold: false,
                uitest_zoom_angle: None,
                soak,
                recordtest,
                juliadive,
                dualsettle,
                chunk_sweep,
                deviceloss_repro,
                autodive,
                motiontest,
                zoomtest,
            },
            dialogs: DialogState {
                bench_open: false,
                bench_dialog_open: false,
                bookmarks_open: false,
                reset_confirm_open: false,
                orbit_cache_open: false,
                orbit_cache_confirm: false,
                // ⚠NEVER in a headless harness. The welcome modal is gated on a SESSION field, so
                // any harness given a fresh `FRACTADYNE_CONFIG_DIR` — which is exactly what a
                // hermetic run is — boots on "first run" and puts up a dialog nobody will ever
                // click. Measured 2026-08-15: `--livetest` under a wiped config reached the home
                // view in 0.85 s and then sat behind this modal, rendering frames but never
                // starting the tour. `--uitest` had already worked around it locally (it drives the
                // dialog on purpose); every other harness silently hung instead.
                //
                // The consequence was worse than one stuck run: it makes hermeticity and
                // automation mutually exclusive, so a torture rung with its own config dir would
                // block on EVERY live rung. Suppressing it for harness modes is what lets the
                // gates be reproducible.
                welcome_open: welcome_should_open(s.welcome_seen, launched_for_a_task),
                // Never in front of a harness: a modal would block --uitest/--livetest exactly the
                // way the welcome dialog once did.
                pending_view: None,
                pending_txt: None,
                crash_prompt_open: crate::diag::previous_session_unclean()
                    && !s.crash_prompt_disabled
                    && !launched_for_a_task,
                second_device_prompt: crate::diag::previous_session_second_device().filter(|_| {
                    !launched_for_a_task
                        && !gpu_worker::setting_spec(&s.live_worker_gpu).is_empty()
                        && !effective_args().iter().any(|a| a == "--worker-gpu")
                }),
                iteration_quarantine: None, // `apply_session_outcome`, once the app is built
                accelerated_open: false,
                open_fractal_dropdown: false,
                open_palette_dropdown: false,
                open_method_list: false,
                uitest_method_tooltip: None,
                uitest_autopilot_tooltip: false,
                help_open: false,
                help_section: 0,
                help_scroll_to_end: false,
                snapshot_choice_open: false,
                snapshot_choice_remember: true,
                // Show the MPFR-missing notice on first frame if we fell back at startup and the
                // user has not silenced it — never in front of a harness (a modal would block it).
                backend_notice: show_mpfr_missing
                    .then(|| STARTUP_BACKEND_NOTICE.get().cloned())
                    .flatten(),
                backend_notice_suppress: s.mpfr_warning_suppressed,
                right_panel_open: s.right_panel_open,
                settings_open: false,
                uitest_effects_open: None,
                uitest_effects_scroll: false,
                uitest_masses_scroll: false,
                uitest_inside_trap_scroll: false,
                uitest_navigate_scroll: false,
                uitest_angle_scroll: false,
                uitest_normalize_scroll: false,
                minimap: s.minimap,
                script_export_open: false,
                script_export_note: String::new(),
                script_export_secs: 30.0,
                // The MPFR-missing warning has its own dialog (`backend_notice`, above). The generic
                // notice is borrowed here for the opposite transition: the libraries being PRESENT
                // again after a previous run fell back — announced even if the missing warning was
                // silenced, because the state changed. Set once `app` is built (below), because
                // the interface's language is chosen while it is.
                notice: None,
                speed_notice: None,
                export_notice: false,
            },
            // The adapter facts (and the VRAM probe that needs the adapter's name) are filled in by
            // `attach_gpu`; no frame runs before it.
            sysinfo: SysInfo::default(),
            gpu_name: String::new(),
            gpu_backend: String::new(),
            report: ReportState::default(),
            feature_solve: None,
            allow_tiled_settle: false,
            prof: std::cell::Cell::new(harness::profile::ProfSetup::default()),
            fps_cap: (s.fps_cap > 0.0).then_some(s.fps_cap), // 0 = uncapped
            export: ExportState {
                open: false,
                width: s.export_width,
                ss: s.export_ss,
                format: ExportFormat::from_ext(&s.export_format),
                jpeg_quality: s.export_jpeg_quality.clamp(1, 100),
                avif_quality: s.export_avif_quality.clamp(1, 100),
                gif_colors: s.export_gif_colors.clamp(fractadyne_export::GIF_COLORS_MIN, fractadyne_export::GIF_COLORS_MAX),
                gif_dither: s.export_gif_dither,
                dual_mode: match s.export_dual_mode.as_str() {
                    "separate" => DualExport::Separate,
                    "active" => DualExport::ActiveOnly,
                    _ => DualExport::SideBySide,
                },
                aspect: s.export_aspect.clone(),
                // Start in Custom mode only if the restored size isn't one of the presets, so a
                // session saved at 1920×1080 reopens showing "Full HD 1080p".
                custom_size: false,
                notes: String::new(),
                status: None,
                task: None,
                prep: None,
                on_ui_thread: None,
                progress: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
                cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                last_dir: s.export_dir.clone().map(std::path::PathBuf::from),
                started: None,
                open_after: s.export_open_after,
                all_gpus: s.export_all_gpus,
                dest: None,
                pending_open: None,
            },
            gallery: GalleryState { dir: Self::pictures_dir(), ..Default::default() },
            gpu: None,
            render_state: None,
            hook_prepared: 0,
            startup_gpu: startup_shaders::StartupGpu::Ready,
            palette_browser: Default::default(),
            palette_luts: Default::default(),
            status_center: Default::default(),
            cmd_palette: crate::ui::command_palette::CommandPalette {
                recent: s
                    .palette_recent
                    .iter()
                    .take(crate::ui::command_palette::RECENT_MAX)
                    .cloned()
                    .collect(),
                ..Default::default()
            },
            panel_sections: crate::ui::command_palette::PanelSections {
                open: s.panel_sections.clone(),
                applied: false,
            },
            method_sheet: Default::default(),
            trap_fit: Default::default(),
            color_hook_dialog: Default::default(),
            trap_text_dialog: Default::default(),
            gpu_worker: None,
            export_extra: Vec::new(),
            worker_state: gpu_worker::WorkerState::Off,
            worker_for: None,
            worker_pinned: false,
            worker_start_rx: None,
            worker_cards: None,
            worker_cards_rx: None,
            bookmarks: bookmarks.clone(),
            saved_gradients: saved_gradients.clone(),
            library_base: LibraryBase { bookmarks, gradients: saved_gradients, formulas: Vec::new() },
            pending_thumb: None,
            heal_thumb: None,
            thumb_shot: None,
            snapshot_mode: SnapshotMode::from_str(&s.snapshot_mode),
            snapshot_request: false,
            snapshot_shot: None,
            mpfr_warning_suppressed: s.mpfr_warning_suppressed,
            // Record this run's MPFR state (accelerated build only; the standard build preserves the
            // last accelerated value, since they share the session file).
            mpfr_present_last: if is_accel_build {
                Some(mpfr_present_now)
            } else {
                s.mpfr_present_last
            },
            // Re-probe only when we actually fell back at startup (STARTUP_BACKEND_NOTICE was set).
            mpfr_recovery: STARTUP_BACKEND_NOTICE.get().is_some().then(|| MpfrRecovery {
                next_probe: std::time::Instant::now() + std::time::Duration::from_secs(3),
                announced: false,
            }),
            central_rect_px: [0, 0, 0, 0],
            thumb_cache: std::collections::HashMap::new(),
            bookmark_name: String::new(),
            nav: NavHistory::default(),
            goto: GotoDialog::default(),
            misi: ui::misiurewicz_explorer::MisiExplorer::default(),
            share: ShareDialog { include_thumb: s.share_include_thumb, ..Default::default() },
            toast: None,
            feature_period: None,
            center_expr: None,
            // Booted by the device-loss handler's relaunch? Tell the user why the window blinked,
            // AND why they are at Home rather than where they were: the crash-loop guard reopens at
            // Home instead of the view that lost the device, so the restart cannot immediately
            // reproduce the loss. Without this the restart (and the moved view) is a mystery.
            // Set once `app` is built (below), because the interface's language is chosen while it is.
            pending_toast: None,
            max_texture_dim: 0, // the device's, set by `attach_gpu`
            strip_floatexp: false,
            last_window_geom: None,
            last_good_view: [None, None],
            view_guard_trips: 0,
            view_guard_line: diag::LineLimiter::default(),
            driver_cache_told: false,
            dpi_hold: None,
            suppress_autosave: false,
            pending_state_warning: None, // set once `app` is built (below)
            minimap_tex: None,
            minimap_key: None,
            reticle_want: None,
            reticle_tex: None,
            reticle_key: None,
            reticle_anchor: None,
            coloring: coloring_from_session(&s, args),
            perf: Perf {
                // ⭐**Off unless the user has asked for it**, remembered in the session so the
                // asking happens once. ⚠An explicit flag outranks the stored answer without
                // changing it — `--no-perf` for a screenshot, `--perf` for a harness that wants the
                // diagnostics in frame, neither of which should redecide what the user prefers.
                enabled: {
                    let args = crate::effective_args();
                    if args.iter().any(|a| a == "--no-perf") {
                        false
                    } else if args.iter().any(|a| a == "--perf") {
                        true
                    } else {
                        s.perf_panel
                    }
                },
                ..Perf::default()
            },
            render_cfg: RenderConfig {
                max_iter: s.max_iter,
                auto_iter: s.auto_iter,
                series_approx: s.series_approx,
                glitch_correct: s.glitch_correct,
                use_bla: s.use_bla,
                zoom_rate: s.zoom_rate,
                snap_zoom: s.snap_zoom,
                click_zoom_factor: s.click_zoom_factor.clamp(1.5, 1000.0),
                work_budget_scale: s.work_budget_scale.clamp(0.25, 8.0),
                min_motion_res: s.min_motion_res.clamp(0.30, 1.0),
                prefer_detail: s.prefer_detail,
                worker_gpu: gpu_worker::clean_setting(&s.live_worker_gpu),
                show_timestamp: s.show_timestamp,
                show_zoom_target: s.show_zoom_target,
                finish_sound: s.finish_sound,
                aa: s.aa,
            },
            effects: effects_from_session(&s),
            // One switch for the "Fd" mark (design/command-palette.md §4.1). The session has two
            // keys for it, View's and the Welcome window's, and the mark showed only with both on:
            // read as that, and both are written with this one.
            watermark: s.watermark && s.show_watermark,
            show_location: s.show_location
                || args.iter().any(|a| a == "--show-location" || a == "--hud"),
            watermark_overlay: None,
            ui_scale: s.ui_scale.clamp(0.6, 2.5),
            theme,
            update_track: update::UpdateTrack::from_str(&s.update_track),
            update_check_on_launch: s.update_check_on_launch,
            language: crate::ui::language::LanguageState::start(
                &s.language,
                &s.language_system_seen,
                // A harness or offline job writes numbers as English does: its checks read them.
                if crate::is_task_invocation(args) { "" } else { &s.decimal_mark },
                crate::ui::language::run_language(args),
                crate::is_task_invocation(args),
            ),
            attach_bytes_per_sample: (0, 0), // (granted, available) — filled on the first frame
            blinken: crate::blinken::Overlay::from_session(&s.live_panel, &s.live_panel_corner, s.live_panel_opacity),
            blinken_last_iter: 0,
            crash_prompt_disabled: s.crash_prompt_disabled,
            update_rx: None,
            update_status: None,
            update_launch_checked: false,
            update_manual: false,
            update_prompt_open: false,
            ref_cache: [RefCache::default(), RefCache::default()],
            pending_coarse: [None, None],
            drawn: Default::default(),
            pending_install: [None, None],
            orbit_cache_mb: s.orbit_cache_mb.max(64),
            recompute_rx: [None, None],
            worker_ref_budget: 0,
            ref_prefetch: Vec::new(),
            ref_prefetch_interactive: false,
            hold_prefetch: Vec::new(),
            last_state: s,
            session_save_error: None,
            dirty_since: None,
        };
        // The notices worded at startup, now that `language` above has chosen the interface's
        // language: worded inside the struct, they would always have come out in English.
        if std::env::var_os("FRACTADYNE_RESTARTED_AFTER_GPU_LOSS").is_some() {
            app.pending_toast = Some(tr!(app_toast_gpu_recovered));
        }
        app.pending_state_warning = session_load_notice(&state_load_note, state_kept.as_deref());
        if mpfr_changed_to_present && !launched_for_a_task {
            app.dialogs.notice =
                Some((tr!(app_notice_mpfr_restored_title), fractadyne_core::mpfr_restored_message()));
        }
        if !life_text.trim().is_empty() {
            // Not shown here: the session's own `fractal` and view say what is on screen.
            if let Err(e) = app.apply_life_lines(&life_text, false) {
                diag::log_line("start", &format!("saved Life universe dropped: {e}"));
            }
        }
        if !lsystem_text.trim().is_empty() {
            if let Err(e) = app.apply_lsystem_lines(&lsystem_text, false) {
                diag::log_line("start", &format!("saved L-system dropped: {e}"));
            }
        }
        // The masses (design/masses.md §15), read as a view file's, repaired rather than dropped; a
        // `--mass` on the command line replaces them below (`apply_cli_masses`). Kept after a GPU-loss
        // relaunch too: the masses are not where a device was lost, the view is.
        if !masses_saved.trim().is_empty() {
            let read = masses_text::read_text(&masses_saved);
            for p in &read.problems {
                diag::log_line("start", &format!("saved masses: {p}"));
            }
            app.masses = read.masses;
        }
        if !restarted_after_gpu_loss {
            if !center_expr_text.trim().is_empty() {
                let get = |k: &str| {
                    let v = crate::meta_get(&center_expr_text, k);
                    (!v.is_empty()).then_some(v)
                };
                app.apply_center_expr_fields(&get);
            }
            let (re, im, l, rot) = &julia_pane;
            if !re.is_empty() && !app.apply_julia_pane(Some(re), Some(im), *l) {
                diag::log_line("start", "saved Julia pane camera unusable — the pane opens at its home view");
            } else if !re.is_empty() {
                app.julia_viewport.rotation = fractadyne_core::wrap_rotation(*rot);
            }
        }
        // W7 (§5.7): how the previous session ended, and whether its iteration setting comes back.
        if !launched_for_a_task {
            let end = if std::env::var_os("FRACTADYNE_RESTARTED_AFTER_GPU_LOSS").is_some() {
                session_outcome::SessionEnd::DeviceLost
            } else if diag::previous_session_unclean() {
                session_outcome::SessionEnd::Unclean
            } else {
                session_outcome::SessionEnd::Clean
            };
            let last = diag::frame_record::previous_session_last_plan();
            app.apply_session_outcome(session_outcome::SessionOutcome {
                end,
                at_log2mag: ended_at_log2mag,
                ask: saved_ask,
                admitted_budget: last.map(|(b, _)| b),
                mode_rate: last.map(|(_, r)| r),
            });
        }
        let (formulas, unreadable) = formula_library::load();
        app.library_base.formulas = formulas.clone();
        app.saved_formulas = formulas;
        // After a toast already queued (a device-loss restart says why the view moved).
        for note in [bookmarks_note, gradients_note, unreadable].into_iter().flatten() {
            app.queue_toast(note);
        }
        // `--bla` / `--no-bla` force BLA on/off for any headless mode (profiling / benchmark /
        // render), so it can be compared without a session file. Applied unconditionally (not just
        // the `--render` path) since `--profile`/`--benchmark` don't call `apply_cli_render`;
        // `--no-bla` wins if both are given.
        if args.iter().any(|a| a == "--bla") {
            app.render_cfg.use_bla = true;
        }
        if args.iter().any(|a| a == "--no-bla") {
            app.render_cfg.use_bla = false;
        }
        if args.iter().any(|a| a == "--no-watermark") {
            app.watermark = false;
        }
        if args.iter().any(|a| a == "--watermark") {
            app.watermark = true;
        }
        // The elapsed-time overlay, from the command line as well as the View menu, so a harness
        // run can be recorded and lined up against its own log without a human toggling anything.
        if args.iter().any(|a| a == "--show-timestamp") {
            app.render_cfg.show_timestamp = true;
        }
        if args.iter().any(|a| a == "--no-show-timestamp") {
            app.render_cfg.show_timestamp = false;
        }
        if args.iter().any(|a| a == "--show-zoom-target") {
            app.render_cfg.show_zoom_target = true;
        }
        if args.iter().any(|a| a == "--no-show-zoom-target") {
            app.render_cfg.show_zoom_target = false;
        }
        // The live-render front panel (key B), from the command line too, so a harness run can
        // show it (and screenshot it) without a session file.
        if let Some(i) = args.iter().position(|a| a == "--live-panel") {
            match args.get(i + 1).and_then(|v| crate::blinken::Size::from_name(v)) {
                Some(size) => app.blinken.size = size,
                None => eprintln!("fractadyne: --live-panel expects `off`, `strip`, `panel` or `full`"),
            }
        }
        // The autopilot's priority, from the command line as well as the panel, so a harness
        // dive can be run either way without editing a session file.
        if let Some(i) = args.iter().position(|a| a == "--autopilot-priority") {
            match args.get(i + 1).and_then(|v| crate::autopilot::AutopilotPriority::parse(v)) {
                Some(p) => app.autopilot.priority = p,
                None => eprintln!("fractadyne: --autopilot-priority expects `speed` or `quality`"),
            }
        }
        if let Some(i) = args.iter().position(|a| a == "--autopilot-target") {
            match args.get(i + 1).and_then(|v| crate::autopilot::AutopilotTarget::parse(v)) {
                Some(t) => app.autopilot.target = t,
                None => eprintln!("fractadyne: --autopilot-target expects `detail` or `misiurewicz`"),
            }
        }
        // Sound: `--no-sound` silences the render-finished tone (and `--sound` overrides
        // `FRACTADYNE_NO_SOUND` back on). Parsed before anything can finish a render.
        if args.iter().any(|a| a == "--no-sound") {
            crate::tone::set_muted(true);
        }
        if args.iter().any(|a| a == "--sound") {
            crate::tone::set_muted(false); // outranks FRACTADYNE_NO_SOUND without unsetting it
        }
        // `--farm-child`: one run of a render farm, launched by a render client. Pin what would
        // otherwise make the same frame differ between machines or runs — moving palette and light
        // animation, as `--shot` pins them (the watermark's display scale is pinned in
        // `cli_mode_ladder`, once egui knows the native one) — and
        // keep a machine that is rendering for someone else quiet.
        if app.render_cli.tour_cfg.farm_child {
            app.anim.palette_anim = PaletteAnim::Off;
            app.effects.light_anim = false;
            app.coloring.trap_phase_anim = false;
            crate::tone::set_muted(true);
        }
        if args.iter().any(|a| a == "--glitch") {
            app.render_cfg.glitch_correct = true;
        }
        if args.iter().any(|a| a == "--no-glitch") {
            app.render_cfg.glitch_correct = false;
        }
        // ⭐The on-disk orbit cache: ON for a session someone sits in front of, OFF for every
        // task invocation. A cached orbit makes a timed run look faster than the code is, a
        // determinism twin would hit its own first render, and the corpus must build what it
        // measures — so harnesses and offline jobs never touch it unless told to. The explicit
        // flags outrank the default either way (a CLI render of a visited location may want it).
        let orbit_cache_on = if args.iter().any(|a| a == "--no-orbit-cache") {
            false
        } else if args.iter().any(|a| a == "--orbit-cache") {
            true
        } else {
            !is_task_invocation(args)
        };
        refcache_persist::set_budget_bytes(app.orbit_cache_mb as u64 * 1024 * 1024);
        refcache_persist::set_enabled(orbit_cache_on);
        if orbit_cache_on {
            refcache_persist::warm();
        }
        if app.bench.auto {
            app.start_benchmark();
        }
        // The coloring hook (B10): the session's, from its file when that still reads (it may have
        // been edited since) and builds, else the text the session kept; `--coloring-hook FILE`
        // outranks both, and a file that does not build there ends the run (a render would silently
        // be the method's colors).
        let saved = &app.last_state;
        let (hook_saved, params_saved, path_saved) =
            (saved.coloring.coloring_hook.clone(), saved.coloring.coloring_hook_params.clone(), saved.coloring_hook_path.clone());
        app.restore_session_hook(&hook_saved, &params_saved, &path_saved);
        if let Some(i) = args.iter().position(|a| a == "--coloring-hook") {
            let Some(p) = args.get(i + 1).filter(|p| !p.starts_with("--")) else {
                eprintln!("fractadyne: --coloring-hook needs a .wgsl file");
                crate::exit(2);
            };
            if let Err(e) = app.coloring.hook.load_file(std::path::Path::new(p)) {
                eprintln!("fractadyne: --coloring-hook {p}: {e}");
                crate::exit(2);
            }
        }
        if let Some(i) = args.iter().position(|a| a == "--hook-params") {
            match args.get(i + 1).and_then(|v| coloring_hook::parse_params(v)) {
                Some(v) if app.coloring.hook.active.is_some() => app.coloring.hook.params.copy_from_slice(&v),
                Some(_) => {
                    eprintln!("fractadyne: --hook-params without a coloring hook (--coloring-hook FILE)");
                    crate::exit(2);
                }
                None => {
                    eprintln!("fractadyne: --hook-params takes four numbers, p1,p2,p3,p4");
                    crate::exit(2);
                }
            }
        }
        if app.render_cli.run {
            app.apply_cli_render(args);
        }
        // After the render's options, so the fractal is the one the masses are judged against.
        app.apply_cli_masses(args);
        // `--import-kfr FILE`: load a Kalles Fraktaler location at startup (and before any
        // `--render`), so it works both live and headless.
        if let Some(p) = args
            .iter()
            .position(|a| a == "--import-kfr")
            .and_then(|i| args.get(i + 1))
        {
            match app.load_kfr_file(std::path::Path::new(p)) {
                Ok(m) => println!("{m}"),
                Err(e) => eprintln!("--import-kfr: {e}"),
            }
        }
        // `--import-imagina FILE`: same, for an Imagina TEXT location. A second independent
        // implementation to cross-check the validation corpus against — we otherwise compare only
        // to Fraktaler-3 (and to our own arbitrary-precision CPU oracle).
        if let Some(p) = args
            .iter()
            .position(|a| a == "--import-imagina")
            .and_then(|i| args.get(i + 1))
        {
            match app.load_imagina_file(std::path::Path::new(p)) {
                Ok(m) => println!("{m}"),
                Err(e) => eprintln!("--import-imagina: {e}"),
            }
        }
        // (The deep-zoom reference of a restored session used to be re-installed here from a
        // one-slot `last_reference.bin`. It is now the ordinary case of the on-disk orbit cache:
        // the restored view's cold start finds its own orbit there — see `refcache_persist`.)
        // ⭐⭐**P1 MIGRATION.** A session written before segments became the source of truth carries
        // a stop list and no segments; build them now so the editor and the renderer both read one
        // representation. Lossless by construction — `from_stops` produces exactly the
        // `Linear`/`Rgb`/centered segments the old stop walk rendered — and pinned by
        // `a_legacy_stop_session_migrates_without_moving` rather than left as an argument.
        // ⚠Only when segments are ABSENT: a session that already has them (a `.ggr` import, or one
        // written after P1) must not have them overwritten from the derived stop list, which cannot
        // express their curves.
        if app.coloring.custom_segments.is_empty() && !app.coloring.custom_palette.is_empty() {
            app.rebuild_segments_from_palette();
        }
        app.nav.undo.push(app.snapshot_view()); // baseline for navigation undo
        app
    }

    /// Put the command line's masses back after a harness loaded its location file (`--shot`, the
    /// soak, the zoom test): a view file without masses has none (format 9, design/masses.md §15), and
    /// `--mass` on the command line wins over the file. Nothing without `--mass`.
    pub(crate) fn keep_cli_masses(&mut self) {
        if let Some(m) = &self.cli_masses {
            self.masses = Some(m.clone());
        }
    }

    /// The masses (design/masses.md), for every launch: `--mass X,Y,PULL[,SWIRL[,SOFT[,VX,VY[,PIN]]]]`,
    /// up to four (VX and VY the start velocity, PIN 1 for a pinned mass, §18), or `--mass-preset NAME`
    /// (a ready-made motion); `--mass-falloff 1|2`, `--mass-momentum M` (0 to 0.95, §17) and
    /// `--mass-time T` (how far along the motion is, 0 to 1000). A value the arithmetic would repair
    /// (`Mass::held`, `Masses::new`) is refused here instead: a typed setting is never changed without a
    /// word. A render of a family the masses do not apply to is refused too; a window just leaves them
    /// off (`masses_now`).
    fn apply_cli_masses(&mut self, args: &[String]) {
        use fractadyne_core::masses::motion::{Body, Motion, Preset, T_MAX};
        use fractadyne_core::masses::{Falloff, Mass, Masses, MASSES_MAX, MOMENTUM_MAX, SOFT_MIN};
        let mass_args: Vec<&String> = args
            .windows(2)
            .filter(|w| w[0] == "--mass")
            .map(|w| &w[1])
            .collect();
        let value_of = |flag: &str| {
            args.windows(2)
                .find(|w| w[0] == flag)
                .map(|w| w[1].as_str())
        };
        let falloff_arg = value_of("--mass-falloff");
        let momentum_arg = value_of("--mass-momentum");
        let time_arg = value_of("--mass-time");
        let preset_arg = value_of("--mass-preset");
        let optics_args = args
            .iter()
            .any(|a| a == "--element" || a == "--element-softness");
        if mass_args.is_empty()
            && falloff_arg.is_none()
            && momentum_arg.is_none()
            && time_arg.is_none()
            && preset_arg.is_none()
            && !optics_args
        {
            return;
        }
        if mass_args.len() > MASSES_MAX {
            eprintln!("fractadyne: --mass: at most {MASSES_MAX} masses, not {}.", mass_args.len());
            crate::exit(2)
        }
        if self.render_cli.run && !self.fractal.takes_masses() {
            let what = if mass_args.is_empty() {
                "--element: mirrors and lenses"
            } else {
                "--mass: masses"
            };
            eprintln!("fractadyne: {what} apply to the Mandelbrot set, the Multibrot sets and Burning Ship (and their Julia sets) only.");
            crate::exit(2)
        }
        let preset = preset_arg.map(|name| match Preset::from_key(name.trim()) {
            Some(p) if mass_args.is_empty() && falloff_arg.is_none() => p,
            Some(_) => {
                eprintln!("fractadyne: --mass-preset sets the masses and their falloff: give it without --mass and --mass-falloff.");
                crate::exit(2)
            }
            None => {
                let names: Vec<&str> = Preset::ALL.iter().map(|p| p.key()).collect();
                eprintln!("fractadyne: --mass-preset '{name}': one of {}.", names.join(", "));
                crate::exit(2)
            }
        });
        let mut list = Vec::new();
        let mut motion = Motion::default();
        for a in &mass_args {
            let parts: Vec<&str> = a.split(',').map(str::trim).collect();
            if !(3..=8).contains(&parts.len()) || parts.len() == 6 {
                eprintln!("fractadyne: --mass '{a}': give X,Y,PULL and, if wanted, SWIRL, SOFT, then VX,VY (the start velocity) and PIN (1 for a pinned mass), separated by commas.");
                crate::exit(2)
            }
            let num = |k: usize| {
                let v = arg_parse::<f64>("--mass", parts[k], "a number");
                if !v.is_finite() {
                    eprintln!("fractadyne: --mass '{a}': {} is not a finite number.", parts[k]);
                    crate::exit(2)
                }
                v
            };
            let m = Mass {
                x: num(0),
                y: num(1),
                pull: num(2),
                swirl: if parts.len() > 3 { num(3) } else { 0.0 },
                soft: if parts.len() > 4 { num(4) } else { Mass::NEW.soft },
            };
            if m.soft < SOFT_MIN {
                eprintln!("fractadyne: --mass '{a}': SOFT must be {SOFT_MIN} or more.");
                crate::exit(2)
            }
            let pinned = match parts.get(7) {
                None | Some(&"0") => false,
                Some(&"1") => true,
                Some(p) => {
                    eprintln!("fractadyne: --mass '{a}': PIN is 1 (pinned) or 0, not {p}.");
                    crate::exit(2)
                }
            };
            if parts.len() > 5 {
                motion.bodies[list.len()] = Body {
                    vx: num(5),
                    vy: num(6),
                    pinned,
                };
            }
            list.push(m);
        }
        let falloff = match falloff_arg {
            None => Falloff::Plane,
            Some(v) => match v.trim().parse::<u8>().ok().and_then(Falloff::from_power) {
                Some(f) => f,
                None => {
                    eprintln!("fractadyne: --mass-falloff '{v}': 1 (as 1/r) or 2 (as 1/r^2).");
                    crate::exit(2)
                }
            },
        };
        let momentum = match momentum_arg {
            None => 0.0,
            Some(v) => match v.trim().parse::<f64>() {
                Ok(m) if (0.0..=MOMENTUM_MAX).contains(&m) => m,
                _ => {
                    eprintln!(
                        "fractadyne: --mass-momentum '{v}': a number from 0 to {MOMENTUM_MAX}."
                    );
                    crate::exit(2)
                }
            },
        };
        motion.t = match time_arg {
            None => 0.0,
            Some(v) => match v.trim().parse::<f64>() {
                Ok(t) if (0.0..=T_MAX).contains(&t) => t,
                _ => {
                    eprintln!("fractadyne: --mass-time '{v}': a number from 0 to {T_MAX}.");
                    crate::exit(2)
                }
            },
        };
        let masses = match preset {
            Some(p) => {
                let m = p.setup();
                let bodies = m.motion().bodies;
                Masses::new(m.list().to_vec(), m.falloff, momentum).with_motion(Motion {
                    bodies,
                    t: motion.t,
                })
            }
            None => Masses::new(list, falloff, momentum).with_motion(motion),
        };
        let masses = masses.with_optics(cli_optics(args));
        self.masses = Some(masses);
        self.cli_masses = self.masses.clone();
        // With masses there is no distance estimate (`caps_now`): a distance coloring or effect asked
        // for changes nothing, and is said, as a family's own lack is in `apply_cli_render`.
        if self.masses_now().is_some() && self.fractal.caps().distance_estimate {
            let has = |flag: &str| args.iter().any(|a| a == flag);
            if has("--method") && self.coloring.color_method.needs_distance_estimate() {
                eprintln!("fractadyne: --method distance: with masses there is no distance estimate, so the picture is one color.");
            }
            for flag in [
                "--light",
                "--de",
                "--edge",
                "--edge-inside",
                "--equipotentials",
                "--equipotential-rays",
            ] {
                if has(flag) {
                    eprintln!("fractadyne: {flag} has no effect: with masses there is no distance estimate.");
                }
            }
        }
    }
}

impl FractadyneApp {
    /// Configure the view from `--render` CLI options (fractal / center / zoom / size
    /// / iterations / julia / palette). The actual render happens on the first frame.
    fn apply_cli_render(&mut self, args: &[String]) {
        let val = |name: &str| -> Option<&String> {
            args.iter().position(|a| a == name).and_then(|i| args.get(i + 1))
        };
        let two = |name: &str| -> Option<(&String, &String)> {
            args.iter()
                .position(|a| a == name)
                .and_then(|i| Some((args.get(i + 1)?, args.get(i + 2)?)))
        };
        if let Some(name) = val("--fractal") {
            match FractalKind::from_name(name) {
                Some(k) => self.fractal = k,
                None => {
                    eprintln!("fractadyne: --fractal: unknown family \"{name}\".");
                    crate::exit(2)
                }
            }
        }
        // `--formula "<step>"` [`--formula-params "re,im;re,im"`]: a custom formula, shown (implies
        // `--fractal Custom`). One that does not compile is an error, never a quiet fallback.
        if let Some(src) = val("--formula") {
            let params = match val("--formula-params") {
                None => Vec::new(),
                Some(p) => custom_formula::parse_params_line(p).unwrap_or_else(|| {
                    eprintln!("fractadyne: --formula-params: expected \"re,im;re,im;…\", got \"{p}\".");
                    crate::exit(2)
                }),
            };
            let slice = formula_slice::Slice::from_text(val("--formula-slice").map_or("", |s| s.as_str())).unwrap_or_else(|e| {
                eprintln!("fractadyne: --formula-slice: {e} (expected \"p1;slope re,im;anchor re,im\", or \"start;…;start re,im\").");
                crate::exit(2)
            });
            match custom_formula::CustomFormula::compile_sliced(src, &params, slice) {
                Ok(c) => {
                    calibration::set_custom_factor(c.shader.cost_factor);
                    self.custom = Some(std::sync::Arc::new(c));
                    self.fractal = FractalKind::Custom;
                }
                Err(e) => {
                    eprintln!("fractadyne: --formula: {e}");
                    crate::exit(2)
                }
            }
        } else if val("--formula-slice").is_some() {
            // Never ignored: without its formula it would draw something else.
            eprintln!("fractadyne: --formula-slice needs --formula \"<step>\".");
            crate::exit(2)
        } else if self.fractal == FractalKind::Custom && self.custom.is_none() {
            eprintln!("fractadyne: --fractal Custom needs --formula \"<step>\" (or a saved custom formula).");
            crate::exit(2)
        }
        self.julia_mode = self.fractal.supports_julia() && args.iter().any(|a| a == "--julia");
        if let Some((re, im)) = two("--julia-c") {
            self.julia_c = (
                arg_parse::<f64>("--julia-c", re, "a number"),
                arg_parse::<f64>("--julia-c", im, "a number"),
            );
        }
        // (The masses, `--mass` and `--mass-falloff`: `apply_cli_masses`, for every launch.)
        // --size: a bare width (`1920`) or `WIDTHxHEIGHT` (`5120x2160`). Set the viewport dimensions
        // *before* the center/zoom below — magnification is defined relative to the viewport height —
        // and drive the export width. A bare width keeps the current aspect.
        let (size_w, size_h) = val("--size").map(|s| arg_size("--size", s)).unwrap_or((None, None));
        if let Some(w) = size_w {
            let w = w.clamp(16, 16384);
            self.export.width = w;
            let h = size_h.map(|h| h.clamp(16, 16384)).unwrap_or_else(|| {
                ((w as f64) * self.viewport.height_px / self.viewport.width_px.max(1.0))
                    .round()
                    .clamp(16.0, 16384.0) as u32
            });
            self.viewport.width_px = w as f64;
            self.viewport.height_px = h as f64;
            // A HEIGHT given is the image's (`cli::cli_export_aspect`): the session's Export aspect
            // replaced it without a word (2026-12-03: a saved 16:9 turned `--size 640x400` into
            // 640x360). A CLI render never saves the session, so the user's own aspect is untouched.
            self.export.aspect = crate::cli::cli_export_aspect(size_h, &self.export.aspect);
        }
        // `--zoom-log2 L` sets magnification = 2^L directly. `--zoom` takes a magnification
        // string and goes through `parse_zoom_to_log2` — the SAME parser the go-to field uses,
        // which accepts grouped digits, a FRACTIONAL exponent ("1.0e23.9") and magnitudes past
        // f64 range. It used to be a bare `s.parse::<f64>().ok().unwrap_or(1.0)`, and both of
        // that line’s failure modes were silent: "1.0e23.9" does not parse as f64, so the run
        // fell back to 1× and rendered the WHOLE SET with exit status 0 (this is what the
        // benchmark kit’s zoom-sequence lane was measuring against), while "4.6e1105" parses
        // to +inf, which is the blank-frame class fixed in beta.125. A value we cannot read is
        // now FATAL: the alternative is a render that looks perfectly fine and is of somewhere
        // else entirely.
        // The zoom is read BEFORE the center: the center is parsed at the view's precision (see
        // `arg_center`).
        let log2mag: Option<f64> = if let Some(l) = val("--zoom-log2").map(|s| arg_parse::<f64>("--zoom-log2", s, "a number")) {
            Some(l)
        } else if let Some(z) = val("--zoom") {
            match parse_zoom_to_log2(z) {
                Some(l2) => Some(l2),
                None => {
                    eprintln!(
                        "fractadyne: --zoom: cannot read \"{z}\" as a magnification. Write \
                         it as a positive number, optionally in scientific notation — 7.9e23, \
                         1e1105, or 1.0e23.9 for a fractional exponent."
                    );
                    crate::exit(2);
                }
            }
        } else {
            None
        };
        // Center: explicit (at the view's precision) or the fractal's default.
        let center = two("--center").map(|(xs, ys)| arg_center("--center", xs, ys, log2mag.unwrap_or(0.0)));
        let (cx, cy) = center.unwrap_or_else(|| {
            let (dx, dy) = self.fractal.default_center();
            (
                fractadyne_core::BigFloat::from_f64(dx, 64),
                fractadyne_core::BigFloat::from_f64(dy, 64),
            )
        });
        match log2mag {
            Some(l2) => self.viewport.set_center_log2mag(cx, cy, l2),
            None => self.viewport.set_center_mag(cx, cy, 1.0),
        }
        // The view's rotation (design/view-rotation.md): the picture turned counterclockwise.
        if let Some(d) = val("--rotate").map(|s| arg_parse::<f64>("--rotate", s, "a number of degrees")) {
            self.viewport.rotation = fractadyne_core::wrap_rotation(d);
        }
        if let Some(ss) = val("--ss").map(|s| arg_parse::<u32>("--ss", s, "a whole number")) {
            self.export.ss = ss.clamp(1, 8);
        }
        if let Some(it) = val("--iter").map(|s| arg_parse::<u32>("--iter", s, "a whole number")) {
            // An explicit CLI count is honored (the validation corpus renders fixed-iteration
            // frames up to the millions); the ceiling only guards against absurd typos — the real
            // practical bound is the reference-build time, which is the caller's choice to spend.
            self.render_cfg.max_iter = it.clamp(16, 100_000_000);
            self.render_cfg.auto_iter = false;
        }
        // A palette's id, its name, or an older build's number for it. An unknown one is fatal, as
        // every option is (`arg_token`): it used to be clamped to the last preset, and a render then
        // came out in a palette nobody asked for.
        if let Some(p) = val("--palette").map(|s| {
            arg_token("--palette", s, fractadyne_color::preset_by_spec, "a palette such as lunar-new-year (or its number)")
        }) {
            self.coloring.palette_idx = p;
            // A preset overrides any persisted binary/duotone/custom palette.
            self.coloring.use_binary = false;
            self.coloring.use_duotone = false;
            self.coloring.use_custom_palette = false;
        }
        // ⭐**`--palette-map` is what makes the import verifiable.** `design/palette-import.md` §7
        // sets the bar at "render through the imported palette and compare against the source
        // application's own render of the same palette" — which needs a headless render through a
        // `.map`, not a GUI click. `--palette-map-smooth` blends the same entries instead of
        // banding them, so both readings can be compared against the same fixture.
        if let Some(path) = val("--palette-map") {
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-map: cannot read \"{path}\": {e}");
                crate::exit(2)
            });
            let m = fractadyne_color::import::parse_map(&text).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-map: \"{path}\" is not a .map palette — {e}");
                crate::exit(2)
            });
            let n = m.colors.len();
            self.coloring.custom_palette = m
                .colors
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let pos = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 };
                    [pos, c[0], c[1], c[2]]
                })
                .collect();
            self.coloring.custom_palette_flat = !args.iter().any(|a| a == "--palette-map-smooth");
            self.coloring.use_custom_palette = true;
            self.coloring.use_binary = false;
            self.coloring.use_duotone = false;
        }
        // ⭐`--palette-ugr` needs a NAME as well as a file, because a `.ugr` holds many gradients.
        // Without one the first is used and the run SAYS so — silently picking one of dozens and
        // reporting nothing is how a scripted comparison ends up measuring the wrong palette.
        if let Some(path) = val("--palette-ugr") {
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-ugr: cannot read \"{path}\": {e}");
                crate::exit(2)
            });
            let gs = fractadyne_color::import::parse_ugr(&text).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-ugr: \"{path}\" is not a .ugr palette file — {e}");
                crate::exit(2)
            });
            let g = match val("--palette-ugr-name") {
                Some(want) => gs
                    .iter()
                    .find(|g| {
                        g.name.eq_ignore_ascii_case(want)
                            || g.title.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(want))
                    })
                    .unwrap_or_else(|| {
                        let names: Vec<&str> = gs.iter().map(|g| g.name.as_str()).collect();
                        eprintln!(
                            "fractadyne: --palette-ugr-name: no gradient called \"{want}\" in \"{path}\". It contains: {}",
                            names.join(", ")
                        );
                        crate::exit(2)
                    }),
                None => {
                    if gs.len() > 1 {
                        eprintln!(
                            "fractadyne: --palette-ugr: \"{path}\" holds {} gradients; using \"{}\". Pass --palette-ugr-name to choose another.",
                            gs.len(),
                            gs[0].name
                        );
                    }
                    &gs[0]
                }
            };
            self.coloring.custom_palette = g
                .to_gradient()
                .to_stops()
                .into_iter()
                .map(|(pos, c)| [pos, c[0], c[1], c[2]])
                .collect();
            self.coloring.custom_palette_flat = false;
            self.coloring.use_custom_palette = true;
            self.coloring.use_binary = false;
            self.coloring.use_duotone = false;
        }
        // ⭐The lossless one: a `.ggr` segment IS a model segment, so this stores segments rather
        // than stops and no midpoint, blend curve or hue sweep is approximated on the way in.
        if let Some(path) = val("--palette-ggr") {
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-ggr: cannot read \"{path}\": {e}");
                crate::exit(2)
            });
            let g = fractadyne_color::import::parse_ggr(&text).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-ggr: \"{path}\" is not a .ggr gradient — {e}");
                crate::exit(2)
            });
            self.set_custom_segments(&g);
            self.coloring.use_binary = false;
            self.coloring.use_duotone = false;
        }
        // A swatch list: no positions, no interpolation semantics, so evenly spaced and linear.
        // ⚠BINARY — read as bytes; `read_to_string` would reject it as invalid UTF-8.
        if let Some(path) = val("--palette-ase") {
            let bytes = std::fs::read(path).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-ase: cannot read \"{path}\": {e}");
                crate::exit(2)
            });
            let colors = fractadyne_color::import::parse_ase(&bytes).unwrap_or_else(|e| {
                eprintln!("fractadyne: --palette-ase: \"{path}\" is not a .ase swatch list — {e}");
                crate::exit(2)
            });
            let used = fractadyne_color::resample_colors(&colors, PASTE_MAX_COLORS);
            let n = used.len();
            self.coloring.custom_palette = used
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let pos = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 };
                    [pos, c[0], c[1], c[2]]
                })
                .collect();
            self.coloring.custom_palette_flat = false;
            self.rebuild_segments_from_palette();
            self.coloring.use_custom_palette = true;
            self.coloring.use_binary = false;
            self.coloring.use_duotone = false;
        }
        if args.iter().any(|a| a == "--binary") {
            self.coloring.use_binary = true;
            self.coloring.use_duotone = false;
            self.coloring.use_custom_palette = false;
        }
        if args.iter().any(|a| a == "--light") {
            self.effects.light = true;
        }
        if let Some(a) =
            val("--light-angle").map(|s| arg_parse::<f32>("--light-angle", s, "a number of degrees"))
        {
            // Degrees, as the panel shows them (user, 2026-11-28; radians before), into the panel's
            // turn, 0 to 360.
            if a.is_finite() {
                self.effects.light_angle = a.rem_euclid(360.0);
            }
        }
        if args.iter().any(|a| a == "--de") {
            self.effects.de = true;
        }
        // The panel's coloring sliders, each limited to its slider's range. A value outside it is
        // fatal, as for `--iter-div`: the app can never show it, so clamping it quietly would
        // render something other than what was asked for. A setting for an effect that is off
        // changes no pixel, so it says so.
        let ranged = |name: &str, range: std::ops::RangeInclusive<f32>| -> Option<f32> {
            val(name).map(|s| {
                let v = arg_parse::<f32>(name, s, "a number");
                if !range.contains(&v) {
                    eprintln!(
                        "fractadyne: {name}: {v} is out of range; use {} to {}.",
                        range.start(),
                        range.end()
                    );
                    crate::exit(2)
                }
                v
            })
        };
        if let Some(c) = ranged("--cycle", slider_range::CYCLE) {
            self.coloring.cycle = c;
        }
        if let Some(o) = ranged("--offset", slider_range::OFFSET) {
            self.coloring.offset = o;
        }
        let light_off = |flag: &str| eprintln!("fractadyne: {flag} has no effect without --light (relief lighting is off).");
        let glow_off = |flag: &str| eprintln!("fractadyne: {flag} has no effect without --de (the distance glow is off).");
        if val("--light-angle").is_some() && !self.effects.light {
            light_off("--light-angle");
        }
        if let Some(h) = ranged("--light-height", slider_range::LIGHT_HEIGHT) {
            self.effects.light_height = h;
            if !self.effects.light {
                light_off("--light-height");
            }
        }
        // The relief's surface and highlight (coloring plan C5).
        if args.iter().any(|a| a == "--light-steep") {
            self.effects.light_steep = true;
            if !self.effects.light {
                light_off("--light-steep");
            }
        }
        let steep_off = |flag: &str| eprintln!("fractadyne: {flag} has no effect without --light-steep (the relief has one slope everywhere).");
        if let Some(v) = ranged("--light-steep-px", slider_range::RELIEF_STEEP_PX) {
            self.effects.light_steep_px = v;
            if !self.effects.light_steep {
                steep_off("--light-steep-px");
            }
        }
        if let Some(v) = ranged("--light-highlight", slider_range::RELIEF_HIGHLIGHT) {
            self.effects.light_highlight = v;
            if !self.effects.light_steep {
                steep_off("--light-highlight");
            }
        }
        if let Some(v) = ranged("--light-shininess", slider_range::RELIEF_SHININESS) {
            self.effects.light_shininess = v;
            if !self.effects.light_steep {
                steep_off("--light-shininess");
            }
        }
        if let Some(text) = val("--light-highlight-color") {
            let parts: Vec<Option<f32>> = text.split(',').map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite())).collect();
            match parts.as_slice() {
                [Some(r), Some(g), Some(b)] if [r, g, b].iter().all(|v| (0.0..=1.0).contains(*v)) => {
                    self.effects.light_highlight_color = [*r, *g, *b];
                }
                _ => {
                    eprintln!("fractadyne: --light-highlight-color: \"{text}\" is not three numbers from 0 to 1, such as 1,0.9,0.7.");
                    crate::exit(2)
                }
            }
            if !self.effects.light_steep {
                steep_off("--light-highlight-color");
            }
        }
        if let Some(s) = ranged("--glow-strength", slider_range::GLOW_STRENGTH) {
            self.effects.de_strength = s;
            if !self.effects.de {
                glow_off("--glow-strength");
            }
        }
        if let Some(w) = ranged("--glow-width", slider_range::GLOW_WIDTH) {
            self.effects.de_width = w;
            if !self.effects.de {
                glow_off("--glow-width");
            }
        }
        // Edge shading (coloring plan C3).
        if args.iter().any(|a| a == "--edge") {
            self.effects.edge = true;
        }
        if args.iter().any(|a| a == "--edge-inside") {
            self.effects.edge = true;
            self.effects.edge_inside = true;
        }
        let edge_off = |flag: &str| eprintln!("fractadyne: {flag} has no effect without --edge (edge shading is off).");
        if let Some(w) = ranged("--edge-width", slider_range::EDGE_WIDTH) {
            self.effects.edge_width = w;
            if !self.effects.edge {
                edge_off("--edge-width");
            }
        }
        if let Some(s) = ranged("--edge-strength", slider_range::EDGE_STRENGTH) {
            self.effects.edge_strength = s;
            if !self.effects.edge {
                edge_off("--edge-strength");
            }
        }
        if let Some(c) = val("--edge-curve") {
            match fractadyne_core::coloring::EdgeCurve::parse_key(c) {
                Some(x) => self.effects.edge_curve = x,
                None => {
                    eprintln!("fractadyne: --edge-curve: unknown curve \"{c}\"; use linear, sqrt, square, smooth or hard.");
                    crate::exit(2)
                }
            }
            if !self.effects.edge {
                edge_off("--edge-curve");
            }
        }
        if let Some(text) = val("--edge-color") {
            let parts: Vec<Option<f32>> = text.split(',').map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite())).collect();
            match parts.as_slice() {
                [Some(r), Some(g), Some(b)] if [r, g, b].iter().all(|v| (0.0..=1.0).contains(*v)) => {
                    self.effects.edge_color = [*r, *g, *b];
                }
                _ => {
                    eprintln!("fractadyne: --edge-color: \"{text}\" is not three numbers from 0 to 1, such as 0.1,0.05,0.2.");
                    crate::exit(2)
                }
            }
            if !self.effects.edge {
                edge_off("--edge-color");
            } else if self.effects.edge_inside {
                eprintln!("fractadyne: --edge-color has no effect with --edge-inside (the edges take the inside's color).");
            }
        }
        // Equipotential lines (coloring plan C10), and the rays among them (D1).
        if args.iter().any(|a| a == "--equipotentials") {
            self.effects.grid = true;
        }
        if args.iter().any(|a| a == "--equipotential-rays") {
            self.coloring.rays = true;
        }
        let grid_drawn = self.effects.grid || self.coloring.rays;
        let grid_off = |flag: &str| eprintln!("fractadyne: {flag} has no effect without --equipotentials or --equipotential-rays (neither is on).");
        if let Some(v) = ranged("--equipotential-spacing", slider_range::GRID_SPACING) {
            self.effects.grid_spacing = v;
            if !grid_drawn {
                grid_off("--equipotential-spacing");
            }
        }
        if let Some(v) = ranged("--equipotential-width", slider_range::GRID_WIDTH) {
            self.effects.grid_width = v;
            if !grid_drawn {
                grid_off("--equipotential-width");
            }
        }
        if let Some(v) = ranged("--equipotential-strength", slider_range::GRID_STRENGTH) {
            self.effects.grid_strength = v;
            if !grid_drawn {
                grid_off("--equipotential-strength");
            }
        }
        if let Some(text) = val("--equipotential-color") {
            let parts: Vec<Option<f32>> = text.split(',').map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite())).collect();
            match parts.as_slice() {
                [Some(r), Some(g), Some(b)] if [r, g, b].iter().all(|v| (0.0..=1.0).contains(*v)) => {
                    self.effects.grid_color = [*r, *g, *b];
                }
                _ => {
                    eprintln!("fractadyne: --equipotential-color: \"{text}\" is not three numbers from 0 to 1, such as 0.1,0.05,0.2.");
                    crate::exit(2)
                }
            }
            if !grid_drawn {
                grid_off("--equipotential-color");
            }
        }
        // `from_key` ends in `unwrap_or_default()`, so an unknown key silently colors Smooth.
        // Round-trip the key to tell "you asked for smooth" from "we could not read that".
        if let Some(m) = val("--method") {
            let picked = ColorMethod::from_key(m);
            if picked.key() != m.as_str() {
                eprintln!("fractadyne: --method: unknown coloring \"{m}\".");
                crate::exit(2)
            }
            self.coloring.color_method = picked;
        }
        if let Some(f) =
            val("--stripe-freq").map(|s| arg_parse::<f32>("--stripe-freq", s, "a number"))
        {
            self.coloring.stripe_freq = f.clamp(*slider_range::STRIPE_FREQ.start(), *slider_range::STRIPE_FREQ.end());
        }
        if let Some(n) =
            val("--stripe-tail").map(|s| arg_parse::<u32>("--stripe-tail", s, "a number of iterations"))
        {
            self.coloring.stripe_tail = true;
            self.coloring.stripe_tail_len = n.clamp(*slider_range::STRIPE_TAIL_LEN.start(), *slider_range::STRIPE_TAIL_LEN.end());
        }
        // The orbit-shape method's kind and its tail (coloring plan F3): 0 for the whole orbit.
        if let Some(k) = val("--orbit-shape") {
            let Some(kind) = fractadyne_core::coloring::ShapeKind::parse_key(k) else {
                eprintln!("fractadyne: --orbit-shape: unknown shape \"{k}\"; use spike, swirl, area, swept, modulus, step or path.");
                crate::exit(2)
            };
            self.coloring.orbit_shape = kind;
        }
        if let Some(n) = val("--shape-tail")
            .map(|s| arg_parse::<u32>("--shape-tail", s, "a number of iterations"))
        {
            self.coloring.shape_tail = n > 0;
            if n > 0 {
                self.coloring.shape_tail_len = n.clamp(
                    *slider_range::STRIPE_TAIL_LEN.start(),
                    *slider_range::STRIPE_TAIL_LEN.end(),
                );
            }
        }
        // The trap's tail (F4 part 5): on, at this length.
        if let Some(n) = val("--trap-tail").map(|s| arg_parse::<u32>("--trap-tail", s, "a number of iterations")) {
            self.coloring.trap_tail = true;
            self.coloring.trap_tail_len = n.clamp(*slider_range::TRAP_TAIL_LEN.start(), *slider_range::TRAP_TAIL_LEN.end());
        }
        if let Some(t) = val("--trap") {
            let picked = TrapType::from_key(t);
            if picked.key() != t.as_str() {
                eprintln!("fractadyne: --trap: unknown orbit trap \"{t}\".");
                crate::exit(2)
            }
            self.coloring.trap_type = picked;
        }
        // The trap's placement (coloring plan F4): its center, turn and size, each clamped into the
        // panel's range as a view file's are.
        if let Some(text) = val("--trap-center") {
            let parts: Vec<Option<f32>> = text.split(',').map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite())).collect();
            match parts.as_slice() {
                [Some(x), Some(y)] => {
                    let r = slider_range::TRAP_CENTER;
                    self.coloring.trap_place.center = [x.clamp(*r.start(), *r.end()), y.clamp(*r.start(), *r.end())];
                }
                _ => {
                    eprintln!("fractadyne: --trap-center: \"{text}\" is not two numbers, such as 0.25,-0.5.");
                    crate::exit(2)
                }
            }
        }
        if let Some(d) = val("--trap-rotation").map(|s| arg_parse::<f32>("--trap-rotation", s, "a number of degrees")) {
            let r = slider_range::TRAP_ROTATION;
            self.coloring.trap_place.rotation = d.clamp(*r.start(), *r.end());
        }
        if let Some(v) = val("--trap-size").map(|s| arg_parse::<f32>("--trap-size", s, "a number")) {
            let r = slider_range::TRAP_SIZE;
            self.coloring.trap_place.size = v.clamp(*r.start(), *r.end());
        }
        if let Some(d) = val("--trap-phase").map(|s| arg_parse::<f32>("--trap-phase", s, "a number of degrees")) {
            self.coloring.trap_place.phase = fractadyne_core::coloring::wrap_degrees(d);
        }
        if let Some(n) = val("--trap-harmonics").map(|s| arg_parse::<u32>("--trap-harmonics", s, "a whole number, 1 to 32")) {
            let r = slider_range::TRAP_HARMONICS;
            self.coloring.trap_place.harmonics = n.clamp(*r.start(), *r.end());
        }
        if let Some(n) = val("--trap-sine-harmonics").map(|s| arg_parse::<u32>("--trap-sine-harmonics", s, "a whole number, 1 to 32")) {
            let r = slider_range::TRAP_HARMONICS;
            self.coloring.trap_place.sine_harmonics = n.clamp(*r.start(), *r.end());
        }
        // The vibrating ring's settings (coloring plan §12).
        self.coloring.trap_place.waves =
            cli_trap_waves(&val, "--trap", self.coloring.trap_place.waves);
        // The outline trap's drawing (coloring plan F4, part 4), as Load SVG... reads it.
        if let Some(path) = val("--trap-outline") {
            match crate::trap_outline::read_svg_outline(std::path::Path::new(path)) {
                (name, Ok(o)) => self.coloring.set_outline(Some(o), name),
                (name, Err(reason)) => {
                    eprintln!("fractadyne: --trap-outline: {name}: {reason}.");
                    crate::exit(2)
                }
            }
        }
        // ...or from text in a font, as Text... makes it: a font the app carries, or a font file.
        if let Some(text) = val("--trap-text") {
            let font = val("--trap-font").map_or_else(crate::trap_text::FontChoice::default, |s| {
                crate::trap_text::FontChoice::parse(s)
            });
            match crate::trap_text::text_outline_in(text, &font) {
                Ok((o, name)) => self.coloring.set_outline(Some(o), name),
                Err(reason) => {
                    eprintln!("fractadyne: --trap-text: {reason}.");
                    crate::exit(2)
                }
            }
        } else if val("--trap-font").is_some() {
            eprintln!(
                "fractadyne: --trap-font: it names the font of --trap-text, which is not given."
            );
            crate::exit(2)
        }
        // The inside's own trap (the trap method's inside colored by a trap of its own).
        if let Some(t) = val("--interior-trap") {
            match (t.as_str(), TrapType::parse_key(t)) {
                ("same", _) => self.coloring.interior_trap = None,
                (_, Some(k)) => self.coloring.interior_trap = Some(k),
                _ => {
                    let keys: Vec<&str> = TrapType::ALL.iter().map(|t| t.key()).collect();
                    eprintln!("fractadyne: --interior-trap: unknown orbit trap \"{t}\"; use {} or same.", keys.join(", "));
                    crate::exit(2)
                }
            }
        }
        if let Some(text) = val("--interior-trap-center") {
            let parts: Vec<Option<f32>> = text.split(',').map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite())).collect();
            match parts.as_slice() {
                [Some(x), Some(y)] => {
                    let r = slider_range::TRAP_CENTER;
                    self.coloring.interior_trap_place.center = [x.clamp(*r.start(), *r.end()), y.clamp(*r.start(), *r.end())];
                }
                _ => {
                    eprintln!("fractadyne: --interior-trap-center: \"{text}\" is not two numbers, such as 0.25,-0.5.");
                    crate::exit(2)
                }
            }
        }
        // The point each trap turns around, an offset from its center (user 2026-12-08).
        for (flag, place) in [
            ("--trap-pivot", &mut self.coloring.trap_place),
            (
                "--interior-trap-pivot",
                &mut self.coloring.interior_trap_place,
            ),
        ] {
            if let Some(text) = val(flag) {
                let parts: Vec<Option<f32>> = text
                    .split(',')
                    .map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite()))
                    .collect();
                match parts.as_slice() {
                    [Some(x), Some(y)] => place.pivot = trap_pivot_from(*x, *y),
                    _ => {
                        eprintln!(
                            "fractadyne: {flag}: \"{text}\" is not two numbers, such as 0.5,0."
                        );
                        crate::exit(2)
                    }
                }
            }
        }
        if let Some(d) = val("--interior-trap-rotation").map(|s| arg_parse::<f32>("--interior-trap-rotation", s, "a number of degrees")) {
            let r = slider_range::TRAP_ROTATION;
            self.coloring.interior_trap_place.rotation = d.clamp(*r.start(), *r.end());
        }
        if let Some(v) = val("--interior-trap-size").map(|s| arg_parse::<f32>("--interior-trap-size", s, "a number")) {
            let r = slider_range::TRAP_SIZE;
            self.coloring.interior_trap_place.size = v.clamp(*r.start(), *r.end());
        }
        if let Some(d) = val("--interior-trap-phase").map(|s| arg_parse::<f32>("--interior-trap-phase", s, "a number of degrees")) {
            self.coloring.interior_trap_place.phase = fractadyne_core::coloring::wrap_degrees(d);
        }
        if let Some(n) = val("--interior-trap-harmonics").map(|s| arg_parse::<u32>("--interior-trap-harmonics", s, "a whole number, 1 to 32")) {
            let r = slider_range::TRAP_HARMONICS;
            self.coloring.interior_trap_place.harmonics = n.clamp(*r.start(), *r.end());
        }
        if let Some(n) =
            val("--interior-trap-sine-harmonics").map(|s| arg_parse::<u32>("--interior-trap-sine-harmonics", s, "a whole number, 1 to 32"))
        {
            let r = slider_range::TRAP_HARMONICS;
            self.coloring.interior_trap_place.sine_harmonics = n.clamp(*r.start(), *r.end());
        }
        self.coloring.interior_trap_place.waves = cli_trap_waves(
            &val,
            "--interior-trap",
            self.coloring.interior_trap_place.waves,
        );
        // An outline trap needs a drawing: from --trap-outline, or the session's.
        let wants_outline = self.coloring.trap_type == TrapType::Outline || self.coloring.interior_trap == Some(TrapType::Outline);
        if wants_outline && self.coloring.trap_outline.is_none() && (val("--trap").is_some() || val("--interior-trap").is_some()) {
            eprintln!("fractadyne: an outline trap needs its drawing: add --trap-outline FILE.svg.");
            crate::exit(2)
        }
        // The inside (coloring plan B5, C1): what colors it, the trap's palette, a solid color.
        if let Some(m) = val("--interior") {
            match crate::InteriorMode::parse_key(m) {
                Some(i) => self.coloring.interior = Some(i),
                None => {
                    let keys: Vec<&str> =
                        crate::InteriorMode::ALL.iter().map(|m| m.key()).collect();
                    eprintln!(
                        "fractadyne: --interior: unknown inside \"{m}\"; use {}.",
                        keys.join(", ")
                    );
                    crate::exit(2)
                }
            }
        }
        if let Some(id) = val("--interior-palette") {
            match fractadyne_color::preset_by_id(id) {
                Some(i) => self.coloring.interior_palette = Some(i),
                None => {
                    eprintln!("fractadyne: --interior-palette: no palette \"{id}\" (a palette id, such as ember).");
                    crate::exit(2)
                }
            }
        }
        if let Some(text) = val("--interior-color") {
            let parts: Vec<Option<f32>> = text.split(',').map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite())).collect();
            match parts.as_slice() {
                [Some(r), Some(g), Some(b)] if [r, g, b].iter().all(|v| (0.0..=1.0).contains(*v)) => {
                    self.coloring.interior_color = [*r, *g, *b];
                }
                _ => {
                    eprintln!("fractadyne: --interior-color: \"{text}\" is not three numbers from 0 to 1, such as 0.9,0.2,0.6.");
                    crate::exit(2)
                }
            }
        }
        if args.iter().any(|a| a == "--interior-fit") {
            self.coloring.interior_fit = true;
        }
        // The period's shading inside (coloring plan D3).
        if let Some(k) = val("--interior-period-shade") {
            match PeriodShade::parse_key(k) {
                Some(s) => self.coloring.period_shade = s,
                None => {
                    eprintln!("fractadyne: --interior-period-shade: unknown shading \"{k}\"; use multiplier or trap.");
                    crate::exit(2)
                }
            }
        }
        if let Some(s) = ranged("--interior-period-strength", slider_range::PERIOD_STRENGTH) {
            self.coloring.period_strength = s;
        }
        if args.iter().any(|a| a == "--palette-aa") {
            self.coloring.palette_aa = true;
        }
        if args.iter().any(|a| a == "--no-palette-aa") {
            self.coloring.palette_aa = false;
        }
        if let Some(v) = ranged("--palette-brightness", slider_range::PALETTE_BRIGHTNESS) {
            self.coloring.palette_adjust.brightness = v;
        }
        if let Some(v) = ranged("--palette-contrast", slider_range::PALETTE_CONTRAST) {
            self.coloring.palette_adjust.contrast = v;
        }
        if let Some(v) = ranged("--palette-saturation", slider_range::PALETTE_SATURATION) {
            self.coloring.palette_adjust.saturation = v;
        }
        // Blend in OKLab (C7).
        if args.iter().any(|a| a == "--palette-oklab") {
            self.coloring.palette_oklab = true;
        }
        // Equalize colors (C6): the share of histogram coloring in the fitted map.
        if let Some(v) = ranged("--equalize", slider_range::EQUALIZE) {
            self.coloring.equalize = v;
            if v > 0.0 && !(self.coloring.normalize || self.coloring.normalize_live || self.coloring.normalize_fit) {
                eprintln!("fractadyne: --equalize has no effect without normalization — add --normalize (or enable Color ▸ Normalize deep colors).");
            }
        }
        // The palette map's curve, how the palette continues past its end, and its steps (C2).
        if let Some(t) = val("--transfer") {
            match fractadyne_core::coloring::Transfer::parse_key(t) {
                Some(x) => self.coloring.transfer = x,
                None => {
                    eprintln!("fractadyne: --transfer: unknown curve \"{t}\"; use linear, sqrt, cbrt, root4, log, loglog or square.");
                    crate::exit(2)
                }
            }
            if self.coloring.transfer != fractadyne_core::coloring::Transfer::Linear
                && !(self.coloring.normalize || self.coloring.normalize_live || self.coloring.normalize_fit)
            {
                eprintln!("fractadyne: --transfer has no effect without normalization — add --normalize (or enable Color ▸ Normalize deep colors).");
            }
        }
        // The Smooth method's band texture (coloring plan E1) and its strength.
        if let Some(t) = val("--band-texture") {
            match fractadyne_core::coloring::BandTexture::parse_key(t) {
                Some(x) => self.coloring.band_texture = x,
                None => {
                    eprintln!("fractadyne: --band-texture: unknown texture \"{t}\"; use none, stripe or triangle.");
                    crate::exit(2)
                }
            }
        }
        if let Some(a) = val("--band-texture-amount").map(|s| arg_parse::<f32>("--band-texture-amount", s, "a number")) {
            self.coloring.band_texture_amount = band_texture_amount_of(a);
        }
        if let Some(d) = val("--band-texture-near").map(|s| arg_parse::<f32>("--band-texture-near", s, "a number of pixels")) {
            self.coloring.band_texture_near = band_texture_near_of(d);
        }
        // The Smooth method's statistic layer (coloring plan E3): its statistic, blend, contrast and
        // opacity.
        if let Some(t) = val("--stat-layer") {
            match fractadyne_core::coloring::BandTexture::parse_key(t) {
                Some(x) => self.coloring.stat_layer = x,
                None => {
                    eprintln!("fractadyne: --stat-layer: unknown statistic \"{t}\"; use none, stripe or triangle.");
                    crate::exit(2)
                }
            }
        }
        if let Some(b) = val("--stat-layer-blend") {
            match fractadyne_core::coloring::BlendMode::parse_key(b) {
                Some(x) => self.coloring.stat_layer_blend = x,
                None => {
                    eprintln!(
                        "fractadyne: --stat-layer-blend: unknown blend \"{b}\"; use hard-light, soft-light, overlay, multiply or screen."
                    );
                    crate::exit(2)
                }
            }
        }
        if let Some(c) = val("--stat-layer-contrast").map(|s| arg_parse::<f32>("--stat-layer-contrast", s, "a number")) {
            self.coloring.stat_layer_contrast = stat_layer_contrast_of(c);
        }
        if let Some(o) = val("--stat-layer-opacity").map(|s| arg_parse::<f32>("--stat-layer-opacity", s, "a number from 0 to 1")) {
            self.coloring.stat_layer_opacity = stat_layer_opacity_of(o);
        }
        // ...and its statistic bump (coloring plan E4).
        if let Some(t) = val("--stat-bump") {
            match fractadyne_core::coloring::BandTexture::parse_key(t) {
                Some(x) => self.coloring.stat_bump = x,
                None => {
                    eprintln!("fractadyne: --stat-bump: unknown statistic \"{t}\"; use none, stripe or triangle.");
                    crate::exit(2)
                }
            }
        }
        if let Some(h) = val("--stat-bump-height").map(|s| arg_parse::<f32>("--stat-bump-height", s, "a number of pixels")) {
            self.coloring.stat_bump_height = stat_bump_height_of(h);
        }
        // ...and its gloss (coloring plan E5).
        if let Some(t) = val("--stat-gloss") {
            match fractadyne_core::coloring::BandTexture::parse_key(t) {
                Some(x) => self.coloring.stat_gloss = x,
                None => {
                    eprintln!("fractadyne: --stat-gloss: unknown statistic \"{t}\"; use none, stripe or triangle.");
                    crate::exit(2)
                }
            }
        }
        if let Some(a) = val("--stat-gloss-amount").map(|s| arg_parse::<f32>("--stat-gloss-amount", s, "a number from 0 to 1")) {
            self.coloring.stat_gloss_amount = stat_gloss_amount_of(a);
        }
        // The angle colorings, over any method (coloring plan D1).
        if let Some(p) = ranged("--angle-phase", slider_range::ANGLE_PHASE) {
            self.coloring.angle_phase = p;
        }
        if args.iter().any(|a| a == "--binary-decomposition") {
            self.coloring.binary_decomposition = true;
        }
        if let Some(s) = ranged("--binary-decomposition-strength", slider_range::BINARY_STRENGTH) {
            self.coloring.binary_strength = s;
            if !self.coloring.binary_decomposition {
                eprintln!("fractadyne: --binary-decomposition-strength has no effect without --binary-decomposition.");
            }
        }
        if let Some(w) = val("--wrap") {
            match fractadyne_core::coloring::Wrap::parse_key(w) {
                Some(x) => self.coloring.wrap = x,
                None => {
                    eprintln!("fractadyne: --wrap: unknown wrap \"{w}\"; use repeat, mirror or clamp.");
                    crate::exit(2)
                }
            }
        }
        if let Some(n) = val("--steps").map(|s| arg_parse::<u32>("--steps", s, "a whole number")) {
            self.coloring.steps = n.min(fractadyne_core::coloring::MAX_STEPS);
        }
        if args.iter().any(|a| a == "--julia-linked") {
            self.coloring.julia_linked = true;
            if self.coloring.color_method != ColorMethod::Smooth {
                eprintln!("fractadyne: --julia-linked has no effect: only the escape count (--method smooth) links the two views.");
            }
        }
        let inside = self.coloring.interior_of(self.coloring.color_method);
        // The orbit's shape colors the inside under its own method only (§15, `interior_of`).
        if self.coloring.interior == Some(crate::InteriorMode::Shape) && inside != crate::InteriorMode::Shape {
            eprintln!("fractadyne: --interior shape has no effect: it colors the inside by the orbit-shape method's measure (add --method orbit-shape); the inside is one color.");
        }
        if args.iter().any(|a| a == "--interior-fit") && inside != crate::InteriorMode::Trap {
            eprintln!("fractadyne: --interior-fit has no effect: the trap does not color the inside (add --interior trap).");
        }
        if val("--interior-palette").is_some() && !inside.paletted() {
            eprintln!("fractadyne: --interior-palette has no effect: the inside is one color (add --interior trap, basin, period, distance or shape).");
        }
        if (val("--interior-period-shade").is_some() || val("--interior-period-strength").is_some())
            && inside != crate::InteriorMode::Period
        {
            eprintln!("fractadyne: --interior-period-shade and --interior-period-strength have no effect: the period does not color the inside (add --interior period).");
        }
        if val("--interior-color").is_some() && inside != crate::InteriorMode::Solid {
            eprintln!("fractadyne: --interior-color has no effect: the inside is colored by the trap (add --interior solid).");
        } else if val("--interior-color").is_some() && (self.coloring.use_binary || self.coloring.use_duotone) {
            eprintln!("fractadyne: --interior-color has no effect: Duotone and Binary color the inside with their dark color.");
        }
        // A family without a derivative has no distance estimate (`FormulaCaps::distance_estimate`):
        // Distance colors its whole picture one color, and relief lighting and the glow change no
        // pixel. Said, as every supplied option that changes nothing is; the render still runs.
        if !self.fractal.caps().distance_estimate {
            let why = format!(
                "{} has no distance estimate (only Mandelbrot, Multibrot 3-8 and Phoenix do)",
                self.fractal.name()
            );
            if val("--method").is_some() && self.coloring.color_method.needs_distance_estimate() {
                eprintln!("fractadyne: --method distance: {why}, so the picture is one color.");
            }
            for flag in ["--light", "--de", "--edge", "--edge-inside", "--equipotentials", "--equipotential-rays"] {
                if args.iter().any(|a| a == flag) {
                    eprintln!("fractadyne: {flag} has no effect: {why}.");
                }
            }
        }
        // Newton records no orbit statistics (`FormulaCaps::orbit_statistics`): stripe, triangle,
        // the traps and decomposition color its whole picture one color.
        if !self.fractal.caps().orbit_statistics && val("--method").is_some() && self.coloring.color_method.reads_aux() {
            eprintln!(
                "fractadyne: --method {}: {} records no orbit statistics (its pixels converge to a root), so the picture is one color.",
                self.coloring.color_method.key(),
                self.fractal.name()
            );
        }
        // ...and no final angle for the angle colorings (coloring plan D1).
        if !self.fractal.caps().orbit_statistics {
            for flag in ["--angle-phase", "--binary-decomposition"] {
                if args.iter().any(|a| a == flag) {
                    eprintln!("fractadyne: {flag} has no effect: {} records no final angle (its pixels converge to a root).", self.fractal.name());
                }
            }
        }
        // `--iter-div N` ("Divide iterations"): fatal when unreadable or out of range, as every
        // option that steers a render is. After `--method`, so it can say when the method in force
        // ignores it — a supplied option that changes no pixel says so (`--log-palette` likewise).
        if let Some(d) = val("--iter-div").map(|s| arg_parse::<u32>("--iter-div", s, "a whole number")) {
            if !(1..=fractadyne_state::ITER_DIV_MAX).contains(&d) {
                eprintln!(
                    "fractadyne: --iter-div: {d} is out of range; use 1 to {}.",
                    fractadyne_state::ITER_DIV_MAX
                );
                crate::exit(2)
            }
            self.coloring.iter_div = d;
            if d > 1 && self.coloring.color_method != ColorMethod::Smooth {
                eprintln!(
                    "fractadyne: --iter-div has no effect with --method {}: only the smooth method colors the iteration count.",
                    self.coloring.color_method.key()
                );
            } else if d > 1 && args.iter().any(|a| a == "--normalize") {
                eprintln!(
                    "fractadyne: --iter-div has no effect with --normalize, which fits the palette to the frame's \
                     range however the count is divided."
                );
            }
        }
        // A normalized export fits the escape count, which only Smooth colors by. (A tour's own
        // coloring may differ from this one.)
        if args.iter().any(|a| a == "--normalize")
            && !args.iter().any(|a| a == "--render-tour")
            && !self.coloring.color_method.can(Capability::NormalizedExport)
        {
            eprintln!(
                "fractadyne: --normalize has no effect with --method {}: it fits the palette to the escape counts, and only the smooth method colors by them.",
                self.coloring.color_method.key()
            );
        }
        // Output format from the file extension.
        if let Some(out) = &self.render_cli.out {
            self.export.format = ExportFormat::from_ext(out.extension().and_then(|e| e.to_str()).unwrap_or(""));
        }
        // A JPG's quality and a GIF's palette, each limited to its slider's range; one given for
        // another format changes nothing, so it says so.
        let fmt = self.export.format;
        if let Some(q) = ranged("--jpeg-quality", 1.0..=100.0) {
            self.export.jpeg_quality = q.round() as u8;
            if fmt != ExportFormat::Jpeg {
                eprintln!("fractadyne: --jpeg-quality has no effect: the output is not a .jpg file.");
            }
        }
        if let Some(q) = ranged("--avif-quality", 1.0..=100.0) {
            self.export.avif_quality = q.round() as u8;
            if fmt != ExportFormat::Avif {
                eprintln!("fractadyne: --avif-quality has no effect: the output is not an .avif file.");
            }
        }
        if let Some(n) = ranged("--gif-colors", fractadyne_export::GIF_COLORS_MIN as f32..=fractadyne_export::GIF_COLORS_MAX as f32) {
            self.export.gif_colors = n.round() as u16;
            if fmt != ExportFormat::Gif {
                eprintln!("fractadyne: --gif-colors has no effect: the output is not a .gif file.");
            }
        }
        if args.iter().any(|a| a == "--gif-no-dither") {
            self.export.gif_dither = false;
            if fmt != ExportFormat::Gif {
                eprintln!("fractadyne: --gif-no-dither has no effect: the output is not a .gif file.");
            }
        }
    }
}

// ================================================================================================
// impl FractadyneApp - Session persistence + autosave
// ================================================================================================

impl FractadyneApp {
    /// W7 (§5.7): take the previous session's outcome. A setting `session_outcome::quarantine` sets
    /// aside is replaced by the default ask HERE, and only here, together with the notice that says
    /// so — the one path, so a quarantine cannot happen without its notice (`--selftest
    /// settings-quarantine` drives this same method). Returns the quarantine, if any.
    pub(crate) fn apply_session_outcome(
        &mut self,
        outcome: session_outcome::SessionOutcome,
    ) -> Option<session_outcome::Quarantine> {
        let q = session_outcome::quarantine(&outcome, session_outcome::Ask::default_ask())?;
        self.render_cfg.max_iter = q.restored.max_iter;
        self.render_cfg.auto_iter = q.restored.auto_iter;
        self.dialogs.iteration_quarantine = Some(q);
        diag::log_line("start", &q.log_line());
        Some(q)
    }

    /// Snapshot current state and save it ~1 s after the last change (or on close).
    /// ⭐⭐**A VIEW THAT CANNOT BE RENDERED IS CAUGHT THE FRAME IT APPEARS, NAMED, AND PUT BACK.**
    /// Three field sessions (2026-08-18, and 2026-10-04 and 2026-10-06 on beta.17, both near
    /// 2^16,600 where the autopilot's dive target was set) reached a NaN scale with no line naming
    /// what set it. The only witness was `autosave`'s refusal below, written when SAVING — 900 to
    /// 1,100 times — while the view stayed unusable (`arithmetic mode 2 → 1 … (mag 2^NaN)`) until
    /// the user went somewhere else. `update` calls this after each stage that can move a view,
    /// `stage` naming it: the first call to find a pane's view unusable says which stage and what
    /// the frame knew, stops the motion that may carry the poison, and restores the last view that
    /// passed. With `save`, a view that passes becomes that view.
    fn view_guard(&mut self, ctx: &egui::Context, stage: &str, save: bool) {
        for pane in 0..2 {
            let vp = if pane == 0 { &self.viewport } else { &self.julia_viewport };
            if vp.is_usable() {
                let same = self.last_good_view[pane].as_ref().is_some_and(|g| {
                    g.units_per_pixel == vp.units_per_pixel
                        && g.width_px == vp.width_px
                        && g.height_px == vp.height_px
                        && g.precision == vp.precision
                        && g.center_x == vp.center_x
                        && g.center_y == vp.center_y
                });
                if save && !same {
                    self.last_good_view[pane] = Some(vp.clone());
                }
                continue;
            }
            self.view_guard_trips = self.view_guard_trips.saturating_add(1);
            let (dt, screen, focused, minimized) =
                ctx.input(|i| (i.stable_dt, i.screen_rect(), i.focused, i.viewport().minimized));
            let a = &self.autopilot;
            let restored = self.last_good_view[pane].clone();
            if let Some(held) = self.view_guard_line.admit(diag::elapsed_ms(), 5000) {
                diag::log_line(
                    "view",
                    &format!(
                        concat!(
                            "⚠UNUSABLE VIEW after {stage}: pane {pane} scale m={} e={}, center finite {}/{}, {:.0}x{:.0} px",
                            " — frame {}, dt {dt:.3} s, window {:.0}x{:.0} pt focused={focused} minimized={minimized:?};",
                            " zoom_vel {:.4}, autopilot active={} stepping={} speed={:.4} goal={:?} aim={:?} lead={:?},",
                            " playback={}, tour={}; {}{}",
                        ),
                        vp.units_per_pixel.m,
                        vp.units_per_pixel.e,
                        !vp.center_x.is_nan() && !vp.center_x.is_inf(),
                        !vp.center_y.is_nan() && !vp.center_y.is_inf(),
                        vp.width_px,
                        vp.height_px,
                        self.perf.frame_idx,
                        screen.width(),
                        screen.height(),
                        self.pointer.zoom_vel,
                        a.active,
                        a.stepping,
                        a.speed,
                        a.goal,
                        a.aim,
                        a.lead,
                        self.playback.is_some(),
                        self.tour_playing(),
                        match &restored {
                            Some(g) => format!("restored the last usable view (2^{:.2})", g.log2_magnification()),
                            None => "no usable view yet: reset to the default view".to_string(),
                        },
                        held_note(held),
                        stage = stage,
                        pane = pane,
                        dt = dt,
                        focused = focused,
                        minimized = minimized,
                    ),
                );
            }
            let vp = if pane == 0 { &mut self.viewport } else { &mut self.julia_viewport };
            match restored {
                Some(g) => *vp = g,
                None => vp.reset(),
            }
            // Motion that produced the poison would produce it again next frame.
            self.pointer.zoom_vel = 0.0;
            if self.autopilot.active {
                self.autopilot.active = false;
                self.autopilot.stepping = false;
                self.set_toast(tr!(app_toast_autopilot_view_restored), ctx);
            }
            self.schedule_repaint(ctx);
        }
    }
}

impl FractadyneApp {
    /// The coloring as saved and sent ([`fractadyne_state::ColoringSpec`], coloring plan B4): the
    /// one place the app's live settings (`ColoringConfig`, `EffectsConfig`) become it. The session
    /// saves it, and a farm job carries it.
    pub(crate) fn coloring_spec(&self) -> fractadyne_state::ColoringSpec {
        // The square plate's second modes, their numbers (2, 5) while off (they are not kept then).
        let second = |p: TrapPlace| {
            p.waves
                .mode2
                .unwrap_or(fractadyne_core::coloring::PLATE_MODE2_DEFAULT)
        };
        let (mode2, inside_mode2) = (
            second(self.coloring.trap_place),
            second(self.coloring.interior_trap_place),
        );
        fractadyne_state::ColoringSpec {
            palette_idx: fractadyne_color::legacy_number_of(self.coloring.palette_idx)
                .unwrap_or(self.coloring.palette_idx),
            palette_id: fractadyne_color::PRESETS
                [self.coloring.palette_idx.min(fractadyne_color::PRESETS.len() - 1)]
            .id
            .to_string(),
            cycle: self.coloring.cycle,
            iter_div: self.coloring.iter_div,
            offset: self.coloring.offset,
            // One form a curve (C2): log as older builds write and read it, `log_palette` (with
            // `transfer` linear); the others by key. A view never states the curve twice.
            log_palette: self.coloring.transfer == fractadyne_core::coloring::Transfer::Log,
            transfer: if self.coloring.transfer == fractadyne_core::coloring::Transfer::Log { fractadyne_core::coloring::Transfer::Linear.key() } else { self.coloring.transfer.key() }.to_string(),
            wrap: self.coloring.wrap.key().to_string(),
            band_texture: match self.coloring.band_texture {
                fractadyne_core::coloring::BandTexture::None => String::new(),
                t => t.key().to_string(),
            },
            band_texture_amount: self.coloring.band_texture_amount,
            band_texture_near: self.coloring.band_texture_near,
            stat_layer: match self.coloring.stat_layer {
                fractadyne_core::coloring::BandTexture::None => String::new(),
                t => t.key().to_string(),
            },
            stat_layer_blend: match self.coloring.stat_layer_blend {
                fractadyne_core::coloring::BlendMode::HardLight => String::new(),
                b => b.key().to_string(),
            },
            stat_layer_contrast: self.coloring.stat_layer_contrast,
            stat_layer_opacity: self.coloring.stat_layer_opacity,
            stat_bump: match self.coloring.stat_bump {
                fractadyne_core::coloring::BandTexture::None => String::new(),
                t => t.key().to_string(),
            },
            stat_bump_height: self.coloring.stat_bump_height,
            stat_gloss: match self.coloring.stat_gloss {
                fractadyne_core::coloring::BandTexture::None => String::new(),
                t => t.key().to_string(),
            },
            stat_gloss_amount: self.coloring.stat_gloss_amount,
            angle_phase: self.coloring.angle_phase,
            binary_decomposition: self.coloring.binary_decomposition,
            binary_decomposition_strength: self.coloring.binary_strength,
            steps: self.coloring.steps,
            normalize_live: self.coloring.normalize_live,
            normalize_fit: self.coloring.normalize_fit,
            light: self.effects.light,
            light_angle: self.effects.light_angle,
            light_height: self.effects.light_height,
            light_steep: self.effects.light_steep,
            light_steep_px: self.effects.light_steep_px,
            light_highlight: self.effects.light_highlight,
            light_shininess: self.effects.light_shininess,
            light_highlight_color: self.effects.light_highlight_color,
            de: self.effects.de,
            de_strength: self.effects.de_strength,
            de_width: self.effects.de_width,
            edge: self.effects.edge,
            edge_inside: self.effects.edge_inside,
            edge_width: self.effects.edge_width,
            edge_strength: self.effects.edge_strength,
            edge_curve: self.effects.edge_curve.key().to_string(),
            edge_color: self.effects.edge_color,
            equipotentials: self.effects.grid,
            equipotential_spacing: self.effects.grid_spacing,
            equipotential_width: self.effects.grid_width,
            equipotential_strength: self.effects.grid_strength,
            equipotential_color: self.effects.grid_color,
            equipotential_rays: self.coloring.rays,
            color_method: self.coloring.color_method.key().to_string(),
            stripe_freq: self.coloring.stripe_freq,
            stripe_tail: self.coloring.stripe_tail,
            stripe_tail_len: self.coloring.stripe_tail_len,
            orbit_shape: self.coloring.orbit_shape.key().to_string(),
            shape_tail: self.coloring.shape_tail,
            shape_tail_len: self.coloring.shape_tail_len,
            trap_type: self.coloring.trap_type.key().to_string(),
            trap_x: self.coloring.trap_place.center[0],
            trap_y: self.coloring.trap_place.center[1],
            trap_rotation: self.coloring.trap_place.rotation,
            trap_size: self.coloring.trap_place.size,
            trap_phase: self.coloring.trap_place.phase,
            trap_pivot_x: self.coloring.trap_place.pivot[0],
            trap_pivot_y: self.coloring.trap_place.pivot[1],
            trap_harmonics: self.coloring.trap_place.harmonics,
            trap_sine_harmonics: self.coloring.trap_place.sine_harmonics,
            trap_wave: self.coloring.trap_place.waves.wave.key().to_string(),
            trap_lobes: self.coloring.trap_place.waves.lobes,
            trap_amplitude: self.coloring.trap_place.waves.amplitude,
            trap_rings: self.coloring.trap_place.waves.rings,
            trap_sides: self.coloring.trap_place.waves.sides,
            trap_edge_mode: self.coloring.trap_place.waves.edge_mode,
            trap_edges: self.coloring.trap_place.waves.edges.key().to_string(),
            trap_mode_m: self.coloring.trap_place.waves.mode[0],
            trap_mode_n: self.coloring.trap_place.waves.mode[1],
            trap_drum: self.coloring.trap_place.waves.drum.key().to_string(),
            trap_mode2: self.coloring.trap_place.waves.mode2.is_some(),
            trap_mode2_m: mode2[0],
            trap_mode2_n: mode2[1],
            interior_trap: self.coloring.interior_trap.map_or(String::new(), |t| t.key().to_string()),
            interior_trap_x: self.coloring.interior_trap_place.center[0],
            interior_trap_y: self.coloring.interior_trap_place.center[1],
            interior_trap_rotation: self.coloring.interior_trap_place.rotation,
            interior_trap_size: self.coloring.interior_trap_place.size,
            interior_trap_phase: self.coloring.interior_trap_place.phase,
            interior_trap_pivot_x: self.coloring.interior_trap_place.pivot[0],
            interior_trap_pivot_y: self.coloring.interior_trap_place.pivot[1],
            interior_trap_harmonics: self.coloring.interior_trap_place.harmonics,
            interior_trap_sine_harmonics: self.coloring.interior_trap_place.sine_harmonics,
            interior_trap_wave: self
                .coloring
                .interior_trap_place
                .waves
                .wave
                .key()
                .to_string(),
            interior_trap_lobes: self.coloring.interior_trap_place.waves.lobes,
            interior_trap_amplitude: self.coloring.interior_trap_place.waves.amplitude,
            interior_trap_rings: self.coloring.interior_trap_place.waves.rings,
            interior_trap_sides: self.coloring.interior_trap_place.waves.sides,
            interior_trap_edge_mode: self.coloring.interior_trap_place.waves.edge_mode,
            interior_trap_edges: self.coloring.interior_trap_place.waves.edges.key().to_string(),
            interior_trap_mode_m: self.coloring.interior_trap_place.waves.mode[0],
            interior_trap_mode_n: self.coloring.interior_trap_place.waves.mode[1],
            interior_trap_drum: self
                .coloring
                .interior_trap_place
                .waves
                .drum
                .key()
                .to_string(),
            interior_trap_mode2: self.coloring.interior_trap_place.waves.mode2.is_some(),
            interior_trap_mode2_m: inside_mode2[0],
            interior_trap_mode2_n: inside_mode2[1],
            trap_outline: self.coloring.trap_outline.as_ref().map_or_else(String::new, |o| o.text().to_string()),
            trap_outline_name: self.coloring.trap_outline_name.clone(),
            trap_tail: self.coloring.trap_tail,
            trap_tail_len: self.coloring.trap_tail_len,
            custom_palette: self.coloring.custom_palette.clone(),
            custom_palette_flat: self.coloring.custom_palette_flat,
            custom_segments: self.coloring.custom_segments.clone(),
            use_custom_palette: self.coloring.use_custom_palette,
            use_duotone: self.coloring.use_duotone,
            use_binary: self.coloring.use_binary,
            duotone_lo: self.coloring.duotone_lo,
            duotone_hi: self.coloring.duotone_hi,
            interior: self.coloring.interior.map(|m| m.key().to_string()).unwrap_or_default(),
            interior_palette: self
                .coloring
                .interior_palette
                .map(|i| fractadyne_color::PRESETS[i.min(fractadyne_color::PRESETS.len() - 1)].id.to_string())
                .unwrap_or_default(),
            interior_color: self.coloring.interior_color,
            interior_fit: self.coloring.interior_fit,
            interior_period_shade: self.coloring.period_shade.key().to_string(),
            interior_period_strength: self.coloring.period_strength,
            palette_aa: self.coloring.palette_aa,
            palette_brightness: self.coloring.palette_adjust.brightness,
            palette_contrast: self.coloring.palette_adjust.contrast,
            palette_saturation: self.coloring.palette_adjust.saturation,
            julia_linked: self.coloring.julia_linked,
            equalize: self.coloring.equalize,
            palette_oklab: self.coloring.palette_oklab,
            coloring_hook: self.coloring.hook.active.as_ref().map(|h| h.text.clone()).unwrap_or_default(),
            coloring_hook_params: match self.coloring.hook.active {
                Some(_) => self.coloring.hook.params.to_vec(),
                None => Vec::new(),
            },
        }
    }

    /// Put a [`fractadyne_state::ColoringSpec`] into the app's live settings: the inverse of
    /// [`Self::coloring_spec`] (B4), what a view's coloring and the harnesses set through. The
    /// palette resolves by its id, else by its older number; a changed custom gradient bumps
    /// `palette_rev`, as every gradient edit does. (Start-up reads the same fields from the session
    /// in `new`, where the command line's `--log-palette` joins in.)
    pub(crate) fn apply_coloring_spec(&mut self, s: &fractadyne_state::ColoringSpec) {
        let c = &mut self.coloring;
        let gradient_changed = c.custom_palette != s.custom_palette
            || c.custom_palette_flat != s.custom_palette_flat
            || c.custom_segments != s.custom_segments
            || c.use_custom_palette != s.use_custom_palette;
        c.palette_idx = fractadyne_color::preset_by_id(&s.palette_id)
            .or_else(|| fractadyne_color::preset_by_legacy_number(s.palette_idx))
            .unwrap_or(0);
        c.cycle = s.cycle;
        c.iter_div = s.iter_div.clamp(1, fractadyne_state::ITER_DIV_MAX);
        c.offset = s.offset;
        c.transfer = transfer_of_spec(s);
        c.wrap = fractadyne_core::coloring::Wrap::parse_key(&s.wrap).unwrap_or_default();
        c.band_texture = fractadyne_core::coloring::BandTexture::parse_key(&s.band_texture).unwrap_or_default();
        c.band_texture_amount = band_texture_amount_of(s.band_texture_amount);
        c.band_texture_near = band_texture_near_of(s.band_texture_near);
        c.stat_layer = fractadyne_core::coloring::BandTexture::parse_key(&s.stat_layer).unwrap_or_default();
        c.stat_layer_blend = fractadyne_core::coloring::BlendMode::parse_key(&s.stat_layer_blend).unwrap_or_default();
        c.stat_layer_contrast = stat_layer_contrast_of(s.stat_layer_contrast);
        c.stat_layer_opacity = stat_layer_opacity_of(s.stat_layer_opacity);
        c.stat_bump = fractadyne_core::coloring::BandTexture::parse_key(&s.stat_bump).unwrap_or_default();
        c.stat_bump_height = stat_bump_height_of(s.stat_bump_height);
        c.stat_gloss = fractadyne_core::coloring::BandTexture::parse_key(&s.stat_gloss).unwrap_or_default();
        c.stat_gloss_amount = stat_gloss_amount_of(s.stat_gloss_amount);
        c.angle_phase = angle_phase_of(s.angle_phase);
        c.binary_decomposition = s.binary_decomposition;
        c.binary_strength = binary_strength_of(s.binary_decomposition_strength);
        c.rays = s.equipotential_rays;
        c.steps = s.steps.min(fractadyne_core::coloring::MAX_STEPS);
        c.equalize = equalize_of(s.equalize);
        c.normalize_live = s.normalize_live;
        c.normalize_fit = s.normalize_fit;
        c.color_method = ColorMethod::from_key(&s.color_method);
        c.stripe_freq = s.stripe_freq;
        c.stripe_tail = s.stripe_tail;
        c.stripe_tail_len = s.stripe_tail_len.clamp(4, 1 << 20);
        c.orbit_shape =
            fractadyne_core::coloring::ShapeKind::parse_key(&s.orbit_shape).unwrap_or_default();
        c.shape_tail = s.shape_tail;
        c.shape_tail_len = s.shape_tail_len.clamp(4, 1 << 20);
        c.trap_type = TrapType::from_key(&s.trap_type);
        c.trap_place = trap_place_of(s);
        c.interior_trap = TrapType::parse_key(&s.interior_trap);
        c.interior_trap_place = interior_trap_place_of(s);
        c.trap_tail = s.trap_tail;
        c.trap_tail_len = s.trap_tail_len.clamp(*slider_range::TRAP_TAIL_LEN.start(), *slider_range::TRAP_TAIL_LEN.end());
        // The outline, parsed again only when its text changed (that builds its grid).
        if c.trap_outline.as_ref().map_or("", |o| o.text()) == s.trap_outline {
            c.trap_outline_name = s.trap_outline_name.clone();
        } else {
            let o = crate::trap_outline::outline_from_text(&s.trap_outline, &s.trap_outline_name);
            c.set_outline(o, s.trap_outline_name.clone());
        }
        c.custom_palette = s.custom_palette.clone();
        c.custom_palette_flat = s.custom_palette_flat;
        c.custom_segments = s.custom_segments.clone();
        c.use_custom_palette = s.use_custom_palette;
        c.use_duotone = s.use_duotone;
        c.use_binary = s.use_binary;
        c.duotone_lo = s.duotone_lo;
        c.duotone_hi = s.duotone_hi;
        c.interior = InteriorMode::parse_key(&s.interior);
        c.interior_palette = fractadyne_color::preset_by_id(&s.interior_palette);
        c.interior_color = s.interior_color.map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 });
        c.interior_fit = s.interior_fit;
        c.period_shade = PeriodShade::parse_key(&s.interior_period_shade).unwrap_or_default();
        c.period_strength = period_strength_of(s.interior_period_strength);
        c.palette_aa = s.palette_aa;
        c.palette_adjust = fractadyne_color::adjust::PaletteAdjust {
            brightness: s.palette_brightness,
            contrast: s.palette_contrast,
            saturation: s.palette_saturation,
        }
        .clamped();
        c.palette_oklab = s.palette_oklab;
        c.julia_linked = s.julia_linked;
        // The coloring hook (B10): another text replaces the hook in use (a view's or a job's hook
        // is not watched: it has no file); none turns it off; the same text keeps it, and its file.
        if s.coloring_hook.is_empty() {
            c.hook.turn_off();
        } else if c.hook.active.as_ref().is_some_and(|h| h.text == s.coloring_hook) {
            if s.coloring_hook_params.len() == c.hook.params.len() && s.coloring_hook_params.iter().all(|v| v.is_finite()) {
                c.hook.params.copy_from_slice(&s.coloring_hook_params);
            }
        } else if let Err(e) = c.hook.set_text(&s.coloring_hook, Some(&s.coloring_hook_params), None) {
            diag::log_line("hook", &format!("the coloring hook does not build, so it is off: {e}"));
            c.hook.turn_off();
        }
        if gradient_changed {
            c.palette_rev = c.palette_rev.wrapping_add(1);
        }
        let e = &mut self.effects;
        e.light = s.light;
        e.light_angle = s.light_angle;
        e.light_height = s.light_height;
        e.light_steep = s.light_steep;
        e.light_steep_px = s.light_steep_px;
        e.light_highlight = s.light_highlight;
        e.light_shininess = s.light_shininess;
        e.light_highlight_color = s.light_highlight_color;
        e.de = s.de;
        e.de_strength = s.de_strength;
        e.de_width = s.de_width;
        e.edge = s.edge;
        e.edge_inside = s.edge_inside;
        e.edge_width = s.edge_width;
        e.edge_strength = s.edge_strength;
        e.edge_curve = fractadyne_core::coloring::EdgeCurve::parse_key(&s.edge_curve).unwrap_or_default();
        e.edge_color = s.edge_color;
        e.grid = s.equipotentials;
        e.grid_spacing = s.equipotential_spacing;
        e.grid_width = s.equipotential_width;
        e.grid_strength = s.equipotential_strength;
        e.grid_color = s.equipotential_color;
    }
}

impl FractadyneApp {
    fn autosave(&mut self, ctx: &egui::Context) {
        // After a state reset the user chose not to persist this session — don't recreate the
        // file we just deleted (on the idle timer or on close).
        if self.suppress_autosave {
            return;
        }
        let cur = fractadyne_state::SessionState {
            state_version: fractadyne_state::STATE_FORMAT_VERSION,
            center_x: fractadyne_core::to_f64(&self.viewport.center_x),
            center_y: fractadyne_core::to_f64(&self.viewport.center_y),
            center_x_str: fractadyne_core::to_decimal_string(&self.viewport.center_x),
            center_y_str: fractadyne_core::to_decimal_string(&self.viewport.center_y),
            // The center's expression, as a view carries it, so a restart keeps a deeper zoom exact.
            center_expr: self.center_expr_metadata_for(&self.viewport),
            // ⚠NEVER PERSIST A NON-FINITE ZOOM, and shout when we nearly did. This is the other half
            // of `restored_units_per_pixel`: that guard stops a poisoned session from being LOADED,
            // this one stops it being WRITTEN, so a single bad frame cannot outlive the process.
            //
            // It is also the diagnostic. The 2026-08-18 field case (a NaN zoom that opened to a
            // black screen and selected the most expensive arithmetic mode) is unreproduced, and its
            // poisoned session was overwritten before it could be read — so the origin is still
            // unknown. `FloatExp::norm` passes a non-finite mantissa straight through, so once a NaN
            // exists anywhere it flows silently through every FloatExp operation and the first place
            // anyone notices is a black screen next launch. This logs at the moment of creation
            // instead, which is what will actually identify the source.
            units_per_pixel: if self.viewport.units_per_pixel.m.is_finite()
                && self.viewport.units_per_pixel.m != 0.0
            {
                self.viewport.units_per_pixel.m
            } else {
                diag::log_line(
                    "start",
                    &format!(
                        "REFUSING to persist a non-finite zoom (mantissa={}, exp={}) — saving the default view instead. This is a live bug: the viewport held an unusable magnification.",
                        self.viewport.units_per_pixel.m, self.viewport.units_per_pixel.e
                    ),
                );
                Viewport::new(1280.0, 720.0).units_per_pixel.m
            },
            units_per_pixel_e: if self.viewport.units_per_pixel.m.is_finite()
                && self.viewport.units_per_pixel.m != 0.0
            {
                self.viewport.units_per_pixel.e
            } else {
                Viewport::new(1280.0, 720.0).units_per_pixel.e
            },
            rotation: fractadyne_core::wrap_rotation(self.viewport.rotation),
            max_iter: self.render_cfg.max_iter,
            auto_iter: self.render_cfg.auto_iter,
            coloring: self.coloring_spec(),
            coloring_hook_path: self.coloring.hook.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
            zoom_rate: self.render_cfg.zoom_rate,
            snap_zoom: self.render_cfg.snap_zoom,
            click_zoom: self.click_zoom,
            click_zoom_snap: self.click_zoom_snap,
            click_zoom_factor: self.render_cfg.click_zoom_factor,
            autopilot_dive_log2: self.autopilot.dive_log2,
            autopilot_priority: self.autopilot.priority.as_str().to_string(),
            autopilot_target: self.autopilot.target.as_str().to_string(),
            work_budget_scale: self.render_cfg.work_budget_scale,
            min_motion_res: self.render_cfg.min_motion_res,
            prefer_detail: self.render_cfg.prefer_detail,
            live_worker_gpu: self.render_cfg.worker_gpu.clone(),
            show_timestamp: self.render_cfg.show_timestamp,
            show_zoom_target: self.render_cfg.show_zoom_target,
            live_panel: self.blinken.size.name().to_owned(),
            live_panel_corner: self.blinken.corner.name().to_owned(),
            live_panel_opacity: self.blinken.opacity,
            finish_sound: self.render_cfg.finish_sound,
            aa: self.render_cfg.aa,
            fps_cap: self.fps_cap.unwrap_or(0.0), // None (uncapped) → 0, so it round-trips
            orbit_cache_mb: self.orbit_cache_mb,
            export_width: self.export.width,
            export_ss: self.export.ss,
            export_format: self.export.format.ext().to_string(),
            export_jpeg_quality: self.export.jpeg_quality,
            export_avif_quality: self.export.avif_quality,
            export_gif_colors: self.export.gif_colors,
            export_gif_dither: self.export.gif_dither,
            export_dir: self
                .export.last_dir
                .as_ref()
                .map(|p| p.display().to_string()),
            last_dir: self.last_dir.as_ref().map(|p| p.display().to_string()),
            last_script: self.last_script.as_ref().map(|p| p.display().to_string()),
            welcome_seen: !self.dialogs.welcome_open,
            export_dual_mode: match self.export.dual_mode {
                DualExport::SideBySide => "side".to_string(),
                DualExport::Separate => "separate".to_string(),
                DualExport::ActiveOnly => "active".to_string(),
            },
            export_aspect: self.export.aspect.clone(),
            export_open_after: self.export.open_after,
            export_all_gpus: self.export.all_gpus,
            share_include_thumb: self.share.include_thumb,
            show_location: self.show_location,
            palette_anim: self.anim.palette_anim.key().to_string(),
            palette_anim_speed: self.anim.palette_anim_speed,
            light_anim: self.effects.light_anim,
            trap_phase_anim: self.coloring.trap_phase_anim,
            de_anim: self.effects.de_anim,
            light_spin_speed: Some(self.anim.light_spin_speed),
            glow_flow_speed: Some(self.anim.glow_flow_speed),
            trap_phase_speed: Some(self.anim.trap_phase_speed),
            minimap: self.dialogs.minimap,
            right_panel_open: self.dialogs.right_panel_open,
            perf_panel: self.perf.enabled,
            palette_recent: self.cmd_palette.recent.clone(),
            panel_sections: self.panel_sections.open.clone(),
            fractal: self.fractal.name().to_string(),
            custom_formula: self.custom.as_ref().map(|c| c.source.clone()).unwrap_or_default(),
            custom_params: self
                .custom
                .as_ref()
                .map(|c| c.params[..c.params_used()].iter().map(|p| [p.0, p.1]).collect())
                .unwrap_or_default(),
            custom_slice: self.custom.as_ref().map(|c| c.slice_line()).unwrap_or_default(),
            formula_textbook: self.formula_dialog.textbook,
            life: self.life_lines(),
            lsystem: self.lsystem_lines(),
            // Whichever family is shown, as the panel keeps them (design/masses.md §15).
            masses: self
                .masses
                .as_ref()
                .map(masses_text::lines)
                .unwrap_or_default(),
            julia_mode: self.julia_mode,
            // Never a non-finite constant: it would come back on every launch (review finding 6).
            julia_c_re: if self.julia_c.0.is_finite() && self.julia_c.1.is_finite() { self.julia_c.0 } else { -0.8 },
            julia_c_im: if self.julia_c.0.is_finite() && self.julia_c.1.is_finite() { self.julia_c.1 } else { 0.156 },
            dual: self.dual,
            dual_split: self.dual_split,
            // The dual view's Julia pane camera (review finding 8): its own center and scale.
            julia_view_center_re: fractadyne_core::to_decimal_string(&self.julia_viewport.center_x),
            julia_view_center_im: fractadyne_core::to_decimal_string(&self.julia_viewport.center_y),
            julia_view_upp_log2: Some(self.julia_viewport.units_per_pixel.log2()).filter(|l| l.is_finite()),
            julia_view_rotation: fractadyne_core::wrap_rotation(self.julia_viewport.rotation),
            series_approx: self.render_cfg.series_approx,
            glitch_correct: self.render_cfg.glitch_correct,
            use_bla: self.render_cfg.use_bla,
            watermark: self.watermark,
            ui_scale: self.ui_scale,
            theme: self.theme.key().to_string(),
            update_track: self.update_track.as_str().to_string(),
            snapshot_mode: self.snapshot_mode.as_str().to_string(),
            mpfr_warning_suppressed: self.mpfr_warning_suppressed,
            mpfr_present_last: self.mpfr_present_last,
            update_check_on_launch: self.update_check_on_launch,
            language: self.language.saved.clone(),
            language_system_seen: self.language.system_seen.clone(),
            decimal_mark: self.language.decimal_mark.key().to_string(),
            // The same one switch under the Welcome window's old key, so an older build reads it too.
            show_watermark: self.watermark,
            crash_prompt_disabled: self.crash_prompt_disabled,
            show_orbits: self.anim.show_orbits,
            orbit_normalize: self.anim.orbit_normalize,
            orbit_anim: self.anim.orbit_anim,
            orbit_anim_speed: self.anim.orbit_anim_speed,
        };
        let now = ctx.input(|i| i.time);
        if cur != self.last_state {
            self.last_state = cur;
            // Mark dirty on the FIRST change only — don't keep pushing the timer
            // forward on every frame, or a continuously-changing field (e.g. the
            // animated palette offset) would prevent the 1 s idle save from ever
            // firing (it would only save on close). This way it saves ~every 1 s.
            self.dirty_since.get_or_insert(now);
        }
        let closing = ctx.input(|i| i.viewport().close_requested());
        if let Some(t) = self.dirty_since {
            if closing || now - t > 1.0 {
                // Logged once per distinct error: a session that silently stops saving is a lost
                // setting nobody can explain, but a full disk must not fill the log once a second.
                match fractadyne_state::save(&self.last_state) {
                    Ok(()) => self.session_save_error = None,
                    Err(e) => {
                        let e = e.to_string();
                        if self.session_save_error.as_deref() != Some(e.as_str()) {
                            diag::log_line("start", &format!("session NOT saved: {e}"));
                            self.session_save_error = Some(e);
                        }
                    }
                }
                self.dirty_since = None;
            }
        }
        // (The deep-zoom reference is no longer persisted from here on a debounce: every build
        // that is worth keeping is written by the worker that built it — `refcache_persist`.)
        if closing {
            // Let a write the last deep build started finish before the process goes away, so the
            // cache never holds a half entry (temp-then-rename makes that impossible on disk, but
            // an abandoned temp file is still litter).
            refcache_persist::drain();
        }
    }
}

// ================================================================================================
// impl FractadyneApp - Bookmarks, thumbnails + the gallery
// ================================================================================================

impl FractadyneApp {

    /// Default Pictures directory (fallback: current dir).
    fn pictures_dir() -> std::path::PathBuf {
        directories::UserDirs::new()
            .and_then(|u| u.picture_dir().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| std::path::PathBuf::from("."))
    }

    fn gradients_path() -> Option<std::path::PathBuf> {
        fractadyne_state::config_dir().map(|d| d.join("gradients.toml"))
    }

    /// Load the saved gradient library, and the notice when it did not read whole
    /// ([`load_library`]: a copy is kept first, review finding 1).
    fn load_saved_gradients() -> (Vec<SavedGradient>, Option<String>) {
        load_library(
            Self::gradients_path(),
            "gradient",
            |n| tr!(app_gradients_partial, count = n),
            || tr!(app_gradients_unreadable),
        )
    }

    /// Persist the gradient library, merged with the file as it is on disk (another running copy
    /// may have changed it, finding 16) and written atomically (finding 2). Returns whether it was
    /// saved: a failure loses durable user data, so it is a toast, and the caller must not then
    /// say it saved (finding 10).
    fn save_gradient_library(&mut self) -> bool {
        use fractadyne_state::durable::{merge3, read_entries_on_disk, write_atomic, OnDisk};
        let Some(path) = Self::gradients_path() else {
            return false;
        };
        let theirs = match read_entries_on_disk::<SavedGradient>(&path, "gradient") {
            Ok(OnDisk::Missing) => Vec::new(),
            Ok(OnDisk::Entries(v)) => v,
            Ok(OnDisk::NotReadable) => self.library_base.gradients.clone(),
            Err(e) => {
                self.queue_toast(tr!(app_toast_gradients_save_failed, error = e.to_string()));
                return false;
            }
        };
        let mut merged = merge3(&self.library_base.gradients, &self.saved_gradients, &theirs);
        merged.sort_by_key(|a| a.name.to_lowercase());
        let text = match toml::to_string_pretty(&GradientFile { gradient: merged.clone() }) {
            Ok(t) => t,
            Err(e) => {
                self.queue_toast(tr!(app_toast_gradients_serialize_failed, error = e.to_string()));
                return false;
            }
        };
        match write_atomic(&path, text.as_bytes()) {
            Ok(()) => {
                self.saved_gradients = merged.clone();
                self.library_base.gradients = merged;
                true
            }
            Err(e) => {
                self.queue_toast(tr!(app_toast_gradients_save_failed, error = e.to_string()));
                false
            }
        }
    }

    /// Save the current gradient into the library under `name`, replacing any entry of that name.
    ///
    /// ⚠**Replace, not append.** Saving twice under one name must mean "update it"; appending would
    /// grow a list of identically-named entries the picker could not tell apart.
    fn save_gradient_as(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() || self.coloring.custom_segments.is_empty() {
            return;
        }
        // Saving over a gradient keeps the tags the user gave it: the colors changed, not what
        // they chose to call it.
        let tags = self.saved_gradients.iter().find(|g| g.name == name).map(|g| g.tags.clone()).unwrap_or_default();
        let entry = SavedGradient { name: name.to_string(), segment: self.coloring.custom_segments.clone(), tags };
        match self.saved_gradients.iter().position(|g| g.name == name) {
            Some(i) => self.saved_gradients[i] = entry,
            None => self.saved_gradients.push(entry),
        }
        self.saved_gradients.sort_by_key(|a| a.name.to_lowercase());
        // ⚠Only when it saved: this toast used to replace the failure's (review finding 10).
        if self.save_gradient_library() {
            self.queue_toast(tr!(app_toast_gradient_saved, name = name));
        }
    }

    /// Make saved gradient `i` the live palette.
    ///
    /// ⭐**Shared by the Color ▸ Palette menu and the editor's own "Saved" picker**, which is the
    /// whole point of extracting it: applying a saved gradient is not just "set the segments", it
    /// also means leaving Duotone/Binary and switching the palette over to custom. A second inline
    /// copy of that is exactly where one of those flags gets forgotten.
    ///
    /// `store_segments` bumps `palette_rev`, so the view rebakes without a separate nudge here.
    fn apply_saved_gradient(&mut self, i: usize) {
        let Some(sg) = self.saved_gradients.get(i).cloned() else {
            return;
        };
        self.coloring.custom_palette_flat = false;
        // ⚠Keep the derived stop list in step — a loaded gradient must be indistinguishable from an
        // edited one, or "Convert to editable stops" would read a stale list.
        let g = segments_to_gradient(&sg.name, &sg.segment);
        self.store_segments(&g);
        self.coloring.gradient_name = sg.name;
        self.coloring.sel_stop = 0;
        self.coloring.sel_segment = 0;
        self.coloring.use_custom_palette = true;
        self.coloring.use_duotone = false;
        self.coloring.use_binary = false;
    }

    /// Begin a rotation drag, latching the gradient as it is now as the baseline. `at` is the
    /// gradient position under the **press origin**.
    fn rotate_drag_start(&mut self, at: f32) {
        self.coloring.rot_drag = Some(RotDrag {
            prev: at,
            accum: 0.0,
            base: self.coloring.custom_segments.clone(),
        });
    }

    /// One frame of a rotation drag: `at` is where the pointer is now, in gradient position.
    /// Returns whether the gradient moved. A no-op when no rotation drag is in progress.
    fn rotate_drag_to(&mut self, at: f32) -> bool {
        let Some(mut d) = self.coloring.rot_drag.clone() else {
            return false;
        };
        let step = wrapped_step(d.prev, at);
        d.prev = at;
        d.accum += step;
        let moved = step != 0.0;
        if moved {
            let mut g = segments_to_gradient(&self.coloring.gradient_name, &d.base);
            g.rotate(d.accum);
            self.store_segments(&g);
        }
        self.coloring.rot_drag = Some(d);
        moved
    }

    /// Which saved gradient the view is currently showing, if any. See [`live_saved_index`].
    fn live_saved_gradient(&self) -> Option<usize> {
        live_saved_index(
            &self.saved_gradients,
            self.coloring.use_custom_palette,
            &self.coloring.custom_segments,
        )
    }

    /// Directory to open a file dialog in: the last one the user browsed to (if it still exists),
    /// else `fallback`. Gives every open/save dialog a shared, persisted memory. `fallback` is a
    /// closure so the per-category default (e.g. Pictures) is only computed on a fresh install.
    fn dialog_dir(&self, fallback: impl FnOnce() -> std::path::PathBuf) -> std::path::PathBuf {
        self.last_dir
            .as_ref()
            .filter(|d| d.is_dir())
            .cloned()
            .unwrap_or_else(fallback)
    }

    /// The process's current directory, or `.` if it can't be read — a neutral dialog fallback
    /// for non-image categories (scripts, locations) with no natural home like Pictures.
    fn cwd_dir() -> std::path::PathBuf {
        std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
    }

    /// [`Self::dialog_dir`] with the neutral current-directory fallback — for dialogs with no
    /// category-specific default.
    fn dialog_dir_default(&self) -> std::path::PathBuf {
        self.dialog_dir(Self::cwd_dir)
    }

    /// Record the directory a dialog just landed in, so the next one opens there. `picked` may be
    /// a chosen file (remember its parent) or a chosen folder (remember it directly); a save
    /// target need not exist yet, so a non-directory path is treated as a file.
    fn remember_dir(&mut self, picked: &std::path::Path) {
        let dir = if picked.is_dir() {
            Some(picked.to_path_buf())
        } else {
            picked.parent().map(|p| p.to_path_buf())
        };
        if let Some(d) = dir.filter(|d| !d.as_os_str().is_empty()) {
            self.last_dir = Some(d);
        }
    }

    /// Path to the bookmarks file in the config dir (honors `FRACTADYNE_CONFIG_DIR`).
    fn bookmarks_path() -> Option<std::path::PathBuf> {
        fractadyne_state::config_dir().map(|d| d.join("bookmarks.toml"))
    }

    /// Load saved bookmarks, and the notice when the file did not read whole ([`load_library`]: a
    /// copy is kept first, review finding 1). A thumbnail id that could not have come from the
    /// app is dropped (finding 19); the bookmark keeps its view and gets a new picture on its next
    /// jump.
    fn load_bookmarks() -> (Vec<Bookmark>, Option<String>) {
        let (mut list, note) = load_library::<Bookmark>(
            Self::bookmarks_path(),
            "bookmark",
            |n| tr!(app_bookmarks_partial, count = n),
            || tr!(app_bookmarks_unreadable),
        );
        for b in &mut list {
            if !b.thumb.is_empty() && !sane_thumb_id(&b.thumb) {
                diag::log_line("start", &format!("bookmark {:?}: thumbnail id {:?} is not one the app writes, dropped", b.name, b.thumb));
                b.thumb.clear();
            }
        }
        (list, note)
    }

    /// Persist bookmarks, merged with the file as it is on disk (another running copy may have
    /// added or deleted some, review finding 16) and written atomically (finding 2). A failure loses
    /// durable user data, so it's surfaced as a toast (queued, since this runs from contexts without
    /// an `egui::Context`).
    fn save_bookmarks(&mut self) {
        use fractadyne_state::durable::{merge3, read_entries_on_disk, write_atomic, OnDisk};
        let Some(path) = Self::bookmarks_path() else {
            return;
        };
        let theirs = match read_entries_on_disk::<Bookmark>(&path, "bookmark") {
            Ok(OnDisk::Missing) => Vec::new(),
            Ok(OnDisk::Entries(v)) => v,
            // Not TOML: it says nothing of what another copy did, so it changes nothing here.
            Ok(OnDisk::NotReadable) => self.library_base.bookmarks.clone(),
            // Unreadable right now (locked): saving would replace what we cannot see.
            Err(e) => {
                self.queue_toast(tr!(app_toast_bookmarks_save_failed, error = e.to_string()));
                return;
            }
        };
        let mut merged = merge3(&self.library_base.bookmarks, &self.bookmarks, &theirs);
        for b in &mut merged {
            if !b.thumb.is_empty() && !sane_thumb_id(&b.thumb) {
                b.thumb.clear();
            }
        }
        let text = match toml::to_string_pretty(&BookmarkFile { bookmark: merged.clone() }) {
            Ok(text) => text,
            Err(e) => {
                self.queue_toast(tr!(app_toast_bookmarks_serialize_failed, error = e.to_string()));
                return;
            }
        };
        match write_atomic(&path, text.as_bytes()) {
            Ok(()) => {
                self.bookmarks = merged.clone();
                self.library_base.bookmarks = merged;
            }
            Err(e) => self.queue_toast(tr!(app_toast_bookmarks_save_failed, error = e.to_string())),
        }
    }

    /// Add a bookmark of the current view (auto-names it if `name` is blank).
    fn add_bookmark(&mut self, name: &str) {
        let name = if name.trim().is_empty() {
            format!(
                "{} {}×",
                self.fractal.name(),
                fmt_zoom_log2(self.viewport.log2_magnification())
            )
        } else {
            name.trim().to_string()
        };
        self.bookmarks.push(Bookmark {
            name,
            meta: self.view_metadata(),
            thumb: String::new(),
        });
        // Render the preview later this frame (GPU available in `update`, view unchanged).
        self.pending_thumb = self.bookmarks.last().map(bookmark_key);
        self.save_bookmarks();
    }

    /// Directory holding bookmark thumbnail PNGs (honors `FRACTADYNE_CONFIG_DIR`).
    fn bookmark_thumbs_dir() -> Option<std::path::PathBuf> {
        fractadyne_state::config_dir().map(|d| d.join("bookmark_thumbs"))
    }

    fn bookmark_thumb_path(id: &str) -> Option<std::path::PathBuf> {
        Self::bookmark_thumbs_dir().map(|d| d.join(format!("{id}.png")))
    }

    /// Bookmark thumbnails come from a SCREENSHOT of the central panel, not a re-render: a
    /// preview should show exactly what the user bookmarked (WYSIWYG — palette, normalization,
    /// settle state and all), and it costs zero GPU iterate work. The old path re-rendered
    /// through `render_export` synchronously on the main thread — a full reference build plus
    /// seconds of storm-priced tiles racing the live walk, which lost the device
    /// (crash-1787194989). Two-phase: request the shot this frame, harvest it the next
    /// (`ViewportCommand::Screenshot` replies as `egui::Event::Screenshot` — the uitest idiom).
    fn process_pending_thumb(&mut self, ctx: &egui::Context) {
        // Harvest first: a reply may be waiting from last frame's request.
        if let Some(key) = self.thumb_shot.clone() {
            let shot = ctx.input(|inp| {
                inp.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(img) = shot {
                self.thumb_shot = None;
                // Where that bookmark is NOW: a delete or a merge may have moved it (finding 17),
                // and one deleted meanwhile gets nothing.
                if let Some(i) = bookmark_index(&self.bookmarks, &key) {
                    let (iw, ih) = (img.size[0] as u32, img.size[1] as u32);
                    // Crop the central panel (physical px), clamped to the shot's bounds.
                    let (x0, y0, cw, chh) = thumb_crop(self.central_rect_px, iw, ih);
                    let mut rgba = Vec::with_capacity((cw * chh * 4) as usize);
                    for y in y0..y0 + chh {
                        let row = &img.pixels[(y * iw + x0) as usize..(y * iw + x0 + cw) as usize];
                        for p in row {
                            rgba.extend_from_slice(&p.to_array());
                        }
                    }
                    let (tw, th, tpx) = fractadyne_export::box_thumbnail_rgba8(cw, chh, &rgba, 160);
                    let id = format!(
                        "{}-{i}",
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_nanos())
                            .unwrap_or(0)
                    );
                    if let Some(path) = Self::bookmark_thumb_path(&id) {
                        if let Some(parent) = path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        if fractadyne_export::write_png_rgba8(&path, tw, th, &tpx, None).is_ok() {
                            // A RECAPTURE (heal-on-jump) replaces the id -- delete the file the
                            // old id named, or every heal leaks an orphan PNG in the config dir.
                            let old = std::mem::replace(&mut self.bookmarks[i].thumb, id);
                            if !old.is_empty() {
                                if let Some(p) = Self::bookmark_thumb_path(&old) {
                                    let _ = std::fs::remove_file(p);
                                }
                                self.thumb_cache.remove(&old);
                            }
                            self.save_bookmarks();
                        }
                    }
                }
            }
            return; // one round-trip at a time; the reply arrives on a later frame
        }
        // Request: fire the screenshot for a freshly added bookmark.
        if let Some(key) = self.pending_thumb.take() {
            if bookmark_index(&self.bookmarks, &key).is_some() {
                self.thumb_shot = Some(key);
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
        }
    }

    /// Does this bookmark need a (re)capture? Yes when it has no thumbnail id at all, and yes
    /// when the file its id names is missing or DEGENERATE -- the 1x1 chrome-pixel PNGs the
    /// dual-view rect bug wrote before 0.2.41-beta.3 (an 86-byte gray dot that renders as
    /// nothing against the menu background). Decoding an ~86-byte header at click time is free.
    fn thumb_needs_capture(&self, i: usize) -> bool {
        let id = &self.bookmarks[i].thumb;
        if id.is_empty() {
            return true;
        }
        let Some(path) = Self::bookmark_thumb_path(id) else { return false };
        match fractadyne_export::read_png_rgba8(&path) {
            Ok((w, h, _)) => w < 8 || h < 8,
            Err(_) => true,
        }
    }

    /// Jump to bookmark `i` (restore its view), arming heal-on-jump when its thumbnail needs a
    /// (re)capture: once the view settles -- still exactly at the bookmark's coordinates -- the
    /// ordinary two-frame capture runs. The single entry point for both the menu rows and the
    /// Manage dialog, so the two jump paths cannot drift.
    pub(crate) fn bookmark_jump(&mut self, i: usize) {
        if i >= self.bookmarks.len() {
            return;
        }
        let heal = self.thumb_needs_capture(i);
        let meta = self.bookmarks[i].meta.clone();
        self.load_view_metadata(&meta);
        self.heal_thumb = if heal {
            Some((
                bookmark_key(&self.bookmarks[i]),
                self.viewport.center_x.clone(),
                self.viewport.center_y.clone(),
                self.viewport.log2_magnification(),
            ))
        } else {
            None
        };
    }

    /// Drive heal-on-jump: fire the capture once the render has settled, DISARM the moment the
    /// view is no longer exactly the bookmark's (any pan/zoom -- a healed thumbnail must show
    /// the bookmarked view, never wherever the user wandered next). Settled = the same
    /// [`Self::spinner_busy`] inputs the working cue uses, both panes in dual view.
    fn process_thumb_heal(&mut self, ctx: &egui::Context) {
        let Some((ref key, ref tx, ref ty, tl2)) = self.heal_thumb else { return };
        let Some(i) = bookmark_index(&self.bookmarks, key) else {
            self.heal_thumb = None;
            return;
        };
        if !self.thumb_needs_capture(i) {
            self.heal_thumb = None;
            return;
        }
        let at_target = self.viewport.center_x.cmp(tx).is_some_and(|o| o == 0)
            && self.viewport.center_y.cmp(ty).is_some_and(|o| o == 0)
            && (self.viewport.log2_magnification() - tl2).abs() < 1e-9;
        if !at_target {
            self.heal_thumb = None;
            return;
        }
        let busy = Self::spinner_busy(
            self.recompute_rx[0].is_some(),
            self.perf.tile_pending[0],
            self.perf.chunk_pending[0],
            self.tour_playing(),
        ) || (self.dual
            && Self::spinner_busy(
                self.recompute_rx[1].is_some(),
                self.perf.tile_pending[1],
                self.perf.chunk_pending[1],
                self.tour_playing(),
            ));
        if busy || self.pending_thumb.is_some() || self.thumb_shot.is_some() {
            // Not settled yet (or a capture is already in flight): keep the frame clock ticking
            // so the busy-to-idle transition is observed even on an otherwise idle UI.
            crate::diag::repaint_after(ctx, std::time::Duration::from_millis(250));
            return;
        }
        self.pending_thumb = self.heal_thumb.take().map(|(key, ..)| key);
    }

    /// Fetch (lazily loading + caching) the texture for a bookmark thumbnail id.
    fn bookmark_thumb_texture(&mut self, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
        if id.is_empty() {
            return None;
        }
        if let Some(tex) = self.thumb_cache.get(id) {
            return Some(tex.clone());
        }
        let path = Self::bookmark_thumb_path(id)?;
        let (w, h, rgba) = fractadyne_export::read_png_rgba8(&path).ok()?;
        if w < 8 || h < 8 {
            // A degenerate capture (the pre-beta.3 1x1 chrome pixel) stretched to a 64px button
            // image is an invisible gray square -- worse than the honest no-thumbnail row. Not
            // cached: heal-on-jump replaces the file, and the cache would outlive it.
            return None;
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
        let tex = ctx.load_texture(format!("bmthumb.{id}"), img, egui::TextureOptions::LINEAR);
        self.thumb_cache.insert(id.to_string(), tex.clone());
        Some(tex)
    }

    /// Scan the gallery folder for exported PNG/EXR files with Fractadyne metadata,
    /// newest first. Thumbnails load lazily afterward.
    fn scan_gallery(&mut self) {
        self.gallery.entries.clear();
        for (path, m) in scan_gallery_dir(&self.gallery.dir) {
            let zoom = gallery_zoom_label(&meta_get(&m, "zoom"));
            self.gallery.entries.push(GalleryEntry {
                fractal: meta_get(&m, "fractal"),
                zoom,
                saved: meta_get(&m, "saved"),
                notes: meta_get(&m, "notes"),
                app_version: format!("Fractadyne {}", meta_get(&m, "version")),
                path,
                meta: m,
                thumb: None,
                thumb_tried: false,
            });
        }
    }
}

// ================================================================================================
// impl FractadyneApp - Navigation, view control + pointer input
// ================================================================================================

impl FractadyneApp {

    /// Switch fractal type, resetting to that fractal's default view.
    fn set_fractal(&mut self, kind: FractalKind) {
        if self.fractal == kind {
            return;
        }
        if kind == FractalKind::Custom && self.custom.is_none() {
            // Nothing to render: Custom is entered through `apply_custom_formula`, which sets the
            // formula first. Refused rather than drawing some other formula under its name.
            diag::log_line("formula", "switch to Custom refused: no custom formula has been applied");
            return;
        }
        self.fractal = kind;
        if !kind.supports_julia() {
            self.julia_mode = false;
            self.dual = false; // no Julia counterpart → dual view is meaningless
        }
        let (cx, cy) = kind.default_center();
        self.viewport.reset();
        self.viewport.center_x = fractadyne_core::BigFloat::from_f64(cx, 64);
        self.viewport.center_y = fractadyne_core::BigFloat::from_f64(cy, 64);
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs(); // dynamics changed → drop the cached reference orbits
        if kind == FractalKind::Life {
            self.life_home(); // a universe's home frames its pattern, not the Mandelbrot 1×
        }
        if kind == FractalKind::LSystem {
            self.lsystem_home(); // and a drawing's frames the drawing
        }
    }

    /// Drop the references built for other values of the custom formula's parameters, as a slider
    /// changes one. Unlike [`Self::invalidate_refs`], a build in flight is left to finish: its thread
    /// runs on either way, so dropping it on every frame of a drag would pile up bignum builds. Its
    /// result is for other values, and is thrown away when it is in (`RecomputeResult::custom`); the
    /// next build starts then. Nor is what the view has learned (its iterations, its color range)
    /// reset: the picture changes little from one frame of a drag to the next.
    /// With `VALUE_REFRESH`, a view keeps the reference of the values it draws, and drops it as it
    /// takes up others (`drop_refs_of_other_values`). Only those built ahead go here.
    fn drop_other_values_refs(&mut self) {
        if !self.perf.value_refresh {
            for cache in &mut self.ref_cache {
                cache.ref_pt = None;
            }
            self.pending_coarse = [None, None];
            self.pending_install = [None, None];
        }
        self.ref_prefetch.clear();
        self.hold_prefetch.clear();
    }

    /// Drop both per-view reference caches (call when the formula/mode/center changes
    /// such that the cached references no longer apply).
    fn invalidate_refs(&mut self) {
        self.ref_cache[0].ref_pt = None;
        self.ref_cache[1].ref_pt = None;
        // A new view's reference may escape where the old one didn't — retry extensions there.
        // Drop any in-flight recompute — its result is for the old fractal/mode and must not
        // install (would render the wrong formula until the next recompute).
        self.recompute_rx = [None, None];
        // ...and a parked coarse preview is a result from that same dropped pipeline.
        self.pending_coarse = [None, None];
        self.pending_install = [None, None];
        // Same for the playback lookahead: a prefetched reference for the old fractal/params
        // must never install after a change.
        self.ref_prefetch.clear();
        self.hold_prefetch.clear();
        // A new view's iteration needs are unrelated — restart the adaptive budget probe.
        self.perf.iter_boost = [1.0, 1.0];
        self.perf.iter_probe = [None, None];
        self.perf.iter_plateau = [false, false];
        self.perf.iter_stall = [0, 0];
        self.perf.iter_stall_base = [1.0, 1.0];
        self.perf.iter_repicked = [false, false];
        self.perf.iter_verdict = [None, None];
        self.perf.capped_frac = [None, None];
        self.perf.iter_exhausted = [false, false];
        self.perf.norm_range = [None, None];
        self.perf.norm_pal = [None, None];
        self.perf.count_base = [0, 0];
        self.perf.eq_fed = [None, None];
        self.perf.trap_pal = [None, None];
        self.perf.trap_shown = [None, None];
        self.perf.trap_sig = [0, 0];
        self.perf.trap_eq_fed = [None, None];
        self.perf.inside_pal = [None, None];
        self.perf.inside_shown = [None, None];
        self.perf.inside_sig = [0, 0];
        self.perf.esc_hist = [None, None];
        self.perf.esc_top = [None, None];
        self.perf.reading_pool = [render::ReadingPool::default(); 2];
        self.perf.norm_sig = [0, 0];
        self.perf.norm_locked = [false, false];
    }

    /// Zoom the main viewport about its center (factor < 1 zooms in).
    fn zoom_center(&mut self, factor: f64) {
        let (cx, cy) = (self.viewport.width_px * 0.5, self.viewport.height_px * 0.5);
        self.viewport.zoom_at(cx, cy, factor);
    }

    /// Click-to-zoom action (single view): recenter on a canvas point (`px`/`py` in device pixels)
    /// and dive in by `render_cfg.click_zoom_factor`, or back out by it when `out`. Reuses the
    /// box-zoom recenter idiom (pan the point to center, then scale via the bignum viewport, so it
    /// stays deep-zoom-correct). Records a nav step so each click is Backspace-undoable, and marks
    /// the view interacting so it settles to full quality afterward. `now` = `ctx.input(|i| i.time)`.
    fn click_zoom_at(&mut self, px: f64, py: f64, out: bool, now: f64) {
        self.click_zoom_at_view(px, py, out, now, false);
    }

    /// The single view's click, as the user makes it: the jump (`click_zoom_at`), then — with
    /// "Snap to nearest center" on — the nucleus solve that settles the center onto the nearest
    /// minibrot (`start_snap_solve`; it declines a Julia view or a family without the solvers).
    ///
    /// ⛔The single view jumped and never snapped. The snap was added to the dual-view panels' click
    /// (`nav_and_draw`) alone, and `draw_central` called `click_zoom_at`, so the setting did nothing
    /// in single view from the day it shipped (c1b1fea4) — the 2026-10-31 user report: "fix the
    /// snap to center so it works if enabled". ⭐One method for the click AND its snap, which the
    /// click harness (`--zoomtest-click`) calls too, so it cannot drift from the UI's click again.
    pub(crate) fn click_zoom_and_snap(&mut self, ctx: &egui::Context, px: f64, py: f64, out: bool) {
        let aim = self.viewport.pixel_to_complex(px, py);
        self.click_zoom_at(px, py, out, ctx.input(|i| i.time));
        // The line the dual-view panels write for every click (`nav_and_draw`): how far the clicked
        // point landed from the center, which separates a mis-landing from aim error × factor.
        let vp = &self.viewport;
        let dx = fractadyne_core::sub_f64(&vp.center_x, &aim.0, vp.precision);
        let dy = fractadyne_core::sub_f64(&vp.center_y, &aim.1, vp.precision);
        let dist = (dx * dx + dy * dy).sqrt();
        let err_px = if dist > 0.0 { (dist.log2() - vp.units_per_pixel.log2()).exp2() } else { 0.0 };
        let f = self.render_cfg.click_zoom_factor.max(1.01);
        crate::diag::log_line(
            "view",
            &format!(
                "click-zoom view 0: clicked ({px:.1},{py:.1}) of {:.0}x{:.0} px, factor {}{f:.0}× — the \
                 clicked point landed {err_px:.2} px from center (anything near 0 means the click was \
                 exact and what moved is your aim, magnified {f:.0}×)",
                vp.width_px,
                vp.height_px,
                if out { "1/" } else { "" },
            ),
        );
        if self.click_zoom_snap {
            self.start_snap_solve(ctx);
        }
    }

    /// Click-to-zoom on a named panel. `px`/`py` are physical pixels within THAT panel's rect, not
    /// the window — in dual view the two panels have different origins and different viewports, and
    /// feeding one panel's pixels to the other's viewport lands somewhere else entirely.
    fn click_zoom_at_view(&mut self, px: f64, py: f64, out: bool, now: f64, is_julia: bool) {
        let f = self.render_cfg.click_zoom_factor.max(1.01) as f64;
        let factor = if out { f } else { 1.0 / f }; // zoom_at: factor < 1 ⇒ zoom in
        let vp = if is_julia { &mut self.julia_viewport } else { &mut self.viewport };
        vp.recenter_and_zoom(px, py, factor);
        self.pointer.zoom_vel = 0.0; // cancel any continuous-zoom glide so the jump lands clean
        // ⭐The code that moves a view marks it moving — the same rule `draw_dual`'s glide and the
        // minimap follow. Without it everything keyed on `interacting` reads the wrong state.
        self.pointer.settle_t[is_julia as usize] = now;
        self.record_nav();
    }
}

impl FractadyneApp {
    /// Stash the main view for the crash-view `.fdn` (see [`CrashView`]). Cheap — two `BigFloat`
    /// clones and a lock; called every frame so the device-lost handler always has the CURRENT view.
    fn stash_crash_view(&self) {
        if let Ok(mut g) = CRASH_VIEW.lock() {
            *g = Some(CrashView {
                fractal: self.fractal,
                custom: self.custom.clone().filter(|_| self.fractal == FractalKind::Custom),
                julia: self.julia_mode,
                julia_c: self.julia_c,
                cx: self.viewport.center_x.clone(),
                cy: self.viewport.center_y.clone(),
                upp_log2: self.viewport.units_per_pixel.log2(),
                log2mag: self.viewport.log2_magnification(),
                rotation: self.viewport.rotation,
                max_iter: self.render_cfg.max_iter,
                auto_iter: self.render_cfg.auto_iter,
                masses: self.masses_now(),
            });
        }
    }
}

impl FractadyneApp {
    /// Keep an expression-defined center exact as the view zooms deeper.
    ///
    /// A center entered as an expression ([`CenterExpr`]) is resolved to a `BigFloat` at the depth it
    /// was entered. A pure zoom-in never refreshes that value (it only pads it with zeros), so past
    /// the entered precision the center would silently drift. While the live center still sits
    /// EXACTLY on the expression's point — i.e. only zoom, no pan, has happened since — re-derive the
    /// expression at the precision the current magnification needs, so an exact landmark stays exact
    /// all the way down. Once the center is panned off the point, this is a two-comparison no-op and
    /// the plain center carries the exploration (the offset is materialized only when saving).
    fn refresh_center_expr(&mut self) {
        let Some(ce) = self.center_expr.as_ref() else { return };
        // On-point iff the live center equals what the expression last produced (an exact-value
        // check via subtraction: a center-preserving zoom re-sizes the value but does not change it).
        let p = self.viewport.precision;
        let on_point = fractadyne_core::bf_sub(&self.viewport.center_x, &ce.res_re, p).is_zero()
            && fractadyne_core::bf_sub(&self.viewport.center_y, &ce.res_im, p).is_zero();
        if !on_point {
            return;
        }
        let needed =
            fractadyne_core::precision_for_octaves(self.viewport.log2_magnification().max(0.0).ceil() as u64);
        if needed <= ce.prec {
            return; // the current derivation already carries enough precision for this depth
        }
        // Re-derive with headroom so a slow zoom doesn't re-parse (and rebuild the reference) every
        // frame — only when the depth crosses past the precision we last derived at.
        let target = needed + 64;
        let (Some(re), Some(im)) = (
            fractadyne_core::parse_bf_prec(&ce.re, target),
            fractadyne_core::parse_bf_prec(&ce.im, target),
        ) else {
            return;
        };
        self.viewport.center_x = re.clone();
        self.viewport.center_y = im.clone();
        let ce = self.center_expr.as_mut().unwrap();
        ce.res_re = re;
        ce.res_im = im;
        ce.prec = target;
        self.invalidate_refs();
    }
}

impl FractadyneApp {
    /// Snapshot the current location for navigation history.
    fn snapshot_view(&self) -> ViewSnapshot {
        ViewSnapshot {
            cx: self.viewport.center_x.clone(),
            cy: self.viewport.center_y.clone(),
            upp: self.viewport.units_per_pixel,
            prec: self.viewport.precision,
            rot: self.viewport.rotation,
        }
    }

    /// Restore a navigation snapshot (location only).
    fn apply_snapshot(&mut self, s: &ViewSnapshot) {
        self.viewport.center_x = s.cx.clone();
        self.viewport.center_y = s.cy.clone();
        self.viewport.units_per_pixel = s.upp;
        self.viewport.precision = s.prec;
        self.viewport.rotation = s.rot;
        // Undo/redo restores the center as a fixed value; drop any live expression anchor (the
        // history records the decimal center, not the expression it may have come from).
        self.center_expr = None;
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
    }

    /// Record the current location onto the undo history (deduped vs. the top), and
    /// clear the redo stack. Called when the view settles and after discrete jumps.
    fn record_nav(&mut self) {
        let snap = self.snapshot_view();
        self.nav.record(snap);
        // Every DELIBERATE jump goes through here — click-zoom, box-zoom, a bookmark, Go-to, the
        // minimap, a minibrot solve. The jump tripwire skips the frame after one, so the thing it
        // reports is only ever a move the user did not ask for.
        self.perf.nav_epoch = self.perf.nav_epoch.wrapping_add(1);
    }

    /// ⭐**The view moved further in one frame than anything driving it could account for.**
    /// Always on, and rate-limited to one line per episode: the 2026-09-17 field report was "on
    /// zoom the center seems to sometimes drift or jump", which is not reproducible to order and
    /// which no existing trace would have caught. A glide is bounded — the timestep is clamped to
    /// 100 ms and the rate to the zoom-speed slider, so the most one frame can do is about 0.27
    /// octaves — and every deliberate jump bumps `nav_epoch`. What is left is what we are looking
    /// for, and this prints its own evidence: how far, in what, and what else was happening.
    ///
    /// Depth limit, stated rather than hidden: the center delta comes back through `sub_f64`, so
    /// past ~1e300× it underflows to zero and this reports nothing. That is the safe direction —
    /// silence rather than a false alarm — and the magnification half keeps working at any depth.
    fn track_view_jump(&mut self, view: usize, ctx: &egui::Context) {
        // ⛔**Do not enumerate the gestures that may legitimately move the view — invert it.**
        // The first draft suppressed only `record_nav`, and `minimap_pan` does not call it, so a
        // minimap drag would have reported itself as a mystery jump every frame. A rule that has
        // to list every way a user can move a view is a rule that will miss one. While a pointer
        // button is down the user IS moving it, whichever widget they grabbed, so say nothing.
        if ctx.input(|i| i.pointer.any_down()) {
            self.perf.view_jump_logged[view] = false;
            self.perf.view_prev[view] = None; // resync on release rather than report the whole drag
            return;
        }
        let vp = if view == 1 { &self.julia_viewport } else { &self.viewport };
        let l2 = vp.log2_magnification();
        let (cx, cy) = (vp.center_x.clone(), vp.center_y.clone());
        let upp_l2 = vp.units_per_pixel.log2();
        let nav = self.perf.nav_epoch;
        let prev = self.perf.view_prev[view].take();
        self.perf.view_prev[view] = Some((l2, cx.clone(), cy.clone(), nav));
        let Some((pl2, pcx, pcy, pnav)) = prev else { return };
        if pnav != nav {
            return; // a deliberate navigation landed this frame; it is allowed to jump
        }
        // What a glide could have done: the rate slider times the clamped timestep, plus slack.
        const MAX_GLIDE_OCTAVES: f64 = 0.27;
        let d_oct = (l2 - pl2).abs();
        let prec = fractadyne_core::precision_for_octaves(l2.max(0.0).ceil() as u64) + 32;
        let dx = fractadyne_core::sub_f64(&cx, &pcx, prec);
        let dy = fractadyne_core::sub_f64(&cy, &pcy, prec);
        let dist = (dx * dx + dy * dy).sqrt();
        // Distance in PIXELS of the view it moved in, which is the unit the eye actually judges.
        let px = if dist > 0.0 { (dist.log2() - upp_l2).exp2() } else { 0.0 };
        let big_zoom = d_oct > MAX_GLIDE_OCTAVES * 3.0;
        let big_pan = px.is_finite() && px > 200.0;
        if !big_zoom && !big_pan {
            self.perf.view_jump_logged[view] = false; // quiet again: re-arm the next episode's line
            return;
        }
        if self.perf.view_jump_logged[view] {
            return;
        }
        self.perf.view_jump_logged[view] = true;
        crate::diag::log_line(
            "view",
            &format!(
                "⚠JUMP view {view}: 2^{pl2:.4} → 2^{l2:.4} ({d_oct:.4} octaves) and the center \
                 moved {px:.0} px in one frame — reproject={} tile={} chunk={} building={} \
                 zoom_vel={:.4} interacting_t={:.3} ref_len={}",
                self.perf.prev_real.get(view.min(1)).map(|r| !r).unwrap_or(false),
                self.perf.tile_pending[view],
                self.perf.chunk_pending[view],
                self.recompute_rx[view].is_some(),
                self.pointer.zoom_vel,
                self.pointer.settle_t[view.min(1)],
                self.ref_cache[view].orbit_len,
            ),
        );
    }

    /// A stable identity for the Mandelbrot view on screen — fractal family, Julia mode, zoom, and
    /// the full-precision center. Used by the ambient period readout to tell whether a solved
    /// minibrot period still describes what is displayed: it changes only when the user moves the
    /// view (settling re-renders the same center and zoom, so the readout doesn't flicker), and it
    /// carries the family so a period never bleeds across a fractal or Julia switch.
    fn view_key(&self) -> String {
        format!(
            "{}/{:x}:{}|{}|{}|{}",
            self.fractal.formula_id(),
            self.values_key_now(),
            self.julia_mode as u8,
            fmt_zoom_field(self.viewport.log2_magnification()),
            fractadyne_core::to_decimal_string(&self.viewport.center_x),
            fractadyne_core::to_decimal_string(&self.viewport.center_y),
        )
    }

    /// Step back / forward through visited locations.
    fn undo_view(&mut self) {
        if let Some(prev) = self.nav.undo() {
            self.apply_snapshot(&prev);
            self.nav.was_interacting = false;
        }
    }

    fn redo_view(&mut self) {
        if let Some(s) = self.nav.redo() {
            self.apply_snapshot(&s);
            self.nav.was_interacting = false;
        }
    }

    /// Shared tail of a navigation jump: stop any glide, drop cached references, push history.
    fn finish_nav_jump(&mut self) {
        // A feature jump (minibrot snap/solve) lands on a solved coordinate, not an expression.
        self.center_expr = None;
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
        self.record_nav();
    }
}

impl FractadyneApp {
    /// Turn the main view by `deg` degrees, positive counterclockwise (design/view-rotation.md R4: the
    /// keys and the Navigate dial), as a gesture: the view is in motion until it settles.
    pub(crate) fn turn_view(&mut self, ctx: &egui::Context, deg: f64) {
        self.viewport.rotation = fractadyne_core::wrap_rotation(self.viewport.rotation + deg);
        self.view_turned(ctx);
    }

    /// The main view's rotation was just changed (the dial, the keys): stamp the motion clock as a
    /// pan does, so the change renders as one and the view settles after it.
    pub(crate) fn view_turned(&mut self, ctx: &egui::Context) {
        self.pointer.settle_t[0] = ctx.input(|i| i.time);
        self.schedule_repaint(ctx);
    }

    /// Reset the current view to the fractal's default (both panels in dual view).
    fn reset_view(&mut self) {
        let (cx, cy) = self.fractal.default_center();
        self.viewport.reset_to(cx, cy);
        if self.fractal == FractalKind::Life {
            self.life_home();
        }
        if self.fractal == FractalKind::LSystem {
            self.lsystem_home();
        }
        if self.dual {
            self.julia_viewport.reset_to(0.0, 0.0);
        }
        self.center_expr = None; // home is a fixed default, not an expression anchor
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
        self.record_nav();
    }
}

impl FractadyneApp {
    /// Begin a smooth zoom-out back to the home view. If already at (or near) home,
    /// just snaps via `reset_view`. `now` is the current app time (`ctx.input.time`).
    fn zoom_home(&mut self, now: f64) {
        // A universe has no 1× to glide back to: Home frames the pattern (and a drawing, the
        // drawing).
        if matches!(self.fractal, FractalKind::Life | FractalKind::LSystem) {
            self.reset_view();
            return;
        }
        let m_logmag = home_start_logmag(&self.viewport);
        let j_logmag = if self.dual { home_start_logmag(&self.julia_viewport) } else { 0.0 };
        let deepest = m_logmag.max(j_logmag);
        if deepest < 0.02 {
            self.reset_view();
            return;
        }
        let deepest_l2 = deepest / std::f64::consts::LN_2;
        let stops = home_stops(deepest_l2);
        let steps = (!stops.is_empty()).then_some(HomeSteps { deepest_l2, stops, next: 0, arrived: None, finished: None });
        // The glide after the stops covers what is left from the last one (`glide_from`).
        let glide_from = steps.as_ref().map_or(1.0, |s| HOME_SMOOTH_LOG2 / s.deepest_l2);
        self.home_anim = Some(HomeAnim {
            start_time: now,
            duration: home_glide_seconds(deepest * glide_from),
            m_start_center: (self.viewport.center_x.clone(), self.viewport.center_y.clone()),
            m_start_logmag: m_logmag,
            j_start_center: (
                self.julia_viewport.center_x.clone(),
                self.julia_viewport.center_y.clone(),
            ),
            j_start_logmag: j_logmag,
            m_start_rot: self.viewport.rotation,
            j_start_rot: self.julia_viewport.rotation,
            dual: self.dual,
            glide_from,
            steps,
        });
        self.center_expr = None; // heading home leaves the anchor behind
        self.pointer.zoom_vel = 0.0;
    }

    /// Put both views at the share `f` of their start depth on the Home path (the center lerps
    /// toward Home as the glide's does).
    fn home_place(&mut self, anim: &HomeAnim, f: f64) {
        self.viewport.home_lerp(self.fractal.default_center(), &anim.m_start_center, anim.m_start_logmag * f);
        // The turn goes back with the depth, the short way (the angle is in (-180, 180]).
        self.viewport.rotation = anim.m_start_rot * f.clamp(0.0, 1.0);
        if anim.dual {
            self.julia_viewport.home_lerp((0.0, 0.0), &anim.j_start_center, anim.j_start_logmag * f);
            self.julia_viewport.rotation = anim.j_start_rot * f.clamp(0.0, 1.0);
        }
    }

    /// The stop's own picture is on screen: each view's live texture holds a render complete for
    /// its ask (`ContentTrack::live_complete`) that is the stop's — this device's own render, tagged
    /// at or after the frame the view reached the stop, or a frame captured then at its depth
    /// (`RefCache::frozen_frame` / `frozen_l2`: a worker frame's ticket). ⚠A worker frame's tag
    /// carries `LIVE_TAG_BIT` and out-ranks every frame index, so a worker frame of the view BEFORE
    /// the jump, adopted just after it, passed for the stop's picture (stop 1 "finished" in 0.07 s,
    /// the start view held). ⚠The frozen latch is perturbation-only, so a DIRECT stop (2^12) never
    /// moved it and gave way with its picture on screen: the device's own render counts too —
    /// checked against the GPU's own account of the pixels (`ContentTrack::live_pixels_ok`) and the
    /// view this frame asked for, because a frame that dispatches nothing still stamps its tag, and
    /// the jump frame stamped the start view's complete picture as the stop's (stop 1 in 0.05 s).
    fn home_stop_pictured(&self, since_frame: u64, dual: bool) -> bool {
        let done = |v: usize, l2: f64| {
            let c = &self.perf.content[v];
            let r = &self.ref_cache[v];
            let reported = self.perf.pixels_stamp[v].load(std::sync::atomic::Ordering::SeqCst);
            let own = c.live_tag & crate::motion_worker::LIVE_TAG_BIT == 0
                && c.live_tag >= since_frame
                && c.live_stamp == self.perf.content_stamp_asked[v]
                && c.live_pixels_ok(reported);
            let latched = r.frozen_frame >= since_frame && (r.frozen_l2 - l2).abs() < 0.5;
            c.live_complete && (own || latched)
        };
        done(0, self.viewport.log2_magnification())
            && (!dual || done(1, self.julia_viewport.log2_magnification()))
    }

    /// A stepped Home's frame (`advance_home_anim`): reach the next stop, or wait at this one for its
    /// picture, show it, and move on; after the last, hand over to the glide. The views stand still
    /// at a stop — no interaction is stamped — so the app renders them as settled views and holds
    /// the last finished picture (at full size, `Perf::hold_home_step`) until the stop's own is.
    fn advance_home_steps(&mut self, anim: &mut HomeAnim, now: f64) {
        let Some(steps) = anim.steps.as_mut() else { return };
        match steps.arrived {
            None => {
                let f = steps.stops[steps.next] / steps.deepest_l2;
                steps.arrived = Some((now, self.perf.frame_idx));
                steps.finished = None;
                self.perf.hold_home_step = [true; 2];
                crate::diag::log_line(
                    "home",
                    &format!(
                        "stepped Home: stop {} of {} at 2^{:.1} (from 2^{:.1})",
                        steps.next + 1,
                        steps.stops.len(),
                        steps.stops[steps.next],
                        steps.deepest_l2,
                    ),
                );
                self.home_place(anim, f);
            }
            Some((at, since)) => {
                if steps.finished.is_none() && self.home_stop_pictured(since, anim.dual) {
                    steps.finished = Some(now);
                    crate::diag::log_line(
                        "home",
                        &format!("stepped Home: stop {} pictured after {:.2} s", steps.next + 1, now - at),
                    );
                }
                if home_stop_done(now, at, steps.finished) {
                    if steps.finished.is_none() {
                        crate::diag::log_line(
                            "home",
                            &format!(
                                "stepped Home: stop {} gave way after {HOME_STOP_MAX_SECONDS} s with no finished picture",
                                steps.next + 1
                            ),
                        );
                    }
                    steps.next += 1;
                    steps.arrived = None;
                    if steps.next >= steps.stops.len() {
                        // The last stop is the glide's start: from here, as an ordinary Home.
                        anim.steps = None;
                        anim.start_time = now;
                        self.perf.hold_home_step = [false; 2];
                    }
                }
            }
        }
    }

    /// Advance the active zoom-home animation by one frame. Returns true while it is
    /// still running (so the caller can keep requesting repaints).
    fn advance_home_anim(&mut self, ctx: &egui::Context) -> bool {
        let Some(mut anim) = self.home_anim.take() else {
            return false;
        };
        // Let the user grab control: any pan/zoom input cancels the glide in place.
        let interrupted = ctx.input(|i| {
            i.pointer.primary_down()
                || i.key_down(egui::Key::Space)
                || i.smooth_scroll_delta.y != 0.0
        });
        if interrupted {
            self.perf.hold_home_step = [false; 2];
            return false;
        }
        let now = ctx.input(|i| i.time);
        if anim.steps.is_some() {
            self.advance_home_steps(&mut anim, now);
            if anim.steps.is_some() {
                self.home_anim = Some(anim);
                return true;
            }
            // The last stop is done: the glide starts on THIS frame, from the stop's own view
            // (u = 0), so no settled frame comes between them. One did: no longer a stop, it began a
            // full-size walk, and the glide's hold served that walk's first pass — a black frame
            // between the last stop's picture and the glide (2^1663, 2026-10-26).
        }
        let u = ((now - anim.start_time) / anim.duration).clamp(0.0, 1.0);
        if u >= 1.0 {
            self.reset_view(); // exact home (center + zoom), invalidates references
            return false;
        }
        // Ease in/out (smoothstep) on the remaining log-magnification.
        let e = u * u * (3.0 - 2.0 * u);
        let remain = 1.0 - e;
        self.home_place(&anim, anim.glide_from * remain);
        // Treat the glide as interaction so AA stays off and references aren't
        // recomputed every frame (rebasing covers the motion; quality on settle).
        self.pointer.settle_t = [now; 2];
        self.home_anim = Some(anim);
        true
    }
}

impl FractadyneApp {
    /// Toggle the dual linked view, framing the Julia panel when turning it on.
    fn toggle_dual(&mut self) {
        if !self.fractal.supports_julia() {
            self.dual = false; // no Julia → no dual (guards any non-UI caller)
            return;
        }
        self.dual = !self.dual;
        if self.dual {
            self.julia_viewport.reset_to(0.0, 0.0);
        }
        self.invalidate_refs();
    }

    /// Which of the three pictures the current formula is being shown as.
    ///
    /// `julia_mode` and `dual` are two booleans, but only THREE of their four combinations are
    /// legal, and the UI already spent effort suppressing the fourth (the Julia checkbox was
    /// disabled while dual was on). Naming the three states directly is what lets the picker
    /// present them as one choice — and one choice is what can be worded to explain that a Julia
    /// set is a point of the parameter plane rather than a separate fractal.
    fn show_mode(&self) -> ShowMode {
        show_mode_of(self.dual, self.julia_mode)
    }

    /// Move to one of the three states, whatever the current one is.
    ///
    /// Goes through `toggle_dual` rather than assigning `dual`, because that is where the Julia
    /// panel's framing and the reference invalidation live — two copies of "what entering dual
    /// means" is exactly how the old toolbar/menu pair drifted apart. `julia_mode` is also
    /// NORMALIZED here (cleared when entering dual), so the flag a session saves always matches
    /// the picture on screen; it used to keep a stale `true` underneath a dual view.
    fn set_show_mode(&mut self, m: ShowMode) {
        if self.show_mode() == m {
            return;
        }
        if m != ShowMode::Set && !self.fractal.supports_julia() {
            return; // no free parameter → no Julia, and no dual either
        }
        let (want_dual, want_julia) = show_mode_flags(m);
        if want_dual != self.dual {
            self.toggle_dual();
        }
        if want_julia != self.julia_mode {
            self.julia_mode = want_julia;
            self.invalidate_refs();
        }
    }

    /// Newton-Raphson zoom framing: the minibrot's own width occupies this fraction of the view
    /// height after the jump.
    ///
    /// Chosen by measurement, not taste. The visible copy — cardioid, bulbs, and the embedded
    /// Julia decoration that reads as part of it — runs about 1.6× the bare size estimate at high
    /// period, so 0.25 puts roughly 40% of the frame on the minibrot and leaves the rest as
    /// context. It also makes the degenerate case exact: period 1 (the whole set, size 1) frames
    /// at magnification 1 — precisely the home view.
    const ATOM_FILL: f64 = 0.25;

    /// Depth that frames a minibrot of the given `log₂` size — the destination of a
    /// Newton-Raphson zoom.
    fn atom_frame_log2mag(log2_size: f64) -> f64 {
        Viewport::REFERENCE_HEIGHT.log2() + Self::ATOM_FILL.log2() - log2_size
    }

    /// Jump to a Mandelbrot location (full-precision center strings + magnification),
    /// e.g. a famous-locations entry. Switches to Mandelbrot, single view.
    fn goto_location(&mut self, cx: &str, cy: &str, mag: f64, name: &str, ctx: &egui::Context) {
        let (Some(x), Some(y)) =
            (fractadyne_core::parse_bf(cx), fractadyne_core::parse_bf(cy))
        else {
            return;
        };
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.viewport.set_center_mag(x, y, mag.max(1.0));
        self.viewport.precision = fractadyne_core::precision_for_magnification(mag);
        self.center_expr = None; // a discrete jump to a fixed coordinate — no anchor to re-derive
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
        self.record_nav();
        self.set_toast(format!("{name} · {}×", fmt_zoom(mag)), ctx);
    }

    /// Jump to a Mandelbrot point given as coordinate EXPRESSIONS, PRESERVING the expression as the
    /// center's anchor so a deeper zoom re-derives it exactly ([`CenterExpr`]) — the opposite of
    /// [`goto_location`], whose entries are fixed decimals. Used by the [`EXPRESSION_POI`] menu: the
    /// cardioid bulb roots are transcendental, so a decimal would drift off the point at depth.
    fn goto_expression(&mut self, re: &str, im: &str, mag: f64, name: &str, ctx: &egui::Context) {
        let prec = fractadyne_core::precision_for_magnification(mag);
        let (Some(x), Some(y)) =
            (fractadyne_core::parse_bf_prec(re, prec), fractadyne_core::parse_bf_prec(im, prec))
        else {
            self.set_toast(tr!(app_toast_coordinates_failed, name = name), ctx);
            return;
        };
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.viewport.set_center_mag(x, y, mag.max(1.0));
        self.viewport.precision = prec;
        // Capture against the live center (post-set) so it reads as on-point immediately, and the
        // next zoom re-derives the expression at the deeper precision.
        self.center_expr = CenterExpr::capture(
            re,
            im,
            self.viewport.center_x.clone(),
            self.viewport.center_y.clone(),
            self.viewport.precision,
        );
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
        self.record_nav();
        self.set_toast(format!("{name} · {}×", fmt_zoom(mag)), ctx);
    }

    /// Jump to a random interesting location: find a point on the set boundary by
    /// bisecting between an interior anchor and a random exterior direction, then zoom in
    /// a random amount. Boundary points are always detail-rich.
    fn random_location(&mut self, ctx: &egui::Context) {
        let seed = ctx.input(|i| i.time).to_bits();
        let (cx, cy, mag) = random_boundary_location(seed);
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.viewport.set_center_mag(
            fractadyne_core::BigFloat::from_f64(cx, 64),
            fractadyne_core::BigFloat::from_f64(cy, 64),
            mag,
        );
        self.viewport.precision = fractadyne_core::precision_for_magnification(mag);
        self.viewport.rotation = 0.0; // a new place, unturned (design/view-rotation.md, jump sites)
        self.center_expr = None; // a discrete jump to a fixed coordinate — no anchor to re-derive
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
        self.record_nav();
        self.set_toast(tr!(app_toast_random_location, zoom = fmt_zoom(mag)), ctx);
    }

    /// Open the go-to-location dialog, pre-filled with the current view. When the center is still
    /// sitting on a coordinate expression (entered as one and not yet panned off), show the
    /// EXPRESSION rather than its resolved decimal — so the user sees the exact `1/3` or
    /// `-0.5 + 0.25*cos(pi/4)` they typed, and Go re-preserves it. Falls back to the decimal once
    /// the center has been moved off the point (the expression alone would then be the wrong place).
    fn open_goto(&mut self) {
        let on_expr = self.center_expr.as_ref().filter(|ce| {
            let p = self.viewport.precision;
            fractadyne_core::bf_sub(&self.viewport.center_x, &ce.res_re, p).is_zero()
                && fractadyne_core::bf_sub(&self.viewport.center_y, &ce.res_im, p).is_zero()
        });
        match on_expr {
            Some(ce) => {
                self.goto.x = ce.re.clone();
                self.goto.y = ce.im.clone();
                self.goto.polar = false; // show the composed expression in the x/y fields
            }
            None => {
                self.goto.x = fractadyne_core::to_decimal_string(&self.viewport.center_x);
                self.goto.y = fractadyne_core::to_decimal_string(&self.viewport.center_y);
            }
        }
        self.goto.zoom = fmt_zoom_field(self.viewport.log2_magnification());
        self.goto.msg = None;
        self.goto.open = true;
    }

    /// Apply the go-to-location dialog: parse + validate, then jump (recording history).
    fn apply_goto(&mut self) {
        // Zoom first: it sets the precision the coordinates are parsed at, so an inexact
        // rational like 37/100 carries enough digits to be viewed at the requested depth.
        // Clamp to a sane octave bound so a pasted absurd zoom can't request runaway precision.
        let log2mag = parse_zoom_to_log2(&self.goto.zoom)
            .filter(|l| l.is_finite())
            .map(|l| l.clamp(0.0, 1.0e6));
        let prec = fractadyne_core::precision_for_octaves(log2mag.unwrap_or(0.0) as u64);
        // The real field also accepts a whole complex expression — `(37+16i)/100` fills both
        // coordinates at once. Both fields are rewritten to the resolved decimals so what was
        // applied is visible rather than implied.
        // A whole-complex value (`(37+16i)/100`) fills both coordinates and is rewritten to
        // decimals; the separate-fields branch is the one that can carry a re-derivable expression.
        // The fields are passed UNTRIMMED: the evaluator trims, and its error positions count
        // characters of the text as typed, which is what the user sees in the box.
        let (cx, cy, separate) = match fractadyne_core::parse_complex_expr(&self.goto.x, prec) {
            Ok((re, im)) if !im.is_zero() => {
                self.goto.x = fractadyne_core::to_decimal_string(&re);
                self.goto.y = fractadyne_core::to_decimal_string(&im);
                (Ok(re), Ok(im), false)
            }
            _ => (
                fractadyne_core::parse_real_expr(&self.goto.x, prec),
                fractadyne_core::parse_real_expr(&self.goto.y, prec),
                true,
            ),
        };
        match (cx, cy, log2mag) {
            (Ok(cx), Ok(cy), Some(l)) => {
                self.viewport.set_center_log2mag(cx, cy, l);
                // Preserve a re-derivable coordinate expression so a deeper zoom can recompute the
                // center at the precision it then needs — a fixed decimal is capped at its digits.
                // Captured against the LIVE center (post-set), so it reads as on-point immediately.
                self.center_expr = if separate {
                    CenterExpr::capture(
                        &self.goto.x,
                        &self.goto.y,
                        self.viewport.center_x.clone(),
                        self.viewport.center_y.clone(),
                        self.viewport.precision,
                    )
                } else {
                    None
                };
                self.pointer.zoom_vel = 0.0;
                self.invalidate_refs();
                self.record_nav();
                self.goto.msg = None;
                self.goto.open = false;
            }
            (cx, cy, l) => {
                let zoom = l.is_none().then_some(self.goto.zoom.as_str());
                self.goto.msg = Some(goto_error_message(cx.err().as_ref(), cy.err().as_ref(), zoom));
            }
        }
    }
}

impl FractadyneApp {
    /// Render one fractal panel: navigation (drag-pan, wheel-zoom) + draw. Returns
    /// the panel's response (so the caller can read hover for the dual-view link).
    fn nav_and_draw(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        rect: egui::Rect,
        ppp: f64,
        scroll: f64,
        is_julia: bool,
    ) -> egui::Response {
        let resp = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        let shift = ctx.input(|i| i.modifiers.shift);

        // Zoom box (Shift+drag): rubber-band a rectangle; on release, zoom so it fills the
        // panel. Handled before borrowing `vp` (uses the separate `self.pointer.zoom_box` field).
        if resp.drag_started() && shift {
            if let Some(p) = resp.interact_pointer_pos() {
                self.pointer.zoom_box = Some(ZoomBox { start: p, end: p, is_julia });
            }
        }
        // Click-to-zoom, on whichever panel the click landed in. ⛔This used to exist ONLY in
        // `draw_central`, the single-view path, so in dual view the armed tool did nothing at all —
        // no zoom, not even the magnifier cursor — while its toolbar button and its factor selector
        // sat there looking live (field report 2026-09-17). A control that is offered and does
        // nothing is worse than one that is absent.
        //
        // ⭐The plain click belongs to the armed tool. On the Mandelbrot panel a plain click
        // otherwise pins the Julia parameter, so while this tool is on, pinning moves to
        // Ctrl+click; `draw_dual` owns that half of the rule and the two must agree.
        // ⛔**DEFERRED, because `recenter_and_zoom` reads the viewport's OWN width and height** to
        // work out where the center is, and this runs before `vp.set_size` below. Applying the
        // click here recenters against whatever size the viewport was left at last frame, and the
        // clicked point lands off-center by half the difference — which is most of a panel when
        // the canvas has just changed shape (a dual-split drag, a side panel expanding, coming
        // back from single view). That is the 2026-09-17 report, "clicking at the center of spiral
        // points and the center shifts more than I would expect from my imprecision". The box-zoom
        // below is deferred past `set_size` for exactly this reason; so is this now.
        let mut pending_click_zoom: Option<(f64, f64, bool)> = None;
        if self.click_zoom {
            if resp.hovered() && !resp.dragged() {
                ctx.set_cursor_icon(egui::CursorIcon::ZoomIn);
            }
            // ⭐Shift now ARMS THE RETICLE rather than standing aside. It still reserves the DRAG
            // for box-zoom, and `clicked()` never fires on a drag, so the two do not collide: hold
            // Shift to see where you are pointing, click without moving to take it, or drag to box
            // a region instead.
            let armed = shift && resp.hovered() && !resp.dragged() && self.pointer.zoom_box.is_none();
            // Only THIS panel's anchor is this panel's business: `draw_dual` runs this body once per
            // panel, so an unconditional reset here would have the un-hovered panel clear the
            // anchor the hovered one had just set.
            if !armed && self.reticle_anchor.is_some_and(|(j, _)| j == is_julia) {
                self.reticle_anchor = None;
            }
            // The damped aim point, kept for the click below so that Shift+click takes what the
            // reticle is SHOWING rather than where the cursor happens to be.
            let mut aim_at: Option<egui::Pos2> = None;
            if armed {
                if let Some(p) = resp.hover_pos() {
                    let anchor = match self.reticle_anchor {
                        Some((j, a)) if j == is_julia => a,
                        _ => {
                            self.reticle_anchor = Some((is_julia, p));
                            p
                        }
                    };
                    // Fine aiming: a quarter of the hand's displacement from the anchor, held
                    // inside the panel so the aim can never be somewhere unrenderable.
                    let aim = rect.clamp(anchor + (p - anchor) * RETICLE_AIM_GAIN);
                    aim_at = Some(aim);
                    let l = aim - rect.min;
                    let vp = if is_julia { &self.julia_viewport } else { &self.viewport };
                    let (cx, cy) = vp.pixel_to_complex(l.x as f64 * ppp, l.y as f64 * ppp);
                    let f = self.render_cfg.click_zoom_factor.max(1.01) as f64;
                    self.reticle_want = Some(ReticleAt {
                        cx,
                        cy,
                        log2mag: vp.log2_magnification() + f.log2(),
                        precision: vp.precision,
                        screen: aim,
                        cursor: p,
                    });
                    ctx.request_repaint();
                }
            }
            // A click on a mass's or a mirror's marker selects it instead (stage B8, below).
            if (resp.clicked() || resp.secondary_clicked())
                && self.pointer.zoom_box.is_none()
                && !ctx.input(|i| i.modifiers.command)
                && self.marker_click(&resp, rect, ppp, is_julia).is_none()
            {
                // ⚠The AIM wins when the reticle is up. Taking `interact_pointer_pos` there would
                // zoom to a point a few hundred pixels from the one the magnifier just showed —
                // the aim and the cursor are deliberately no longer the same place.
                if let Some(p) = aim_at.or_else(|| resp.interact_pointer_pos()) {
                    let l = p - rect.min;
                    pending_click_zoom =
                        Some((l.x as f64 * ppp, l.y as f64 * ppp, resp.secondary_clicked()));
                }
            }
        }
        let mut apply_zoom: Option<(f64, f64, f64)> = None; // (box_cx_px, box_cy_px, factor)
        let (zoom_boxing, zoom) = self.zoom_box_step(ctx, &resp, rect, ppp, is_julia);
        if zoom.is_some() {
            apply_zoom = zoom;
        }

        // Ctrl+drag turns the pane instead of panning it (design/view-rotation.md R4).
        let turning = ctx.input(|i| i.modifiers.command) && self.fractal.is_escape_time();
        // A press on a mass's marker drags the mass, not the pane (design/masses.md §4 point 2): asked
        // before `vp` borrows the pane's viewport.
        let mass_drag = !zoom_boxing
            && (self.mass_marker_drag(&resp, rect, ppp, ctx, is_julia)
                || self.element_marker_drag(&resp, rect, ppp, ctx, is_julia));
        // A click on one (no drag) selects it, its rows open in the panel (stage B8).
        if !zoom_boxing {
            self.pick_marker_click(&resp, rect, ppp, ctx, is_julia);
        }
        let vp = if is_julia {
            &mut self.julia_viewport
        } else {
            &mut self.viewport
        };
        let (nw, nh) = (rect.width() as f64 * ppp, rect.height() as f64 * ppp);
        // A canvas size change (window maximize / restore / edge-drag, or a dual-split drag) counts
        // as interacting, so the resize renders coarse and settles to full AA once the size holds —
        // otherwise every resize step re-renders at full 8× AA and the resize stutters.
        let resized = (nw - vp.width_px).abs() > 0.5 || (nh - vp.height_px).abs() > 0.5;
        vp.set_size(nw, nh);
        // Now that the viewport agrees with the panel it is drawn in, the clicked pixel means what
        // the user pointed at. Applied inline rather than through `click_zoom_at_view` because
        // `vp` holds a mutable borrow of a `self` field until well below here, so a `&mut self`
        // method cannot be called yet; `self.pointer` is a disjoint field and is fine. Only
        // `record_nav` has to wait, and it does.
        let mut click_zoom_navigated = false;
        if let Some((px, py, out)) = pending_click_zoom.take() {
            let f = self.render_cfg.click_zoom_factor.max(1.01) as f64;
            // What the user pointed at, read BEFORE the view moves. The line below compares it to
            // where the center ended up, which is the only way to tell a mis-landing from the
            // thing it is far more often: aim error multiplied by the zoom factor. Recentering puts
            // the clicked pixel exactly at the center, so a miss of d pixels becomes d × factor
            // pixels once the scale shrinks — at 50× a 8-pixel miss lands the target 400 px off,
            // a third of a panel, from an aim error the eye cannot even see beforehand. Always on:
            // a click is a rare event, so there is nothing to rate-limit.
            let aim = vp.pixel_to_complex(px, py);
            vp.recenter_and_zoom(px, py, if out { f } else { 1.0 / f });
            let prec = vp.precision;
            let upp_l2 = vp.units_per_pixel.log2();
            let dx = fractadyne_core::sub_f64(&vp.center_x, &aim.0, prec);
            let dy = fractadyne_core::sub_f64(&vp.center_y, &aim.1, prec);
            let dist = (dx * dx + dy * dy).sqrt();
            let err_px = if dist > 0.0 { (dist.log2() - upp_l2).exp2() } else { 0.0 };
            let (w, h) = (vp.width_px, vp.height_px);
            crate::diag::log_line(
                "view",
                &format!(
                    "click-zoom view {}: clicked ({px:.1},{py:.1}) of {w:.0}x{h:.0} px, \
                     factor {}{f:.0}× — the clicked point landed {err_px:.2} px from center \
                     (anything near 0 means the click was exact and what moved is your aim, \
                     magnified {f:.0}×)",
                    is_julia as usize,
                    if out { "1/" } else { "" },
                ),
            );
            self.pointer.zoom_vel = 0.0; // cancel any glide so the jump lands clean
            self.pointer.settle_t[is_julia as usize] = ctx.input(|i| i.time);
            click_zoom_navigated = true;
        }
        if let Some((bcx, bcy, factor)) = apply_zoom {
            let (w, h) = (vp.width_px, vp.height_px);
            vp.pan_pixels(w * 0.5 - bcx, h * 0.5 - bcy); // box center → screen center
            vp.zoom_at(w * 0.5, h * 0.5, factor); // then zoom the box to fill
        }
        // Plain drag pans (unless we're dragging a zoom box); Ctrl+drag turns.
        if !zoom_boxing && !mass_drag && resp.dragged_by(egui::PointerButton::Primary) {
            let d = resp.drag_delta();
            if turning {
                if let Some(t) = resp.interact_pointer_pos().and_then(|p| crate::ui::central::drag_turn_degrees(rect.center(), p, d)) {
                    vp.rotation = fractadyne_core::wrap_rotation(vp.rotation + t);
                }
            } else {
                vp.pan_pixels(d.x as f64 * ppp, d.y as f64 * ppp);
            }
        }
        let hovering = resp.hover_pos().is_some();
        if scroll != 0.0 {
            if let Some(p) = resp.hover_pos() {
                let l = p - rect.min;
                // `scroll` arrives gain-scaled (`draw_dual` → `wheel_points`).
                let f = crate::ui::central::wheel_zoom_factor(scroll);
                vp.zoom_at(l.x as f64 * ppp, l.y as f64 * ppp, f);
            }
        }
        let now = ctx.input(|i| i.time);
        // Dismiss a still-open menu the moment the user starts navigating the view. egui closes
        // menus on a click elsewhere, but wheel-zoom never clicks, and a drag's press can land on
        // the canvas without registering as one — either way the dropdown would hang over the
        // fractal while it pans/zooms underneath. Deliberately excludes `resized` (a window resize
        // isn't the user leaving the menu) but includes a zoom-box drag (pointer engagement).
        // (Inline rather than a `&self` helper: `vp` mutably borrows a self field here, so only
        // disjoint field reads — `menu_bar_id` is one — are allowed, not whole-`self` calls.)
        if resp.dragged()
            || apply_zoom.is_some()
            || (scroll != 0.0 && hovering)
            || (self.pointer.zoom_vel.abs() > 1e-3 && hovering)
        {
            if let Some(id) = self.menu_bar_id {
                // egui keeps the bar's open-menu state in a `BarState` keyed by the bar row's
                // `Ui::id` (recorded in `draw_menu_bar`); storing a default clears it through
                // public API. Guarded so egui memory isn't dirtied when no menu is open.
                if egui::menu::BarState::load(ctx, id).is_some() {
                    egui::menu::BarState::default().store(ctx, id);
                }
            }
        }
        // Drawing a zoom box drags the pointer but does NOT move the view, so it must not
        // count as "active" (that would drop the render back to the coarse moving preview).
        // Only the actual zoom application (apply_zoom) counts.
        let active = resized
            || (resp.dragged() && !zoom_boxing)
            || apply_zoom.is_some()
            || (scroll != 0.0 && hovering)
            || (self.pointer.zoom_vel.abs() > 1e-3 && hovering);
        let view = is_julia as usize;
        if active {
            self.pointer.settle_t[view] = now;
            // Diagnostic (tile trace): WHICH term claims activity in a dual-view pane, as the single
            // view's says (`nav_and_draw`): a phantom one keeps the pane "interacting" for good.
            if crate::diag::trace_on("tile") {
                crate::diag::trace(
                    "tile",
                    format!(
                        "dual active v={view}: resized={resized} ({nw:.2}x{nh:.2}) dragged={} apply_zoom={} \
                         scroll={scroll} hovering={hovering} zoom_vel={:.3e}",
                        resp.dragged() && !zoom_boxing,
                        apply_zoom.is_some(),
                        self.pointer.zoom_vel,
                    ),
                );
            }
        }
        let interacting = now - self.pointer.settle_t[view] < SETTLE_DELAY;
        self.view_guard(ctx, "navigation (wheel, Space glide, drag, click or box zoom)", false);
        let vp = if is_julia { &self.julia_viewport } else { &self.viewport };

        let eff_iter = if self.render_cfg.auto_iter {
            // Full depth-appropriate pixel appetite; freeze safety comes from the reference-length
            // cap (LIVE_REF_CAP via build_params), not the pixel count (see draw_central).
            vp.recommended_max_iter(self.render_cfg.max_iter)
        } else {
            self.render_cfg.max_iter
        };
        let center_bf = [vp.center_x.clone(), vp.center_y.clone()];
        let center = vp.center_f64();
        let span = vp.complex_span_fe();
        let mag = vp.magnification();
        let log2mag = vp.log2_magnification();
        // Progressive settle AA (after the `vp` borrow ends): coarse (1×) while moving, then refine
        // 1×→2×→4×→… up to the chosen level over consecutive frames, so a heavy view never blocks on
        // one full-AA frame.
        let aa_target = if interacting || self.tour_playing() || self.trap_phase_animating() {
            // Scripted playback: no settle AA ramp — see the note in `ui/central.rs`. Its cost is
            // quadratic and, outside the floatexp path, nothing bounds it. A turning trap phase
            // neither: each step waits for its picture to finish (`trap_phase_step`), and at 4x4
            // samples a pixel that took 16 times as long (2026-11-25).
            self.pointer.settle_frame[view] = 0;
            1
        } else {
            let ss = aa_ramp(self.pointer.settle_frame[view], self.render_cfg.aa);
            // Hold the ramp while a tiled settle is mid-grid: advancing ss changes the iterate key,
            // which would restart the grid every few frames and the view would never finish
            // sharpening. The ramp resumes the frame after the grid completes.
            if ss < self.render_cfg.aa && !self.perf.tile_pending[view] {
                self.pointer.settle_frame[view] += 1;
                self.schedule_repaint(ctx); // render the next, sharper AA stage
            }
            ss
        };
        // Progressive on-settle supersampling (deep-zoom despeckle): once the ordinary settle
        // finishes, fold sub-pixel-jittered samples into a running average until it converges (see
        // `drive_accumulation`). `busy` = a settle grid / chunk progression / reference build is
        // still in flight, so the current sample is not yet a complete frame.
        let accum_busy = self.perf.tile_pending[view]
            || self.perf.chunk_pending[view]
            || self.recompute_rx[view].is_some();
        if click_zoom_navigated {
            self.record_nav(); // deferred past the viewport borrow; see the click-zoom block above
            // Snap to the nearest nucleus, if asked. Only the Mandelbrot panel: a Julia view has
            // no minibrot nuclei to solve for, and the solver would be answering a question that
            // does not apply to it.
            if self.click_zoom_snap && !is_julia {
                self.start_snap_solve(ctx);
            }
        }
        self.track_view_jump(view, ctx);
        self.drive_accumulation(ctx, view, interacting, accum_busy, log2mag);
        let res = [
            (rect.width() as f64 * ppp) as u32,
            (rect.height() as f64 * ppp) as u32,
        ];
        let view_id = if is_julia { 1 } else { 0 };
        // Pan reprojection: while dragging, keep the last detailed frame and just translate it
        // with the cursor; re-render (at settled quality) only once the drag stops and the view
        // settles. Without this the coarse moving preview shows no detail at deep zoom, so you
        // can't see what you're panning toward. `pan_px` accumulates the same device-pixel
        // deltas fed to `pan_pixels`, so the slide matches the eventual settled render exactly.
        if resp.drag_started_by(egui::PointerButton::Primary)
            && !zoom_boxing
            && !turning
            && !mass_drag
        {
            self.pointer.pan_px = egui::Vec2::ZERO;
            self.pointer.pan_view = Some(view_id);
        }
        if self.pointer.pan_view == Some(view_id)
            && !zoom_boxing
            && !turning
            && !mass_drag
            && resp.dragged_by(egui::PointerButton::Primary)
        {
            let d = resp.drag_delta();
            self.pointer.pan_px += egui::vec2(d.x * ppp as f32, d.y * ppp as f32);
        }
        // ⭐YIELD THE GPU WHILE A TOUR RENDER OWNS IT (user-reported, 2026-08-16).
        //
        // The "Render tour…" dialog runs the render as a CHILD PROCESS, and nothing used to stop
        // the live view re-iterating behind it — in fact the dialog calls `request_repaint()` every
        // frame to animate its progress readout, so the parent was being woken deliberately to
        // compete with the single heaviest GPU work this app does. Two costs, and the second is the
        // one that matters:
        //
        //  - the render is simply slower, sharing the device with a full-quality live frame;
        //  - the CHILD'S COST MEASUREMENTS ARE POLLUTED. Its frame-cost controller sizes dispatches
        //    from measured GPU time while an uncontrolled second consumer is on the same card, so
        //    it prices frames it never rendered alone. That is the same error as running a gate
        //    beside a compile (design/torture-suite.md §P8), and here it feeds a controller whose
        //    mispricing has already cost two devices.
        //
        // Reuses the existing reproject path rather than inventing a suspend: `Some([0.0, 0.0])`
        // is exactly what a resize does — hold the last completed frame and re-sample it, no
        // iterate dispatch. Checked FIRST so it also wins over pan/zoom interaction.
        // The same holds for farm frames rendered on this machine: a render client mid-frame, or a
        // farm controller measuring its anchors or rendering through its own local client.
        let render_child_busy = self.tour_render.child.is_some()
            || self.zoom_video.child.is_some()
            || self.farm_client.rendering()
            || self.farm_controller.rendering_here();
        let reproject = if render_child_busy {
            Some([0.0, 0.0])
        } else if self.pointer.pan_view == Some(view_id) && interacting {
            self.schedule_repaint(ctx); // keep rendering until the view settles
            Some([
                self.pointer.pan_px.x / res[0].max(1) as f32,
                self.pointer.pan_px.y / res[1].max(1) as f32,
            ])
        } else if resized {
            // Window/panel resize: hold the last frame rather than stretching it to the new aspect
            // ratio. The color pass fit-centers the frozen frame at native scale (center stays
            // centered) and fills any newly revealed border with the average color, until the size
            // settles and it re-iterates. `pan_px` stays at whatever it was (uv offset 0 here).
            self.schedule_repaint(ctx);
            Some([0.0, 0.0])
        } else {
            if self.pointer.pan_view == Some(view_id) {
                self.pointer.pan_view = None; // settled → next frame does a full re-iterate
            }
            None
        };
        // Only the live view may start a tiled settle (the profiling/benchmark callers of
        // `build_params` time single dispatches).
        self.allow_tiled_settle = true;
        let mut params = self.build_params(
            center_bf,
            center,
            span,
            mag,
            log2mag,
            self.fractal,
            is_julia,
            eff_iter,
            interacting,
            aa_target,
            res,
            view_id,
            reproject,
        );
        self.allow_tiled_settle = false;
        // Progressive supersampling: rule on the proposed fold against the frame just built.
        self.accum_confirm(ctx, view, &mut params);
        // A settle grid (or a chunked iteration progression) in progress needs the next frame
        // promptly — each frame renders one tile / one iteration range.
        if self.perf.tile_pending[view_id as usize]
            || self.perf.chunk_pending[view_id as usize]
            || self.palette_moving(view_id as usize)
        {
            self.schedule_repaint(ctx);
        }
        // What a `--uitest` value picture's exports are made on, for the set's pane as the single view
        // notes it (ui/central.rs): without it every value picture of the dual view was lost.
        if view_id == 0 {
            self.uitest_note_drawn(&params);
        }
        add_mandelbrot(ui.painter(), rect, params);
        // The mirrors and lenses, then the masses' markers, over the pane's picture (design/masses.md
        // §4 point 2, design/optics.md step 6).
        self.draw_element_markers(&ui.painter_at(rect), rect, ppp, resp.hover_pos(), is_julia);
        self.draw_mass_markers(&ui.painter_at(rect), rect, ppp, resp.hover_pos(), is_julia);
        resp
    }

    /// Screen position (points) of a complex coordinate in the Mandelbrot viewport,
    /// within the given panel rect. Inverse of `complex_at_pixel_f64`.
    fn complex_screen_pos(&self, c: (f64, f64), rect: egui::Rect, ppp: f64) -> egui::Pos2 {
        let (px, py) = self.viewport.pixel_of_f64(c);
        egui::pos2(
            rect.min.x + (px / ppp) as f32,
            rect.min.y + (py / ppp) as f32,
        )
    }
}

// ================================================================================================
// impl FractadyneApp - Feature solve (minibrot / Misiurewicz) + location exchange (.fdn/.kfr, issue reports)
// ================================================================================================

impl FractadyneApp {

    /// `M` / Navigate ▸ nearest minibrot: solve for the nucleus near the view center, then jump to
    /// it at its own scale. Shares [`poll_feature_solve`]'s apply half with the Go-to dialog.
    ///
    /// ⭐**Off the UI thread, and it always says something.** Both halves of that sentence are
    /// fixes for the 2026-09-17 verification pass, which reported "M causes it to spin, but no
    /// apparent effect and no error message":
    ///
    /// - It used to run [`fractadyne_core::find_nucleus`] **synchronously, right here**, which at
    ///   depth is the multi-second-to-minutes freeze that [`FeatureSolve`] exists to avoid. That
    ///   was the "spin".
    /// - The key was gated on `!self.dual`, so in the DUAL view the press was swallowed whole: no
    ///   jump, no toast, no log line — nothing to distinguish "declined" from "dead". ⛔**A feature
    ///   that can decline must say that it declined**, and it must leave a trace in the log, or the
    ///   next report about it has no evidence to work from (this one arrived with none).
    fn find_minibrot(&mut self, ctx: &egui::Context) {
        let formula = self.fractal.formula_id();
        if !self.caps_now().nucleus_finder {
            // With masses the family has a finder, but the plain set's minibrots are not these.
            let why = if self.fractal.caps().nucleus_finder {
                tr!(masses_no_solver)
            } else {
                tr!(app_feature_needs_holomorphic)
            };
            self.set_toast(why, ctx);
            return;
        }
        if self.julia_mode {
            self.set_toast(tr!(app_feature_not_in_julia), ctx);
            return;
        }
        if self.feature_solve.is_some() {
            self.set_toast(tr!(app_feature_busy), ctx);
            return;
        }
        let mag_l2 = self.viewport.log2_magnification();
        let center = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let max_period =
            self.viewport.recommended_max_iter(self.render_cfg.max_iter).clamp(1_000, 100_000);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(FeatureOutcome::Nucleus(fractadyne_core::find_nucleus(
                &center, mag_l2, formula, max_period,
            )));
        });
        self.feature_solve = Some(FeatureSolve {
            rx,
            started: Instant::now(),
            // No depth was asked for: the destination is the minibrot's OWN scale, which only the
            // reply knows (`newton_raphson_target` sizes the atom once its center is in hand).
            zoom_to: None,
            depth_capped: None,
            formula,
            from_dialog: false,
        });
        crate::diag::log_line(
            "view",
            &format!("minibrot: searching from 2^{mag_l2:.4}, max period {max_period}"),
        );
        self.set_toast(tr!(app_feature_searching), ctx);
        self.schedule_repaint(ctx);
    }

    /// Size up a located minibrot and refine its center to the precision that depth demands.
    ///
    /// Two passes, because the two quantities define each other: the size estimate needs an
    /// accurate center, and how accurate the center must be is set by the depth the size implies.
    /// The first pass sizes the atom from the (shallow) center Newton just produced, which is
    /// plenty to pick the destination depth; the second re-solves the center at that depth's
    /// precision and re-sizes from it. Returns the refined center and the framing depth (`None`
    /// when the family has no size estimate).
    fn newton_raphson_target(
        &self,
        cx0: fractadyne_core::BigFloat,
        cy0: fractadyne_core::BigFloat,
        period: u32,
        formula: u32,
    ) -> (fractadyne_core::BigFloat, fractadyne_core::BigFloat, Option<f64>) {
        // Ceiling on `period × precision-bits` for the synchronous deep refine. The refine runs a
        // few Newton steps of `period` bignum iterations each ON THE UI THREAD; past this budget
        // (roughly a second of blocking on a fast core) the jump is declined in favor of a plain
        // center snap, rather than freezing the window for a period-100k atom at thousands of
        // bits. (The right long-term fix is an off-thread refine with a spinner — TODO'd.)
        const NR_REFINE_MAX_BIT_ITERS: u64 = 400_000_000;
        let mut cx = cx0;
        let mut cy = cy0;
        let mut prec = self.viewport.precision;
        let mut target = None;
        for _ in 0..2 {
            let Some(atom) = fractadyne_core::nucleus_size(&cx, &cy, period, formula, prec) else {
                break;
            };
            let t = Self::atom_frame_log2mag(atom.log2_size);
            if !t.is_finite() || t <= 0.0 {
                break;
            }
            // Guard bits above the destination depth so the center is exact *within* the frame.
            let need = fractadyne_core::precision_for_octaves(t as u64) + 64;
            if need <= prec {
                target = Some(t); // already precise enough for this depth — jump is safe
                break;
            }
            if (period as u64).saturating_mul(need as u64) > NR_REFINE_MAX_BIT_ITERS {
                break; // refine too costly for a synchronous call — recenter only, keep the depth
            }
            prec = need;
            let Some((rx, ry)) = fractadyne_core::refine_nucleus(&cx, &cy, period, formula, prec)
            else {
                break; // no refined center → no jump: an unrefined center at the atom's own
                       // scale would land the view on empty space
            };
            cx = rx;
            cy = ry;
            target = Some(t); // center now refined for this depth — jump is safe
        }
        (cx, cy, target)
    }

    /// Newton-solve a parameterized feature near the current view center and snap onto its exact
    /// center (arbitrary precision): a Misiurewicz `(k,p)` branch/spiral center, or the nearest
    /// minibrot nucleus. Seeded from where you're looking, so it finds the feature you're near.
    /// Mandelbrot only. Driven by the Go-to dialog's feature finder.
    /// Start a feature solve, OFF THE UI THREAD, and show a spinner until it lands.
    ///
    /// ⭐These solves are arbitrary-precision Newton iterations whose cost grows with depth. At
    /// 2.63e58899× (195,724 bits) the in-line version froze the window long enough for Windows to
    /// paint "(Not Responding)" on the title bar — and a frozen window cannot even show that it is
    /// working. The worker runs the pure core calls; everything needing `&self` waits for
    /// [`poll_feature_solve`](Self::poll_feature_solve).
    fn goto_feature(&mut self, ctx: &egui::Context) {
        if !self.caps_now().feature_solvers {
            // With masses: the plain set's features are not this picture's (`caps_now`).
            let why = if self.fractal.caps().feature_solvers {
                tr!(masses_no_solver)
            } else {
                tr!(app_feature_mandelbrot_only)
            };
            self.goto.msg = Some(why);
            return;
        }
        if self.feature_solve.is_some() {
            return; // one at a time; the button is disabled while it runs
        }
        let cur_l2 = self.viewport.log2_magnification();
        let center = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let target_l2 = parse_zoom_to_log2(&self.goto.zoom).filter(|t| t.is_finite() && *t > cur_l2);

        let (tx, rx) = std::sync::mpsc::channel();
        let mut depth_capped = None;
        let mut zoom_to = target_l2;

        match self.goto.feat_kind {
            FeatureKind::Minibrot => {
                let max_period = self
                    .viewport
                    .recommended_max_iter(self.render_cfg.max_iter)
                    .clamp(1_000, 100_000);
                std::thread::spawn(move || {
                    let _ = tx.send(FeatureOutcome::Nucleus(fractadyne_core::find_nucleus(
                        &center, cur_l2, 0, max_period,
                    )));
                });
            }
            FeatureKind::Misiurewicz => {
                let k = self.goto.feat_k.trim().parse::<u32>().ok().filter(|&v| v > 0);
                let p = self.goto.feat_p.trim().parse::<u32>().ok().filter(|&v| v > 0);
                let pair = match (k, p) {
                    (Some(k), Some(p)) => Some((k, p)),
                    _ => None, // blank fields mean DETECT them, on the worker
                };
                // The detector's own `DETECT_STEP_BUDGET` bounds the critical-orbit walk (and the
                // orbit's escape usually stops it sooner), so this no longer needs the old flat
                // 20k ceiling — which capped the walk ~22× short of the preperiod (~438,732) that
                // organizes a 1e4001 view, the reported "no point found" failure. Pass the full
                // zoom-appropriate ask and let the cost budget bound it.
                let iters = self
                    .viewport
                    .recommended_max_iter(self.render_cfg.max_iter)
                    .clamp(256, 2_000_000);
                let precision = self.viewport.precision;
                // Detect at the VIEW'S scale — see `detect_misiurewicz_at_scale`. A log, because
                // the linear span underflows f64 to zero past ~1e308×.
                let span_log2 =
                    self.viewport.units_per_pixel.log2() + self.viewport.width_px.log2();
                // ⭐The solve now works in LOG magnification, so the depth asked for is the depth
                // solved at — the old `f64` magnification stopped at 2^1020 ≈ 1e307 and returned a
                // center good to ~307 digits for a view needing tens of thousands, which rendered
                // as a single flat color. What remains is a sanity bound, not an arithmetic one:
                // precision grows with the ask, and an accidental 1e1000000× would spend hours in
                // bignum for a view nothing can render.
                let solve_l2 = match target_l2 {
                    Some(t) => {
                        if t > MAX_SOLVE_OCTAVES {
                            depth_capped = Some(t);
                            zoom_to = Some(MAX_SOLVE_OCTAVES);
                        }
                        t.min(MAX_SOLVE_OCTAVES)
                    }
                    None => cur_l2,
                };
                std::thread::spawn(move || {
                    let found = match pair {
                        Some(kp) => Some(kp),
                        None => fractadyne_core::detect_misiurewicz_at_scale(
                            &center[0],
                            &center[1],
                            0,
                            iters,
                            1_024,
                            precision,
                            Some(span_log2),
                        ),
                    };
                    let msg = match found {
                        Some((k, p)) => FeatureOutcome::Misiurewicz {
                            k,
                            p,
                            detected: pair.is_none(),
                            outcome: fractadyne_core::find_misiurewicz(
                                &center,
                                k,
                                p,
                                // Solve for the depth ASKED FOR, but judge "is this the feature
                                // on screen?" against the view the seed came from. They are the
                                // same number only when you are not asking to go deeper.
                                fractadyne_core::SolveScale {
                                    log2_seed: cur_l2,
                                    log2_target: solve_l2,
                                },
                                0,
                            ),
                        },
                        None => FeatureOutcome::NoPairDetected,
                    };
                    let _ = tx.send(msg);
                });
            }
        }
        self.feature_solve = Some(FeatureSolve {
            rx,
            started: Instant::now(),
            zoom_to,
            depth_capped,
            formula: 0, // the dialog is Mandelbrot-only (checked above)
            from_dialog: true,
        });
        self.goto.msg = None;
        self.schedule_repaint(ctx);
    }

    /// Render the precision reticle if the draw phase asked for one, reusing the last image while
    /// the cursor and the view hold still.
    ///
    /// ⭐Borrows the LIVE reference orbit rather than building a fresh one. The reticle sits a few
    /// octaves below a point already on screen, so the resident reference covers it — the same
    /// reasoning the autopilot's steering probe runs on, and the reason this can follow a cursor
    /// at 1e29× at all. Building a reference here instead would be seconds per cursor move.
    fn update_reticle(
        &mut self,
        ctx: &egui::Context,
        gpu: &Option<(eframe::wgpu::Device, eframe::wgpu::Queue)>,
    ) {
        let Some(at) = self.reticle_want.take() else {
            self.reticle_tex = None;
            self.reticle_key = None;
            return;
        };
        let Some((dev, q)) = gpu else { return };
        // Key on the aim point plus the view and the factor, so a resting cursor re-renders nothing.
        //
        // ⭐⭐**The quantum has to be a quantum of the MAGNIFIED image, not of the screen.** Rounding
        // the aim to a whole screen point looks harmless and is not: the reticle renders at the
        // view's magnification TIMES the click factor, so at 100× one point of aim is a hundred
        // points of content, and the preview only refreshed once per 100-point lurch. With the aim
        // now damped to a quarter of the hand's motion (`RETICLE_AIM_GAIN`) that was one refresh per
        // ~6 px of hand movement, reported as "a bit jumpy, hard to get on the exact location" —
        // the aim was smooth all along and its PICTURE was not. Dividing the quantum by the factor
        // makes one step of the key one pixel of what the user is actually looking at.
        // (`quantum`, not `q` — `q` is the GPU queue in this scope.)
        let f = self.render_cfg.click_zoom_factor.max(1.01);
        let quantum = (ctx.pixels_per_point() * f) as f64;
        let key = (
            (at.screen.x as f64 * quantum).round() as i64,
            (at.screen.y as f64 * quantum).round() as i64,
            self.snap_view_sig(),
            self.render_cfg.click_zoom_factor.to_bits(),
        );
        if self.reticle_key == Some(key) && self.reticle_tex.is_some() {
            return;
        }
        let mut vp = Viewport::new(RETICLE_PX as f64, RETICLE_PX as f64);
        vp.precision = at.precision;
        vp.center_x = at.cx.clone();
        vp.center_y = at.cy.clone();
        vp.set_center_log2mag(at.cx, at.cy, at.log2mag);
        // The preview shows what the click will: the view's own turn.
        vp.rotation = self.viewport.rotation;
        let mut req = self.autopilot_probe_request(&vp, false);
        req.width = RETICLE_PX;
        req.height = RETICLE_PX;
        req.ss = 1;
        let progress = std::sync::atomic::AtomicU32::new(0);
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let Ok(res) = fractadyne_gpu::render_export(dev, q, &req, &progress, &cancel) else {
            return;
        };
        // Linear RGBA f32 → sRGB u8, and ALPHA ZERO OUTSIDE THE CIRCLE. Doing the mask here rather
        // than at paint time is what makes the reticle actually round: egui clips to rectangles,
        // so a circular hole has to come from the image itself.
        let (w, h) = (res.width as usize, res.height as usize);
        let (cx, cy) = (w as f32 * 0.5 - 0.5, h as f32 * 0.5 - 0.5);
        let r = (w.min(h) as f32) * 0.5 - 1.0;
        let mut px = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let mark = reticle_mark(x as f32 - cx, y as f32 - cy, r);
                let mut rgb = [0u8; 3];
                for (k, out) in rgb.iter_mut().enumerate() {
                    let c = res.pixels[i * 4 + k].clamp(0.0, 1.0);
                    *out = (c.powf(1.0 / 2.2) * 255.0 + 0.5) as u8;
                }
                // ⭐**The crosshair is stamped INTO the image, keyed to the pixel it covers.** It
                // used to be four thin accent strokes painted over the top, which is invisible
                // whenever the fractal happens to be the same color as the accent — reported at
                // the 2026-09-17 pass as "add cross hairs" on a reticle that already had them.
                // A mark that must read on ARBITRARY content cannot carry a fixed color, and a
                // drop shadow only moves the problem to dark content. So each mark pixel picks
                // black or white from what is UNDER it, and the mark's outline takes the other —
                // maximum contrast everywhere, including the mid-gray where a true photographic
                // negative washes out (128 inverts to 127).
                if mark != ReticleMark::None {
                    let luma = 0.2126 * rgb[0] as f32 + 0.7152 * rgb[1] as f32 + 0.0722 * rgb[2] as f32;
                    let dark_on_light = luma > 140.0;
                    let ink = if (mark == ReticleMark::Core) == dark_on_light { 16u8 } else { 239u8 };
                    rgb = [ink; 3];
                }
                px.extend_from_slice(&rgb);
                // One pixel of feather so the rim is not a staircase.
                let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                px.push((((r - d).clamp(0.0, 1.0)) * 255.0 + 0.5) as u8);
            }
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
        self.reticle_tex = Some(ctx.load_texture("fractadyne.reticle", img, egui::TextureOptions::LINEAR));
        self.reticle_key = Some(key);
    }

    /// A stable identity for the Mandelbrot view, cheap enough to take on every click: magnification
    /// plus the f64 center. Only used to notice that the user has moved since a snap solve started,
    /// where an f64 center is plenty — a move small enough for f64 to miss is a move the snap would
    /// have made anyway.
    fn snap_view_sig(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.viewport.log2_magnification().to_bits().hash(&mut h);
        let (cx, cy) = self.viewport.center_f64();
        cx.to_bits().hash(&mut h);
        cy.to_bits().hash(&mut h);
        let rot = fractadyne_core::rotation_bits(self.viewport.rotation);
        if rot != 0 {
            rot.hash(&mut h);
        }
        h.finish()
    }

    /// Start the nucleus solve behind "snap to nearest center", seeded at the view the click just
    /// landed on. Never blocks; a solve already running wins (one at a time).
    fn start_snap_solve(&mut self, ctx: &egui::Context) {
        if self.snap_solve.is_some() || !self.caps_now().feature_solvers || self.julia_mode {
            return; // Mandelbrot-only, like every other nucleus solve in the app, and not with masses
        }
        let center = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let l2 = self.viewport.log2_magnification();
        let max_period =
            self.viewport.recommended_max_iter(self.render_cfg.max_iter).clamp(1_000, 100_000);
        let at_sig = self.snap_view_sig();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(fractadyne_core::find_nucleus(&center, l2, 0, max_period));
        });
        self.snap_solve = Some(SnapSolve { rx, at_sig, started: Instant::now() });
        self.schedule_repaint(ctx);
    }

    /// Collect a finished snap solve and settle the view onto the nucleus. Called once per frame.
    ///
    /// ⭐The zoom is NOT changed — the click already chose the depth, and the snap only decides
    /// where the center sits. Re-aiming and re-zooming at once would make a click unpredictable in
    /// two ways instead of one.
    fn poll_snap_solve(&mut self, ctx: &egui::Context) {
        let Some(solve) = &self.snap_solve else { return };
        self.schedule_repaint(ctx); // keep frames coming while it runs
        let Ok(outcome) = solve.rx.try_recv() else { return };
        let solve = self.snap_solve.take().expect("checked above");
        let ms = solve.started.elapsed().as_secs_f64() * 1000.0;
        if self.snap_view_sig() != solve.at_sig {
            crate::diag::log_line("view", &format!("snap: dropped after {ms:.0} ms — the view moved"));
            return;
        }
        let Some(n) = outcome else {
            crate::diag::log_line("view", &format!("snap: no nucleus found ({ms:.0} ms)"));
            return;
        };
        let moved_px = {
            let p = self.viewport.precision;
            let dx = fractadyne_core::sub_f64(&n.cx, &self.viewport.center_x, p);
            let dy = fractadyne_core::sub_f64(&n.cy, &self.viewport.center_y, p);
            let d = (dx * dx + dy * dy).sqrt();
            if d > 0.0 { (d.log2() - self.viewport.units_per_pixel.log2()).exp2() } else { 0.0 }
        };
        self.viewport.center_x = n.cx;
        self.viewport.center_y = n.cy;
        self.pointer.settle_t[0] = ctx.input(|i| i.time);
        // ⛔**A snap is a NAVIGATION JUMP and has to finish like one.** This path used to assign the
        // center and call `record_nav` alone — the only view-moving code in the app that skipped
        // `finish_nav_jump`, and so the only one that left the RESIDENT REFERENCE ORBIT describing
        // the point the view just left. That is not a cosmetic omission: the snap moves the center
        // by the aim error TIMES the click factor (measured: 331–1470 px at 100×, i.e. up to a full
        // panel), which is far past the `drift > 1.5` staleness trigger, so the renderer stopped
        // painting the new location and instead froze and PANNED the last good frame — the old view
        // sliding under the new coordinates. Reported at the 2026-09-17 pass as "snap works, but the
        // center is still offset in the zoomed view", and `too_stale`'s own comment names the other
        // face of it ("rendering with it is dark/glitchy — the screen goes black while zooming").
        self.finish_nav_jump();
        crate::diag::log_line(
            "view",
            &format!(
                "snap: period-{} nucleus, center moved {moved_px:.0} px ({ms:.0} ms)",
                n.period
            ),
        );
    }

    /// Collect a finished feature solve and act on it. Called once per frame from `update`.
    fn poll_feature_solve(&mut self, ctx: &egui::Context) {
        let Some(solve) = &self.feature_solve else { return };
        // Closing the dialog ABANDONS the search. Without this, a solve started and then dismissed
        // would land minutes later and jump the view out from under whatever the user had moved on
        // to — the dialog only closes itself AFTER a result is applied, so an open dialog is the
        // signal that someone is still waiting for one.
        //
        // ⛔**Only for a solve the dialog started.** `M` starts one with no dialog at all, so this
        // test was true on the very first poll and threw the answer away before anything could look
        // at it — the 2026-09-17 "M does nothing, no message" report. A guard that reads someone
        // else's state must first ask whether that state is about it.
        if solve.from_dialog && !self.goto.open {
            self.feature_solve = None;
            return;
        }
        // Keep repainting while it runs, or the spinner would freeze on an idle window — the very
        // impression this change exists to remove.
        self.schedule_repaint(ctx);
        let Ok(outcome) = solve.rx.try_recv() else { return };
        let solve = self.feature_solve.take().expect("checked above");
        let cur_l2 = self.viewport.log2_magnification();
        let mut zoom_to = solve.zoom_to;
        let mut misi_miss = None;
        // Set for the minibrot (nucleus) outcome only, and surfaced ambiently after the jump. The
        // Misiurewicz outcome also carries a "period", but that is the cycle period behind its
        // multiplier, a different quantity from a minibrot's — so the status-bar readout stays
        // minibrot-only rather than showing two unlike numbers under one label.
        let mut minibrot_period: Option<u32> = None;

        // Which KIND of answer came back, taken from the outcome itself rather than from
        // `self.goto.feat_kind`: a keyless `M` solve can finish while the dialog's radio sits on
        // Misiurewicz, and reading the dialog there would report the wrong failure.
        let mut outcome_kind = FeatureKind::Minibrot;

        // `label` names the feature in the log (English); `shown` names it to the user.
        let (found, label, shown) = match outcome {
            FeatureOutcome::Nucleus(Some(n)) => {
                let period = n.period;
                minibrot_period = Some(period);
                // ⚠The formula the search RAN with, not whatever is selected now. `M` accepts the
                // Multibrot families, and the old hardcoded 0 would have sized a Multibrot atom
                // with the quadratic estimate if the two ever disagreed.
                let (cx, cy, t) = self.newton_raphson_target(n.cx, n.cy, period, solve.formula);
                zoom_to = t.filter(|t| *t > cur_l2);
                (
                    Some((cx, cy)),
                    format!("period-{period} minibrot"),
                    tr!(app_feature_minibrot, period = period.to_string()),
                )
            }
            FeatureOutcome::Nucleus(None) => (None, String::new(), String::new()),
            FeatureOutcome::NoPairDetected => {
                // Deliberately hedged: the detector searches the critical orbit within a cost
                // budget, so `None` means EITHER the center is not near pre-periodic structure OR
                // the organizing point is deeper than the walk reached here — not necessarily
                // that the view is mis-centered (the old text wrongly blamed centering, which
                // misled a user already sitting exactly on a deep spiral).
                self.goto.msg = Some(tr!(app_feature_no_pair));
                return;
            }
            FeatureOutcome::Misiurewicz { k, p, detected, outcome } => {
                outcome_kind = FeatureKind::Misiurewicz;
                if detected {
                    // Show what was found: a silent auto-detect leaves no way to tell a good fit
                    // from a guess. (The "Auto" button beside the boxes clears them again.)
                    self.goto.feat_k = k.to_string();
                    self.goto.feat_p = p.to_string();
                }
                match outcome {
                    Ok(m) => {
                        // The multiplier λ of the cycle the point lands on: |λ| is the ZOOM
                        // PERIOD (the view repeats every log₂|λ| octaves) and arg λ the twist
                        // per repeat. The numbers that say what diving here will look like.
                        let lam = fractadyne_core::misiurewicz_multiplier(
                            &m.cx,
                            &m.cy,
                            m.preperiod,
                            m.period,
                            0,
                            self.viewport.precision,
                        );
                        let (label, shown) = match lam {
                            Some(l) => (
                                format!(
                                    "Misiurewicz ({},{}) — repeats every {:.2} octaves, twist {:.1}°",
                                    m.preperiod,
                                    m.period,
                                    l.log2_abs,
                                    l.arg.to_degrees()
                                ),
                                tr!(
                                    app_feature_misiurewicz_lambda,
                                    preperiod = m.preperiod.to_string(),
                                    period = m.period.to_string(),
                                    octaves = crate::i18n::decimal(l.log2_abs, 2),
                                    twist = crate::i18n::decimal(l.arg.to_degrees(), 1)
                                ),
                            ),
                            None => (
                                format!("Misiurewicz ({},{})", m.preperiod, m.period),
                                tr!(
                                    app_feature_misiurewicz,
                                    preperiod = m.preperiod.to_string(),
                                    period = m.period.to_string()
                                ),
                            ),
                        };
                        (Some((m.cx, m.cy)), label, shown)
                    }
                    Err(why) => {
                        misi_miss = Some(why);
                        (
                            None,
                            format!("Misiurewicz ({k},{p})"),
                            tr!(app_feature_misiurewicz, preperiod = k.to_string(), period = p.to_string()),
                        )
                    }
                }
            }
        };
        match found {
            Some((cx, cy)) => {
                let l2 = zoom_to.unwrap_or(cur_l2);
                self.viewport.set_center_log2mag(cx, cy, l2);
                self.finish_nav_jump();
                if let Some(p) = minibrot_period {
                    self.feature_period = Some((p, self.view_key()));
                }
                if solve.from_dialog {
                    self.goto.open = false; // a keyless solve must not close a dialog it never used
                }
                let took = solve.started.elapsed().as_secs_f64();
                crate::diag::log_line(
                    "view",
                    &format!("feature: landed on {label} at 2^{l2:.4} ({took:.2} s)"),
                );
                // The flat-frame trap, said out loud at the moment it is entered: a fixed
                // iteration count far below the destination depth's resolving line renders
                // every pixel unescaped — a long wait for a solid-color frame, with the
                // coordinate perfectly correct underneath.
                let iter_note = zoom_to
                    .and_then(|t| {
                        deep_jump_iter_shortfall(
                            t,
                            self.render_cfg.max_iter,
                            self.render_cfg.auto_iter,
                        )
                    })
                    .map(|(have, typical)| {
                        format!(" {}", tr!(app_feature_iter_note, have = have, typical = typical))
                    })
                    .unwrap_or_default();
                self.set_toast(
                    match (solve.depth_capped, zoom_to) {
                        // Landing short of what was asked, and saying so: the alternative is a
                        // center that is wrong by tens of thousands of digits and a flat frame.
                        (Some(asked), _) => format!(
                            "{}{iter_note}",
                            tr!(
                                app_feature_zoomed_capped,
                                feature = shown.as_str(),
                                zoom = fmt_zoom_field(l2),
                                octaves = MAX_SOLVE_OCTAVES as u64,
                                asked = fmt_zoom_field(asked)
                            )
                        ),
                        (None, Some(t)) => format!(
                            "{}{iter_note}",
                            tr!(
                                app_feature_zoomed,
                                feature = shown.as_str(),
                                zoom = fmt_zoom_field(t),
                                seconds = crate::i18n::decimal(took, 1)
                            )
                        ),
                        (None, None) => tr!(
                            app_feature_snapped,
                            feature = shown.as_str(),
                            seconds = crate::i18n::decimal(took, 1)
                        ),
                    },
                    ctx,
                );
            }
            None => {
                // ⚠Worded for the user, so the log line below carries it in the language in use.
                let why = match outcome_kind {
                    FeatureKind::Minibrot => tr!(app_feature_no_minibrot),
                    FeatureKind::Misiurewicz => match misi_miss {
                        // The one worth spelling out: a REAL point was found, just not here. The
                        // distance is the actionable part — it says how far out to zoom.
                        Some(fractadyne_core::MisiurewiczMiss::TooFar { log2_view_widths }) => {
                            // ⚠**The distance decides which story is true**, and saying the wrong
                            // one is worse than saying nothing. A point 2^187 view-widths out is a
                            // different, far coarser feature and the answer is to zoom out. A
                            // point 23 view-widths out is the SAME neighborhood, just off-screen,
                            // and telling that user their feature is "far COARSER" sent them
                            // hunting in the wrong direction (user, 2026-08-31).
                            let widths = fmt_log2_count(log2_view_widths);
                            let octaves = log2_view_widths.max(0.0).ceil();
                            if log2_view_widths < 12.0 {
                                tr!(
                                    app_feature_just_outside,
                                    feature = shown.as_str(),
                                    widths = widths,
                                    octaves = octaves
                                )
                            } else {
                                tr!(
                                    app_feature_far,
                                    feature = shown.as_str(),
                                    widths = widths,
                                    octaves = octaves
                                )
                            }
                        }
                        Some(fractadyne_core::MisiurewiczMiss::NotPreperiodic { residual }) => tr!(
                            app_feature_not_preperiodic,
                            feature = shown.as_str(),
                            residual = format!("{residual:.1e}")
                        ),
                        Some(fractadyne_core::MisiurewiczMiss::NotConverged)
                        | Some(fractadyne_core::MisiurewiczMiss::Cancelled)
                        | None => {
                            tr!(app_feature_not_converged, feature = shown.as_str())
                        }
                        Some(fractadyne_core::MisiurewiczMiss::BadRequest) => {
                            tr!(app_feature_bad_request)
                        }
                    },
                };
                crate::diag::log_line("view", &format!("feature: no result — {why}"));
                // ⛔**A failure has to reach whoever asked.** The dialog has a message line; a key
                // press has only the toast, and writing into `goto.msg` for a dialog nobody opened
                // is how "M does nothing, no error message" happened.
                if solve.from_dialog {
                    self.goto.msg = Some(why);
                } else {
                    self.set_toast(why, ctx);
                }
            }
        }
    }
}

impl FractadyneApp {
    /// Load a Kalles Fraktaler `.kfr` location file and jump to it. Defensive: bounds the
    /// file size and delegates to the hardened `parse_kfr`. (KF's zoom and ours are both
    /// linear magnification from the home view — close enough that the location lands at
    /// essentially the right place and scale.)
    fn load_kfr_file(&mut self, path: &std::path::Path) -> Result<String, crate::error::AppError> {
        let d = read_location_file(path)?;
        // A failure also says how the file was read: an encoding or line endings nobody expected
        // are the usual reason a `.kfr` that looks fine in an editor does not parse.
        self.load_kfr_text(&d.text).map_err(|e| {
            let mut m = e.to_string();
            for line in crate::txt_location::read_as_lines(&d.info) {
                m.push(' ');
                m.push_str(&line);
            }
            crate::error::AppError::Parse(m)
        })
    }

    /// [`Self::load_kfr_file`] on text already read (a `.kfr`, or a `.txt` that holds one).
    pub(crate) fn load_kfr_text(&mut self, text: &str) -> Result<String, crate::error::AppError> {
        use crate::error::AppError;
        let v = fractadyne_core::parse_kfr(text)
            // Why not, in the user's language: the lines missing, or the value that does not read.
            .ok_or_else(|| AppError::Parse(crate::txt_location::kfr_line(&crate::txt_location::findings(text).kfr)))?;
        // The file's DEPTH, not the f64 that saturates at 1e300 (review finding 5), held to the
        // deepest a view file may open.
        let l2 = v.zoom_log2.clamp(0.0, crate::export::MAX_LOAD_OCTAVES);
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        // ⛔The count the file asks for, up to the app's own ceiling — as the Imagina importer does.
        // This clamped to 50,000 (the slider's limit when the importer was written), so a deep
        // location asking 800,000 rendered every pixel at the cap: the corpus's 1.2e148 .kfr came
        // out near-black, and the release check comparing two builds on it compared two black
        // images. Self-test row "an imported location keeps its iteration count".
        if let Some(it) = v.iterations {
            self.render_cfg.max_iter = it.clamp(64, MAX_ITER_LIMIT);
            self.render_cfg.auto_iter = false;
        }
        self.viewport.set_center_log2mag(v.cx, v.cy, l2);
        self.viewport.precision = fractadyne_core::precision_for_octaves(l2.ceil() as u64);
        // The file's rotation, 0 without one (a location file never keeps the turn on screen).
        self.viewport.rotation = v.rotate_deg;
        self.center_expr = None; // imported foreign file — a fixed decimal center, no expression
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
        self.record_nav();
        Ok(format!("Imported .kfr location @ {}×", fmt_zoom_log2(l2)))
    }

    /// Load an **Imagina TEXT location** (`--import-imagina`). Mirrors `load_kfr_file`.
    ///
    /// The BINARY `.im` form is refused by its magic rather than parsed: its payload needs `HRReal`'s
    /// layout and GMP `mpf` raw streams, which are not documented in the source available to read, and
    /// a guessed binary parser is worse than none — it imports a plausible wrong location silently.
    /// Telling the user to re-save as text is the honest outcome.
    fn load_imagina_file(&mut self, path: &std::path::Path) -> Result<String, crate::error::AppError> {
        use crate::error::AppError;
        let meta = std::fs::metadata(path)?;
        if meta.len() > 4_000_000 {
            return Err(AppError::Message("file too large (not an Imagina location?)".into()));
        }
        let bytes = std::fs::read(path)?;
        if bytes.starts_with(&fractadyne_core::IMAGINA_BINARY_MAGIC) {
            return Err(AppError::Message(
                "this is a BINARY Imagina .im file, which is not supported — re-save it from Imagina as a text location (File type: Imagina text) and import that"
                    .into(),
            ));
        }
        let text = String::from_utf8_lossy(&bytes);
        let v = fractadyne_core::parse_imagina_text(&text).ok_or_else(|| {
            AppError::Parse("not a valid Imagina text location (need Location Size / Re / Im)".into())
        })?;
        // The file's depth (review finding 5), as the `.kfr` importer takes it.
        let l2 = v.zoom_log2.clamp(0.0, crate::export::MAX_LOAD_OCTAVES);
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        if let Some(it) = v.iterations {
            self.render_cfg.max_iter = it.clamp(64, MAX_ITER_LIMIT);
            self.render_cfg.auto_iter = false;
        }
        self.viewport.set_center_log2mag(v.cx, v.cy, l2);
        self.viewport.precision = fractadyne_core::precision_for_octaves(l2.ceil() as u64);
        self.viewport.rotation = v.rotate_deg; // (an Imagina text location carries none: 0)
        self.center_expr = None; // imported foreign file — a fixed decimal center, no expression
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
        self.record_nav();
        Ok(format!("Imported Imagina location @ {}×", fmt_zoom_log2(l2)))
    }

    /// File-dialog import of a Kalles Fraktaler `.kfr` location.
    fn import_kfr(&mut self, ctx: &egui::Context) {
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_kfr), &["kfr", "txt"])
            .set_directory(self.dialog_dir_default())
            .pick_file())
        else {
            return;
        };
        self.remember_dir(&path);
        match self.load_kfr_file(&path) {
            Ok(m) => self.set_toast(m, ctx),
            Err(e) => self.set_toast(tr!(app_toast_import_failed, error = e.to_string()), ctx),
        }
    }

    /// Rebuild the Share dialog's text from the current view — with a thumbnail if the user
    /// wants one.
    ///
    /// ⭐**Wrapped**: this is both the text a person copies out of the dialog and the exact
    /// bytes written to a `.fdn`, so it gets the guidance, the markers and the checksum. The
    /// copy embedded in an exported image stays bare — nobody hand-copies that, and a thumbnail
    /// of an image, inside that image, would be absurd.
    ///
    /// ⚠**`thumb` is appended HERE, not in `view_metadata`**, for exactly that reason.
    pub(crate) fn rebuild_share_text(&mut self) {
        self.share.text = crate::export::wrap_view_text(&self.view_metadata());
    }


    /// Open the Share-location dialog, pre-filled with the current view as `.fdn` text.
    fn open_share(&mut self) {
        self.rebuild_share_text();
        self.share.msg = None;
        self.share.open = true;
    }

    /// Apply the Share dialog's text as a location (hardened: bounded, allow-list parse via
    /// `load_view_metadata`, every field validated/clamped — no paths or code).
    fn apply_share_text(&mut self, ctx: &egui::Context) {
        let t = self.share.text.trim();
        if let Err(why) = location_text_verdict(t) {
            self.share.msg = Some(why);
            return;
        }
        let t = t.to_string();
        // ⭐Checked like File ▸ Open (review finding 7): a forum that changed one digit of a pasted
        // location is exactly what the checksum is for, and this door skipped it. `None` = it did
        // not match, and the prompt asks before anything moves.
        let Some(report) = self.load_view_checked(&t, tr!(dlg_share_title)) else {
            self.share.msg = None;
            return;
        };
        let zoom = fmt_zoom_log2(self.viewport.log2_magnification());
        match report.note() {
            None => {
                self.set_toast(tr!(app_toast_location_loaded, zoom = zoom), ctx);
                self.share.open = false;
            }
            // Keep the dialog open and surface the report rather than silently jumping.
            Some(n) => {
                self.share.msg = Some(tr!(app_share_loaded_note, zoom = zoom, note = n));
            }
        }
    }

    /// Save the Share dialog's text to a `.fdn` file.
    ///
    /// ⭐**The text in the box, which is what the button sits beside** (review finding 13): it
    /// saved the live view whatever the box held, so a friend's pasted location saved as your own.
    /// When the box holds this view (unchanged, or a copy of it) the view is written through the
    /// writer, with its thumbnail; when it holds another location, that location is written as it
    /// is, wrapped if it is bare; when it holds no location, nothing is written and the box's
    /// problem is said.
    fn save_share_file(&mut self) {
        let boxed = self.share.text.trim().to_string();
        let other = if boxed.is_empty() || crate::export::same_view(&boxed, &self.view_metadata()) {
            None
        } else if let Err(why) = location_text_verdict(&boxed) {
            self.share.msg = Some(why);
            return;
        } else {
            Some(boxed)
        };
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_fdn), &["fdn"])
            .set_directory(self.dialog_dir_default())
            .set_file_name("location.fdn")
            .save_file())
        else {
            return;
        };
        self.remember_dir(&path);
        if let Some(text) = other {
            // Wrapped when it is bare (the markers and checksum a copy is checked with); as it is
            // when it already has them, so its checksum still speaks for the text it came with.
            let text = if text.contains(crate::export::VIEW_BEGIN_MARKER) {
                format!("{text}\n")
            } else {
                crate::export::wrap_view_text(&format!("{text}\n"))
            };
            self.share.msg = Some(match fractadyne_state::durable::write_atomic(&path, text.as_bytes()) {
                Ok(()) => tr!(app_share_saved),
                Err(e) => tr!(app_share_save_failed, error = e.to_string()),
            });
            return;
        }

        // ⭐⭐**THE LOCATION LANDS FIRST, ALWAYS.** The thumbnail is an enhancement; the
        // coordinates are the thing the user asked to keep. Writing them before attempting any
        // render means a deep view is saved even if the picture never arrives — nobody has to
        // hope a long process finishes to get their location out of the app.
        //
        // ⛔This ordering exists because the opposite shipped and was reported: the thumbnail
        // was generated INTO the bytes being written, so at 9.98e60205× the app went
        // "(Not Responding)" on Save and nothing reached disk at all.
        // Both writes atomic (review findings 2, B8): the second replaces the first whole or not
        // at all, so a failed thumbnail write leaves the location the first one saved.
        let located = crate::export::wrap_view_text(&self.view_metadata());
        if let Err(e) = fractadyne_state::durable::write_atomic(&path, located.as_bytes()) {
            self.share.msg = Some(tr!(app_share_save_failed, error = e.to_string()));
            return;
        }
        if !self.share.include_thumb {
            self.share.msg = Some(tr!(app_share_saved));
            return;
        }

        // ⭐Now the picture, as a SECOND pass over a file that is already safe. A failure here
        // costs the thumbnail and nothing else, and says so rather than looking like a failed
        // save.
        self.share.msg = Some(tr!(app_share_saved_rendering_thumb));
        let thumb = self
            .gpu
            .clone()
            .and_then(|(d, q)| self.render_view_thumbnail(&d, &q));
        let Some(b64) = thumb else {
            self.share.msg = Some(tr!(app_share_saved_no_thumb));
            return;
        };
        // ⚠Rebuilt through the writer, not patched: the checksum covers the field list, so a
        // thumbnail appended by hand would leave the file reporting itself corrupt.
        let with_thumb = crate::export::wrap_view_text(&format!(
            "{}thumb={b64}\n",
            self.view_metadata()
        ));
        self.share.msg = Some(match fractadyne_state::durable::write_atomic(&path, with_thumb.as_bytes()) {
            Ok(()) => tr!(app_share_saved_with_thumb),
            // The location is still on disk from the first write — say so, precisely.
            Err(e) => tr!(app_share_saved_thumb_failed, error = e.to_string()),
        });
    }

    /// Load a `.fdn` file into the Share dialog's text box (size-bounded; not auto-applied,
    /// so the user can review before jumping).
    fn load_share_file(&mut self) {
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_fdn), &["fdn", "txt"])
            .set_directory(self.dialog_dir_default())
            .pick_file())
        else {
            return;
        };
        self.remember_dir(&path);
        // The `.txt` reader for both (bounded, decoded, binary refused): a `.fdn` is text too.
        use crate::txt_location::{read_bounded, read_error_message, shown_path};
        self.share.msg = Some(match read_bounded(&path, SHARE_MAX as u64) {
            Ok(d) => {
                self.share.text = d.text;
                tr!(app_share_loaded_into_box)
            }
            Err(e) => read_error_message(&e, &shown_path(&path)),
        });
    }
}

impl FractadyneApp {
    /// Compact, PII-free system-info block for issue reports (version, OS, CPU, GPU, VRAM).
    fn system_info_block(&self) -> String {
        let si = &self.sysinfo;
        let cache = match (si.l2_kb, si.l3_kb) {
            (0, 0) => "—".to_string(),
            (l2, 0) => format!("L2 {l2} KB"),
            (l2, l3) => format!("L2 {l2} KB / L3 {l3} KB"),
        };
        let vram = if si.vram_mb > 0 { format!("{} MB", si.vram_mb) } else { "unknown".to_string() };
        format!(
            "Fractadyne v{}\n{}\nOS:   {} / {}\nCPU:  {} ({} physical / {} logical, {})\nGPU:  {} ({})\nVRAM: {}\nBignum: {} (built with: {})\n",
            version_string(),
            now_utc_string(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            if si.cpu.is_empty() { "unknown" } else { si.cpu.as_str() },
            si.physical,
            si.logical,
            cache,
            self.gpu_name,
            self.gpu_backend,
            vram,
            // Both halves matter in a bug report: which backend this session actually iterated in,
            // and which ones the build could have used. A deep-zoom report without them cannot be
            // reproduced once more than one backend ships.
            fractadyne_core::backend_status_line(),
            fractadyne_core::built_in_backends(),
        )
    }

    /// Email subject line for the issue report — the issue type, so it triages in the inbox.
    fn report_subject(&self) -> String {
        format!("Fractadyne issue: {}", self.report.kind.label())
    }

    /// Assemble the full issue-report text from the dialog state + live diagnostics — exactly what
    /// the preview shows and what Copy/Save/Email use. Nothing is transmitted here.
    fn build_report(&self) -> String {
        let mut s = String::new();
        s.push_str("Fractadyne issue report\n");
        s.push_str(&format!("To: {REPORT_EMAIL}\n"));
        s.push_str(&format!("Type: {}\n", self.report.kind.label()));
        if self.report.severity != Severity::Unspecified {
            s.push_str(&format!("Severity: {}\n", self.report.severity.label()));
        }
        if self.report.repro != Repro::Unspecified {
            s.push_str(&format!("Reproducibility: {}\n", self.report.repro.label()));
        }
        s.push('\n');
        s.push_str("== Description ==\n");
        let d = self.report.description.trim();
        s.push_str(if d.is_empty() { "(none provided)" } else { d });
        s.push_str("\n\n");
        if self.report.include_sysinfo {
            s.push_str("== System ==\n");
            s.push_str(&self.system_info_block());
            s.push('\n');
            // The machine profile (`machine`): OS build, CPU, every GPU with its driver, Windows' GPU
            // timeout settings, the driver resets in the event log. Names neither user nor computer.
            if let Some(m) = crate::machine::cached_text() {
                s.push_str("== Machine ==\n");
                s.push_str(&m);
                s.push('\n');
            }
        }
        if self.report.include_location {
            s.push_str("== Current location (.fdn) ==\n");
            s.push_str(&crate::export::wrap_view_text(&self.view_metadata()));
            s.push('\n');
        }
        if self.report.include_crash {
            if let Some((name, body)) = crate::diag::latest_crash() {
                s.push_str(&format!("== Latest crash report ({name}) ==\n"));
                s.push_str(body.trim_end());
                s.push_str("\n\n");
            }
        }
        // The exact location the crash happened at — the crash report's manifest omits the
        // coordinates, and after a device-loss relaunch "Current location" above is Home, so this is
        // the only artifact that lets a maintainer reproduce the loss.
        if self.report.include_crash_view {
            if let Some((name, body)) = crate::diag::latest_crash_view() {
                s.push_str(&format!("== Latest crash view ({name}) — the location that crashed ==\n"));
                s.push_str(body.trim_end());
                s.push_str("\n\n");
            }
        }
        // Before the log, so a reader meets the machine-validated verdict before the raw tail.
        if self.report.include_test {
            if let Some(block) = self.test_result_block() {
                s.push_str("== Diagnostics test result ==\n");
                s.push_str(block.trim_end());
                s.push_str("\n\n");
            }
        }
        if self.report.include_frames {
            if let Some(block) = crate::diag::frame_record::report_section() {
                s.push_str(&block);
                s.push('\n');
            }
        }
        if self.report.include_log {
            if let Some(log) = crate::diag::recent_log(48 * 1024) {
                s.push_str("== Recent log (tail) ==\n");
                s.push_str(log.trim_end());
                s.push('\n');
            }
        }
        // ⚠Issues are PUBLIC and the home directory's path is the account name. Every section is
        // redacted — the log tail names paths under it (logs dir, share, config), and so can a
        // crash report. The session id, version, commit, adapter and tunables are kept: they are
        // what makes a report attributable, and none of them names the user.
        crate::diag::redact_home(&s)
    }
}

// ================================================================================================
// impl FractadyneApp - Coloring + animation
// ================================================================================================

impl FractadyneApp {

    /// Palette-cycle scaling for the GPU. The bounded statistical methods (stripe /
    /// triangle-inequality / decomposition) produce a 0..1 value, so they want a few
    /// cycles across the palette; the unbounded ones (iteration / trap / distance) use
    /// the fine per-unit scaling, and the iteration count (Smooth) is also divided by
    /// "Divide iterations".
    ///
    /// ⭐Every fixed (not normalized) colorer reads its rate from here — the live view, exports,
    /// the farm's renders through the session, the Misiurewicz thumbnails — and so does the
    /// normalization guard, which judges aliasing at this rate. So dividing here is dividing
    /// everywhere, and the shader is unchanged: it already multiplies by the rate.
    /// The palette rate the view is colored at: the shown method's (a method sheet preview,
    /// `shown_method`). An export asks [`Self::color_cycle_for`] the chosen method.
    fn color_cycle(&self) -> f32 {
        self.color_cycle_for(self.shown_method())
    }

    /// The palette anti-aliasing a frame is colored with (coloring plan C8): the view's setting, the
    /// footprint from the distance estimate, unless `FRACTADYNE_PALETTE_AA` overrides it.
    pub(crate) fn palette_aa(&self) -> fractadyne_gpu::PaletteAa {
        crate::palette_aa_override().unwrap_or(if self.coloring.palette_aa {
            fractadyne_gpu::PaletteAa::Distance
        } else {
            fractadyne_gpu::PaletteAa::Off
        })
    }

    /// [`Self::color_cycle`] for another method, with the Cycle slider as it is: the method sheet
    /// colors each cell at the rate choosing that method would give it (coloring plan B7).
    pub(crate) fn color_cycle_for(&self, method: ColorMethod) -> f32 {
        match method {
            ColorMethod::Fringe => fringe_sweeps(self.coloring.cycle),
            m if m.bounded_value() => 0.5 + self.coloring.cycle * 4.0,
            ColorMethod::Smooth => smooth_color_rate(self.coloring.cycle, self.coloring.iter_div),
            _ => 0.004 + self.coloring.cycle * 0.06,
        }
    }

    /// Whether "Divide iterations" changes the picture: only the Smooth method colors the
    /// iteration count, and a range fit ("Always fit range") maps whatever the count is onto the
    /// same palette sweeps, so dividing it first changes nothing there.
    pub(crate) fn iter_div_applies(&self) -> bool {
        self.coloring.color_method == ColorMethod::Smooth && !self.coloring.normalize_fit
    }

    /// The palette in play, as a segment gradient.
    ///
    /// ⭐**Every palette source in the app converges here**, and nothing downstream branches on
    /// which one it was: the morphing random gradient, binary, duotone, the custom editor and the
    /// presets all become one [`Gradient`](fractadyne_color::segment::Gradient), which
    /// [`Self::active_lut`] bakes into the table the shader fetches from. That is the point of the
    /// design in `design/palette-import.md` §4 — the eight-stop uniform walk is gone, so a
    /// 256-band `.map` or a curved GIMP blend costs exactly what a preset costs.
    fn active_gradient(&self) -> fractadyne_color::segment::Gradient {
        use fractadyne_color::segment::Gradient;
        if self.anim.palette_anim == PaletteAnim::Random {
            let (packed, n) = self.anim.random_palette.current();
            Gradient::from_packed("Random", &packed, n)
        } else {
            self.chosen_gradient()
        }
    }

    /// The palette the user CHOSE — preset, custom, duotone or binary — whatever the random morph
    /// is doing. What "Edit gradient…" copies in when it opens on something other than a custom
    /// gradient.
    fn chosen_gradient(&self) -> fractadyne_color::segment::Gradient {
        use fractadyne_color::segment::Gradient;
        if self.coloring.use_binary {
            // Flat exterior: one color everywhere (interior uses `lo`). A single stop makes a
            // flat gradient, which bakes to a nearest-fetch LUT — no interpolation to smear.
            Gradient::from_stops("Binary", &[(0.0, self.coloring.duotone_hi)])
        } else if self.coloring.use_duotone {
            // Smooth two-color ramp lo → hi → lo (seamless under cycling).
            let (lo, hi) = (self.coloring.duotone_lo, self.coloring.duotone_hi);
            Gradient::from_stops("Duotone", &[(0.0, lo), (0.5, hi), (1.0, lo)])
        } else if self.coloring.use_custom_palette {
            self.custom_gradient()
        } else {
            let p = &fractadyne_color::PRESETS[self.coloring.palette_idx];
            Gradient::from_stops(p.name, p.stops)
        }
    }

    /// The picker row being previewed, if it still names a gradient (a saved one can go away).
    fn previewed_row(&self) -> Option<crate::palette_preview::PaletteRow> {
        use crate::palette_preview::PaletteRow;
        self.coloring.palette_preview.shown().filter(|r| match *r {
            PaletteRow::Preset(i) => i < fractadyne_color::PRESETS.len(),
            PaletteRow::Saved(i) => i < self.saved_gradients.len(),
        })
    }

    /// The gradient a palette picker is previewing, built as choosing its row would build it.
    fn previewed_gradient(&self) -> Option<fractadyne_color::segment::Gradient> {
        use crate::palette_preview::PaletteRow;
        Some(match self.previewed_row()? {
            PaletteRow::Preset(i) => {
                let p = &fractadyne_color::PRESETS[i];
                fractadyne_color::segment::Gradient::from_stops(p.name, p.stops)
            }
            PaletteRow::Saved(i) => {
                let sg = &self.saved_gradients[i];
                segments_to_gradient(&sg.name, &sg.segment)
            }
        })
    }

    /// Settle the palette pickers' hover preview for this frame. Called after the menu bar and the
    /// panel have drawn (they are where the pickers report from) and BEFORE the central view builds
    /// its frame, so a preview shows in the frame its pause ran out in.
    fn settle_palette_preview(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let s = self.coloring.palette_preview.end_frame(now);
        // The inside's picker (the palette browser choosing for the inside), by the same rules.
        let inside = self.coloring.interior_preview.end_frame(now);
        let s = crate::palette_preview::Settle {
            changed: s.changed || inside.changed,
            wake_in: match (s.wake_in, inside.wake_in) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            },
        };
        if s.changed {
            // The view below draws the change this frame (its LUT is baked every frame). The
            // overview map was refreshed earlier in the frame, so it catches up on the next one
            // (`update_minimap` keys on the preview too).
            ctx.request_repaint();
        }
        if let Some(t) = s.wake_in {
            crate::diag::repaint_after(ctx, std::time::Duration::from_secs_f64(t.max(0.0)));
        }
    }

    /// `g` baked into the table the GPU colors with: blended in OKLab under Blend in OKLab (C7,
    /// `Gradient::bake_oklab`), then the palette's brightness, contrast and saturation applied
    /// (`fractadyne_color::adjust`; neutral leaves the table as baked). Every bake that colors a
    /// picture goes through here: the view, the inside's palette, exports, the overview map, the
    /// palette browser's and the method sheet's thumbnails. The interface's swatches show a palette
    /// as it is.
    pub(crate) fn bake_palette(&self, g: &fractadyne_color::segment::Gradient) -> fractadyne_color::segment::Lut {
        let mut lut = if self.coloring.palette_oklab {
            g.bake_oklab(fractadyne_color::segment::LUT_SIZE)
        } else {
            g.bake(fractadyne_color::segment::LUT_SIZE)
        };
        self.coloring.palette_adjust.apply(&mut lut);
        lut
    }

    /// [`Self::bake_palette`]'s table with the blend between the display values whatever Blend in
    /// OKLab says: the uitest's control for that switch (C7).
    pub(crate) fn bake_palette_plain(&self, g: &fractadyne_color::segment::Gradient) -> Vec<[f32; 4]> {
        let mut lut = g.bake(fractadyne_color::segment::LUT_SIZE);
        self.coloring.palette_adjust.apply(&mut lut);
        lut.entries
    }

    /// Color ▸ Reset coloring settings (user, 2026-11-20): the numbers and switches one tunes, back
    /// to a new session's values: Cycle, Divide iterations, Offset, Brightness, Contrast, Saturation,
    /// Blend in OKLab (C7), Equalize (C6), "Normalize deep colors" with its two switches, the palette's anti-aliasing, and its animation
    /// and speed. The choices stay as they are: the method, the palettes (a custom gradient
    /// included), the inside and the trap's shape, the dual view's Julia link (C11), and the Effects
    /// section's settings.
    pub(crate) fn reset_coloring_settings(&mut self) {
        let d = fractadyne_state::ColoringSpec::default();
        let c = &mut self.coloring;
        c.cycle = d.cycle;
        c.iter_div = d.iter_div;
        c.offset = d.offset;
        c.palette_adjust = fractadyne_color::adjust::PaletteAdjust::NEUTRAL;
        c.palette_oklab = d.palette_oklab;
        c.normalize_live = d.normalize_live;
        c.normalize_fit = d.normalize_fit;
        // The Scale with the normalization switches it belongs to (C2; what the log checkbox was).
        // Wrap and Steps are choices, as the palette is: they stay.
        c.transfer = transfer_of_spec(&d);
        // Equalize colors with the Scale it mixes into (C6): a tuned value.
        c.equalize = d.equalize;
        c.palette_aa = d.palette_aa;
        self.anim.palette_anim = PaletteAnim::Off;
        self.anim.palette_anim_speed = fractadyne_state::SessionState::default().palette_anim_speed;
    }

    /// The palette's adjustment and its blend, hashed: zero bits for neutral values keep a signature
    /// what it was, and Blend in OKLab (C7) joins only when it is on.
    pub(crate) fn palette_adjust_sig(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let a = self.coloring.palette_adjust;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (a.brightness.to_bits(), a.contrast.to_bits(), a.saturation.to_bits()).hash(&mut h);
        if self.coloring.palette_oklab {
            "oklab".hash(&mut h);
        }
        h.finish()
    }

    /// The baked palette handed to the GPU: `(entries, smooth)`.
    ///
    /// Baked on demand rather than cached — 1024 evaluations of a handful of segments is a few
    /// microseconds, and a cache would have to be invalidated by the random-palette animator, the
    /// editor, every preset swap and every duotone toggle. A stale palette cache is exactly the
    /// class of bug that is invisible until someone reports "the colors don't change".
    fn active_lut(&self) -> (std::sync::Arc<Vec<[f32; 4]>>, bool) {
        let lut = self.bake_palette(&self.active_gradient());
        (std::sync::Arc::new(lut.entries), lut.smooth)
    }

    /// How the inside of a frame colored by `method` is shaded (coloring plan B5): the view's
    /// interior for that method, and its palette baked whenever one is chosen, whatever the
    /// shading, so an atlas cell of another method finds it in the view's LUT buffer
    /// (`fractadyne_gpu::atlas`). The interior's rate is the orbit trap method's, its offset the
    /// palette's: an interior in the outside palette is colored as the trap method colors it.
    /// This is the CHOSEN inside, for exports; the screen reads [`Self::view_interior_shade`].
    pub(crate) fn interior_shade_for(&self, method: ColorMethod, view: usize) -> fractadyne_gpu::InteriorShade {
        self.interior_shade_with(method, view, self.coloring.interior_palette)
    }

    /// [`Self::interior_shade_for`] as the SCREEN shows it: with the inside's palette a picker is
    /// previewing ([`Self::shown_interior_palette`]). The live views and the overview map read this.
    pub(crate) fn view_interior_shade(&self, method: ColorMethod, view: usize) -> fractadyne_gpu::InteriorShade {
        self.interior_shade_with(method, view, self.shown_interior_palette())
    }

    /// The inside's palette the screen shows: the one a picker previews while it chooses for the
    /// inside, else the chosen one. ⭐A preview is never a choice (`crate::palette_preview`): exports,
    /// saved views and the session read `interior_palette`.
    pub(crate) fn shown_interior_palette(&self) -> Option<usize> {
        use crate::palette_preview::InsideRow;
        match self.coloring.interior_preview.shown() {
            Some(InsideRow::Same) => None,
            Some(InsideRow::Preset(i)) if i < fractadyne_color::PRESETS.len() => Some(i),
            _ => self.coloring.interior_palette,
        }
    }

    fn interior_shade_with(&self, method: ColorMethod, view: usize, palette: Option<usize>) -> fractadyne_gpu::InteriorShade {
        let lut = palette.map(|i| {
            let p = &fractadyne_color::PRESETS[i.min(fractadyne_color::PRESETS.len() - 1)];
            self.bake_palette(&fractadyne_color::segment::Gradient::from_stops(p.name, p.stops))
        });
        // Fitted (C4): the view's measured inside window over `INSIDE_FIT_CYCLES` sweeps; until one
        // is measured, and in a render with no live view, the fixed rate.
        let shading = self.interior_shading_with(method, palette);
        let (cycle, offset) = match self.inside_window(view).filter(|_| self.inside_fits(shading)) {
            Some((lo, hi)) => render::inside_fit_map(lo, hi, self.coloring.offset),
            // The basins' count is in periods (D4): its own rate, the prototype's.
            None if shading == InteriorShading::Basin => (BASIN_CYCLE, self.coloring.offset),
            // The distance's log2 in pixels (G1): its own rate.
            None if shading == InteriorShading::Distance => (DISTANCE_CYCLE, self.coloring.offset),
            // The orbit's shape (§15) until its window is measured: the method's own rate.
            None if shading == InteriorShading::Shape => (self.color_cycle_for(ColorMethod::OrbitShape), self.coloring.offset),
            None => (self.color_cycle_for(ColorMethod::OrbitTrap), self.coloring.offset),
        };
        // The period's shading by the trap (D3): across the inside's measured window of trap values
        // where there is one (the trap inside's fit's, C4), else a fixed window.
        let period_trap = match self
            .inside_window(view)
            .filter(|_| shading == InteriorShading::PeriodTrap)
        {
            Some((lo, hi)) => [
                lo,
                1.0 / (hi - lo).max(1.0 / fractadyne_gpu::TRAP_HIST_PER_UNIT),
            ],
            None => fractadyne_gpu::PERIOD_TRAP_WINDOW,
        };
        fractadyne_gpu::InteriorShade {
            shading,
            lut_smooth: lut.as_ref().is_none_or(|l| l.smooth),
            lut: lut.map(|l| std::sync::Arc::new(l.entries)),
            cycle,
            offset,
            period_strength: self.coloring.period_strength,
            period_trap,
        }
    }

    /// The inside's trap window view `view`'s fit spans (C4): the shown one, else the one fed.
    pub(crate) fn inside_window(&self, view: usize) -> Option<(f32, f32)> {
        self.perf.inside_shown[view.min(1)].or(self.perf.inside_pal[view.min(1)])
    }

    /// Whether the inside's fit colors the frame on screen: the inside of the shown method fits its
    /// own range ([`Self::inside_fits`]). Its windows then count as the frame's coloring.
    pub(crate) fn inside_fit_active(&self) -> bool {
        self.inside_fits(self.interior_shading_shown(self.shown_method()))
    }

    /// Whether an inside shaded `shading` spans its palette over its own measured range (the 1st to
    /// 99th percentiles of `CTR_TRAP_HIST_IN`): the trap's with its fit ticked (C4), the orbit's
    /// shape always, as the Orbit shape method's outside is (§15).
    pub(crate) fn inside_fits(&self, shading: InteriorShading) -> bool {
        shading == InteriorShading::Shape || (self.coloring.interior_fit && shading == InteriorShading::Trap)
    }

    /// [`Self::interior_shade_for`]'s shading alone, as chosen.
    pub(crate) fn interior_shading_for(&self, method: ColorMethod) -> InteriorShading {
        self.interior_shading_with(method, self.coloring.interior_palette)
    }

    /// The shading as the screen shows it ([`Self::shown_interior_palette`]): an atlas cell's, which
    /// takes the view's palette.
    pub(crate) fn interior_shading_shown(&self, method: ColorMethod) -> InteriorShading {
        self.interior_shading_with(method, self.shown_interior_palette())
    }

    /// The shading for `method` with the inside palette `palette`: the trap method's own inside
    /// keeps its exact path unless the inside has colors of its own (a palette, or its fit).
    pub(crate) fn interior_shading_with(&self, method: ColorMethod, palette: Option<usize>) -> InteriorShading {
        let own_colors = palette.is_some() || self.coloring.interior_fit || self.coloring.trap().inside.is_some() && self.coloring.inside_trap_on(method);
        InteriorShading::for_view(
            self.coloring.interior_of(method),
            method,
            own_colors,
            self.coloring.period_shade,
        )
    }

    /// In-set (interior) color for the GPU. Binary/duotone use the chosen `lo` color so the
    /// set reads as one solid color; otherwise the view's own (C1). ⚠A Life universe and an
    /// L-system draw their background with it, so they keep the near-black they always had.
    fn interior_color(&self) -> [f32; 4] {
        let [r, g, b] = if self.coloring.use_binary || self.coloring.use_duotone {
            self.coloring.duotone_lo
        } else {
            self.family_interior_color()
        };
        [r, g, b, 1.0]
    }

    /// The solid inside of a palette that is not Duotone or Binary: the view's chosen color for an
    /// escape-time family, the old near-black for a Life universe or an L-system.
    fn family_interior_color(&self) -> [f32; 3] {
        if self.fractal.is_escape_time() {
            self.coloring.interior_color
        } else {
            fractadyne_state::default_interior_color()
        }
    }

    /// The palette the SCREEN shows: [`Self::active_lut`], unless a palette picker is previewing a
    /// row.
    ///
    /// ⚠⚠**Only the on-screen views and the overview map read this; exports, snapshots and
    /// bookmark thumbnails read `active_lut`.** A preview is not a choice: a shortcut pressed while
    /// the pointer rests on a row would otherwise save a picture in a palette the user never picked,
    /// beside settings that say otherwise.
    /// ⚠Below the random morph, as a pick is: a preview shows what choosing the row WOULD show.
    pub(crate) fn view_lut(&self) -> (std::sync::Arc<Vec<[f32; 4]>>, bool) {
        match self.previewed_gradient() {
            Some(g) if self.anim.palette_anim != PaletteAnim::Random => {
                let lut = self.bake_palette(&g);
                (std::sync::Arc::new(lut.entries), lut.smooth)
            }
            _ => self.active_lut(),
        }
    }

    /// The interior color the SCREEN shows: a previewed row is shown as choosing it would show it,
    /// which leaves Binary/Duotone and their interior color too. See [`Self::view_lut`].
    pub(crate) fn view_interior_color(&self) -> [f32; 4] {
        if self.previewed_row().is_some() {
            let [r, g, b] = self.family_interior_color();
            [r, g, b, 1.0]
        } else {
            self.interior_color()
        }
    }
}

impl FractadyneApp {
    /// The custom gradient as a [`Gradient`](fractadyne_color::segment::Gradient), for the editor's
    /// preview bar. Falls back to the selected preset when the editor is empty, so the preview
    /// shows what would actually render.
    /// Import a Fractint / Kalles Fraktaler `.map` palette from disk. Returns whether it applied.
    ///
    /// ⭐It lands as **bands** (`custom_palette_flat`), which is what the format means: a lookup
    /// table indexed by iteration count with no interpolation between entries. The checkbox beside
    /// the button smooths it if the user wants a ramp out of the same colors - but that is their
    /// call, taken after seeing the faithful version, not a default this code makes for them.
    ///
    /// ⚠The 6-bit VGA case (`vga_6bit`) is REPORTED, never rescaled: Fractint's files carry
    /// 0-63 written out x4, so their white is 252, and Fractint's own images carry the same 252.
    /// See `fractadyne_color::import::MapPalette`.
    fn import_map_palette(&mut self) -> bool {
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_map), &["map"])
            .add_filter(tr!(app_filter_all), &["*"])
            .set_directory(self.dialog_dir_default())
            .pick_file())
        else {
            return false;
        };
        self.remember_dir(&path);
        // A `.map` is at most 256 short lines; anything far larger is not one, and checking the
        // size before reading keeps a mistaken pick from being an out-of-memory.
        const MAP_MAX: u64 = 64 * 1024;
        let read = match std::fs::metadata(&path) {
            Ok(m) if m.len() <= MAP_MAX => std::fs::read_to_string(&path),
            Ok(_) => Err(std::io::Error::other(tr!(app_gradient_map_too_large))),
            Err(e) => Err(e),
        };
        let text = match read {
            Ok(t) => t,
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_read_failed, error = e.to_string()));
                self.coloring.paste_open = true;
                return false;
            }
        };
        match fractadyne_color::import::parse_map(&text) {
            Ok(m) => {
                let n = m.colors.len();
                // Positions are recorded evenly even though the banded reading ignores them, so
                // unticking "Hard bands" yields the sensible smooth gradient rather than a pile
                // of stops at zero.
                self.coloring.custom_palette = m
                    .colors
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let pos = if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 };
                        [pos, c[0], c[1], c[2]]
                    })
                    .collect();
                self.coloring.custom_palette_flat = true;
                self.rebuild_segments_from_palette();
                let name =
                    path.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned());
                self.coloring.paste_msg = Some(if m.vga_6bit {
                    tr!(app_gradient_map_imported_vga, count = n, file = name)
                } else {
                    tr!(app_gradient_map_imported, count = n, file = name)
                });
                self.coloring.paste_open = true;
                true
            }
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_gradient_map_invalid, error = e.to_string()));
                self.coloring.paste_open = true;
                false
            }
        }
    }

    /// Import an Ultra Fractal `.ugr`. Returns whether a palette was applied straight away.
    ///
    /// ⭐**A `.ugr` holds many named gradients**, so a single file rarely means a single palette:
    /// one gradient applies immediately, several open a picker. Loading "the" gradient would
    /// silently choose one of dozens.
    fn import_ugr_palette(&mut self) -> bool {
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_ugr), &["ugr"])
            .add_filter(tr!(app_filter_all), &["*"])
            .set_directory(self.dialog_dir_default())
            .pick_file())
        else {
            return false;
        };
        self.remember_dir(&path);
        // A .ugr is text and a large collection can legitimately be a few hundred KB.
        const UGR_MAX: u64 = 4 * 1024 * 1024;
        let read = match std::fs::metadata(&path) {
            Ok(m) if m.len() <= UGR_MAX => std::fs::read_to_string(&path),
            Ok(_) => Err(std::io::Error::other(tr!(app_gradient_ugr_too_large))),
            Err(e) => Err(e),
        };
        self.coloring.paste_open = true;
        self.coloring.ugr_choices.clear();
        let text = match read {
            Ok(t) => t,
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_read_failed, error = e.to_string()));
                return false;
            }
        };
        self.coloring.ugr_file =
            path.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned());
        match fractadyne_color::import::parse_ugr(&text) {
            Ok(gs) => {
                let n = gs.len();
                if n == 1 {
                    self.apply_ugr_gradient(&gs[0]);
                    self.coloring.paste_msg = Some(tr!(
                        app_gradient_ugr_imported,
                        name = gs[0].name.as_str(),
                        file = self.coloring.ugr_file.as_str()
                    ));
                    true
                } else {
                    self.coloring.ugr_choices = gs;
                    self.coloring.paste_msg = Some(tr!(
                        app_gradient_ugr_pick,
                        file = self.coloring.ugr_file.as_str(),
                        count = n
                    ));
                    false
                }
            }
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_gradient_ugr_invalid, error = e.to_string()));
                false
            }
        }
    }

    /// Apply one parsed `.ugr` gradient as the custom palette.
    ///
    /// It lands as STOPS, not bands: unlike a `.map`, a UF gradient interpolates between its
    /// control points. `to_gradient` has already mapped `index / 399` and applied `rotation`, and
    /// `to_stops` carries any hard edge back as a duplicate position.
    fn apply_ugr_gradient(&mut self, g: &fractadyne_color::import::UgrGradient) {
        self.coloring.custom_palette = g
            .to_gradient()
            .to_stops()
            .into_iter()
            .map(|(pos, c)| [pos, c[0], c[1], c[2]])
            .collect();
        self.coloring.custom_palette_flat = false;
        self.rebuild_segments_from_palette();
        self.coloring.use_custom_palette = true;
        self.coloring.palette_rev = self.coloring.palette_rev.wrapping_add(1);
    }

    /// Import an Adobe `.ase` swatch list. Returns whether it applied.
    ///
    /// A swatch list carries no positions and no interpolation semantics, so it lands as evenly
    /// spaced stops with linear blending — a choice made here, not in the file.
    ///
    /// ⚠Binary, and read as bytes: `read_to_string` would reject it as invalid UTF-8.
    fn import_ase_palette(&mut self) -> bool {
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_ase), &["ase"])
            .add_filter(tr!(app_filter_all), &["*"])
            .set_directory(self.dialog_dir_default())
            .pick_file())
        else {
            return false;
        };
        self.remember_dir(&path);
        const ASE_MAX: u64 = 4 * 1024 * 1024;
        let read = match std::fs::metadata(&path) {
            Ok(m) if m.len() <= ASE_MAX => std::fs::read(&path),
            Ok(_) => Err(std::io::Error::other(tr!(app_gradient_ase_too_large))),
            Err(e) => Err(e),
        };
        self.coloring.paste_open = true;
        let bytes = match read {
            Ok(b) => b,
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_read_failed, error = e.to_string()));
                return false;
            }
        };
        match fractadyne_color::import::parse_ase(&bytes) {
            Ok(colors) => {
                let n = colors.len();
                let used = fractadyne_color::resample_colors(&colors, PASTE_MAX_COLORS);
                let m = used.len();
                self.coloring.custom_palette = used
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let pos = if m > 1 { i as f32 / (m - 1) as f32 } else { 0.0 };
                        [pos, c[0], c[1], c[2]]
                    })
                    .collect();
                self.coloring.custom_palette_flat = false;
                self.rebuild_segments_from_palette();
                self.coloring.use_custom_palette = true;
                self.coloring.paste_msg = Some(if n > m {
                    tr!(app_gradient_ase_imported_some, used = m, total = n)
                } else {
                    tr!(app_gradient_ase_imported, count = n)
                });
                true
            }
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_gradient_ase_invalid, error = e.to_string()));
                false
            }
        }
    }

    /// Export the current gradient as a GIMP `.ggr` file — "save and share".
    ///
    /// ⭐**`.ggr` and not a format of our own.** The segment model was taken FROM GIMP, so this
    /// loses nothing a `.ggr` can hold, and the file opens in GIMP, Krita and Inkscape as well as
    /// coming back in here. A private format would make "share" mean "share with yourself".
    /// ⚠**It says when it approximated.** Bézier segments a user has actually bent have no `.ggr`
    /// number; those are written as linear and the toast names how many. A silent flatten is the
    /// failure this whole area was designed to avoid.
    fn export_ggr_palette(&mut self) -> bool {
        let Some(g) = self.editable_gradient() else {
            self.coloring.paste_msg = Some(tr!(app_gradient_nothing_to_save));
            self.coloring.paste_open = true;
            return false;
        };
        let stem: String = {
            let name = self.coloring.gradient_name.trim();
            let name = if name.is_empty() { "gradient" } else { name };
            // ⚠A name reaches this from a free-text field; anything a path separator could use is
            // replaced rather than escaped, so the suggested filename cannot walk out of the folder
            // the user chose.
            name.chars()
                .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
                .collect()
        };
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_ggr), &["ggr"])
            .set_file_name(format!("{stem}.ggr"))
            .set_directory(self.dialog_dir_default())
            .save_file())
        else {
            return false;
        };
        self.remember_dir(&path);
        let mut g = g;
        g.name = if self.coloring.gradient_name.trim().is_empty() {
            stem.clone()
        } else {
            self.coloring.gradient_name.trim().to_string()
        };
        let lossy = fractadyne_color::segment::ggr_lossy_segments(&g);
        let text = fractadyne_color::segment::write_ggr(&g);
        self.coloring.paste_open = true;
        match std::fs::write(&path, text) {
            Ok(()) => {
                let where_ = path.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned());
                self.coloring.paste_msg = Some(if lossy == 0 {
                    tr!(app_gradient_ggr_saved, file = where_)
                } else {
                    tr!(app_gradient_ggr_saved_lossy, file = where_, count = lossy)
                });
                true
            }
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(
                    app_gradient_write_failed,
                    path = path.display().to_string(),
                    error = e.to_string()
                ));
                false
            }
        }
    }

    /// Import a GIMP `.ggr` gradient. Returns whether it applied.
    ///
    /// ⭐**The only importer that loses nothing**: `.ggr` is the format the segment model was taken
    /// from, so its midpoints, blend curves and HSV sweeps arrive verbatim. That is also why it
    /// stores into `custom_segments` rather than `custom_palette` — a stop list cannot hold any of
    /// the three, and persisting it as stops would flatten every one on the first restart.
    fn import_ggr_palette(&mut self) -> bool {
        let Some(path) = crate::diag::modal(|| rfd::FileDialog::new()
            .add_filter(tr!(app_filter_ggr), &["ggr"])
            .add_filter(tr!(app_filter_all), &["*"])
            .set_directory(self.dialog_dir_default())
            .pick_file())
        else {
            return false;
        };
        self.remember_dir(&path);
        const GGR_MAX: u64 = 1024 * 1024;
        let read = match std::fs::metadata(&path) {
            Ok(m) if m.len() <= GGR_MAX => std::fs::read_to_string(&path),
            Ok(_) => Err(std::io::Error::other(tr!(app_gradient_ggr_too_large))),
            Err(e) => Err(e),
        };
        self.coloring.paste_open = true;
        let text = match read {
            Ok(t) => t,
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_read_failed, error = e.to_string()));
                return false;
            }
        };
        match fractadyne_color::import::parse_ggr(&text) {
            Ok(g) => {
                let n = g.segments.len();
                let name = if g.name.is_empty() {
                    path.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned())
                } else {
                    g.name.clone()
                };
                self.set_custom_segments(&g);
                self.coloring.paste_msg =
                    Some(tr!(app_gradient_ggr_imported, name = name, count = n));
                true
            }
            Err(e) => {
                self.coloring.paste_msg = Some(tr!(app_gradient_ggr_invalid, error = e.to_string()));
                false
            }
        }
    }
}

impl FractadyneApp {
    /// Rebuild `custom_segments` from the stop list / band list beside it.
    ///
    /// ⭐⭐**P1: `custom_segments` is the source of truth for a custom gradient.** `custom_palette`
    /// (+ `custom_palette_flat`) is now an INPUT — what a legacy session, a `.map` band import or
    /// the paste box provides — and every path that writes one calls this so the segment list is
    /// what actually renders and what the editor edits.
    ///
    /// ⚠**Lossless by construction, which is the whole reason this migration is safe**:
    /// `from_stops` produces `Linear`/`Rgb` segments with centered midpoints, and that is exactly
    /// what the old stop-walking path rendered. `a_legacy_stop_session_migrates_without_moving`
    /// asserts it rather than trusting the argument.
    fn rebuild_segments_from_palette(&mut self) {
        if self.coloring.custom_palette.is_empty() {
            self.coloring.custom_segments.clear();
            return;
        }
        let g = self.palette_as_gradient();
        self.store_segments(&g);
    }

    /// The stop/band list as a gradient — the conversion the migration and the bands toggle share.
    fn palette_as_gradient(&self) -> fractadyne_color::segment::Gradient {
        use fractadyne_color::segment::Gradient;
        if self.coloring.custom_palette_flat {
            // A `.map` is a LOOKUP TABLE: entries in file order, positions not consulted.
            let colors: Vec<[f32; 3]> =
                self.coloring.custom_palette.iter().map(|s| [s[1], s[2], s[3]]).collect();
            Gradient::from_bands("Imported", &colors)
        } else {
            let stops: Vec<(f32, [f32; 3])> = self
                .coloring
                .custom_palette
                .iter()
                .map(|s| (s[0], [s[1], s[2], s[3]]))
                .collect();
            Gradient::from_stops("Custom", &stops)
        }
    }

    /// The custom gradient the editor mutates. `None` when there is none (a preset is showing).
    fn editable_gradient(&self) -> Option<fractadyne_color::segment::Gradient> {
        (!self.coloring.custom_segments.is_empty()).then(|| self.custom_gradient())
    }

    /// Write an edited gradient back, keeping the derived stop list in step.
    ///
    /// ⚠The stop list is kept in sync so a session stays readable by a build that predates P1, and
    /// so "Convert to editable stops" and `.ggr` export have something to read. It is DERIVED —
    /// nothing reads it back while segments exist.
    fn store_segments(&mut self, g: &fractadyne_color::segment::Gradient) {
        self.coloring.custom_segments = g
            .segments
            .iter()
            .map(|s| fractadyne_state::PaletteSegment {
                left: s.left,
                mid: s.mid,
                right: s.right,
                left_color: s.left_color,
                right_color: s.right_color,
                blend: s.blend.as_u8(),
                space: s.space.as_u8(),
                blend_params: s.blend.params(),
            })
            .collect();
        self.coloring.custom_palette =
            g.to_stops().into_iter().map(|(pos, c)| [pos, c[0], c[1], c[2]]).collect();
    }

    /// Store a gradient as segments (the lossless path), and keep a stop-list approximation beside
    /// it so "Convert to editable stops" has something to hand the editor.
    fn set_custom_segments(&mut self, g: &fractadyne_color::segment::Gradient) {
        self.coloring.custom_segments = g
            .segments
            .iter()
            .map(|s| fractadyne_state::PaletteSegment {
                left: s.left,
                mid: s.mid,
                right: s.right,
                left_color: s.left_color,
                right_color: s.right_color,
                blend: s.blend.as_u8(),
                space: s.space.as_u8(),
                blend_params: s.blend.params(),
            })
            .collect();
        self.coloring.custom_palette =
            g.to_stops().into_iter().map(|(pos, c)| [pos, c[0], c[1], c[2]]).collect();
        self.coloring.custom_palette_flat = false;
        self.coloring.use_custom_palette = true;
        self.coloring.palette_rev = self.coloring.palette_rev.wrapping_add(1);
    }

    fn custom_gradient(&self) -> fractadyne_color::segment::Gradient {
        use fractadyne_color::segment::Gradient;
        // ⭐**Since P1 the SEGMENTS are the custom gradient.** Every path that can reach the editor
        // — session load, the GUI imports, paste, preset copy — calls
        // `rebuild_segments_from_palette` (or `store_segments`) so this branch is the one taken.
        //
        // ⚠**The stop/band branches below stay as a SAFETY NET, deliberately.** A render-only path
        // that sets `custom_palette` without rebuilding (the `--palette-*` CLI flags, which exit
        // before any editor exists) still renders correctly, and so would a future path that forgot.
        // They produce exactly what building segments from the same list produces — that is what
        // makes the migration lossless — so the net can never disagree with the branch above.
        if !self.coloring.custom_segments.is_empty() {
            return segments_to_gradient("Imported", &self.coloring.custom_segments);
        }
        if self.coloring.custom_palette.is_empty() {
            let p = &fractadyne_color::PRESETS[self.coloring.palette_idx];
            return Gradient::from_stops(p.name, p.stops);
        }
        if self.coloring.custom_palette_flat {
            // ⭐A `.map` import: the entries are a LOOKUP TABLE, so they become one flat band each
            // in file order and the stored positions are not consulted. Blending them would smear
            // exactly the hard steps the format is defined by.
            let colors: Vec<[f32; 3]> =
                self.coloring.custom_palette.iter().map(|s| [s[1], s[2], s[3]]).collect();
            return Gradient::from_bands("Imported", &colors);
        }
        let stops: Vec<(f32, [f32; 3])> = self
            .coloring
            .custom_palette
            .iter()
            .map(|s| (s[0], [s[1], s[2], s[3]]))
            .collect();
        Gradient::from_stops("Custom", &stops)
    }

    /// The given preset's stops as editable `[pos, r, g, b]` rows (to seed the editor).
    fn preset_as_stops(&self, idx: usize) -> Vec<[f32; 4]> {
        fractadyne_color::PRESETS[idx.min(fractadyne_color::PRESETS.len() - 1)]
            .stops
            .iter()
            .map(|(pos, c)| [*pos, c[0], c[1], c[2]])
            .collect()
    }
}

impl FractadyneApp {
    /// Whether a wave trap's phase is turning on screen: Animate the phase on, at a Speed above 0,
    /// with a trap that has a phase drawn, and not held by Pause all (stage B10). Each step is a new
    /// picture to calculate, so the settle's supersampling stays at 1x meanwhile, as during a tour
    /// (`aa_target`); held, the picture settles in full.
    pub(crate) fn trap_phase_animating(&self) -> bool {
        self.animation_on(animating::Animation::TrapPhase)
            && !self.animation_held(animating::Animation::TrapPhase)
    }

    /// Whether the picture shows a trap with a phase (the sine wave, the square wave): the coloring
    /// reads the trap (the Orbit trap method, or an inside colored by the trap) and its shape, or the
    /// inside's own, has one. What the phase animation needs to be worth a frame.
    fn phased_trap_drawn(&self) -> bool {
        let c = &self.coloring;
        let reads = c.color_method == ColorMethod::OrbitTrap || c.inside_reads_trap(c.color_method);
        let t = c.trap();
        // The settings themselves for the pivot: the trap's placement has it folded into its center.
        reads
            && (c.trap_place.takes_phase(t.shape)
                || t.inside
                    .is_some_and(|(s, _)| c.interior_trap_place.takes_phase(s)))
    }

    /// Advance the palette animation for this frame (offset shift, or random morph), and the glow's,
    /// the light's and a trap phase's. One held by Pause all (stage B10, `animating`) neither moves
    /// nor asks for a frame.
    fn advance_palette_anim(&mut self, ctx: &egui::Context) {
        use animating::Animation as A;
        let dt = (ctx.input(|i| i.stable_dt) as f64).clamp(0.0, 0.1) as f32;
        // Distance-estimate glow cycling — flows the contour bands (independent of the
        // palette animation; its own Speed since stage B5). Phase is in cycles, period 1.
        if self.animation_on(A::Glow) && !self.animation_held(A::Glow) {
            self.effects.de_phase = (self.effects.de_phase + self.anim.glow_flow_speed * dt).rem_euclid(1.0);
            self.schedule_repaint(ctx);
        }
        // Rotate the relief light direction (cheap — it's a color-pass param), at its own Speed.
        if self.animation_on(A::Light) && !self.animation_held(A::Light) {
            self.effects.light_angle = (self.effects.light_angle + self.anim.light_spin_speed * dt * 360.0).rem_euclid(360.0);
            self.schedule_repaint(ctx);
        }
        // Cycle a wave trap's phase (user 2026-11-25): a trap setting, so every step iterates the
        // view again, the method's trap and the inside's own alike.
        //
        // ⭐ONE STEP PER FINISHED PICTURE (user 2026-11-25: "it seems to be blocky"). Stepped every
        // frame, the trap changed under every frame: each one re-armed the settle grid, so only its
        // coarse arm frame was ever drawn, priced like a frame of motion (one refresh's worth of
        // steps) — measured on the user's session, 1042x632 of a 1575x956 panel, and half the
        // panel's resolution in their larger window. Now the phase steps once every view shown has
        // finished a grid for the phase in force (`Perf::grid_done`) with nothing of it left in the
        // GPU queue; meanwhile the last finished picture stays on screen while the next one forms.
        // The step covers the time since the last one at the phase's own Speed, up to
        // `TRAP_PHASE_STEP_MAX` so a slow view turns slowly rather than in jumps.
        if self.trap_phase_animating() {
            let now = ctx.input(|i| i.time);
            let views: &[usize] = if self.dual { &[0, 1] } else { &[0] };
            let ready = views.iter().all(|&v| {
                self.perf.grid_done[v].is_some() && self.perf.grid_done[v] != self.anim.phase_stepped[v] && self.perf.view_outstanding(v) == 0
            });
            // After Resume (stage B10): this frame only starts the clock, so the time held is not a
            // step's worth. ⚠Not a step of 0 now: that would spend the finished picture it waits
            // for, and a phase that does not change draws no new one, so it stalled until
            // `TRAP_PHASE_WAIT_MAX` (the `animating-resume` walk step, 2026-12-18).
            if self.anim.phase_step_at.is_nan() {
                self.anim.phase_step_at = now;
            } else if let Some(step) = trap_phase_step(ready, now - self.anim.phase_step_at, self.anim.trap_phase_speed) {
                for (shape, place) in [
                    (Some(self.coloring.trap_type), &mut self.coloring.trap_place),
                    (self.coloring.interior_trap, &mut self.coloring.interior_trap_place),
                ] {
                    if shape.is_some_and(|s| place.takes_phase(s)) {
                        place.phase = fractadyne_core::coloring::wrap_degrees(place.phase + step);
                    }
                }
                self.anim.phase_stepped = self.perf.grid_done;
                self.anim.phase_step_at = now;
            }
            self.schedule_repaint(ctx);
        }
        if !self.animation_on(A::Palette) || self.animation_held(A::Palette) {
            return;
        }
        let step = self.anim.palette_anim_speed * dt;
        match self.anim.palette_anim {
            PaletteAnim::Random => self.anim.random_palette.advance(dt, self.anim.palette_anim_speed),
            mode => {
                let (o, d) = palette_anim_step(mode, self.coloring.offset, self.anim.anim_dir, step);
                self.coloring.offset = o;
                self.anim.anim_dir = d;
            }
        }
        self.schedule_repaint(ctx);
    }

    /// Advance the orbit racing-dot animation (position along the path + hue).
    fn advance_orbit_anim(&mut self, ctx: &egui::Context) {
        use animating::Animation as A;
        if !self.animation_on(A::OrbitDot) || self.animation_held(A::OrbitDot) {
            return;
        }
        let dt = (ctx.input(|i| i.stable_dt) as f64).clamp(0.0, 0.1) as f32;
        self.anim.orbit_phase = (self.anim.orbit_phase + self.anim.orbit_anim_speed * dt) % 1.0e6;
        self.anim.orbit_hue = (self.anim.orbit_hue + 0.22 * dt).fract(); // ~4.5 s per color cycle
        self.schedule_repaint(ctx);
    }
}

impl FractadyneApp {
    /// Advance an in-progress eyedropper pick by one frame, and draw the picking overlay.
    ///
    /// ⭐⭐**The full-screen overlay is not decoration — it is the INPUT GUARD.** While picking,
    /// the click that takes the color is detected from the OS, not from egui; if the pointer
    /// happens to be over our own window, egui would ALSO deliver that click to whatever is
    /// underneath — zooming the fractal, or dragging a stop, at the same moment as the pick. A
    /// foreground `Area` that senses clicks absorbs them, so one gesture cannot mean two things.
    fn poll_eyedropper(&mut self, ctx: &egui::Context) {
        use crate::eyedropper::{self, PickStep};
        // A color picker popup asking to sample into itself (see `color_field`).
        if let Some(Some(target)) =
            ctx.data_mut(|d| d.get_temp::<Option<egui::Id>>(egui::Id::new("eyedrop_request")))
        {
            ctx.data_mut(|d| {
                d.remove_temp::<Option<egui::Id>>(egui::Id::new("eyedrop_request"));
            });
            if self.coloring.eyedrop.is_none() {
                self.coloring.eyedrop = Some(eyedropper::Pick::default());
                self.coloring.eyedrop_into = Some(target);
            }
        }
        let Some(pick) = self.coloring.eyedrop else {
            return;
        };
        // The pointer is elsewhere, so nothing will wake us: drive the polling ourselves.
        ctx.request_repaint();
        let esc = eyedropper::escape_down() || ctx.input(|i| i.key_down(egui::Key::Escape));
        let sample = eyedropper::sample_under_cursor();
        match eyedropper::step(pick, eyedropper::primary_button_down(), esc, sample) {
            PickStep::Take(c) => {
                self.coloring.eyedrop = None;
                // Asked for by a picker popup: hand it back there rather than applying it to the
                // selected stop, so the user can still judge it and Cancel out.
                if let Some(target) = self.coloring.eyedrop_into.take() {
                    ctx.data_mut(|d| d.insert_temp(target.with("picked"), c));
                } else if let Some(mut g) = self.editable_gradient() {
                    let i = self.coloring.sel_stop.min(g.stop_count().saturating_sub(1));
                    g.set_stop_color(i, c);
                    self.store_segments(&g);
                    self.coloring.palette_rev = self.coloring.palette_rev.wrapping_add(1);
                    self.coloring.use_custom_palette = true;
                }
            }
            PickStep::Cancel => {
                self.coloring.eyedrop = None;
                self.coloring.eyedrop_into = None;
            }
            PickStep::Continue(p) => {
                self.coloring.eyedrop = Some(p);
                let screen = ctx.screen_rect();
                // ⭐⭐**A real eyedropper cursor, and only where one is possible.** Inside our own
                // window we hide the system cursor and draw the pipette glyph ourselves, with its
                // tip on the sampled pixel. Outside it, the pointer is over ANOTHER application's
                // window and that application owns the cursor — the only way to change it there is
                // `SetSystemCursor`, which swaps it desktop-wide and leaves the user's cursor
                // broken if we crash before restoring it. Not worth a cursor.
                // ⚠There is no eyedropper in the CSS/winit cursor set either, so `Crosshair` is
                // the honest fallback rather than a second-best pipette.
                let pointer = ctx
                    .input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()))
                    .filter(|p| screen.contains(*p));
                ctx.set_cursor_icon(match pointer {
                    Some(_) => egui::CursorIcon::None,
                    None => egui::CursorIcon::Crosshair,
                });
                egui::Area::new(egui::Id::new("eyedropper_overlay"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(screen.min)
                    .show(ctx, |ui| {
                        ui.allocate_response(screen.size(), egui::Sense::click_and_drag());
                        // A banner rather than a cursor-following swatch: the pointer is over
                        // another application, and drawing next to it would mean an overlay window
                        // tracking the cursor across the desktop — far more machinery, and it
                        // would cover the very pixel being sampled.
                        let pr = ui.painter();
                        let text = match p.preview {
                            Some(c) => tr!(app_eyedropper_banner_color, hex = hex_of(c)),
                            None => tr!(app_eyedropper_banner),
                        };
                        let galley = pr.layout_no_wrap(
                            text,
                            egui::FontId::proportional(14.0),
                            ui.visuals().strong_text_color(),
                        );
                        let pad = egui::vec2(12.0, 8.0);
                        let sw = 22.0_f32;
                        let size = galley.size() + pad * 2.0 + egui::vec2(sw + 8.0, 0.0);
                        let rect = egui::Rect::from_center_size(
                            egui::pos2(screen.center().x, screen.min.y + 46.0),
                            size,
                        );
                        pr.rect_filled(rect, 6.0, ui.visuals().window_fill);
                        pr.rect_stroke(
                            rect,
                            6.0,
                            egui::Stroke::new(1.0_f32, BRAND_ACCENT),
                            egui::StrokeKind::Inside,
                        );
                        if let Some(c) = p.preview {
                            let s = egui::Rect::from_min_size(
                                rect.min + pad,
                                egui::vec2(sw, galley.size().y),
                            );
                            pr.rect_filled(s, 3.0, stop_color32(c));
                            pr.rect_stroke(
                                s,
                                3.0,
                                egui::Stroke::new(1.0_f32, ui.visuals().weak_text_color()),
                                egui::StrokeKind::Inside,
                            );
                        }
                        pr.galley(rect.min + pad + egui::vec2(sw + 8.0, 0.0), galley, egui::Color32::PLACEHOLDER);

                        // The drawn cursor. ⚠Rendered TWICE — a dark copy one pixel down-right,
                        // then the accent on top — because it floats over the user's own gradient
                        // and a single-color glyph disappears against half of it. The glyph's
                        // bottom-left is the pipette's tip, so that corner sits on the pointer and
                        // the sample it names is the pixel under it.
                        if let Some(at) = pointer {
                            for (off, col) in [
                                (egui::vec2(1.0, 1.0), egui::Color32::from_black_alpha(180)),
                                (egui::Vec2::ZERO, BRAND_ACCENT),
                            ] {
                                pr.text(
                                    at + off,
                                    egui::Align2::LEFT_BOTTOM,
                                    crate::icons::PICK,
                                    egui::FontId::proportional(20.0),
                                    col,
                                );
                            }
                        }
                    });
            }
        }
    }

    /// The custom-gradient editor window.
    ///
    /// ⭐⭐**P3′ — the editor is organized around a SELECTION** (`design/gradient-curves.md` §9).
    /// Before this it drew one row per stop and one row per segment, so every parameter of every
    /// segment was resident at once and nothing could be drawn large enough to read — the curve
    /// preview that exists to compensate for undecodable blend names was **30×16 px**, and the two
    /// lists could only be aligned by counting. Now the surfaces share **one axis**: the baked
    /// gradient, the markers that sit on it, and a ribbon of per-segment curves; clicking either a
    /// marker or a cell selects, and the selection alone gets full-size controls.
    ///
    /// ⭐**P3″ adds the four things the author asked for after using it**: a RING view (a palette
    /// is cycled, so it is topologically a circle and the seam only exists in that view), an ADD
    /// lane above the bar whose line is itself the click target, a REMOVE control under the
    /// selection, and Save / Cancel over a named gradient library.
    ///
    /// ⚠**No model change lives here.** Every edit goes through the same `Gradient` operations P1
    /// introduced, so the editor must not move a pixel of any existing gradient.
    fn palette_editor_window(&mut self, ctx: &egui::Context) {
        self.poll_eyedropper(ctx);
        if !self.coloring.palette_editor_open {
            // A pick cannot outlive the window it feeds — otherwise the overlay would keep the
            // whole app captured with no visible way back.
            self.coloring.eyedrop = None;
            return;
        }
        // ⭐**Cancel needs a baseline, and it has to be taken HERE, before anything changes.** The
        // editor is opened from two places (Color ▸ Edit gradient… and the panel's button), and
        // both only OPEN it: none of them can forget the baseline, or change the palette ahead of
        // it, and it is always "as it was when you opened it" rather than as of some earlier edit.
        if self.coloring.editor_baseline.is_none() {
            self.coloring.editor_baseline = Some(GradientBaseline {
                segments: self.coloring.custom_segments.clone(),
                palette: self.coloring.custom_palette.clone(),
                flat: self.coloring.custom_palette_flat,
                use_custom: self.coloring.use_custom_palette,
                use_duotone: self.coloring.use_duotone,
                use_binary: self.coloring.use_binary,
                name: self.coloring.gradient_name.clone(),
            });
            // ⭐⭐**The editor starts from the gradient ON SCREEN.** It used to start from the
            // custom gradient whenever one existed, however long ago it was last shown: choose
            // Ember after editing another gradient, click "Edit gradient…", and the editor opened
            // on the old one and put it back on screen in place of Ember (user, 2026-11-02). So a
            // preset, the duotone ramp or Binary's flat color is copied in as the custom gradient;
            // a custom or saved gradient on screen is edited as it stands.
            // (Before 2026-09-16 a preset gave the editor nothing at all to select — no markers, an
            // empty ring, color controls waiting on an "Add stop" — which is why a preset has to be
            // copied in rather than shown.)
            let showing_custom =
                self.coloring.use_custom_palette && !self.coloring.use_duotone && !self.coloring.use_binary;
            if showing_custom && self.coloring.custom_segments.is_empty() {
                // A stop list with no segments (a render-only CLI path): the same gradient, editable.
                self.rebuild_segments_from_palette();
            }
            if !showing_custom || self.coloring.custom_segments.is_empty() {
                let g = self.chosen_gradient();
                self.coloring.custom_palette_flat = false;
                // Replaces the segments AND the stop list: a stop-setting path, per the rule on
                // `custom_segments`.
                self.store_segments(&g);
                // ⚠⚠**The name goes with the gradient it named.** Kept, it would make Save read
                // "Update" and overwrite that saved gradient with this one's edits.
                self.coloring.gradient_name.clear();
                self.coloring.use_custom_palette = true;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
                self.coloring.sel_stop = 0;
                self.coloring.sel_segment = 0;
            }
            // ⭐**Bézier by default, applied where it is observable.** Every plain segment becomes
            // an unbent Bézier the moment the editor opens, so selecting any of them shows
            // draggable handles rather than a named curve you must convert first. It renders
            // identically — the identity ease is answered exactly — and it happens HERE, not in
            // `Segment::linear`, because doing it in the constructor put it on the goldens' path and
            // drifted the corpus to 8/38 on a midpoint rounding difference. See
            // `segment::DEFAULT_BLEND`. ⚠After the baseline, so Cancel undoes it too.
            if let Some(mut g) = self.editable_gradient() {
                g.promote_linear_to_bezier();
                self.store_segments(&g);
            }
            self.coloring.palette_rev = self.coloring.palette_rev.wrapping_add(1);
        }
        let mut open = self.coloring.palette_editor_open;
        let mut changed = false;
        let mut cancelled = false;
        let mut close_after = false;
        egui::Window::new(tr!(app_gradient_title))
            .id(egui::Id::new("fractadyne.gradient_editor"))
            .open(&mut open)
            .resizable(false)
            .default_width(520.0)
            .show(ctx, |ui| {
                // ⚠**The width is CAPPED here, not left to `default_width`.** A non-resizable egui
                // window sizes to its widest child, so the editor's width was being set by
                // whichever label happened to be longest — the paste hint, then the rich-gradient
                // notice — and every copy edit silently resized it. Capping makes long labels WRAP
                // instead, and makes the strip a KNOWN width, which is what the ~15 px marker
                // spacing at the 32-stop cap is calculated against.
                // ⭐⭐**The content scrolls; the action row does NOT.** On a short display the
                // editor is taller than the screen, and egui simply clips a window that does not
                // fit — so OK and Cancel, which live at the bottom, were the first things to go.
                // A dialog whose commit you cannot reach is worse than one that is cramped.
                // ⚠The scroll area is capped against the SCREEN, not given a constant, so it uses
                // whatever height there is and only scrolls when there genuinely is not enough.
                let max_scroll = (ui.ctx().screen_rect().height() - 150.0).max(240.0);
                egui::ScrollArea::vertical()
                    .max_height(max_scroll)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                ui.set_max_width(496.0);

                // Add lane, gradient bar, marker lane, remove lane, segment ribbon, curve canvas,
                // and the ring that replaces the first four.
                const ADD_H: f32 = 15.0;
                const BAR_H: f32 = 30.0;
                const LANE_H: f32 = 17.0;
                const REM_H: f32 = 15.0;
                const RIBBON_H: f32 = 34.0;
                // ⚠240, not the original 168: the row of TWO color fields under it has
                // to fit, and 168 clipped the second one mid-hex. 200 still truncated
                // `#e64d05` to `#e64c` — a monospace `#rrggbb` needs ~74 px, and there
                // are two of them plus their swatches.
                const CANVAS: f32 = 240.0;
                const RING_H: f32 = 230.0;
                // The ring's furniture, all measured out from the annulus's outer edge: markers
                // sit in `outer+1 .. outer+11` pointing inward, and the ADD TRACK is the circle
                // beyond them. ⚠They must not overlap, or grabbing a marker would add a stop.
                const RING_TRACK_GAP: f32 = 19.0;
                const RING_TRACK_TOL: f32 = 8.0;
                // ⊕ and ⊖ live in the HOLE, which is otherwise dead space — and it is the one
                // place on a ring that is not a position, so a button there cannot be mistaken for
                // one. `RING_BTN_DX` is their offset either side of center.
                const RING_BTN_DX: f32 = 17.0;
                const RING_BTN_HIT: f32 = 12.0;
                // How near a marker the pointer must be to grab it. ⚠At the 32-stop cap the
                // markers are ~15 px apart, so these ranges OVERLAP — which is exactly why
                // `pick_stop` takes the nearest rather than the first in range.
                const CATCH_PX: f32 = 9.0;

                let accent = crate::theme::ui_accent(ui.ctx());
                let weak = ui.visuals().weak_text_color();
                let sunken = ui.visuals().extreme_bg_color;
                let full_w = ui.available_width();

                let mut grad = self.editable_gradient();
                let count = grad.as_ref().map_or(0, |g| g.stop_count());
                let editable = count > 0 && count <= EDITOR_MAX_STOPS;
                let stop_positions = |g: &fractadyne_color::segment::Gradient| -> Vec<f32> {
                    (0..g.stop_count()).filter_map(|i| g.stop(i).map(|(p, _)| p)).collect()
                };

                // ⚠An import can shorten the gradient under a stale selection, so clamp before
                // anything indexes with it.
                self.coloring.sel_stop = self.coloring.sel_stop.min(count.saturating_sub(1));
                if let Some(g) = grad.as_ref() {
                    self.coloring.sel_segment =
                        self.coloring.sel_segment.min(g.segments.len().saturating_sub(1));
                }

                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr!(app_gradient_view)).weak().small());
                    ui.selectable_value(
                        &mut self.coloring.ring_view,
                        false,
                        format!("{} {}", crate::icons::VIEW_BAR, tr!(app_gradient_view_bar)),
                    )
                        .on_hover_text(tr!(app_gradient_view_bar_hover));
                    ui.selectable_value(
                        &mut self.coloring.ring_view,
                        true,
                        format!("{} {}", crate::icons::VIEW_RING, tr!(app_gradient_view_ring)),
                    )
                        .on_hover_text(tr!(app_gradient_view_ring_hover));
                });
                ui.add_space(3.0);

                // ⭐⭐**The press origin, not the pointer position.** `drag_started` does not fire
                // until the pointer has already moved past egui's threshold — and the drift is
                // unbounded, being however far a flick traveled in one frame. Hit-testing where
                // the pointer IS grabs the neighboring stop, or (on a gradient with few, widely
                // spaced stops) nothing at all, which cancels the drag silently and leaves the
                // stop sitting still. That was the reported "drag points hang up". See
                // `gradient_strip.rs`, which pins the size of that gap.
                let press = ui.input(|i| i.pointer.press_origin());

                let ring = self.coloring.ring_view;
                // ── Allocate ────────────────────────────────────────────────────────────────
                //
                // Allocated first, interacted with second, painted third. A drag therefore edits
                // and REDRAWS in the same frame; painting as we allocate would leave every marker
                // trailing the pointer by one.
                let add_lane = (editable && !ring).then(|| {
                    ui.allocate_exact_size(egui::vec2(full_w, ADD_H), egui::Sense::click())
                });
                let bar = (!ring).then(|| {
                    ui.allocate_exact_size(egui::vec2(full_w, BAR_H), egui::Sense::hover()).0
                });
                let lane = (editable && !ring).then(|| {
                    ui.allocate_exact_size(
                        egui::vec2(full_w, LANE_H),
                        egui::Sense::click_and_drag(),
                    )
                });
                let rem_lane = (editable && !ring).then(|| {
                    ui.allocate_exact_size(egui::vec2(full_w, REM_H), egui::Sense::click())
                });
                let ring_area = ring.then(|| {
                    ui.allocate_exact_size(
                        egui::vec2(full_w, RING_H),
                        egui::Sense::click_and_drag(),
                    )
                });
                let ribbon = editable.then(|| {
                    ui.add_space(3.0);
                    ui.allocate_exact_size(egui::vec2(full_w, RIBBON_H), egui::Sense::click())
                });

                // ⚠The strip's x-axis is shared by the bar, both lanes and the RIBBON — and in
                // ring mode the first three do not exist, so the ribbon has to be able to define
                // it. Everything here is allocated at `full_w`, so any of them gives the same
                // answer; taking it from a real rect rather than from `full_w` alone keeps the
                // ribbon aligned with the markers when a future layout indents one of them.
                let (x0, w) = match bar
                    .or(add_lane.as_ref().map(|(r, _)| *r))
                    .or(ribbon.as_ref().map(|(r, _)| *r))
                {
                    Some(r) => (r.min.x, r.width()),
                    None => (ui.min_rect().min.x, full_w),
                };
                // The ring's geometry, shared by its interaction and its painting.
                // ⚠The margin has to clear the ADD TRACK, not just the annulus — the track sits
                // `RING_TRACK_GAP` beyond `outer` and its click band another `RING_TRACK_TOL`
                // past that, so a margin sized for the annulus alone would put half the track
                // outside the widget and make it unclickable from above and below.
                let ring_geo = ring_area.as_ref().map(|(r, _)| {
                    let c = r.center();
                    let outer =
                        (r.height() * 0.5 - RING_TRACK_GAP - RING_TRACK_TOL - 3.0).max(20.0);
                    (c.x, c.y, outer)
                });

                // ── Interaction: add lane (the line above the bar IS the button) ─────────────
                if let (Some((rect, resp)), Some(g0)) = (add_lane.as_ref(), grad.clone()) {
                    // ⭐The `+` glyph sits at the right end as the affordance; the LINE is the
                    // target, because "click where you want it" is the whole point — a button
                    // would have to guess the position, which is what `Add stop` already does.
                    let plus_hit = resp
                        .interact_pointer_pos()
                        .is_some_and(|p| p.x > rect.max.x - 18.0);
                    if let (true, Some(p)) = (resp.clicked(), press.or(resp.interact_pointer_pos()))
                    {
                        if count < EDITOR_MAX_STOPS {
                            let mut g = g0.clone();
                            let at = if plus_hit {
                                // The `+` itself has no position, so it splits the widest gap —
                                // the same rule as the `Add stop` button.
                                g.segments
                                    .iter()
                                    .max_by(|a, b| {
                                        (a.right - a.left).total_cmp(&(b.right - b.left))
                                    })
                                    .map(|s| 0.5 * (s.left + s.right))
                                    .unwrap_or(0.5)
                            } else {
                                strip_pos(p.x, x0, w)
                            };
                            if let Some(i) = g.insert_stop(at) {
                                self.store_segments(&g);
                                self.coloring.sel_stop = i;
                                self.coloring.sel_segment =
                                    segment_for_stop(i, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                    }
                    resp.clone().on_hover_text(tr!(app_gradient_add_lane_hover));
                }

                // ── Interaction: the marker lane ────────────────────────────────────────────
                if let (Some((_, resp)), Some(g0)) = (lane.as_ref(), grad.clone()) {
                    let positions = stop_positions(&g0);
                    let n_seg = g0.segments.len();
                    // ⚠`press` for HIT-TESTING (what did the user grab), the live pointer for
                    // POSITION (where are they putting it). Conflating the two is the bug.
                    let hit = press
                        .or_else(|| resp.interact_pointer_pos())
                        .and_then(|p| pick_stop(&positions, p.x, x0, w, CATCH_PX));
                    if resp.drag_started() {
                        self.coloring.drag_stop = hit;
                        // ⭐**A drag that grabbed no marker rotates the whole gradient.** On the bar
                        // it reads as sliding the strip under its own scale; what leaves one end
                        // comes back at the other, because a palette is cycled and the strip is a
                        // ring cut open at the seam.
                        if hit.is_none() {
                            if let Some(p) = press.or_else(|| resp.interact_pointer_pos()) {
                                self.rotate_drag_start(strip_pos(p.x, x0, w));
                            }
                        }
                    }
                    if let (true, Some(i)) = (resp.clicked() || resp.drag_started(), hit) {
                        self.coloring.sel_stop = i;
                        self.coloring.sel_segment = segment_for_stop(i, n_seg);
                    }
                    if let Some(p) = resp.interact_pointer_pos() {
                        // ⭐**Double-click on bare strip inserts a stop there**, kept alongside the
                        // add lane: the lane is the discoverable route, this is the fast one.
                        if resp.double_clicked() && hit.is_none() && count < EDITOR_MAX_STOPS {
                            let mut g = g0.clone();
                            if let Some(i) = g.insert_stop(strip_pos(p.x, x0, w)) {
                                self.store_segments(&g);
                                self.coloring.sel_stop = i;
                                self.coloring.sel_segment =
                                    segment_for_stop(i, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                        if let (true, Some(i)) = (resp.secondary_clicked(), hit) {
                            let mut g = g0.clone();
                            g.remove_stop(i); // a no-op on an end stop, by contract
                            if g.stop_count() < count {
                                self.store_segments(&g);
                                self.coloring.sel_stop =
                                    sel_after_remove(self.coloring.sel_stop, i, g.stop_count());
                                self.coloring.sel_segment =
                                    segment_for_stop(self.coloring.sel_stop, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                        if let (true, Some(i)) = (resp.dragged(), self.coloring.drag_stop) {
                            let mut g = grad.clone().unwrap_or_else(|| g0.clone());
                            g.set_stop_position(i, strip_pos(p.x, x0, w));
                            self.store_segments(&g);
                            grad = self.editable_gradient();
                            changed = true;
                        } else if resp.dragged() && self.coloring.rot_drag.is_some()
                            && self.rotate_drag_to(strip_pos(p.x, x0, w)) {
                                grad = self.editable_gradient();
                                changed = true;
                            }
                    }
                    if resp.drag_stopped() {
                        self.coloring.drag_stop = None;
                        self.coloring.rot_drag = None;
                    }
                    // Arrow-key nudge, only while the strip itself holds focus — the same keys
                    // pan the fractal, and stealing them whenever the window is open would be a
                    // worse bug than the one this fixes.
                    if resp.has_focus() {
                        let (l, r, fine) = ui.input(|i| {
                            (
                                i.key_pressed(egui::Key::ArrowLeft),
                                i.key_pressed(egui::Key::ArrowRight),
                                i.modifiers.shift,
                            )
                        });
                        if l != r {
                            let step = if l { -nudge_step(fine) } else { nudge_step(fine) };
                            let i = self.coloring.sel_stop;
                            if let Some(mut g) = grad.clone() {
                                if let Some((p, _)) = g.stop(i) {
                                    g.set_stop_position(i, p + step);
                                    self.store_segments(&g);
                                    grad = self.editable_gradient();
                                    changed = true;
                                }
                            }
                        }
                    }
                    // The same grab cursor as the ring, for the same reason.
                    if self.coloring.rot_drag.is_some() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    } else if let (true, Some(p)) = (resp.hovered(), ui.ctx().pointer_hover_pos()) {
                        if pick_stop(&positions, p.x, x0, w, CATCH_PX).is_none() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        }
                    }
                    resp.clone().on_hover_text(tr!(app_gradient_strip_hover));
                }

                // ── Interaction: the remove lane (a ⊖ under the selection) ──────────────────
                if let (Some((rect, resp)), Some(g0)) = (rem_lane.as_ref(), grad.clone()) {
                    let i = self.coloring.sel_stop;
                    let removable = i > 0 && i + 1 < count;
                    let at = g0.stop(i).map(|(p, _)| strip_x(p, x0, w));
                    if let (true, true, Some(px), Some(p)) =
                        (resp.clicked(), removable, at, press.or(resp.interact_pointer_pos()))
                    {
                        // ⚠A generous target: the glyph is 7 px across and it tracks a marker the
                        // user may have just dragged, so the click zone is the width of the
                        // marker's own catch radius rather than the drawn circle.
                        if (p.x - px).abs() <= CATCH_PX && rect.contains(p) {
                            let mut g = g0.clone();
                            g.remove_stop(i);
                            if g.stop_count() < count {
                                self.store_segments(&g);
                                self.coloring.sel_stop = sel_after_remove(i, i, g.stop_count());
                                self.coloring.sel_segment =
                                    segment_for_stop(self.coloring.sel_stop, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                    }
                    if removable {
                        resp.clone().on_hover_text(tr!(app_gradient_remove_selected_hover));
                    }
                }

                // ── Interaction: the ring ───────────────────────────────────────────────────
                if let (Some((_, resp)), Some((cx, cy, r)), Some(g0)) =
                    (ring_area.as_ref(), ring_geo, grad.clone())
                {
                    let positions = stop_positions(&g0);
                    let n_seg = g0.segments.len();
                    let hit = press.or_else(|| resp.interact_pointer_pos()).and_then(|p| {
                        pick_stop_ring(&positions, cx, cy, r, p.x, p.y, CATCH_PX + 3.0)
                    });
                    if resp.drag_started() {
                        self.coloring.drag_stop = hit;
                        // ⭐**Grab the ring anywhere but a marker and it spins.** ⚠Tested against
                        // the PRESS ORIGIN, and against the track and the two hole buttons as well
                        // as the markers: those are click targets, and a press that slips a few
                        // pixels off one must do nothing rather than rotate the gradient the user
                        // was trying to add a stop to.
                        if hit.is_none() {
                            if let Some(p) = press.or_else(|| resp.interact_pointer_pos()) {
                                let on_ctl = p.distance(egui::pos2(cx - RING_BTN_DX, cy))
                                    <= RING_BTN_HIT
                                    || p.distance(egui::pos2(cx + RING_BTN_DX, cy)) <= RING_BTN_HIT
                                    || on_ring_track(
                                        cx,
                                        cy,
                                        r + RING_TRACK_GAP,
                                        p.x,
                                        p.y,
                                        RING_TRACK_TOL,
                                    );
                                if !on_ctl {
                                    self.rotate_drag_start(ring_pos(cx, cy, p.x, p.y));
                                }
                            }
                        }
                    }
                    if let (true, Some(i)) = (resp.clicked() || resp.drag_started(), hit) {
                        self.coloring.sel_stop = i;
                        self.coloring.sel_segment = segment_for_stop(i, n_seg);
                    }
                    if let Some(p) = resp.interact_pointer_pos() {
                        let at = ring_pos(cx, cy, p.x, p.y);
                        // ⭐**The ring's add/remove controls.** Before these the only way to add or
                        // remove a stop here was a double-click or a right-click — gestures with
                        // nothing on screen to suggest them, so the ring was a view you could
                        // only rearrange, never build. These mirror the bar exactly: a TRACK you
                        // click at the position you want, and a ⊕/⊖ pair for "somewhere sensible"
                        // and "this one".
                        //
                        // ⚠**Order matters.** The buttons sit inside the hole and the track
                        // outside the markers, so they cannot overlap — but a marker grab must
                        // still be tested before the track, or a marker drawn near it would insert
                        // instead of moving.
                        let btn_plus = egui::pos2(cx - RING_BTN_DX, cy);
                        let btn_minus = egui::pos2(cx + RING_BTN_DX, cy);
                        let on_plus = p.distance(btn_plus) <= RING_BTN_HIT;
                        let on_minus = p.distance(btn_minus) <= RING_BTN_HIT;
                        let on_track = on_ring_track(
                            cx,
                            cy,
                            r + RING_TRACK_GAP,
                            p.x,
                            p.y,
                            RING_TRACK_TOL,
                        );
                        if resp.clicked() && (on_plus || on_track) && count < EDITOR_MAX_STOPS {
                            let mut g = g0.clone();
                            // ⚠The ⊕ has no position of its own — it is a button, not a place —
                            // so it splits the widest segment, the same rule `Add stop` uses.
                            let where_ = if on_plus {
                                g.segments
                                    .iter()
                                    .max_by(|a, b| {
                                        (a.right - a.left).total_cmp(&(b.right - b.left))
                                    })
                                    .map(|s| 0.5 * (s.left + s.right))
                                    .unwrap_or(0.5)
                            } else {
                                at
                            };
                            if let Some(i) = g.insert_stop(where_) {
                                self.store_segments(&g);
                                self.coloring.sel_stop = i;
                                self.coloring.sel_segment =
                                    segment_for_stop(i, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                        if resp.clicked() && on_minus {
                            let i = self.coloring.sel_stop;
                            let mut g = g0.clone();
                            g.remove_stop(i); // a no-op on an end stop, by contract
                            if g.stop_count() < count {
                                self.store_segments(&g);
                                self.coloring.sel_stop = sel_after_remove(i, i, g.stop_count());
                                self.coloring.sel_segment =
                                    segment_for_stop(self.coloring.sel_stop, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                        if resp.clicked() && hit.is_none() && !on_plus && !on_minus && !on_track {
                            if let Some(i) = pick_segment(&positions, at) {
                                self.coloring.sel_segment = i;
                            // ⚠**The stop selection has to follow.** Selecting a segment used to
                            // leave `sel_stop` wherever it was, so the panel could read
                            // "Segment 3 of 10 · 0.001→0.150" over a stop row for stop 1 — a
                            // color belonging to neither end of the segment on screen. Segment
                            // `i`'s left endpoint IS stop `i`.
                            self.coloring.sel_stop = i;
                            }
                        }
                        // ⚠Guarded against the track and the buttons too: a double-click on
                        // the track already inserted once via `clicked()`, and firing again
                        // here would silently add TWO stops for one gesture.
                        if resp.double_clicked()
                            && hit.is_none()
                            && !on_plus
                            && !on_minus
                            && !on_track
                            && count < EDITOR_MAX_STOPS
                        {
                            let mut g = g0.clone();
                            if let Some(i) = g.insert_stop(at) {
                                self.store_segments(&g);
                                self.coloring.sel_stop = i;
                                self.coloring.sel_segment =
                                    segment_for_stop(i, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                        if let (true, Some(i)) = (resp.secondary_clicked(), hit) {
                            let mut g = g0.clone();
                            g.remove_stop(i);
                            if g.stop_count() < count {
                                self.store_segments(&g);
                                self.coloring.sel_stop =
                                    sel_after_remove(self.coloring.sel_stop, i, g.stop_count());
                                self.coloring.sel_segment =
                                    segment_for_stop(self.coloring.sel_stop, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                        if let (true, Some(i)) = (resp.dragged(), self.coloring.drag_stop) {
                            let mut g = grad.clone().unwrap_or_else(|| g0.clone());
                            g.set_stop_position(i, at);
                            self.store_segments(&g);
                            grad = self.editable_gradient();
                            changed = true;
                        } else if resp.dragged() && self.coloring.rot_drag.is_some()
                            && self.rotate_drag_to(at) {
                                grad = self.editable_gradient();
                                changed = true;
                            }
                    }
                    if resp.drag_stopped() {
                        self.coloring.drag_stop = None;
                        self.coloring.rot_drag = None;
                    }
                    // ⭐The cursor is the affordance that says WHERE: an open hand over the band
                    // that rotates, a closed one while it is turning. The curved arrows in the hole
                    // say what the gesture does; without the cursor they would not say where to put
                    // the pointer.
                    if self.coloring.rot_drag.is_some() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    } else if let (true, Some(p)) =
                        (resp.hovered(), ui.ctx().pointer_hover_pos())
                    {
                        let d = p.distance(egui::pos2(cx, cy));
                        let on_band = d <= r + 12.0 && d >= r * 0.55;
                        let on_marker =
                            pick_stop_ring(&stop_positions(&g0), cx, cy, r, p.x, p.y, CATCH_PX + 3.0)
                                .is_some();
                        let on_track =
                            on_ring_track(cx, cy, r + RING_TRACK_GAP, p.x, p.y, RING_TRACK_TOL);
                        if on_band && !on_marker && !on_track {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        }
                    }
                    resp.clone().on_hover_text(tr!(app_gradient_ring_hover));
                }

                // ── Interaction: the ribbon ─────────────────────────────────────────────────
                if let (Some((_, resp)), Some(g0)) = (ribbon.as_ref(), grad.clone()) {
                    if let (true, Some(p)) = (resp.clicked(), resp.interact_pointer_pos()) {
                        // ⚠By CELL, not by position: the cells are equal width, so mapping the
                        // click through `strip_pos` would select whichever segment happens to
                        // cover that fraction of the gradient — not the one under the pointer.
                        if let Some(i) = ribbon_cell(p.x, x0, w, g0.segments.len()) {
                            self.coloring.sel_segment = i;
                            // ⚠**The stop selection has to follow.** Selecting a segment used to
                            // leave `sel_stop` wherever it was, so the panel could read
                            // "Segment 3 of 10 · 0.001→0.150" over a stop row for stop 1 — a
                            // color belonging to neither end of the segment on screen. Segment
                            // `i`'s left endpoint IS stop `i`.
                            self.coloring.sel_stop = i;
                        }
                    }
                }

                // ── Paint ────────────────────────────────────────────────────────────────────
                //
                // ⚠Baked AFTER the interactions above, so an edit this frame shows this frame.
                let lut = self.custom_gradient().bake(fractadyne_color::segment::LUT_SIZE);
                let pr = ui.painter().clone();
                if let Some(rect) = bar {
                    paint_gradient(&pr, rect, &lut);
                    pr.rect_stroke(
                        rect,
                        2.0,
                        egui::Stroke::new(1.0_f32, BRAND_ACCENT),
                        egui::StrokeKind::Inside,
                    );
                    // ⭐⭐**Which span am I editing?** The ribbon highlights the selected cell, but
                    // the ribbon is a row of abstract curves — nothing tied the segment controls to
                    // a PLACE on the gradient, so "Segment 2 of 5 · 0.150→0.400" was a pair of
                    // numbers you had to convert yourself. This is a bracket under that span on the
                    // gradient itself.
                    // ⚠**A bracket, not a wash.** A translucent overlay across the span would
                    // tint the very colors the user is judging. This costs the bottom 3 px of a
                    // 30 px bar — the ring's version sits in clear space and costs nothing — which
                    // is a fair price for the span being readable off the gradient itself.
                    if let Some(seg) = grad
                        .as_ref()
                        .and_then(|g| g.segments.get(self.coloring.sel_segment))
                    {
                        let (a, b) = (strip_x(seg.left, x0, w), strip_x(seg.right, x0, w));
                        let y = rect.max.y - 2.0;
                        let st = egui::Stroke::new(3.0_f32, accent);
                        pr.line_segment([egui::pos2(a, y), egui::pos2(b, y)], st);
                        // End ticks, so a segment narrower than the stroke is still two marks
                        // rather than one dot.
                        for x in [a, b] {
                            pr.line_segment([egui::pos2(x, y), egui::pos2(x, y - 6.0)], st);
                        }
                    }
                }
                if let (Some((rect, _)), Some(g)) = (add_lane.as_ref(), grad.as_ref()) {
                    // The line, a tick under every existing stop (so the lane reads as belonging
                    // to the strip below it), and the ⊕ at the right end.
                    let y = rect.center().y;
                    let right = rect.max.x - 20.0;
                    pr.line_segment(
                        [egui::pos2(rect.min.x, y), egui::pos2(right, y)],
                        egui::Stroke::new(1.0_f32, weak),
                    );
                    for i in 0..g.stop_count() {
                        if let Some((p, _)) = g.stop(i) {
                            let x = strip_x(p, x0, w);
                            pr.line_segment(
                                [egui::pos2(x, y - 3.0), egui::pos2(x, y + 3.0)],
                                egui::Stroke::new(1.0_f32, weak.linear_multiply(0.7)),
                            );
                        }
                    }
                    let c = egui::pos2(rect.max.x - 8.0, y);
                    pr.circle_stroke(c, 6.0, egui::Stroke::new(1.4_f32, accent));
                    pr.line_segment(
                        [egui::pos2(c.x - 3.0, c.y), egui::pos2(c.x + 3.0, c.y)],
                        egui::Stroke::new(1.4_f32, accent),
                    );
                    pr.line_segment(
                        [egui::pos2(c.x, c.y - 3.0), egui::pos2(c.x, c.y + 3.0)],
                        egui::Stroke::new(1.4_f32, accent),
                    );
                }
                if let (Some((rect, _)), Some(g)) = (lane.as_ref(), grad.as_ref()) {
                    let sel = self.coloring.sel_stop;
                    for i in 0..g.stop_count() {
                        let Some((p, rgb)) = g.stop(i) else { continue };
                        let x = strip_x(p, x0, w);
                        let (top, bot) = (rect.min.y, rect.max.y - 2.0);
                        let half = if i == sel { 6.5 } else { 4.5 };
                        // The marker carries the stop's own color, so the strip reads as the
                        // gradient's handles rather than as a row of identical pins.
                        pr.add(egui::Shape::convex_polygon(
                            vec![
                                egui::pos2(x, top),
                                egui::pos2(x - half, bot),
                                egui::pos2(x + half, bot),
                            ],
                            stop_color32(rgb),
                            if i == sel {
                                egui::Stroke::new(2.0_f32, accent)
                            } else {
                                egui::Stroke::new(1.0_f32, weak)
                            },
                        ));
                        // ⭐The stop number the panel names, on the marker itself. ⚠Only for the
                        // SELECTED one: at the 32-stop cap the markers are ~15 px apart and a
                        // number under every one is a row of unreadable digits — the panel says
                        // which stop it means, so the picture only has to answer "where is that
                        // one?".
                        if i == sel {
                            // ⚠BESIDE the marker, not under it: the remove lane's ⊖ tracks the
                            // same x, so a number centered below the triangle lands on top of it.
                            pr.text(
                                egui::pos2(x + half + 2.0, top),
                                egui::Align2::LEFT_TOP,
                                format!("{}", i + 1),
                                egui::FontId::proportional(9.0),
                                accent,
                            );
                        }
                    }
                }
                if let (Some((rect, _)), Some(g)) = (rem_lane.as_ref(), grad.as_ref()) {
                    let i = self.coloring.sel_stop;
                    // ⚠Only for an interior stop. The two ends are pinned by contract, so a ⊖
                    // there would be an offer the editor cannot honor.
                    if i > 0 && i + 1 < count {
                        if let Some((p, _)) = g.stop(i) {
                            let c = egui::pos2(strip_x(p, x0, w), rect.center().y);
                            pr.circle_stroke(c, 6.0, egui::Stroke::new(1.4_f32, accent));
                            pr.line_segment(
                                [egui::pos2(c.x - 3.0, c.y), egui::pos2(c.x + 3.0, c.y)],
                                egui::Stroke::new(1.4_f32, accent),
                            );
                        }
                    }
                }
                if let (Some((rect, _)), Some((cx, cy, outer)), Some(g)) =
                    (ring_area.as_ref(), ring_geo, grad.as_ref())
                {
                    let _ = rect;
                    let inner = outer * 0.60;
                    // ⭐The annulus is drawn as wedges through the SAME `Lut` the GPU fetches
                    // from, exactly like the bar — one sampling path, so the two views cannot
                    // disagree about what the gradient looks like.
                    const WEDGES: usize = 240;
                    for k in 0..WEDGES {
                        let (t0, t1) = (k as f32 / WEDGES as f32, (k + 1) as f32 / WEDGES as f32);
                        let (ax, ay) = ring_point(cx, cy, outer, t0);
                        let (bx, by) = ring_point(cx, cy, outer, t1);
                        let (cx2, cy2) = ring_point(cx, cy, inner, t1);
                        let (dx, dy) = ring_point(cx, cy, inner, t0);
                        pr.add(egui::Shape::convex_polygon(
                            vec![
                                egui::pos2(ax, ay),
                                egui::pos2(bx, by),
                                egui::pos2(cx2, cy2),
                                egui::pos2(dx, dy),
                            ],
                            gradient_preview_color(&lut, 0.5 * (t0 + t1)),
                            egui::Stroke::NONE,
                        ));
                    }
                    pr.circle_stroke(
                        egui::pos2(cx, cy),
                        outer,
                        egui::Stroke::new(1.0_f32, BRAND_ACCENT),
                    );
                    pr.circle_stroke(
                        egui::pos2(cx, cy),
                        inner,
                        egui::Stroke::new(1.0_f32, BRAND_ACCENT),
                    );
                    // ⭐⭐**The seam, marked from OUTSIDE the color.** This is the join a cycled
                    // palette crosses on every sweep and the one thing the bar cannot show: on a
                    // bar the two ends are as far apart as they can be, while in the render they
                    // are adjacent.
                    // ⚠⚠**It used to be drawn straight THROUGH the annulus, covering the very
                    // transition it exists to point at** — the one place on the ring where you
                    // need to see the color is the one place a 1.5 px line was sitting. Now it is
                    // two ticks that stop at the ring's edges, so the join itself is unobstructed
                    // and the eye still knows where to look.
                    for (r0, r1) in [
                        (outer + 2.0, outer + RING_TRACK_GAP - 3.0),
                        (inner - 7.0, inner - 1.5),
                    ] {
                        pr.line_segment(
                            [egui::pos2(cx, cy - r0), egui::pos2(cx, cy - r1)],
                            egui::Stroke::new(1.5_f32, ui.visuals().warn_fg_color),
                        );
                    }
                    // ⭐**The add track** — the ring's answer to the bar's add line. Drawn as a
                    // dotted circle so it reads as a rail rather than as part of the gradient,
                    // with a tick under every existing stop for the same reason the bar's lane
                    // has them: it has to look like it belongs to the ring below it.
                    let track = outer + RING_TRACK_GAP;
                    const TICKS: usize = 96;
                    for k in 0..TICKS {
                        let t = k as f32 / TICKS as f32;
                        let (ax, ay) = ring_point(cx, cy, track, t);
                        let (bx, by) = ring_point(cx, cy, track, t + 0.5 / TICKS as f32);
                        pr.line_segment(
                            [egui::pos2(ax, ay), egui::pos2(bx, by)],
                            egui::Stroke::new(1.0_f32, weak),
                        );
                    }
                    for i in 0..g.stop_count() {
                        if let Some((p, _)) = g.stop(i) {
                            let (ax, ay) = ring_point(cx, cy, track - 3.0, p);
                            let (bx, by) = ring_point(cx, cy, track + 3.0, p);
                            pr.line_segment(
                                [egui::pos2(ax, ay), egui::pos2(bx, by)],
                                egui::Stroke::new(1.0_f32, weak.linear_multiply(0.7)),
                            );
                        }
                    }
                    // ⊕ and ⊖ in the hole. ⚠The hole is the ONE part of a ring that is not a
                    // position, so a button there cannot be mistaken for one — which is why they
                    // are not out on the rim beside the markers.
                    let removable = {
                        let i = self.coloring.sel_stop;
                        i > 0 && i + 1 < count
                    };
                    for (dx, minus, on) in [
                        (-RING_BTN_DX, false, count < EDITOR_MAX_STOPS),
                        (RING_BTN_DX, true, removable),
                    ] {
                        let c = egui::pos2(cx + dx, cy);
                        let col = if on { accent } else { weak.linear_multiply(0.5) };
                        pr.circle_stroke(c, 9.0, egui::Stroke::new(1.4_f32, col));
                        pr.line_segment(
                            [egui::pos2(c.x - 4.5, c.y), egui::pos2(c.x + 4.5, c.y)],
                            egui::Stroke::new(1.4_f32, col),
                        );
                        if !minus {
                            pr.line_segment(
                                [egui::pos2(c.x, c.y - 4.5), egui::pos2(c.x, c.y + 4.5)],
                                egui::Stroke::new(1.4_f32, col),
                            );
                        }
                    }
                    // ⭐⭐**The rotate affordance.** Dragging the ring body spins the gradient, and
                    // a drag on a plain surface advertises nothing — the gesture was invisible
                    // (user, 2026-09-06). Two curved arrows chasing each other round the hole say
                    // "this turns"; the grab cursor on the band says where. ⚠Purely a HINT: it is
                    // not a button, because the thing you drag is the ring itself, and a control
                    // that looked clickable here would compete with the ⊕/⊖ above it.
                    {
                        let hint = weak.linear_multiply(if self.coloring.rot_drag.is_some() {
                            1.0
                        } else {
                            0.6
                        });
                        // ⚠**Below the ⊕/⊖ row, not around it.** The first attempt drew two arcs
                        // circling the middle of the hole and they ran straight through both
                        // buttons — three controls' worth of line art in a 50 px circle. One glyph,
                        // clear of everything, says the same thing.
                        let (gx, gy) = (cx, cy + inner * 0.52);
                        let hr = 8.0_f32;
                        let st = egui::Stroke::new(1.3_f32, hint);
                        let pts: Vec<egui::Pos2> = (0..=26)
                            .map(|k| {
                                let t = 0.10 + 0.80 * (k as f32 / 26.0);
                                let (x, y) = ring_point(gx, gy, hr, t);
                                egui::pos2(x, y)
                            })
                            .collect();
                        let tip = *pts.last().unwrap();
                        let prev = pts[pts.len() - 2];
                        pr.add(egui::Shape::line(pts, st));
                        // Arrowhead: two short barbs off the tangent at the leading end.
                        let (vx, vy) = (tip.x - prev.x, tip.y - prev.y);
                        let n = (vx * vx + vy * vy).sqrt().max(1.0e-3);
                        let (ux, uy) = (vx / n, vy / n);
                        for s in [-1.0_f32, 1.0] {
                            pr.line_segment(
                                [
                                    tip,
                                    egui::pos2(
                                        tip.x - 4.0 * ux + s * 2.8 * uy,
                                        tip.y - 4.0 * uy - s * 2.8 * ux,
                                    ),
                                ],
                                st,
                            );
                        }
                    }
                    // ⭐**The SECTOR being edited**, as an arc just inside the hole's edge —
                    // clean empty space, so the indicator never sits on the color it points at.
                    // Radial ticks close both ends, which is what makes a narrow sector read as a
                    // span rather than as a dash.
                    if let Some(seg) = g.segments.get(self.coloring.sel_segment) {
                        let ar = inner - 4.0;
                        let steps = ((seg.right - seg.left) * 240.0).ceil().max(2.0) as usize;
                        let pts: Vec<egui::Pos2> = (0..=steps)
                            .map(|k| {
                                let t = seg.left
                                    + (seg.right - seg.left) * (k as f32 / steps as f32);
                                let (x, y) = ring_point(cx, cy, ar, t);
                                egui::pos2(x, y)
                            })
                            .collect();
                        let st = egui::Stroke::new(3.0_f32, accent);
                        pr.add(egui::Shape::line(pts, st));
                        for t in [seg.left, seg.right] {
                            let (x0a, y0a) = ring_point(cx, cy, ar - 4.0, t);
                            let (x1a, y1a) = ring_point(cx, cy, ar + 4.0, t);
                            pr.line_segment(
                                [egui::pos2(x0a, y0a), egui::pos2(x1a, y1a)],
                                st,
                            );
                        }
                    }
                    let sel = self.coloring.sel_stop;
                    // ⚠⚠**The last stop is at 1.0 and the first is at 0.0, which on a RING are the
                    // SAME ANGLE.** Drawing both put two triangles exactly on top of each other at
                    // twelve o'clock — and since the seam boundary is structural (the segment list
                    // must cover 0..1, so rotating cuts a new boundary in at the seam), that pile
                    // was a marker that could never move. It read as "the first stop doesn't
                    // rotate" (user, 2026-09-06), when in fact every stop the user placed DOES
                    // rotate and this was the cut arriving underneath them.
                    //
                    // ⭐So the ring draws the seam ONCE, and draws it as what it is: a stop marker
                    // when the seam carries a real color edge — content the user must be able to
                    // see and grab — and the dimmed seam mark when it does not, because then there
                    // is nothing there but the place the list happens to start.
                    // ⚠**Drawing only.** Both indices stay hit-testable, so nothing that was
                    // grabbable stops being grabbable; and the segment panel's Ends row reaches
                    // either color regardless.
                    let seam_is_an_edge = !g.is_seamless();
                    let last = g.stop_count().saturating_sub(1);
                    for i in 0..g.stop_count() {
                        let Some((p, rgb)) = g.stop(i) else { continue };
                        // ⚠**The far end of the seam pair is never drawn** — it is at the same
                        // angle as stop 0, so a second triangle there can only hide behind the
                        // first. When the seam carries a color edge, stop 0's marker is drawn
                        // SPLIT below instead, showing both sides of the join in one shape.
                        if i == last {
                            continue;
                        }
                        let is_seam = i == 0;
                        // Markers point INWARD from just outside the ring, so they never cover the
                        // color they stand for.
                        let (tipx, tipy) = ring_point(cx, cy, outer + 1.0, p);
                        let (b1x, b1y) = ring_point(cx, cy, outer + 10.0, p - 0.012);
                        let (b2x, b2y) = ring_point(cx, cy, outer + 10.0, p + 0.012);
                        let (tip, b1, b2) = (
                            egui::pos2(tipx, tipy),
                            egui::pos2(b1x, b1y),
                            egui::pos2(b2x, b2y),
                        );
                        let stroke = if i == sel {
                            egui::Stroke::new(2.0_f32, accent)
                        } else if is_seam && !seam_is_an_edge {
                            egui::Stroke::new(1.0_f32, weak.linear_multiply(0.55))
                        } else {
                            egui::Stroke::new(1.0_f32, weak)
                        };
                        if is_seam && seam_is_an_edge {
                            // ⭐**A hard edge at the seam, shown as one SPLIT marker.** `b1` is a
                            // hair anticlockwise of the seam — the color ARRIVING at 1.0 — and
                            // `b2` a hair clockwise, the color LEAVING 0.0. Painting the halves
                            // separately is the only way one marker can state a discontinuity, and
                            // a hard edge at the seam is the defect the ring view exists to reveal.
                            let mid = egui::pos2(0.5 * (b1.x + b2.x), 0.5 * (b1.y + b2.y));
                            let arriving = g.stop(last).map(|(_, c)| c).unwrap_or(rgb);
                            pr.add(egui::Shape::convex_polygon(
                                vec![tip, b1, mid],
                                stop_color32(arriving),
                                egui::Stroke::NONE,
                            ));
                            pr.add(egui::Shape::convex_polygon(
                                vec![tip, mid, b2],
                                stop_color32(rgb),
                                egui::Stroke::NONE,
                            ));
                            pr.add(egui::Shape::convex_polygon(
                                vec![tip, b1, b2],
                                egui::Color32::TRANSPARENT,
                                stroke,
                            ));
                        } else {
                            pr.add(egui::Shape::convex_polygon(
                                vec![tip, b1, b2],
                                if is_seam {
                                    // Hollow: the seam is a place, not a color.
                                    egui::Color32::TRANSPARENT
                                } else {
                                    stop_color32(rgb)
                                },
                                stroke,
                            ));
                        }
                    }
                }
                if let (Some((rect, _)), Some(g)) = (ribbon.as_ref(), grad.as_ref()) {
                    let rect = *rect;
                    pr.rect_filled(rect, 2.0, sunken);
                    let cells = g.segments.len().max(1) as f32;
                    for (i, seg) in g.segments.iter().enumerate() {
                        // ⭐Equal width — see `ribbon_cell` for why this deliberately does not
                        // track the gradient's own spacing.
                        let a = x0 + w * (i as f32) / cells;
                        let b = x0 + w * (i as f32 + 1.0) / cells;
                        let cell = egui::Rect::from_min_max(
                            egui::pos2(a, rect.min.y),
                            egui::pos2(b, rect.max.y),
                        );
                        let selected = i == self.coloring.sel_segment;
                        if selected {
                            pr.rect_filled(cell, 0.0, accent.linear_multiply(0.22));
                        }
                        if i > 0 {
                            pr.line_segment(
                                [egui::pos2(a, rect.min.y), egui::pos2(a, rect.max.y)],
                                egui::Stroke::new(1.0_f32, weak.linear_multiply(0.6)),
                            );
                        }
                        // ⚠Below ~5 px a curve is noise; the cell still fills and still selects.
                        // ⭐**The number the panel says.** "Segment 2 of 5" was a label with
                        // nothing on the picture carrying the same 2, so correlating the two meant
                        // counting cells. ⚠Only where it fits: below ~18 px the digits would
                        // overlap the curve they are meant to annotate.
                        if cell.width() >= 18.0 {
                            pr.text(
                                egui::pos2(cell.center().x, cell.min.y + 1.0),
                                egui::Align2::CENTER_TOP,
                                format!("{}", i + 1),
                                egui::FontId::proportional(9.0),
                                if selected { accent } else { weak },
                            );
                        }
                        if cell.width() >= 5.0 {
                            paint_factor_curve(
                                &pr,
                                cell.shrink(2.0),
                                seg,
                                if selected { accent } else { weak },
                                if selected { 1.6 } else { 1.0 },
                                // ⚠A 15 px cell has no room for overshoot headroom, so the
                                // ribbon clamps to 0..1 and the big canvas is where an
                                // overshooting Bézier is actually legible.
                                (0.0, 1.0),
                            );
                        }
                    }
                    pr.rect_stroke(
                        rect,
                        2.0,
                        egui::Stroke::new(1.0_f32, weak),
                        egui::StrokeKind::Inside,
                    );
                }

                if count == 0 {
                    // ⚠A fresh session has no custom gradient, so there is nothing to select.
                    // Saying so beats an empty window — the editor otherwise shows a preview of
                    // the PRESET and no controls, which reads as broken rather than as "you have
                    // not started one yet".
                    ui.label(egui::RichText::new(tr!(app_gradient_empty)).weak().small());
                }
                if count > EDITOR_MAX_STOPS {
                    ui.label(
                        egui::RichText::new(tr!(app_gradient_too_many, count = count))
                            .weak()
                            .small(),
                    );
                }

                // ── The selection: one segment and one stop, at a readable size ──────────────
                if let (true, Some(g)) = (editable, grad.clone()) {
                    let si = self.coloring.sel_segment.min(g.segments.len().saturating_sub(1));
                    let seg = g.segments[si];
                    let mut edit: Option<fractadyne_color::segment::Gradient> = None;
                    ui.add_space(6.0);
                    // Hoisted out of the canvas closure: the controls column beside it
                    // needs the same span.
                    let span = (seg.right - seg.left).max(1.0e-6);
                    // ⭐**Controls above, canvas below and FULL WIDTH.** They were side by
                    // side, which made the canvas a narrow square and pushed the two end
                    // colors under it into a column too tight for their hex values. The
                    // curve is the thing being shaped, so it gets the width.
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(tr!(
                                    app_gradient_segment_heading,
                                    index = si + 1,
                                    total = g.segments.len(),
                                    left = crate::i18n::decimal(seg.left, 3),
                                    right = crate::i18n::decimal(seg.right, 3)
                                ))
                                .strong(),
                            );
                            ui.add_space(3.0);
                            ui.horizontal(|ui| {
                                // ⚠The hover earns its place: GIMP's "Curved" is `pos^(ln 0.5 /
                                // ln mid)`, so at a CENTERED midpoint it is exactly linear and the
                                // canvas draws it lying on the identity line. Without the note
                                // that reads as the picker being broken.
                                ui.label(tr!(app_gradient_curve))
                                    .on_hover_text(tr!(app_gradient_curve_hover));
                                let mut blend = seg.blend.as_u8();
                                // The segment's curve as a function of `0..1`, which is the shape
                                // `fit_to` samples.
                                let shape = |t: f32| seg.factor(seg.left + t * span);
                                egui::ComboBox::from_id_salt("seg_blend")
                                    .width(96.0)
                                    .selected_text(blend_label(blend))
                                    .show_ui(ui, |ui| {
                                        // ⭐**Bézier first, then Linear, then GIMP's other
                                        // four.** The list order is presentation only — the
                                        // NUMBERS are a file format (GIMP's `.ggr` blend types,
                                        // also written into every saved session and the gradient
                                        // library), so they stay 0–5 whatever order they are
                                        // shown in. Bézier leads because it is the one you can
                                        // actually shape; the named curves are presets by
                                        // comparison.
                                        for k in [5u8, 0, 1, 2, 3, 4] {
                                            let r =
                                                ui.selectable_value(&mut blend, k, blend_label(k));
                                            // ⭐⭐**Say HOW approximate before they commit.** The
                                            // fit error runs from 0 (Linear, Curved — they are
                                            // cubics) to ~0.14 (either sphere, whose vertical
                                            // tangent no cubic has). One flat "this is
                                            // approximate" would put those in the same sentence.
                                            if k == 5 && seg.blend.as_u8() != 5 {
                                                let (_, err) =
                                                    fractadyne_color::segment::Blend::fit_with_error(shape);
                                                let err_text = format!("{err:.2}");
                                                r.on_hover_text(if err < 0.005 {
                                                    tr!(app_gradient_bezier_exact_hover)
                                                } else if err > 0.05 {
                                                    tr!(app_gradient_bezier_visible_hover, error = err_text)
                                                } else {
                                                    tr!(app_gradient_bezier_barely_hover, error = err_text)
                                                });
                                            }
                                        }
                                    });
                                if blend != seg.blend.as_u8() {
                                    let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                                    // ⭐Switching TO Bézier FITS the curve that is there rather
                                    // than resetting to a straight line: "make this editable" must
                                    // not also mean "and throw it away".
                                    // ⚠Switching AWAY and back re-fits, so hand-dragged handles do
                                    // not survive a detour through another kind — the parameters
                                    // ride in the `Blend` variant, which a kind 0–4 segment does
                                    // not have. Deterministic, and stated in the doc.
                                    g2.segments[si].blend = if blend == 5 {
                                        fractadyne_color::segment::Blend::Bezier(
                                            fractadyne_color::segment::Blend::fit_to(shape),
                                        )
                                    } else {
                                        fractadyne_color::segment::Blend::from_u8(blend)
                                    };
                                    edit = Some(g2);
                                }
                                // ⚠No row break: Curve, Space and the third control share
                                // ONE line. Three half-empty rows above a full-width canvas
                                // wasted the height the canvas wanted.
                                ui.add_space(6.0);
                                ui.label(tr!(app_gradient_space));
                                let mut space = seg.space.as_u8();
                                egui::ComboBox::from_id_salt("seg_space")
                                    .width(96.0)
                                    .selected_text(space_label(space))
                                    .show_ui(ui, |ui| {
                                        for k in 0..3u8 {
                                            ui.selectable_value(&mut space, k, space_label(k));
                                        }
                                    });
                                if space != seg.space.as_u8() {
                                    let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                                    g2.segments[si].space =
                                        fractadyne_color::segment::Space::from_u8(space);
                                    edit = Some(g2);
                                }
                                ui.add_space(6.0);
                            // ⭐⭐**Kind 5 has no midpoint row, because kind 5 IGNORES `mid`**
                            // (§9.4 decision 1) — the handles already say where the curve reaches
                            // halfway. Leaving a live-looking control that changed nothing would
                            // be the "UI responds, picture does not" failure this codebase has
                            // already been bitten by twice. The stored value is untouched, so
                            // switching back to kinds 0–4 restores it.
                            if let fractadyne_color::segment::Blend::Bezier(p) = seg.blend {
                                    ui.label(tr!(app_gradient_ease))
                                        .on_hover_text(tr!(app_gradient_ease_hover));
                                    for (name, np) in [
                                        (tr!(app_gradient_ease_linear), fractadyne_color::segment::BEZIER_IDENTITY),
                                        (tr!(app_gradient_ease_in), [0.42, 0.0, 1.0, 1.0]),
                                        (tr!(app_gradient_ease_out), [0.0, 0.0, 0.58, 1.0]),
                                        (tr!(app_gradient_ease_in_out), [0.42, 0.0, 0.58, 1.0]),
                                    ] {
                                        if ui.selectable_label(p == np, name).clicked() {
                                            let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                                            g2.segments[si].blend =
                                                fractadyne_color::segment::Blend::Bezier(np);
                                            edit = Some(g2);
                                        }
                                    }
                            } else {
                                ui.label(tr!(app_gradient_midpoint));
                                // ⚠A FRACTION of the segment (GIMP semantics), not an absolute
                                // position — the same number the ring on the canvas moves.
                                let mut frac = ((seg.mid - seg.left) / span).clamp(0.0, 1.0);
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut frac)
                                            .speed(0.005)
                                            .range(0.02..=0.98)
                                            .fixed_decimals(2),
                                    )
                                    .on_hover_text(tr!(app_gradient_midpoint_hover))
                                    .changed()
                                {
                                    let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                                    g2.segments[si].mid =
                                        seg.left + frac.clamp(0.02, 0.98) * span;
                                    edit = Some(g2);
                                }
                                if ui
                                    .button(tr!(app_gradient_centre))
                                    .on_hover_text(tr!(app_gradient_centre_hover))
                                    .clicked()
                                {
                                    let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                                    g2.segments[si].mid = seg.left + 0.5 * span;
                                    edit = Some(g2);
                                }
                            }
                            });
                            // ⭐⭐The trap a user cannot see coming: an HSV segment with an
                            // unsaturated endpoint sweeps the WHOLE wheel, because a gray has no
                            // hue to start from. Measured: black → red goes through green.
                            if seg.hue_undefined_endpoint() {
                                ui.label(
                                    egui::RichText::new(tr!(app_gradient_no_hue))
                                        .color(ui.visuals().warn_fg_color)
                                        .small(),
                                )
                                .on_hover_text(tr!(app_gradient_no_hue_hover));
                            }
                        });
                    ui.add_space(4.0);
                      ui.vertical(|ui| {
                        // ⭐Full width of the editor, fixed height. The curve is the thing
                        // being shaped, so it gets the room; the ends row below inherits the
                        // same width, which puts the two colors genuinely at the two ends.
                        let cw = ui.available_width();
                        let (crect, cresp) = ui.allocate_exact_size(
                            egui::vec2(cw, CANVAS),
                            egui::Sense::click_and_drag(),
                        );
                        let inner = crect.shrink(7.0);
                        let curve = egui::Rect::from_min_max(
                            inner.min,
                            egui::pos2(inner.max.x, inner.max.y - 14.0),
                        );
                        let pr = ui.painter().clone();
                        pr.rect_filled(crect, 3.0, sunken);
                        pr.rect_stroke(
                            crect,
                            3.0,
                            egui::Stroke::new(1.0_f32, weak),
                            egui::StrokeKind::Inside,
                        );
                        let yr = curve_y_range(seg.blend);
                        let bez = match seg.blend {
                            fractadyne_color::segment::Blend::Bezier(p) => Some(p),
                            _ => None,
                        };
                        // The identity line: without it "Curved" and "Sine" are two arcs with
                        // nothing to be curved AGAINST.
                        pr.line_segment(
                            [
                                egui::pos2(curve.min.x, curve_y(curve, yr, 0.0)),
                                egui::pos2(curve.max.x, curve_y(curve, yr, 1.0)),
                            ],
                            egui::Stroke::new(1.0_f32, weak.linear_multiply(0.45)),
                        );
                        // ⚠With headroom on, 0 and 1 are no longer the box edges — so they need
                        // drawing, or an overshooting curve has nothing to be over.
                        if bez.is_some() {
                            for v in [0.0_f32, 1.0] {
                                let y = curve_y(curve, yr, v);
                                pr.line_segment(
                                    [egui::pos2(curve.min.x, y), egui::pos2(curve.max.x, y)],
                                    egui::Stroke::new(1.0_f32, weak.linear_multiply(0.35)),
                                );
                            }
                        }
                        paint_factor_curve(&pr, curve, &seg, accent, 2.0, yr);
                        // ⭐**The consequence, not only the shape**: this segment's own colors
                        // under its own curve. It is where the HSV-from-a-gray sweep stops being
                        // a warning and becomes something the user can see — a black → red
                        // segment reads visibly green in the middle.
                        let bar = egui::Rect::from_min_max(
                            egui::pos2(curve.min.x, inner.max.y - 10.0),
                            egui::pos2(curve.max.x, inner.max.y),
                        );
                        let steps = bar.width().ceil().max(1.0) as usize;
                        for s in 0..steps {
                            let u = s as f32 / steps as f32;
                            let c = g.eval(seg.left + u * span);
                            let x = bar.min.x + u * bar.width();
                            pr.line_segment(
                                [egui::pos2(x, bar.min.y), egui::pos2(x, bar.max.y)],
                                egui::Stroke::new(1.5_f32, stop_color32([c[0], c[1], c[2]])),
                            );
                        }
                        // ⭐⭐**P4′: for kind 5 the canvas carries two control points that move in
                        // X AND Y.** That is the whole difference from a midpoint, which is a
                        // one-dimensional quantity by construction — it says *when* the blend
                        // reaches halfway, and no amount of dragging it up or down can mean
                        // anything. A handle with two degrees of freedom changes the SHAPE.
                        let handle_pos = |p: [f32; 4], k: usize| {
                            egui::pos2(
                                curve.min.x + p[k * 2].clamp(0.0, 1.0) * curve.width(),
                                curve_y(curve, yr, p[k * 2 + 1]),
                            )
                        };
                        if let Some(p) = bez {
                            // Each handle tethered to the endpoint it belongs to, the way every
                            // curve editor draws them — without the tether the two dots are
                            // unattributed and the curve looks like it has four control points.
                            for (k, anchor) in [(0usize, 0.0_f32), (1, 1.0)] {
                                let a = egui::pos2(
                                    curve.min.x + anchor * curve.width(),
                                    curve_y(curve, yr, anchor),
                                );
                                let h = handle_pos(p, k);
                                pr.line_segment([a, h], egui::Stroke::new(1.0_f32, weak));
                                pr.circle(h, 5.0, sunken, egui::Stroke::new(2.0_f32, accent));
                            }
                        } else {
                            // The midpoint, as a ring ON the curve. ⚠It rides at `factor(mid)`,
                            // not at 0.5 — a sphere-increasing segment reads 0.866 there, and
                            // putting the ring at the halfway height would draw it off its own
                            // curve.
                            let frac = ((seg.mid - seg.left) / span).clamp(0.0, 1.0);
                            pr.circle(
                                egui::pos2(
                                    curve.min.x + frac * curve.width(),
                                    curve_y(curve, yr, seg.factor(seg.mid)),
                                ),
                                5.0,
                                sunken,
                                egui::Stroke::new(2.0_f32, accent),
                            );
                        }
                        // ⚠**Latched on the PRESS ORIGIN**, for the same reason the stop markers
                        // are: `drag_started` fires only after the pointer has already moved, so
                        // hit-testing where it currently is grabs the other handle — or neither,
                        // which is what "the drag point gets stuck" looked like.
                        if cresp.drag_started() {
                            self.coloring.drag_handle = bez.and_then(|p| {
                                let at = press.or_else(|| cresp.interact_pointer_pos())?;
                                let (d0, d1) =
                                    (at.distance(handle_pos(p, 0)), at.distance(handle_pos(p, 1)));
                                let k = usize::from(d1 < d0);
                                (d0.min(d1) <= 14.0).then_some(k as u8)
                            });
                        }
                        if cresp.drag_stopped() {
                            self.coloring.drag_handle = None;
                        }
                        if let (true, Some(at)) = (cresp.dragged(), cresp.interact_pointer_pos()) {
                            let mut g2 = g.clone();
                            match (bez, self.coloring.drag_handle) {
                                (Some(mut p), Some(k)) => {
                                    let k = usize::from(k);
                                    // ⚠x is clamped to 0..1 because x(u) must stay monotone for
                                    // the ease to be a function at all; y is deliberately free
                                    // within the box, and the COLOR is what gets clamped.
                                    p[k * 2] = ((at.x - curve.min.x) / curve.width().max(1.0))
                                        .clamp(0.0, 1.0);
                                    p[k * 2 + 1] = curve_value(curve, yr, at.y);
                                    g2.segments[si].blend =
                                        fractadyne_color::segment::Blend::Bezier(p);
                                    edit = Some(g2);
                                }
                                (None, _) => {
                                    let f = ((at.x - curve.min.x) / curve.width().max(1.0))
                                        .clamp(0.02, 0.98);
                                    g2.segments[si].mid = seg.left + f * span;
                                    edit = Some(g2);
                                }
                                _ => {}
                            }
                        }
                        // ⭐⭐**The two end colors sit AT the two ends**, under the canvas whose
                        // x-axis IS this segment: start under the left edge, end under the right,
                        // flanking the strip of the segment's own colors. They were previously a
                        // row in the controls column to the RIGHT of the canvas, so "start" and
                        // "end" were both to the right of the thing they were the ends OF — the
                        // labels carried the whole meaning and the layout argued against them.
                        // ⭐⭐**Both ends carry all three notations**, the same 0–255 / 0–1 / hex
                        // the color picker shows — a value should not change form depending on
                        // which surface you read it from.
                        // ⚠A COLUMN each rather than one long row: 0–255 and 0–1 and hex side by
                        // side is ~420 px per color, and two of those do not fit a 480 px editor.
                        // Stacked, each end is ~200 px and both fit with room between them.
                        ui.horizontal_top(|ui| {
                            for (k, tip, right) in [
                                (si, tr!(app_gradient_segment_start_hover), false),
                                (si + 1, tr!(app_gradient_segment_end_hover), true),
                            ] {
                                // The second column is pushed to the far edge, so the gap between
                                // them is the segment, not a spacing constant.
                                if right {
                                    ui.add_space((ui.available_width() - 206.0).max(0.0));
                                }
                                let Some((_, rgb)) = g.stop(k) else { continue };
                                let mut out: Option<[f32; 3]> = None;
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.horizontal(|ui| {
                                        let id = egui::Id::new(if right {
                                            "seg_end_hi"
                                        } else {
                                            "seg_end_lo"
                                        });
                                        out = color_field(ui, id, rgb, &tip, 74.0);
                                    });
                                    let b = rgb_bytes(rgb);
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{:>3} {:>3} {:>3}",
                                            b[0], b[1], b[2]
                                        ))
                                        .monospace()
                                        .weak()
                                        .small(),
                                    )
                                    .on_hover_text(tr!(app_gradient_bytes_hover));
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{:.3} {:.3} {:.3}",
                                            rgb[0], rgb[1], rgb[2]
                                        ))
                                        .monospace()
                                        .weak()
                                        .small(),
                                    )
                                    .on_hover_text(tr!(app_gradient_floats_hover));
                                });
                                if let Some(c) = out {
                                    let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                                    g2.set_stop_color(k, c);
                                    edit = Some(g2);
                                }
                            }
                        });
                        cresp.on_hover_text(if bez.is_some() {
                            tr!(app_gradient_canvas_bezier_hover)
                        } else {
                            tr!(app_gradient_canvas_hover)
                        });
                      });

                    // The selected STOP — one row, where there used to be one row per stop.
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let i = self.coloring.sel_stop.min(count - 1);
                        ui.label(
                            egui::RichText::new(tr!(app_gradient_stop_heading, index = i + 1, total = count))
                                .strong(),
                        );
                        let Some((pos0, rgb0)) = g.stop(i) else { return };
                        // ⭐Through the same helper the segment's two ends use, so all three
                        // color editors in this window share one picker and one hex field.
                        // ⚠A STABLE id, not `ui.id()`-derived: the popup's state has to survive
                        // layout changes, and a fixed one is also what lets `--uitest` open it.
                        if let Some(c) = color_field(
                            ui,
                            egui::Id::new("stop_color"),
                            rgb0,
                            &tr!(app_gradient_stop_color_hover),
                            72.0,
                        ) {
                            let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                            g2.set_stop_color(i, c);
                            edit = Some(g2);
                        }
                        // ⚠The hex field that used to sit here is gone: `color_field` above
                        // now draws the swatch AND the hex together, and leaving this one
                        // behind put the same value on screen twice.
                        let [r8, g8, b8] = rgb_bytes(rgb0);
                        ui.label(
                            egui::RichText::new(format!("{r8:>3} {g8:>3} {b8:>3}")).monospace(),
                        )
                        .on_hover_text(tr!(app_gradient_stop_bytes_hover));
                        // ⭐**The eyedropper reaches the WHOLE SCREEN, not just this window.** The
                        // colors people want in a fractal palette come from a photograph, another
                        // fractal program, a palette on a web page — restricting it to our own
                        // window would make it a novelty.
                        let can_pick = crate::eyedropper::supported();
                        let pick_btn = ui.add_enabled(
                            can_pick,
                            egui::Button::new(format!("{} {}", crate::icons::PICK, tr!(app_gradient_pick))),
                        );
                        if let Some(why) = crate::eyedropper::unsupported_reason() {
                            pick_btn.clone().on_disabled_hover_text(why);
                        }
                        if pick_btn
                            .on_hover_text(tr!(app_gradient_pick_hover))
                            .clicked()
                        {
                            self.coloring.eyedrop = Some(crate::eyedropper::Pick::default());
                        }
                        // ⚠The end stops are pinned: a gradient covers 0..1 by contract, and one
                        // that stopped short would render a flat clamp instead of the color the
                        // user put there. Shown disabled rather than hidden so the row still reads.
                        let movable = i > 0 && i + 1 < count;
                        let mut pos = pos0;
                        if ui
                            .add_enabled(
                                movable,
                                egui::DragValue::new(&mut pos)
                                    .speed(0.002)
                                    .range(0.0..=1.0)
                                    .fixed_decimals(3)
                                    .prefix(format!("{} ", tr!(app_gradient_stop_pos))),
                            )
                            .changed()
                        {
                            let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                            g2.set_stop_position(i, pos);
                            edit = Some(g2);
                        }
                        // ⭐The numeric route is not a convenience. At 32 stops the markers sit
                        // ~15 px apart, so the last few thousandths of a position are simply not
                        // addressable by dragging one.
                        let fine = ui.input(|inp| inp.modifiers.shift);
                        for (label, dir) in [("◂", -1.0_f32), ("▸", 1.0_f32)] {
                            if ui
                                .add_enabled(movable, egui::Button::new(label))
                                .on_hover_text(tr!(app_gradient_nudge_hover))
                                .clicked()
                            {
                                let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                                g2.set_stop_position(i, pos0 + dir * nudge_step(fine));
                                edit = Some(g2);
                            }
                        }
                        if ui
                            .add_enabled(
                                movable,
                                egui::Button::new(format!("{} {}", crate::icons::CLOSE, tr!(app_gradient_remove))),
                            )
                            .on_hover_text(tr!(app_gradient_remove_hover))
                            .clicked()
                        {
                            let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                            g2.remove_stop(i);
                            self.coloring.sel_stop = sel_after_remove(i, i, g2.stop_count());
                            self.coloring.sel_segment =
                                segment_for_stop(self.coloring.sel_stop, g2.segments.len());
                            edit = Some(g2);
                        }
                    });

                    if let Some(g2) = edit {
                        self.store_segments(&g2);
                        changed = true;
                    }
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if editable
                        && count < EDITOR_MAX_STOPS
                        && ui
                            .button(format!("{} {}", crate::icons::ADD, tr!(app_gradient_add_stop)))
                            .on_hover_text(tr!(app_gradient_add_stop_hover))
                            .clicked()
                    {
                        // ⭐Through the SEGMENT op: splitting preserves the blend and color space
                        // of the segment it lands in, and on a linear one leaves the picture
                        // untouched — adding a handle, nothing else.
                        // ⚠Split the WIDEST segment rather than a fixed 0.5: a fixed position lands
                        // on an existing boundary once one is there and the button then silently
                        // does nothing, and the widest gap is where another stop is most useful.
                        if let Some(mut g) = self.editable_gradient() {
                            let at = g
                                .segments
                                .iter()
                                .max_by(|a, b| (a.right - a.left).total_cmp(&(b.right - b.left)))
                                .map(|s| 0.5 * (s.left + s.right));
                            if let Some(i) = at.and_then(|at| g.insert_stop(at)) {
                                self.store_segments(&g);
                                // Select what was just made — otherwise the button appears to do
                                // nothing but move a marker somewhere the controls do not point.
                                self.coloring.sel_stop = i;
                                self.coloring.sel_segment =
                                    segment_for_stop(i, g.segments.len());
                                changed = true;
                            }
                        }
                    }
                    if !editable && count == 0 {
                        // No custom gradient yet — seed one exactly as the old editor did, so
                        // "Add stop" on a fresh session still starts a palette.
                        if ui.button(format!("{} {}", crate::icons::ADD, tr!(app_gradient_add_stop))).clicked() {
                            self.coloring.custom_palette.push([0.5, 1.0, 1.0, 1.0]);
                            self.coloring.custom_palette_flat = false;
                            self.rebuild_segments_from_palette();
                            changed = true;
                        }
                    }
                    ui.menu_button(format!("{} {}", crate::icons::COPY, tr!(app_gradient_copy_preset)), |ui| {
                        for (i, p) in fractadyne_color::PRESETS.iter().enumerate() {
                            if ui.button(p.name).clicked() {
                                self.coloring.custom_palette = self.preset_as_stops(i);
                                self.coloring.custom_palette_flat = false;
                                self.rebuild_segments_from_palette();
                                self.coloring.sel_stop = 0;
                                self.coloring.sel_segment = 0;
                                changed = true;
                                ui.close_menu();
                            }
                        }
                    });
                    ui.toggle_value(
                        &mut self.coloring.paste_open,
                        format!("{} {}", crate::icons::PASTE, tr!(app_gradient_paste)),
                    )
                    .on_hover_text(tr!(app_gradient_paste_hover));
                    // ⭐Four import buttons in a row used to set the window's width all by
                    // themselves. They are file tasks, not editing tasks, so they collapse behind
                    // one menu the way "Copy preset…" already does.
                    // ⭐**Save to a FILE, beside the library.** The library keeps a gradient for
                    // this machine; a `.ggr` is the copy you can send someone, back up, or open in
                    // GIMP. Both are "save", so they sit together.
                    if ui
                        .button(format!("{} {}", crate::icons::SAVE, tr!(app_gradient_save_ggr)))
                        .on_hover_text(tr!(app_gradient_save_ggr_hover))
                        .clicked()
                    {
                        changed |= self.export_ggr_palette();
                    }
                    ui.menu_button(format!("{} {} ▾", crate::icons::IMPORT, tr!(app_gradient_import)), |ui| {
                        if ui
                            .button(format!("{} .map…", crate::icons::IMPORT))
                            .on_hover_text(tr!(app_gradient_import_map_hover))
                            .clicked()
                        {
                            changed |= self.import_map_palette();
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{} .ugr…", crate::icons::IMPORT))
                            .on_hover_text(tr!(app_gradient_import_ugr_hover))
                            .clicked()
                        {
                            changed |= self.import_ugr_palette();
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{} .ggr…", crate::icons::IMPORT))
                            .on_hover_text(tr!(app_gradient_import_ggr_hover))
                            .clicked()
                        {
                            changed |= self.import_ggr_palette();
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{} .ase…", crate::icons::IMPORT))
                            .on_hover_text(tr!(app_gradient_import_ase_hover))
                            .clicked()
                        {
                            changed |= self.import_ase_palette();
                            ui.close_menu();
                        }
                    });
                });

                // ── The gradient library: name, Save, the saved list, and Cancel ─────────────
                //
                // ⭐**Saved as SEGMENTS** (`SavedGradient`), never as stops — a stop list cannot
                // hold a midpoint, a blend curve or a hue sweep, so saving one would flatten
                // exactly the gradients worth keeping.
                ui.add_space(4.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(tr!(app_gradient_name));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.coloring.gradient_name)
                            .desired_width(150.0)
                            .hint_text(tr!(app_gradient_name_hint)),
                    );
                    let name = self.coloring.gradient_name.trim().to_string();
                    let can_save = !name.is_empty() && !self.coloring.custom_segments.is_empty();
                    let overwrites = self.saved_gradients.iter().any(|g| g.name == name);
                    let save = ui
                        .add_enabled(
                            can_save,
                            egui::Button::new(if overwrites {
                                tr!(app_gradient_update)
                            } else {
                                tr!(app_gradient_save)
                            }),
                        )
                        .on_hover_text(tr!(app_gradient_save_hover));
                    // ⛔egui shows `on_hover_text` only on an ENABLED widget: the reason a grayed-out
                    // Save gives is its own (it was chosen inside `on_hover_text` and never showed).
                    let save = if name.is_empty() {
                        save.on_disabled_hover_text(tr!(app_gradient_save_needs_name_hover))
                    } else {
                        save
                    };
                    if save.clicked() {
                        self.save_gradient_as(&name);
                    }
                    let saved_label = tr!(app_gradient_saved_menu, count = self.saved_gradients.len());
                    ui.menu_button(format!("{saved_label} ▾"), |ui| {
                        if self.saved_gradients.is_empty() {
                            ui.label(egui::RichText::new(tr!(app_gradient_nothing_saved)).weak().small());
                        }
                        let mut load: Option<usize> = None;
                        let mut drop: Option<usize> = None;
                        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                            for (i, sg) in self.saved_gradients.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    // Each row previews itself — a name says nothing about what a
                                    // gradient looks like, the lesson the `.ugr` picker already
                                    // learned.
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(84.0, 14.0),
                                        egui::Sense::click(),
                                    );
                                    let g = segments_to_gradient(&sg.name, &sg.segment);
                                    paint_gradient(
                                        &ui.painter_at(rect),
                                        rect,
                                        &g.bake(fractadyne_color::segment::LUT_SIZE),
                                    );
                                    if resp.clicked() || ui.selectable_label(false, &sg.name).clicked() {
                                        load = Some(i);
                                    }
                                    if ui
                                        .small_button(crate::icons::CLOSE)
                                        .on_hover_text(tr!(app_gradient_delete_saved_hover))
                                        .clicked()
                                    {
                                        drop = Some(i);
                                    }
                                });
                            }
                        });
                        if let Some(i) = load {
                            self.apply_saved_gradient(i);
                            changed = true;
                            ui.close_menu();
                        }
                        if let Some(i) = drop {
                            self.saved_gradients.remove(i);
                            self.save_gradient_library();
                        }
                    });
                });

                // ⚠**Gated on the CONTENT, not on "has segments".** Before P3′ this fired whenever
                // `custom_segments` was non-empty — which meant "came from a `.ggr`" only until P1
                // made the editor segment-native. After P1 every custom gradient has segments, so
                // a gradient the user had just copied from a preset advertised midpoints and blend
                // curves it did not have, and offered to convert it into what it already was. The
                // screenshot in the P3′ uitest bundle is what made it visible.
                let rich = grad.as_ref().is_some_and(|g| !g.is_stop_expressible());
                if rich {
                    ui.add_space(4.0);
                    // ⚠Deliberately NOT inside a `ui.horizontal`. A horizontal layout sets egui's
                    // wrap mode to Extend, so a label in one never wraps — it just makes the window
                    // wider, which is how a single sentence of copy came to set the editor's width
                    // despite the cap above.
                    ui.label(
                        egui::RichText::new(tr!(
                            app_gradient_rich,
                            count = self.coloring.custom_segments.len()
                        ))
                        .weak()
                        .small(),
                    );
                    if ui
                        .button(tr!(app_gradient_convert))
                        .on_hover_text(tr!(app_gradient_convert_hover))
                        .clicked()
                    {
                        // ⚠Flatten to a plain stop list and rebuild: after P1 the segments ARE the
                        // gradient, so clearing them alone would leave nothing to render. This is
                        // the LEGACY path now, and it still states what it discards.
                        self.coloring.custom_palette_flat = false;
                        self.rebuild_segments_from_palette();
                        changed = true;
                    }
                }

                // ⭐The `.ugr` picker. A .ugr holds MANY named gradients, so import shows a list
                // rather than choosing for the user. Each row previews itself, because a name like
                // "blatte10" says nothing about what the gradient looks like.
                if !self.coloring.ugr_choices.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(tr!(
                                app_gradient_ugr_list,
                                count = self.coloring.ugr_choices.len(),
                                file = self.coloring.ugr_file.as_str()
                            ))
                            .weak()
                            .small(),
                        );
                        if crate::theme::cancel_button(ui, &tr!(app_gradient_close_list)).clicked() {
                            self.coloring.ugr_choices.clear();
                        }
                    });
                    let mut pick: Option<usize> = None;
                    egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        for (i, g) in self.coloring.ugr_choices.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(90.0, 14.0),
                                    egui::Sense::click(),
                                );
                                let lut = g.to_gradient().bake(fractadyne_color::segment::LUT_SIZE);
                                paint_gradient(&ui.painter_at(rect), rect, &lut);
                                if resp.clicked() {
                                    pick = Some(i);
                                }
                                let label = g.title.as_deref().unwrap_or(&g.name);
                                if ui.selectable_label(false, label).clicked() {
                                    pick = Some(i);
                                }
                            });
                        }
                    });
                    if let Some(i) = pick {
                        let g = self.coloring.ugr_choices[i].clone();
                        self.apply_ugr_gradient(&g);
                        self.coloring.paste_msg = Some(tr!(
                            app_gradient_ugr_imported,
                            name = g.title.as_deref().unwrap_or(&g.name),
                            file = self.coloring.ugr_file.as_str()
                        ));
                        self.coloring.ugr_choices.clear();
                        changed = true;
                    }
                }
                // ⭐**Seamless: hold the end equal to the start**, so a cycled palette has no
                // hard edge where it wraps. A MODE and not a one-shot button: applying it once and
                // walking away would let the very next edit to the first stop re-open the seam
                // without saying so, which is the failure the ring view exists to make visible.
                if let Some(g) = self.editable_gradient() {
                    let was = self.coloring.seamless;
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.coloring.seamless, tr!(app_gradient_seamless))
                            .on_hover_text(tr!(app_gradient_seamless_hover));
                        // ⚠Only when it is OFF and there is a seam: with the box ticked there is
                        // nothing to report, and reporting it anyway would train the eye to ignore
                        // the line.
                        if !self.coloring.seamless && !g.is_seamless() {
                            ui.label(
                                egui::RichText::new(tr!(app_gradient_ends_differ))
                                    .color(ui.visuals().warn_fg_color)
                                    .small(),
                            )
                            .on_hover_text(tr!(app_gradient_ends_differ_hover));
                        }
                    });
                    // Applied on the frame it is switched on AND on every frame after, since an
                    // edit to the first stop moves the target the last one has to match.
                    if self.coloring.seamless && (!was || !g.is_seamless()) {
                        let mut g2 = g.clone();
                        g2.make_seamless();
                        self.store_segments(&g2);
                        changed = true;
                    }
                }
                // ⭐⭐The one control that decides whether an imported `.map` looks like Fractint.
                // The format is a lookup table indexed by iteration count with NO blending between
                // entries, and the hard steps that produces are the classic look - so import sets
                // this, and clearing it is a deliberate choice to smooth the same colors instead.
                if ui
                    .checkbox(&mut self.coloring.custom_palette_flat, tr!(app_gradient_hard_bands))
                    .on_hover_text(tr!(app_gradient_hard_bands_hover))
                    .changed()
                {
                    // ⚠**Must REBUILD.** Since P1 the segments are what renders, so flipping the
                    // flag alone would move the checkbox and nothing else — the exact "UI responds,
                    // picture does not" failure the source-of-truth change was meant to end.
                    self.rebuild_segments_from_palette();
                    changed = true;
                }

                // Paste-a-palette. The cheapest possible bridge to the existing palette cultures:
                // no file format to agree on, no dialog, and it covers "I found a palette on the
                // web" as well as pasting the body of a Fractint/KF `.map`.
                if self.coloring.paste_open {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(tr!(app_gradient_paste_intro)).weak().small());
                    ui.add(
                        egui::TextEdit::multiline(&mut self.coloring.paste_text)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            // i18n: keep (colors in hex, an example of what to paste)
                            .hint_text("#000000, #8b1a1a, #ff8800, #ffe6b3"),
                    );
                    ui.horizontal(|ui| {
                        if crate::theme::confirm_button(ui, &tr!(app_gradient_apply)).clicked() {
                            match fractadyne_color::parse_palette_text(&self.coloring.paste_text) {
                                Ok(colors) => {
                                    let got = colors.len();
                                    // ⭐**Barely any resampling any more.** This used to throw
                                    // away everything past the EIGHTH color, because that is what
                                    // the GPU uniform carried; the LUT bake lifted that ceiling, so
                                    // a pasted 256-entry `.map` body now arrives whole.
                                    let used =
                                        fractadyne_color::resample_colors(&colors, PASTE_MAX_COLORS);
                                    // Spread the imported colors evenly; a single color becomes
                                    // one stop at 0 rather than dividing by zero.
                                    let n = used.len();
                                    self.coloring.custom_palette = used
                                        .iter()
                                        .enumerate()
                                        .map(|(i, c)| {
                                            let pos = if n > 1 {
                                                i as f32 / (n - 1) as f32
                                            } else {
                                                0.0
                                            };
                                            [pos, c[0], c[1], c[2]]
                                        })
                                        .collect();
                                    self.coloring.custom_palette_flat = false;
                                    self.rebuild_segments_from_palette();
                                    self.coloring.paste_msg = Some(if got > n {
                                        tr!(
                                            app_gradient_paste_imported_some,
                                            used = n,
                                            total = got,
                                            limit = PASTE_MAX_COLORS
                                        )
                                    } else {
                                        tr!(app_gradient_paste_imported, count = n)
                                    });
                                    changed = true;
                                }
                                Err(e) => {
                                    self.coloring.paste_msg =
                                        Some(tr!(app_gradient_paste_unreadable, error = e.to_string()))
                                }
                            }
                        }
                        if ui.button(tr!(app_gradient_clear)).clicked() {
                            self.coloring.paste_text.clear();
                            self.coloring.paste_msg = None;
                        }
                    });
                    if let Some(m) = &self.coloring.paste_msg {
                        ui.label(egui::RichText::new(m).weak().small());
                    }
                }
                let n = self.coloring.custom_palette.len();
                ui.label(
                    egui::RichText::new(if self.coloring.custom_palette_flat {
                        tr!(app_gradient_bands_hint, count = n)
                    } else {
                        // ⚠The old copy here said positions "may overlap; they're sorted
                        // automatically", which described the flat stop list the editor used to
                        // own. Since P1 the stops ARE segment boundaries — already ordered, and a
                        // duplicate position is a deliberate hard edge, not a mess to tidy. The
                        // space is better spent on the interactions that have no other label —
                        // and those differ between the two views, so the hint has to as well
                        // rather than telling a ring user to click a strip that is not there.
                        if self.coloring.ring_view {
                            tr!(app_gradient_ring_hint, count = n)
                        } else {
                            tr!(app_gradient_bar_hint, count = n)
                        }
                    })
                    .weak()
                    .small(),
                );

                });

                // ⭐⭐**The action row is the LAST thing in the window, and it was not.**
                // OK and Cancel sat in the middle of the editor with the rich-gradient
                // notice, the bands checkbox, the paste box and the stop hint all BELOW
                // them — so the way out of the dialog was buried among its contents. A
                // dialog's commit and abandon belong at the bottom, together, in that
                // order; `UI-DESIGN.md` §8.2 states it for every dialog.
                ui.add_space(6.0);
                ui.separator();
                // ⭐**Right-aligned**, and the order is written BACKWARDS on purpose: a
                // right-to-left layout places the first widget rightmost, so Cancel is added
                // first to end up on the right and OK reads first. `UI-DESIGN.md` §8.2.
                crate::theme::action_row(ui, |ui| {
                    // ⚠**Cancel reverts, the window's ✕ does not.** Closing a window is
                    // not a statement about the work in it, and every edit here is
                    // already live in the view — so silently undoing on ✕ would throw
                    // away work the user watched themselves make.
                    if crate::theme::cancel_button(ui, &tr!(app_gradient_cancel))
                        .on_hover_text(tr!(app_gradient_cancel_hover))
                        .clicked()
                    {
                        cancelled = true;
                        close_after = true;
                    }
                    // ⭐⭐**The affirmative was MISSING, and its absence was not
                    // neutral.** The editor is modeless — every edit is already live in
                    // the view — so it did not strictly NEED an accept. But the only
                    // labeled way out was Cancel, which reverts; keeping your work
                    // meant clicking the window's ✕, which reads as dismissal rather
                    // than commitment. A dialog whose only named exit undoes your work
                    // is asking you to trust an unlabeled one.
                    // ⚠It does exactly what ✕ does — close, keep, drop the Cancel
                    // baseline — and that is the point: the safe exit should be the
                    // obvious one.
                    if crate::theme::confirm_button(ui, &tr!(app_gradient_ok))
                        .on_hover_text(tr!(app_gradient_ok_hover))
                        .clicked()
                    {
                        close_after = true;
                    }
                });
            });
        if changed {
            self.coloring.palette_rev = self.coloring.palette_rev.wrapping_add(1);
            self.coloring.use_custom_palette = true;
            // ⭐⭐**Every edit in this window lands AFTER the gradient was painted this
            // frame**, so the result is only visible on the NEXT one. A drag repaints
            // continuously and hides that; a single click has no reason to schedule another
            // frame, so the model changed and the picture did not — the checkbox, the ease
            // presets, Center and the curve/space pickers all appeared to do nothing until
            // something else happened to cause a repaint. This is the frame they need.
            ctx.request_repaint();
        }
        // ⚠AFTER the `changed` block above, which switches the palette over to custom.
        if cancelled {
            self.cancel_gradient_edit();
            // The restore lands after this frame's paint, like every edit here (see above).
            ctx.request_repaint();
            return;
        }
        if close_after {
            open = false;
        }
        if open {
            self.coloring.palette_editor_open = true;
        } else {
            self.close_gradient_editor();
        }
    }

    /// The gradient editor's **Cancel**: put the palette back as it was when the editor opened,
    /// then close it. One function, so `--uitest` presses the same Cancel the button does.
    ///
    /// ⭐**It restores the baseline wholesale**, the palette MODE included: opening the editor on a
    /// preset, the duotone ramp or Binary copies it in as a custom gradient, so putting back only
    /// the gradient would strand the view on a custom palette the user canceled out of.
    fn cancel_gradient_edit(&mut self) {
        if let Some(b) = self.coloring.editor_baseline.clone() {
            self.coloring.custom_segments = b.segments;
            self.coloring.custom_palette = b.palette;
            self.coloring.custom_palette_flat = b.flat;
            self.coloring.use_custom_palette = b.use_custom;
            self.coloring.use_duotone = b.use_duotone;
            self.coloring.use_binary = b.use_binary;
            self.coloring.gradient_name = b.name;
            self.coloring.sel_stop = 0;
            self.coloring.sel_segment = 0;
            self.coloring.palette_rev = self.coloring.palette_rev.wrapping_add(1);
        }
        self.close_gradient_editor();
    }

    /// Close the gradient editor and drop everything that lives only while it is open.
    ///
    /// ⚠The baseline is dropped whenever the window closes — by ✕, by Cancel, by OK — so the next
    /// open captures the state as it is THEN. A baseline that outlived one session of the window
    /// would make Cancel undo edits the user had already accepted by closing it.
    fn close_gradient_editor(&mut self) {
        self.coloring.palette_editor_open = false;
        self.coloring.editor_baseline = None;
        self.coloring.drag_stop = None;
        self.coloring.drag_handle = None;
        // ⚠Its `base` is a whole gradient held across frames; a stale one would rotate the NEXT
        // gradient from the previous one's segments the moment a drag resumed.
        self.coloring.rot_drag = None;
    }
}

// ================================================================================================
// impl FractadyneApp - Windows, overlays + the update check
// ================================================================================================

impl FractadyneApp {

    /// Render the static home-view thumbnail for the minimap (fixed complex region), as
    /// an egui image. Cheap (small, direct path); only called when the thumbnail key
    /// changes. Returns `None` if the GPU render fails.
    fn render_minimap_image(
        &self,
        device: &eframe::wgpu::Device,
        queue: &eframe::wgpu::Queue,
    ) -> Option<egui::ColorImage> {
        let mut vp = Viewport::new(MINIMAP_TW as f64, MINIMAP_TH as f64);
        vp.center_x = fractadyne_core::BigFloat::from_f64(MINIMAP_CX, 64);
        vp.center_y = fractadyne_core::BigFloat::from_f64(MINIMAP_CY, 64);
        vp.units_per_pixel = fractadyne_core::FloatExp::from_f64((2.0 * MINIMAP_HX) / MINIMAP_TW as f64);
        vp.precision = 64;
        let mut req = self.current_export_request_for(&vp, false);
        req.width = MINIMAP_TW;
        req.height = MINIMAP_TH;
        req.ss = 1;
        req.max_iter = req.max_iter.clamp(200, 600);
        // The map is part of the SCREEN, so it shows a palette picker's hover preview as the view
        // does; the export request it borrows deliberately does not (`view_lut`).
        (req.lut, req.lut_smooth) = self.view_lut();
        req.interior_col = self.view_interior_color();
        req.interior = self.view_interior_shade(self.coloring.color_method, 0);
        let progress = std::sync::atomic::AtomicU32::new(0);
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let res = fractadyne_gpu::render_export(device, queue, &req, &progress, &cancel).ok()?;
        // Linear RGBA f32 → sRGB u8 (approx gamma) for display.
        let n = (res.width * res.height) as usize;
        let mut pixels = Vec::with_capacity(n * 4);
        for i in 0..n {
            for k in 0..3 {
                let c = res.pixels[i * 4 + k].clamp(0.0, 1.0);
                pixels.push((c.powf(1.0 / 2.2) * 255.0 + 0.5) as u8);
            }
            pixels.push(255);
        }
        Some(egui::ColorImage::from_rgba_unmultiplied(
            [res.width as usize, res.height as usize],
            &pixels,
        ))
    }

    /// Refresh the cached minimap thumbnail if its key (formula / palette / method)
    /// changed. No-op when the minimap is hidden.
    fn update_minimap(
        &mut self,
        ctx: &egui::Context,
        gpu: &Option<(eframe::wgpu::Device, eframe::wgpu::Queue)>,
    ) {
        // Shown for single Mandelbrot-family views and in dual view (the left panel is the
        // Mandelbrot map); hidden only for a single Julia view, where a Mandelbrot overview
        // wouldn't correspond to the shown set — and for a Life universe, which has none.
        if !self.dialogs.minimap || (self.julia_mode && !self.dual) || !self.fractal.is_escape_time() {
            return;
        }
        let key = self.minimap_key_now();
        if self.minimap_key == Some(key) && self.minimap_tex.is_some() {
            return;
        }
        if let Some((dev, q)) = gpu {
            if let Some(img) = self.render_minimap_image(dev, q) {
                let tex = ctx.load_texture("fractadyne.minimap", img, egui::TextureOptions::LINEAR);
                self.minimap_tex = Some(tex);
                self.minimap_key = Some(key);
            }
        }
    }

    /// The session's coloring hook, as start-up restores it: from its file when that still builds,
    /// else the text the session kept; one that does not build is turned off. Split out of
    /// `new_state` for the self-test `round-trip` (2026-11-25).
    pub(crate) fn restore_session_hook(&mut self, hook_saved: &str, params_saved: &[f32], path_saved: &str) {
        if !hook_saved.is_empty() {
            let (text, params) = (hook_saved, params_saved);
            let from_file = (!path_saved.is_empty())
                .then(|| std::path::PathBuf::from(&path_saved))
                .and_then(|p| coloring_hook::read_hook_file(&p).ok().map(|t| (t, p)));
            let restored = match from_file {
                Some((file_text, path)) => self.coloring.hook.set_text(&file_text, Some(params), Some(path)),
                None => self.coloring.hook.set_text(text, Some(params), None),
            };
            if let Err(e) = restored {
                diag::log_line("hook", &format!("the session's coloring hook does not build, so it is off: {e}"));
                self.coloring.hook.turn_off();
            }
        }
    }

    /// The overview map's key as things stand ([`MinimapKey`]): when it differs from the one the
    /// map was drawn for, the map is drawn again.
    pub(crate) fn minimap_key_now(&self) -> MinimapKey {
        // Key includes the palette identity (preset index or a sentinel) and a revision so
        // the thumbnail refreshes when the gradient / duotone colors change.
        let duo_hash = self
            .coloring
            .duotone_lo
            .iter()
            .chain(&self.coloring.duotone_hi)
            .fold(0u32, |a, &c| a.wrapping_mul(16_777_619) ^ c.to_bits());
        // A previewed row first, as `active_gradient` reads it: the map shows what the view shows.
        // A previewed preset keys exactly as the chosen preset would, since it draws the same.
        use crate::palette_preview::PaletteRow;
        let (pal_idx, pal_rev) = if let Some(PaletteRow::Preset(i)) = self.previewed_row() {
            (i, 0)
        } else if let Some(PaletteRow::Saved(i)) = self.previewed_row() {
            (usize::MAX - 3, i as u32)
        } else if self.coloring.use_binary {
            (usize::MAX - 2, duo_hash)
        } else if self.coloring.use_duotone {
            (usize::MAX - 1, duo_hash)
        } else if self.coloring.use_custom_palette {
            (usize::MAX, self.coloring.palette_rev)
        } else {
            (self.coloring.palette_idx, 0)
        };
        (
            self.fractal.formula_id(),
            // The custom formula's values and the masses: the map is drawn with them.
            self.values_key_now(),
            pal_idx,
            self.coloring.color_method.gpu_id(),
            pal_rev,
            // The inside, as the map draws it (`current_export_request_for`'s interior shade and
            // `view_interior_color`): it stayed in the old inside palette after a change until
            // 2026-11-19 (`--shot-then interior_palette=ice`, the map in the shot's corner).
            self.inside_coloring_sig(self.coloring.color_method, self.shown_interior_palette()),
            // The palette's brightness, contrast and saturation (the map is drawn with them).
            self.palette_adjust_sig(),
            // Every other coloring setting the map is drawn with.
            self.minimap_coloring_sig(),
        )
    }

    /// The coloring the overview map is drawn with, as a key: everything a view keeps of it
    /// (`coloring_spec`), so the map follows every setting, one added later included. Found
    /// 2026-11-25: the inside's trap changed from the S curve to the sine wave and the map kept the
    /// S, its key listing the palette and the inside's colors but no trap, stripe density, cycle or
    /// offset. Less what an animation is turning: the map is a still drawn on this thread, and
    /// redrawn every frame it would stall the animation; the value counts again once it stops.
    pub(crate) fn minimap_coloring_sig(&self) -> u64 {
        use std::hash::Hasher;
        struct Sink(std::collections::hash_map::DefaultHasher);
        impl std::io::Write for Sink {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.write(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut s = self.coloring_spec();
        // Each animation at its own speed (stage B5).
        if self.anim.palette_anim_speed > 0.0 && !matches!(self.anim.palette_anim, PaletteAnim::Off | PaletteAnim::Random) {
            s.offset = 0.0;
        }
        if self.anim.light_spin_speed > 0.0 && self.effects.light && self.effects.light_anim {
            s.light_angle = 0.0;
        }
        // The sine wave's phase, which its animation turns (the method's trap's and the inside's).
        if self.anim.trap_phase_speed > 0.0 && self.coloring.trap_phase_anim {
            s.trap_phase = 0.0;
            s.interior_trap_phase = 0.0;
        }
        // The trap outline (F4 part 4) by its key, and only when a drawn trap measures from it: its
        // text runs to thousands of points, and its name draws nothing.
        s.trap_outline = String::new();
        s.trap_outline_name = String::new();
        let mut sink = Sink(Default::default());
        let _ = serde_json::to_writer(&mut sink, &s);
        sink.0.write_u64(self.coloring.outline_for(self.coloring.trap()).map_or(0, |o| o.key()));
        sink.0.finish()
    }
}

impl FractadyneApp {
    /// The "Faster deep zoom" dialog: what the accelerated build is, and where to get it.
    ///
    /// Two states, because the honest thing to show depends on which binary is running, and that
    /// is taken from `fractadyne_core::available_backends()` -- a compile-time fact of THIS binary
    /// rather than a flag or a setting that could disagree with it.
    fn accelerated_window(&mut self, ctx: &egui::Context) {
        if !self.dialogs.accelerated_open {
            return;
        }
        // `have_build` is the compile-time fact that this binary CONTAINS the MPFR backend;
        // `mpfr_active` is whether it is actually being used, which is false when the accelerated
        // build fell back to astro-float because its DLLs were missing. The old dialog only knew
        // `have_build`, so after a fallback it wrongly claimed MPFR was in use.
        let have_build = fractadyne_core::available_backends().len() > 1;
        let mpfr_active = fractadyne_core::selected_backend().name() == "rug";
        let ver = crate::sysinfo::version_string();
        let asset = accelerated_asset_url(&ver);
        let releases = "https://github.com/WindySnowOwl/fractadyne/releases";

        let mut open = self.dialogs.accelerated_open;
        let mut close = false;
        // The startup MPFR-missing warning can be silenced with "don't show again"; captured here
        // so the fell-back branch can offer to un-silence it, and applied after the closure.
        let warning_suppressed = self.mpfr_warning_suppressed;
        let mut unsuppress_warning = false;
        egui::Window::new(tr!(app_accel_title))
            .id(egui::Id::new("fractadyne.accelerated_build"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                if have_build && mpfr_active {
                    ui.heading(tr!(app_accel_active_heading));
                    ui.label(tr!(app_accel_active_body));
                    ui.label(
                        egui::RichText::new(tr!(
                            app_accel_in_use,
                            status = fractadyne_core::backend_status_line()
                        ))
                        .monospace()
                        .small(),
                    );
                } else if have_build {
                    // Accelerated binary, but the MPFR libraries were not found at startup, so it
                    // fell back to the built-in arithmetic. Say so plainly and where to fix it.
                    ui.heading(tr!(app_accel_fallback_heading));
                    ui.label(tr!(app_accel_fallback_body));
                    if let Some(dir) = std::env::current_exe()
                        .ok()
                        .and_then(|p| p.parent().map(|d| d.display().to_string()))
                    {
                        ui.label(tr!(app_accel_fallback_dlls));
                        ui.label(egui::RichText::new(dir).monospace().small());
                    }
                    ui.label(
                        egui::RichText::new(tr!(
                            app_accel_in_use,
                            status = fractadyne_core::backend_status_line()
                        ))
                        .monospace()
                        .small(),
                    );
                    if warning_suppressed {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(tr!(app_accel_warning_hidden))
                                    .small()
                                    .weak(),
                            );
                            if ui.small_button(tr!(app_accel_show_again)).clicked() {
                                unsuppress_warning = true;
                            }
                        });
                    }
                } else {
                    ui.heading(tr!(app_accel_offer_heading));
                    ui.label(tr!(app_accel_offer_body));
                    ui.separator();
                    ui.label(tr!(app_accel_offer_identical));
                    ui.label(tr!(app_accel_offer_shared));
                    // The REASON it is separate differs by platform, and only one half travels:
                    // the toolchain obstacle is Windows-only (MSVC cannot build MPFR), while the
                    // license difference applies everywhere. Saying "the compiler the standard
                    // Windows build uses" to a Linux user is simply false there.
                    ui.label(
                        egui::RichText::new(if cfg!(target_os = "windows") {
                            tr!(app_accel_separate_windows)
                        } else {
                            tr!(app_accel_separate)
                        })
                        .small(),
                    );
                    ui.separator();
                    ui.horizontal(|ui| {
                        // No package is built for other platforms, so offering the button there
                        // would hand the user a link that 404s by construction.
                        if accelerated_package_exists_for_platform()
                            && ui
                                .button(tr!(app_accel_download))
                                .on_hover_text(&asset)
                                .clicked()
                        {
                            ctx.open_url(egui::OpenUrl::new_tab(&asset));
                        }
                        if ui
                            .button(tr!(app_accel_all_releases))
                            .on_hover_text(tr!(app_accel_all_releases_hover))
                            .clicked()
                        {
                            ctx.open_url(egui::OpenUrl::new_tab(releases));
                        }
                    });
                    ui.label(
                        egui::RichText::new(if cfg!(target_os = "windows") {
                            tr!(app_accel_install_windows)
                        } else if cfg!(target_os = "linux") {
                            tr!(app_accel_install_linux)
                        } else {
                            tr!(app_accel_install_other)
                        })
                        .small(),
                    );
                }
                ui.add_space(6.0);
                ui.separator();
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(app_close)).clicked() {
                        close = true;
                    }
                });
            });
        if unsuppress_warning {
            // Re-enable the startup MPFR-missing warning; the autosave persists it.
            self.mpfr_warning_suppressed = false;
        }
        self.dialogs.accelerated_open = open && !close;
    }

    /// The Help window: a left-hand table of contents + a scrollable content pane.
    fn help_window(&mut self, ctx: &egui::Context) {
        if !self.dialogs.help_open {
            return;
        }
        const SECTIONS: [&str; help::SECTION_NAMES.len()] = help::SECTION_NAMES;
        let mut open = self.dialogs.help_open;
        // Cap the size to the screen so the content ScrollArea scrolls (rather than the window
        // growing to fit) and the window can't be resized past the screen edge (which pushed
        // the title-bar close button off-screen).
        let max_h = (ctx.screen_rect().height() - 80.0).max(360.0);
        let max_w = (ctx.screen_rect().width() - 40.0).max(480.0);
        let mut close = false;
        egui::Window::new(tr!(app_help_title))
            .id(egui::Id::new("fractadyne.help"))
            .open(&mut open)
            .default_size([800.0, 560.0])
            .min_width(480.0) // keep room for the content beside the fixed-width contents list
            .min_height(300.0)
            .max_width(max_w)
            .max_height(max_h)
            .constrain(true) // keep the whole window on-screen
            .resizable(true)
            .show(ctx, |ui| {
                // Manual two-column split (fixed contents list + scrollable content pane).
                // Explicit widths make the content both wrap AND fill the window, so the
                // window's resize grip stays at the true bottom-right — nested SidePanel/
                // CentralPanel mis-reported the width and stranded the grip beside the list.
                let toc_w = 165.0_f32;
                let avail = ui.available_size();
                ui.horizontal_top(|ui| {
                    // Contents list (fixed width).
                    ui.allocate_ui_with_layout(
                        egui::vec2(toc_w, avail.y),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_min_width(toc_w);
                            ui.set_max_width(toc_w);
                            ui.add_space(4.0);
                            for i in 0..SECTIONS.len() {
                                ui.selectable_value(
                                    &mut self.dialogs.help_section,
                                    i,
                                    help::section_title(i),
                                );
                            }
                        },
                    );
                    ui.separator();
                    ui.add_space(8.0); // left inset so the separator doesn't touch the text
                    let content_w = ui.available_width().max(240.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(content_w, avail.y),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_min_width(content_w);
                            ui.set_max_width(content_w);
                            // Solid, only-when-needed scrollbar (not floating/hover-only).
                            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                                )
                                .show(ui, |ui| {
                                    ui.set_max_width(content_w - 18.0); // leave room for the bar
                                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                                    // Indexed, not matched: the old `_ => help_about(ui)` arm
                                    // meant a section added to the list without a body silently
                                    // rendered About under its own name. The name and the body
                                    // are now one table entry, checked by a test.
                                    let i = self.dialogs.help_section.min(SECTIONS.len() - 1);
                                    help::SECTION_BODIES[i](ui);
                                    if self.dialogs.help_scroll_to_end {
                                        ui.scroll_to_cursor(Some(egui::Align::Max));
                                    }
                                });
                        },
                    );
                });
                // ⚠OUTSIDE the two-column split, so it stays put while the content pane scrolls —
                // the same reason the gradient editor's OK/Cancel sit outside its ScrollArea.
                ui.separator();
                crate::theme::action_row(ui, |ui| {
                    if crate::theme::cancel_button(ui, &tr!(app_close)).clicked() {
                        close = true;
                    }
                });
            });
        self.dialogs.help_open = open && !close;
        if !self.dialogs.help_open {
            self.dialogs.help_scroll_to_end = false;
        }
    }

    /// Set a transient status toast (auto-fades after a few seconds).
    fn set_toast(&mut self, msg: impl Into<String>, ctx: &egui::Context) {
        self.toast = Some((msg.into(), ctx.input(|i| i.time)));
    }

    /// Queue a toast from a context without an `egui::Context`, after any already queued: both are
    /// shown. (`pending_toast = Some(..)` replaced the first, and `get_or_insert` dropped the second —
    /// a formula-library notice was lost behind a GPU-recovery one that way.)
    pub(crate) fn queue_toast(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        self.pending_toast = Some(match self.pending_toast.take() {
            Some(q) => format!("{q}\n{msg}"),
            None => msg,
        });
    }

    /// Accelerated build only: if MPFR was missing at startup and we fell back to astro-float, keep
    /// checking (throttled, and only until it happens once) whether the DLLs have since appeared —
    /// the user dropping them in beside the exe. When they do, say so; the choice is fixed for the
    /// process, so it takes effect on the next launch (`mpfr_found_message`). `mpfr_recovery` is
    /// `None` whenever we started on MPFR or this is not the accelerated build, so this is a cheap
    /// early return in the common case.
    fn poll_mpfr_recovery(&mut self, ctx: &egui::Context) {
        let announce = match &mut self.mpfr_recovery {
            Some(rec) if !rec.announced && std::time::Instant::now() >= rec.next_probe => {
                if fractadyne_core::mpfr_runtime_available() {
                    rec.announced = true;
                    true
                } else {
                    rec.next_probe = std::time::Instant::now() + std::time::Duration::from_secs(3);
                    false
                }
            }
            _ => false,
        };
        if announce {
            crate::diag::log_line("start", "bignum: MPFR libraries appeared — will be used on next launch");
            // Persist that MPFR is now present, so the next launch (which will actually use it) does
            // not ALSO announce the change as new.
            self.mpfr_present_last = Some(true);
            self.set_toast(fractadyne_core::mpfr_found_message(), ctx);
        } else if matches!(&self.mpfr_recovery, Some(rec) if !rec.announced) {
            // Keep the loop alive at an idle window so the probe still fires without user input.
            crate::diag::repaint_after(ctx, std::time::Duration::from_secs(3));
        }
    }

    /// "Zoom to center": find the nearby minibrot's exact nucleus (Newton-Raphson in
    /// arbitrary precision) and snap the view center to it, keeping the current zoom.
    /// Reports the period. Holomorphic families only (Mandelbrot / Multibrot).
    /// Kick off an update check on a background thread (non-blocking). `manual` = user-initiated
    /// (toast every outcome); the launch check passes `false` (toast only when an update exists).
    /// No-op if a check is already running.
    fn start_update_check(&mut self, manual: bool) {
        if self.update_rx.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let track = self.update_track;
        let cur = update::running_version();
        std::thread::spawn(move || {
            let _ = tx.send(update::check(track, &cur));
        });
        self.update_rx = Some(rx);
        self.update_status = None;
        self.update_manual = manual;
    }

    /// Poll the in-flight update check; on completion keep the status (for the Help menu) and toast
    /// the outcome — a manual check reports all outcomes, the silent launch check only an update.
    fn poll_update_check(&mut self, ctx: &egui::Context) {
        let done = self.update_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(status) = done {
            self.update_rx = None;
            match &status {
                // Surface the download link directly via the update prompt (below), not a
                // dead-end toast that just points at the Help menu.
                update::UpdateStatus::Available { .. } => {
                    self.update_prompt_open = true;
                }
                update::UpdateStatus::UpToDate if self.update_manual => {
                    self.set_toast(tr!(app_toast_up_to_date), ctx);
                }
                update::UpdateStatus::Error(e) if self.update_manual => {
                    self.set_toast(tr!(app_toast_update_failed, error = e.to_string()), ctx);
                }
                _ => {}
            }
            self.update_status = Some(status);
        }
    }

    /// The "Update available" prompt: shows the new version + a direct **Download from GitHub**
    /// link (opens the release page). Dismissable ("Remind me later"); the Help menu keeps the
    /// same link afterwards. No auto-install.
    fn draw_update_dialog(&mut self, ctx: &egui::Context) {
        if !self.update_prompt_open {
            return;
        }
        // Only meaningful while an update is actually pending.
        let Some(update::UpdateStatus::Available { version, url, prerelease }) = &self.update_status
        else {
            self.update_prompt_open = false;
            return;
        };
        let (version, url, prerelease) = (version.clone(), url.clone(), *prerelease);
        let channel = update::channel_word(prerelease);
        let track = self.update_track.label();
        let current = update::running_version();
        let green = egui::Color32::from_rgb(0x5C, 0xC0, 0x6C);
        let mut open = true;
        let (mut download, mut later) = (false, false);
        egui::Window::new(tr!(app_update_title))
            .id(egui::Id::new("fractadyne.update_available"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(430.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("\u{2B06}").size(22.0).color(green));
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(tr!(
                                app_update_version,
                                version = version.as_str(),
                                channel = channel
                            ))
                            .strong(),
                        );
                        ui.label(
                            egui::RichText::new(tr!(
                                app_update_running,
                                current = current.as_str(),
                                track = track.as_str()
                            ))
                            .weak()
                            .small(),
                        );
                    });
                });
                ui.add_space(10.0);
                ui.label(tr!(app_update_download_intro));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(format!("\u{2B07}  {}", tr!(app_update_download)))
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(green),
                        )
                        .clicked()
                    {
                        download = true;
                    }
                });
                ui.add_space(6.0);
                ui.hyperlink_to(
                    egui::RichText::new(format!("{url} \u{2197}")).small(),
                    &url,
                );
                // ⚠The link belongs with the description it elaborates; the window's own actions
                // are the row below, where every other dialog puts them.
                ui.add_space(6.0);
                ui.separator();
                crate::theme::action_row(ui, |ui| {
                    if ui.button(tr!(app_update_later)).clicked() {
                        later = true;
                    }
                });
            });
        if download {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
        if download || later || !open {
            self.update_prompt_open = false;
        }
    }
}

impl FractadyneApp {
    /// One readout row: a fixed-width monospace label column, the value, and a tooltip on
    /// both halves. Returns the row so a caller can chain.
    ///
    /// A fixed column rather than an [`egui::Grid`] because the panel is split into
    /// separator-delimited groups, and a Grid sizes its columns per instance: every group
    /// would align internally and disagree with its neighbors - which is precisely what the
    /// hand-counted padding this replaces already did (`ref recompute` sat three characters
    /// past the column the groups above it used, and values alternated between left- and
    /// right-aligned depending on whether the format string carried a width).
    ///
    /// The width is measured from the monospace font rather than hard-coded, so it follows
    /// the UI scale instead of drifting away from it.
    fn metric_row(
        ui: &mut egui::Ui,
        label: &str,
        value: impl Into<egui::RichText>,
        tip: impl Into<egui::WidgetText>,
    ) -> egui::Response {
        /// Longest label is `ref recompute` / `recompute tot` at 13; one space of gap.
        const LABEL_CHARS: f32 = 15.0;
        let inner = ui
            .horizontal(|ui| {
                let font = egui::TextStyle::Monospace.resolve(ui.style());
                let col = ui.fonts(|f| f.glyph_width(&font, ' ')) * LABEL_CHARS;
                let l = ui.monospace(label);
                if l.rect.width() < col {
                    ui.add_space(col - l.rect.width());
                }
                // ⛔**TRUNCATED, never allowed to widen the panel.** A label in a horizontal row does
                // not wrap, so its full width becomes the panel's minimum and egui grows the side
                // panel to fit — shrinking the fractal canvas beside it. These values are LIVE: the
                // timing row switches to "wall clock (timestamps starved)" the moment a Space zoom
                // starts from a settled view (no GPU timings arrived while idle), the panel grew
                // 150 px, the canvas went 1468 → 1318 px mid-zoom, and a resize during motion
                // clears the view to black until the next real frame lands — the "flash on Space"
                // (2026-09-19, captured: one fully black frame at the glide start, 3/3 runs on the
                // pre-change build too). Truncated, the row keeps the panel's width; hovering an
                // elided value shows all of it.
                let v = ui.add(egui::Label::new(value.into().monospace()).truncate());
                l.union(v)
            })
            .inner;
        // On the union of both cells: hovering the LABEL is the natural thing to do when the
        // label is the part you did not understand.
        inner.on_hover_text(tip)
    }

    /// Is anything on a clock — i.e. driven by the passage of frames rather than by a change the
    /// renderer would report? Palette cycling, the orbit racing dot, and the DE-glow / relief
    /// light sweeps and a trap's phase (each at its own Speed, and independent of the palette mode
    /// itself — reading only `palette_anim` here would have called an animating view idle), plus
    /// scripted playback and the autopilot.
    ///
    /// ⚠Playback and the autopilot are listed even though a moving camera re-dispatches every
    /// frame anyway: a tour HOLD sits on a settled view and still has to advance its clock to
    /// reach the next keyframe, which is precisely a state that looks quiescent from the
    /// renderer's side. Naming them here is what keeps a hold from stalling.
    fn on_a_clock(&self) -> bool {
        // One held by Pause all (stage B10) is not: the point of the pause is that it asks for none.
        let running = |a| self.animation_on(a) && !self.animation_held(a);
        use animating::Animation as A;
        // The palette's kind alone, as before B10: Random morphs at any speed the slider allows.
        (self.anim.palette_anim != PaletteAnim::Off && !self.animation_held(A::Palette))
            || running(A::OrbitDot)
            || running(A::Glow)
            || running(A::Light)
            || self.trap_phase_animating()
            || self.playback.is_some()
            || self.autopilot.active
            || self.tour_render.child.is_some()
            || self.zoom_video.child.is_some()
    }

    /// The palette of view `v` is still moving toward its colors: the shown window gliding to the
    /// fed one (`render::norm_glide_step`), the drawn window gliding to a new picture's
    /// (`render::drawn_norm_step`), or a dissolve from another kind of map (`render::palette_fade_step`).
    /// Each advances only when a frame is built, so it asks for the next one: on a view gone still,
    /// a dissolve stalled part-way and the settled picture kept a blend of two palettes (the uitest's
    /// minimap pan read 11.3 and 13.8 against its 9.5 gate, 2026-10-21).
    pub(crate) fn palette_moving(&self, v: usize) -> bool {
        let p = &self.perf;
        p.palette_fade[v].weight() > 0.0
            || p.palette_phase[v].debt() != 0.0
            || p.norm_drawn[v].is_some_and(|d| !d.arrived())
            || (p.norm_shown[v].is_some() && p.norm_shown[v] != p.norm_pal[v])
            // Equalize colors' distribution gliding to the fed one (C6; the trap's own, C6c).
            || { let [fed, shown] = self.eq_dists(v); fed != shown }
            // The statistics' fit gliding to the fed one (`layer_fit`).
            || { let [f0, s0, f1, s1] = self.stat_windows(v); f0 != s0 || f1 != s1 }
            // A linked Julia pane moves with the set's map (C11).
            || (v == 1 && self.julia_linked() && self.palette_moving(0))
    }

    /// Nothing rendering, refining, building or animating in EITHER view — see
    /// [`render::render_quiescent`] for why this is one predicate with two readers.
    fn render_quiescent(&self) -> bool {
        let p = &self.perf;
        let views = [0usize, 1].map(|v| render::ViewActivity {
            tile_pending: p.tile_pending[v],
            chunk_pending: p.chunk_pending[v],
            building: self.recompute_rx[v].is_some(),
            frames_since_dispatch: p.frame_idx.saturating_sub(p.fe_dispatch_frame[v]),
        });
        // The panel's per-second readouts have finished decaying to zero, so freezing the frame
        // cannot leave a stale rate on screen.
        let rates_clear = p.rate_count == 0
            && p.build_count == 0
            && p.recompute_per_s == 0.0
            && p.builds_per_s == 0.0;
        render::render_quiescent(views, self.on_a_clock(), rates_clear)
    }

    /// Performance diagnostics, rendered into a docked panel section (FPS, CPU/GPU
    /// split, reference-recompute cost, and current render state).
    fn perf_section(&self, ui: &mut egui::Ui) {
        let p = &self.perf;
        let fps = if p.frame_ms > 0.0 { 1000.0 / p.frame_ms } else { 0.0 };
        let gpu_idle = (p.frame_ms - p.cpu_ms).max(0.0);
        let mode = match p.last_mode {
            1 => "direct df32",
            2 => "perturb floatexp",
            _ => "perturb df32",
        };
        // State-aware activity line. The raw repaint cadence (1000/frame_ms) is what a user
        // reads as "FPS", but it only MEANS frames-per-second while frames genuinely render:
        // an idle settled view repaints on the ~1 Hz heartbeat (showing "1.0" while computing
        // nothing), and a long capped refinement shows tile cadence (each frame is 1/Nth of a
        // composite, not a completed frame). So say what the renderer is actually doing:
        //   refining k/N (~m:ss) — a settle grid / chunked progression is composing the frame
        //   building reference   — the bignum orbit is still building (spinner shows too)
        //   idle                 — settled and quiet; no number pretending otherwise
        //   NN.N                 — real frames per second (interaction, animation, motion)
        let mmss = |secs: f64| -> String {
            let s = secs.max(0.0) as u64;
            format!("{}:{:02}", s / 60, s % 60)
        };
        let grid = p.tile_state[0].as_ref().filter(|_| p.tile_pending[0]);
        let line = if let Some(g) = grid {
            match g.geo {
                Some((gres, _, side)) => {
                    let total = gres[0].div_ceil(side).max(1) * gres[1].div_ceil(side).max(1);
                    let done = g.next.min(total);
                    let eta = (total.saturating_sub(done)) as f64 * p.frame_ms / 1000.0;
                    tr!(app_perf_refining_tiles, done = done, total = total, eta = mmss(eta))
                }
                None => tr!(app_perf_refining_arming),
            }
        } else if p.chunk_pending[0] {
            let ask = p.chunk_sig[0].ask().max(1);
            let pct = 100.0 * p.chunk_cursor[0].min(ask) as f64 / ask as f64;
            tr!(app_perf_refining_percent, percent = crate::i18n::decimal(pct, 1))
        } else if self.recompute_rx[0].is_some() {
            tr!(app_perf_building_reference)
        } else if self.render_quiescent() {
            // Nothing left that could change the picture — and this is the SAME test that stands
            // the heartbeat down below, so "idle" now means the GPU is idle too, not that the
            // overlay is busy redrawing the word. Note it reads BOTH views: with the second panel
            // still walking its chunks, this falls through to a real framerate.
            tr!(app_perf_idle)
        } else {
            format!("{fps:.1}")
        };
        // Annunciated row: default color and no marker when healthy; amber " !" at a warning
        // and red " !!" in a danger band. The marker is trailing ASCII so a level change never
        // moves the label column, and the glyph+color pair stays legible without color vision.
        // ⚠Thresholds are read from the live tunables / device limits at draw time — never
        // mirrored constants (the profile.rs SETTLE_DELAY 0.35-vs-0.18 drift is the recorded
        // warning about restating a number the code already owns).
        let level_value = |level: u8, text: String| -> egui::RichText {
            match level {
                2 => egui::RichText::new(format!("{text} !!"))
                    .color(egui::Color32::from_rgb(235, 90, 70)),
                1 => egui::RichText::new(format!("{text} !"))
                    .color(egui::Color32::from_rgb(235, 170, 50)),
                _ => egui::RichText::new(text),
            }
        };
        Self::metric_row(ui, &tr!(app_perf_fps), line, tr!(app_perf_fps_hover));
        // ⭐Every number in this section is comma-grouped (`commas` touches only the integer part),
        // and the Julia parameter below is grouped in fives like the status bar's center. Values
        // here swing across orders of magnitude — an idle frame reads tens of thousands of ms, an
        // orbit millions of samples — and ungrouped digits are where a factor of ten gets misread.
        Self::metric_row(
            ui,
            &tr!(app_perf_frame),
            format!("{} ms", commas(&format!("{:.2}", p.frame_ms))),
            tr!(app_perf_frame_hover),
        );
        Self::metric_row(
            ui,
            &tr!(app_perf_cpu),
            format!("{} ms", commas(&format!("{:.2}", p.cpu_ms))),
            tr!(app_perf_cpu_hover),
        );
        Self::metric_row(
            ui,
            &tr!(app_perf_gpu_idle),
            format!("{} ms", commas(&format!("{gpu_idle:.2}"))),
            tr!(app_perf_gpu_idle_hover),
        );
        // The cost controller's measurement source. Wall-clock FALLBACK is the danger state:
        // the budget is pricing frames without GPU timings, which is exactly how both fatal
        // 2026-08-19 sessions ran ~1 s frames with the budget still growing.
        let (timing_lvl, timing_txt) = if p.wall_fallback {
            (2u8, tr!(app_perf_timing_starved))
        } else if p.ts_supported {
            (0, tr!(app_perf_timing_gpu))
        } else {
            (1, tr!(app_perf_timing_no_query))
        };
        Self::metric_row(
            ui,
            &tr!(app_perf_timing),
            level_value(timing_lvl, timing_txt),
            tr!(app_perf_timing_hover),
        );
        ui.separator();
        Self::metric_row(ui, &tr!(app_perf_mode), mode, tr!(app_perf_mode_hover));
        Self::metric_row(
            ui,
            &tr!(app_perf_eff_iter),
            commas(&p.last_eff_iter.to_string()),
            tr!(app_perf_eff_iter_hover),
        );
        Self::metric_row(
            ui,
            &tr!(app_perf_precision),
            format!("{} bit", commas(&p.last_precision.to_string())),
            tr!(app_perf_precision_hover),
        );
        {
            // The device's orbit ceiling (storage-binding limit): past it the live view cannot
            // resolve deeper — the documented ~1e95 depth wall. Announce the approach.
            let cap = crate::render::orbit_len_cap();
            let lvl = if cap != u32::MAX && p.last_orbit_len as u64 * 10 > cap as u64 * 9 {
                2
            } else if cap != u32::MAX && p.last_orbit_len as u64 * 10 > cap as u64 * 7 {
                1
            } else {
                0
            };
            let cap_text =
                if cap == u32::MAX { tr!(app_perf_uncapped) } else { commas(&cap.to_string()) };
            Self::metric_row(
                ui,
                &tr!(app_perf_orbit_len),
                level_value(lvl, commas(&p.last_orbit_len.to_string())),
                tr!(app_perf_orbit_len_hover, cap = cap_text),
            );
        }
        if p.last_sa_skip > 0 {
            Self::metric_row(
                ui,
                &tr!(app_perf_sa_skip),
                commas(&p.last_sa_skip.to_string()),
                tr!(app_perf_sa_skip_hover),
            );
        }
        Self::metric_row(
            ui,
            &tr!(app_perf_aa),
            format!("{}x", self.render_cfg.aa),
            tr!(app_perf_aa_hover),
        );
        Self::metric_row(ui, &tr!(app_perf_dual), format!("{}", self.dual), tr!(app_perf_dual_hover));
        Self::metric_row(
            ui,
            &tr!(app_perf_zoom),
            format!("{}×", fmt_zoom_log2(self.viewport.log2_magnification())),
            tr!(app_perf_zoom_hover),
        );
        // Deep-zoom budget telemetry (D3.5): the measured live iterate + the adaptive step
        // budget it feeds. Only meaningful in floatexp mode (mode 2), where the budget runs.
        if p.last_mode == 2 && p.last_iterate_ms[0] > 0.0 {
            let gsps = p.fe_steps_last[0] as f64 / (p.last_iterate_ms[0] / 1000.0) / 1.0e9;
            ui.separator();
            // The one number every device loss this release cycle shared: measured iterate
            // time creeping toward the ~900 ms lethal band. Amber past the controller's own
            // target, red inside the band.
            let c = crate::tunables::cost();
            let target = if self.render_cfg.auto_iter {
                c.tdr_budget_ms
            } else {
                c.tdr_explicit_budget_ms
            };
            let it_lvl = if p.last_iterate_ms[0] >= c.tdr_lethal_ms {
                2
            } else if p.last_iterate_ms[0] >= target {
                1
            } else {
                0
            };
            Self::metric_row(
                ui,
                &tr!(app_perf_iterate),
                level_value(it_lvl, format!("{} ms (GPU)", commas(&format!("{:.1}", p.last_iterate_ms[0])))),
                tr!(
                    app_perf_iterate_hover,
                    target = crate::i18n::decimal(target, 0),
                    lethal = crate::i18n::decimal(c.tdr_lethal_ms, 0)
                ),
            );
            Self::metric_row(
                ui,
                &tr!(app_perf_steps),
                format!("{gsps:.2} G"),
                tr!(app_perf_steps_hover),
            );
            // Amber while the budget is still CLIMBING: an unconverged budget is priced from
            // sparse readings, and every mis-sized settled dispatch this cycle happened in
            // exactly this state.
            Self::metric_row(
                ui,
                &tr!(app_perf_budget),
                level_value(
                    if p.fe_budget_ok[0] { 0 } else { 1 },
                    format!(
                        "{:.2e} {}",
                        p.fe_budget[0] as f64,
                        if p.fe_budget_ok[0] { "✔".to_string() } else { tr!(app_perf_budget_settling) }
                    ),
                ),
                tr!(app_perf_budget_hover),
            );
        }

        ui.separator();
        // Process memory (polled ~1 Hz) — deep reference builds have peaked at 2.3 GB in the
        // field with nothing on screen saying so. Amber past 3/4 of system RAM.
        let rss_lvl = match self.perf.mem_total {
            Some(total) if total > 0 && self.perf.mem_rss.saturating_mul(4) > total.saturating_mul(3) => 1u8,
            _ => 0,
        };
        Self::metric_row(
            ui,
            &tr!(app_perf_rss),
            level_value(
                rss_lvl,
                tr!(
                    app_perf_rss_value,
                    mb = commas(&(p.mem_rss >> 20).to_string()),
                    peak = commas(&(p.mem_peak >> 20).to_string())
                ),
            ),
            tr!(app_perf_rss_hover),
        );
        // Estimated GPU-resident bytes, assembled from the allocation sizes the app knows:
        // reference orbits + BLA trees (both views), the iteration G-buffer pair, the
        // chunk-state ping-pong while a walk holds one, and the present-gate hold snapshot.
        // An estimate — wgpu cannot portably report the driver's true figure — so it is
        // labeled as one and carries no annunciator.
        let gpu_est: u64 = {
            let mut b = 0u64;
            for vi in 0..2 {
                b += self.ref_cache[vi].orbit_len as u64 * 16;
                b += self.ref_cache[vi].bla.len() as u64 * 16;
                let (ss, res, _) = p.aa_last_key[vi];
                let tex =
                    (res[0] as u64 * ss.max(1) as u64) * (res[1] as u64 * ss.max(1) as u64) * 16;
                b += tex * 2; // iteration G-buffer pair (tex + aux)
                if p.chunk_pending[vi] || p.chunk_last_range[vi].is_some() {
                    let targets = if p.last_mode == 2 { 4 } else { 3 };
                    b += tex * 2 * targets; // state ping-pong, two sets
                }
                if p.hold_active[vi] {
                    b += tex * 2; // hold snapshot pair
                }
            }
            b
        };
        Self::metric_row(
            ui,
            &tr!(app_perf_gpu_est),
            format!("{} MB", commas(&(gpu_est >> 20).to_string())),
            tr!(app_perf_gpu_est_hover),
        );

        // Julia parameter the Julia / dual view renders, plus how much c-space the
        // whole Mandelbrot panel covers. When "c/panel" drops far below one Julia
        // pixel (≈ Julia span ÷ panel width), hovering still updates c but the Julia
        // looks static — expected at deep Mandelbrot zoom, not a freeze.
        if self.dual || self.julia_mode {
            ui.separator();
            let (jr, ji) = self.julia_c;
            // Grouped in fives exactly as the status bar's center and cursor are (`fmt_coord`:
            // `+0.16318 15194 00248`), so the same number reads the same in both places.
            Self::metric_row(ui, &tr!(app_perf_julia_re), fmt_coord(jr), tr!(app_perf_julia_re_hover));
            Self::metric_row(ui, &tr!(app_perf_julia_im), fmt_coord(ji), tr!(app_perf_julia_im_hover));
            if self.julia_pin.is_some() {
                Self::metric_row(
                    ui,
                    &tr!(app_perf_julia_c),
                    tr!(app_perf_pinned),
                    tr!(app_perf_pinned_hover),
                );
            }
            let c_per_panel = self.viewport.width_px * self.viewport.units_per_pixel.to_f64();
            Self::metric_row(
                ui,
                &tr!(app_perf_c_panel),
                format!("{c_per_panel:.3e}"),
                tr!(app_perf_c_panel_hover),
            );
        }

        ui.separator();
        Self::metric_row(
            ui,
            &tr!(app_perf_ref_recompute),
            format!("{} ms", commas(&format!("{:.2}", p.recompute_ms))),
            tr!(app_perf_ref_recompute_hover),
        );
        Self::metric_row(
            ui,
            &tr!(app_perf_recompute_rate),
            commas(&format!("{:.0}", p.recompute_per_s)),
            tr!(app_perf_recompute_rate_hover),
        );
        Self::metric_row(
            ui,
            &tr!(app_perf_builds_rate),
            commas(&format!("{:.0}", p.builds_per_s)),
            tr!(app_perf_builds_rate_hover),
        );
        Self::metric_row(
            ui,
            &tr!(app_perf_recompute_total),
            commas(&p.recompute_total.to_string()),
            tr!(app_perf_recompute_total_hover),
        );
    }
}

// ================================================================================================
// impl FractadyneApp - Export glue
// ================================================================================================

impl FractadyneApp {

    /// Export image height (px) for the current width + aspect setting. "window" matches the live
    /// view's pixel aspect (same as the render); a fixed key uses that ratio. Uses the pixel aspect,
    /// not `complex_span` (which saturates to 0 past ~1e308× → a bogus 1-px height).
    fn export_height(&self) -> u32 {
        export_height_for(self.export.width, &self.export.aspect, self.viewport.width_px, self.viewport.height_px)
    }

    /// How much more of the plane the export will show than the window, as `(axis, percent)`, or
    /// `None` when the framing is identical (the "Match window" default, and any aspect that
    /// happens to equal the window's).
    ///
    /// ⭐Derived from the SAME `max` that `build_export_job` applies, not from a second copy of the
    /// rule — a readout that can disagree with the thing it describes is worse than no readout.
    pub(crate) fn export_extra_view(&self) -> Option<(&'static str, f64)> {
        let (w, h) = (self.export.width.max(1) as f64, self.export_height().max(1) as f64);
        let (cw, ch) = (self.viewport.width_px, self.viewport.height_px.max(1.0));
        let (aspect, canvas_aspect) = (w / h, cw / ch);
        // Contain grows exactly one axis, and which one is decided by the same comparison.
        let grow = if aspect > canvas_aspect {
            ("width", aspect / canvas_aspect)
        } else {
            ("height", canvas_aspect / aspect)
        };
        // Below a quarter of a percent this is rounding in the aspect table, not a framing change.
        (grow.1 > 1.0025).then_some((grow.0, (grow.1 - 1.0) * 100.0))
    }
}

/// The complex span a `w`×`h` frame needs in order to CONTAIN the span `(sx, sy)` — the
/// smallest rectangle of the frame's aspect that loses nothing.
///
/// ⭐⭐**One rule, every caller.** The export dialog and the saved-view thumbnail both reframe a
/// view into a different aspect, and two copies of this arithmetic would eventually disagree —
/// with the symptom being a thumbnail that does not show what the export shows.
///
/// ⚠`max` picks the binding axis without a branch, and returns `(sx, sy)` unchanged when the
/// aspects already match, so this is an exact identity in the common case.
pub(crate) fn contain_span(sx: f64, sy: f64, w: f64, h: f64) -> (f64, f64) {
    let aspect = w / h.max(1.0e-12);
    let y = sy.max(sx / aspect);
    (y * aspect, y)
}

impl FractadyneApp {
    /// Build the export job for the current state (single view, or dual per the chosen
    /// layout).
    fn build_export_job(&self) -> ExportJob {
        // Apply the chosen aspect: override the request height (the render centers the extra/fewer
        // rows on the same center; width stays `export_width`). For "window" this equals the height
        // the request already derived, so it's a no-op.
        let h = self.export_height();
        let fit = |mut req: fractadyne_gpu::ExportRequest| {
            req.height = h;
            // ⭐⭐**CONTAIN.** The exported frame is the SMALLEST rectangle of the chosen aspect that
            // still holds the whole window view: everything composed on screen survives the export,
            // and the aspect difference is paid for by revealing MORE plane on one axis — never by
            // cropping. For a fractal that is free, because the revealed area is more fractal, not
            // an empty letterbox bar.
            //
            // ⛔**This replaces a WIDTH-anchored rule** (`span.y = span.x · h/w`), which held the
            // horizontal extent and let the vertical follow. That is contain in one direction and a
            // silent crop in the other: exporting 16:9 from a taller window cut the top and bottom
            // off the composition with nothing said. The two rules agree exactly whenever the
            // export is NARROWER than the window — that branch was already the tight fit — and
            // "Match window" is a no-op under both, which is why the default never showed it.
            //
            // ⚠Both axes are scaled from the SAME target, so the per-texel step stays isotropic
            // (the GPU derives step = span/resolution per axis); a stretched fractal is the other
            // way to get this wrong.
            let (sx, sy) = contain_span(
                req.span_mantissa.x,
                req.span_mantissa.y,
                req.width.max(1) as f64,
                h.max(1) as f64,
            );
            req.span_mantissa = fractadyne_core::SpanMantissa::new(sx, sy);
            req
        };
        if self.dual {
            let map = fit(self.current_export_request_for(&self.viewport, false));
            let jul = fit(self.current_export_request_for(&self.julia_viewport, true));
            match self.export.dual_mode {
                DualExport::SideBySide => ExportJob::SideBySide(map, jul),
                DualExport::Separate => ExportJob::Separate(map, jul),
                DualExport::ActiveOnly => ExportJob::Single(map),
            }
        } else {
            ExportJob::Single(fit(self.current_export_request_for(&self.viewport, self.julia_mode)))
        }
    }
}

// ================================================================================================
// impl FractadyneApp - Frame measurement + budget plumbing
// ================================================================================================

impl FractadyneApp {

    /// Whether view `v` currently holds a tiled settle grid — the precondition a check about
    /// stale tiles has to assert rather than assume.
    pub(crate) fn tile_state_present(&self, v: usize) -> bool {
        self.perf.tile_state.get(v).is_some_and(|g| g.is_some())
    }

    /// Whether progressive on-settle supersampling may run at all: off under every harness / task
    /// (so `--livetest`, `--uitest`, tours, autopilot, headless renders and the corpus stay
    /// deterministic and unperturbed — the same "off for tasks" stance as the orbit cache), and
    /// off when `FRACTADYNE_NO_ACCUM` is set.
    pub(crate) fn accumulation_allowed(&self) -> bool {
        std::env::var_os("FRACTADYNE_NO_ACCUM").is_none()
            // Off under EVERY task invocation, by the process's own flags rather than by listing
            // harnesses: `--motiontest` / `--autodive` are single-view GUI dives, and once the
            // single view drove accumulation (2026-09-15) their settled depths would have
            // accumulated and moved their baselines. `--shot` is the one exception — it exists to
            // capture the converged, de-speckled result and its gate waits for convergence.
            && (!launched_as_task() || self.harness.shot.is_some() || self.zoomtest_settling())
            && self.playback.is_none()
            && !self.autopilot.active
            && !self.uitest_active()
            && !self.render_cli.run
            && self.render_cli.tour.is_none()
            && !self.selftest.run
            && !self.profile.run
    }

    /// Progressive on-settle supersampling state machine (deep-zoom despeckle). Called once per view
    /// per frame with this view's motion / `busy` state (`busy` = a settle grid, chunk progression or
    /// reference build is still in flight, so the current sample is not yet a complete frame). It
    /// advances `accum_*` and stores `accum_cmd[view]`, which `build_params` hands the GPU. The fold
    /// and the re-arm are split across two frames so the fold reads the completed frame before a
    /// re-arm re-iterates over it.
    fn drive_accumulation(
        &mut self,
        ctx: &egui::Context,
        view: usize,
        interacting: bool,
        busy: bool,
        log2mag: f64,
    ) {
        // The average is a COLOR image: a run started under one coloring must not present or
        // extend under another (field report 2026-09-15: toggling Distance glow in dual view
        // changed the shallow Julia pane only — the deep Mandelbrot pane sat in the converged
        // state presenting its stale average, never repainting). Any change restarts the run;
        // an ANIMATED coloring (glow phase, palette cycling) changes every frame and so simply
        // keeps accumulation off, which is right — a moving image has no fixed mean.
        self.pump_worker();
        let sig = self.accum_color_sig(view);
        let stale = self.perf.accum_active[view] && sig != self.perf.accum_sig[view];
        let qualifies =
            self.accumulation_allowed() && !interacting && !self.tour_playing() && !self.trap_phase_animating() && log2mag >= ACCUM_MIN_LOG2;
        let allowed = qualifies && !stale;
        // Due whenever the view qualifies and no run is under way, INCLUDING the frame that restarts
        // a stale run: that frame passes through the `!allowed` arm below with no run active, and a
        // `--shot` gate that read "not due" there captured one unaveraged sample (2026-10-07: three
        // restarts in 75 ms as live normalization settled the map, and the shot taken at the third).
        self.perf.accum_due[view] = qualifies && (stale || !self.perf.accum_active[view]);
        if !allowed {
            self.perf.accum_gate_wait[view] = 0;
            self.perf.accum_gate_since[view] = None;
            if self.perf.accum_active[view] {
                if stale && crate::diag::trace_on("accum") {
                    // What the color signature is made of, at the restart: which part moved.
                    let p = &self.perf;
                    crate::diag::trace(
                        "accum",
                        format!(
                            "view {view}: restart f={} — trap pal {:?} shown {:?}; norm pal {:?} shown {:?} drawn {:?}; \
                             fade {} phase debt {} norm_sig {:x} locked {}",
                            p.frame_idx,
                            p.trap_pal[view],
                            p.trap_shown[view],
                            p.norm_pal[view],
                            p.norm_shown[view],
                            p.norm_drawn[view].map(|d| d.win),
                            p.palette_fade[view].weight(),
                            p.palette_phase[view].debt(),
                            p.norm_sig[view],
                            p.norm_locked[view],
                        ),
                    );
                }
                self.accum_worker_reset(view);
                self.perf.accum_end_why[view] = Some(if stale {
                    if self.accum_norm_sig(view) != self.perf.accum_norm_sig[view] {
                        // The window that colors this frame: the trap's own under the orbit trap.
                        let win = if render::fits_own_values(self.shown_method()) {
                            self.perf.trap_shown[view].or(self.perf.trap_pal[view])
                        } else {
                            self.perf.norm_shown[view].or(self.perf.norm_pal[view])
                        };
                        let inside = self.inside_windows(view)[1].or(self.inside_windows(view)[0]);
                        format!(
                            "the normalization range moved (now {}{})",
                            win.map_or("unset".to_string(), |(lo, hi)| format!("{lo:.2}..{hi:.2}")),
                            inside.map_or(String::new(), |(lo, hi)| format!(", inside {lo:.2}..{hi:.2}"))
                        )
                    } else {
                        "the coloring changed (palette, its animation, effects or settings)".to_string()
                    }
                } else if interacting {
                    "the view moved".to_string()
                } else if self.tour_playing() {
                    "a tour played".to_string()
                } else if self.trap_phase_animating() {
                    "the trap's phase is turning".to_string()
                } else if log2mag < ACCUM_MIN_LOG2 {
                    "the view is too shallow".to_string()
                } else {
                    "supersampling was turned off".to_string()
                });
            }
            self.perf.accum_active[view] = false;
            self.perf.accum_committed[view] = false;
            self.perf.accum_cmd[view] = AccumCmd::default();
            self.perf.accum_sig[view] = sig;
            if stale {
                self.schedule_repaint(ctx); // show the freshly colored classic frame, then restart
            }
            return;
        }
        // `accum_count` = samples FOLDED so far; `accum_committed` = the current sample has been
        // folded and the next frame should advance (re-arm the grid at the next jitter). The fold
        // and the re-arm are on separate frames so the fold reads the completed `tex_view` before a
        // re-arm re-iterates over it.
        let mut cmd = AccumCmd { present: true, ..Default::default() };
        // ⭐⭐**PROVENANCE IS A PER-FRAME QUESTION, NOT AN OPENING ONE.** Checking it only before
        // sample 0 left the ghost's last door open: once a run is under way `cmd.present` is true
        // every frame, so the GPU keeps blitting the running AVERAGE. If the view then changes
        // without `interacting` being set for a single frame that reaches here, the average of the
        // OLD view stays on screen under the NEW view's coordinates, and nothing complains —
        // `accum_confirm`'s viewport tripwire only speaks when a fold is ATTEMPTED, and a fold is
        // withheld while a grid or a reprojection is in flight, which is exactly when this happens.
        // Field report 2026-09-17, second round: the opening gate fired 11 times and the tripwire
        // stayed silent, and the ghosts kept coming. So ask every frame, and when the answer is no,
        // abandon the run rather than keep presenting it.
        let asked = self.perf.content_stamp_asked[view];
        let told = self.perf.content_stamp[view].load(std::sync::atomic::Ordering::Relaxed);
        let content_clean = told != u64::MAX && told == asked;
        if self.perf.accum_active[view] && !content_clean {
            if let Some(held) = self.perf.accum_abandon_line[view].admit(diag::elapsed_ms(), ACCUM_LINE_GAP_MS) {
                crate::diag::log_line(
                    "accum",
                    &format!(
                        "view {view}: abandoned at sample {} — the texture stopped being this view \
                         (reported {told:#x}, asked {asked:#x}){}",
                        self.perf.accum_count[view],
                        held_note(held)
                    ),
                );
            }
            self.accum_worker_reset(view);
            self.perf.accum_end_why[view] = Some("the texture stopped being this view".to_string());
            self.perf.accum_active[view] = false;
            self.perf.accum_due[view] = true; // a fresh run starts once the texture is this view's
            self.perf.accum_committed[view] = false;
            self.perf.accum_cmd[view] = AccumCmd::default(); // present the live frame, not the average
            self.schedule_repaint(ctx);
            return;
        }
        if !self.perf.accum_active[view] {
            // Not yet accumulating. Wait for the ordinary settle to finish — its grids drained AND
            // the AA ramp at its target (between ramp stages both pending flags read false for a
            // frame while the next, sharper stage has not yet dispatched; see the same trap in
            // `--uitest`'s capture gate) — so sample 0 is the complete, unjittered, full-AA frame.
            // Present the classic frame until then.
            let ramp_done =
                aa_ramp(self.pointer.settle_frame[view], self.render_cfg.aa) >= self.render_cfg.aa.max(1);
            // ⭐⭐**AND THE PIXELS MUST BE THIS VIEW'S.** Everything above rules on the FRAME and
            // the tripwire in `accum_confirm` rules on the VIEWPORT; neither can see that the
            // texture the frame drew into still holds an earlier location underneath, which is
            // what a resize carried across a view change used to leave there. The GPU stamps the
            // texture with the view its pixels were drawn at and reports it back here; anything
            // but a clean match waits rather than making it sample 0, because sample 0 enters the
            // average at FULL weight and is then carried through every later sample.
            if busy || !ramp_done || !content_clean {
                if busy {
                    self.perf.accum_gate_wait[view] = 0; // the waiver counts IDLE frames only
                }
                self.perf.accum_cmd[view] = AccumCmd::default();
                if !busy && ramp_done && !content_clean && !self.perf.content_wait_logged[view] {
                    // Always on, like the fold tripwire, but once per episode: if a ghost is still
                    // reaching the screen this is the line that says whether this path caught it.
                    self.perf.content_wait_logged[view] = true;
                    crate::diag::log_line(
                        "accum",
                        &format!(
                            "view {view}: waiting — texture is not wholly this view \
                             (reported {told:#x}, asked {asked:#x})"
                        ),
                    );
                }
                self.schedule_repaint(ctx);
                return;
            }
            // ⭐⭐**AND THE ITERATION LIMIT AND THE COLOR RANGE MUST BE DECIDED** — see
            // `accum_inputs_pending`. Both decide on the finished walk's complete reading, a few
            // frames after the walk ends; until then the classic frame stays on screen.
            if let Some(what) = accum_inputs_pending(
                self.perf.chunk_governed[view],
                self.render_cfg.auto_iter,
                self.perf.iter_plateau[view],
                self.perf.iter_verdict[view],
                self.perf.iter_planned[view],
                self.perf.walk_read_sig[view],
                self.perf.norm_sig_submit[view],
            ) {
                self.perf.accum_gate_since[view].get_or_insert(diag::elapsed_ms());
                if self.perf.accum_gate_wait[view] < ACCUM_DECIDE_WAIT_FRAMES {
                    self.perf.accum_gate_wait[view] += 1;
                    self.perf.accum_cmd[view] = AccumCmd::default();
                    self.schedule_repaint(ctx);
                    return;
                }
                crate::diag::log_line(
                    "accum",
                    &format!(
                        "⚠view {view}: beginning with {what:?} undecided — no complete reading in \
                         {ACCUM_DECIDE_WAIT_FRAMES} settled frames (verdict {:?}, planned {}, read {:#x}, \
                         submitted {:#x})",
                        self.perf.iter_verdict[view],
                        self.perf.iter_planned[view],
                        self.perf.walk_read_sig[view],
                        self.perf.norm_sig_submit[view],
                    ),
                );
            }
            self.perf.accum_gate_wait[view] = 0;
            let waited = self.perf.accum_gate_since[view].take().map_or(String::new(), |t0| {
                format!(
                    ", limit {} after {:.1} s",
                    self.perf.iter_planned[view],
                    diag::elapsed_ms().saturating_sub(t0) as f64 / 1000.0
                )
            });
            self.accum_worker_reset(view);
            self.perf.accum_next[view] = 1; // sample 0 (unjittered) is this device's
            self.perf.accum_active[view] = true;
            self.perf.accum_due[view] = false;
            self.perf.content_wait_logged[view] = false; // arm the next episode's single line
            self.perf.accum_count[view] = 0;
            self.perf.accum_goal[view] = accum_target();
            self.perf.accum_begin_ms[view] = diag::elapsed_ms();
            self.perf.accum_folds_checked[view] = false;
            self.perf.accum_committed[view] = false;
            self.perf.accum_jitter[view] = [0.0, 0.0];
            self.perf.accum_sample[view] = 0;
            self.perf.accum_sig[view] = sig;
            self.perf.accum_norm_sig[view] = self.accum_norm_sig(view);
            // Every begin counts in the record; the LINE is rate-limited (it was ~65% of a crashing
            // session's log). A run that keeps restarting shows as a count on the next line, and the
            // line says why the run before it ended.
            self.perf.rec[view].accum_begins = self.perf.rec[view].accum_begins.saturating_add(1);
            let after = self.perf.accum_end_why[view].take();
            if let Some(held) = self.perf.accum_begin_line[view].admit(diag::elapsed_ms(), ACCUM_LINE_GAP_MS) {
                crate::diag::log_line(
                    "accum",
                    &format!(
                        "view {view}: begin (2^{log2mag:.1}, target {}{waited}){}{}",
                        accum_target(),
                        after.map_or(String::new(), |w| format!(" after the last run ended: {w}")),
                        held_note(held)
                    ),
                );
            }
        }
        let count = self.perf.accum_count[view];
        cmd.jitter = self.perf.accum_jitter[view];
        cmd.sample = self.perf.accum_sample[view];
        if count >= self.perf.accum_goal(view) {
            // Converged: keep presenting the average, request no repaint → the view quiesces. The
            // last fold ran in the previous frame's prepare, so the GPU's count is final here.
            if !self.perf.accum_folds_checked[view] {
                self.perf.accum_folds_checked[view] = true;
                let gpu = self.perf.accum_gpu_folds[view].load(std::sync::atomic::Ordering::Relaxed);
                if gpu != count {
                    crate::diag::log_line(
                        "accum",
                        &format!("⚠view {view}: converged at {count} samples, but the average holds {gpu}"),
                    );
                } else if self.gpu_worker.is_some() && crate::diag::trace_on("accum") {
                    crate::diag::trace("accum", format!("view {view}: the average holds all {gpu} samples"));
                }
            }
        } else if busy {
            self.schedule_repaint(ctx); // this sample is still rendering
        } else if !self.perf.accum_committed[view] {
            // The current sample's (jittered) frame looks complete → PROPOSE folding it, WITHOUT
            // re-arming this frame (so `tex_view` is not overwritten before the fold reads it).
            // ⚠Provisional: `busy` is read from the PREVIOUS frame's flags, and `build_params`
            // may yet start a tile grid / chunk progression, decide to reproject a held frame, or
            // gate the display behind a pin — none of which is a foldable sample. `accum_confirm`
            // rules on the frame actually built, and only IT advances the count. Folding on the
            // pre-build flags alone is what put a faint SHIFTED copy of the previous view into
            // every later average (field report 2026-09-15, dual view at 3.7e144×): sample 0 was
            // the held reprojection of the pre-pan frame with the new view's first tiles over it.
            cmd.commit = true;
            cmd.reset = count == 0;
        } else if let Some(index) = self.accum_take_index(view) {
            // Folded — advance to the next sample: re-arm the settle grid at the next jitter.
            // (One GPU: `index == count`, the sequence it always took.)
            self.perf.accum_committed[view] = false;
            self.perf.accum_jitter[view] = accum_jitter_seq(index);
            self.perf.accum_sample[view] = index;
            self.perf.view_gen[view] = self.perf.frame_idx;
            cmd.jitter = self.perf.accum_jitter[view];
            cmd.sample = index;
            self.schedule_repaint(ctx);
        } else {
            // Every sample is handed out and this device's are folded: the rest are the worker's.
            // Stay committed (re-folding this frame would count it twice) and look again.
            self.schedule_repaint(ctx);
        }
        // The worker's samples: fold a finished one on a frame that does not fold its own (the two
        // folds would share the accumulator's weight uniform), and keep the worker busy.
        if self.perf.accum_count[view] < self.perf.accum_goal(view) {
            if !cmd.commit && !self.perf.accum_ext_ready[view].is_empty() {
                let sample = self.perf.accum_ext_ready[view].remove(0);
                self.perf.accum_ext_attach[view] = Some(sample);
                let folded = self.perf.accum_count[view] + 1;
                self.perf.accum_count[view] = folded;
                crate::blinken::events::emit(view, crate::blinken::events::Kind::SsaaSample, folded, 0, 0.0);
                if folded >= self.perf.accum_goal(view) {
                    if let Some(held) = self.perf.accum_converged_line[view].admit(diag::elapsed_ms(), ACCUM_LINE_GAP_MS) {
                        crate::diag::log_line(
                            "accum",
                            &format!("view {view}: converged at {folded} samples (with the worker GPU){}", held_note(held)),
                        );
                    }
                }
                self.schedule_repaint(ctx);
            }
            self.dispatch_worker_sample(view);
        }
        self.perf.accum_cmd[view] = cmd;
    }

    /// The next supersampling sample index for view `view` (a given-back one first), or `None` when
    /// the run's goal is handed out — all `accum_target()`, or as many as are folded once the time cap
    /// (`accum_time_capped`) ends the run here, between samples.
    fn accum_take_index(&mut self, view: usize) -> Option<u32> {
        let count = self.perf.accum_count[view];
        if self.perf.accum_goal(view) > count {
            let elapsed = diag::elapsed_ms().saturating_sub(self.perf.accum_begin_ms[view]);
            if accum_time_capped(count, elapsed, tunables::cost().accum_time_cap_ms) {
                let job = self.perf.accum_cap(view, count);
                self.cancel_worker_job(job);
                if let Some(held) = self.perf.accum_converged_line[view].admit(diag::elapsed_ms(), ACCUM_LINE_GAP_MS) {
                    crate::diag::log_line(
                        "accum",
                        &format!(
                            "view {view}: converged at {count} samples (time cap: {:.1} s, {} ms allowed){}",
                            elapsed as f64 / 1000.0,
                            tunables::cost().accum_time_cap_ms,
                            held_note(held)
                        ),
                    );
                }
                return None;
            }
        }
        if let Some(i) = self.perf.accum_free[view].pop() {
            return Some(i);
        }
        let i = self.perf.accum_next[view];
        (i < self.perf.accum_goal(view)).then(|| {
            self.perf.accum_next[view] = i + 1;
            i
        })
    }
}

impl FractadyneApp {
    /// Forget view `view`'s worker samples: a run starts or stops. The job in flight, if it is this
    /// view's, is canceled; its answer arrives under the old run id and is dropped.
    fn accum_worker_reset(&mut self, view: usize) {
        let job = self.perf.accum_worker_stop(view);
        self.cancel_worker_job(job);
    }

    /// Cancels the worker's job (view, run), if there is one.
    fn cancel_worker_job(&self, job: Option<(usize, u64)>) {
        if let (Some((v, run)), Some(w)) = (job, &self.gpu_worker) {
            w.cancel(v, run);
        }
    }

    /// Give the worker its next sample of view `view`'s run, when it is idle and the run has a
    /// settled frame to render from.
    fn dispatch_worker_sample(&mut self, view: usize) {
        if self.perf.worker_job.is_some()
            || self.perf.accum_template[view].is_none()
            || !self.gpu_worker.as_ref().is_some_and(|w| w.alive())
        {
            return;
        }
        // Test hook: `FRACTADYNE_WORKER_SHADOW=1` keeps the worker rendering (sample 1, again and
        // again) but throws its samples away, so this device renders all of them: the converged
        // image must then equal a run without a worker, or the worker's load alone moves it.
        let shadow = std::env::var_os("FRACTADYNE_WORKER_SHADOW").is_some();
        // A reference over the second device's budget stays on the window's card alone: every
        // sample would copy it there again (`gpu_worker::reference_budget`).
        let bytes = gpu_worker::reference_bytes(self.perf.accum_template[view].as_ref().expect("checked above"));
        if bytes > self.worker_ref_budget {
            let run = self.perf.accum_run[view];
            if self.perf.worker_budget_note[view] != run {
                self.perf.worker_budget_note[view] = run;
                diag::log_line(
                    "worker",
                    &format!(
                        "view {view}: the reference ({} MB) is over the second device's budget ({} MB) — this card renders every sample",
                        bytes >> 20,
                        self.worker_ref_budget >> 20
                    ),
                );
            }
            return;
        }
        let Some(index) = (if shadow { Some(1) } else { self.accum_take_index(view) }) else { return };
        let mut req = crate::render::params_to_request_exact(
            self.perf.accum_template[view].as_ref().expect("checked above"),
            accum_jitter_seq(index),
        );
        req.aa_sample = index;
        // Short passes, as for its motion refreshes: the second device may share a card with the
        // window or the desktop, and one pass is one draw the GPU does not interrupt.
        req.pass_ms = Some(crate::tunables::cost().worker_pass_ms);
        let run = self.perf.accum_run[view];
        let job = gpu_worker::Job { view, run, index, req };
        if self.gpu_worker.as_ref().is_some_and(|w| w.submit(job)) {
            self.perf.worker_job = Some((view, run, index));
        } else if !shadow {
            self.perf.accum_free[view].push(index); // this device renders it instead
        }
    }

    /// Apply Settings ▸ Rendering ▸ Second graphics card (`RenderConfig::worker_gpu`) once per frame:
    /// when the card it names changes, stop the worker and open the new one OFF the UI thread
    /// (enumerating and opening a device takes a moment), adopting it when it is ready. A lost
    /// worker is not reopened until the setting changes (`WorkerState::Lost`): a dying device must
    /// not be retried in a loop. `--worker-gpu` pins the worker, and the setting is then left alone.
    /// Off for tasks other than `--shot`, the same stance as `accumulation_allowed`: harnesses stay
    /// on one GPU whatever the session says.
    fn drive_worker_setting(&mut self, ctx: &egui::Context) {
        if self.worker_pinned {
            return;
        }
        let Some(window) = self.render_state.as_ref().map(|r| r.adapter.get_info()) else { return };
        let want = if self.dialogs.second_device_prompt.is_some() {
            // Asked whether to keep the device that may have ended the last session: not until
            // answered, or a fault that recurs at once would end this one before the answer.
            String::new()
        } else if !launched_as_task() {
            gpu_worker::setting_spec(&self.render_cfg.worker_gpu)
        } else if self.harness.shot.is_some() {
            // A harness keeps one GPU unless the session CHOSE a second device: the default must not
            // change what a run measures or the images it writes.
            gpu_worker::explicit_spec(&self.render_cfg.worker_gpu)
        } else {
            String::new()
        };
        if self.worker_for.as_deref() != Some(want.as_str()) {
            if let Some(w) = self.gpu_worker.take() {
                diag::log_line("worker", &format!("stopping the worker GPU ({}): the setting changed", w.name));
                self.release_worker_job();
            }
            self.worker_start_rx = None; // a device still opening is dropped when its answer cannot be sent
            self.worker_for = Some(want.clone());
            if want.is_empty() {
                self.worker_state = gpu_worker::WorkerState::Off;
                diag::set_second_device(None);
            } else {
                // Named before it opens: opening a device is one of the things that can fail hard.
                diag::set_second_device(Some(&if want == gpu_worker::SAME_CARD {
                    format!("same card, {}", window.name)
                } else {
                    format!("card {want}")
                }));
                let (tx, rx) = std::sync::mpsc::channel();
                let backends = crate::gpu_choice::backends() & eframe::wgpu::Backends::VULKAN;
                // The answer is read in a frame: wake one, or an app already waiting for input
                // reads it only at the next input (55 s in a launch left alone, 2026-11-01).
                let wake = ctx.clone();
                render::spawn_named("fd-gpu-worker-open", move || {
                    let _ = tx.send(gpu_worker::Worker::spawn_on(&want, &window, backends));
                    wake.request_repaint();
                });
                self.worker_start_rx = Some(rx);
                self.worker_state = gpu_worker::WorkerState::Starting;
            }
        }
        if let Some(rx) = &self.worker_start_rx {
            match rx.try_recv() {
                Ok(Ok(w)) => {
                    let same_card = self.worker_for.as_deref() == Some(gpu_worker::SAME_CARD);
                    // The diagnostics name it in English; the Second GPU window in the language in use.
                    let (name, shown) = if same_card {
                        (
                            format!("same card, {}", w.name),
                            tr!(app_worker_same_card, name = w.name.as_str()),
                        )
                    } else {
                        (w.name.clone(), w.name.clone())
                    };
                    diag::set_second_device(Some(&name));
                    self.worker_ref_budget = Self::worker_budget_for(&w, same_card);
                    self.worker_state = gpu_worker::WorkerState::Running(shown);
                    self.gpu_worker = Some(w);
                    self.worker_start_rx = None;
                }
                Ok(Err(e)) => {
                    diag::log_line("worker", &format!("no worker GPU: {e}"));
                    diag::set_second_device(None);
                    self.worker_state = gpu_worker::WorkerState::Failed(e);
                    self.worker_start_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    diag::set_second_device(None);
                    self.worker_state = gpu_worker::WorkerState::Failed(tr!(app_worker_thread_stopped));
                    self.worker_start_rx = None;
                }
            }
        }
    }

    /// Size the reference the second device `w` may copy (`gpu_worker::reference_budget`) from its
    /// card's memory. Test hook: `FRACTADYNE_WORKER_REF_BUDGET_MB=n` sets it.
    fn worker_budget_for(w: &gpu_worker::Worker, same_card: bool) -> u64 {
        let vram = crate::sysinfo::gpu_vram_bytes(Some(&w.adapter));
        let hook = std::env::var_os("FRACTADYNE_WORKER_REF_BUDGET_MB")
            .map(|_| crate::tunables::env_parse::<u64>("FRACTADYNE_WORKER_REF_BUDGET_MB", 0))
            .filter(|mb| *mb > 0);
        let budget = hook.map_or_else(|| gpu_worker::reference_budget(vram, same_card), |mb| mb << 20);
        diag::log_line(
            "worker",
            &format!(
                "the second device may copy a reference of up to {} MB ({}{}{})",
                budget >> 20,
                if vram > 0 { format!("card memory {} MB", vram >> 20) } else { "card memory unknown".to_string() },
                if same_card { ", shared with the window" } else { "" },
                if hook.is_some() { "; set by FRACTADYNE_WORKER_REF_BUDGET_MB" } else { "" },
            ),
        );
        budget
    }

    /// Open the cards `--render … --gpus SPEC` names beside the window's (`export_extra`). Vulkan
    /// only, as the setting opens them. A card that will not open is logged and left out.
    fn open_export_cards(&mut self, window: &eframe::wgpu::AdapterInfo) {
        let args = effective_args();
        let Some(spec) = args.windows(2).find(|w| w[0] == crate::farm::local::FLAG).map(|w| w[1].clone()) else { return };
        let gpus = match crate::farm::local::parse_gpus(&spec) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("fractadyne: {e}");
                crate::exit(2);
            }
        };
        let cards: Vec<(usize, String)> = crate::gpu_choice::list()
            .iter()
            .enumerate()
            .filter(|(_, r)| r.is_hardware() && r.backend == eframe::wgpu::Backend::Vulkan)
            .map(|(i, r)| (i + 1, r.name.clone()))
            .collect();
        let backends = crate::gpu_choice::backends() & eframe::wgpu::Backends::VULKAN;
        for k in gpu_worker::export_extra_cards(&gpus, &cards, &window.name) {
            match gpu_worker::open_headless(&k.to_string(), window, backends, "fractadyne.export") {
                Ok(h) => {
                    diag::log_line("render", &format!("--gpus: card {k} ({}) renders beside the window's ({})", h.name, window.name));
                    self.export_extra.push(h);
                }
                Err(e) => diag::log_line("render", &format!("--gpus: card {k} left out: {e}")),
            }
        }
        if self.export_extra.is_empty() {
            diag::log_line("render", &format!("--gpus {spec}: no card beside the window's — rendering on one"));
        }
    }

    /// The worker's in-flight sample goes back to the window's card when the worker goes away, and
    /// its motion refreshes are forgotten.
    fn release_worker_job(&mut self) {
        if let Some((v, r, i)) = self.perf.worker_job.take() {
            if r == self.perf.accum_run[v] {
                self.perf.accum_free[v].push(i);
            }
        }
        self.perf.live_job = [None, None];
        self.perf.live_ready = [None, None];
    }

    /// Collect the worker's finished jobs: a current run's sample waits to fold; a failed or
    /// canceled one gives its index back; an old run's is dropped. A lost worker is dropped.
    fn pump_worker(&mut self) {
        self.pump_live();
        let Some(w) = self.gpu_worker.as_ref() else { return };
        while let Some(d) = w.try_recv() {
            if self.perf.worker_job.is_some_and(|(v, r, i)| (v, r, i) == (d.view, d.run, d.index)) {
                self.perf.worker_job = None;
            }
            let current = d.run == self.perf.accum_run[d.view] && self.perf.accum_active[d.view];
            if !current || std::env::var_os("FRACTADYNE_WORKER_SHADOW").is_some() {
                continue;
            }
            match d.sample {
                Some(s) => {
                    // The sample's identity (FNV-1a over its floats' bits): the same index of the
                    // same run renders the same bytes on any run, so two logs can be compared.
                    let hash = s.rgba.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, v| {
                        (h ^ u64::from(v.to_bits())).wrapping_mul(0x0000_0100_0000_01b3)
                    });
                    // Per sample, so behind the trace: 5 of every 24-sample run, and most of the
                    // supersampling share of a worker session's log (W10, 2026-10-16).
                    if crate::diag::trace_on("accum") {
                        crate::diag::trace(
                            "accum",
                            format!(
                                "view {}: sample {} rendered on the worker GPU in {:.0} ms (#{hash:016x})",
                                d.view, d.index, d.ms
                            ),
                        );
                    }
                    self.perf.accum_ext_ready[d.view].push(s);
                }
                None => {
                    self.perf.accum_free[d.view].push(d.index);
                    if let Some(e) = d.err {
                        crate::diag::log_line("worker", &format!("sample {} failed on the worker GPU: {e}", d.index));
                    }
                }
            }
        }
        if !w.alive() {
            crate::diag::log_line("worker", &format!("dropping the worker GPU ({}) — one GPU from here", w.name));
            crate::diag::set_second_device(None);
            self.worker_state = gpu_worker::WorkerState::Lost(w.name.clone());
            self.release_worker_job();
            self.gpu_worker = None;
        }
    }
}

impl FractadyneApp {
    /// Rule on the fold `drive_accumulation` proposed, now that `build_params` has built THIS
    /// frame: fold only a real (non-reprojected, non-held, un-pinned) frame with no grid, chunk
    /// progression or reference build in flight, at the same `ss` as sample 0. Anything else
    /// withdraws the fold from `params` (the presented average is untouched) and retries next
    /// frame. Advances the sample count on a confirmed fold.
    fn accum_confirm(
        &mut self,
        ctx: &egui::Context,
        view: usize,
        params: &mut fractadyne_gpu::MandelbrotParams,
    ) {
        if !params.accum_commit {
            return;
        }
        let count = self.perf.accum_count[view];
        let clean = accum_fold_clean(
            params.reproject,
            params.display_hold,
            params.hold_copy,
            self.perf.tile_pending[view],
            self.perf.chunk_pending[view],
            self.recompute_rx[view].is_some(),
            count,
            params.ss,
            self.perf.accum_ss[view],
        );
        // A frame that is complete but at another ss than sample 0's can never fold, and waiting for
        // one that can would leave the run short of its goal for good (2026-11-14). `build_params`
        // holds the run's ss (`accum_run_ss`) unless the watchdog's bound moved below it; then the
        // run starts over at the ss the frame can afford.
        let ss0 = self.perf.accum_ss[view];
        let complete = accum_fold_clean(
            params.reproject,
            params.display_hold,
            params.hold_copy,
            self.perf.tile_pending[view],
            self.perf.chunk_pending[view],
            self.recompute_rx[view].is_some(),
            0,
            params.ss,
            params.ss,
        );
        if !clean && complete && count > 0 && params.ss != ss0 {
            if let Some(held) = self.perf.accum_abandon_line[view].admit(diag::elapsed_ms(), ACCUM_LINE_GAP_MS) {
                crate::diag::log_line(
                    "accum",
                    &format!(
                        "view {view}: restarting at sample {count} — the frame is built at ss {} and the \
                         run's samples at ss {ss0}{}",
                        params.ss,
                        held_note(held)
                    ),
                );
            }
            self.accum_worker_reset(view);
            self.perf.accum_end_why[view] = Some(format!("the supersampling factor moved (ss {ss0} → {})", params.ss));
            self.perf.accum_active[view] = false;
            self.perf.accum_due[view] = true;
            self.perf.accum_committed[view] = false;
            self.perf.accum_cmd[view] = AccumCmd::default();
            params.accum_commit = false;
            params.accum_reset = false;
            params.accum_present = false; // this frame shows the live frame, not the old run's average
            self.schedule_repaint(ctx);
            return;
        }
        if !clean {
            params.accum_commit = false;
            params.accum_reset = false;
            self.perf.accum_cmd[view].commit = false;
            self.perf.accum_cmd[view].reset = false;
            if crate::diag::trace_on("tile") {
                crate::diag::trace(
                    "tile",
                    format!(
                        "accum v={view}: fold withheld (reproject={} hold={}/{} tile={} chunk={} \
                         build={} ss={} vs {})",
                        params.reproject,
                        params.display_hold,
                        params.hold_copy,
                        self.perf.tile_pending[view],
                        self.perf.chunk_pending[view],
                        self.recompute_rx[view].is_some(),
                        params.ss,
                        self.perf.accum_ss[view]
                    ),
                );
            }
            self.schedule_repaint(ctx); // the sample is not complete yet — look again next frame
            return;
        }
        // The tripwire: every fold must be at sample 0's view. Always on — a fold at another
        // view puts a translucent copy of that view into every later average, and the report of
        // one (2026-09-16) reached the log with no trace flag set.
        let vp = if view == 1 { &self.julia_viewport } else { &self.viewport };
        let (vl2, vc, vr) = (vp.log2_magnification(), vp.center_f64(), vp.rotation);
        if count == 0 {
            self.perf.accum_ss[view] = params.ss;
            self.perf.accum_view0[view] = (vl2, vc.0, vc.1, vr);
        } else {
            let (l0, x0, y0, r0) = self.perf.accum_view0[view];
            if vl2 != l0 || vc.0 != x0 || vc.1 != y0 || vr != r0 {
                crate::diag::log_line(
                    "accum",
                    &format!(
                        "⚠FOLD AT ANOTHER VIEW: view {view} sample {} at 2^{vl2:.4} c=({:.12e},{:.12e}) — \
                         sample 0 was at 2^{l0:.4} c=({x0:.12e},{y0:.12e}); turned {vr} (sample 0: {r0}); reproject={} hold={}/{} \
                         tile={} chunk={} build={} frozen_l2={:.4}",
                        count + 1,
                        vc.0,
                        vc.1,
                        params.reproject,
                        params.display_hold,
                        params.hold_copy,
                        self.perf.tile_pending[view],
                        self.perf.chunk_pending[view],
                        self.recompute_rx[view].is_some(),
                        self.ref_cache[view].frozen_l2,
                    ),
                );
            }
        }
        let key = format!(
            "mode {} max_iter {} orbit_len {} sa_skip {} bla {} ({} rows) rn_bla {} rows delta_exp {} {}x{} ss {}",
            params.mode,
            params.max_iter,
            params.orbit_len,
            params.sa_skip,
            params.bla_on,
            params.bla.len(),
            params.rn_bla.len(),
            params.delta_exp,
            params.resolution[0],
            params.resolution[1],
            params.ss
        );
        if count == 0 {
            if self.gpu_worker.is_some() && crate::diag::trace_on("accum") {
                crate::diag::trace("accum", format!("view {view}: sample 0, the worker's template: {key}"));
            }
            self.perf.accum_key[view] = key;
            self.perf.accum_key_warned[view] = false;
        } else if key != self.perf.accum_key[view] && !self.perf.accum_key_warned[view] {
            self.perf.accum_key_warned[view] = true;
            crate::diag::log_line(
                "accum",
                &format!(
                    "⚠view {view}: fold #{} read other iterate inputs than sample 0: {key} (sample 0: {})",
                    count + 1,
                    self.perf.accum_key[view]
                ),
            );
        }
        let folded = count + 1;
        self.perf.accum_count[view] = folded;
        crate::blinken::events::emit(view, crate::blinken::events::Kind::SsaaSample, folded, 0, 0.0);
        self.perf.accum_committed[view] = true;
        if count == 0 && self.gpu_worker.is_some() {
            // Sample 0's frame is the settled view: the worker renders its samples from it.
            let mut t = params.clone();
            t.jitter = [0.0, 0.0];
            t.accum_present = false;
            t.accum_commit = false;
            t.accum_reset = false;
            t.accum_external = None;
            self.perf.accum_template[view] = Some(t);
        }
        // The fold's IDENTITY, on the tile trace: which view the folded texture was rendered
        // at and when. A sample folded at a different view than sample 0 is a ghost in every
        // later average (field report 2026-09-16: "a transparent overlay of another
        // location/zoom level" after a zoom) — this line is what proves or clears it.
        if crate::diag::trace_on("tile") {
            let vp = if view == 1 { &self.julia_viewport } else { &self.viewport };
            let c = vp.center_f64();
            crate::diag::trace(
                "tile",
                format!(
                    "accum v={view}: FOLD #{folded} f={} l2={:.4} c=({:.9e},{:.9e}) res={}x{} ss={} \
                     jitter=({:.3},{:.3}) dispatch_f={} steps_last={:.2e} prev_real={} \
                     uv=({:.3},{:.3},{:.3}) frozen_l2={:.4}",
                    self.perf.frame_idx,
                    vp.log2_magnification(),
                    c.0,
                    c.1,
                    params.resolution[0],
                    params.resolution[1],
                    params.ss,
                    params.jitter[0],
                    params.jitter[1],
                    self.perf.fe_dispatch_frame[view.min(1)],
                    self.perf.fe_steps_last[view.min(1)] as f64,
                    self.perf.prev_real[view.min(1)],
                    params.uv_offset[0],
                    params.uv_offset[1],
                    params.uv_scale,
                    self.ref_cache[view].frozen_l2,
                ),
            );
        }
        if folded >= self.perf.accum_goal(view) {
            if let Some(held) = self.perf.accum_converged_line[view].admit(diag::elapsed_ms(), ACCUM_LINE_GAP_MS) {
                crate::diag::log_line("accum", &format!("view {view}: converged at {folded} samples{}", held_note(held)));
            }
        }
        self.schedule_repaint(ctx); // advance (or reach the terminal state) next frame
    }

    /// Everything that decides how a frame is COLORED, hashed: the palette (index, revision,
    /// custom/duotone/binary state), cycle/offset, method + its parameters, live normalization
    /// (the setting AND the decided map, which `norm_feed_decision` may change on its own),
    /// the effects, and the AA level — and a palette picker's hover preview, which the screen shows
    /// in place of the chosen palette (`view_lut`; left out until 2026-11-19, the same stale
    /// average as the inside's). See `Perf::accum_sig`.
    fn accum_color_sig(&self, view: usize) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.chosen_color_sig(view).hash(&mut h);
        self.previewed_row().hash(&mut h);
        // ...and the inside's palette a picker previews (the palette browser choosing the inside).
        self.coloring.interior_preview.shown().hash(&mut h);
        h.finish()
    }

    /// [`accum_color_sig`](Self::accum_color_sig) without the hover previews: the coloring as
    /// chosen. The palette browser keys its thumbnails on it, since each sets its own palette and
    /// a preview would only redraw them all to the same pictures.
    pub(crate) fn chosen_color_sig(&self, view: usize) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let c = &self.coloring;
        c.palette_idx.hash(&mut h);
        c.palette_rev.hash(&mut h);
        c.use_custom_palette.hash(&mut h);
        c.custom_palette_flat.hash(&mut h);
        c.custom_palette.len().hash(&mut h);
        c.custom_segments.len().hash(&mut h);
        c.use_duotone.hash(&mut h);
        c.use_binary.hash(&mut h);
        for v in c.duotone_lo.iter().chain(c.duotone_hi.iter()) {
            v.to_bits().hash(&mut h);
        }
        c.cycle.to_bits().hash(&mut h);
        c.iter_div.hash(&mut h);
        c.offset.to_bits().hash(&mut h);
        // The palette's brightness, contrast and saturation: they change every colored sample.
        self.palette_adjust_sig().hash(&mut h);
        // The inside as the screen shows it under the method on screen. ⛔Left out until
        // 2026-11-19: past 2^33 a settled view went on showing its average in the old inside
        // palette (`--shot-then interior_palette=ice`: the minibrot stayed orange). A palette
        // picker's hover preview joins in `accum_color_sig`.
        self.inside_coloring_sig(self.shown_method(), self.coloring.interior_palette).hash(&mut h);
        // The palette's anti-aliasing (C8): it changes every colored sample.
        self.palette_aa().gpu_word().hash(&mut h);
        // The Julia pane on the set's map (C11).
        (view == 1 && self.julia_linked()).hash(&mut h);
        // The method the view is colored with: a method sheet preview restarts the average too.
        self.shown_method().gpu_id().hash(&mut h);
        // What the frame accumulates (B2): a sample taken with other statistics is another frame.
        // It follows from the method and the band (B3); a change of band is a new view, which
        // starts the average over anyway, so the method's own statistics stand for it.
        c.color_method.orbit_stats().hash(&mut h);
        c.stripe_freq.to_bits().hash(&mut h);
        c.stripe_tail.hash(&mut h);
        c.stripe_tail_len.hash(&mut h);
        // The orbit's shape on the stripe's lane (F3): its kind and tail.
        (c.orbit_shape, c.shape_tail, c.shape_tail_len).hash(&mut h);
        c.trap().key_bits().hash(&mut h);
        c.normalize_live.hash(&mut h);
        c.normalize_fit.hash(&mut h); // or ticking the box would change no pixel until something else did
        c.transfer.hash(&mut h);
        c.wrap.hash(&mut h);
        c.band_texture.hash(&mut h);
        c.band_texture_amount.to_bits().hash(&mut h);
        c.band_texture_near.to_bits().hash(&mut h);
        c.stat_layer.hash(&mut h);
        c.stat_layer_blend.hash(&mut h);
        c.stat_layer_contrast.to_bits().hash(&mut h);
        c.stat_layer_opacity.to_bits().hash(&mut h);
        c.stat_bump.hash(&mut h);
        c.stat_bump_height.to_bits().hash(&mut h);
        c.stat_gloss.hash(&mut h);
        c.stat_gloss_amount.to_bits().hash(&mut h);
        let angle = c.angle_coloring();
        angle.phase.to_bits().hash(&mut h);
        angle.binary.to_bits().hash(&mut h);
        c.steps.hash(&mut h);
        let e = &self.effects;
        e.light.hash(&mut h);
        e.light_angle.to_bits().hash(&mut h);
        e.light_height.to_bits().hash(&mut h);
        let relief = e.relief_light();
        relief.steep_px.to_bits().hash(&mut h);
        relief.highlight.to_bits().hash(&mut h);
        relief.shininess.to_bits().hash(&mut h);
        relief.color.map(f32::to_bits).hash(&mut h);
        e.de.hash(&mut h);
        e.de_strength.to_bits().hash(&mut h);
        e.de_width.to_bits().hash(&mut h);
        e.de_phase.to_bits().hash(&mut h);
        e.edge_shade().mode.hash(&mut h);
        e.edge_curve.hash(&mut h);
        e.edge_width.to_bits().hash(&mut h);
        e.edge_strength.to_bits().hash(&mut h);
        e.edge_color.map(f32::to_bits).hash(&mut h);
        let lines = e.grid_lines(c.rays);
        (lines.draws(), lines.on, lines.rays).hash(&mut h);
        e.grid_spacing.to_bits().hash(&mut h);
        e.grid_width.to_bits().hash(&mut h);
        e.grid_strength.to_bits().hash(&mut h);
        e.grid_color.map(f32::to_bits).hash(&mut h);
        self.render_cfg.aa.hash(&mut h);
        // The fed window and, ⭐W6 (U58), the window actually MAPPED — the shown one, which glides
        // toward the fed one over many frames. Without it an average begun mid-glide went on
        // folding frames colored under a moving window and was presented under a signature that
        // said nothing had changed. The glide lands exactly (`render::norm_glide_step`), so this
        // settles. Only the windows that COLOR the frame (`accum_windows`).
        for r in self.accum_windows(view) {
            r.map(|(lo, hi)| (lo.to_bits(), hi.to_bits())).hash(&mut h);
        }
        // ...and the inside's (C4), while its fit colors the frame.
        for r in self.inside_windows(view) {
            r.map(|(lo, hi)| (lo.to_bits(), hi.to_bits())).hash(&mut h);
        }
        // ...and the statistics' fit, while the layer, the bump or the gloss draws one
        // (`layer_fit`): it is held at rest and its glide lands, so this settles too.
        for r in self.stat_windows(view) {
            r.map(|(lo, hi)| (lo.to_bits(), hi.to_bits())).hash(&mut h);
        }
        // …and the window DRAWN, which glides to the shown one after a change of picture
        // (`render::drawn_norm_step`), and a dissolve from another kind of map still under way
        // (`render::palette_fade_step`): both land exactly, so this settles too.
        self.perf.norm_drawn[view].map(|d| (d.win.0.to_bits(), d.win.1.to_bits())).hash(&mut h);
        self.perf.palette_fade[view].weight().to_bits().hash(&mut h);
        self.perf.palette_phase[view].debt().to_bits().hash(&mut h);
        self.perf.norm_sig[view].hash(&mut h);
        self.perf.norm_locked[view].hash(&mut h);
        h.finish()
    }

    /// The distributions Equalize colors maps view `view` by, fed and shown (coloring plan C6,
    /// C6c): the escape count's, or under the orbit trap its own values' while "Always fit range"
    /// fits them, as [`accum_windows`](Self::accum_windows) picks the windows; none when nothing is
    /// equalized. (The escape count's distribution goes on being measured under the trap: counted,
    /// it would restart the average of a picture it does not color.)
    pub(crate) fn eq_dists(&self, view: usize) -> [Option<&fractadyne_core::coloring::Quantiles>; 2] {
        let p = &self.perf;
        if !(self.coloring.equalize > 0.0) {
            return [None, None];
        }
        if render::fits_own_values(self.shown_method()) {
            if !self.own_fit_on(self.shown_method()) {
                return [None, None];
            }
            return [p.trap_eq_fed[view].as_deref(), p.trap_eq_shown[view].as_deref()];
        }
        [p.eq_fed[view].as_deref(), p.eq_shown[view].as_deref()]
    }

    /// The palette windows, fed and shown, that color view `view`'s frame — the ones an average
    /// must restart for ([`accum_color_sig`](Self::accum_color_sig)); the rule is
    /// [`render::coloring_windows`].
    fn accum_windows(&self, view: usize) -> [Option<(f32, f32)>; 2] {
        let p = &self.perf;
        render::coloring_windows(
            render::fits_own_values(self.shown_method()),
            self.own_fit_on(self.shown_method()),
            [p.norm_pal[view], p.norm_shown[view]],
            [p.trap_pal[view], p.trap_shown[view]],
        )
    }

    /// Everything that colors the inside of a frame colored by `method` with the inside palette
    /// `palette`, hashed: how it is shaded (B5), the palette, whether its fit is on (C4), and its
    /// color as the screen shows it (C1; `view_interior_color`). The inside's fitted windows are
    /// hashed by the caller that needs them (`inside_windows`).
    pub(crate) fn inside_coloring_sig(&self, method: ColorMethod, palette: Option<usize>) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.interior_shading_with(method, palette).gpu_id().hash(&mut h);
        palette.hash(&mut h);
        self.coloring.interior_fit.hash(&mut h);
        for v in self.view_interior_color() {
            v.to_bits().hash(&mut h);
        }
        h.finish()
    }

    /// The inside's windows, fed and shown, while its fit colors view `view`'s frame (C4); none
    /// otherwise, so a window that colors nothing restarts no average.
    fn inside_windows(&self, view: usize) -> [Option<(f32, f32)>; 2] {
        if self.inside_fit_active() {
            [self.perf.inside_pal[view], self.perf.inside_shown[view]]
        } else {
            [None, None]
        }
    }

    /// The live-normalization part of [`accum_color_sig`](Self::accum_color_sig): the fed and the
    /// shown range and the lock. When the whole signature changed and this did not, the coloring
    /// itself did (palette, its animation, effects or settings), which `accum_end_why` says.
    fn accum_norm_sig(&self, view: usize) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        // …and the window drawn: a palette still gliding to the view's own is not its colors yet.
        let [fed, shown] = self.accum_windows(view);
        let [in_fed, in_shown] = self.inside_windows(view);
        for r in [fed, shown, self.perf.norm_drawn[view].map(|d| d.win), in_fed, in_shown] {
            r.map(|(lo, hi)| (lo.to_bits(), hi.to_bits())).hash(&mut h);
        }
        // The statistics' fit (`layer_fit`), as the inside's windows.
        for r in self.stat_windows(view) {
            r.map(|(lo, hi)| (lo.to_bits(), hi.to_bits())).hash(&mut h);
        }
        // Equalize colors (C6, C6c): the distribution the remap is built from, fed and shown.
        for q in self.eq_dists(view) {
            q.map(|q| q.iter().map(|k| k.to_bits()).collect::<Vec<u32>>()).hash(&mut h);
        }
        self.perf.palette_fade[view].weight().to_bits().hash(&mut h);
        self.perf.palette_phase[view].debt().to_bits().hash(&mut h);
        self.perf.norm_sig[view].hash(&mut h);
        self.perf.norm_locked[view].hash(&mut h);
        // A linked Julia pane is drawn under the set's map (C11): the set's window moving is its too.
        if view == 1 && self.julia_linked() {
            self.accum_norm_sig(0).hash(&mut h);
        }
        h.finish()
    }
}

impl FractadyneApp {
    /// The live-render work budget (`WORK_BUDGET`) scaled by the user's `work_budget_scale`. Higher
    /// lets deep/large frames render at fuller resolution (crisper) before the color pass falls back
    /// to a box-filtered upscale — at the cost of frame-rate and GPU-watchdog margin. Export is
    /// unaffected (always full resolution).
    pub(crate) fn effective_work_budget(&self) -> u64 {
        ((WORK_BUDGET as f64) * self.render_cfg.work_budget_scale.clamp(0.25, 8.0)).max(1.0e9) as u64
    }

    /// Request the next animation frame. Frame pacing (the cap) is enforced at the end
    /// of `update`; this just keeps the animation loop alive.
    fn schedule_repaint(&self, ctx: &egui::Context) {
        ctx.request_repaint();
    }

    /// `src` tag for a reading that came from a real GPU timestamp query. The wall-clock fallback
    /// uses a different tag, and the difference is load-bearing for `record_mode_rate` — see there.
    const SRC_GPU_ITERATE: &'static str = "gpu_iterate";

    /// Put a judged reading into this frame's record for view `v` — the typed twin of the
    /// `budget_note` line written beside it (which stays one release as the adapter, design
    /// §5.10 M0). Several readings in one frame keep the last and count all of them.
    #[allow(clippy::too_many_arguments)]
    fn note_reading(
        &mut self,
        v: usize,
        src: &str,
        ms: f64,
        steps: u64,
        before: u64,
        after: u64,
        verdict: u8,
        ok: bool,
        refused: u8,
    ) {
        use diag::frame_record::read_src;
        let lethal = ms >= crate::tunables::cost().tdr_lethal_ms;
        let r = &mut self.perf.rec[v.min(1)];
        r.read_n = r.read_n.saturating_add(1);
        r.read_src = if src == Self::SRC_GPU_ITERATE { read_src::GPU } else { read_src::WALL };
        r.read_ms = ms;
        r.read_steps = steps;
        r.read_budget_before = before;
        r.read_budget_after = after;
        r.read_verdict = verdict;
        r.read_ok = ok;
        r.read_lethal = lethal;
        r.refusal = refused;
        let w = self.perf.witness_pending[v.min(1)].filter(|_| src == Self::SRC_GPU_ITERATE);
        r.read_window_ms = w.map_or(0.0, |w| w.window_ms);
        r.read_queue_empty = w.is_some_and(|w| w.queue_empty);
    }

    /// THE FRAME RECORD'S EMIT (`diag::frame_record`, design W1): complete each view's record with
    /// the end-of-frame state, hand it to the sinks, and reset it for the next frame.
    ///
    /// One row per frame for view 0 ALWAYS, and for view 1 in dual view — a view not built this
    /// frame still gets its row, with `plan_calls == 0`, so "record count == frame count" is a
    /// check that can be made. The blind-tripwire counters are per view (finding U15).
    fn emit_frame_records(&mut self, ctx: &egui::Context, body_ms: f64) {
        let t0 = Instant::now();
        let (wheel, zoom, drag, primary_down, primary_pressed, pointer, space, keys) =
            ctx.input(|i| {
                let down = i.pointer.primary_down();
                (
                    i.smooth_scroll_delta.y,
                    i.zoom_delta(),
                    if down { i.pointer.delta() } else { egui::Vec2::ZERO },
                    down,
                    i.pointer.primary_pressed(),
                    i.pointer.hover_pos(),
                    i.key_down(egui::Key::Space),
                    i.events
                        .iter()
                        .filter(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
                        .count(),
                )
            });
        // Slow-frame readers qualify `last_dt_ms` by this: an interval the app spent waiting for
        // input (the frame before asked for none, `gap_due`) is not slow.
        let repaint = ctx.has_requested_repaint() && self.perf.gap_due;
        let t_ms = (diag::elapsed_s() * 1000.0) as u64;
        for v in 0..if self.dual { 2 } else { 1 } {
            let p = &self.perf;
            let mut r = p.rec[v];
            r.kind = diag::frame_record::kind::FRAME;
            r.frame = p.frame_idx;
            // W6 (U14): what the GPU did with the PREVIOUS frame (its `prepare` ran after that
            // frame's record was emitted) — the truth to hold the app's dispatch stamp against.
            {
                let ran = p.gpu_ran[v].load(std::sync::atomic::Ordering::SeqCst);
                r.prev_gpu_ran = p.frame_idx > 0 && ran >> 8 == p.frame_idx - 1;
                r.prev_gpu_why = if r.prev_gpu_ran { (ran & 0xff) as u8 } else { 0 };
                // …and what its display gate did with the hold the app asked for (W6, schema 12).
                let hold = p.gpu_hold[v].load(std::sync::atomic::Ordering::SeqCst);
                r.prev_gpu_hold = if p.frame_idx > 0 && hold >> 8 == p.frame_idx - 1 { (hold & 0xff) as u8 } else { 0 };
            }
            r.t_ms = t_ms;
            r.view = v as u8;
            r.dual = self.dual;
            r.max_iter = self.render_cfg.max_iter;
            r.auto_iter = self.render_cfg.auto_iter;
            r.boost = p.iter_boost[v];
            r.capped_frac = p.capped_frac[v].unwrap_or(-1.0);
            r.iter_exhausted = p.iter_exhausted[v];
            r.budget_maxed = p.budget_maxed[v];
            r.building = self.recompute_rx[v].is_some();
            r.fe_budget = p.fe_budget[v];
            r.budget_ok = p.fe_budget_ok[v];
            r.bootstrap = p.bootstrap_steps(v);
            r.mode_rate = p.worst_rate_steps_per_ms(v).unwrap_or(0.0);
            r.motion_rate = p.motion_rate_now(v);
            r.wall_fallback = p.wall_fallback;
            r.wall_cap = p.wall_cap[v];
            r.priced_steps = p.fe_steps_last[v];
            r.queue_busy = p.view_outstanding(v) > 0;
            r.full_inflight = p.full_inflight[v];
            r.pin_inflight = p.pin_inflight[v];
            r.pin_escapes = p.pin_escapes[v];
            r.retreat = p.retreat_pending[v];
            r.probe_ms = if v == 0 { p.probe_ms as f32 } else { -1.0 };
            r.walk_restarted = p.walk_restart_pending[v];
            r.hold_floor = p.hold_floor_pending[v];
            r.present_throttle = p.present_throttle;
            r.visible_res = p.visible_res[v];
            r.motion_res = p.motion_res[v];
            r.vis_pass = p.motion_pass_steps_last[v];
            [r.vis_need, r.vis_target, r.vis_pre_scale] = p.vis_sizing[v];
            r.chunk_cursor = p.chunk_cursor[v];
            r.chunk_governed = p.chunk_governed[v];
            r.tile_pending = p.tile_pending[v];
            r.pin_active = p.pin[v].is_some();
            r.hold_verified = p.content[v].hold_verified;
            r.blank_walks = p.content[v].blank_walks;
            r.accum_count = p.accum_count[v];
            r.last_dt_ms = p.last_dt_ms;
            r.body_ms = body_ms;
            r.cap_sleep_ms = p.cap_sleep_ms;
            r.repaint_requested = repaint;
            r.ts_supported = p.ts_supported;
            r.frames_since_reading = p.frame_idx.saturating_sub(p.ts_reading_frame[v]);
            r.frames_since_dispatch = p.frame_idx.saturating_sub(p.fe_dispatch_frame[v]);
            r.last_iterate_ms = p.last_iterate_ms[v];
            r.blind_slow_frames = p.blind_slow_frames[v];
            r.blind_slow_readings = p.blind_slow_readings[v];
            r.blind_warned = p.blind_warned[v];
            if let Some((lo, hi)) = p.norm_range[v] {
                (r.norm_set, r.norm_lo, r.norm_hi) = (true, lo, hi);
            }
            if let Some((lo, hi)) = p.norm_shown[v] {
                (r.norm_shown_set, r.norm_shown_lo, r.norm_shown_hi) = (true, lo, hi);
            }
            r.norm_locked = p.norm_locked[v];
            r.in_wheel = wheel;
            r.in_zoom = zoom;
            r.in_drag_dx = drag.x;
            r.in_drag_dy = drag.y;
            r.in_primary_down = primary_down;
            r.in_primary_pressed = primary_pressed;
            (r.in_pointer_x, r.in_pointer_y) = pointer.map_or((-1.0, -1.0), |q| (q.x, q.y));
            r.in_space = space;
            r.in_keys = keys.min(u8::MAX as usize) as u8;
            r.autopilot = self.autopilot.active;
            if self.autopilot.active {
                r.ap_eval_s = self.autopilot.eval_interval as f32;
                r.ap_speed = self.autopilot.speed as f32;
                r.ap_cap = if self.autopilot.speed_cap.is_finite() { self.autopilot.speed_cap as f32 } else { -1.0 };
            }
            r.zoom_oct_s = p.zoom_oct_s;
            r.rec_us = p.rec_us;
            diag::frame_record::record(r);
            // Beside the lifted decisions, when they are being recorded: the §6.7 regime facts.
            crate::render::decide::record_regime(&r);
        }
        // U39's session counts (`--motiontest` A5/A6): frames by the held frame's floor, and the
        // frames it was shown at the jump floor's clamped scale while the view was MOVING.
        for v in 0..2 {
            let code = self.perf.hold_floor_pending[v].min(4) as usize;
            self.perf.hold_floor_frames[v][code] = self.perf.hold_floor_frames[v][code].wrapping_add(1);
            if code == render::frame_plan::hold_floor::JUMP_BOUND as usize && self.perf.rec[v].interacting {
                self.perf.hold_bound_moving[v] = self.perf.hold_bound_moving[v].wrapping_add(1);
            }
        }
        self.perf.rec = Default::default();
        // The pending per-frame events are this record's; the next one starts empty.
        self.perf.retreat_pending = [0, 0];
        self.perf.walk_restart_pending = [false, false];
        self.perf.hold_floor_pending = [0, 0];
        self.perf.probe_ms = -1.0;
        self.perf.rec_us = t0.elapsed().as_secs_f32() * 1e6;
    }

    /// Log every pass the diagnostic pass clock timed since last frame (instrument
    /// `FRACTADYNE_PASS_CLOCK`), one `[fd-passclock]` line each, in GPU order. `gap` is this pass's
    /// start minus the previous logged pass's end on the same view: NEGATIVE means it began before
    /// that one had finished. Observation only — nothing here feeds a decision.
    fn drain_pass_clock(&mut self) {
        for v in 0..2 {
            let mut got = match self.perf.pass_clock_sink[v].lock() {
                Ok(mut g) if !g.is_empty() => std::mem::take(&mut *g),
                _ => continue,
            };
            got.sort_by(|a, b| a.t0.total_cmp(&b.t0));
            for r in got {
                let range = match r.chunk {
                    Some([lo, hi]) => format!("chunk [{lo},{hi})"),
                    None if r.tiled => "tile".to_string(),
                    None => "full".to_string(),
                };
                let prev = self.perf.pass_clock_prev_t1[v];
                let gap = if prev > 0.0 { format!("{:+.3}", (r.t0 - prev) / 1e6) } else { "-".into() };
                let resolve = if r.r1 > r.r0 && r.r0 > 0.0 {
                    format!(" resolve {:.3} ms (gap {:+.3})", (r.r1 - r.r0) / 1e6, (r.r0 - r.t1) / 1e6)
                } else {
                    String::new()
                };
                // The calibration markers: empty passes either side, each ~0 on a faithful clock.
                let last = r.t1.max(r.r1);
                let markers = format!(
                    " | pre {:.3} (to iter {:+.3}) post {:.3} (after {:+.3}){}",
                    (r.m1 - r.m0) / 1e6,
                    (r.t0 - r.m1) / 1e6,
                    (r.p1 - r.p0) / 1e6,
                    (r.p0 - last) / 1e6,
                    if r.missed > 0 { format!(" missed {}", r.missed) } else { String::new() },
                );
                diag::log_line(
                    "passclock",
                    &format!(
                        "v{v} f{} {range} steps={:.3e} gpu {:.3} ms gap {gap} ms{resolve}{}{markers} t0={:.3} ms",
                        r.frame,
                        r.steps as f64,
                        (r.t1 - r.t0) / 1e6,
                        if r.priced { " PRICED" } else { "" },
                        r.t0 / 1e6,
                    ),
                );
                self.perf.pass_clock_prev_t1[v] = r.p1.max(last);
            }
        }
    }

    /// Fold one measured iterate cost into a view's frame budget. Shared by BOTH measurement
    /// sources — the GPU timestamp readback and the wall-clock fallback — because the arithmetic
    /// must not differ between them: a fallback that walks the budget by different rules is a
    /// second controller to reason about, and this ledger already records what happens when two
    /// paths that should be identical drift apart (five `is_fe` sites, of which one was missed).
    ///
    /// `ms` is how long the dispatch of `steps` nominal steps took. Returns whether the budget
    /// moved. The caller owns the pairing: `steps` must be the count that `ms` actually priced.
    /// `shape`: what a GPU reading timed, from its provenance (W8 rung 1c, `Meter::frame_rate`);
    /// `ReadShape::default()` where none is known.
    fn apply_iterate_measurement(&mut self, v: usize, ms: f64, steps: u64, src: &str, shape: ReadShape) -> bool {
        // THE TIMING WITNESS GUARD (beta.129; `timing_witness`). A GPU reading LONGER than the
        // CPU-side window its pass ran inside did not happen. On the RX 6800 XT, 2 of 1,505 budget
        // readings were, both a walk's empty tail. It prices nothing: not the budget, not the
        // pool, and not the mode rate below, which latches its minimum for the session.
        let witness = self.perf.witness_pending[v.min(1)].filter(|_| src == Self::SRC_GPU_ITERATE);
        if let Some(w) = witness.filter(|w| w.impossible(ms)) {
            let cur = render::budget_base(self.perf.fe_budget[v], self.perf.bootstrap_steps(v));
            diag::budget_note(format!(
                "v{v} {src}={ms:.1}ms steps={:.3e} budget={cur:.3e} IMPOSSIBLE (longer than its \
                 {:.1} ms window) - not priced",
                steps as f64, w.window_ms
            ));
            self.note_reading(v, src, ms, steps, cur, cur, diag::frame_record::verdict::IMPOSSIBLE, false, 0);
            return false;
        }
        // …and one that leaves far more of an EMPTY queue's window unexplained than either tested
        // card ever did (RX 6800 XT max 58 ms, RTX 3080 48 ms, over ~2,500 readings) may be too
        // SHORT — the direction that grows a budget past what the GPU can do. It may shrink the
        // budget, never grow it, directly or through the pool. None has been observed; insurance.
        let short = witness
            .is_some_and(|w| w.queue_empty && w.window_ms - ms > timing_witness::SHORT_SLACK_MS);
        // Zero means "nothing measured yet in this mode" — that is the one case the opening guess
        // is for. ⚠It used to be `.max(TDR_BOOTSTRAP_STEPS)`, which re-raised the budget to the
        // guess before EVERY step, so a converged-low budget was hoisted back up on each reading
        // and could never settle below `bootstrap × TDR_SHRINK_MAX`. That is the same
        // guess-as-a-floor bug as the clamp in `budget_step`, in a second place; see TDR_MIN_STEPS.
        // Record the rate BEFORE pricing: this reading describes the mode we are in now, and the
        // opening guess for the NEXT crossover is only as good as the worst rate we have kept.
        // Deliberately outside the `budget_step` early-return below — a reading that carries no
        // signal for the budget (an undersized dispatch) is still a true measurement of per-step
        // cost, and the pessimistic ones are exactly the ones worth keeping.
        //
        // ⚠GPU TIMESTAMPS ONLY. The wall-clock fallback prices a dispatch by `max_dt` — the frame
        // interval at which the queue finally stalls — which deliberately includes present/vsync
        // wait so the BUDGET errs toward shrinking. That conservatism is wrong for a RATE: it
        // understates steps-per-ms, and because `record_mode_rate` latches the minimum, one
        // wall-clock reading would cap this view's opening guess low for the rest of the session.
        // A device with no timestamps at all therefore records no rate and falls back to the
        // historical constant — the honest degradation, since we genuinely cannot measure per-step
        // cost there.
        if src == Self::SRC_GPU_ITERATE {
            self.perf.record_gpu_reading(v, ms, steps, shape);
        }
        let cur = render::budget_base(self.perf.fe_budget[v], self.perf.bootstrap_steps(v));
        // The arithmetic lives in `render::budget_step` as a pure function so the properties that
        // matter — a slow reading always shrinks, growth is bounded, the clamps hold — are pinned
        // by tests rather than by re-reading this block.
        // A reading the controller judges SLOW is the one that can shrink the budget. Counting
        // them is how the tripwire below tells "the budget is right" from "the budget is blind".
        if ms > crate::tunables::cost().tdr_budget_ms {
            let vb = v.min(1);
            self.perf.blind_slow_readings[vb] = self.perf.blind_slow_readings[vb].saturating_add(1);
        }
        let explicit = !self.render_cfg.auto_iter;
        let direct = render::budget_step(cur, steps, ms, explicit);
        // `READING_POOL`: a reading the rule discards joins the view's pool, and a pool that has
        // become representative is priced as one reading (see `render::ReadingPool` — while the
        // view moves, every reading is a discarded one). A reading priced directly supersedes it.
        let vb = v.min(1);
        let mut pooled = None;
        if direct.is_some() {
            self.perf.reading_pool[vb] = render::ReadingPool::default();
        } else if crate::tunables::cost().reading_pool == 1 && src == Self::SRC_GPU_ITERATE && !short {
            if let Some((ps, pms, pn)) = render::pool_step(
                &mut self.perf.reading_pool[vb],
                steps,
                ms,
                cur,
                self.perf.frame_idx,
                self.perf.mode_switch_frame[v],
                self.perf.view_gen[vb],
            ) {
                pooled = render::budget_step(cur, ps, pms, explicit);
                diag::budget_note(format!(
                    "v{v} POOLED {pn} discarded readings: steps={:.3e} ms={pms:.1} budget={cur:.3e}{}",
                    ps as f64,
                    if pooled.is_some() { "" } else { " (still not priceable)" }
                ));
                if diag::trace_on("gpu") {
                    diag::trace(
                        "gpu",
                        format!("view={v} pooled {pn} readings: steps={:.3e} ms={pms:.1}", ps as f64),
                    );
                }
            }
        }
        let Some((next, ok)) = direct.or(pooled) else {
            diag::budget_note(format!(
                "v{v} {src}={ms:.1}ms steps={:.3e} budget={cur:.3e} DISCARDED (under 0.7x budget \
                 and not slow)",
                steps as f64
            ));
            self.note_reading(v, src, ms, steps, cur, cur, diag::frame_record::verdict::DISCARDED, false, 0);
            if diag::trace_on("gpu") {
                diag::trace(
                    "gpu",
                    format!(
                        "view={v} {src}={ms:.1}ms IGNORED (steps={:.3e} < 0.7×budget)",
                        steps as f64
                    ),
                );
            }
            return false;
        };
        // ⭐THE CALIBRATED CLIMB (`render::calibrated_climb`): growth from a reading of THIS
        // dispatch far under the target goes up to ×4 where the calibration bounds every dispatch
        // of the mode. Before the gates below, so a rebuild, the dead-man and a short witness still
        // refuse it; a pooled price (discarded readings summed) keeps the ×1.5 walk (measured
        // 2026-11-18 at the maintainer's window size: letting it climb too changed nothing once a
        // reprojecting view's own readings reach the budget).
        let next = if direct.is_some() && self.perf.calibrated_mode(v) {
            render::calibrated_climb(cur, next, ms, explicit)
        } else {
            next
        };
        // Refuse to bank growth measured while this view's reference is being REBUILT — the frame
        // was priced against an orbit that is about to be replaced. See `budget_after_build_gate`.
        let building = self.recompute_rx[v].is_some();
        // What the reading asked for BEFORE the gate — the only way to record a refusal as a
        // refusal rather than as a reading that happened to ask for nothing.
        let asked = next;
        // The wall-clock dead-man is latched: the budget may fall, not climb, until a quick frame.
        let blind = crate::tunables::cost().dead_man == 1 && self.perf.blind_warned[v.min(1)];
        let next = if short || blind { next.min(cur) } else { next };
        let (next, ok) = render::budget_after_build_gate(cur, next, ok, building);
        if building && next == cur {
            diag::trace(
                "gpu",
                format!("view={v} {src}={ms:.1}ms growth REFUSED — reference rebuild in flight"),
            );
        }
        // ⚠ALWAYS logged, not trace-gated: a reading in the watchdog band means this frame came
        // within roughly 2× of losing the device, and both 2026 field losses show only three or
        // four such frames between the first one and the end. If it happens in the field the log
        // must already say so — by the time anyone thinks to enable a trace, the run is over.
        if ms >= crate::tunables::cost().tdr_lethal_ms {
            // Shed this view's earned chunk-band licenses along with the budget. The budget cut
            // already reaches the window (`budget_step.min(chunk_band_license(..))`), but only
            // while `budget_step` is the smaller term — and it floors at 256. The license is the
            // other term, and nothing else here can lower it: the cliff rule that would runs only
            // on a pass the walk judged drained, which a saturated queue stops producing exactly
            // when this fires. Output-neutral (see `chunk_band_retreat`).
            render::chunk_band_retreat(&mut self.perf.chunk_bands[v.min(1)]);
            self.perf.chunk_onset_work[v.min(1)] = 0;
            // …and the costs a span is bounded by (`PIN_SPAN_PRICED`): they priced what came back lethal.
            self.perf.chunk_band_ms[v.min(1)] = [0.0; crate::tunables::CHUNK_BANDS];
            // What the retreat REACHED (W3 gate 2): every live dispatch sizes from the budget, so
            // the next one is below the lethal one only if the new budget is.
            let outcome = render::retreat_outcome(steps, next);
            let vb = v.min(1);
            self.perf.retreat_last[vb] = Some(outcome);
            self.perf.retreat_pending[vb] = self.perf.retreat_pending[vb].max(outcome.code());
            diag::log_line(
                "render",
                &format!(
                    "⚠LETHAL-BAND FRAME: view={v} {src}={ms:.0}ms (band ≥{:.0}ms) steps={:.3e} \
                     budget={:.3e} sa_skip={} res={}x{} — emergency retreat to {:.3e}{}",
                    crate::tunables::cost().tdr_lethal_ms,
                    steps as f64,
                    cur as f64,
                    self.perf.last_sa_skip_v[vb],
                    self.perf.last_res_v[vb][0],
                    self.perf.last_res_v[vb][1],
                    next as f64,
                    match outcome {
                        render::RetreatOutcome::Applied { .. } => String::new(),
                        render::RetreatOutcome::NoActuatorReachable { .. } => format!(
                            " — ⚠RETREAT REACHED NOTHING: the budget is at its floor ({:.3e}), not below \
                             the lethal dispatch ({:.3e}); no actuator the retreat drives can make the \
                             next one smaller",
                            next as f64, steps as f64
                        ),
                    }
                ),
            );
        }
        self.perf.last_iterate_ms[v] = ms;
        self.perf.fe_budget_ok[v] = ok;
        if diag::trace_on("gpu") {
            diag::trace(
                "gpu",
                format!(
                    "view={v} {src}={ms:.1}ms cur={:.3e} -> next={:.3e} ok={ok}",
                    cur as f64, next as f64
                ),
            );
        }
        let moved = next != self.perf.fe_budget[v];
        diag::budget_note(format!(
            "v{v} {src}={ms:.1}ms steps={:.3e} budget={cur:.3e} -> {:.3e}{} ok={ok}",
            steps as f64,
            next as f64,
            if moved { "" } else { " (unchanged)" },
        ));
        {
            use diag::frame_record::{refusal, verdict};
            // The REASON growth was refused, recorded rather than left to be inferred from an
            // "(unchanged)" line — the refusal itself was trace-gated, i.e. absent in the field.
            // Exactly `budget_after_build_gate`'s refusal condition.
            let refused = if short && asked > cur {
                refusal::SHORT
            } else if blind && asked > cur {
                refusal::BLIND
            } else if building && asked > cur {
                refusal::BUILDING
            } else {
                0
            };
            let v8 = if moved { verdict::MOVED } else { verdict::UNCHANGED };
            self.note_reading(v, src, ms, steps, cur, next, v8, ok, refused);
        }
        if render::blind_reset_on(cur, next) {
            // The budget SHRANK — the controller reacted to the slowness — so this view's run of
            // slow frames has an explanation. Start its tripwire count again. ⚠Not on growth: see
            // `render::blind_reset_on` (finding U15).
            let vb = v.min(1);
            self.perf.blind_slow_frames[vb] = 0;
            self.perf.blind_slow_readings[vb] = 0;
            self.perf.blind_warned[vb] = false;
        }
        self.perf.fe_budget[v] = next;
        moved
    }

    /// Live `(rebase, bla_skip)` from the last counter readback, or `(0, 0)` if none has landed.
    /// Both are stored biased by one so a genuine zero is distinguishable from "never published" —
    /// and a genuine zero is the interesting reading here, not a missing one.
    fn live_work_counters(&self, v: usize) -> (u64, u64) {
        let packed = self.perf.work_sink[v].load(std::sync::atomic::Ordering::SeqCst);
        if packed == 0 {
            return (0, 0);
        }
        ((packed >> 32).saturating_sub(1), (packed & 0xFFFF_FFFF).saturating_sub(1))
    }

    /// WALL-CLOCK FALLBACK for the frame budget, used once `wall_fallback` trips (no GPU
    /// timestamps, or a sink that never delivers). Called from the frame-interval capture, which
    /// is the one point where the interval, `prev_real`, and `fe_steps_last` all describe the SAME
    /// frame — the controller runs earlier in `update` and would pair a time with the wrong step
    /// count, and `build_params` runs later and would pair it with the next frame's.
    ///
    /// Precedent: the AIMD motion-resolution controller has always sized the moving frame from the
    /// measured frame interval, needs no device feature, and cannot hang. This is the same signal
    /// applied to the settled budget. It reads HIGH — the interval also contains present, the CPU
    /// side, and the other view — so the budget settles a little low, which is the safe direction.
    /// A dispatch that fits inside a vsync cannot be distinguished from a much cheaper one, but
    /// that only means the climb keeps growing at `TDR_GROW_MAX` until a frame is genuinely slow,
    /// which is exactly the intended search.
    fn wall_clock_budget_tick(&mut self, dt_ms: f64) {
        if !self.perf.wall_fallback || !(dt_ms > 0.01) {
            return;
        }
        // Present-throttled: the interval measures the compositor, and pricing by it walks the
        // budget on a clock the GPU never saw. FREEZE — no growth (the beta.48 lesson stands),
        // no shrink (the 2026-09-04 crush) — until presents behave again.
        if self.perf.present_throttle >= render::PRESENT_THROTTLE_FRAMES {
            return;
        }
        for v in 0..2 {
            // ⭐**A DISPATCH IS NOT PRICED BY THE INTERVAL IT WAS SUBMITTED IN.** Submission is
            // asynchronous: the frame that queues 2 s of GPU work returns from `update` in a
            // vsync-shaped ~17 ms, and the cost only surfaces when the queue backs up and stalls a
            // later acquire. With `desired_maximum_frame_latency: 1` that is the NEXT acquire, so
            // the cost shows up one interval late — which is exactly what `aa_probe` below already
            // does ("costed as the max frame interval over F+1..=F+2"). This function used to pair
            // THIS frame's step count with the interval that ended before its work did, and the
            // error is not small: at the beta.48 device loss it read **18.4 ms for a frame that
            // took 1070 ms**, grew the budget 4.0e8 → 6.0e8 on that, and the next dispatch measured
            // **2136 ms** and took the device out. A 58× underestimate, in the direction of growth.
            //
            // So arm a probe at dispatch and cost it as the MAX interval over the following two
            // frames. Max, not mean: one of those intervals is the stall, the others are whatever
            // the loop did while waiting, and a stall is the signal.
            //
            // Only arm on a frame that REALLY re-iterated. `fe_dispatch_frame` is stamped when the
            // pass is encoded and `frame_idx` has not advanced yet, so equality means "the frame
            // just drawn ran the pass and left its step count in `fe_steps_last`". Pricing a
            // reprojection or a key-unchanged frame the GPU deduped away would authorize the
            // budget off an interval that measured nothing.
            let dispatched = self.perf.fe_dispatch_frame[v] == self.perf.frame_idx;
            let (probe, priced) = render::wall_probe_step(
                self.perf.wall_probe[v],
                dispatched,
                self.perf.fe_steps_last[v],
                self.perf.frame_idx,
                dt_ms,
            );
            self.perf.wall_probe[v] = probe;
            if let Some((ms, steps)) = priced {
                // ⚠It does NOT clear the motion-jam backlog (`full_inflight`) any more (U46). It used
                // to, on the grounds that "the interval at which the queue finally stalls proves the
                // whole queue drained" — but the interval proves no such thing (the frame after a
                // big dispatch is quick while the GPU still runs it: 7.4 ms after an 8.06e9-step
                // tile on the RX 6800 XT), and zeroing the count, the owed registrations and the
                // fired callbacks re-admitted full-size dispatches the GPU had not finished, the
                // crash-1787275348-0 shape. Completion callbacks retire the backlog here as they do
                // everywhere else; they work without timestamps.
                self.apply_iterate_measurement(v, ms, steps, "wall_iterate", ReadShape::default());
                self.perf.fed_frame[v] = self.perf.frame_idx;
            }
        }
    }
}

// ================================================================================================
// impl FractadyneApp - Small utilities
// ================================================================================================

impl FractadyneApp {

    /// UTC civil date/time `(year, month, day, hour, min, sec)` from a Unix timestamp
    /// (Hinnant's civil-from-days algorithm).
    fn civil_utc(secs: u64) -> (i64, i64, i64, u64, u64, u64) {
        let days = (secs / 86400) as i64;
        let rem = secs % 86400;
        let (hh, mm, sss) = (rem / 3600, (rem % 3600) / 60, rem % 60);
        let z = days + 719468;
        let era = if z >= 0 { z } else { z - 146096 } / 146097;
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = if m <= 2 { y + 1 } else { y };
        (y, m, d, hh, mm, sss)
    }

    /// UTC `YYYY-MM-DD HH:MM:SS` from a Unix timestamp.
    fn utc_date_string(secs: u64) -> String {
        let (y, m, d, hh, mm, sss) = Self::civil_utc(secs);
        format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{sss:02} UTC")
    }

    /// Frame size for a headless harness: `--size W|WxH` (with `--height` overriding the height)
    /// when given, else the harness's own default. Shares the tour flags so every harness takes
    /// the same size options.
    fn tour_size_or(&self, dw: u32, dh: u32) -> (u32, u32) {
        let w = self.render_cli.tour_cfg.width.unwrap_or(dw).clamp(16, 16384);
        let h = self
            .render_cli.tour_cfg
            .height
            .unwrap_or(if self.render_cli.tour_cfg.width.is_some() { (w * 9 / 16).max(16) } else { dh })
            .clamp(16, 16384);
        (w, h)
    }

    /// Filename-safe `YYYYMMDD_HHMMSS` stamp (local-readable, sorts chronologically).
    fn file_stamp(secs: u64) -> String {
        let (y, m, d, hh, mm, sss) = Self::civil_utc(secs);
        format!("{y:04}{m:02}{d:02}_{hh:02}{mm:02}{sss:02}")
    }
}

// ================================================================================================
// The frame loop
// ================================================================================================

impl eframe::App for FractadyneApp {
    /// `--uitest`'s life-draw step: one queued pointer event a frame, into the app's OWN input —
    /// egui then handles it exactly as a real mouse. Nothing is sent to the desktop.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        // The keys a step holds down (`uitest_modifiers`), on the app's own input only.
        if self.harness.uitest_modifiers != egui::Modifiers::NONE {
            raw_input.modifiers = self.harness.uitest_modifiers;
        }
        // The `palette-*` steps' keys and text, one batch a frame (an empty batch keeps the window
        // counted as focused for that frame). A key's own modifiers are held for its frame too:
        // `key_pressed` reads the held state, `consume_key` the event's.
        if let Some(batch) = self.harness.uitest_keys.pop_front() {
            raw_input.focused = true;
            for e in &batch {
                if let egui::Event::Key { modifiers, .. } = e {
                    raw_input.modifiers = *modifiers;
                }
            }
            raw_input.events.extend(batch);
            ctx.request_repaint();
        }
        // The `animating-*` steps (stage B10): the clocks while Pause all holds them.
        if self.harness.uitest.is_some() {
            self.uitest_note_held_clocks();
            // The `extras-*` steps (stage B11): the switches the frame after Turn off extras.
            self.uitest_note_extras();
        }
        // ⚠An event aimed at the light dial waits until the dial has stayed put a frame: the step
        // opens the Effects section and scrolls it into view, both animated, and an event placed
        // by the last frame's rect landed where the dial had been (the full walk, 2026-11-22: a
        // drag to the dial's top came out below its middle, 3pi/2). At most 120 frames a step:
        // a dial that never draws still lets the step end, and its check says where it was.
        use crate::UiPointer::{
            AngleTrackMove, FormulaTrackMove, LightDialMove, LightDialPress, LightDialRelease,
            SpotMove, SpotPress, SpotRelease, ViewDialMove, ViewDialPress, ViewDialRelease,
        };
        let dial = match self.harness.uitest_pointer.front() {
            Some(LightDialMove(..) | LightDialPress(..) | LightDialRelease(..)) => Some(self.perf.layout.light_dial),
            // Only the first: the slider's section opens as the step begins, and a drag's own events
            // follow one another at once.
            Some(FormulaTrackMove(_)) if !ctx.input(|i| i.pointer.any_down()) => Some(self.perf.layout.formula_track),
            Some(AngleTrackMove(_)) if !ctx.input(|i| i.pointer.any_down()) => Some(self.perf.layout.angle_track),
            Some(ViewDialMove(..) | ViewDialPress(..) | ViewDialRelease(..)) => Some(self.perf.layout.view_dial),
            Some(SpotMove(s) | SpotPress(s)) => Some(self.perf.layout.spot(*s)),
            // The release follows its press at once.
            Some(SpotRelease(_)) => None,
            _ => None,
        };
        if let Some(now) = dial {
            let still = now.is_some() && now == self.harness.uitest_dial_seen;
            self.harness.uitest_dial_seen = now;
            if !still && self.harness.uitest_dial_waits < 120 {
                self.harness.uitest_dial_waits += 1;
                ctx.request_repaint();
                return;
            }
        }
        let fed = self.harness.uitest_pointer.pop_front();
        // A case 7 walk step holds the UI thread here, before the frame's own work (the walk's `UiHold`).
        if let Some(h) = self.harness.uitest_hold.as_mut() {
            let ms = h.frame(fed);
            if ms > 0 {
                let t = Instant::now();
                std::thread::sleep(std::time::Duration::from_millis(ms));
                h.took(t.elapsed().as_secs_f64() * 1000.0);
            }
        }
        if let Some(p) = fed {
            if let Some(e) = self.life_pointer_event(ctx, p) {
                if let (crate::UiPointer::CycleTrackPress | crate::UiPointer::CycleTrackRelease, Some(t)) = (p, raw_input.time) {
                    self.harness.uitest_slider_times.push((matches!(p, crate::UiPointer::CycleTrackPress), t));
                }
                raw_input.events.push(e);
            }
        }
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let frame_start = Instant::now();
        // Heartbeat: a frame loop that stops arriving here is a hang (D1.4), unless the last frame
        // asked for none (`diag::Frame`: the app was waiting for input). Ends with `update`.
        let _frame = diag::frame_begin(ctx);
        // Where this frame's clicks landed, before any widget asks: a slider's double-click counts
        // only if both clicks were on it (`slider_double_clicked`).
        crate::ui::note_clicks(ctx);
        // Until start-up's shaders are built (`startup_shaders`), the window shows a screen saying
        // so and nothing else runs: everything below may need the renderer. The fonts first, so the
        // screen reads in Japanese and Chinese too.
        if !matches!(self.startup_gpu, startup_shaders::StartupGpu::Ready) {
            crate::theme::ensure_fonts(ctx, &crate::i18n::active().script);
            if !self.startup_gpu_ready(ctx, frame) {
                return;
            }
        }
        // Whether the interval ending now was owed: the last frame asked for this one. (A stalled
        // frame is still caught: `--recordtest` wedges one and asserts both the watchdog's row and
        // the tripwire.)
        self.perf.gap_due = diag::last_frame_asked();
        // Record the on-screen view so a device loss can write it as a loadable `.fdn` beside the
        // crash report (the manifest omits the coordinates). Cheap; must run before the GPU submit.
        self.stash_crash_view();
        // Settings ▸ Rendering ▸ Second graphics card: start, stop or replace the worker as the
        // setting says.
        self.drive_worker_setting(ctx);
        // The fonts follow the language: Japanese and Chinese bring in the system's font for them.
        crate::theme::ensure_fonts(ctx, &crate::i18n::active().script);
        // The driver's shader cache stopped keeping compiled shaders: say so once (`driver_cache`).
        self.check_driver_shader_cache();
        // While the center still sits exactly on a coordinate expression, top its precision up to
        // whatever the current zoom needs — so zooming straight into an exact landmark stays exact
        // rather than freezing at the digits it was entered with. Cheap no-op once off-point.
        self.refresh_center_expr();

        // `FRACTADYNE_TRACE=dpi` — one line per real change of scale factor or window size.
        //
        // ⭐For the 2026-09-04 field report: dragging between monitors of different scaling can
        // resize the window erratically and grow it without bound. We request no resize of our own
        // outside `--shot`, and eframe is built without `persistence`, so nothing here restores a
        // geometry — the cause is upstream (winit #4041, Windows 11 24H2+; egui #7648, still open
        // at egui 0.33.1, so it is NOT fixed by upgrading). What we lacked was any RECORD: nothing
        // logged scale factor or window size, so a recurrence produced no evidence at all.
        // ⚠Read the PHYSICAL column. A healthy transition holds the logical size and rescales the
        // physical one by exactly the new factor; the bug is the physical size ratcheting up
        // beyond that, and egui #7648 reports the scale factor flipping repeatedly (1.0 ↔ 1.75)
        // as it happens — which this makes visible as a burst of lines.
        if diag::trace_on("dpi") {
            let r = ctx.screen_rect();
            let now =
                render::DpiState { ppp: ctx.pixels_per_point(), logical: [r.width(), r.height()] };
            if render::dpi_changed(self.perf.last_dpi, now) {
                let (p, w) = (now.physical(), self.perf.last_dpi);
                diag::trace(
                    "dpi",
                    format!(
                        "scale {:.4} -> {:.4} | logical {:.1}x{:.1} -> {:.1}x{:.1} | \
                         PHYSICAL {:.0}x{:.0} -> {:.0}x{:.0}",
                        w.ppp, now.ppp,
                        w.logical[0], w.logical[1], now.logical[0], now.logical[1],
                        w.physical()[0], w.physical()[1], p[0], p[1],
                    ),
                );
                self.perf.last_dpi = now;
            }
        }
        // Surface a deferred startup warning (e.g. a session saved by a newer build) as a toast,
        // once, on the first frame where the UI exists.
        // Surface a toast queued from a context without an `egui::Context` (e.g. a bookmark
        // auto-save failure in `save_bookmarks`).
        // ⚠ONE toast, both texts: there is one toast slot, and setting it twice in a frame showed only
        // the second — a session notice was lost behind a library notice (review 2026-11-16).
        let queued: Vec<String> = [self.pending_state_warning.take(), self.pending_toast.take()].into_iter().flatten().collect();
        if !queued.is_empty() {
            self.set_toast(queued.join("\n"), ctx);
        }
        // ⭐**Record every real change in window size or scale**, unconditionally and cheaply.
        // The monitor-drag growth has now produced three crash reports, and every one of them named
        // only the size the window ENDED at — never how it got there. A resize is a rare event, so
        // one line per genuine change costs nothing and makes the next occurrence self-documenting
        // in the log a crash report already quotes.
        // ⚠Not behind `FRACTADYNE_TRACE=dpi`: the whole problem is that nobody has the trace
        // switched on at the moment it happens.
        {
            let ppp = ctx.pixels_per_point();
            let sz = ctx.screen_rect().size();
            let now = (sz.x, sz.y, ppp);
            let moved = self.last_window_geom.is_none_or(|(w, h, p): (f32, f32, f32)| {
                (w - now.0).abs() > 0.5 || (h - now.1).abs() > 0.5 || (p - now.2).abs() > 1.0e-3
            });
            if moved {
                let prev = self.last_window_geom;
                self.last_window_geom = Some(now);
                diag::log_line(
                    "dpi",
                    &format!(
                        "window {:.0}x{:.0} pt @ {:.3}x = {:.0}x{:.0} px (device max {})",
                        now.0,
                        now.1,
                        ppp,
                        now.0 * ppp,
                        now.1 * ppp,
                        self.max_texture_dim,
                    ),
                );
                // ⭐⭐**Undo the doubled DPI application that makes the window grow.**
                //
                // Measured, 2026-09-07 (`fd-dpi` log of a beta.63 session): dragging between a
                // 1.5× and a 1.25× monitor multiplied the window's LOGICAL size by 1.20 on each
                // round trip — 1850 → 2224 → 2672 → 3209 → 3854 pt — and between 1.5× and 1.0× by
                // 1.50: 3854 → 5789 → 8691 pt (13037 px). **The growth factor is exactly the ratio
                // of the two monitors' scale factors**, i.e. the scale change is applied twice.
                //
                // ⚠**The second application lands 80–220 ms later, at CONSTANT scale** — the
                // scale-change frame itself is correct, and a later frame inflates it. So this
                // cannot key off the scale change alone; it remembers the logical size from before
                // the change and puts it back if a later frame has grown it.
                //
                // A DPI change is *supposed* to preserve logical size — that is what keeps a window
                // looking the same size to the user — so restoring it is the correct behavior, not
                // a hack around it. ⚠**Growth only, and only briefly**: it never shrinks a window
                // the user is enlarging, and the guard expires, so a deliberate resize a moment
                // later is untouched.
                // On a scale change, ANCHOR the size from before it — but only the first time in a
                // burst, so a window flip-flopping at a monitor boundary keeps the size it had when
                // it left, not the already-inflated one from halfway through.
                if let Some((pw, ph, pp)) = prev {
                    if (pp - ppp).abs() > 1.0e-3 {
                        let t = ctx.input(|i| i.time);
                        let (aw, ah, born) =
                            self.dpi_hold.map_or((pw, ph, t), |(w, h, _, b)| (w, h, b));
                        self.dpi_hold = Some((aw, ah, t, born));
                    }
                }
            }

            // ⭐⭐**Correct only once the scale has SETTLED — never mid-drag.**
            //
            // The first version restored the size the instant it saw growth, and the log of a real
            // drag (2026-09-07) showed why that is wrong: at a monitor boundary Windows flip-flops
            // the DPI every 40–110 ms for seconds at a time, and a size change while the window
            // straddles the edge can shift which monitor owns most of it — so correcting there feeds
            // the very oscillation the user feels as the window "sticking in the middle and bouncing"
            // (their report, and it fired **42 times** in one drag). Waiting for the scale to hold
            // still keeps us out of that loop entirely: during the bounce we touch nothing, and the
            // one correction lands after the window has come to rest on a monitor.
            //
            // ⚠The anchor deliberately survives the whole burst, so a bounce that compounds ×1.2
            // several times is undone in one step rather than chased.
            if let Some((hw, hh, since, born)) = self.dpi_hold {
                let now_t = ctx.input(|i| i.time);
                if now_t - born > DPI_ANCHOR_MAX_SECS {
                    // A burst that has flipped for this long is no longer one crossing; the size it
                    // started at is not the size to put back.
                    self.dpi_hold = None;
                } else if now_t - since > DPI_SETTLE_SECS {
                    let (cw, ch) = (ctx.screen_rect().width(), ctx.screen_rect().height());
                    // ⚠⚠**Both directions.** The doubled application multiplies the logical size by
                    // the scale RATIO whichever way the window travels, so crossing one way inflates
                    // it and the other way deflates it by the same factor. Correcting only growth
                    // (the first version) left the shrink uncorrected, and a real session walked a
                    // window from 1280 down to **425 points** that way — the same bug, wearing the
                    // opposite sign. A DPI change should preserve logical size in either direction.
                    let grew = cw > hw * DPI_GROWTH_TRIP || ch > hh * DPI_GROWTH_TRIP;
                    let shrank = cw * DPI_GROWTH_TRIP < hw || ch * DPI_GROWTH_TRIP < hh;
                    if grew || shrank {
                        diag::log_line(
                            "dpi",
                            &format!(
                                "settled {:.2}× after a scale change — restoring {hw:.0}x{hh:.0} pt",
                                cw / hw.max(1.0)
                            ),
                        );
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(hw, hh)));
                    }
                    self.dpi_hold = None;
                }
            }
        }
        // Rasterize the export watermark once from the font atlas (main thread — the export worker
        // has no egui context). Lazy so it uses the loaded fonts + final DPI.
        if self.watermark && self.watermark_overlay.is_none() {
            self.watermark_overlay = export::build_watermark_overlay(ctx);
        }
        // Apply the UI scale preference (egui zoom factor) when it changes.
        if (ctx.zoom_factor() - self.ui_scale).abs() > 1.0e-4 {
            ctx.set_zoom_factor(self.ui_scale);
        }
        // GPU handles for offline export (cloned Arcs; cheap).
        let gpu = frame
            .wgpu_render_state()
            .map(|rs| (rs.device.clone(), rs.queue.clone()));
        self.gpu = gpu.clone();
        self.render_state = frame.wgpu_render_state().cloned();
        // A custom formula compiling off the render thread: switch to it once its pipelines exist.
        self.poll_formula_compile(ctx);
        // The coloring hook: a saved file rebuilt, and its color pipeline made before a frame needs it.
        self.poll_coloring_hook(ctx);
        self.report_other_work();
        self.trap_fit_step(ctx);
        // Motion-jam bookkeeping: retire completed full-size dispatches (the callbacks fired
        // since last frame), then arm registrations owed from LAST frame's dispatches — eframe
        // has submitted that work by now, so `on_submitted_work_done` covers it and nothing
        // newer. Order matters within the frame: drain before arming, so a callback can never
        // retire the dispatch whose registration it accompanies.
        if let Some((_, q)) = gpu.as_ref() {
            for v in 0..2 {
                let done = self.perf.full_done[v].swap(0, std::sync::atomic::Ordering::Relaxed);
                self.perf.full_inflight[v] = self.perf.full_inflight[v].saturating_sub(done);
                for _ in 0..std::mem::take(&mut self.perf.full_reg_pending[v]) {
                    let c = self.perf.full_done[v].clone();
                    q.on_submitted_work_done(move || {
                        c.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    });
                }
                // The pinned-refresh pass gate, same protocol (see `Perf::pin_inflight`). The
                // callback also stamps WHEN the pass completed, so its price is exact rather
                // than quantized to the frame the completion is noticed in.
                let done = self.perf.pin_done[v].swap(0, std::sync::atomic::Ordering::Relaxed);
                self.perf.pin_inflight[v] = self.perf.pin_inflight[v].saturating_sub(done);
                for _ in 0..std::mem::take(&mut self.perf.pin_reg_pending[v]) {
                    let c = self.perf.pin_done[v].clone();
                    let at = self.perf.pin_done_at[v].clone();
                    q.on_submitted_work_done(move || {
                        at.store(app_micros(), std::sync::atomic::Ordering::Relaxed);
                        c.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    });
                }
                // B4's wall cap, priced by COMPLETION (`render::wall_cap_step`): each completion the
                // callbacks recorded since last frame, once. Not while presents are throttled: the
                // callbacks fire when the queue is polled, at the throttled frame rate, so a ~1 Hz
                // background window would price every dispatch at ~1 s and walk the cap to the floor
                // (the 2026-09-04 crush, 6 h at the bootstrap, moved from the budget to the cap).
                let done = self.perf.view_last_done(v);
                if done.seq > self.perf.view_priced_seq[v] {
                    self.perf.view_priced_seq[v] = done.seq;
                    if self.perf.present_throttle < render::PRESENT_THROTTLE_FRAMES {
                        let was = render::WallState { cap: self.perf.wall_cap[v], excused: self.perf.wall_excused[v] };
                        let now = render::wall_price(was, &mut self.perf.wall_quick, &done, !self.render_cfg.auto_iter);
                        (self.perf.wall_cap[v], self.perf.wall_excused[v]) = (now.cap, now.excused);
                        if now.excused != 0 {
                            if let Some(held) = self.perf.wall_excused_line[v].admit(diag::elapsed_ms(), 2_000) {
                                diag::log_line(
                                    "render",
                                    &format!(
                                        "v{v}: a {:.3e}-step job came back after {:.0} ms behind the app's own thumbnails; \
                                         its wall cap stays {} (a job of {:.3e} has come back at once){}",
                                        done.steps as f64,
                                        done.price_us as f64 / 1000.0,
                                        if now.cap == 0 { "off".to_string() } else { format!("{:.3e}", now.cap as f64) },
                                        self.perf.wall_quick.get(done.mode as usize).map_or(0.0, |&q| q as f64),
                                        if held > 0 { format!(" (+{held} held back)") } else { String::new() },
                                    ),
                                );
                            }
                        }
                    }
                }
                // The settle-tile gate (see `Perf::view_reg_pending`): one registration covers all
                // of this view's work submitted so far.
                if std::mem::take(&mut self.perf.view_reg_pending[v]) {
                    let seq = self.perf.view_reg_seq[v] + 1;
                    self.perf.view_reg_seq[v] = seq;
                    self.perf.view_reg_at[v] = app_micros();
                    let at = render::work_sent_at(self.perf.view_dispatch_at[v], self.perf.update_done_at);
                    let steps = self.perf.view_dispatch_steps[v];
                    let (mode, behind) = (self.perf.budget_mode[v], self.perf.other_work.ahead_of(at));
                    let done = self.perf.view_done[v].clone();
                    q.on_submitted_work_done(move || {
                        let price_us = app_micros().saturating_sub(at);
                        if let Ok(mut d) = done.lock() {
                            if seq > d.seq {
                                *d = render::ViewDone { seq, price_us, steps, mode, behind };
                            }
                        }
                    });
                }
            }
            // The timing witness: the previous frame's work (`frame_idx` is not yet advanced) has
            // been submitted — stamp when it completes.
            self.perf.witness.arm_done(q, self.perf.frame_idx, app_micros);
        }
        // Adapter name for the --uitest report header (once is enough; cheap to read each frame).
        let gpu_name = frame.wgpu_render_state().map(|rs| rs.adapter.get_info().name);
        if let Some(rs) = frame.wgpu_render_state() {
            driver_cache::set_vendor(rs.adapter.get_info().vendor);
        }
        // The ADAPTER limit, not the device's: see `attach_bytes_per_sample`.
        let adapter_attach = frame
            .wgpu_render_state()
            .map(|rs| rs.adapter.limits().max_color_attachment_bytes_per_sample);
        // Capability probe, once. Recorded for the crash report and the perf HUD only — the
        // wall-clock fallback trips on observed starvation, not on this bit, so a device that
        // advertises the feature but never delivers a reading is covered too. Deliberately NOT
        // used to size anything: cost here is data-dependent, not hardware-dependent (the same
        // nominal step count measured 114 ms at one location and 1147 ms at another on the SAME
        // GPU), so a capability-derived cost model would be confidently wrong exactly where it
        // matters.
        //
        // ⭐On the first frame that HAS a device, not on frame 0 (W7, U1's capability latch): a
        // probe that ran once and found no device left the walk off for the whole session, silently.
        if self.perf.actuators.is_none() {
            if let Some((dev, _)) = &gpu {
                self.perf.ts_supported =
                    dev.features().contains(eframe::wgpu::Features::TIMESTAMP_QUERY);
                // Whether the live iteration-range (chunked) path can run — see `Perf::actuators`.
                let actuators = render::Actuators::new(
                    fractadyne_gpu::chunking_available(dev),
                    fractadyne_gpu::chunking_mode2_available(dev),
                    self.perf.ts_supported,
                    self.perf.frame_idx,
                );
                self.perf.actuators = Some(actuators);
                self.attach_bytes_per_sample = (
                    dev.limits().max_color_attachment_bytes_per_sample,
                    adapter_attach.unwrap_or(0),
                );
                diag::log_line(
                    "wgpu",
                    // The BACKEND belongs in every log (and so every crash report): it names the
                    // shader compiler that built the running pipelines, and the arithmetic the
                    // deep paths depend on is a property of that compiler, not just the GPU
                    // (see `--gputest`). It is also the check that the pinned backend set in
                    // `native_options` is doing what it claims.
                    &format!(
                        "adapter: {} · {} · capability: TIMESTAMP_QUERY={} attach_bytes/sample={} granted of {} available (48 = 3 chunk-state targets, 64 = 4)",
                        self.gpu_name,
                        self.gpu_backend,
                        self.perf.ts_supported,
                        self.attach_bytes_per_sample.0,
                        self.attach_bytes_per_sample.1
                    ),
                );
                // …and what that leaves the frame controller able to reach (`render::Actuators`).
                diag::log_line("wgpu", &actuators.verdict_line());
                // The DRIVER, on a line of its own (the adapter line's shape is parsed elsewhere):
                // the same GPU on two driver versions can render different pixels, and a render
                // farm warns when its machines' drivers differ (`farm::gpu_facts`).
                if let Some(rs) = frame.wgpu_render_state() {
                    let i = rs.adapter.get_info();
                    diag::log_line("wgpu", &format!("driver: {}", crate::farm::driver_text(&i.driver, &i.driver_info)));
                }
                // The machine, so a log answers the first questions about it on its own (`machine`):
                // the OS build, the CPU, the memory and Windows' GPU timeout settings (registry reads,
                // no GPU work). The event log and the timings stay out of startup.
                diag::log_line("start", &format!("os: {}", crate::machine::os_line()));
                diag::log_line("start", &format!("cpu: {}", crate::machine::cpu_line(&self.sysinfo)));
                diag::log_line("start", &format!("memory: {}", crate::machine::memory_line()));
                if let Some(g) = crate::machine::gpu_settings_line() {
                    diag::log_line("start", &format!("gpu settings: {g}"));
                }
                // The per-adapter DISPATCH CEILING (`calibration`), resolved once by adapter name —
                // after the START-UP SPEED PROBE (`render::speed_probe`), which on a card the table
                // has no entry for measures what a step costs there: it opens each slow mode's budget
                // at that speed and lowers the ceiling where the card is slower than the default.
                let measured = frame.wgpu_render_state().and_then(|rs| self.startup_speed_probe(rs));
                let cal = calibration::init_measured(&self.gpu_name, measured);
                // What a step costs here, for the export's tiles (`fractadyne_gpu::set_card_step_ms`).
                render::speed_probe::tell_export_card_costs(self.speed_probe_floatexp);
                let at = |cost: f64| {
                    calibration::ceiling(cost, 1.0, cal.knee_px, u64::MAX)
                        .map_or("none".to_string(), |c| format!("{:.2e}", c as f64))
                };
                diag::log_line(
                    "wgpu",
                    &format!(
                        "dispatch ceiling ({}): Mandelbrot df32-perturbation {}, direct {} nominal steps \
                         at {:.0} ms, less per formula factor and below {} px{}",
                        cal.source,
                        at(cal.costs.df32_pert),
                        at(cal.costs.direct),
                        calibration::TARGET_MS,
                        cal.knee_px,
                        if crate::tunables::cost().dispatch_ceiling == 1 { "" } else { " — OFF (DISPATCH_CEILING=0)" }
                    ),
                );
                diag::log_line(
                    "wgpu",
                    &format!(
                        "pass fixed cost: {:.3} ms ({})",
                        calibration::pass_fixed_ms(),
                        if crate::tunables::overridden("PASS_FIXED_MS") {
                            "--set PASS_FIXED_MS"
                        } else if cal.pass_fixed_calibrated {
                            "calibrated for this adapter"
                        } else {
                            "the table default"
                        }
                    ),
                );
                // The frame record's session header: WHICH code produced the records that
                // follow. The adapter line above is the one fact that decides which paths run
                // (no 48/64 attach bytes = no chunked path at all), and a replay scored against
                // the wrong path is scored against nothing.
                let sz = ctx.screen_rect().size();
                diag::frame_record::set_header(
                    serde_json::json!({
                        "session": format!("{:016x}", diag::frame_record::session_id()),
                        "version": crate::sysinfo::version_string(),
                        "adapter": self.gpu_name,
                        "backend": self.gpu_backend,
                        "timestamp_query": self.perf.ts_supported,
                        "attach_bytes_granted": self.attach_bytes_per_sample.0,
                        "attach_bytes_available": self.attach_bytes_per_sample.1,
                        "chunk_ok": actuators.chunk.is_some(),
                        "chunk_fe_ok": actuators.chunk.is_some_and(|c| c.mode2),
                        "actuators_probed_at": actuators.probed_at,
                        "tunables": crate::tunables::status_line(),
                        "bignum": fractadyne_core::built_in_backends(),
                        "window": [sz.x, sz.y],
                        "max_iter": self.render_cfg.max_iter,
                        "auto_iter": self.render_cfg.auto_iter,
                        "zoom_rate": self.render_cfg.zoom_rate,
                        "work_budget_scale": self.render_cfg.work_budget_scale,
                        "min_motion_res": self.render_cfg.min_motion_res,
                        "prefer_detail": self.render_cfg.prefer_detail,
                        "dual": self.dual,
                    })
                    .to_string(),
                );
            }
        }

        self.drain_pass_clock();
        // The live-refresh timer's readings (`MandelbrotParams::live_timing`): the price only.
        for v in 0..2 {
            use std::sync::atomic::Ordering::SeqCst;
            let bits = self.perf.live_ms[v].swap(0, SeqCst);
            if bits != 0 {
                let steps = self.perf.live_steps[v].swap(0, SeqCst);
                let frame = self.perf.live_frame[v].swap(0, SeqCst);
                self.perf.note_refresh_reading(v, f64::from_bits(bits), steps, frame);
            }
        }
        // Re-size the floatexp frame budget from the LIVE iterate's measured GPU time, published by the
        // paint callback a couple of frames after the pass it describes. Walk the budget toward the
        // size that measures near TDR_BUDGET_MS by the observed time RATIO — no cost model, because at
        // a deep interior view frame time is latency-bound below GPU occupancy and `steps ∝ time` is
        // simply false there (see `render::TDR_GROW_MAX`). Growth is capped so the next frame cannot
        // leap from the target into the watchdog; shrink may halve at once, since both the watchdog and
        // the UI thread are unforgiving. Nothing is tuned to a particular GPU — a slower part measures
        // a longer pass and settles at a smaller budget for the same target.
        for v in 0..2 {
            // W6: a pass the GPU actually RAN since the last reading is what the timestamps-starved
            // check below waits on (the GPU's account: a deduped "dispatch" never yields a reading,
            // and nor does a pass that iterated nothing — a walk's empty tail, re-sent for the probe
            // once the walk ends, arms no timer: 3 trips in a `--uitest`, each 30 frames after one).
            {
                let word = self.perf.gpu_ran[v].load(std::sync::atomic::Ordering::SeqCst);
                let ran = word >> 8;
                // The provenance gate's record of the passes the GPU ran (one a frame at most, and
                // this drain runs every frame, before the frame's own paint).
                if ran > 0 && self.perf.gpu_ran_frames[v].back() != Some(&ran) {
                    self.perf.gpu_ran_frames[v].push_back(ran);
                    for (b, n) in self.perf.gpu_ran_why[v].iter_mut().enumerate() {
                        if word & (1 << b) != 0 {
                            *n += 1;
                        }
                    }
                    if self.perf.gpu_ran_frames[v].len() > 256 {
                        self.perf.gpu_ran_frames[v].pop_front();
                    }
                    if word & fractadyne_gpu::ran_why::NO_STATE != 0 {
                        self.perf.walk_no_state[v] += 1;
                        diag::log_line(
                            "render",
                            &format!("⚠WALK STATE GONE: view {v}: frame {ran}'s pass resumed a walk whose state the GPU had freed"),
                        );
                        // Whatever freed it unseen, the walk starts again rather than leaving its
                        // blank picture up.
                        self.perf.walk_state_gone[v] = true;
                        self.schedule_repaint(ctx);
                    }
                }
                // …and its check that the display gate served no hold the app had not verified.
                let hold = self.perf.gpu_hold[v].load(std::sync::atomic::Ordering::SeqCst);
                let hold_frame = hold >> 8;
                if hold_frame > 0 && hold_frame != self.perf.hold_checked[v] {
                    self.perf.hold_checked[v] = hold_frame;
                    if hold & fractadyne_gpu::hold_why::SERVED != 0 && self.perf.hold_verified_sent[v] == (hold_frame, false) {
                        self.perf.prov[v].unverified_served += 1;
                        diag::log_line(
                            "wgpu",
                            &format!("⚠PROVENANCE: view {v}: the display served a hold the app had not verified (frame {hold_frame})"),
                        );
                    }
                }
                // (`frame_idx` is still the last frame's here: a view on screen was drawn in it.)
                let now = self.perf.frame_idx;
                self.perf.shown_since[v] = render::view_shown(self.perf.view_drawn[v], now)
                    .then(|| self.perf.shown_since[v].unwrap_or(now));
                let pass = (ran > 0 && word & fractadyne_gpu::ran_why::EMPTY == 0).then_some(ran);
                self.perf.unpriced_since[v] = render::unread_since(
                    self.perf.unpriced_since[v],
                    pass,
                    self.perf.ts_reading_frame[v],
                    self.perf.shown_since[v],
                );
            }
            // An EXTRA timer's reading (`TIMER_SLOTS`): a pin pass's own price, parked or in flight,
            // and nothing else — every rate and budget below was tuned on the iterate timer's cadence
            // (three timers fed to them all made the 1× deep dive's frames run over 33 ms 92 times).
            {
                use std::sync::atomic::Ordering::SeqCst;
                let xbits = self.perf.extra_ms[v].swap(0, SeqCst);
                if xbits != 0 {
                    let (ms, steps, frame) =
                        (f64::from_bits(xbits), self.perf.extra_steps[v].load(SeqCst), self.perf.extra_frame[v].load(SeqCst));
                    if ms > 0.0 && ms.is_finite() {
                        crate::blinken::events::emit(v, crate::blinken::events::Kind::PassTimed, crate::blinken::events::PASS_OF_FRAME, frame as u32, ms as f32);
                    }
                    let to = if !(ms > 0.0 && ms.is_finite()) {
                        "unusable"
                    } else if self.perf.chunk_late[v].iter().flatten().any(|l| l.2 == frame) {
                        if !self.perf.late_readings[v].iter().any(|r| r.0 == frame) {
                            self.perf.late_readings[v].push((frame, ms));
                        }
                        "parked pin pass"
                    } else if steps > 0 && steps == self.perf.pin_pass_steps[v] && self.perf.pin_pass_gpu_ms[v] < 0.0 {
                        self.perf.pin_pass_gpu_ms[v] = ms;
                        "pin pass in flight"
                    } else {
                        "nothing"
                    };
                    if diag::trace_on("gpu") {
                        diag::trace("gpu", format!("view={v} extra timer: {ms:.2} ms, frame {frame}, steps {steps} -> {to}"));
                    }
                }
            }
            let bits = self.perf.iterate_ms[v].swap(0, std::sync::atomic::Ordering::SeqCst);
            let ms = f64::from_bits(bits);
            if bits != 0 && ms > 0.01 && ms.is_finite() {
                // The live-render panel's scope and engine room: this reading's frame and time.
                let frame = self.perf.iterate_frame[v].load(std::sync::atomic::Ordering::SeqCst);
                crate::blinken::events::emit(v, crate::blinken::events::Kind::PassTimed, crate::blinken::events::PASS_OF_FRAME, frame as u32, ms as f32);
            }
            // ⭐A REPROJECTING VIEW'S READINGS PRICE THE BUDGET (2026-11-18). `fe_steps_last` is 0 on a
            // frame that reprojected, and a moving perturbation view mostly does (`reuse_hold`), so the
            // reading of its last refresh — published two or three frames later — nearly always lands
            // on one and was turned away below: the maintainer's df32 entry (b6914) got 3 budget
            // readings in 4 s, each a ×4 climb, and stayed at 4–13% of the panel meanwhile. The
            // reading carries its OWN paired count (`iterate_steps`, which the budget path below
            // already prefers to `fe_steps_last`), so where the calibration bounds every dispatch of
            // the mode (`Perf::calibrated_mode`: direct and df32 on a measured card) it prices the
            // budget — as it does on a Julia plane in any mode, whose nominal steps are real
            // (`Perf::paired_reading_prices`, 2026-11-19). Mandelbrot's floatexp keeps the old gate.
            let paired_ok = self.perf.iterate_steps[v].load(std::sync::atomic::Ordering::SeqCst) > 0
                && self.perf.paired_reading_prices(v);
            if bits == 0 || !(ms > 0.01) || (self.perf.fe_steps_last[v] == 0 && !paired_ok) {
                // A real timing the budget cannot use (no app-side count to price it against) still
                // carries its OWN paired count and frame, which is all the live-refresh gate needs.
                // Peek, don't take: the budget path below has always left these for the next
                // reading to overwrite, and still does.
                if bits != 0 && ms > 0.01 {
                    use std::sync::atomic::Ordering::SeqCst;
                    let steps = self.perf.iterate_steps[v].load(SeqCst);
                    let frame = self.perf.iterate_frame[v].load(SeqCst);
                    if steps > 0 {
                        self.perf.note_refresh_reading(v, ms, steps, frame);
                        // …and it proves timestamps ARE arriving, which is all the starvation check
                        // below asks. A split live refresh displays its hold reprojected, which
                        // unpairs `fe_steps_last`, so every reading of a run of split passes took
                        // this branch: 30 frames of them tripped the wall-clock fallback with
                        // readings landing every few frames (RTX 3080, 30-octave glide,
                        // 0.3.0-beta.8: 7 in a minute, past the logcheck's `timing-starved` limit;
                        // beta.3 2–4; with this, 1 — the direct-mode start every build has).
                        self.perf.ts_reading_frame[v] = self.perf.frame_idx;
                        self.perf.unpriced_since[v] = None;
                        self.perf.fed_frame[v] = self.perf.frame_idx;
                    }
                }
                if diag::trace_on("gpu") && v == 0 {
                    diag::trace(
                        "gpu",
                        format!(
                            "view={v} no reading (bits={}, ms={ms:.2}, steps={})",
                            bits != 0,
                            self.perf.fe_steps_last[v]
                        ),
                    );
                }
                // MEASUREMENT STARVATION. A real iterate ran at `fe_iter_frame` and no timing has
                // come back since; a healthy timestamp readback lands 2–3 frames later, so half a
                // second of silence means it is never coming. Give up on timestamps for the rest of
                // the session and price frames by wall clock instead (applied at the interval
                // capture below, where the timing and the step count it prices line up).
                //
                // Without this the budget sits on `TDR_BOOTSTRAP_STEPS` forever — a value chosen as
                // a safe FIRST dispatch on unknown hardware, never as a statement about what a view
                // can afford — and since beta.40 that floor drives the resolution shrink in every
                // mode: 1920×1080 at 2k iterations is 4.1e9 nominal steps against 4.0e8, so the
                // view renders at ~600×337 upscaled to the panel, permanently. `can_tile` used to
                // require a non-zero budget too, so the tiled settle could not recover it either.
                // Measured from the FIRST pass the GPU ran since the last reading (`unpriced_since`,
                // the GPU's own account): not from the newest — a settling view dispatches a tile
                // every frame, so that is 0 or 1 forever — and not from the reading, which after any
                // idle hold is already old when the next pass goes out (until W6 that pass tripped
                // this on the spot, every time; `render::unread_too_long`). An idle view has nothing
                // outstanding and never trips it.
                const TS_STARVE_FRAMES: u64 = 30;
                if !self.perf.wall_fallback
                    && self.perf.present_throttle < render::PRESENT_THROTTLE_FRAMES
                    && render::unread_too_long(
                        self.perf.unpriced_since[v],
                        self.perf.frame_idx,
                        TS_STARVE_FRAMES,
                    )
                {
                    // (The throttle guard above: a held pass under a throttled present produces
                    // no timestamps by CONSTRUCTION — swapping to wall pricing there hands the
                    // budget to the compositor's 1 Hz clock, which is how the 2026-09-04 session
                    // got its budget crushed to bootstrap overnight.)
                    self.perf.wall_fallback = true;
                    self.perf.starve_trips += 1;
                    diag::log_line(
                        "wgpu",
                        &format!(
                            "no GPU iterate timing after {TS_STARVE_FRAMES} frames \
                             (TIMESTAMP_QUERY={}): pricing frames by wall clock",
                            self.perf.ts_supported
                        ),
                    );
                }
                continue;
            }
            self.perf.ts_reading_frame[v] = self.perf.frame_idx;
            self.perf.unpriced_since[v] = None;
            self.perf.fed_frame[v] = self.perf.frame_idx;
            // A real GPU timing arrived, so the fallback's premise is gone — UNLATCH it. It used to
            // be a one-way switch, so a single 30-frame gap (a settle, a long reference install, an
            // alt-tab) turned the wall clock into a permanent SECOND measurement source competing
            // with working timestamps, on hardware where `TIMESTAMP_QUERY=true`. That is how the
            // beta.48 device loss got its fatal reading: this machine had timestamps the whole time.
            if self.perf.wall_fallback {
                self.perf.wall_fallback = false;
                self.perf.wall_probe[v] = None;
                diag::log_line("wgpu", "GPU iterate timing resumed: wall-clock pricing off");
            }
            // The count that came back WITH the timing — see `Perf::iterate_steps`. Falls back to
            // the app-side slot only for a reading published before the paired sink existed.
            let steps = match self.perf.iterate_steps[v].swap(0, std::sync::atomic::Ordering::SeqCst)
            {
                0 => self.perf.fe_steps_last[v],
                n => n,
            };
            // W6 (U14): WHICH dispatch this reading timed, into the record — published with the
            // reading, before its time, so it cannot describe another pass.
            let mut shape = ReadShape::default();
            if let Ok(p) = self.perf.iterate_prov[v].lock() {
                shape = ReadShape {
                    pin: p.kind == render::frame_plan::FrameKind::PinWalk.code(),
                    samples: p.res[0] as u64 * p.res[1] as u64 * (p.ss.max(1) as u64).pow(2),
                };
                // The released pin pass's own reading (the deferred feed): it names that pass's
                // dispatch frame. Taken here, before `apply_iterate_measurement` can pair it with the
                // pass now in flight by its step count.
                if self.perf.chunk_late[v].iter().flatten().any(|l| l.2 == p.frame)
                    && !self.perf.late_readings[v].iter().any(|r| r.0 == p.frame)
                {
                    self.perf.late_readings[v].push((p.frame, ms));
                }
                let r = &mut self.perf.rec[v];
                r.read_prov_frame = p.frame;
                r.read_prov_kind = p.kind;
                // The provenance gate: the reading must name a frame at which the GPU ran a pass.
                let t = &mut self.perf.prov[v];
                t.checked += 1;
                if !self.perf.gpu_ran_frames[v].contains(&p.frame) {
                    t.unran += 1;
                    diag::log_line(
                        "wgpu",
                        &format!(
                            "⚠PROVENANCE MISMATCH: view {v}: a GPU reading names frame {}, where the GPU ran no pass",
                            p.frame
                        ),
                    );
                }
            }
            // The timing witness (measure only): the reading against its pass's CPU-side window.
            let frame = self.perf.iterate_frame[v].swap(0, std::sync::atomic::Ordering::SeqCst);
            let armed = self.perf.iterate_armed[v].swap(0, std::sync::atomic::Ordering::SeqCst);
            let verdict = self.perf.witness.judge(frame, armed);
            if let Some(w) = verdict {
                if let Some(line) = self.perf.witness.tally(ms, &w, app_micros()) {
                    diag::log_line("wgpu", &line);
                }
            }
            self.perf.witness_pending[v] = verdict;
            // A whole single-pass refresh's own reading prices the live-refresh gate.
            self.perf.note_refresh_reading(v, ms, steps, frame);
            // ⭐A reading of a pass dispatched BEFORE this view's last mode switch timed the OLD mode
            // (2026-11-18): the maintainer's df32 entry (b6914, frame 712) took its first budget
            // reading from direct's last pass (frame 711: 5.03e10 steps, 20 ms) and climbed ×2.5 on
            // it; b6907's did the same. `straddles_switch` (3 frames) is the meter's guess at this;
            // the reading's own pass frame is the fact. It prices nothing of the new mode.
            if render::reading_before_switch(frame, self.perf.mode_switch_frame[v]) {
                let cur = render::budget_base(self.perf.fe_budget[v], self.perf.bootstrap_steps(v));
                diag::budget_note(format!(
                    "v{v} {}={ms:.1}ms steps={:.3e} budget={cur:.3e} DISCARDED (its pass, frame {frame}, \
                     ran before the mode switch at frame {})",
                    Self::SRC_GPU_ITERATE,
                    steps as f64,
                    self.perf.mode_switch_frame[v]
                ));
                self.note_reading(
                    v,
                    Self::SRC_GPU_ITERATE,
                    ms,
                    steps,
                    cur,
                    cur,
                    diag::frame_record::verdict::DISCARDED,
                    false,
                    0,
                );
            } else if self.apply_iterate_measurement(v, ms, steps, Self::SRC_GPU_ITERATE, shape) {
                ctx.request_repaint();
            }
            self.perf.witness_pending[v] = None;
        }
        self.update_minimap(ctx, &gpu);
        self.update_reticle(ctx, &gpu);
        // Collect a finished off-thread feature solve (Go-to ▸ nearest minibrot / Misiurewicz).
        self.poll_snap_solve(ctx);
        self.poll_feature_solve(ctx);
        self.poll_misiurewicz_explorer(ctx, gpu.as_ref());
        self.view_guard(ctx, "the feature solves (Go to: nearest minibrot / Misiurewicz)", false);

        self.harness_frame_hooks(ctx, &gpu, &gpu_name);

        // Ctrl+S → Snapshot: screen capture or full render per the persisted choice (asks first).
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::S)) {
            self.snapshot(ctx);
        }

        // Ctrl+P: the command palette (design/command-palette.md), open or closed again.
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::P)) {
            if self.cmd_palette.open {
                self.cmd_palette.open = false;
            } else {
                self.open_command_palette();
            }
        }

        // Esc: stop the autopilot / a playing tour first, otherwise leave fullscreen. Not while the
        // command palette is open: there Esc closes the palette and nothing else.
        if !self.cmd_palette.open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.autopilot.active {
                self.autopilot.active = false;
                self.autopilot.stepping = false;
                self.pointer.zoom_vel = 0.0;
            } else if self.playback.is_some() {
                self.stop_playback();
            } else if self.fullscreen {
                self.fullscreen = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
        }

        // Navigation undo/redo, unless typing. Backspace / Shift+Backspace is the Kalles
        // Fraktaler convention; Ctrl+Z / Ctrl+Y (and Ctrl+Shift+Z) are what everyone tries
        // first (2026-08-13 UI review) — both work.
        if !ctx.wants_keyboard_input() {
            // Life's keys first: while drawing, Ctrl+Z undoes the last edit rather than the view.
            let life_took_undo = self.life_hotkeys(ctx);
            let (undo, redo) = ctx.input(|i| {
                let bs = i.key_pressed(egui::Key::Backspace);
                let z = i.modifiers.command && i.key_pressed(egui::Key::Z);
                (
                    (bs && !i.modifiers.shift) || (z && !i.modifiers.shift),
                    (bs && i.modifiers.shift)
                        || (z && i.modifiers.shift)
                        || (i.modifiers.command && i.key_pressed(egui::Key::Y)),
                )
            });
            if life_took_undo {
                // (the edit was undone)
            } else if undo {
                self.undo_view();
            } else if redo {
                self.redo_view();
            }
            // M: find the nearby minibrot center. ⛔**Not gated on the view layout any more.** The
            // dual view has a Mandelbrot panel and `find_minibrot` works on exactly that viewport,
            // so `!self.dual` was refusing a request it could serve — and refusing it silently.
            if ctx.input(|i| i.key_pressed(egui::Key::M) && !i.modifiers.any()) {
                self.find_minibrot(ctx);
            }
            // A: toggle the auto-zoom autopilot (single view only).
            if ctx.input(|i| i.key_pressed(egui::Key::A) && !i.modifiers.any()) && !self.dual {
                self.toggle_autopilot(ctx);
            }
            // B: cycle the live-render front panel, off → strip → panel → full.
            if ctx.input(|i| i.key_pressed(egui::Key::B) && !i.modifiers.any()) {
                self.blinken.cycle();
            }
            // P: Pause all animations, or Resume (stage B10, `animating`). Ctrl+P is the command
            // palette, above.
            if ctx.input(|i| i.key_pressed(egui::Key::P) && !i.modifiers.any()) {
                self.forget_stopped_animations();
                self.toggle_pause_animations();
            }
            // [ and ]: turn the view 15 degrees counterclockwise / clockwise, with Shift 1
            // (design/view-rotation.md R4). By the PHYSICAL key: with Shift a US layout types { and }.
            let turn: f64 = ctx.input(|i| {
                i.events
                    .iter()
                    .map(|e| match e {
                        egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } if !modifiers.command && !modifiers.alt => {
                            let step = if modifiers.shift { VIEW_TURN_FINE } else { VIEW_TURN_STEP };
                            match physical_key.unwrap_or(*key) {
                                egui::Key::OpenBracket => step,
                                egui::Key::CloseBracket => -step,
                                _ => 0.0,
                            }
                        }
                        _ => 0.0,
                    })
                    .sum()
            });
            if turn != 0.0 && self.fractal.is_escape_time() {
                self.turn_view(ctx, turn);
            }
            // F1 / ? : toggle the help overlay.
            if ctx.input(|i| {
                i.key_pressed(egui::Key::F1)
                    || (i.key_pressed(egui::Key::Questionmark))
                    || (i.modifiers.shift && i.key_pressed(egui::Key::Slash))
            }) {
                self.dialogs.help_open = !self.dialogs.help_open;
            }
        }

        self.cli_mode_ladder(ctx, &gpu);

        // Scripted camera tour / benchmark: drive the view before anything renders.
        if self.playback.is_some() && self.advance_playback(ctx) {
            self.schedule_repaint(ctx);
        }
        // Pause all lets go of what was switched off since (stage B10), before any clock reads it.
        self.forget_stopped_animations();
        // Turn extras back on goes once a switch or the fractal has changed (stage B11).
        self.forget_extras_undo();
        // The masses' motion playing (design/masses.md §18): the time moves on before anything renders.
        self.mass_play_tick(ctx);

        // CLI auto-benchmark: once the tour has finished and produced a report, print
        // + save it and quit.
        if self.bench.auto && !self.bench.auto_done && self.playback.is_none() {
            if let Some(r) = self.bench.report.clone() {
                println!("{r}");
                let path = self
                    .bench.auto_out
                    .clone()
                    .unwrap_or_else(|| std::path::PathBuf::from("fractadyne_benchmark.txt"));
                match std::fs::write(&path, &r) {
                    Ok(()) => println!("\nSaved benchmark → {}", path.display()),
                    Err(e) => eprintln!("Failed to save benchmark to {}: {e}", path.display()),
                }
                self.bench.auto_done = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        // Smooth "zoom home" glide (Home button) — advance before anything draws so
        // this frame reflects the new view; keep repainting until it finishes.
        if self.home_anim.is_some() && self.advance_home_anim(ctx) {
            self.schedule_repaint(ctx);
        }

        // A parked coarse-preview reference gets its usefulness probe here — update() owns the
        // GPU handles the install path lacks. Before the draw, so a kept preview serves this frame.
        if let Some((dev, q)) = &gpu {
            self.probe_pending_coarse(dev, q);
            // A dive about to reach floatexp measures it first (`PRE_SWITCH_PROBE`).
            self.pre_switch_probe(dev, q);
            // A saved start-up speed reading in use is re-checked once the picture is up and the
            // view is still, on a thread of its own or on OpenGL here (`render::speed_probe::recheck`).
            self.speed_recheck_step(ctx, dev, q);
        }
        // An export waiting to render on the UI thread (OpenGL) runs once its notice is up.
        self.export_on_ui_thread_step(ctx);

        // Auto-zoom autopilot — dive toward detail (advance before drawing so this frame
        // reflects the new view).
        self.autopilot_step(ctx, &gpu);
        if Perf::poison_view_at() != 0 && self.perf.frame_idx == u64::from(Perf::poison_view_at()) {
            diag::log_line("instrument", &format!("POISON_VIEW_AT={}: the view's scale set to NaN", self.perf.frame_idx));
            self.viewport.units_per_pixel = self.viewport.units_per_pixel.mul_f64(f64::NAN);
        }
        self.view_guard(ctx, "the autopilot", false);

        // Interactive reference LOOKAHEAD: a hold-Space glide or autopilot dive is predictable
        // from the zoom-rate slider, so build the references it is about to need on idle cores
        // and install each as the dive arrives — the tour lookahead's queue, fed a closed-form
        // trajectory instead of a script (render.rs). Before the draw so an arrived slot serves
        // this frame. Off under task invocations, whose baselines predate it.
        // `--zoomtest` is the one task that must exercise this path: it measures the glide as a
        // user gets it, lookahead included, and holds the key through `harness_holds_space`.
        if render::interactive_prefetch_allowed() || self.harness.zoomtest.is_some() {
            let (space, shift) = ctx.input(|i| (i.key_down(egui::Key::Space), i.modifiers.shift));
            let space = (space && !ctx.wants_keyboard_input()) || self.harness_holds_space();
            let rate = ZOOM_RATE * self.render_cfg.zoom_rate as f64;
            let target_v = if space {
                if shift { -rate } else { rate }
            } else {
                0.0
            };
            let oracle = self.interactive_glide_oracle(target_v, ctx.pixels_per_point() as f64);
            self.interactive_ref_prefetch_with(oracle);
        }

        // Palette cycling animation (shifts the color offset over time).
        self.advance_palette_anim(ctx);
        // Orbit racing-dot animation.
        self.advance_orbit_anim(ctx);

        // ⚠⚠**Here, not in the export dialog.** The request is created by a completion that can
        // land long after the dialog was closed, and a consumer that only runs while the window is
        // open would sit on it until the user next opened the window — firing a viewer for an
        // export they finished minutes ago.
        if let Some(p) = self.export.pending_open.take() {
            ctx.open_url(egui::OpenUrl::new_tab(crate::file_url::file_url(&p)));
        }
        // Poll a background export for completion.
        if let Some(rx) = &self.export.task {
            match rx.try_recv() {
                Ok(msg) => {
                    self.export.status = Some(self.finish_export_status(msg));
                    self.export.task = None;
                    // The finish tone — success or failure, the user asked to be told the long
                    // wait is over. Not during the scripted UI walk, which exercises exports.
                    if self.render_cfg.finish_sound && self.harness.uitest.is_none() {
                        crate::tone::play_finish_sound(false);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => request_export_poll(ctx),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.export.task = None;
                    self.export.started = None;
                }
            }
        }
        // Poll a deep export whose reference is building off-thread. When it lands, assemble the
        // request (reusing the reference — no rebuild) and dispatch the render to a worker. Keeps the
        // UI alive during the (long) bignum reference build instead of freezing.
        if let Some(prep) = self.export.prep.take() {
            match prep.rx.try_recv() {
                Ok(res) => {
                    // As Export was pressed, not as things are now (`ExportPrep::julia_c`): the
                    // requests below read `self.julia_c`, so it holds the pressed value while they
                    // are built and is given back after.
                    let (ew, eh, ess) = prep.size;
                    let live_c = std::mem::replace(&mut self.julia_c, prep.julia_c);
                    // Map view: reuse the just-built reference (no rebuild). Dual map is Mandelbrot.
                    let map_julia = prep.julia_vp.is_none() && prep.julia_mode;
                    let mut map_req = self.current_export_request_with_ref(&prep.map_vp, map_julia, Some(res));
                    map_req.width = ew;
                    map_req.height = eh;
                    map_req.ss = ess;
                    // Keep per-texel step isotropic for the chosen aspect (see build_export_job).
                    map_req.span_mantissa.y = map_req.span_mantissa.x * (eh as f64 / ew as f64);
                    // The embedded view: the one Export was pressed on, with the constant it had then
                    // (`self.julia_c` holds it until just below) — not the live view, which the user
                    // may have moved for the minutes the reference took (review finding 4).
                    let meta = self.export_meta(&prep.map_vp, prep.julia_mode, prep.julia_vp.as_ref(), prep.dual_mode);
                    let job = if let Some(jvp) = &prep.julia_vp {
                        // Dual: build the Julia panel now (usually shallow → instant) and combine.
                        let mut jul = self.current_export_request_for(jvp, true);
                        jul.width = ew;
                        jul.height = eh;
                        jul.ss = ess;
                        jul.span_mantissa.y = jul.span_mantissa.x * (eh as f64 / ew as f64);
                        match prep.dual_mode {
                            DualExport::SideBySide => ExportJob::SideBySide(map_req, jul),
                            DualExport::Separate => ExportJob::Separate(map_req, jul),
                            DualExport::ActiveOnly => ExportJob::Single(map_req),
                        }
                    } else {
                        ExportJob::Single(map_req)
                    };
                    self.julia_c = live_c;
                    let hud = self
                        .show_location
                        .then(|| crate::scripting::build_location_overlay(ctx, &prep.map_vp, eh))
                        .flatten();
                    if let Some((dev, q)) = &gpu {
                        self.spawn_export_worker(dev.clone(), q.clone(), job, prep.path, hud, meta);
                    } else {
                        self.export.status = Some(tr!(app_export_gpu_unavailable));
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.export.prep = Some(prep); // reference still building
                    request_export_poll(ctx);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.export.status = Some(tr!(app_export_reference_aborted));
                    self.export.started = None;
                }
            }
        }
        if let Some(prev) = self.perf.last_frame {
            let raw_ms = frame_start.duration_since(prev).as_secs_f64() * 1000.0;
            self.perf.frame_period_ms = ema(self.perf.frame_period_ms, raw_ms);
            // Discount the previous frame's deliberate cap sleep — it lies inside this interval and
            // is not work. See `Perf::cap_sleep_ms` for the mispricing that cost. Likewise its
            // pipeline compile (`Perf::ui_compile_ms`, also after this point in a frame).
            let dt = (frame_start.duration_since(prev).as_secs_f64() * 1000.0
                - std::mem::take(&mut self.perf.cap_sleep_ms)
                - std::mem::take(&mut self.perf.ui_compile_ms))
                .max(0.0);
            self.perf.last_dt_ms = dt; // the actual spike, with cap sleep removed
            // Observed zoom speed, octaves/s, for the rate-aware refresh sizing. A step of two
            // octaves or more in ONE interval is a jump (a load, a click-zoom, Home, a harness
            // teleport), not a glide speed: it resets the estimate rather than feeding it.
            {
                let l2 = self.viewport.log2_magnification();
                self.perf.zoom_oct_s = render::zoom_rate_step(self.perf.zoom_oct_s, self.perf.last_l2, l2, dt);
                self.perf.last_l2 = l2;
                // The dual view's Julia panel, the same way (the floatexp pre-switch probe's ask).
                let jl2 = self.julia_viewport.log2_magnification();
                self.perf.julia_zoom_oct_s =
                    render::zoom_rate_step(self.perf.julia_zoom_oct_s, self.perf.julia_last_l2, jl2, dt);
                self.perf.julia_last_l2 = jl2;
            }
            for v in 0..2 {
                self.perf.motion_wall_cut(v, dt);
            }
            // Present-throttle detector: a no-work frame this slow measured the compositor — but
            // only if none of OUR work was still in the queue (design/live-render-robustness.md U11,
            // U12). "This frame dispatched nothing" is not that: a serialized walk or a settle tile
            // HOLDS, dispatching nothing, while its own pass runs, and a frame stalled behind that
            // pass is the backlog, not the compositor. On the RX 6800 XT budget trap (2026-10-12) a
            // 734 ms hold behind an 8.06e9-step tile counted as throttle evidence; five of them
            // would have frozen the wall-clock safeguards in the middle of the backlog they exist
            // for. The completion callbacks (`view_outstanding`) say whether our work is queued.
            let any_dispatch = self.perf.fe_dispatch_frame[0] == self.perf.frame_idx
                || self.perf.fe_dispatch_frame[1] == self.perf.frame_idx;
            let own_work_queued = self.perf.view_outstanding(0) > 0 || self.perf.view_outstanding(1) > 0;
            self.perf.present_throttle = render::present_throttle_step(
                self.perf.present_throttle,
                any_dispatch || own_work_queued,
                dt,
                tunables::CHUNK_DRAIN_DT_MS,
            );
            self.perf.frame_ms = ema(self.perf.frame_ms, dt);
            // Same interval, second consumer: with no GPU timestamps this is the ONLY cost signal
            // the frame budget can have. Here `dt`, `fe_iter_frame`, and `fe_steps_last` all still
            // describe the frame just drawn — see `wall_clock_budget_tick`.
            self.wall_clock_budget_tick(dt);
            // Resolve adaptive-AA probes (see `Perf::aa_probe`): a stage armed on frame F is
            // costed as the max frame interval over F+1..=F+2 — with frame latency 1 a heavy GPU
            // frame stalls the NEXT acquire, so its cost shows up one interval late. A resolution
            // requests one repaint: the settle ramp's own repaint chain ends when its counter
            // exhausts, so without this a measurement that lands afterwards would sit unapplied
            // (the view would idle below the AA the measurement just authorized).
            for v in 0..2 {
                if let Some((ss, armed, mx, steps)) = self.perf.aa_probe[v] {
                    let mx = mx.max(dt);
                    if self.perf.frame_idx >= armed + 2 {
                        self.perf.aa_measured[v] = Some((ss, mx));
                        // The same interval retargets the floatexp frame budget: this frame cost `mx` at
                        // `steps`, so the budget that would cost TDR_BUDGET_MS is `steps × target / mx`.
                        // Growth is capped per probe so one anomalously quick interval can't authorize a
                        // frame that then overruns; shrink is immediate and uncapped. A frame cheaper
                        // than the interval floor simply grows the budget, which is what stops the loop
                        // from spiraling downward. See `Perf::fe_budget`.
                        // NOTE: this interval must NOT be used to price the GPU. `mx` is a wall-clock
                        // frame gap, and it is dominated by repaint scheduling (`request_repaint_after`,
                        // animation timers), not by the iterate: halving a frame's work leaves it at a
                        // near-constant ~420 ms, so any budget loop closed on it decays to nothing.
                        // The floatexp budget is calibrated against the real GPU instead — see
                        // `calibrate_fe_rate`. This probe still prices AA stages, as before.
                        let _ = steps;
                        self.perf.aa_probe[v] = None;
                        ctx.request_repaint();
                    } else {
                        self.perf.aa_probe[v] = Some((ss, armed, mx, steps));
                    }
                }
            }
        }
        self.perf.frame_idx += 1;
        crate::blinken::events::set_frame(self.perf.frame_idx);
        self.perf.last_frame = Some(frame_start);
        // The speed probe ran this frame after `frame_start`: its time is in the next interval.
        self.perf.ui_compile_ms += std::mem::take(&mut self.perf.startup_probe_ms);

        if !self.bench.auto && !self.bench.auto_std && !self.render_cli.run && !self.selftest.run && !self.profile.run && !self.harness.reusetest && self.render_cli.tour.is_none() && self.bench.std.is_none() && !self.uitest_active() {
            self.autosave(ctx); // don't let a CLI run (or a transient benchmark override) overwrite the saved session
        }

        // Combined menu bar + action toolbar. `horizontal_wrapped` keeps them on one
        // line when the window is wide enough, and wraps the toolbar below otherwise.
        // (We place the menu buttons directly in the wrapped row rather than via
        // `menu::bar`, which would claim the full width and push the toolbar down.)
        self.draw_menu_bar(ctx);

        self.draw_status_bar(ctx);

        // LIVE TEST banner, on top of everything, when a harness drives this window.
        self.draw_test_banner(ctx);

        // Playback transport, over the view. Drawn after the panels so `available_rect` is the
        // fractal area (below the menu bar, inside the right panel) — the transport anchors to
        // the VIEW, not the window.
        self.draw_playback_transport(ctx);
        self.poll_tour_render(ctx);
        self.draw_tour_render_dialog(ctx);
        self.poll_zoom_video(ctx);
        self.draw_zoom_video_dialog(ctx);
        // The farm windows' processes are polled with the windows closed too: a job outlives them.
        self.poll_farm_client(ctx);
        self.draw_farm_client_window(ctx);
        self.poll_farm_controller(ctx);
        self.draw_farm_controller_window(ctx);

        // Right-hand control panel: fractal info, coloring, navigation, and the
        // optional performance section. Hidden entirely while in fullscreen.
        self.draw_right_panel(ctx);

        // After both palette pickers (the Color menu above, the panel just drawn) have reported,
        // before the view builds its frame from the palette.
        self.settle_palette_preview(ctx);
        self.settle_method_preview(ctx);

        self.draw_central(ctx);

        self.draw_toast(ctx);
        // The command palette over everything, then what it chose, once this frame's UI is done
        // (design/command-palette.md §3.7).
        self.draw_command_palette(ctx);
        self.run_palette_pending(ctx);
        // Update check: fire the silent launch check once (if enabled), then poll any in-flight one.
        if !self.update_launch_checked {
            self.update_launch_checked = true;
            if self.update_check_on_launch {
                self.start_update_check(false);
            }
        }
        self.poll_update_check(ctx);
        self.draw_update_dialog(ctx);
        self.draw_goto_dialog(ctx);
        self.draw_formula_dialog(ctx);
        self.draw_formula_library(ctx);
        self.life_text_dialog(ctx);
        self.lsystem_windows(ctx);
        self.draw_snapshot_choice_dialog(ctx);
        self.draw_misiurewicz_explorer(ctx);
        self.draw_share_dialog(ctx);
        // Polled unconditionally (like the tour render): a test keeps running and stays reapable
        // even if the user closes the dialog while it works.
        self.poll_diagnostics(ctx);
        self.draw_diagnostics_dialog(ctx);
        self.draw_report_dialog(ctx);
        self.draw_reset_dialog(ctx);
        self.draw_orbit_cache_dialog(ctx);
        self.draw_script_export_dialog(ctx);
        self.draw_bookmarks_dialog(ctx);
        self.draw_palette_browser(ctx);
        self.draw_method_sheet(ctx);
        self.draw_color_hook_dialog(ctx);
        self.draw_trap_text_dialog(ctx);

        // Render a just-added bookmark's thumbnail (deferred here for GPU access; the current
        // view still matches the bookmark, since adding it didn't move the view).
        self.process_pending_thumb(ctx);
        self.process_pending_snapshot(ctx);
        self.process_thumb_heal(ctx);
        // ~1 Hz process-memory poll for the perf panel (deliberately not per-frame).
        if self.perf.mem_poll.is_none_or(|t| t.elapsed().as_secs_f64() > 1.0) {
            self.perf.mem_poll = Some(std::time::Instant::now());
            let (ws, peak) = crate::sysinfo::process_memory();
            self.perf.mem_rss = ws;
            self.perf.mem_peak = peak;
            if self.perf.mem_total.is_none() {
                self.perf.mem_total = crate::sysinfo::total_memory();
            }
        }

        self.draw_bench_config_dialog(ctx);
        self.draw_bench_progress_dialog(ctx);
        self.draw_bench_results_dialog(ctx);
        self.draw_notice_dialog(ctx);
        self.draw_speed_notice(ctx);
        self.draw_export_notice(ctx);
        self.draw_backend_notice_dialog(ctx);
        self.poll_mpfr_recovery(ctx);

        self.draw_gallery_dialog(ctx);
        self.draw_txt_choice_dialog(ctx);
        self.draw_checksum_dialog(ctx);

        self.draw_export_dialog(ctx, &gpu);
        // Menus, dialogs and tours run after the draw: what they set is checked, then kept as the
        // last usable view.
        self.view_guard(ctx, "the menus and dialogs (Go to, bookmarks, history, tours)", true);

        // ---- performance overlay + frame timing finalization ----
        let nowi = Instant::now();
        match self.perf.rate_t0 {
            Some(t0) if nowi.duration_since(t0).as_secs_f64() >= 1.0 => {
                self.perf.recompute_per_s = self.perf.rate_count as f32;
                self.perf.rate_count = 0;
                self.perf.builds_per_s = self.perf.build_count as f32;
                // A build storm is silent otherwise: the workers are off-thread, each one is
                // fast, and nothing they produce is installed. Say it once, in the log, with the
                // number — the 2026-08-07 playback crash was diagnosed only by counting
                // breadcrumbs in a 5 MB log after the fact.
                if self.perf.build_count >= BUILD_STORM_PER_S && !self.perf.build_storm_warned {
                    self.perf.build_storm_warned = true;
                    crate::diag::log_line(
                        "ref",
                        &format!(
                            "reference-build storm: {} builds in 1 s ({} lookahead, {} installed) \
                             — a build queue is rebuilding targets it never installs",
                            self.perf.build_count,
                            self.perf.prefetch_count,
                            self.perf.recompute_per_s as u32
                        ),
                    );
                }
                self.perf.build_count = 0;
                self.perf.prefetch_count = 0;
                self.perf.rate_t0 = Some(nowi);
            }
            None => self.perf.rate_t0 = Some(nowi),
            _ => {}
        }
        if self.perf.enabled {
            // Refresh the readouts without pegging the GPU. A bare `request_repaint()` here forces a
            // full re-render every frame even on a completely static view, so at deep zoom the
            // per-panel color/downsample pass runs continuously and the whole system goes laggy
            // (the app never idles — the overlay is on by default). ⭐**The refresh interval MUST
            // scale with the frame's cost.** A fixed ~4 Hz (250 ms) looked idle only because a
            // cheap frame is <10 ms; at a deep view whose COLOR pass alone is ~234 ms (measured on
            // the three-spar at 1e98× with the distance-estimate glow on), 4 Hz means a 234 ms GPU
            // frame every 250 ms — the GPU pegged ~94% to redraw a static picture, which reads as
            // "the app is always recalculating" and makes any interaction feel heavy. The metrics
            // are constant on a static view anyway, so back the refresh off to at most one frame
            // per ~4 frame-times: ~4 Hz when frames are cheap, ~1 Hz when a frame costs 234 ms —
            // capping the overlay's idle GPU duty near 25% instead of 94%. Interaction, settling,
            // panning and in-flight recomputes still request immediate repaints elsewhere, so this
            // floor never slows an ACTIVE frame; it only governs the static-view heartbeat.
            // ⚠Bounded 250 ms .. 1000 ms. `frame_ms` is an EMA of the frame-to-frame interval,
            // which now INCLUDES this idle wait — so scaling the interval by it is a positive
            // feedback loop (slower refresh → longer dt → larger EMA → slower refresh …). The
            // 1000 ms cap breaks the loop: the heartbeat settles at ~1 Hz on an expensive static
            // view (≈20–25% GPU duty at a 234 ms frame) and never drifts past it, while cheap
            // frames keep the full ~4 Hz.
            // ⭐**AND IT STOPS ENTIRELY ONCE THERE IS NOTHING LEFT TO SHOW.** Throttling the beat
            // bounded the waste but never ended it: a settled view still repainted 1–4 times a
            // second forever, re-running the un-cached color pass to redraw a picture already on
            // screen — measured on a fresh default session at 3.7 fps / 2.8% CPU at the home view
            // (0.3% with `--no-perf`), and the panel was printing the word "idle" on every one of
            // those frames. `render_quiescent` is that same "idle" test, so the readout and the
            // GPU now agree by construction; any activity — input, animation, a settle walk, a
            // reference build — restarts the beat through its own repaint request.
            // `FRACTADYNE_TRACE=idle` answers the one question this state raises — "why is a
            // settled app still drawing?" — by naming the component that is holding it awake.
            // Worth a channel: the 2026-09-04 climb-probe loop was invisible from every other
            // trace (the tile line reads `iterates=false`, because the key IS deduped — the
            // dispatch came from the probe, which re-keys by nonce).
            if diag::trace_on("idle") {
                let p = &self.perf;
                diag::trace(
                    "idle",
                    format!(
                        "quiescent={} clock={} tile={:?} chunk={:?} building={:?} \
                         frames_since_dispatch={:?} rate_count={} build_count={}",
                        self.render_quiescent(),
                        self.on_a_clock(),
                        p.tile_pending,
                        p.chunk_pending,
                        [self.recompute_rx[0].is_some(), self.recompute_rx[1].is_some()],
                        [
                            p.frame_idx.saturating_sub(p.fe_dispatch_frame[0]),
                            p.frame_idx.saturating_sub(p.fe_dispatch_frame[1])
                        ],
                        p.rate_count,
                        p.build_count,
                    ),
                );
            }
            if !self.render_quiescent() {
                // ⭐While a chunk pass is in flight the beat must undercut the drain threshold — see
                // `render::walk_repaint_ms`. The 250–1000 ms settled beat made the quick-present
                // drain impossible, so the walk priced its own idle as cost and collapsed its
                // window to 2 iterations (2026-09-11).
                let in_flight = self.perf.chunk_inflight.iter().any(|c| c.is_some());
                let refresh_ms = render::walk_repaint_ms(in_flight, self.perf.frame_ms);
                crate::diag::repaint_after(ctx, std::time::Duration::from_millis(refresh_ms as u64));
            }
        }
        // Keep repainting while an off-thread reference recompute is in flight, so its result is
        // polled and installed (and the view sharpens) as soon as it lands. Repaint immediately while
        // interacting so an active dive stays smooth; otherwise throttle to ~20 Hz — a progressive
        // build keeps a receiver open through the multi-second full-refine stage, and a bare
        // per-frame repaint there re-runs the un-cached color/downsample pass continuously and pegs
        // the GPU (the iterate pass is IterKey-cached, but the color pass is not). ~50 ms polling
        // installs the result within an imperceptible delay while letting the GPU idle between polls.
        if self.recompute_rx.iter().any(|r| r.is_some()) {
            let now = ctx.input(|i| i.time);
            let interacting = now - self.pointer.settle_t[0] < SETTLE_DELAY
                || now - self.pointer.settle_t[1] < SETTLE_DELAY;
            if interacting {
                ctx.request_repaint();
            } else {
                crate::diag::repaint_after(ctx, std::time::Duration::from_millis(50));
            }
        }
        let body_ms = frame_start.elapsed().as_secs_f64() * 1000.0;
        self.perf.cpu_ms = ema(self.perf.cpu_ms, body_ms);
        // ⭐⭐THE BUDGET-BLIND TRIPWIRE (see `render::budget_blind`). Count what the WALL says
        // about this frame, against what the budget controller was told about it. A frame only
        // counts as wall-slow if we ASKED for a repaint: without one, eframe falls back to its
        // ~1 Hz tick and the interval measures idling, not cost — the same discriminator the
        // slow-frame line below relies on, and the one that produced two wrong diagnoses when it
        // was missing. ⚠The ask that governs the interval is the PREVIOUS frame's (`gap_due`).
        // This frame's own ask stood in for it, and the first frame after an idle wait asks (its
        // work resumes): a window left alone for 477 s woke to `FRAME BUDGET IS BLIND` and a
        // DEAD-MAN reset (the maintainer's log, 2026-10-25).
        {
            let target = crate::tunables::cost().tdr_budget_ms;
            let busy = self.perf.gap_due && ctx.has_requested_repaint();
            // The interval less any synchronous offscreen render inside it (the app's own blocking
            // work, not a live dispatch) and less the sleep the last frame asked for (the settled
            // beat): see `render::tripwire_dt` and `diag::planned_sleep_ms`.
            let planned_ms = diag::planned_sleep_ms(ctx.requested_repaint_last_pass());
            let dt_ms = render::tripwire_dt(self.perf.last_dt_ms, self.perf.prev_offscreen_ms, planned_ms);
            // PER VIEW (finding U15): the wall interval is the window's, so a slow frame counts
            // for every live view; but each view's warning is judged against ITS OWN readings and
            // reports ITS OWN state — one panel's healthy reading must not silence the other's.
            let views = if self.dual { 2 } else { 1 };
            // …and only a view whose OWN work could be what was slow (`render::own_work_in_flight`):
            // a finished view that has sent the GPU nothing is not judged by a stall it had no part
            // in, so neither is its budget cut. A slow frame without its work neither counts nor
            // resets its run.
            let own: [bool; 2] = std::array::from_fn(|v| {
                render::own_work_in_flight(self.perf.frame_idx, self.perf.fe_dispatch_frame[v], self.perf.view_outstanding(v))
            });
            if busy && dt_ms > target {
                for v in (0..views).filter(|&v| own[v]) {
                    self.perf.blind_slow_frames[v] = self.perf.blind_slow_frames[v].saturating_add(1);
                }
            } else if dt_ms < target * 0.5 {
                // Comfortably quick again: the episode is over, and the next one gets its own
                // warning. Hysteresis on purpose — resetting at the target would let a run
                // oscillating either side of it re-arm the warning every few frames.
                if crate::tunables::cost().dead_man == 1 {
                    for v in 0..views {
                        if self.perf.blind_warned[v] {
                            diag::log_line(
                                "render",
                                &format!(
                                    "DEAD-MAN cleared: view={v} frame {:.0}ms (under {:.0}ms) — budget {:.3e} may grow again",
                                    dt_ms,
                                    target * 0.5,
                                    self.perf.fe_budget[v] as f64
                                ),
                            );
                        }
                    }
                }
                self.perf.blind_slow_frames = [0, 0];
                self.perf.blind_slow_readings = [0, 0];
                self.perf.blind_warned = [false, false];
            }
            // The `FRACTADYNE_DEAD_MAN_AT` instrument: this frame fires the dead-man unconditionally.
            let forced = crate::Perf::dead_man_at() > 0 && self.perf.frame_idx == crate::Perf::dead_man_at() as u64;
            // `v` indexes several per-view arrays at once, not one slice.
            #[allow(clippy::needless_range_loop)]
            for v in 0..views {
                // Eight slow frames, or ONE in the lethal band (see `render::budget_blind_lethal`).
                if !forced && !render::budget_blind(
                    self.perf.blind_slow_frames[v],
                    self.perf.blind_slow_readings[v],
                    self.perf.blind_warned[v],
                ) && !render::budget_blind_lethal(
                    dt_ms,
                    busy && own[v],
                    self.perf.blind_slow_readings[v],
                    self.perf.blind_warned[v],
                ) {
                    continue;
                }
                self.perf.blind_warned[v] = true;
                let (rebase, bla_skip) = self.live_work_counters(v);
                let msg = format!(
                    "⚠FRAME BUDGET IS BLIND: view={v} {} frames in a row over {target:.0}ms by the \
                     wall (worst {:.0}ms) and NOT ONE reading the budget controller judged slow for \
                     this view — budget still {:.3e}, last reading {:.1}ms for {:.3e} steps, mode={} \
                     rebase={rebase} bla_skip={bla_skip}. The dispatch is sitting in a queue the \
                     timestamp cannot see; the budget cannot shrink and `chunk_over` compares \
                     against it, so the frame will not be chunked either.",
                    self.perf.blind_slow_frames[v],
                    dt_ms,
                    self.perf.fe_budget[v] as f64,
                    self.perf.last_iterate_ms[v],
                    self.perf.fe_steps_last[v] as f64,
                    // This frame's plan — `?` if the view was not built this frame (0 is a mode).
                    if self.perf.rec[v].plan_calls > 0 { self.perf.rec[v].mode.to_string() } else { "?".into() },
                );
                diag::log_line("render", &msg);
                // The main view as a file beside the log, to open it again (`save_blind_view`); the
                // crash view it writes is the main view's, so a Julia pane's blind frame has none.
                if v == 0 {
                    let r = &self.ref_cache[0];
                    save_blind_view(self.perf.frame_idx, r.orbit_len, r.ref_pt.as_ref());
                }
                diag::budget_note(format!(
                    "BLIND v{v}: {} wall-slow frames, 0 slow readings",
                    self.perf.blind_slow_frames[v]
                ));
                // ⭐⭐THE WALL-CLOCK DEAD-MAN (`DEAD_MAN`, design §5.1/§8): the budget drops to the
                // bootstrap, which bounds every dispatch path at once, and growth is refused until
                // the latch clears (`apply_iterate_measurement`). A pool of readings priced against
                // the old budget describes nothing now, so it goes too.
                if crate::tunables::cost().dead_man == 1 {
                    let cur = self.perf.fe_budget[v];
                    let next = render::dead_man_budget(cur, self.perf.bootstrap_steps_measured(v));
                    self.perf.fe_budget[v] = next;
                    self.perf.fe_budget_ok[v] = false;
                    self.perf.reading_pool[v] = render::ReadingPool::default();
                    diag::log_line(
                        "render",
                        &format!(
                            "DEAD-MAN: view={v} budget {:.3e} → {:.3e} (bootstrap); growth refused until a \
                             frame under {:.0}ms",
                            cur as f64,
                            next as f64,
                            target * 0.5
                        ),
                    );
                }
            }
        }
        // ⭐SLOW-FRAME ATTRIBUTION. A long frame interval has two very different causes and the
        // interval alone cannot tell them apart: time spent INSIDE `update` (CPU work — reference
        // installs, UI, a blocking wait we own) versus time spent OUTSIDE it (eframe's acquire /
        // present, i.e. blocked on the GPU, or simply idle waiting for the next repaint request).
        // Guessing between them cost this project two wrong diagnoses of the same crash: a 1.018 s
        // frame cadence after the df32→floatexp switch reads equally well as "1 Hz idle timer" and
        // as "1 s GPU dispatches", and the two call for opposite fixes. `outside` is measured
        // against the PREVIOUS frame's body, since dt spans `frame_start(N-1) → frame_start(N)`.
        // ⚠While the BLA-suppression instrument is armed, log EVERY frame regardless of the 200 ms
        // threshold. Without this the window is unobservable and the instrument cannot be checked:
        // on 2026-08-16 the RX 6800 XT armed it correctly at frame 1861 for frames 1861–2061, and
        // the first frame that happened to exceed the slow threshold was frame 3229 — 1368 frames
        // PAST the window. Both the "it works" reading on the dev 3080 and the "it did nothing"
        // reading on the Radeon were taken from frames outside the window and meant nothing.
        // Bounded by N frames by construction, so this cannot flood a normal run.
        let instrumented = self.perf.frame_idx < self.perf.bla_suppress_until[0].max(self.perf.bla_suppress_until[1]);
        if body_ms > 200.0 || self.perf.last_dt_ms > 200.0 || instrumented {
            let outside = self.perf.last_dt_ms - self.perf.prev_body_ms;
            let rebase_bla = self.live_work_counters(0);
            // In dual view, the second panel's state too — it used to be view 0's alone, and the
            // 2026-09-18 lethal-band grind was dual view (finding U15).
            let v1 = if self.dual {
                let (rb, bs) = self.live_work_counters(1);
                format!(
                    " | view 1: steps={:.3e} budget={:.3e} rebase={rb} bla_skip={bs} ref_len={} partial={}",
                    self.perf.fe_steps_last[1] as f64,
                    self.perf.fe_budget[1] as f64,
                    self.ref_cache[1].orbit_len,
                    self.ref_cache[1].partial,
                )
            } else {
                String::new()
            };
            diag::log_line(
                "render",
                &format!(
                    "slow frame {}: dt={:.0}ms = body {:.0}ms + outside(acquire/present/idle) \
                     {:.0}ms repaint_requested={}{} — mode={} steps={:.3e} budget={:.3e} \
                     rebase={} bla_skip={} ref_len={} partial={}{v1}",
                    self.perf.frame_idx,
                    self.perf.last_dt_ms,
                    self.perf.prev_body_ms,
                    outside.max(0.0),
                    // ⭐The discriminator between "blocked on the GPU" and "idle". If the app
                    // requested no repaint, eframe falls back to its ~1 Hz tick and the interval
                    // measures NOTHING about cost — 1018/1016/1017 ms three frames running is a
                    // timer, not GPU work, and the two want opposite fixes.
                    ctx.has_requested_repaint(),
                    // The interval was the app waiting for input (the frame before asked for none).
                    if self.perf.gap_due { "" } else { " after an idle wait" },
                    self.perf.last_mode,
                    self.perf.fe_steps_last[0] as f64,
                    self.perf.fe_budget[0] as f64,
                    // BLA effectiveness on the very frame that was slow. `bla_skip` near zero
                    // against a large `rebase` says the reference is wrong for this iteration
                    // count, not that the frame is intrinsically expensive.
                    rebase_bla.0,
                    rebase_bla.1,
                    // Reference state closes the loop: bla_skip≈0 with a short NON-partial
                    // (escaped) reference = the unfit-reuse pathology, not an expensive view.
                    self.ref_cache[0].orbit_len,
                    self.ref_cache[0].partial,
                ),
            );
            // FORCE the log and the frame record to disk. A slow frame is the prelude a hard hang
            // leaves behind, and the OS cache does not survive one: on PLUTO (2026-09-27, the
            // dead-man BEFORE arm) the machine hung after a 2,017 ms frame, and `fractadyne.log`,
            // `frames.bin` and `frames.jsonl` all came back as zeros — the artifacts built to
            // explain exactly that failure. Slow frames are ≥200 ms apart, so this is bounded. The
            // log's writer thread does the syncing; this frame waits for it at most 100 ms.
            if body_ms > 200.0 || self.perf.last_dt_ms > 200.0 {
                diag::sync_to_disk();
            }
        }
        // --uitest: the frame a screenshot shows is drawn now; its text is read for the layout check.
        self.uitest_note_text(ctx);
        self.emit_frame_records(ctx, body_ms);
        self.perf.prev_body_ms = body_ms;
        self.perf.update_done_at = app_micros();
        // A file picker this frame held open is a person choosing, not a dispatch (`diag::modal`).
        self.perf.offscreen_ms += diag::take_modal_ms();
        self.perf.prev_offscreen_ms = self.perf.offscreen_ms;
        self.perf.offscreen_ms = 0.0;

        // Navigation history: record a location each time the single view settles after
        // a pan/zoom gesture (its own dedup avoids repeats). Discrete jumps record
        // explicitly. Skipped in dual view.
        let interacting_now = ctx.input(|i| i.time) - self.pointer.settle_t[0] < SETTLE_DELAY;
        if self.nav.was_interacting && !interacting_now && !self.dual {
            self.record_nav();
        }
        self.nav.was_interacting = interacting_now;

        // Frame-rate cap: pace the main thread so we don't render faster than the cap
        // (paired with vsync this snaps to a clean sub-rate, e.g. 60 on a 120 Hz panel).
        if let Some(cap) = self.fps_cap {
            if cap > 0.0 {
                let target = 1.0 / cap;
                let spent = frame_start.elapsed().as_secs_f64();
                if spent < target {
                    let nap = target - spent;
                    // Remembered so the next frame's interval can subtract it — see cap_sleep_ms.
                    self.perf.cap_sleep_ms = nap * 1000.0;
                    std::thread::sleep(std::time::Duration::from_secs_f64(nap));
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/unit/test_layout.rs"]
mod test_layout;
