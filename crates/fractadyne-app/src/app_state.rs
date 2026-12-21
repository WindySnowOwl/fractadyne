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
