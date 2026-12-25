//! The harness modes the command line turns on: their state and the windowed harnesses' flag
//! parsing ([`Windowed::from_args`], moved from `FractadyneApp::new_state`), the per-frame hooks
//! `update()` runs for the in-loop harnesses, and the branches of the mode ladder that run a suite
//! and exit (moved from `cli.rs`).

use super::profile;
use crate::{arg_parse, arg_size};

/// `--selftest` mode state, parsed from the EXPANDED argv (see `selftest_filter`'s
/// old note: raw `std::env::args()` would bypass `@response-file` expansion).
pub(crate) struct SelftestCli {
    /// CLI `--selftest`: run the GPU validation suite, print a report, and exit.
    pub(crate) run: bool,
    pub(crate) done: bool,
    /// `--selftest-filter <substr>`, `--selftest-list`, `--bless` — parsed here from the
    /// EXPANDED args so they honor `@response-file` / `--args-file` expansion. `run_selftest`
    /// must read these, NOT `std::env::args()` (raw args bypass the expansion `main()` did).
    pub(crate) filter: Option<String>,
    pub(crate) list: bool,
    pub(crate) bless: bool,
    /// `--bless-new-adapter`: let `--bless` on a card other than the one
    /// `validation/golden/BLESSED-GPU.txt` names overwrite the REFERENCE set, moving the release
    /// gate's reference adapter (W8). Without it, such a bless writes that card's own set.
    pub(crate) bless_new_adapter: bool,
}

/// `--profile` mode state (the profiling harness: benchmark regions -> logs/).
pub(crate) struct ProfileCli {
    /// CLI `--profile`: run the profiling harness (benchmark regions), log to `logs/`, exit.
    pub(crate) run: bool,
    pub(crate) done: bool,
    pub(crate) reps: u32,
    pub(crate) regions: Option<String>,
    pub(crate) out: Option<std::path::PathBuf>,
}

/// `--frametest` mode state (frame-timing / stutter harness dive shape).
pub(crate) struct FrametestCli {
    /// CLI `--frametest`: run the frame-timing / stutter harness (deep-zoom dive), log, exit.
    pub(crate) run: bool,
    /// `--frametest --center X Y` (full-precision decimals; default seahorse).
    pub(crate) center: Option<(String, String)>,
    pub(crate) steps: u32,
    pub(crate) hold: u32,
    pub(crate) dive: f64,
}

/// What the `--uitest` steps `animation-speeds` (stage B5) and `animating-*` (B10) change, held to be
/// put back: the palette's mode, speed and offset; the relief light's switch, its turning, angle and
/// speed; the glow's switch, its flowing, phase and speed; and for B10 the orbit overlay and its dot,
/// and the method, trap shape, placement, phase animation and its speed.
#[derive(Clone, Copy)]
pub(crate) struct HeldAnimations {
    pub(crate) palette: (crate::PaletteAnim, f32, f32),
    pub(crate) light: (bool, bool, f32, f32),
    pub(crate) glow: (bool, bool, f32, f32),
    pub(crate) orbit: Option<(bool, bool)>,
    pub(crate) trap: Option<(crate::ColorMethod, crate::TrapType, crate::TrapPlace, bool, f32)>,
}

/// Each animation's clock as `--uitest`'s `animating-*` steps read it (stage B10): the palette's
/// offset, the light's angle, the glow's phase, the trap's phase, the orbit dot's place, the masses'
/// time, the generation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Clocks {
    pub(crate) palette: f32,
    pub(crate) light: f32,
    pub(crate) glow: f32,
    pub(crate) phase: f32,
    pub(crate) dot: f32,
    pub(crate) masses: f64,
    pub(crate) life: u64,
}

impl Clocks {
    /// `a`'s clock, as a number to compare.
    pub(crate) fn of(&self, a: crate::animating::Animation) -> f64 {
        use crate::animating::Animation as A;
        match a {
            A::Palette => f64::from(self.palette),
            A::Light => f64::from(self.light),
            A::Glow => f64::from(self.glow),
            A::TrapPhase => f64::from(self.phase),
            A::OrbitDot => f64::from(self.dot),
            A::Masses => self.masses,
            A::Life => self.life as f64,
        }
    }
}

