//! Start-up's shader compile, with the window showing.
//!
//! eframe shows the window only after its first frame (eframe 0.31: built hidden, made visible in
//! `post_rendering`), and the renderer's pipelines used to be built before that frame, in the
//! creation callback (`FractadyneApp::attach_gpu`). With the driver's shader cache cold, the first
//! start after an update of Fractadyne or of the driver, that was 10-16 s on the RTX 3080 and the
//! RX 6800 XT with nothing on the screen or the taskbar (2026-11-24): long enough to think the
//! program had not started. Now a worker builds them while `update` draws a screen that says what
//! is happening. On OpenGL, whose context a worker cannot hold that long (the thread waiting for it
//! panics: `fractadyne_gpu::compile_custom_async`), the screen is shown first and the window's
//! thread builds them after it.
//!
//! ⭐**A one-shot `--render` builds no renderer** (2026-12-09): the window's renderer is for the
//! live view, which a `--render` (and the other modes of its flag: lanes, zoom videos, assembly,
//! the iteration EXR, the audits) never draws; it renders through the export's own pipelines and
//! exits. Building it was most of what start-up compiles (warm, 150-170 ms on an RTX 3080 in
//! 0.4.0-beta.1, against 100 ms in 0.3.0, as the shader grew from 261 to 374 KB), and the workers
//! it then starts built 13 more pipeline groups beside the render (18-50 ms each). The probe still
//! runs: its verdict decides the product barrier in the export's pipelines too.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use eframe::egui;
use eframe::egui_wgpu::RenderState;
use fractadyne_gpu::{FusionVerdict, GpuError, PreparedRenderer};

use crate::diag;

/// How long the first frame waits for the worker before it shows the screen: a warm start builds
/// in 0.1-0.7 s, and a screen that flashes up for a moment would say nothing.
const FIRST_WAIT: Duration = Duration::from_millis(400);

/// Test instrument: the worker waits this many milliseconds before it builds, as a start with a cold
/// shader cache does (`--farmtest` starts its reference render with it).
pub(crate) const SLOW_INSTRUMENT: &str = "FRACTADYNE_SLOW_STARTUP_SHADERS_MS";

/// How long a render child's wait for its shaders counts as alive to the watchdog: past it, its
/// `possible hang` lines say where the build is.
const CHILD_ALIVE: Duration = Duration::from_secs(120);

/// On the window's thread (OpenGL), how many frames of the screen, and for how long, before the
/// build blocks it. ⛔Not the first two: on OpenGL the frames just after the window shows are
/// presented at a stale size, and the one the build froze on screen showed only the screen's last
/// lines, shifted to the top over a black half (RTX 3080, 2026-11-24, for the whole 155 s compile).
const GL_FRAMES: u32 = 8;
const GL_SETTLE: Duration = Duration::from_millis(800);

/// What the build hands back: the product-fusion probe's verdict and the renderer (`None` for a
/// one-shot render, which builds none).
type Built = (Result<FusionVerdict, GpuError>, Option<PreparedRenderer>);

/// Where start-up's renderer is.
pub(crate) enum StartupGpu {
    /// Installed, or not built for a one-shot render (also the state before `attach_gpu`, when
    /// there is no window yet).
    Ready,
    /// A worker builds it; `waited` once the first frame has waited [`FIRST_WAIT`] for it.
    Building { rx: Receiver<Built>, since: Instant, waited: bool },
    /// OpenGL (or no worker thread): the window's thread builds it once the screen has been drawn
    /// [`GL_FRAMES`] times over [`GL_SETTLE`] (`frames` so far); `renderer` false, the probe alone.
    /// (A one-shot render waits for the screen's frames too, as before: on OpenGL the change was
    /// not run, so only what it builds changed, not when.)
    OnThisThread {
        since: Instant,
        frames: u32,
        renderer: bool,
    },
}

