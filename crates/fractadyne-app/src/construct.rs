//! Construction: attaching the GPU, building the initial state and applying the command line's masses.

use super::*;

impl FractadyneApp {

    /// Attach the window's GPU and egui context to an app built by [`Self::new_state`]: the
    /// renderer, the device's limits and fault handlers, fonts, theme, and the adapter facts.
    /// Called from eframe's creation callback, once the window and device exist.
    pub(crate) fn attach_gpu(&mut self, cc: &eframe::CreationContext<'_>) {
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
    pub(crate) fn new_state(args: &[String]) -> Self {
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
                uitest_accum: false,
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
