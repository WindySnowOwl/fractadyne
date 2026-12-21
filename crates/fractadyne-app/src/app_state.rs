//! The state `FractadyneApp` stores: the app struct and its field types, grouped by domain.

use super::*;

/// Cache key for the interactive orbit (recompute only when these change).
#[derive(Clone, PartialEq)]
pub(crate) struct OrbitKey {
    pub(crate) px: f64,
    pub(crate) py: f64,
    pub(crate) cx: f64,
    pub(crate) cy: f64,
    pub(crate) upp: f64,
    /// The view's rotation: the cursor's pixel is another plane point on a turned view.
    pub(crate) rot: f64,
    pub(crate) julia: bool,
    pub(crate) formula: u32,
    /// The custom formula's key (0 for a built-in): every custom formula is `formula` 1000.
    pub(crate) custom: u64,
    pub(crate) jcx: f64,
    pub(crate) jcy: f64,
    /// The masses the orbit is bent by (`Masses::key`; 0 for none).
    pub(crate) masses: u64,
}

pub(crate) struct OrbitCacheEntry {
    pub(crate) key: OrbitKey,
    pub(crate) pts: Vec<(f64, f64)>,
    /// Each step's corners, where mirrors and lenses turned it (design/optics.md step 7; none without them,
    /// and none for a deep orbit, which the arbitrary-precision reference gives without them).
    pub(crate) corners: Vec<Vec<(f64, f64)>>,
}

/// Benchmark-configuration dialog state (transient).
pub(crate) struct BenchConfig {
    pub(crate) standard: bool,
    pub(crate) res: BenchRes,
    pub(crate) depth: BenchDepth,
    pub(crate) burnin: bool,
    pub(crate) passes: u32,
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
pub(crate) struct RefCache {
    pub(crate) ref_pt: Option<[fractadyne_core::BigFloat; 2]>,
    /// What the reference was built for (`RecomputeResult::custom`: a custom formula's values, else
    /// 0). With `VALUE_REFRESH` it outlives a change of the values set, so it has to say
    /// (`render::value_refresh`).
    pub(crate) ref_values: u64,
    pub(crate) orbit: std::sync::Arc<Vec<[f32; 4]>>,
    pub(crate) orbit_len: u32,
    /// A Julia view's critical orbit, built with `orbit` (`render::critical_orbit`); empty otherwise.
    pub(crate) crit: std::sync::Arc<Vec<[f32; 4]>>,
    /// With the masses' momentum, the velocity beside each of `orbit`'s samples (design/masses.md
    /// §17), built with it; empty otherwise.
    pub(crate) masses_v: std::sync::Arc<Vec<[f32; 4]>>,
    /// Bumped whenever `orbit` changes (tells the GPU to re-upload).
    pub(crate) orbit_id: u64,
    /// Precision / iteration count the cached orbit was computed at.
    pub(crate) orbit_prec: usize,
    pub(crate) orbit_iter: u32,
    /// True while the cached orbit is a TRUNCATED (coarse) reference from a progressive cold start —
    /// the render caps iterations to its length so it never rebases past it. Cleared when the full
    /// reference installs.
    pub(crate) partial: bool,
    /// Full-precision running state at the end of the cached orbit (`Z`, `Z_prev`, escaped flag), so a
    /// deeper rebuild at the SAME reference point can EXTEND this orbit instead of recomputing every
    /// step — the deep-dive reuse win (the bignum orbit build dominates a deep frame). `None` only
    /// on a cold start: every built orbit carries one, including those the on-disk cache restores.
    pub(crate) orbit_tail: Option<fractadyne_core::OrbitTail>,
    /// When the orbit was last recomputed (throttles refresh during interaction).
    pub(crate) last_recompute: Option<Instant>,
    /// Cached series-approximation skip + coefficients for this reference, and the
    /// `(orbit_id, eff_iter)` it was computed for (recompute only when that changes — the
    /// bignum coefficient iteration is as costly as the reference orbit itself).
    pub(crate) sa: fractadyne_core::SeriesSkip,
    /// The worst-case log₂ |δc| `sa` was validated for at its build (`render::sa_log2_max_dc`:
    /// the reference's offset from the build view's center plus its half-diagonal); `NEG_INFINITY`
    /// without a series. A view that asks more of it is refused it (`render::series_fits`).
    pub(crate) sa_log2_dc: f64,
    /// Whether `sa` keeps to the orbit's shape's cap at `sa_log2_dc` (`fractadyne_core::shape_series_holds`,
    /// coloring plan F3): a frame that accumulates the shape takes the series only then.
    pub(crate) sa_shape_ok: bool,
    pub(crate) sa_key: (u64, u32),
    /// THE RENORMALIZED STEP for this orbit (set with it at install; `None` = off).
    pub(crate) rn: Option<fractadyne_core::RenormStep>,
    /// Cached BLA tree (GPU-packed) for this reference, the `orbit_id` it was built for, and the
    /// `log2` of the worst-case `|δc|` (`dc_max`) it was built with. Rebuilt only when the orbit
    /// changes or the view zooms out enough that a larger `dc_max` is needed — so BLA doesn't pay a
    /// per-frame tree rebuild (panning within a reference reuses it). Empty = none/not built.
    pub(crate) bla: std::sync::Arc<Vec<[f32; 4]>>,
    pub(crate) bla_id: u64,
    pub(crate) bla_dc_max_log2: f64,
    /// Stripe-average frequency the cached BLA tree's `agg_stripe` lane was built with. Stripe's
    /// aggregate is frequency-specific, so the tree is rebuilt when the live frequency drifts from
    /// this (only while the stripe method is active). `NEG_INFINITY` = never built / unknown.
    pub(crate) bla_stripe_freq: f64,
    /// Stripe tail's α the cached tree's `agg_stripe` lane was built with (0 = the plain sum, see
    /// `fractadyne_core::merge_stripe`): rebuilt or patched when the tail or its length changes.
    pub(crate) bla_stripe_tail: f64,
    /// The trap (shape and placement) the cached BLA tree's `agg_trap` lane was built with. The
    /// trap aggregate is the trap's own, so the tree is patched when the live trap changes (only
    /// while the trap is accumulated). `None` = never built / unknown.
    pub(crate) bla_trap: Option<Trap>,
    /// View (center + log2 magnification) the last PERTURBATION frame was rendered at (or the pin or
    /// worker frame adopted since). A freeze uses this to zoom-reproject the frozen frame —
    /// scaling/panning it to follow the dive until a fresh reference lands (see `build_params`) —
    /// unless a direct frame has drawn the texture since ([`Self::drawn_view`]). `None` until the
    /// first real render.
    pub(crate) frozen_center: Option<[fractadyne_core::BigFloat; 2]>,
    pub(crate) frozen_l2: f64,
    /// …and its rotation (design/view-rotation.md): a held frame at another angle than the view is
    /// shown turned by the difference (`frame_plan::hold_turn`).
    pub(crate) frozen_rot: f64,
    /// The view a DIRECT frame last drew the texture at, until a perturbation frame, a pin or a
    /// worker frame is latched over it. Apart from `frozen_*`, which also paces the reuse hold, the
    /// pins and the refresh clock, so a direct frame moves none of it; without this a held picture
    /// was placed by the last DEEP frame's view whatever had been drawn since (2026-11-29).
    pub(crate) direct_view: Option<DrawnView>,
    /// The values of a custom formula the last picture drawn is of (`CustomShader::picture`; 0: no
    /// custom formula), taken wherever its view is, a direct frame's too. `None`: not known. There
    /// is none yet, or it is the second graphics card's. Only recorded (`render::value_refresh`).
    pub(crate) shown_values: Option<u64>,
    /// When the frozen frame was rendered — ages the reuse-hold so a SLOW dive still refreshes
    /// real detail on a time floor (`REFRESH_MAX_SECS`), not just every `REFRESH_OCTAVES` of zoom.
    pub(crate) frozen_at: Option<Instant>,
    /// log2(units-per-pixel) of THIS DEVICE's last refresh — the resize-invariant ZOOM signal the
    /// time floor gates on (`log2mag` follows the window height, so a resize drifts it without any
    /// zoom; re-iterating an un-zoomed held frame on every resize tick caused the "squashed
    /// resize" judder). Part of the local refresh clock below: a worker frame leaves it.
    pub(crate) frozen_upp_l2: f64,
    /// The CAPTURE frame of the frame on screen (`frame_idx` of the params it was rendered from):
    /// a real frame's own, a pin's start, a worker frame's ticket (`motion_worker`).
    pub(crate) frozen_frame: u64,
    /// log2 of the frame on screen's texels across the panel's width (resolution × ss over the
    /// panel), and whether it came from the second GPU: with `frozen_l2`, what `frame_quality`
    /// compares a worker frame or a pin against (`motion_worker`).
    pub(crate) frozen_res: f64,
    pub(crate) frozen_by_worker: bool,
    /// THIS DEVICE's last refresh, view and time: the reuse hold's refresh clock. The same as
    /// `frozen_l2`/`frozen_at` except that a worker frame does not move it, so the window's own
    /// refreshes keep their cadence while the worker's interleave (`motion_worker`).
    pub(crate) local_l2: f64,
    pub(crate) local_at: Option<Instant>,
    /// Octaves the view has zoomed IN past the cached BLA's validity (recomputed each frame in
    /// `build_params`; 0 when not in the deep floatexp regime). This is the "reference pipeline is
    /// behind the dive" signal — script playback reads it to DILATE the tour clock (slow the dive)
    /// instead of zooming into an ever-staler reprojection (the deep-dive monocolor blur).
    pub(crate) last_depth_lag: f64,
    /// The reference is truncated (`partial`) below the iterations this view asks for, and only a
    /// SETTLED view may grow it (`render::live_orbit_cap`), or a dive holding still for it
    /// (`render::holding_for_reference`): pixels are clamped short of their escape, so a frame can
    /// read all-interior over real detail. Recomputed each frame beside `last_depth_lag`; the
    /// autopilot reads it before calling a blank view a dead end.
    pub(crate) growth_deferred: bool,
}

/// Where a picture was drawn: its center, its magnification (log2) and its angle.
#[derive(Clone, PartialEq)]
pub(crate) struct DrawnView {
    pub(crate) center: [fractadyne_core::BigFloat; 2],
    pub(crate) l2: f64,
    pub(crate) rot: f64,
}

impl RefCache {
    /// The view the last picture was drawn at, whichever arithmetic drew it: what every held
    /// picture is placed by (`FractadyneApp::place_held`). `None` before the first.
    pub(crate) fn drawn_view(&self) -> Option<DrawnView> {
        self.direct_view.clone().or_else(|| {
            let center = self.frozen_center.clone()?;
            Some(DrawnView { center, l2: self.frozen_l2, rot: self.frozen_rot })
        })
    }