impl StartupGpu {
    /// Start building the renderer for `rs`'s device: on a worker, or (OpenGL) on the window's
    /// thread after the screen is up. `renderer` false (a one-shot render): the probe alone.
    pub(crate) fn start(rs: &RenderState, renderer: bool) -> Self {
        let since = Instant::now();
        if rs.adapter.get_info().backend == eframe::wgpu::Backend::Gl {
            return Self::OnThisThread {
                since,
                frames: 0,
                renderer,
            };
        }
        let (device, queue, format) = (rs.device.clone(), rs.queue.clone(), rs.target_format);
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("fd-startup-shaders".into())
            .spawn(move || {
                let slow = crate::tunables::instrument(SLOW_INSTRUMENT);
                if slow > 0 {
                    std::thread::sleep(Duration::from_millis(slow.into()));
                }
                let _ = tx.send(build(&device, &queue, format, renderer));
            });
        match spawned {
            Ok(_) => Self::Building {
                rx,
                since,
                waited: false,
            },
            Err(e) => {
                diag::log_line(
                    "start",
                    &format!(
                        "no thread for the shader compile ({e}): the window's thread builds it"
                    ),
                );
                Self::OnThisThread {
                    since,
                    frames: 0,
                    renderer,
                }
            }
        }
    }

    fn since(&self) -> Option<Instant> {
        match self {
            Self::Ready => None,
            Self::Building { since, .. } | Self::OnThisThread { since, .. } => Some(*since),
        }
    }
}

/// The product-fusion probe, then the renderer's pipelines: the probe decides whether the iterate
/// pipelines get the WGSL product barrier, so it runs first. ⭐Start-up's phases as breadcrumbs: a
/// driver that dies compiling a shader leaves a crash report whose `activity` says which (Eris,
/// 2026-11-09, died 7 s into an OpenGL start-up).
fn build(
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
    format: eframe::wgpu::TextureFormat,
    renderer: bool,
) -> Built {
    diag::breadcrumb("start-up: the product-fusion probe (one pipeline)".into());
    let fusion = fractadyne_gpu::detect_product_fusion(device, queue);
    if !renderer {
        return (fusion, None);
    }
    diag::breadcrumb("start-up: building the renderer's pipelines".into());
    (
        fusion,
        Some(fractadyne_gpu::prepare_renderer(device, queue, format)),
    )
}

impl crate::FractadyneApp {
    /// Once a frame, first thing, until start-up's renderer is installed: take it when it is built
    /// (and finish start-up), else draw the start-up screen. `true` when the frame goes on as usual.
    ///
    /// ⛔A farm's render child waits in its FIRST frame, however long, and draws no screen. Its window
    /// is never shown (eframe shows it once a frame is painted, and this one ends in the child's
    /// exit); with the screen up, the child then hid a window that was showing and asked for another
    /// frame, which Windows never gives a hidden window: every start whose shaders took longer than
    /// [`FIRST_WAIT`], so every first one after an update, hung until its farm gave up on it (two
    /// minutes for the self-check, five for a run; found 2026-12-13).
    pub(crate) fn startup_gpu_ready(&mut self, ctx: &egui::Context, frame: &eframe::Frame) -> bool {
        let Some(rs) = frame.wgpu_render_state() else { return true };
        let since = match self.startup_gpu.since() {
            None => return true,
            Some(s) => s,
        };
        // Time this thread spends here (the first frame's wait; on OpenGL the build) is not GPU work:
        // discounted from the next frame's interval like the speed probe's, or the frame budget reads
        // a 195 s OpenGL build as one frame it never priced (PLUTO's 3070 on OpenGL, 2026-11-24).
        let t = Instant::now();
        let child = self.render_cli.tour_cfg.farm_child && self.render_cli.tour.is_some();
        let built = match &mut self.startup_gpu {
            StartupGpu::Ready => None,
            StartupGpu::Building { rx, waited, .. } => {
                let wait = if *waited { Duration::ZERO } else { FIRST_WAIT };
                *waited = true;
                let mut got = rx.recv_timeout(wait);
                while child && matches!(got, Err(RecvTimeoutError::Timeout)) {
                    if t.elapsed() < CHILD_ALIVE {
                        diag::alive();
                    }
                    got = rx.recv_timeout(Duration::from_millis(500));
                }
                match got {
                    Ok(b) => Some(b),
                    Err(RecvTimeoutError::Timeout) => None,
                    // Its panic wrote a crash report; this thread's ends the program, with the dialog.
                    Err(RecvTimeoutError::Disconnected) => {
                        panic!("start-up: the thread building the renderer's pipelines ended without them")
                    }
                }
            }
            StartupGpu::OnThisThread {
                frames, renderer, ..
            } => {
                if child || (*frames >= GL_FRAMES && since.elapsed() >= GL_SETTLE) {
                    Some(build(&rs.device, &rs.queue, rs.target_format, *renderer))
                } else {
                    *frames += 1;
                    None
                }
            }
        };
        match built {
            Some(b) => {
                // Only this frame's: the screen's frames return before any interval is measured.
                self.perf.startup_probe_ms += t.elapsed().as_secs_f64() * 1000.0;
                self.finish_startup_gpu(rs, b, since);
                true
            }
            None => {
                self.draw_startup_screen(ctx, since);
                // The spinner and the seconds; on OpenGL, the frames that lead up to the build, at once.
                if matches!(self.startup_gpu, StartupGpu::OnThisThread { .. }) {
                    ctx.request_repaint();
                } else {
                    diag::repaint_after(ctx, Duration::from_millis(100));
                }
                false
            }
        }
    }

