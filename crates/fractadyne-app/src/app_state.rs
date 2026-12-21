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