    /// Has anything been drawn ([`Self::drawn_view`])?
    pub(crate) fn has_drawn(&self) -> bool {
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

/// Gallery-browser dialog state (transient): open flag, scanned folder, and its entries.
#[derive(Default)]
pub(crate) struct GalleryState {
    pub(crate) open: bool,
    pub(crate) dir: std::path::PathBuf,
    pub(crate) entries: Vec<GalleryEntry>,
}

/// Export-dialog state: the dialog's options, the in-flight background export, and the persisted
/// target folder. Grouped from the former flat `export_*` fields (Phase 2a).
pub(crate) struct ExportState {
    pub(crate) open: bool,
    pub(crate) width: u32,
    pub(crate) ss: u32,
    pub(crate) format: ExportFormat,
    /// A JPG's quality, 1 to 100 (persisted; `--jpeg-quality`).
    pub(crate) jpeg_quality: u8,
    /// An AVIF's quality, 1 to 100 (persisted; `--avif-quality`).
    pub(crate) avif_quality: u8,
    /// A GIF's palette size, 2 to 256, and its dither (persisted; `--gif-colors`, `--gif-no-dither`).
    pub(crate) gif_colors: u16,
    pub(crate) gif_dither: bool,
    pub(crate) dual_mode: DualExport,
    /// Aspect ratio: "window" (match the live view) or a fixed key ("16:9", "1:1", …).
    pub(crate) aspect: String,
    /// The size dropdown is on "Custom…", so the width/aspect fields are shown for direct editing.
    /// Sticky rather than derived: a custom size that happens to equal a preset would otherwise
    /// snap the dialog back to preset mode mid-edit and hide the field being typed into.
    pub(crate) custom_size: bool,
    pub(crate) notes: String,
    pub(crate) status: Option<String>,
    /// In-flight background export; receives the final status message when done.
    /// A background export's outcome: the notice to show, as `Ok` when the file was written.
    pub(crate) task: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// Deep single-view export whose reference orbit is building off-thread (before the render).
    pub(crate) prep: Option<crate::export::ExportPrep>,
    /// An export waiting to render on the UI thread (OpenGL, `run_export_work`).
    pub(crate) on_ui_thread: Option<crate::export::OnUiThread>,
    /// Progress in permille (0–1000) and a cooperative cancel flag.
    pub(crate) progress: std::sync::Arc<std::sync::atomic::AtomicU32>,
    pub(crate) cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Last directory an export was saved to (persisted; defaults the Save dialog).
    pub(crate) last_dir: Option<std::path::PathBuf>,
    /// When the in-flight export began (deep exports: at the reference build). Drives the live
    /// "elapsed" readout and the final total-time report.
    pub(crate) started: Option<std::time::Instant>,
    /// Open the finished image in the system viewer once the export succeeds (persisted).
    pub(crate) open_after: bool,
    /// Render on every graphics card of this machine (persisted; off by default): the export's
    /// thread opens the other cards and splits the image by tile (`render_export_multi`).
    pub(crate) all_gpus: bool,
    /// Where the in-flight export is being written. ⭐Captured at START, not parsed back out
    /// of the status message — the message is prose for a human and its shape is free to
    /// change; the path is the fact.
    pub(crate) dest: Option<std::path::PathBuf>,
    /// A finished file waiting to be handed to the system viewer. ⚠The completion hook runs
    /// where there is no `egui::Context`, and `open_url` needs one, so the request parks here
    /// and the export window spends it on the next frame.
    pub(crate) pending_open: Option<std::path::PathBuf>,
}

/// Relief-lighting + distance-estimate-glow effect settings (mostly persisted; `de_phase` is
/// runtime animation state). Grouped from the former flat `light_*` / `de_*` fields (Phase 2a).
pub(crate) struct EffectsConfig {
    /// Distance-estimate relief lighting (slope shading from the derivative).
    pub(crate) light: bool,
    pub(crate) light_angle: f32,  // degrees, counterclockwise from the right (radians only for the GPU)
    pub(crate) light_height: f32, // relief strength (smaller = sharper)
    pub(crate) light_anim: bool,  // rotate the light direction over time
    /// The relief's surface and highlight (coloring plan C5): the slope from the distance, 45
    /// degrees `light_steep_px` output pixels from the set; the highlight's strength, shininess and
    /// color (drawn only with the slope from the distance).
    pub(crate) light_steep: bool,
    pub(crate) light_steep_px: f32,
    pub(crate) light_highlight: f32,
    pub(crate) light_shininess: f32,
    pub(crate) light_highlight_color: [f32; 3],
    /// Distance-estimate glow (contour bands near the boundary), + animation.
    pub(crate) de: bool,
    pub(crate) de_strength: f32,
    pub(crate) de_width: f32,
    pub(crate) de_anim: bool,
    pub(crate) de_phase: f32, // runtime (animated)
    /// Edge shading (coloring plan C3): on; toward the inside's color instead of `edge_color`;
    /// its width in output pixels, strength and curve.
    pub(crate) edge: bool,
    pub(crate) edge_inside: bool,
    pub(crate) edge_width: f32,
    pub(crate) edge_strength: f32,
    pub(crate) edge_curve: fractadyne_core::coloring::EdgeCurve,
    pub(crate) edge_color: [f32; 3],
    /// Equipotential lines (coloring plan C10): on; their spacing and width in output pixels, their
    /// strength and color.
    pub(crate) grid: bool,
    pub(crate) grid_spacing: f32,
    pub(crate) grid_width: f32,
    pub(crate) grid_strength: f32,
    pub(crate) grid_color: [f32; 3],
}

impl EffectsConfig {
    /// The edge shading the color pass draws (coloring plan C3).
    pub(crate) fn edge_shade(&self) -> fractadyne_gpu::EdgeShade {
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
    pub(crate) fn grid_lines(&self, rays: bool) -> fractadyne_gpu::GridLines {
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
    pub(crate) fn relief_light(&self) -> fractadyne_gpu::ReliefLight {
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
pub(crate) struct AutopilotState {
    /// Continuously diving toward the detail-richest region.
    pub(crate) active: bool,
    /// Screen-fraction point (0..1) the dive is zooming about; eases onto `goal`. Carried through
    /// every zoom and pan like `goal`, so it stays on its content.
    pub(crate) aim: (f64, f64),
    /// Intermediate point between `goal` and `aim` (two cascaded eases keep the camera's velocity
    /// continuous through a retarget — see `autopilot::glide_step`). Carried like `aim`.
    pub(crate) lead: (f64, f64),
    /// The boundary point being dived toward (screen fraction), carried through every zoom and
    /// pan so it stays on its CONTENT between evaluations; `None` until the first evaluation.
    pub(crate) goal: Option<(f64, f64)>,
    /// Current zoom speed (nepers/s), eased toward the rate the dive wants.
    pub(crate) speed: f64,
    /// App-time of the last retarget to a different region (starts the cooldown).
    pub(crate) retarget_t: f64,
    /// App-time of the last target re-evaluation.
    pub(crate) eval_t: f64,
    /// True during the deep *stepped* dive (past the smooth regime) — see autopilot.rs / render.rs.
    pub(crate) stepping: bool,
    /// The steering cadence and pace in force this frame, recorded because the COST loop sets them
    /// (design/live-render-robustness.md U53): seconds between target re-evaluations (stretched by
    /// slow frames, `autopilot::steering_eval_interval`) and the Quality priority's zoom-speed cap,
    /// nepers/s (`INFINITY` = uncapped: Speed, or nothing measured yet). `cadence_stretched` makes
    /// the stretch a log line once per episode instead of a silent change.
    pub(crate) eval_interval: f64,
    pub(crate) speed_cap: f64,
    pub(crate) cadence_stretched: bool,
    /// Dive limit as log2(magnification); persisted.
    pub(crate) dive_log2: f64,
    /// Speed or Quality first (see `autopilot::AutopilotPriority`); persisted.
    pub(crate) priority: crate::autopilot::AutopilotPriority,
    /// Detail or the nearest Misiurewicz point (see `autopilot::AutopilotTarget`); persisted.
    pub(crate) target: crate::autopilot::AutopilotTarget,
    /// The Misiurewicz point this dive is locked onto (Misiurewicz target, once solved).
    pub(crate) misi: Option<crate::autopilot::MisiTarget>,
    /// The view's rotation and depth (log2 magnification) when the dive locked onto `misi`: its
    /// counter-rotation turns from there (`autopilot::misi_counter_turn`, design/view-rotation.md R4b).
    pub(crate) misi_turn_anchor: Option<(f64, f64)>,
    /// The off-thread search for it, while it runs; the dive holds still meanwhile.
    pub(crate) misi_solve: Option<crate::autopilot::MisiSolve>,
    /// App-time a hold for the reference began (`autopilot::RefWait`): the view read empty while
    /// its reference was clamped (`RefCache::growth_deferred`), so the dive holds still while the
    /// reference grows, instead of calling it a dead end. `None` = diving.
    pub(crate) ref_wait: Option<f64>,
    /// App-time a STEPPED dive began waiting for a frame at its depth (`autopilot::step_stalled`),
    /// and whether that wait has been logged as a stall. `None` = not waiting.
    pub(crate) step_wait: Option<f64>,
    pub(crate) step_wait_logged: bool,
}

/// Transient pointer / zoom / pan interaction state (not persisted): the in-progress zoom-box and
/// box-zoom gestures, pan reprojection, eased continuous-zoom, cursor tracking, and the per-view
/// settle-quality timers.
#[derive(Default)]
pub(crate) struct PointerState {
    /// In-progress Shift+drag zoom box (rubber-band → zoom to fill); `None` when not dragging.
    pub(crate) zoom_box: Option<ZoomBox>,
    /// Box-zoom (right-drag) start position in screen points; `None` when idle.
    pub(crate) box_start: Option<egui::Pos2>,
    /// Pan reprojection: accumulated device-pixel drag offset since the current pan began, and
    /// which view (0 = main/left, 1 = julia) is being panned. While a pan is pending the frozen
    /// iteration texture is translated by `pan_px` instead of re-rendered; cleared on settle.
    pub(crate) pan_px: egui::Vec2,
    pub(crate) pan_view: Option<u32>,
    /// Eased continuous-zoom velocity (log-rate per second; + = in, - = out, 0 = idle).
    pub(crate) zoom_vel: f64,
    /// Last cursor position over the canvas, for cursor-anchored continuous zoom.
    pub(crate) last_cursor: Option<egui::Pos2>,
    /// Complex coordinate under the cursor (for the status bar); `None` when off-canvas.
    pub(crate) pointer_complex: Option<(f64, f64)>,
    /// App-time of the last interaction, **per view** (`[0]` = main/Mandelbrot, `[1]` = Julia); each
    /// view stays at the coarse "moving" quality until `SETTLE_DELAY` after its own last change. Kept
    /// per-view so the dual view's Julia `c` cursor-drag doesn't force the Mandelbrot panel to
    /// re-render at low resolution.
    pub(crate) settle_t: [f64; 2],
    /// Progressive-AA settle stage, per view. On settle the anti-aliasing ramps 1×→2×→4×→… up to the
    /// chosen level over consecutive frames (each schedules the next); reset to 0 while interacting.
    pub(crate) settle_frame: [u32; 2],
    /// Per-view cold-start spinner debounce (see `draw_recompute_spinner`). `spin_since` = app-time
    /// the current contiguous placeholder-build streak began; `spin_last` = the last frame that view
    /// had such a build in flight (a >50 ms gap re-arms the streak). Together they impose a show-delay
    /// so a build too quick to notice never flashes the spinner. Not persisted; `[0.0; 2]` = idle.
    pub(crate) spin_since: [f64; 2],
    pub(crate) spin_last: [f64; 2],
    /// The mouse wheel's recent rate in notches a second, signed by direction (`wheel_rate_step`),
    /// and the app-time it was last advanced: the wheel zooms further per notch the faster it turns
    /// (`wheel_gain`).
    pub(crate) wheel_rate: f64,
    pub(crate) wheel_t: f64,
    /// A mass whose marker is being dragged (design/masses.md §4 point 2; `ui::masses_panel`,
    /// `mass_marker_drag`).
    pub(crate) mass_drag: Option<ui::masses_panel::MassDrag>,
    /// A mirror or lens being dragged (design/optics.md step 6; `ui::optics_panel`,
    /// `element_marker_drag`).
    pub(crate) element_drag: Option<ui::optics_panel::ElementDrag>,
}

/// How the fractal is *computed* (not colored): iteration budget + auto-scale, the perturbation
/// accelerators, continuous-zoom speed, the live work-budget, and anti-aliasing. All persisted —
/// round-trips 1:1 through `SessionState`. Grouped from the former flat compute fields (Phase 2a).
pub(crate) struct RenderConfig {
    /// Iteration budget ceiling.
    pub(crate) max_iter: u32,
    /// Auto-scale iteration count with zoom depth (else use `max_iter` as-is).
    pub(crate) auto_iter: bool,
    /// Series approximation (iteration-skipping) for deep Mandelbrot renders. Default on.
    pub(crate) series_approx: bool,
    /// Multi-reference glitch correction for exports (multi-pass, glitch-free). Default off.
    pub(crate) glitch_correct: bool,
    /// BLA (bilinear approximation): skips iterations throughout the orbit for deep floatexp
    /// Mandelbrot renders. Off by default while it's validated; enable to accelerate.
    pub(crate) use_bla: bool,
    /// Continuous-zoom speed multiplier (1.0 = default `ZOOM_RATE`).
    pub(crate) zoom_rate: f32,
    /// Snap zooming in (wheel and Space) toward a nearby feature (`zoom_snap`). Default on.
    pub(crate) snap_zoom: bool,
    /// Magnification applied per click-to-zoom click (the `click_zoom` tool). 2–100×.
    pub(crate) click_zoom_factor: f32,
    /// Live-render work-budget multiplier (× `WORK_BUDGET`); persisted. Higher = crisper live deep
    /// zoom (fuller resolution) at lower FPS / less GPU-watchdog margin. Exports are unaffected.
    pub(crate) work_budget_scale: f64,
    /// Floor on the adaptive motion resolution (0.30–1.0): the lowest fraction of native resolution
    /// a moving/frozen deep-zoom frame may shrink to. Higher caps blockiness during a continuous
    /// zoom (sharper) at the cost of frame rate. Default 0.30 (matches the old fixed floor).
    pub(crate) min_motion_res: f32,
    /// Prefer detail over motion smoothness while zooming: motion frames REPROJECT the last fully
    /// detailed frame (geometrically tracked — the existing freeze path) instead of re-iterating
    /// at reduced quality; the view re-renders in full when motion pauses. KF-style stepping.
    /// Default off (today's coarse-but-live motion). Stage A of the "prefer detail" mode: the
    /// settle composite is still visible as it lands; present-gating (back-buffer swap) is the
    /// follow-up stage.
    pub(crate) prefer_detail: bool,
    /// Settings ▸ Rendering ▸ Second graphics card: the `--list-adapters` number of another card
    /// that renders some of the settle's supersampling samples (`gpu_worker`), or empty for off (the
    /// default).
    /// Applied by `drive_worker_setting`; `--worker-gpu` overrides it.
    pub(crate) worker_gpu: String,
    /// Draw the elapsed-time overlay over the view (View ▸ Show timestamp, or `--show-timestamp`).
    ///
    /// ⭐It reads the SAME clock the log stamps every line with (`diag::elapsed_s`), which is the
    /// whole point: a phone video or screen capture of a live problem can be lined up against the
    /// log to the frame. Asked for by the user 2026-09-20 while chasing a pan that only shows
    /// itself in motion — "add an option to display a large timestamp on screen and use that when
    /// doing live testing to help isolate issues". Off by default.
    pub(crate) show_timestamp: bool,
    /// Outline the region the auto-zoom is heading into while it runs (View ▸ Show auto-zoom
    /// target, or `--show-zoom-target`): the box that fills the screen after a few more
    /// magnifications, joined corner to corner with the screen, and a ring on the steering goal.
    /// Asked for 2026-09-20 once the dive's motion at extreme depth had become hard to read. Off
    /// by default.
    pub(crate) show_zoom_target: bool,
    /// Supersampling / anti-alias factor (1 = off, 2 = 2×2, 3 = 3×3).
    pub(crate) aa: u32,
    /// Play a sound when a render/export finishes (FRACTINT played a distinct tone; user
    /// request 2026-08-16). Fires on GUI export completion, tour-render completion, and CLI
    /// `--render` — never in harnesses, which don't reach those sites (and the uitest walk is
    /// explicitly excluded where it could).
    pub(crate) finish_sound: bool,
}

/// A rotation drag in progress. See [`ColoringConfig::rot_drag`].
#[derive(Clone)]
pub(crate) struct RotDrag {
    /// Where the pointer was last frame, as a gradient position in `0..1`.
    pub(crate) prev: f32,
    /// Total turn since the press, **unwrapped** — so a drag can go round the ring more than once,
    /// and past the seam in either direction, without the rotation snapping back half a turn.
    pub(crate) accum: f32,
    /// The gradient as it was when the drag began. `accum` is applied to THIS every frame, never to
    /// last frame's result: rotating splits the segment left straddling the seam, so accumulating
    /// would split once per frame.
    pub(crate) base: Vec<fractadyne_state::PaletteSegment>,
}

/// Time-varying visual overlays advanced per-frame: the orbit racing-dot (enable / normalize /
/// speed + live phase & hue), `show_orbits` and the tour-scripted `tour_orbit` that feed the same
/// overlay, and palette cycling (mode / speed / ping-pong dir) + the `RandomPalette` morphing
/// generator. Distinct from the static [`ColoringConfig`]. (Phase 2a.)
pub(crate) struct AnimationState {
    /// Draw the iteration orbit of the point under the cursor.
    pub(crate) show_orbits: bool,
    /// A tour-scripted orbit point (complex) to draw when there's no cursor (during playback);
    /// `None` = use the cursor. Set each frame by `advance_playback` (transient).
    pub(crate) tour_orbit: Option<(f64, f64)>,
    /// How the tour draws that orbit, and how many beside it (transient, as the point).
    pub(crate) tour_orbit_look: orbit_marks::OrbitLook,
    /// Fit the orbit into a fixed inset (good view at any zoom) instead of overlaying it on the
    /// fractal through the viewport.
    pub(crate) orbit_normalize: bool,
    /// Animate a dot racing out along the orbit, with a cycling color.
    pub(crate) orbit_anim: bool,
    /// Racing-dot speed (iterates per second along the path).
    pub(crate) orbit_anim_speed: f32,
    /// Position along the orbit path (segment units) and the dot's hue (0..1) — transient.
    pub(crate) orbit_phase: f32,
    pub(crate) orbit_hue: f32,
    /// Palette animation mode + speed (offset cycles/sec), and the ping-pong direction.
    pub(crate) palette_anim: PaletteAnim,
    pub(crate) palette_anim_speed: f32,
    pub(crate) anim_dir: f32,
    /// The other animations' own speeds, cycles per second (stage B5): the relief light's turns
    /// (Rotate light), the distance glow's bands (Animate glow), a trap's phase (Animate the phase).
    /// Until B5 all three ran at `palette_anim_speed`.
    pub(crate) light_spin_speed: f32,
    pub(crate) glow_flow_speed: f32,
    pub(crate) trap_phase_speed: f32,
    /// State for the randomized morphing-gradient palette mode (transient, seeded generator).
    pub(crate) random_palette: RandomPalette,
    /// The trap phase animation's last step: the finished pictures it stepped from (each view's
    /// `Perf::grid_done` then) and when (egui seconds; NaN after Resume: from the next frame). See
    /// `trap_phase_step`.
    pub(crate) phase_stepped: [Option<render::GridKey>; 2],
    pub(crate) phase_step_at: f64,
    /// Pause all (stage B10, `animating`): the animations it holds. Not saved.
    pub(crate) held: animating::Held,
    /// The status bar's Animating list while it is open: what it shows (the ones on, and any it
    /// switched off since it opened, so they can be switched on again there), and the palette
    /// animation's kind when the list turned it off.
    pub(crate) listed: Vec<animating::Animation>,
    pub(crate) listed_palette: Option<PaletteAnim>,
}

/// Scattered window/panel open-flags plus two small chrome selections — pure UI-visibility state the
/// egui layer reads. Only `right_panel_open` & `minimap` persist; the rest are transient. (Phase 2a.)
/// (`palette_editor_open` stays in [`ColoringConfig`]; the minimap *cache* — `minimap_tex` /
/// `minimap_key` — stays flat; only the minimap enable *toggle* joins here.)
#[derive(Default)]
pub(crate) struct DialogState {
    /// Benchmark *results* window open.
    pub(crate) bench_open: bool,
    /// Benchmark *config* dialog (mode / resolution / burn-in) open.
    pub(crate) bench_dialog_open: bool,
    /// Bookmarks browser open.
    pub(crate) bookmarks_open: bool,
    /// "Reset application state" confirmation dialog open.
    pub(crate) reset_confirm_open: bool,
    /// File ▸ Settings ▸ Reference cache… window open, and whether its inline "delete
    /// everything?" confirmation is showing.
    pub(crate) orbit_cache_open: bool,
    pub(crate) orbit_cache_confirm: bool,
    /// First-run welcome overlay open (shown once on a fresh install; re-openable from Help).
    pub(crate) welcome_open: bool,
    /// Post-crash "send a report?" prompt. Opened at startup when the previous session ended
    /// unclean and the user has not opted out.
    pub(crate) crash_prompt_open: bool,
    /// "Turn off the second graphics device?": the previous session ended unclean, or lost its card,
    /// with this second device open, and the setting still asks for one. Until it is answered no
    /// second device is opened (`drive_worker_setting`). Shown whether or not the crash-report
    /// prompt is silenced; never in front of a harness.
    pub(crate) second_device_prompt: Option<String>,
    /// W7 (§5.7): the iteration setting the previous session ended with, set aside because it did not
    /// end cleanly — the notice that says so and offers it back (`session_outcome::Quarantine`).
    pub(crate) iteration_quarantine: Option<session_outcome::Quarantine>,
    /// A view whose checksum did not match, held UNAPPLIED while the user is asked whether to
    /// load it anyway. ⭐Parked rather than loaded-then-undone: a half-applied view would have
    /// already moved them, and "undo" is not a thing a jump has.
    pub(crate) pending_view: Option<PendingView>,
    /// A `.txt` location the app could not place, held while the user is asked which program
    /// wrote it (File ▸ Open view or location).
    pub(crate) pending_txt: Option<PendingTxt>,
    /// "Accelerated build" dialog open (Help menu).
    pub(crate) accelerated_open: bool,
    /// Open the toolbar's family dropdown on its next draw (the UI test's `fractal-dropdown`
    /// step: a combo box's popup id comes from its parent `Ui`, so it can only be opened there).
    pub(crate) open_fractal_dropdown: bool,
    /// Open the right panel's palette dropdown on its next draw (the UI test's `palette-dropdown`
    /// step), for the same reason.
    pub(crate) open_palette_dropdown: bool,
    /// Open the right panel's method list on its next draw (the UI test's `method-list` steps), for
    /// the same reason.
    pub(crate) open_method_list: bool,
    /// Show this method's tooltip in the open method list without a pointer on it (the UI test's
    /// `method-tooltip` step: the walk never moves the pointer). Cleared when the list closes.
    pub(crate) uitest_method_tooltip: Option<ColorMethod>,
    /// Show the grayed-out auto-zoom button's tooltip in "Both, linked" without a pointer on it
    /// (the UI test's `autopilot-dual-tooltip` step). Cleared by `uitest_close_all`.
    pub(crate) uitest_autopilot_tooltip: bool,
    /// Keyboard/help overlay window open.
    pub(crate) help_open: bool,
    /// Selected Help section index.
    pub(crate) help_section: usize,
    /// Hold the Help pane at the END of its section while the window stays open (the UI test's
    /// `help-acknowledgments` step: the newest credits are below the fold). Held rather than
    /// taken once: the window sizes itself over its first frames, so a single request would
    /// scroll a pane that is about to change.
    pub(crate) help_scroll_to_end: bool,
    /// The first-press Snapshot choice (screen capture vs full render) is showing, and whether
    /// its "remember, don't ask again" box is ticked (on by default — the user asked for a
    /// choice that sticks).
    pub(crate) snapshot_choice_open: bool,
    pub(crate) snapshot_choice_remember: bool,
    /// Accelerated build "MPFR libraries not found" notice: `Some(body)` while shown, plus the
    /// "don't show this again" checkbox state. A dedicated dialog rather than the generic `notice`
    /// because it carries that checkbox.
    pub(crate) backend_notice: Option<String>,
    pub(crate) backend_notice_suppress: bool,
    /// Whether the right-hand control panel is shown (persisted).
    pub(crate) right_panel_open: bool,
    /// The Settings window (File ▸ Settings…, design/command-palette.md §4.1). Not saved.
    pub(crate) settings_open: bool,
    /// `--uitest` only: holds the panel's Effects section open (`Some(true)`, the `no-derivative`
    /// screen), and closes it once as the walk leaves (`Some(false)`): egui remembers a section's
    /// state, and the open section would stand in every later screenshot.
    pub(crate) uitest_effects_open: Option<bool>,
    /// `--uitest` only: scroll the panel to the Effects header while it is held open (the
    /// `edge-shade-panel` screen, whose rows are below the fold otherwise).
    pub(crate) uitest_effects_scroll: bool,
    /// `--uitest` only: hold the Masses section open and scroll the panel to its Motion rows (the
    /// `mass-motion-eight` screen, design/masses.md §18).
    pub(crate) uitest_masses_scroll: bool,
    /// `--uitest` only: scroll the panel to the Inside trap row (the `inside-own-trap` screen).
    pub(crate) uitest_inside_trap_scroll: bool,
    /// `--uitest` only: scroll the panel to the rotation dial in Navigate (the `turned-dial*`
    /// screens: earlier steps leave the panel scrolled down past it).
    pub(crate) uitest_navigate_scroll: bool,
    /// The same for the Coloring section's Angle phase row (the `angle-note-click` and
    /// `angle-phase-drag` steps).
    pub(crate) uitest_angle_scroll: bool,
    /// The same for "Normalize deep colors" (the `normalize-boxes-*`, `tip-*` and `scale-click-*`
    /// steps).
    pub(crate) uitest_normalize_scroll: bool,
    /// Minimap overview enabled (persisted).
    pub(crate) minimap: bool,
    /// "Script to current view" export dialog open, plus its inputs (a notation caption and the
    /// dive duration in seconds — defaulted from the zoom depth when the dialog opens).
    pub(crate) script_export_open: bool,
    pub(crate) script_export_note: String,
    pub(crate) script_export_secs: f64,
    /// A generic titled message dialog: `Some((title, body))` while shown. Used for one-off
    /// notices (e.g. a script that fails to load) that deserve a dialog rather than a fleeting
    /// toast, without borrowing an unrelated window's title.
    pub(crate) notice: Option<(String, String)>,
    /// The speed check's notice, where its re-check stops the window (OpenGL,
    /// `render::speed_probe::recheck`): what is happening, then the result.
    pub(crate) speed_notice: Option<render::speed_probe::SpeedNotice>,
    /// An export is about to render, or rendering, on the UI thread (OpenGL, `run_export_work`).
    pub(crate) export_notice: bool,
}

pub(crate) struct FractadyneApp {
    pub(crate) viewport: Viewport,
    /// Which fractal is being rendered (single-view mode).
    pub(crate) fractal: FractalKind,
    /// The custom formula `FractalKind::Custom` renders (design/custom-formulas.md). Kept while
    /// another family is shown, so switching back finds it; `fractal` is never `Custom` while this
    /// is `None`.
    pub(crate) custom: Option<std::sync::Arc<custom_formula::CustomFormula>>,
    /// The Life universe `FractalKind::Life` shows, its playback and tools (`life_view.rs`). Kept
    /// while another family is shown, so switching back finds it where it was.
    pub(crate) life: life_view::LifeState,
    /// The L-system `FractalKind::LSystem` shows, and how it is drawn (`lsystem_view.rs`). Kept
    /// while another family is shown.
    pub(crate) lsystem: lsystem_view::LSystemState,
    /// The "Custom formula" dialog's state (`ui/formula_dialog.rs`).
    pub(crate) formula_dialog: ui::formula_dialog::FormulaDialog,
    /// The formula library window's state (`ui/formula_library.rs`).
    pub(crate) formula_library: ui::formula_library::FormulaLibraryWindow,
    /// The saved custom formulas, from `formulas.toml` beside the bookmarks (`formula_library.rs`).
    pub(crate) saved_formulas: Vec<formula_library::SavedFormula>,
    /// Julia constant `c` (complex). In dual view it's driven by the Mandelbrot cursor.
    pub(crate) julia_c: (f64, f64),
    /// Single-view Julia mode: show the Julia set of the current formula for `julia_c`.
    pub(crate) julia_mode: bool,
    /// Click-to-zoom tool (single view): when on, a left-click dives in by
    /// `render_cfg.click_zoom_factor` recentered on the point, right-click backs out. Off by
    /// default; drag still pans and Shift/right-drag still box-zoom (see `click_zoom_at`).
    pub(crate) click_zoom: bool,
    /// Click-to-zoom: settle onto the nearest minibrot nucleus after the jump. The point of the
    /// tool is usually to land ON a feature, and a hand cannot aim well enough for that — a miss
    /// of d pixels leaves the target d × factor pixels off center once the scale shrinks, so at
    /// 50× even a perfect-looking click is a third of a panel out. Solving for the nucleus removes
    /// the aim from the problem entirely.
    pub(crate) click_zoom_snap: bool,
    /// The nucleus solve a snapping click started, if one is running. Off the UI thread because
    /// these are arbitrary-precision Newton solves whose cost grows with depth — see
    /// [`FeatureSolve`], which exists for the same reason and froze a window for minutes before it
    /// did. The view jumps immediately and corrects itself when the answer lands, rather than
    /// making the user wait to find out where they are going.
    pub(crate) snap_solve: Option<SnapSolve>,
    /// The pre-switch floatexp probe running on its own thread, if one is (`pre_switch_probe`).
    pub(crate) pre_switch_job: Option<render::PreSwitchJob>,
    /// The saved start-up speed reading in use, waiting for its background re-check or being
    /// re-checked (`render::speed_probe::recheck`).
    pub(crate) speed_recheck: Option<render::speed_probe::Recheck>,
    /// The start-up speed check's floatexp reading, for the export's tile sizing
    /// (`render::speed_probe::tell_export_card_costs`); `None` where the card was not checked.
    pub(crate) speed_probe_floatexp: Option<render::speed_probe::Finding>,
    /// Dual view: if `Some`, the Julia `c` is pinned to this Mandelbrot point (a marker
    /// is drawn there) instead of following the cursor. Click to pin, click it to release.
    pub(crate) julia_pin: Option<(f64, f64)>,
    /// Dual linked view: Mandelbrot (left) ↔ Julia (right).
    pub(crate) dual: bool,
    /// Dual-view split position (fraction of width) — the draggable separator between panels.
    pub(crate) dual_split: f32,
    /// Borderless fullscreen state (toolbar toggle).
    pub(crate) fullscreen: bool,
    /// `Ui::id` of the menu-bar row (captured each frame in `draw_menu_bar`) — the key egui stores
    /// the bar's open-menu state under. Lets `close_menu_bar` dismiss a still-open menu when the
    /// user starts navigating the fractal view (wheel-zoom doesn't count as a "click elsewhere",
    /// so egui would otherwise leave the dropdown hanging over the canvas).
    pub(crate) menu_bar_id: Option<egui::Id>,
    /// `Some(mode)` when a harness is driving this window: paints a LIVE TEST banner so it can't be
    /// mistaken for an interactive session left open (the 2026-09-09 confusion). `None` = interactive.
    pub(crate) test_banner: Option<String>,
    /// Viewport for the Julia panel in dual view.
    pub(crate) julia_viewport: Viewport,
    /// Pointer / zoom / pan interaction state (zoom box, pan reprojection, eased zoom, settle timers).
    pub(crate) pointer: PointerState,
    /// Snap zoom: the feature a zoom in is pulled toward, and the search for it (`zoom_snap`).
    pub(crate) zoom_snap: zoom_snap::ZoomSnap,
    /// Active smooth "zoom out to home" animation (Home button); `None` when idle.
    pub(crate) home_anim: Option<HomeAnim>,
    /// Auto-zoom autopilot state.
    pub(crate) autopilot: AutopilotState,
    /// Per-frame visual animation: orbit racing-dot, tour-scripted orbit point, palette cycling,
    /// and the randomized morphing-gradient generator.
    pub(crate) anim: AnimationState,
    /// What Color ▸ Turn extras back on puts back (stage B11, `extras`): kept while nothing has
    /// changed since Turn off extras. Not saved.
    pub(crate) extras_undo: Option<extras::ExtrasUndo>,
    /// Cache for the interactive orbit overlay (avoids recomputing the bignum orbit
    /// every frame when the cursor/view haven't moved).
    pub(crate) orbit_cache: std::cell::RefCell<Option<OrbitCacheEntry>>,
    /// The basins' cycle (coloring plan D4, `basin_for`) for the Julia constant and degree it was
    /// found for: found once, not every frame.
    pub(crate) basin_cache: std::cell::RefCell<Option<((u64, u64, u32), Option<fractadyne_gpu::Basin>)>>,
    /// The early stop's cycle point and radius (coloring plan D4 point 3, `cycle_stop_for`) for the
    /// Julia constant and degree they were found for: found once, not every frame.
    pub(crate) cycle_stop_cache: std::cell::RefCell<Option<CycleStopEntry>>,
    /// The masses that pull, push or swirl the orbits (design/masses.md): `None`, the fractal's own
    /// step. Set by the panel, the session, view files, tours and `--mass`. With a motion (§18) these
    /// are where the masses START: every frame iterates with them where the motion has them at its
    /// time ([`Self::masses_moved`]).
    pub(crate) masses: Option<fractadyne_core::masses::Masses>,
    /// The masses' motion's track and the masses at the time last asked (design/masses.md §18): built
    /// once a start, stepped on as the time moves ([`Self::masses_moved`]).
    pub(crate) mass_track: std::cell::RefCell<Option<MassTrackEntry>>,
    /// Whether the masses' motion is playing, and how fast (the Masses section's Motion row).
    pub(crate) mass_play: MassPlay,
    /// The mass or the mirror or lens whose rows the Masses section shows (stage B8, `mass_pick`);
    /// the rest show their header row alone. Not saved.
    pub(crate) masses_selected: Option<crate::ui::mass_pick::Pick>,
    /// The masses `--mass` gave, kept to put back after a harness loads its location file
    /// ([`Self::keep_cli_masses`]): a view file without masses has none (format 9), and the command
    /// line's ask wins.
    pub(crate) cli_masses: Option<fractadyne_core::masses::Masses>,
    /// Active scripted camera tour / benchmark (None when idle).
    pub(crate) playback: Option<Playback>,
    /// The viewer's own iteration budget + coloring, saved while a tour overrides them and
    /// restored when it ends (a script's settings are the script's, not the session's).
    pub(crate) playback_restore: Option<crate::scripting::PlaybackRestore>,
    /// The coloring table's settings as the tour began, `[render.coloring]` on them: what each tour
    /// frame's keyframe coloring starts from (`apply_sampled_settings`, format 6); `None` with no tour.
    pub(crate) tour_coloring_base: Option<fractadyne_state::ColoringSpec>,
    /// Path of the last tour script played (persisted): the toolbar ▶ button and the menu default
    /// to it, so replaying the same tour — the common case — is one click, not a file dialog.
    pub(crate) last_script: Option<std::path::PathBuf>,
    /// Last directory any open/save dialog landed in — the shared fallback so the next dialog
    /// opens where the user last browsed (persisted). Category memories (`export.last_dir`, the
    /// script's own parent) take precedence when set; this catches everything else.
    pub(crate) last_dir: Option<std::path::PathBuf>,
    /// "Render script…" dialog + the child process doing the work (see `TourRenderUi`).
    pub(crate) tour_render: TourRenderUi,
    /// Tools ▸ Render zoom video… (`ui::zoom_video`).
    pub(crate) zoom_video: crate::ui::zoom_video::ZoomVideoUi,
    /// Where the references used since the last tour frame came from (`render::note_ref_source`):
    /// 3 fresh (picked and built), 2 from the on-disk orbit cache, 1 reused (extended from one in
    /// memory), 0 none — the costliest wins. Atomic because the export path that builds a tour
    /// frame's reference holds only `&self`. For the `ref=` field of a `--farm-child` frame line.
    pub(crate) ref_source: std::sync::atomic::AtomicU8,
    /// File ▸ Render client…: this machine as a render-farm client (see `ui::farm_client`).
    pub(crate) farm_client: crate::ui::farm_client::FarmClientUi,
    /// Tools ▸ Render on farm…: the farm controller for a tour (see `ui::farm_controller`).
    pub(crate) farm_controller: crate::ui::farm_controller::FarmControllerUi,
    /// Help → Diagnostics…: run the user-safe tests from the UI (see `ui::diagnostics`).
    pub(crate) diagnostics: crate::ui::diagnostics::DiagnosticsUi,
    /// `--selftest` CLI mode: run/done plus the filter/list/bless flags (see [`harness::modes::SelftestCli`]).
    pub(crate) selftest: harness::modes::SelftestCli,
    /// `--profile` CLI mode: reps, regions file, output path (see [`harness::modes::ProfileCli`]).
    pub(crate) profile: harness::modes::ProfileCli,
    /// `--frametest` CLI mode: the dive shape knobs (see [`harness::modes::FrametestCli`]).
    pub(crate) frametest: harness::modes::FrametestCli,
    /// Benchmarks — the GUI standardized bench plus the `--benchmark` / `--benchmark-std` CLI
    /// drivers (see [`cli::BenchState`]).
    pub(crate) bench: cli::BenchState,
    /// Render-and-exit CLI modes: `--render`, `--render-tour`, `--play` (see [`cli::RenderCli`]).
    pub(crate) render_cli: cli::RenderCli,
    /// One-shot dev-harness modes (`--uitest`, `--livetest`, `--autodive`, `--soak`, …) — every
    /// flag/state pair that exists to drive the app from `update()`'s ladder rather than for a
    /// person (see [`harness::modes::HarnessModes`]).
    pub(crate) harness: harness::modes::HarnessModes,
    /// GPU backend ("Dx12"/"Vulkan"/"Gl") — names the shader-compiler stack for `--gputest`.
    pub(crate) gpu_backend: String,
    /// GPU adapter name (for benchmark reports).
    pub(crate) gpu_name: String,
    /// Host system facts (CPU / cores / cache / VRAM) for benchmark reports.
    pub(crate) sysinfo: SysInfo,
    /// An in-flight feature solve; `Some` means the Go-to dialog is showing its spinner.
    pub(crate) feature_solve: Option<FeatureSolve>,
    /// True only while `draw_central` builds the LIVE view's params: `build_params` may start a
    /// tiled settle only then. The other callers (profiling and benchmark harnesses) time
    /// single-dispatch renders, and a silently tiled frame would corrupt their numbers.
    pub(crate) allow_tiled_settle: bool,
    /// Per-render setup timings (reference / series-skip), recorded by
    /// `current_export_request_for` via a `Cell` and read by the profiler.
    pub(crate) prof: std::cell::Cell<harness::profile::ProfSetup>,
    /// Frame-rate cap (FPS); `None` = uncapped.
    pub(crate) fps_cap: Option<f64>,
    /// Export dialog + in-flight background export state.
    pub(crate) export: ExportState,
    /// Gallery browser state.
    pub(crate) gallery: GalleryState,
    /// The device + queue, refreshed every frame. ⭐Cloned `Arc`s (eframe holds them anyway),
    /// kept so code that runs outside the frame closure — opening a dialog, saving a view —
    /// can render without every one of those paths growing two parameters.
    pub(crate) gpu: Option<(eframe::wgpu::Device, eframe::wgpu::Queue)>,
    /// The window's render state (cloned `Arc`s, refreshed every frame), for work that must reach
    /// the renderer from outside the paint callback — compiling a custom formula's pipelines off
    /// the render thread (`fractadyne_gpu::compile_custom_async`).
    pub(crate) render_state: Option<eframe::egui_wgpu::RenderState>,
    /// The coloring hook revision (`HookState::rev`) the live renderer's hook pipeline was last
    /// prepared for (`poll_coloring_hook`).
    pub(crate) hook_prepared: u64,
    /// Start-up's shader compile while the window shows (`startup_shaders`): until it is done,
    /// `update` draws the start-up screen and nothing else.
    pub(crate) startup_gpu: startup_shaders::StartupGpu,
    /// Color ▸ Browse palettes… (`ui::palette_browser`).
    pub(crate) palette_browser: crate::ui::palette_browser::PaletteBrowser,
    /// The saved gradients' baked tables for the palette lists (`ui::menus::SavedLutCache`).
    pub(crate) palette_luts: crate::ui::menus::SavedLutCache,
    /// The status bar's center text, built again only when the center or its digits change.
    pub(crate) status_center: StatusCenterCache,
    /// The command palette: Ctrl+P (`ui::command_palette`, design/command-palette.md).
    pub(crate) cmd_palette: crate::ui::command_palette::CommandPalette,
    /// The control panel's sections, open or closed, kept in the session (design/command-palette.md
    /// §4.7).
    pub(crate) panel_sections: crate::ui::command_palette::PanelSections,
    /// Color ▸ Preview methods… (`ui::method_sheet`, coloring plan B7).
    pub(crate) method_sheet: crate::ui::method_sheet::MethodSheet,
    /// "Fit to view", beside the orbit trap's Tail only.
    pub(crate) trap_fit: crate::trap_fit::TrapFit,
    /// Color ▸ Custom coloring… (`ui::color_hook_dialog`, coloring plan B10).
    pub(crate) color_hook_dialog: crate::ui::color_hook_dialog::ColorHookDialog,
    /// The outline trap's Text…: an outline from text in a font (`trap_text`, coloring plan F4).
    pub(crate) trap_text_dialog: crate::trap_text::TrapTextDialog,
    /// A second graphics device for the live view (`--worker-gpu`, `design/multi-gpu-live.md`);
    /// `None` = one GPU, as always. Dropped (not fatal) when it is lost.
    pub(crate) gpu_worker: Option<gpu_worker::Worker>,
    /// The largest reference the second device may copy, bytes (`gpu_worker::reference_budget`),
    /// set when it opens.
    pub(crate) worker_ref_budget: u64,
    /// `--render … --gpus SPEC`: the cards a still export renders on beside the window's own
    /// (`gpu_worker::export_extra_cards`), opened at start (`fractadyne_gpu::render_export_multi`).
    pub(crate) export_extra: Vec<gpu_worker::Headless>,
    /// The second card's status line (Settings ▸ Rendering ▸ Second graphics card), and the setting
    /// value `gpu_worker` was started for (`None` before the first decision; see
    /// `drive_worker_setting`). `worker_pinned`: `--worker-gpu` chose it and the setting is not
    /// applied. `worker_start_rx`: a device being opened off the UI thread.
    pub(crate) worker_state: gpu_worker::WorkerState,
    pub(crate) worker_for: Option<String>,
    pub(crate) worker_pinned: bool,
    pub(crate) worker_start_rx: Option<std::sync::mpsc::Receiver<Result<gpu_worker::Worker, String>>>,
    /// The cards the setting can offer (number, name), from a `--list-adapters` child process
    /// started the first time the row is drawn; `None` until it answers.
    pub(crate) worker_cards: Option<Vec<(usize, String)>>,
    pub(crate) worker_cards_rx: Option<std::sync::mpsc::Receiver<Vec<(usize, String)>>>,
    /// Bookmarks (saved views), persisted to the config dir; + window/input state.
    pub(crate) bookmarks: Vec<Bookmark>,
    /// The user's saved gradients, loaded from `gradients.toml` beside the bookmarks.
    pub(crate) saved_gradients: Vec<SavedGradient>,
    pub(crate) bookmark_name: String,
    /// A just-added bookmark whose thumbnail still needs rendering (deferred to `update`,
    /// where the GPU is available and the current view still matches the bookmark).
    ///
    /// ⭐These three hold the bookmark's KEY ([`BookmarkKey`]), not its index (review finding 17):
    /// a delete, or a save that merges another running copy's bookmarks in, moves the indices
    /// while a capture is in flight, and the picture then went to whichever bookmark had moved
    /// into the slot.
    pub(crate) pending_thumb: Option<BookmarkKey>,
    /// Heal-on-jump: a bookmark was jumped to that has no usable thumbnail (empty id, or the
    /// 1x1 chrome-pixel captures the dual-view rect bug wrote before 0.2.41-beta.3); once the
    /// view has SETTLED and is still exactly at the bookmark's coordinates, recapture it.
    /// Holds (bookmark, target center x/y, target log2 magnification); any interaction
    /// moves the viewport off the exact target and disarms it.
    pub(crate) heal_thumb: Option<(BookmarkKey, fractadyne_core::BigFloat, fractadyne_core::BigFloat, f64)>,
    /// A bookmark-thumbnail SCREENSHOT is in flight (the reply lands next frame as
    /// `egui::Event::Screenshot`); holds the bookmark it belongs to.
    pub(crate) thumb_shot: Option<BookmarkKey>,
    /// What each library file held when this copy last read or wrote it: the base of the merge
    /// a save does with the file on disk (review finding 16).
    pub(crate) library_base: LibraryBase,
    /// What the Snapshot button does (persisted; see [`SnapshotMode`]).
    pub(crate) snapshot_mode: SnapshotMode,
    /// A screen-capture snapshot was requested this frame; the shot is fired on the next
    /// `process_pending_snapshot` once no bookmark thumbnail is in flight (they share the one
    /// screenshot reply channel).
    pub(crate) snapshot_request: bool,
    /// A screen-capture snapshot SCREENSHOT is in flight; holds the file it will be written to.
    pub(crate) snapshot_shot: Option<std::path::PathBuf>,
    /// Accelerated build: the "MPFR libraries not found" warning was dismissed with "don't show
    /// again" (persisted). Suppresses the DIALOG only — the fallback, the log and stderr are
    /// unconditional.
    pub(crate) mpfr_warning_suppressed: bool,
    /// Accelerated build: MPFR was missing at startup and we fell back to astro-float. Drives the
    /// re-probe that tells the user if the DLLs appear later. `None` when we started on MPFR (or
    /// this is not the accelerated build), so the probe never runs in the common case.
    pub(crate) mpfr_recovery: Option<MpfrRecovery>,
    /// The MPFR-present state this run will persist, so the NEXT launch can detect a change (see
    /// the state-change popups). Updated to `Some(true)` if the DLLs appear mid-session.
    pub(crate) mpfr_present_last: Option<bool>,
    /// The central fractal panel's rect in PHYSICAL pixels ([x, y, w, h]), stored each frame by
    /// the central draw — what the bookmark thumbnail crops out of the window screenshot.
    pub(crate) central_rect_px: [u32; 4],
    /// Decoded bookmark-thumbnail textures, keyed by thumb id (lazy-loaded for the dialog).
    pub(crate) thumb_cache: std::collections::HashMap<String, egui::TextureHandle>,
    /// Navigation history (location undo/redo) + settle-edge tracking.
    pub(crate) nav: NavHistory,
    /// "Go to location" dialog state.
    pub(crate) goto: GotoDialog,
    /// The Misiurewicz point explorer (gallery + deep solve-and-jump); see
    /// `ui/misiurewicz_explorer.rs`.
    pub(crate) misi: ui::misiurewicz_explorer::MisiExplorer,
    /// Share-location (`.fdn`) dialog: open flag, editable location text, and an error line.
    pub(crate) share: ShareDialog,
    /// Transient status toast (message, time set) — e.g. minibrot-finder result.
    pub(crate) toast: Option<(String, f64)>,
    /// A toast queued from a context without an `egui::Context` (e.g. a bookmark auto-save
    /// failure in `save_bookmarks`); drained into `toast` early in `update()`.
    pub(crate) pending_toast: Option<String>,
    /// The last solved minibrot period and the exact view ([`view_key`]) it was solved at, shown
    /// ambiently in the status bar (§3.1) — not just in the 2-second finder toast. Kept as a
    /// (period, view-key) pair rather than cleared on navigation: the status bar shows it only
    /// while the key still matches what is on screen, so it survives settling (same center/zoom)
    /// and disappears the instant the view moves, with no coupling to the reference lifecycle.
    pub(crate) feature_period: Option<(u32, String)>,
    /// The center entered as an expression, kept so it can be re-derived at a deeper zoom's precision
    /// (see [`CenterExpr`]). `None` once the center is a fixed value the user typed or navigated to.
    pub(crate) center_expr: Option<CenterExpr>,
    /// `max_texture_dimension_2d` this device was created with — the ceiling a window's surface
    /// must stay under. 0 means "unknown".
    pub(crate) max_texture_dim: u32,
    /// While a zoom-video strip renders: the df32 perturbation band (`1e4×` to `PERT_FE_THRESHOLD`)
    /// renders as FLOATEXP perturbation with BLA off (see `render_strip`). Set and cleared there
    /// only; every other render leaves it false.
    pub(crate) strip_floatexp: bool,
    /// Last logged `(width_pt, height_pt, pixels_per_point)`, so the size log records CHANGES
    /// rather than a line per frame.
    pub(crate) last_window_geom: Option<(f32, f32, f32)>,
    /// The last view of each pane (main, Julia) that passed `Viewport::is_usable` at the end of a
    /// frame, and how many times a frame's view failed it ([`FractadyneApp::view_guard`]).
    pub(crate) last_good_view: [Option<Viewport>; 2],
    pub(crate) view_guard_trips: u32,
    pub(crate) view_guard_line: diag::LineLimiter,
    /// The driver's shader cache was found not keeping compiled shaders, and said so (`driver_cache`).
    pub(crate) driver_cache_told: bool,
    /// After a scale-factor change: the logical size to restore, when the scale LAST changed (the
    /// settle clock, refreshed by every flip) and when the anchor was FIRST set (its expiry clock,
    /// which is not — or a burst that never settles would hold an anchor for ever). See the
    /// correction beside the geometry log.
    pub(crate) dpi_hold: Option<(f32, f32, f64, f64)>,
    /// Window/panel open-flags + the right-panel & minimap toggles (see [`DialogState`]).
    pub(crate) dialogs: DialogState,
    /// "Report an issue" dialog state (Help → Report an issue…).
    pub(crate) report: ReportState,
    /// Set after a reset: stop autosaving so we don't recreate the just-deleted state file.
    pub(crate) suppress_autosave: bool,
    /// A one-shot warning to show as a toast on the first frame (e.g. a newer-version session).
    pub(crate) pending_state_warning: Option<String>,
    /// Compute knobs (iteration budget, perturbation accelerators, zoom speed, work-budget, AA).
    pub(crate) render_cfg: RenderConfig,
    /// Draw the discreet "Fd" brand mark in the lower-right of the live view and exports. On by
    /// default; toggleable.
    pub(crate) watermark: bool,
    /// Burn a zoom/coordinate HUD (top-left) into rendered frames. CLI `--show-location`, or a tour
    /// script's `show_location`. Off by default; only applied on the ctx-bearing render paths
    /// (`--render`, `--render-tour`).
    pub(crate) show_location: bool,
    /// Pre-rasterized "Fd" mark for stamping into exports (built lazily from the font atlas on the
    /// main thread; the export worker has no egui context). `None` until first built.
    pub(crate) watermark_overlay: Option<export::WmOverlay>,
    /// UI scale (egui zoom factor): scales the interface fonts + widgets. 1.0 = default.
    pub(crate) ui_scale: f32,
    /// Active UI theme (dark / light); persisted. Applied via `theme::apply_theme`.
    pub(crate) theme: ThemeMode,
    /// Update-check track (Stable / Beta) + whether to check on launch; both persisted.
    pub(crate) update_track: update::UpdateTrack,
    pub(crate) update_check_on_launch: bool,
    /// The interface's language: the one in use, the saved choice, the installed languages
    /// (design/multilingual.md §8).
    pub(crate) language: crate::ui::language::LanguageState,
    /// `max_color_attachment_bytes_per_sample`: (granted, adapter-available).
    ///
    /// ⚠These differ and the difference matters. We REQUEST `min(adapter, 48)` — 48 = the three
    /// Rgba32Float chunk-state targets the iteration-range path writes today — so `device.limits()`
    /// reports 48 by construction and says nothing about the hardware. A fourth attachment (mode-2
    /// chunking) needs 64, and only the ADAPTER limit can answer whether that is available.
    pub(crate) attach_bytes_per_sample: (u32, u32),
    /// The live-render front panel over the view (design/blinkenlights.md; key `B`). Its size,
    /// corner and opacity are persisted.
    pub(crate) blinken: crate::blinken::Overlay,
    /// The last iteration ask a planned frame carried, for the panel's frames that plan nothing.
    pub(crate) blinken_last_iter: u32,
    /// "Don't ask again" for the post-crash report prompt. Persisted.
    pub(crate) crash_prompt_disabled: bool,
    /// In-flight update check (worker → UI) and its last result, and whether the launch check has
    /// fired this session. Not persisted.
    pub(crate) update_rx: Option<std::sync::mpsc::Receiver<update::UpdateStatus>>,
    pub(crate) update_status: Option<update::UpdateStatus>,
    pub(crate) update_launch_checked: bool,
    /// Whether the in-flight check was user-initiated (toast every outcome) vs the silent launch
    /// check (toast only when an update is found).
    pub(crate) update_manual: bool,
    /// Whether the "Update available" prompt (with the GitHub download link) is showing. Opened
    /// when a check finds a newer build; dismissable. Not persisted.
    pub(crate) update_prompt_open: bool,
    /// Minimap overview cache: home-view thumbnail + the key (formula, palette, method) it was
    /// rendered for (re-render on change). The enable *toggle* lives in [`DialogState`].
    pub(crate) minimap_tex: Option<egui::TextureHandle>,
    /// What the map was drawn for ([`MinimapKey`], `minimap_key_now`).
    pub(crate) minimap_key: Option<MinimapKey>,
    /// Precision reticle (hold Shift with click-to-zoom armed): what the DRAW phase saw under the
    /// cursor, handed to the UPDATE phase, which is the only place with a GPU device to render
    /// with. One frame of latency, which a magnifier can afford.
    pub(crate) reticle_want: Option<ReticleAt>,
    /// The rendered reticle and the view it was rendered for, so a resting cursor costs nothing.
    pub(crate) reticle_tex: Option<egui::TextureHandle>,
    pub(crate) reticle_key: Option<(i64, i64, u64, u32)>,
    /// Where the cursor was when Shift armed the reticle, and in which panel: the fixed point that
    /// [`RETICLE_AIM_GAIN`] scales movement around. Cleared on release, so every press re-anchors
    /// under the hand rather than resuming from a stale offset.
    pub(crate) reticle_anchor: Option<(bool, egui::Pos2)>,
    /// Static color mapping: palette selection, custom/duotone/binary, cycle/offset, method + params.
    pub(crate) coloring: ColoringConfig,
    /// Performance/diagnostic tracking + overlay.
    pub(crate) perf: Perf,
    /// Relief lighting + distance-estimate glow effect settings.
    pub(crate) effects: EffectsConfig,
    /// Per-view perturbation reference cache (index 0 = main/left, 1 = dual Julia).
    /// Separate caches let both dual panels use perturbation without thrashing.
    pub(crate) ref_cache: [RefCache; 2],
    /// Size limit of the on-disk reference-orbit cache (`refcache_persist`), in MB. Persisted;
    /// set in File ▸ Settings ▸ Reference cache…
    pub(crate) orbit_cache_mb: u32,
    /// In-flight off-thread reference recompute per view (`None` = idle). Keeps the deep-zoom
    /// bignum recompute off the render thread: the frame keeps using the cached reference until the
    /// worker's result arrives (see `build_params`).
    pub(crate) recompute_rx: [Option<std::sync::mpsc::Receiver<crate::render::RecomputeResult>>; 2],
    /// A progressive cold start's coarse preview, parked between arrival and its usefulness probe
    /// (`probe_pending_coarse`) — never installed sight-unseen; see `RecomputeResult::coarse_stage`.
    pub(crate) pending_coarse: [Option<crate::render::RecomputeResult>; 2],
    /// What each view draws of a custom formula, where that can be other than the one set.
    pub(crate) drawn: [crate::render::value_refresh::DrawnFormula; 2],
    /// A finished reference build parked because installing it would abort a young pinned
    /// refresh (`render::install_recompute`, `PIN_INSTALL_DEFER_FRAMES`); installed the frame the
    /// pin ends. Counts as "in flight" for the reactive spawn gate.
    pub(crate) pending_install: [Option<crate::render::RecomputeResult>; 2],
    /// Script-playback reference LOOKAHEAD queue (view 0): a tour knows its future camera path, so
    /// while the current reference serves the view, workers build the ones the dive is ABOUT to
    /// need (slots spaced ~2 octaves apart along the script). Finished results are held until the
    /// dive reaches each one's depth-validity window, then installed directly (see
    /// `playback_ref_prefetch`). Purely additive — a missed window is dropped and the reactive
    /// rebuild path covers it. Cleared on tour start/end and `invalidate_refs`.
    pub(crate) ref_prefetch: Vec<crate::render::RefPrefetchSlot>,
    /// True while the INTERACTIVE pump (`interactive_ref_prefetch_with`) owns `ref_prefetch` — a
    /// glide/autopilot dive is being predicted; the first frame it is not, the queue is dropped.
    pub(crate) ref_prefetch_interactive: bool,
    /// Dedicated builds (≤2: one ready + one building) for upcoming HOLD keyframes' references
    /// at each hold's own explicit ask and destination precision, started DURING the glide. The
    /// ordinary lookahead deliberately builds with the short motion cap (`LIVE_REF_CAP`), so a
    /// deep hold's 8–90 s reference extension could not even START until the camera arrived and
    /// `interacting` dropped — the hold then spent its whole window clamped at the previous ask
    /// (livetest e82: 20.6 s stale; e94: 100% capped-black at the stale 2M orbit). See
    /// `playback_hold_prefetch`.
    pub(crate) hold_prefetch: Vec<crate::render::HoldPrefetch>,
    /// Last snapshot used for change detection (debounced auto-save).
    pub(crate) last_state: fractadyne_state::SessionState,
    /// The last session save error logged, so a failing save is logged once, not every second.
    pub(crate) session_save_error: Option<String>,
    /// App-time (s) of the last change while unsaved; `None` when clean.
    pub(crate) dirty_since: Option<f64>,
}