/// A list of switches or values by name, as `--uitest` reads them, each as text to compare.
pub(crate) type Named = Vec<(&'static str, String)>;

/// What `--uitest`'s `extras-*` steps (stage B11) note: the extras' switches as the step set them
/// (`uitest_extras_switches`, read field by field, not through `extras`), every other value Turn
/// off extras must keep, the switches and the animations on at the first frame after Turn off extras
/// kept its undo, whether one was on again after that, and what to put back after the step.
pub(crate) struct UitestExtras {
    pub(crate) set: Named,
    pub(crate) kept: Named,
    pub(crate) seen_off: Option<(Named, Vec<crate::animating::Animation>)>,
    pub(crate) on_again: bool,
    /// The `extras-dropped` step: whether opening a view dropped the undo at once.
    pub(crate) view_dropped: Option<bool>,
    pub(crate) restore: crate::extras::Extras,
    pub(crate) method: crate::ColorMethod,
}

/// One-shot dev-harness modes: each field is a CLI-requested mode that drives the app
/// from `update()`'s ladder (`cli_mode_ladder` / `harness_frame_hooks`) and exits or
/// finishes on its own.
pub(crate) struct HarnessModes {
    /// CLI `--uitest [DIR]`: scripted walk through every UI screen + the live-render bands,
    /// screenshotting each and writing a review bundle (see `mod uitest`), then exit.
    pub(crate) uitest: Option<crate::harness::uitest::UiTest>,
    /// `--uitest` scratch for the control-panel toggle step: the canvas and panel widths measured
    /// while the panel was still open, so the reflow after hiding it can be compared against what
    /// the layout actually did rather than against the panel's nominal width.
    pub(crate) uitest_central_w: Option<f32>,
    /// `--uitest`: the grid and color of the frame the window last drew ([`super::uitest::DrawnFrame`]).
    pub(crate) uitest_drawn: Option<super::uitest::DrawnFrame>,
    /// `--uitest`: the size of the second card's frame the main view last took in (`--worker-gpu`).
    pub(crate) uitest_worker_res: Option<[u32; 2]>,
    pub(crate) uitest_panel_w: Option<f32>,
    /// `--uitest`: supersampling at rest is on for this step (`palette-browser-refining`), as it is
    /// for a user; every other step does without (`accumulation_allowed`).
    pub(crate) uitest_accum: bool,
    /// The supersampling the walk's `trap-phase-animating` screen replaced, put back by the next.
    pub(crate) uitest_held_aa: Option<u32>,
    /// The shader key the `formula-apply-async` step applied, so its record can check that the
    /// view switched to exactly that formula.
    pub(crate) uitest_async_key: Option<u64>,
    /// Pointer events the `life-draw` step feeds the app, one a frame, at CELLS of the Life view
    /// (turned into positions as they are fed, so they land on the cell whatever the layout).
    pub(crate) uitest_pointer: std::collections::VecDeque<crate::UiPointer>,
    /// Key and text events the `palette-*` steps feed the app, one batch a frame, through egui's own
    /// input (design/command-palette.md §6). While any are queued the window counts as focused: the
    /// walk's window never has the OS focus, and egui's text field takes no keys without it.
    pub(crate) uitest_keys: std::collections::VecDeque<Vec<egui::Event>>,
    /// The control panel's section states before a `palette-reveal*` or `panel-sections-kept` step
    /// changed them, put back between steps so the walk's later screens find the panel as before.
    pub(crate) uitest_sections: Option<std::collections::BTreeMap<String, bool>>,
    /// "Sound when a render finishes" before the `palette-flip` step switched it, put back after.
    pub(crate) uitest_finish_sound: Option<bool>,
    /// The animations before the `animation-speeds` step ran three of them (stage B5), put back
    /// after.
    pub(crate) uitest_animations: Option<HeldAnimations>,
    /// The `animating-*` steps (stage B10): the clocks at the first frame Pause all held something,
    /// at the last, and how many frames it held them.
    pub(crate) uitest_held_clocks: Option<(Clocks, Clocks, u32)>,
    /// The `extras-*` steps (stage B11): what they set and saw, and what goes back after them.
    pub(crate) uitest_extras: Option<UitestExtras>,
    /// The click-to-zoom tool before a `masses-*` step (stage B8) set its own, put back after.
    pub(crate) uitest_click_zoom: Option<bool>,
    /// The command whose menu item the `menu-switch` and `menu-command` steps click (stage A3):
    /// `menu_cmd` notes where it draws it.
    pub(crate) uitest_menu_target: Option<crate::ui::command_palette::Cmd>,
    /// `--uitest`'s `slider-*` steps: each press (`true`) and release on the Cycle slider's track as
    /// fed, with the input time of its frame (egui times a double-click between frames).
    pub(crate) uitest_slider_times: Vec<(bool, f64)>,
    /// `--uitest`'s `light-dial-*` steps: where the light dial was on the frame before, and the
    /// frames this step has held an event for it, so an event aimed at it waits until it stays put
    /// (see `raw_input_hook`).
    pub(crate) uitest_dial_seen: Option<egui::Rect>,
    pub(crate) uitest_dial_waits: u32,
    /// `--uitest`'s case 7 steps (`formula-slider-deep-slow` and `-held`): the UI thread held on purpose in
    /// `raw_input_hook` ([`super::uitest::UiHold`]); none between steps.
    pub(crate) uitest_hold: Option<super::uitest::UiHold>,
    /// The modifier keys `--uitest` holds down for its queued pointer events (the `turned-ctrl-drag`
    /// step's Ctrl), put on the app's own input each frame; none between steps.
    pub(crate) uitest_modifiers: egui::Modifiers,
    /// `--uitest`: the budget a method sheet cell must fit to be calculated by itself, in place of
    /// `ui::sheet_render::AUTO_BUDGET_S` (0: every cell waits for its Render button).
    pub(crate) uitest_sheet_budget: Option<f64>,
    /// `--uitest`: the method sheet leaves a finished cell's answer where it is, so a step can
    /// capture the cell as it shows while it calculates.
    pub(crate) uitest_sheet_hold: bool,
    /// `--uitest`'s step `zoom-video-angle`: whether the zoom video's window holds the final angle
    /// with the colorings by it on and with Smooth alone, asked as the step is seeded.
    pub(crate) uitest_zoom_angle: Option<(bool, bool)>,
    pub(crate) soak: Option<crate::harness::soak::Soak>,
    /// `--recordtest [FRAMES]`: the frame record's own gate — does it record every frame, fill
    /// every required field, and survive an abort? See `mod recordtest`.
    pub(crate) recordtest: Option<crate::harness::recordtest::RecordTest>,
    /// `--shot`: regenerate the published screenshot from a saved location, then exit.
    pub(crate) shot: Option<crate::harness::shot::Shot>,
    /// CLI `--juliadive [DIR]`: dev harness — dual view, continuous in-app Julia zoom to ~1400×
    /// with periodic screenshots (see `uitest::JuliaDive`). Reproduces the dual-view Julia motion
    /// path deterministically (synthetic OS input proved unreliable for wheel/focus).
    pub(crate) juliadive: Option<crate::harness::uitest::JuliaDive>,
    /// CLI `--dualsettle [DIR]`: dev harness — dual view, live-hover c motion then idle, timed
    /// settled screenshots (the 2026-09-04 blurry-Julia field report).
    pub(crate) dualsettle: Option<crate::harness::uitest::DualSettle>,
    /// CLI `--autodive [LOG10]`: unpaced autopilot dive that hammers the frame-cost controller and
    /// reports whether the lethal regime was reached. See `autodive::AutoDive`.
    pub(crate) autodive: Option<crate::harness::autodive::AutoDive>,
    /// CLI `--chunk-sweep [ITERS]`: measure the UNCENSORED per-window wall cost of a chunked
    /// iterate at the current view. The one measurement that separates the two branches of the
    /// 2026-08-22 device loss — see `mod chunksweep`.
    pub(crate) chunk_sweep: Option<crate::harness::chunksweep::ChunkSweep>,
    /// CLI `--deviceloss-repro [ZOOM_LOG2] [REF_ITER]`: a SAFE reproduction of the deep-interior
    /// device loss — measures the honest floor-window submission cost at small areas and extrapolates
    /// to full resolution, predicting the lethal dispatch without running it. See `mod deviceloss_repro`.
    pub(crate) deviceloss_repro: Option<crate::harness::deviceloss_repro::DeviceLossRepro>,
    /// CLI `--motiontest`: the motion-presentation gate (design/mode2-chunking.md §11) — the
    /// in-loop harness that can see what `--livetest`'s settled checkpoints cannot: what a
    /// chunked view ADOPTS as its frozen texture while the camera is moving.
    pub(crate) motiontest: Option<crate::harness::motiontest::MotionTest>,
    /// CLI `--zoomtest [OCTAVES]`: on-screen update-latency harness for live zooms — the real
    /// window, a virtual Space key through the production glide, every presented frame's wall
    /// interval + what it showed, JSON + summary, exit. See `mod zoomtest`.
    pub(crate) zoomtest: Option<crate::harness::zoomtest::ZoomTest>,
    /// CLI `--divetest FILE`: headless live-dive performance harness (real-time tour windows at
    /// increasing depths through the ACTUAL playback machinery), report + JSON, exit.
    pub(crate) divetest: Option<std::path::PathBuf>,
    /// CLI `--livetest FILE`: headless live-OUTPUT harness — plays a tour through the live
    /// pipeline and validates the frames it shows against offline renders of the same views.
    pub(crate) livetest: Option<std::path::PathBuf>,
    /// `--quick` with `--livetest`: skip the offline oracle (context/black metrics only).
    pub(crate) livetest_quick: bool,
    /// `--method KEY` with `--livetest`: the coloring method the tour plays under, over the tour's
    /// own `[render.coloring]` (coloring plan B1b: one tour, every method).
    pub(crate) livetest_method: Option<crate::ColorMethod>,
    /// `--dump-images` with `--livetest`: every checkpoint's live and truth images, not only a
    /// failing one's (looking at what a number says, B1b).
    pub(crate) livetest_dump: bool,
    /// CLI `--reusetest`: measure reuse-first-zoom reprojection staleness vs Δ-octaves, exit.
    pub(crate) reusetest: bool,
    pub(crate) reusetest_done: bool,
    /// CLI `--resizetest`: headless window-resize aspect-invariant regression harness, exit.
    pub(crate) resizetest: bool,
    /// CLI `--bench-matrix [--bless] [--reps N]`: run the path-coverage perf + regression suite,
    /// compare against (or bless) the baseline, and exit.
    pub(crate) bench_matrix: bool,
    pub(crate) bench_matrix_done: bool,
    /// CLI `--coloring-matrix [--quick] [--only TEXT] [--views F] [--bless] [--out DIR]`: every
    /// coloring method across the families and depth bands of the view set, then exit. See
    /// `mod coloring_matrix`.
    pub(crate) coloring_matrix: Option<super::coloring_matrix::Cli>,
}

impl crate::FractadyneApp {
    /// Per-frame advance hooks for the in-loop dev harnesses (`--shot`, `--uitest`,
    /// `--soak`, `--juliadive`, `--autodive`, `--chunk-sweep`, `--motiontest`).
    /// Order matters and is documented inline; moved verbatim from `update()`.
    pub(crate) fn harness_frame_hooks(
        &mut self,
        ctx: &eframe::egui::Context,
        gpu: &Option<(eframe::wgpu::Device, eframe::wgpu::Queue)>,
        gpu_name: &Option<String>,
    ) {
        // --uitest: advance the scripted UI/live walk. Runs each frame and does NOT exit early —
        // the flags it sets (which dialog is open, which view) must be drawn by the rest of this
        // update(); it screenshots and exits itself once the walk is done. Gated on GPU being up.
        // --shot: load, settle, capture, exit. Before --uitest so the two can never both
        // drive a frame.
        if let (true, Some(gpu)) = (self.harness.shot.is_some(), gpu) {
            self.shot_frame(ctx, gpu);
        }
        if self.harness.uitest.is_some() && gpu.is_some() {
            self.uitest_frame(ctx, gpu_name.as_deref());
        }
        // --soak: sit at a deep view and assert the app keeps producing frames.
        if self.harness.soak.is_some() && gpu.is_some() {
            self.soak_frame(ctx);
        }
        // --recordtest: drive live frames, then audit the frame record against its own count.
        if self.harness.recordtest.is_some() && gpu.is_some() {
            self.recordtest_frame(ctx);
        }
        // --dualsettle: dev harness for the dual-view Julia SETTLE path (same in-loop pattern).
        if self.harness.dualsettle.is_some() && gpu.is_some() {
            self.dualsettle_frame(ctx);
        }
        // --juliadive: dev harness for the dual-view Julia motion path (same in-loop pattern).
        if self.harness.juliadive.is_some() && gpu.is_some() {
            self.juliadive_frame(ctx);
        }
        // --autodive: unpaced controller hammer (same in-loop pattern). Must run AFTER the
        // measurement apply above, so the reading it samples is this frame's.
        if self.harness.autodive.is_some() && gpu.is_some() {
            self.autodive_frame(ctx);
        }
        // --chunk-sweep: let the live view settle, then measure the chunked iterate's per-window
        // wall cost offscreen and exit. It borrows the resident reference, so it MUST run after
        // the reference pipeline has had frames to finish — hence the settle countdown inside.
        if self.harness.chunk_sweep.is_some() {
            if let Some((dev, q)) = gpu {
                let dev = dev.clone();
                let q = q.clone();
                if self.chunk_sweep_step(&dev, &q) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                } else {
                    ctx.request_repaint();
                }
            }
        }
        // --deviceloss-repro: builds its own reference synchronously and measures the floor-window
        // cost, so it does NOT wait for the live pipeline — it runs on the first frame it gets a
        // device and closes. Same in-loop pattern as chunk-sweep.
        if self.harness.deviceloss_repro.is_some() {
            if let Some((dev, q)) = gpu {
                let dev = dev.clone();
                let q = q.clone();
                if self.deviceloss_repro_step(&dev, &q) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                } else {
                    ctx.request_repaint();
                }
            }
        }
        // --motiontest: the motion-presentation gate (same in-loop pattern). It sets this frame's
        // input state (zoom_vel / the Home glide), so it runs BEFORE the central draw below.
        if self.harness.motiontest.is_some() && gpu.is_some() {
            self.motiontest_frame(ctx);
        }
        // --zoomtest: the on-screen update-latency harness (same in-loop pattern). It holds the
        // virtual Space key the central draw and the lookahead pump read this frame, and stamps the
        // interval since the previous update — so it too runs BEFORE the central draw.
        if self.harness.zoomtest.is_some() && gpu.is_some() {
            self.zoomtest_frame(ctx);
        }
    }

    /// The harness branches of `cli_mode_ladder`, which runs them first: each runs its suite and
    /// exits, or does nothing. `ctx` is for the harnesses that draw text into their images.
    pub(crate) fn harness_ladder(
        &mut self,
        ctx: &eframe::egui::Context,
        gpu: &Option<(eframe::wgpu::Device, eframe::wgpu::Queue)>,
    ) {
        // CLI self-test: run the GPU validation suite, print the report, and exit with a
        // status code (0 = all passed).
        if self.selftest.run && !self.selftest.done {
            if let Some((dev, q)) = gpu {
                self.selftest.done = true;
                let ok = self.run_selftest(dev, q);
                crate::exit(if ok { 0 } else { 1 });
            }
        }

        // CLI profiling: render the benchmark regions, time the costly stages, log to `logs/`.
        if self.profile.run && !self.profile.done {
            if let Some((dev, q)) = gpu {
                self.profile.done = true;
                let regions = match &self.profile.regions {
                    Some(path) => match profile::load_regions(std::path::Path::new(path)) {
                        Ok(r) => r,
                        // FATAL, not a fallback. This fell back to the built-ins and exited 0,
                        // so a regions file that failed to parse (measured: one cp1252 em-dash)
                        // profiled eight unrelated views and reported success — the exact trap the
                        // F3 harness taught us to check output files for. The flag is an explicit
                        // request; honoring a different one is worse than stopping.
                        Err(e) => {
                            eprintln!("fractadyne: --regions {path}: {e}");
                            crate::exit(2);
                        }
                    },
                    None => profile::default_regions(),
                };
                let secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let out = self.profile.out.clone().unwrap_or_else(|| {
                    std::path::PathBuf::from(format!("logs/profile-{}.json", Self::file_stamp(secs)))
                });
                let reps = self.profile.reps;
                self.run_profile(dev, q, &regions, reps, &out);
                crate::exit(0);
            }
        }

        // CLI path-matrix benchmark: exercise every rendering path, compare (or bless) the
        // baseline, and flag regressions. `--bless` records; `--reps N` sets timed reps.
        if self.harness.bench_matrix && !self.harness.bench_matrix_done {
            if let Some((dev, q)) = gpu {
                self.harness.bench_matrix_done = true;
                let bless = self.selftest.bless; // shared `--bless` flag
                let reps = self.profile.reps; // shared `--reps N` flag (default 5)
                let code = self.run_bench_matrix(dev, q, bless, reps, false);
                crate::exit(code);
            }
        }

        // CLI coloring matrix: every coloring method across the view set's families and bands;
        // contact sheets, JSON and a summary; exit 1 on a new red cell.
        if self.harness.coloring_matrix.as_ref().is_some_and(|c| !c.done) {
            if let (Some((dev, q)), Some(mut cli)) = (gpu, self.harness.coloring_matrix.take()) {
                cli.done = true;
                let code = self.run_coloring_matrix(Some(ctx), dev, q, &cli).code;
                self.harness.coloring_matrix = Some(cli);
                crate::exit(code);
            }
        }

        // CLI resize regression harness: scripted drag-resize through the real frame logic,
        // asserting every painted frame is aspect-correct (exit 0 = invariant held).
        if self.harness.resizetest {
            if let Some((dev, q)) = gpu {
                self.harness.resizetest = false;
                self.run_resizetest(dev, q); // exits
            }
        }

        if self.harness.reusetest && !self.harness.reusetest_done {
            if let Some((dev, q)) = gpu {
                self.harness.reusetest_done = true;
                self.run_reusetest(dev, q);
                crate::exit(0);
            }
        }

        // CLI headless live-dive harness: real-time tour windows at increasing depths through the
        // actual playback machinery (pacer + lookahead + reuse-hold), stats per depth band, exit.
        if let Some(tour) = self.harness.divetest.clone() {
            if let Some((dev, q)) = gpu {
                let secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let out = self.profile.out.clone().unwrap_or_else(|| {
                    std::path::PathBuf::from(format!("logs/divetest-{}.json", Self::file_stamp(secs)))
                });
                self.run_divetest(dev, q, &tour, &out);
                crate::exit(0);
            }
        }

        // CLI headless live-OUTPUT harness: play a tour through the live pipeline and validate the
        // frames it puts on screen against offline renders of the same views; exits by
        // `crate::verdict` (2 drift from the blessed baseline, 3 nothing judged).
        if let Some(tour) = self.harness.livetest.clone() {
            if let Some((dev, q)) = gpu {
                let (w, h) = self.tour_size_or(960, 540);
                let out = self
                    .render_cli.tour_cfg
                    .out
                    .clone()
                    .unwrap_or_else(|| std::path::PathBuf::from("logs"));
                let seg = self.render_cli.tour_cfg.segment.clone();
                let code =
                    self.run_livetest(dev, q, &tour, seg.as_deref(), [w, h], &out, self.harness.livetest_quick);
                crate::exit(code);
            }
        }

        if self.frametest.run {
            if let Some((dev, q)) = gpu {
                let secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let out = self.profile.out.clone().unwrap_or_else(|| {
                    std::path::PathBuf::from(format!("logs/frametest-{}.json", Self::file_stamp(secs)))
                });
                let (steps, hold, dive) = (self.frametest.steps, self.frametest.hold, self.frametest.dive);
                self.run_frametest(dev, q, steps, hold, dive, 512, &out);
                crate::exit(0);
            }
        }
    }
}

