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




// ================================================================================================
// impl FractadyneApp - Export glue
// ================================================================================================


// ================================================================================================
// impl FractadyneApp - Frame measurement + budget plumbing
// ================================================================================================





// ================================================================================================
// impl FractadyneApp - Small utilities
// ================================================================================================


// ================================================================================================
// The frame loop
// ================================================================================================


#[cfg(test)]
#[path = "../tests/unit/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/unit/test_layout.rs"]
mod test_layout;
