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



// ================================================================================================
// Export + gallery helpers
// ================================================================================================




// ================================================================================================
// Issue reporting (Help -> Report an issue)
// ================================================================================================


// ================================================================================================
// UI geometry + interaction helpers
// ================================================================================================


// ================================================================================================
// The state FractadyneApp stores (field types, grouped by domain)
// ================================================================================================

















// ================================================================================================
// FractadyneApp - all application state
// ================================================================================================


// ================================================================================================
// impl FractadyneApp - Construction + applying the parsed CLI
// ================================================================================================



// ================================================================================================
// impl FractadyneApp - Session persistence + autosave
// ================================================================================================




// ================================================================================================
// impl FractadyneApp - Bookmarks, thumbnails + the gallery
// ================================================================================================


// ================================================================================================
// impl FractadyneApp - Navigation, view control + pointer input
// ================================================================================================









// ================================================================================================
// impl FractadyneApp - Feature solve (minibrot / Misiurewicz) + location exchange (.fdn/.kfr, issue reports)
// ================================================================================================




// ================================================================================================
// impl FractadyneApp - Coloring + animation
// ================================================================================================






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
    pub(crate) fn update_minimap(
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