/// The windowed harnesses the command line turns on, parsed in one place; `FractadyneApp::new_state`
/// destructures it into the [`HarnessModes`] fields of the same names. Moved from `new_state`.
pub(crate) struct Windowed {
    pub(crate) shot: Option<super::shot::Shot>,
    pub(crate) uitest: Option<super::uitest::UiTest>,
    pub(crate) soak: Option<super::soak::Soak>,
    pub(crate) recordtest: Option<super::recordtest::RecordTest>,
    pub(crate) autodive: Option<super::autodive::AutoDive>,
    pub(crate) motiontest: Option<super::motiontest::MotionTest>,
    pub(crate) zoomtest: Option<super::zoomtest::ZoomTest>,
    pub(crate) juliadive: Option<super::uitest::JuliaDive>,
    pub(crate) dualsettle: Option<super::uitest::DualSettle>,
    pub(crate) chunk_sweep: Option<super::chunksweep::ChunkSweep>,
    pub(crate) deviceloss_repro: Option<super::deviceloss_repro::DeviceLossRepro>,
}

impl Windowed {
    /// Each windowed harness's flags, or `None` when it was not asked for. A malformed value
    /// exits 2 here, as it did in `new_state`.
    pub(crate) fn from_args(args: &[String]) -> Windowed {
        let val = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
        let shot = if args.iter().any(|a| a == "--shot") {
            let loc = match val("--shot").filter(|s| !s.starts_with('-')) {
                Some(s) => std::path::PathBuf::from(s),
                None => {
                    eprintln!("fractadyne: --shot needs a location file (.fdn or an exported view).");
                    crate::exit(2)
                }
            };
            let out = val("--out")
                .or_else(|| val("-o"))
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::PathBuf::from("shot.png"));
            let (w, h) = match val("--size") {
                Some(s) => {
                    let (w, h) = arg_size("--size", s);
                    (w.unwrap_or(1920) as f32, h.unwrap_or(1200) as f32)
                }
                None => (1920.0, 1200.0),
            };
            let budget = val("--shot-timeout")
                .map(|s| arg_parse::<u64>("--shot-timeout", s, "seconds"))
                .unwrap_or(180);
            let mut s = super::shot::Shot::new(loc, out, (w, h), budget);
            s.svg = val("--svg").map(std::path::PathBuf::from);
            s.image = val("--image").map(std::path::PathBuf::from);
            s.export_live = val("--export-live").map(std::path::PathBuf::from);
            s.then = val("--shot-then").map(|kv| match kv.split_once('=') {
                Some((k, v)) if !k.trim().is_empty() => (k.trim().to_string(), v.trim().to_string()),
                _ => {
                    eprintln!("fractadyne: --shot-then wants KEY=VALUE, a coloring key of a view (as in a .fdn file)");
                    crate::exit(2)
                }
            });
            Some(s)
        } else {
            None
        };
        let uitest = if args.iter().any(|a| a == "--uitest") {
            let out = val("--uitest").filter(|s| !s.starts_with('-')).map(std::path::PathBuf::from);
            Some(super::uitest::UiTest::new(out))
        } else {
            None
        };
        let soak = if args.iter().any(|a| a == "--soak") {
            let secs = val("--soak")
                .map(|s| arg_parse::<f64>("--soak", s, "seconds"))
                .unwrap_or(300.0);
            // `session` = soak the view the session opened at (a staged crash view, say) rather
            // than jumping to a depth: NaN is that sentinel.
            // `--soak-location FILE` = soak a view file's view (W9's rungs open the field crash view
            // this way on any machine); it and a depth cannot both say where.
            let location = val("--soak-location").map(|p| crate::harness::selftest::anchored(p));
            if location.is_some() && val("--soak-depth").is_some() {
                eprintln!("fractadyne: --soak-location and --soak-depth both set where to soak; give one");
                crate::exit(2);
            }
            let decades = match val("--soak-depth") {
                Some(s) if s == "session" => f64::NAN,
                Some(s) => arg_parse::<f64>("--soak-depth", s, "decades of magnification, or 'session'"),
                None if location.is_some() => f64::NAN,
                None => 30.0,
            };
            Some(super::soak::Soak::new(secs, decades, location))
        } else {
            None
        };
        // --recordtest [FRAMES]: the frame record's own gate. An unreadable FRAMES is fatal, never
        // a silent default (the `.parse().ok()` lesson).
        let recordtest = if args.iter().any(|a| a == "--recordtest") {
            let frames = val("--recordtest")
                .filter(|s| !s.starts_with('-'))
                .map(|s| arg_parse::<u64>("--recordtest", s, "frames"))
                .unwrap_or(super::recordtest::DEFAULT_FRAMES);
            let abort_after = val("--recordtest-abort-after")
                .map(|s| arg_parse::<u64>("--recordtest-abort-after", s, "frames"));
            Some(super::recordtest::RecordTest::new(frames, abort_after))
        } else {
            None
        };
        let autodive = if args.iter().any(|a| a == "--autodive") {
            let target = val("--autodive")
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v > 1.0)
                .unwrap_or(320.0);
            let secs = val("--autodive-timeout")
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(900.0);
            // Default 250_000 = the field crash manifest's explicit count. `--autodive-iter 0`
            // selects auto-iter instead, which is kept only so the two can be COMPARED: it is what
            // the first version forced, and it could not reach the regime.
            let iter = match val("--autodive-iter").and_then(|v| v.parse::<u32>().ok()) {
                Some(0) => None,
                Some(n) => Some(n),
                None => Some(250_000),
            };
            // Default 1 Home cycle: the zoom-home glide is the part that stresses the controller
            // (and the button that lost the device on 2026-08-18). `--autodive-home 0` dives only.
            let homes = val("--autodive-home")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(1)
                .min(20);
            Some(super::autodive::AutoDive::new(target, secs, iter, homes))
        } else {
            None
        };
        // --motiontest: the motion-presentation gate (design/mode2-chunking.md §11) — asserts a
        // partial chunk progression is never adopted as the frozen texture during motion, and that
        // complete refreshes keep streaming. Self-contained: it jumps its own deep view.
        let motiontest = if args.iter().any(|a| a == "--motiontest") {
            Some(super::motiontest::MotionTest::new())
        } else {
            None
        };
        // --zoomtest [OCTAVES]: on-screen update-latency harness for live zooms — holds a virtual
        // Space key through the production glide and records every presented frame's interval.
        let zoomtest = if args.iter().any(|a| a == "--zoomtest") {
            let num = |flag: &str, what: &str, default: f64| -> f64 {
                match val(flag).filter(|s| !s.starts_with('-')) {
                    None => default,
                    Some(s) => s.parse::<f64>().unwrap_or_else(|_| {
                        eprintln!("fractadyne: {flag}: expected {what}, got \"{s}\"");
                        crate::exit(2)
                    }),
                }
            };
            // None = not given: 40, or with a `session` start, the distance to the session's depth.
            let octaves = val("--zoomtest")
                .filter(|s| !s.starts_with('-'))
                .map(|_| num("--zoomtest", "a number of octaves", 40.0));
            let hold_s = num("--zoomtest-hold", "a number of seconds", 0.0);
            let rate = num("--zoomtest-rate", "a zoom rate (0.25..4)", 1.0) as f32;
            let location = match val("--zoomtest-location").map(String::as_str) {
                None => super::zoomtest::StartView::Corpus,
                Some("session") => super::zoomtest::StartView::Session,
                Some(p) => super::zoomtest::StartView::File(std::path::PathBuf::from(p)),
            };
            let start_log2 = val("--zoomtest-start-log2").map(|_| num("--zoomtest-start-log2", "a log2 magnification", 0.0));
            let taps = val("--zoomtest-taps").map(|s| {
                super::zoomtest::parse_taps(s).unwrap_or_else(|| {
                    eprintln!("fractadyne: --zoomtest-taps: expected N,OCTAVES,PAUSE_S (e.g. 30,0.25,1.0), got \"{s}\"");
                    crate::exit(2)
                })
            });
            let then_log2 = val("--zoomtest-then-log2").map(|_| num("--zoomtest-then-log2", "a log2 magnification", 0.0));
            // W8: `--zoomtest-gate [smooth|appetite]` holds the glide to a P-G matrix row's criteria.
            let gate = args.iter().any(|a| a == "--zoomtest-gate").then(|| {
                let v = val("--zoomtest-gate").filter(|s| !s.starts_with('-')).map(String::as_str);
                super::zoomtest::parse_zoom_gate(v).unwrap_or_else(|| {
                    eprintln!("fractadyne: --zoomtest-gate: expected smooth or appetite, got \"{}\"", v.unwrap_or(""));
                    crate::exit(2)
                })
            });
            // `--zoomtest-home [REST_S]`: after the zoom, rest and click Home (default rest 2 s);
            // `--zoomtest-quiet S`: the start view's rest before the zoom.
            let home = args
                .iter()
                .any(|a| a == "--zoomtest-home")
                .then(|| num("--zoomtest-home", "a number of seconds", 2.0));
            let quiet_s = val("--zoomtest-quiet").map(|_| num("--zoomtest-quiet", "a number of seconds", 2.0));
            // `--zoomtest-click FACTOR[,X,Y]`: one click-to-zoom instead of a glide.
            let click = val("--zoomtest-click").map(|s| {
                super::zoomtest::parse_click(s).unwrap_or_else(|| {
                    eprintln!("fractadyne: --zoomtest-click: expected FACTOR or FACTOR,X,Y (e.g. 100,0.3569,0.0834), got \"{s}\"");
                    crate::exit(2)
                })
            });
            Some(
                super::zoomtest::ZoomTest::new(octaves, rate, location, start_log2, taps, hold_s)
                    .with_then(then_log2)
                    .with_gate(gate)
                    .with_home(home, quiet_s)
                    .with_snap(args.iter().any(|a| a == "--zoomtest-snap"))
                    .with_click(click),
            )
        } else {
            None
        };
        let juliadive = if args.iter().any(|a| a == "--juliadive") {
            let out =
                val("--juliadive").filter(|s| !s.starts_with('-')).map(std::path::PathBuf::from);
            // An unreadable value is said, not taken for an absent one (the silent-default trap).
            let num = |k: &str| {
                let v = val(k)?;
                let n = v.parse::<f64>().ok();
                if n.is_none() {
                    eprintln!("--juliadive: {k} {v:?} is not a number; using the default");
                }
                n
            };
            Some(super::uitest::JuliaDive::new(out).with_opts(
                args.iter().any(|a| a == "--juliadive-keep"),
                num("--juliadive-to-l2"),
                num("--juliadive-rate"),
                num("--juliadive-settle-s"),
            ))
        } else {
            None
        };
        let dualsettle = if args.iter().any(|a| a == "--dualsettle") {
            let out =
                val("--dualsettle").filter(|s| !s.starts_with('-')).map(std::path::PathBuf::from);
            Some(super::uitest::DualSettle::new(out))
        } else {
            None
        };
        let chunk_sweep = super::chunksweep::ChunkSweep::from_args(args);
        let deviceloss_repro = super::deviceloss_repro::DeviceLossRepro::from_args(args);
        Windowed { shot, uitest, soak, recordtest, autodive, motiontest, zoomtest, juliadive, dualsettle, chunk_sweep, deviceloss_repro }
    }
}