    /// Start-up's last steps, which need the renderer: install it, start the trap shapes' own
    /// pipelines, and mark start-up done. A one-shot render (no renderer built) only logs the probe
    /// and moves on.
    fn finish_startup_gpu(&mut self, rs: &RenderState, (fusion, prepared): Built, since: Instant) {
        let built = prepared.is_some();
        if let Some(prepared) = prepared {
            fractadyne_gpu::install_prepared_renderer(rs, prepared);
        }
        self.startup_gpu = StartupGpu::Ready;
        // The workers build the live renderer's own pipelines (and warm the driver's cache for a GUI
        // session's later exports): nothing a one-shot render reads, and they ran beside it.
        if built {
            // The trap shapes' own pipelines, compiled on a worker while the window starts (seconds cold).
            fractadyne_gpu::warm_trap_shapes(rs);
            // And the color pass with Binary decomposition and the rays, which frames without them leave out.
            fractadyne_gpu::warm_color_lines(rs);
        }
        crate::log_product_fusion("main", &fusion);
        // A driver may have put its own crash handler in place of ours as it loaded.
        diag::native_crash::reinstall("the graphics driver's start-up");
        let ms = since.elapsed().as_millis();
        if built {
            diag::log_line(
                "start",
                &format!("the renderer's pipelines were ready {ms} ms after the window opened"),
            );
            diag::breadcrumb("start-up: the renderer is ready".into());
        } else {
            diag::log_line(
                "start",
                &format!("a one-shot render: the window's renderer is not built (the render builds its own pipelines); the probe took {ms} ms"),
            );
            diag::breadcrumb("start-up: done (a one-shot render builds no window renderer)".into());
        }
        diag::set_phase(diag::advice::Phase::Running);
        // Only a start-up that built the renderer, the step an earlier start-up with no crash
        // report may have died in, says start-up gets through here.
        if built {
            crate::gpu_choice::fallback::start_up_done(diag::advice::api_name(
                rs.adapter.get_info().backend,
            ));
        }
    }

    /// What the window shows while start-up compiles the shaders.
    fn draw_startup_screen(&self, ctx: &egui::Context, since: Instant) {
        let on_this_thread = matches!(self.startup_gpu, StartupGpu::OnThisThread { .. });
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.36).max(0.0));
                ui.add(egui::Spinner::new().size(28.0));
                ui.add_space(14.0);
                ui.heading(tr!(startup_shaders_title));
                ui.add_space(8.0);
                let width = ui.available_width().min(520.0);
                ui.allocate_ui_with_layout(egui::vec2(width, 0.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                    ui.label(tr!(startup_shaders_body));
                    if on_this_thread {
                        ui.label(tr!(startup_shaders_gl_note));
                    }
                });
                // The seconds, where they can count: on OpenGL the build freezes the window at "0 s".
                if !on_this_thread {
                    ui.add_space(8.0);
                    ui.weak(tr!(startup_shaders_elapsed, seconds = since.elapsed().as_secs()));
                }
            });
        });
    }
}
