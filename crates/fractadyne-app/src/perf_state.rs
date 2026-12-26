//! Render regimes and the frame and performance bookkeeping (`RenderMode`, `Perf`).

use super::*;

/// The numeric representation the renderer uses, chosen by depth (matches the shader's `mode`).
/// Serialized to `u32` only when written into the GPU uniforms / export request.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RenderMode {
    /// df32 perturbation of a reference orbit (`1e4× … PERT_FE_THRESHOLD`).
    Df32Pert = 0,
    /// Direct df32 from z₀, no reference (shallow `< 1e4×`, or a non-perturbation formula).
    Direct = 1,
    /// Extended-range floatexp perturbation (`≥ PERT_FE_THRESHOLD`).
    Floatexp = 2,
}

impl RenderMode {
    /// Pick the representation for a view: direct when shallow or the formula has no perturbation,
    /// then df32, switching to floatexp past `PERT_FE_THRESHOLD`. The one place this is decided.
    /// `julia` selects the much lower direct→perturbation crossover (see `PERT_JULIA_THRESHOLD`).
    pub(crate) fn select(supports_perturbation: bool, julia: bool, mag: f64) -> RenderMode {
        // ⚠**NaN ONLY — never `!is_finite()`.** A NaN zoom is garbage input and must pick the
        // safest mode: every comparison against NaN is false, so the chain below falls through to
        // `Floatexp`, and a corrupted session (2026-08-18, build 1678) silently selected the most
        // expensive arithmetic at maximum depth — black screen, "iter capped", laggy desktop, a
        // device loss waiting to happen (`arithmetic mode none → 2 at frame 1 (mag 2^NaN)`).
        // Direct is right for garbage: no reference orbit, cheapest, and it renders *something*
        // rather than wedging the GPU.
        //
        // ⭐But `+∞` IS NOT GARBAGE, and catching it here was a REGRESSION (`c59bda0`, 2026-08-17
        // → fixed beta.124). `Viewport::magnification()` returns an f64 and therefore SATURATES
        // to `+∞` past ~1e308×, so this guard silently demoted every genuinely extreme view to
        // non-perturbation Direct — no reference, no BLA — and rendered a BLANK IMAGE. It reached
        // the bench kit: the 4.6e1105× corpus scene "finished" in 1.8 s against Fraktaler-3's
        // 258 s, and the 144× win was measuring an empty frame. Nothing caught it for four days
        // because the F3 corpus gate (the only thing that renders past 1e308) last ran green on
        // 2026-08-14, three days BEFORE the guard landed — and the unit test written with it
        // asserted `INFINITY → Direct`, enshrining the defect. An infinite magnification means
        // "deeper than an f64 can say", which is precisely what `Floatexp` exists for, so it must
        // fall through to the bottom of the chain.
        if mag.is_nan() {
            return RenderMode::Direct;
        }
        let direct_below = if julia { PERT_JULIA_THRESHOLD } else { 1.0e4 };
        if !supports_perturbation || mag < direct_below {
            RenderMode::Direct
        } else if mag < PERT_FE_THRESHOLD {
            RenderMode::Df32Pert
        } else {
            RenderMode::Floatexp
        }
    }
    pub(crate) fn to_u32(self) -> u32 {
        self as u32
    }
    pub(crate) fn from_u32(v: u32) -> RenderMode {
        match v {
            1 => RenderMode::Direct,
            2 => RenderMode::Floatexp,
            _ => RenderMode::Df32Pert,
        }
    }
    /// Direct path — no reference orbit, never glitches.
    pub(crate) fn is_direct(self) -> bool {
        matches!(self, RenderMode::Direct)
    }
    /// Extended-range floatexp path (the deep, ~5×-costlier mode-2).
    pub(crate) fn is_floatexp(self) -> bool {
        matches!(self, RenderMode::Floatexp)
    }
}

/// Per-frame progressive-SSAA command the app computes (`drive_accumulation`) and hands the GPU
/// through `MandelbrotParams`. All-default = accumulation off (classic live frame).
#[derive(Clone, Copy, Default)]
pub(crate) struct AccumCmd {
    /// Sub-pixel jitter of the sampling grid, in fractions of a pixel.
    pub(crate) jitter: [f32; 2],
    /// Present the running average (vs this frame's color).
    pub(crate) present: bool,
    /// Fold this (complete, jittered) frame into the average.
    pub(crate) commit: bool,
    /// Restart the average before folding (sample 0 / view change).
    pub(crate) reset: bool,
    /// Which sample of the run this frame is (`MandelbrotParams::aa_sample`, the palette
    /// footprint's share; 0 outside a run).
    pub(crate) sample: u32,
}

/// Which view a whole-refresh price describes: its render mode, the navigation epoch
/// (`Perf::nav_epoch`, bumped by every deliberate jump) and the depth (log2 magnification) of the
/// dispatch it measured. `render::live_refresh_verdict` trusts a price only for the same view.
/// `px` is the dispatch's pixel count: a price taken on a much SMALLER frame (a shrunk probe) is
/// dearer per step than the full frame's — more divergent warps, near the occupancy knee — so it
/// bounds the full frame from above rather than pricing it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PriceView {
    pub(crate) mode: u32,
    pub(crate) nav: u64,
    pub(crate) l2: f64,
    pub(crate) px: u64,
}

/// A whole refresh's measured GPU cost (`Perf::refresh_price`), in ns per nominal step, taken from
/// the dispatch(es) built at `frame`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RefreshPrice {
    pub(crate) ns: f64,
    pub(crate) frame: u64,
    pub(crate) at: PriceView,
}

/// What a GPU reading timed, from its provenance (W8 rung 1c): a pin pass or not, and its samples.
/// `Meter::frame_rate` learns only from whole moving frames, counted at the occupancy knee.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ReadShape {
    pub(crate) pin: bool,
    pub(crate) samples: u64,
}

/// Lightweight per-frame performance/diagnostic tracking, shown in an overlay.
///
/// ⚠**`enabled` is OFF by default and persisted** (`SessionState::perf_panel`) — the real value is
/// resolved where the app is built, from the session plus `--perf` / `--no-perf`. Toggle it from
/// View ▸ Performance panel or the toolbar button.
pub(crate) struct Perf {
    pub(crate) enabled: bool,
    /// Height (px) of the bottom status bar as of the last frame — instrumentation for `--uitest`,
    /// which watches it wrap to a second line (or waver between one and two) across window widths.
    pub(crate) status_bar_h: f32,
    /// Where the window's regions actually landed on the last frame, for `--uitest`'s layout
    /// invariants (checklist step 5).
    pub(crate) layout: LayoutRects,
    /// Every status-bar readout as it was DRAWN on the last frame, in order.
    ///
    /// ⭐Recorded at the point of drawing rather than re-derived by the check. A test that
    /// rebuilds the strings it is validating agrees with itself by construction — the same trap
    /// as `FRACTADYNE_TRACE=tile` reporting what was RENDERED while the screen showed a mosaic.
    pub(crate) status_bar_texts: Vec<String>,
    /// The view whose work the status bar named as it was last drawn (`view_work`): once that view is
    /// done the bar is due another frame, or it would go on naming it on a window gone idle.
    pub(crate) bar_work: Option<usize>,
    pub(crate) last_frame: Option<Instant>,
    /// Smoothed wall-clock interval between frames (ms) → FPS.
    pub(crate) frame_ms: f64,
    /// Smoothed RAW interval between frames (ms), the frame cap's sleep INCLUDED: the period at which
    /// the queue is polled and completion callbacks fire. `frame_ms` excludes the sleep (it prices
    /// work), so at a capped 60 Hz it reads ~3 ms where a frame takes ~16.7 — the wrong unit for a
    /// latency measured in frames (the pin pass's completion stamp, `PIN_PASS_FRAMES`).
    pub(crate) frame_period_ms: f64,
    /// Smoothed CPU time spent in `update()` (ms).
    pub(crate) cpu_ms: f64,
    /// Duration of the most recent reference-orbit recompute (ms).
    pub(crate) recompute_ms: f64,
    /// Total reference recomputes since launch.
    pub(crate) recompute_total: u64,
    /// Recomputes counted in the current 1 s window, and the last computed rate.
    pub(crate) rate_count: u32,
    pub(crate) rate_t0: Option<Instant>,
    pub(crate) recompute_per_s: f32,
    /// Reference builds SPAWNED in the current 1 s window, and the last computed rate. Distinct
    /// from `recompute_per_s`, which counts INSTALLS: a build whose result is discarded (a
    /// lookahead slot the dive never reaches, a refused extension) costs full CPU and shows up
    /// nowhere else. That blind spot hid a prefetch spin running ~400 builds a second for six
    /// minutes — the perf panel read a calm `recompute/s 2` throughout. See
    /// `playback_ref_prefetch`.
    pub(crate) build_count: u32,
    pub(crate) builds_per_s: f32,
    /// Of those, the ones the script-playback LOOKAHEAD spawned — the counter its rate backstop
    /// reads, so a runaway queue stops itself instead of merely being reported.
    pub(crate) prefetch_count: u32,
    /// Lookahead builds INSTALLED (tour or interactive), cumulative — the number that says the
    /// lookahead actually served the dive, as opposed to merely spawning (`--divetest` `look`).
    pub(crate) lookahead_installs: u64,
    /// Reactive builds dropped because the reference installed while they ran fits the view
    /// better (`render::reactive_build_overtaken`), per view, cumulative (`--zoomtest`).
    pub(crate) overtaken_installs: [u64; 2],
    /// References thrown away because the custom formula's values changed while they were built.
    pub(crate) other_values_refs: [u64; 2],
    /// The custom formula's values each view last drew, and how many times it has taken up others
    /// (the frame record's `val_seq`). Only recorded.
    pub(crate) value_seq: [(u64, u16); 2],
    /// `VALUE_REFRESH`, as the app started. A field, as a self-test plans frames both ways and may
    /// not run under another setting.
    pub(crate) value_refresh: bool,
    /// `VALUE_REFRESH` 2, stage 3: a moving deep view draws the values it is at (implies
    /// `value_refresh`). A field for the same reason.
    pub(crate) value_motion: bool,
    /// Stage 3's limits, per view (`render::value_refresh::Limits`).
    pub(crate) value_limits: [crate::render::value_refresh::Limits; 2],
    /// With it on, the values set as each view's frame began (the frame record's: the ones drawn
    /// can be others).
    pub(crate) values_set: [u64; 2],
    /// Latched once per session: a build rate this high is a bug, not a workload (the reactive
    /// path plus a full lookahead queue is single digits per second).
    pub(crate) build_storm_warned: bool,
    /// Diagnostics from the last view-0 (Mandelbrot) build.
    pub(crate) last_mode: u32,
    pub(crate) last_eff_iter: u32,
    pub(crate) last_precision: usize,
    pub(crate) last_orbit_len: u32,
    pub(crate) last_sa_skip: u32,
    /// SA skip of the last re-iterating dispatch, PER VIEW — stamped into the LETHAL-BAND line.
    /// Separate from `last_sa_skip` above, which is view-0-only status-bar state: a dual-view
    /// death would otherwise be reported with the Mandelbrot view's skip. Safe to read two frames
    /// late (a GPU timestamp comes back that far behind the dispatch it prices) because the skip
    /// travels with the REFERENCE and so holds still across those frames. The chunk WINDOW does
    /// not — it advances every frame — which is why it is deliberately not recorded here.
    pub(crate) last_sa_skip_v: [u32; 2],
    /// The [`render::series_share`] of the last frame that dispatched a perturbation iterate with a
    /// reference, and the series skip that frame applied, per view (`None`: none since a direct
    /// frame or the session's start). A frame whose share is a [`render::series_collapse`] from it
    /// holds and leaves the budget unmeasured.
    pub(crate) series_share: [Option<(f32, u32)>; 2],
    /// Series dropped past their radius (`render::series_fits`), per view, this session: the log
    /// line goes out on the 1st, 2nd, 4th, 8th... (a long zoom-out drops one per landing reference).
    pub(crate) series_drops: [u64; 2],
    /// Render resolution of the last DISPATCHING frame, per view, for the same line. Added
    /// 2026-08-24: the 2026-08-22 field loss could not be checked against the odd-render-height
    /// defect (a ~20x per-pass cost fixed in beta.137) because the only resolution anywhere in
    /// that log was the one-off manifest — the always-logged lethal line carried none. It does
    /// now, so the next capture can answer it.
    /// ⚠Same up-to-two-frame staleness as `last_sa_skip_v`, and for the same reason. Resolution
    /// moves only when the budget resizes it, so it holds still far better than the chunk window.
    pub(crate) last_res_v: [[u32; 2]; 2],
    /// Last DPI state a `FRACTADYNE_TRACE=dpi` line reported, so the channel logs CHANGES
    /// rather than a line per frame. Default zero means the first frame always reports.
    pub(crate) last_dpi: crate::render::DpiState,
    /// Monotonic frame counter, for resolving adaptive-AA probes (below).
    pub(crate) frame_idx: u64,
    /// Armed adaptive-AA wall-clock probe per view: `(ss rendered, frame armed, max frame-interval
    /// ms observed since)`. Armed by `build_params` when a settle-ramp stage renders a new ss;
    /// resolved in `update` two frames later (`desired_maximum_frame_latency = 1` means a heavy GPU
    /// frame back-pressures the NEXT acquire, so its cost lands in the following interval).
    /// The 4th element is the frame's NOMINAL step count (`spx·ss²·gpu_iter`), used to derive
    /// `fe_rate_spm` when the probe resolves. Only armed on frames that actually re-iterate, so the
    /// step count always corresponds to real GPU work.
    pub(crate) aa_probe: [Option<(u32, u64, f64, u64)>; 2],
    /// Last resolved stage cost per view: `(ss, ms)`. Lets the TDR cap extend past its static
    /// no-BLA worst case where the MEASURED cost shows BLA is effective. Cleared on interaction,
    /// so a measurement can never carry across views.
    pub(crate) aa_measured: [Option<(u32, f64)>; 2],
    /// Per-view floatexp frame budget in nominal steps (`spx·ss²·gpu_iter`); 0 ⇒ not yet measured.
    ///
    /// The budget used to be a hard constant calibrated on a view where BLA skipped ~200×, so nominal
    /// steps wildly overstated real work. On a deep INTERIOR minibrot BLA cannot skip — every pixel
    /// runs the full iteration count — and nominal == actual, making that constant ~15× too generous:
    /// the load frame ran ~2 s in ONE dispatch and Windows reset the GPU.
    ///
    /// So close a loop on the only thing that matters — how long a frame actually takes. A resolved
    /// probe reports the frame's step count and its measured wall cost, and the budget is retargeted
    /// to `steps × TDR_BUDGET_MS / measured_ms`. Growth is capped per probe; shrink is unrestricted,
    /// because both the GPU watchdog and the UI thread are unforgiving.
    ///
    /// It is set by `calibrate_fe_rate`, which times the real iterate offscreen at two tiny sizes and
    /// takes the slope. Do NOT try to derive it from frame intervals: a wall-clock frame gap is
    /// dominated by repaint scheduling (~420 ms here regardless of frame size), so a loop closed on it
    /// carries no signal and decays the view to a postage stamp. Nothing here is tuned to one GPU — a
    /// slower part measures a lower rate and gets a smaller budget for the same wall-clock target.
    pub(crate) fe_budget: [u64; 2],
    /// Live iterate GPU time (ms, `f64::to_bits`; 0 = nothing new) published by the paint callback.
    pub(crate) iterate_ms: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// Nominal step count of the pass `iterate_ms` timed, published by the GPU in the same breath.
    /// The app must NOT pair a late reading with its own "last dispatch" slot: the readback lands
    /// 2-3 frames after the pass, and a tiled settle dispatches every frame, so that slot has
    /// already moved on (usually to a small clamped-edge tile) and every reading gets discarded as
    /// undersized. Measured at an explicit 10,000,000 iterations: five readings, then the budget
    /// froze at 9.0e8 and the view sat at 34x27 forever.
    pub(crate) iterate_steps: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// The diagnostic pass clock's readings per view (instrument `FRACTADYNE_PASS_CLOCK`; see
    /// `fractadyne_gpu::PassClock`), drained and logged once a frame.
    pub(crate) pass_clock_sink: [fractadyne_gpu::PassClockSink; 2],
    /// GPU ns at which the last logged pass-clock pass of each view ended — the next line's gap.
    pub(crate) pass_clock_prev_t1: [f64; 2],
    /// Frame index of the pass `iterate_ms` timed, published by the GPU in the same breath.
    pub(crate) iterate_frame: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// `app_micros` when that pass's timer was armed, published with it (0 = none).
    pub(crate) iterate_armed: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// The ring's EXTRA timers' sinks (`TIMER_SLOTS`, `MandelbrotParams::extra_ms`): ms (f64 bits),
    /// nominal steps and pass frame of a pass the iterate timer was too busy to time. They price pin
    /// passes and feed nothing else.
    pub(crate) extra_ms: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    pub(crate) extra_steps: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    pub(crate) extra_frame: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// The LIVE-REFRESH timer's sinks (`MandelbrotParams::live_timing`): ms (f64 bits), nominal
    /// steps and pass frame of a live pass it timed. They feed only the live-refresh price.
    pub(crate) live_ms: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    pub(crate) live_steps: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    pub(crate) live_frame: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// W6: the [`fractadyne_gpu::Provenance`] of the pass the iterate timer and the live-refresh
    /// timer measured — which dispatch a timing reading describes (U14), published before its time.
    pub(crate) iterate_prov: [fractadyne_gpu::ProvenanceSink; 2],
    pub(crate) live_prov: [fractadyne_gpu::ProvenanceSink; 2],
    /// W6: where the GPU says a frame RAN an iterate pass (`MandelbrotParams::ran_out`).
    pub(crate) gpu_ran: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// W6: the first frame, since the last GPU reading arrived, at which the GPU RAN a pass — what the
    /// timestamps-starved check ages (`render::unread_too_long`). `None` = nothing outstanding.
    pub(crate) unpriced_since: [Option<u64>; 2],
    /// The last frame each view was drawn, and the frame since which it has been on screen without a
    /// break (`render::view_shown`; `None` while it is not).
    pub(crate) view_drawn: [u64; 2],
    pub(crate) shown_since: [Option<u64>; 2],
    /// How many times the wall-clock fallback has turned on (`wall_fallback`): what the UI steps
    /// `dual-close-mid-pass` and `dual-reopen` count.
    pub(crate) starve_trips: u32,
    /// W6: the view the GPU says each live texture's pixels wholly are after its last frame
    /// (`MandelbrotParams::pixels_stamp_out`; `u64::MAX` = blank or mixed), and what its display gate
    /// did with an asked-for hold (`MandelbrotParams::hold_out`: `frame << 8 | hold_why`).
    pub(crate) pixels_stamp: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    pub(crate) gpu_hold: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// The GPU timer ring's states after each view's last frame (`MandelbrotParams::timer_states_out`:
    /// two bits a slot), for the live-render panel's T0–T2 lamps.
    pub(crate) timer_states: [std::sync::Arc<std::sync::atomic::AtomicU32>; 2],
    /// W6 (U20): the reuse-hold wanted to reproject the live texture this frame and was refused,
    /// because it was not a verified picture of the view the app believes (`render::reuse_source_ok`).
    pub(crate) reuse_refused: [bool; 2],
    /// W6 (§7.6 gate 1): the provenance gate's tally per view (`render::ProvTally`); the frames the GPU
    /// says it ran a pass for (the last 256), against which every applied reading's frame is held;
    /// and the `hold_verified` each view's params last carried, with its frame.
    pub(crate) prov: [render::ProvTally; 2],
    pub(crate) gpu_ran_frames: [std::collections::VecDeque<u64>; 2],
    /// How many of those passes carried each reason bit (`fractadyne_gpu::ran_why`, bit `b` at
    /// index `b`): the UI test tells a pass a change caused (KEY, FORCED) from a probe's or a walk's.
    pub(crate) gpu_ran_why: [[u64; 7]; 2],
    /// Passes the GPU says resumed a walk with no state to resume (`fractadyne_gpu::ran_why::NO_STATE`),
    /// per view since start. Any is a fault: it iterated or resolved a blank state.
    pub(crate) walk_no_state: [u64; 2],
    pub(crate) hold_verified_sent: [(u64, bool); 2],
    pub(crate) hold_checked: [u64; 2],
    /// Whether the frame being built is a live-refresh pass (set in `build_params`, read where the
    /// params are assembled).
    pub(crate) live_pass: [bool; 2],
    /// Every GPU reading held against its frame's CPU-side completion window (see
    /// `timing_witness`); the verdict for the reading being judged rides here into the record.
    pub(crate) witness: timing_witness::Witness,
    pub(crate) witness_pending: [Option<timing_witness::Verdict>; 2],
    /// Nominal steps of the last frame that actually re-iterated — the cost that `iterate_ms` prices.
    pub(crate) fe_steps_last: [u64; 2],
    /// ⭐LIVE REFRESH (`render::live_refresh_verdict`): the measured GPU cost of this view's last
    /// WHOLE refresh. Only a whole refresh's own timestamps set it — a complete single pass,
    /// priced for the mode it ran in — never one chunk pass, whose cost is one band's.
    pub(crate) refresh_price: [Option<RefreshPrice>; 2],
    /// The last few dispatches that were complete single-pass refreshes, newest first, as (frame,
    /// nominal steps, view): the GPU reading that comes back with exactly that frame and step count
    /// becomes `refresh_price`. Several, because live frames dispatch every frame, a reading lands
    /// 2–4 frames after its dispatch, and each timer is one slot, so only some passes come back
    /// timed at all.
    /// ⛔A pinned walk cannot price itself for the same reason: summing its passes' readings needs
    /// EVERY pass timed, and with that sampling almost none is (tried; it never produced a price).
    pub(crate) full_pass: [[Option<(u64, u64, PriceView)>; 8]; 2],
    /// No live-refresh PROBE (the unpriced single pass) before this frame: one probe's reading
    /// must land before the next is tried, and an expensive one backs off.
    pub(crate) live_probe_after: [u64; 2],
    /// Probes since the last priced live frame: each doubles the wait for the next, so a view that
    /// measures dear (or a card whose readings never pair) backs off instead of flashing a shrunk
    /// probe every few frames.
    pub(crate) live_probe_misses: [u32; 2],
    /// Why the last moving df32 frame did NOT render live (`render::LiveNo`, 0 = it did, or it was
    /// not asked), so `FRACTADYNE_TRACE=live` prints each reason once when it starts to apply
    /// instead of every frame — or not at all, as before 0.3.0-beta.4, when a trace of a glide that
    /// never went live came back EMPTY.
    pub(crate) live_no: [u8; 2],
    /// Last measured live iterate GPU ms per view — a copy of the swapped `iterate_ms`
    /// reading kept for the perf HUD (D3.5); the atomic itself is consumed by the controller.
    pub(crate) last_iterate_ms: [f64; 2],
    /// True once a view's budget measurement has converged near the target — the gate for
    /// starting a tiled settle (see the controller in `update`).
    pub(crate) fe_budget_ok: [bool; 2],
    /// Frame index at which a live iterate TIMING last arrived for this view. Compared against
    /// `fe_iter_frame` to detect MEASUREMENT STARVATION — a real iterate ran and nothing ever came
    /// back to price it. That is this codebase's single most repeated bug shape (beta.40's `is_fe`
    /// sink gate, beta.41's unwritten `fe_steps_last`, and a device with no `TIMESTAMP_QUERY` are
    /// the same failure): a measured loop silently falls back on a bootstrap constant, and the
    /// constant then BINDS something it was never meant to size.
    pub(crate) ts_reading_frame: [u64; 2],
    /// Frame index at which this view last submitted a REAL iterate dispatch — a changed iterate
    /// key OR an advancing settle tile. Distinct from `fe_iter_frame`, which is stamped on the key
    /// change alone: under a running grid the key is deliberately stable and only the tile rect
    /// moves, so `fe_iter_frame` freezes for the whole settle even though every frame dispatches.
    /// Both the starvation detector and the wall-clock reading need "did this frame actually run
    /// the pass", and pairing either with the key-change stamp costs the entire settle's worth of
    /// measurements. (Kept separate rather than widening `fe_iter_frame`, whose other reader — the
    /// other view's busy check in `next_settle_tile` — would starve the second panel's grid if it
    /// were stamped every frame.)
    pub(crate) fe_dispatch_frame: [u64; 2],
    /// The supersampling the card's memory last held each view to (0: never), so the log says so
    /// once per value rather than at every settle (`render::live_ss_cap`).
    pub(crate) mem_ss_cap: [u32; 2],
    /// Sticky, global: measurement never arrived, so frames are priced by WALL CLOCK instead.
    /// Deliberately tripped by observation rather than by the `TIMESTAMP_QUERY` capability bit —
    /// the capability is only one of the ways a reading fails to show up, and the other ways are
    /// bugs, which is exactly when a fallback is worth having. Global because every cause is
    /// (device features, a starved sink); either view may trip it.
    pub(crate) wall_fallback: bool,
    /// Full-size dispatches (>= 0.7x the learned budget at dispatch) whose completion the GPU
    /// has not yet confirmed; the motion-jam gate (`MOTION_UNPRICED_MAX`) compares this count.
    /// Retirement is `Queue::on_submitted_work_done` — a real, ordered completion callback per
    /// counted dispatch — because both reading-based credits proved unsound:
    /// clear-to-zero on any reading (crash-1787275348-0, RX 6800 XT) let stale small readings
    /// re-admit three ceiling-sized monsters at a time — FIFO proof covers work submitted
    /// BEFORE the priced dispatch, not after — and retire-by-matching-the-reading never fired
    /// at all, because the sink publishes the MEASURED executed count, not the nominal stamp
    /// (caught on the dev 3080: the backlog pinned at cap, every motion frame clamped to
    /// bootstrap, `--motiontest` failed A2 and `--autodive` never reached the lethal regime —
    /// a full-throttle harness suddenly measuring 36.8 ms peaks is a gate stuck closed).
    pub(crate) full_inflight: [u32; 2],
    /// Completion registrations owed: incremented when a full-size dispatch is counted, drained
    /// in `update` on the FOLLOWING frame — eframe submits a frame's work after `update`
    /// returns, so registering immediately would arm the callback against the PREVIOUS frame's
    /// queue tail and retire the new dispatch before it ran.
    pub(crate) full_reg_pending: [u8; 2],
    /// Fired completion callbacks since last drain (one per registration, in order).
    pub(crate) full_done: [std::sync::Arc<std::sync::atomic::AtomicU32>; 2],
    /// Throttle for the motion-jam log line: episodes recur every few frames while a heavy dive
    /// outruns its readings, and a line per episode buried a real session under ~1,300 of them.
    pub(crate) jam_log_at: Option<std::time::Instant>,
    /// Process working set / peak, polled at ~1 Hz for the perf panel (one Win32 call each —
    /// the sysinfo doc says "NOT on anything per-frame", so this caches).
    pub(crate) mem_rss: u64,
    pub(crate) mem_peak: u64,
    pub(crate) mem_total: Option<u64>,
    pub(crate) mem_poll: Option<std::time::Instant>,
    /// Duration of the PREVIOUS frame's `update` body (ms) — see the slow-frame attribution log.
    pub(crate) prev_body_ms: f64,
    /// Time THIS frame spent in a synchronous offscreen render on the UI thread (a CLI render or
    /// tour, a glitch-corrected export), and the PREVIOUS frame's — which is the one inside the
    /// interval the tripwire judges. See `render::tripwire_dt`.
    pub(crate) offscreen_ms: f64,
    pub(crate) prev_offscreen_ms: f64,
    /// In-flight wall-clock cost probe per view: `(steps, frame it was armed on, max interval
    /// seen since)`. See `wall_clock_budget_tick` — a dispatch's cost lands one to two intervals
    /// after the frame that submitted it, so it cannot be priced in place.
    pub(crate) wall_probe: [Option<(u64, u64, f64)>; 2],
    /// ⭐The WALL-CLOCK CAP per view (design/live-render-robustness.md §5.1, B4's `wall_budget`,
    /// one-sided: 0 = none): set when a dispatch takes past `TDR_LATENCY_ACCEPT_MS` from dispatch to
    /// completion, relaxed by fast ones (`render::wall_cap_step`), priced in `update` from each new
    /// `view_done`. Never latched; frozen only while presents are throttled. The admission bounds
    /// every dispatch by it (`ADMISSION`).
    pub(crate) wall_cap: [u64; 2],
    /// What excused each view's last such reading as a wait (0: nothing did), and the largest job
    /// known to come back at once, by arithmetic and for both views (`render::wall_price`); what
    /// excuses one is the app's own work in the same queue.
    pub(crate) wall_excused: [u64; 2],
    pub(crate) wall_quick: [u64; 3],
    pub(crate) wall_excused_line: [diag::LineLimiter; 2],
    pub(crate) other_work: other_work::OtherWork,
    pub(crate) other_work_line: diag::LineLimiter,
    /// When the last `update` was done with its frame (`app_micros`): `render::work_sent_at`.
    pub(crate) update_done_at: u64,
    /// The `view_done` sequence last priced into `wall_cap`.
    pub(crate) view_priced_seq: [u64; 2],
    /// The last frame a reading reached this view's learned budget: a GPU reading, or the wall
    /// clock while the fallback stands in for one. What `render::budget_confident` reads.
    pub(crate) fed_frame: [u64; 2],
    /// W6: the first frame this view dispatched since `fed_frame` — what `render::budget_confident`
    /// ages (`render::unread_too_long`), stamped with `fe_dispatch_frame`.
    pub(crate) first_unfed_dispatch: [u64; 2],
    /// The shadow admission of the frame last planned per view: `(steps, bound, confident)`.
    pub(crate) admission: [(u64, render::AdmitBound, bool); 2],
    /// Rate-limits the admission's binding-term line (`render::AdmitBound` can flap frame to frame).
    pub(crate) admission_line: [diag::LineLimiter; 2],
    /// Whether the device granted `TIMESTAMP_QUERY` at all. Diagnostics only — nothing sizes a
    /// frame from it — but a crash report that names it turns "renders blurry on my laptop" into
    /// one line of fact.
    pub(crate) ts_supported: bool,
    /// The `RenderMode` each view's budget was measured under (`u32::MAX` = never). A mode switch
    /// changes the cost of a nominal step by several times — floatexp is much dearer than df32 —
    /// so carrying the old budget across one sizes the first frame in the new mode off a
    /// measurement of the old. Same class as `install_recompute`'s cost-discontinuity derate, and
    /// handled the same way: drop the budget and let the controller re-climb.
    pub(crate) budget_mode: [u32; 2],
    /// `frame_idx` of the last arithmetic-MODE switch for this view (`u64::MAX` = none yet).
    /// Surfaced in the live crash manifest as `since_mode_switch`, because the df32 → floatexp
    /// crossover is where this app's longest-running crash class lands: the grand tour glides
    /// linearly in log-zoom from 1e10 to 1e30 and so crosses `PERT_FE_THRESHOLD` (1e28) at
    /// t = 178.2 s — "exactly 2:58", which is where the field reports put it, and all five
    /// recorded manifests interpolate to 1–5 s past it. Knowing how many frames separate the
    /// crossover from the death is the difference between a coincidence and a cause, and it
    /// costs one `u64` to answer.
    pub(crate) mode_switch_frame: [u64; 2],
    /// ⭐The CALIBRATED OPENING each view's last frame was sized against, with the mode it is for
    /// (`calibration::opening_for`; `(u32::MAX, 0)` = none): stamped by `build_params` every frame
    /// before its mode-switch check, read by `bootstrap_steps` (the opening guess) and by the
    /// calibrated climb's licence (`calibrated_mode`). 0 where the calibration vouches for none.
    pub(crate) calibrated_open: [(u32, u64); 2],
    /// What one step of each view's last frame cost in plain steps (`ColoringConfig::trap_price_weight`;
    /// 1 without a trap): stamped by `build_params` beside its mode-switch check, which marks the budget
    /// unmeasured when it jumps (`render::price_w_jumped`).
    pub(crate) price_w: [f64; 2],
    /// Each view's last frame drew a JULIA plane (`build_params` stamps it with `calibrated_open`).
    /// Its nominal steps are real ones — a Julia view takes no BLA, series skip or renormalized step
    /// — so a paired reading prices it honestly in any mode (`paired_reading_prices`).
    pub(crate) julia_plane: [bool; 2],
    /// ⭐The CROSS-MODE OPENING stamped at each view's last mode switch, with the mode it is for
    /// (`calibration::cross_opening_for`; `(u32::MAX, 0)` = none): read by `bootstrap_steps` ONLY
    /// while the new mode's budget is unmeasured (`fe_budget == 0`), so it sizes the first frames
    /// after a switch and never the admission or jam bounds of a measured budget.
    pub(crate) cross_open: [(u32, u64); 2],
    /// The measured per-mode rates, pessimistic and smoothness (`render::Meter`).
    pub(crate) meter: render::Meter,
    /// Observed zoom speed of the main view, octaves per second (EMA of |Δlog2mag| per frame
    /// interval, jumps excluded). Read by the rate-aware refresh sizing — whatever drives the
    /// zoom (Space glide at the slider's rate, wheel, autopilot, a tour), the refresh cadence is
    /// sized from what the view actually does.
    pub(crate) zoom_oct_s: f64,
    /// `log2_magnification()` at the previous frame-interval capture, for `zoom_oct_s`.
    pub(crate) last_l2: f64,
    /// `zoom_oct_s` of the dual view's JULIA panel (view 1), measured the same way from its own
    /// viewport — what the floatexp pre-switch probe asks of that panel (`pre_switch_probe`).
    pub(crate) julia_zoom_oct_s: f64,
    /// `julia_viewport.log2_magnification()` at the previous capture, for `julia_zoom_oct_s`.
    pub(crate) julia_last_l2: f64,
    /// Iteration step of the last motion / pin chunk pass sized per view — the growth limiter's
    /// memory (`MOTION_STEP_OPEN`): the next pass may at most double it, a wall-clock cut halves
    /// it, a mode switch clears it.
    pub(crate) motion_step_last: [u32; 2],
    /// The same memory as WORK, iterations × pixels (`GROWTH_IN_WORK`): halved and cleared with it.
    pub(crate) motion_work_last: [u64; 2],
    /// Pinned-refresh passes submitted and not yet COMPLETED on the GPU, per view — the pin's
    /// serialization gate. The frame interval cannot price a pass: the swap chain hides a
    /// pass's cost for two frames (frames in flight), so a 100 ms pass reads as a 17 ms
    /// interval, is priced "cheap", doubles, and three of them stack before the acquire finally
    /// blocks for the whole backlog (traced 2026-09-16: 350–400 ms stalls at the floatexp entry
    /// at every zoom rate). A pass is priced by its completion callback instead
    /// (`on_submitted_work_done`, the same signal `full_inflight` uses), and the next pass waits
    /// for it — at most one pin pass in the queue, ever.
    pub(crate) pin_inflight: [u32; 2],
    /// Completion registrations owed for pin passes, drained in `update` on the following frame
    /// for the same reason as `full_reg_pending`.
    pub(crate) pin_reg_pending: [u8; 2],
    /// Fired pin-pass completion callbacks since last drain.
    pub(crate) pin_done: [std::sync::Arc<std::sync::atomic::AtomicU32>; 2],
    /// When the last pin pass COMPLETED (`app_micros()`, stored by the callback itself) and when
    /// it was dispatched — the pass's wall price to sub-frame precision. Observing completion at
    /// the next `update` quantizes the price to whole frames, and a 30 ms pass then reads as
    /// "free": the ledger's fast lane quadruples it to 120 ms, the cliff quarters it back, and
    /// the cycle puts a ~150 ms frame on screen every few pins (measured in the 1e12–1e40 bands
    /// of a 1.0× dive at native resolution).
    pub(crate) pin_done_at: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    pub(crate) pin_dispatch_at: [u64; 2],
    /// Times the pin gate gave up waiting for a pass's completion on the wall clock
    /// (`PIN_COMPLETION_TIMEOUT_US`) with that pass still counted in flight, per view, since start
    /// (frame record `pin_escapes`, schema 7). On hardware whose pin passes outlive the timeout,
    /// each one is a second pass released onto a queue still running the first (U3/U47); the
    /// first per view is logged.
    pub(crate) pin_escapes: [u32; 2],
    /// The last emergency retreat's outcome per view (`render::retreat_outcome`, W3 gate 2), and
    /// the outcome code PENDING for the next frame record (`retreat`, schema 8; the worse of any
    /// this frame), cleared when the record is written.
    ///
    /// ⚠PENDING, not stamped with the frame: the records are written at the end of `update`, after
    /// `frame_idx` has advanced, so a stamp taken earlier in the frame never matched (the probe's
    /// `probe_ms` read -1 on every frame of a 112 s autodive).
    pub(crate) retreat_last: [Option<render::RetreatOutcome>; 2],
    pub(crate) retreat_pending: [u8; 2],
    /// The autopilot's steering probe since the last frame record, ms (-1 = none; frame record
    /// `probe_ms`, schema 9; U38). A synchronous render on the UI thread.
    pub(crate) probe_ms: f64,
    /// SETTLE-TILE SERIALIZATION (`render::settle_tile_waits`): how much of this view's work is
    /// still in the GPU queue, and what the last completed piece cost. Every real dispatch of the
    /// view sets `view_reg_pending` and stamps `view_dispatch_at` / `view_dispatch_steps`; the next
    /// `update` (after eframe has submitted that frame, as for `full_reg_pending`) registers ONE
    /// `on_submitted_work_done` callback under a new `view_reg_seq`, and the callback records its
    /// sequence, its dispatch-to-completion time and its steps in `view_done`. Callbacks fire in
    /// order, so `view_reg_seq − view_done.seq` registrations are outstanding. A sequence, not a
    /// count, so a timeout needs no reset and a late callback cannot retire newer work.
    ///
    /// Why: a view's settle tiles went out on CONSECUTIVE frames, the frame interval after a tile
    /// is no proof it finished (RX 6800 XT budget trap, 2026-10-12: 7.4 ms after an 8.06e9-step
    /// tile), so four tiles queued behind one another and the stall landed on later frames
    /// (357, 713, 495 ms). The tile turn only ever held a tile behind the OTHER view.
    pub(crate) view_reg_pending: [bool; 2],
    pub(crate) view_dispatch_at: [u64; 2],
    pub(crate) view_dispatch_steps: [u64; 2],
    pub(crate) view_dispatch_moving: [bool; 2],
    /// …and whether it was a pin pass (which never moves `Meter::frame_rate`), and its samples.
    pub(crate) view_dispatch_pin: [bool; 2],
    pub(crate) view_dispatch_samples: [u64; 2],
    pub(crate) view_reg_seq: [u64; 2],
    pub(crate) view_reg_at: [u64; 2],
    pub(crate) view_done: [std::sync::Arc<std::sync::Mutex<render::ViewDone>>; 2],
    /// The `view_reg_seq` whose overdue completion was last logged (one line per registration).
    pub(crate) view_overdue_logged: [u64; 2],
    /// The frame a settle grid began waiting for a confident budget before freezing its geometry
    /// (`GRID_CONFIDENCE_WAIT_FRAMES`); `None` = not waiting.
    pub(crate) grid_wait_from: [Option<u64>; 2],
    /// The last dispatched pin pass: its nominal steps (the key its GPU timestamp reading is
    /// paired by — `apply_iterate_measurement` stores the FIRST reading whose steps match), the
    /// frame it went out, and the paired GPU time (< 0 = not yet). The completion stamp above is
    /// quantized to the queue's poll cadence (~two frames, measured 33.5 ms for a 1.7 ms pass),
    /// which cannot price a 20 ms target; the timestamp query brackets the pass itself.
    pub(crate) pin_pass_steps: [u64; 2],
    pub(crate) pin_pass_frame: [u64; 2],
    pub(crate) pin_pass_gpu_ms: [f64; 2],
    /// Pin passes whose price waits for their own reading (`decide::WalkLedger::late`: size, band,
    /// dispatch frame, stand-in), and the readings landed for them, by the dispatch frame they NAME
    /// (W6 provenance), so a same-size successor cannot take another's.
    pub(crate) chunk_late: [[Option<(u32, u8, u64, f64)>; render::decide::LATE_MAX]; 2],
    pub(crate) late_readings: [Vec<(u64, f64)>; 2],
    /// Frames the last pinned refresh took from start to adoption (or abandonment), and the
    /// resolution scale it ran at — the measured input of the refresh-resolution feedback
    /// (`refresh_res_cap` is a model; this is what actually happened). Zero = no pin yet.
    pub(crate) pin_frames_last: [u64; 2],
    pub(crate) pin_res_last: [f64; 2],
    /// Milliseconds of DELIBERATE `fps_cap` sleep at the end of the previous frame.
    ///
    /// ⚠Subtracted from the next frame interval before anything prices cost off it. The interval is
    /// frame-start to frame-start and the cap sleep sits inside it by construction, so with a 30 fps
    /// cap every frame read ~33 ms no matter how cheap it actually was. Both consumers treat that
    /// number as a cost signal: the AIMD motion-resolution controller shrinks above 24 ms, so it
    /// ratcheted to the 0.30 floor within about five real frames and stayed there for the whole
    /// session — deep motion permanently at 30% linear resolution on hardware with headroom to
    /// spare — and the no-timestamp wall-clock budget fallback under-grew for the same reason.
    /// Sleeping is not work.
    pub(crate) cap_sleep_ms: f64,
    /// Milliseconds the previous frame spent compiling a custom formula's pipelines
    /// (`fractadyne_gpu::prepare_custom_now`, at the top of `draw_central` — after this frame's
    /// interval is measured, so it lies inside the next one). Discounted like `cap_sleep_ms`: a
    /// compile is not GPU work, and a 1.6 s one in the paint callback read as a pass IN FLIGHT in
    /// the lethal band and a blind frame budget (uitest's `formula` step, a cold driver cache) —
    /// the stall guards shed licenses and reset the budget for a GPU that was idle.
    pub(crate) ui_compile_ms: f64,
    /// Each view's wait for its shaders, and the last frame it holds meanwhile (`render::shader_wait`).
    pub(crate) shader_wait: [render::shader_wait::ShaderWait; 2],
    /// Live frames that needed shaders `render::shader_wait` had not foreseen.
    pub(crate) shaders_missed: u64,
    /// Milliseconds the start-up speed probe took (`render::speed_probe`), or its re-check where that
    /// runs on this thread (OpenGL, `render::speed_probe::recheck`), or start-up's shader build or
    /// the wait for it (`startup_shaders`), or the UI walk's formula steps' own exports, run this
    /// frame BEFORE its interval is measured: handed to
    /// `ui_compile_ms` once it is, so the NEXT interval discounts it.
    pub(crate) startup_probe_ms: f64,
    /// ⭐DIAGNOSTIC INSTRUMENT (`FRACTADYNE_BLA_DROP_FRAMES=N`, default off). Frames of BLA
    /// suppression remaining for this view after an arithmetic-mode switch.
    ///
    /// Exists because the device-loss regime could not be reached on purpose. Every recorded loss
    /// has `bla_skip=0` in the frames right after a mode 0→2 crossover: the reference was replaced
    /// across the switch (a hand-zoom rebuilds it every ~1.5–2 s as auto-iter raises the ask), so
    /// no BLA tree existed for it yet and nominal steps WERE real cost. A scripted tour holds one
    /// reference through the crossover and its tree is ready, so it lands in the safe variant of
    /// the same journey — measured on the RX 6800 XT, `bla_skip=5,590,609` on all four arms of the
    /// A/B, identical to the digit, with and without prefetch.
    ///
    /// Reproducing that by tuning tour geometry is a timing lottery. This makes it a switch.
    ///
    /// Stored as the frame index to suppress UNTIL, not a countdown: `build_params` can run more
    /// than once per frame (tiled settles do), and a decrement there would burn the window early
    /// and silently shorten the very thing being measured.
    pub(crate) bla_suppress_until: [u64; 2],
    /// Tiled-settle progress per view (see `render::TileGrid`); `None` = no grid armed or running.
    pub(crate) tile_state: [Option<render::TileGrid>; 2],
    /// The number of the last grid begun, in either view (`render::TileGrid::id`), and this frame's
    /// tile's place in its grid's reading; `None` on a frame without one.
    pub(crate) grid_seq: u64,
    pub(crate) grid_piece: [Option<fractadyne_gpu::GridTally>; 2],
    /// The reading of a grid's finished picture (`render::grid_colors`): the grid a reading that came
    /// back is of (0: one pass's), the finished grid whose reading is on its way, and the picture that
    /// decided the view's colors, forgotten when the view moves or shows another.
    pub(crate) grid_read_sink: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    pub(crate) grid_due: [Option<render::GridDue>; 2],
    pub(crate) grid_read: [Option<render::GridPicture>; 2],
    /// The key of the last grid each view completed (`render::TileGrid::key`): a picture finished
    /// at the panel's resolution. The trap phase animation steps on it (`trap_phase_step`).
    pub(crate) grid_done: [Option<render::GridKey>; 2],
    /// What the device can do to make a frame cheaper (`render::Actuators`, W7): the resumable walk
    /// (three state targets; floatexp needs a fourth) and GPU timing. `None` until probed — on the
    /// first frame that has a device — and `None` cannot walk. Iteration-range tiling:
    /// `chunk_cursor`: the next iteration to resume from per view (0 = fresh). `chunk_idx`: pass
    /// counter (ping-pong parity). `chunk_sig`: the view identity the cursor belongs to — any change
    /// restarts the progression. `chunk_pending`: a progression is mid-flight (drives repaints, like
    /// `tile_pending`).
    pub(crate) actuators: Option<render::Actuators>,
    pub(crate) chunk_cursor: [u32; 2],
    pub(crate) chunk_idx: [u32; 2],
    pub(crate) chunk_sig: [render::WalkSig; 2],
    /// `chunk_sig` without the supersampling jitter: the walk's VIEW. A new sample changes only the
    /// jitter, so it restarts the walk (`chunk_sig`) but keeps the band ledger, which belongs to the
    /// orbit's iteration bands, not to a sub-pixel position.
    pub(crate) chunk_walk_view: [render::WalkSig; 2],
    /// Where each view's current walk ends (`walk_end`, the capped ask), for the next restart to
    /// judge whether it threw progress away (`frame_plan::walk_restart_discards`); 0 once a pin's
    /// walk is adopted (it was used, not lost).
    pub(crate) chunk_walk_end: [u32; 2],
    /// The GPU does not hold the per-pixel state each view's walk resumes from, so the walk must
    /// start again even where its signature is unchanged. Only a walk's passes keep that state: the
    /// GPU frees it as it runs anything else (a whole frame, a settle tile, a Life or L-system
    /// frame, a worker's frame into the live texture). Set when the view is handed one of those, or
    /// when the GPU reports a pass that resumed without it (`walk_no_state`); cleared when a walk's
    /// pass is. Without it a finished walk was taken as still on screen when its signature came back
    /// (Smooth after Orbit trap, 2026-11-29): its empty tail ran on a blank state, a black picture.
    pub(crate) walk_state_gone: [bool; 2],
    /// The still view (`render::GridKey`) whose walk last had to start again for that: it keeps to
    /// its walk, even under a budget a whole frame would fit. Otherwise a budget that swung across
    /// the frame's cost would calculate the same picture whole, then as a walk, without end.
    pub(crate) walk_again: [Option<render::GridKey>; 2],
    /// W4's A4: walks restarted with part of their progress thrown away — per view since start,
    /// and PENDING for the next frame record (`walk_restarted`), cleared when it is written.
    pub(crate) walk_restarts: [u64; 2],
    pub(crate) walk_restart_pending: [bool; 2],
    /// Of `walk_restarts`: those that followed a pin a frame from the second GPU superseded
    /// (`PinStop::Superseded`), work the multi-GPU live view abandons on purpose; A4 reports them
    /// apart from the starvation shape (design/multi-gpu-live.md §9.1). `pin_superseded_pending`:
    /// such a stop, waiting for the walk decision that restarts its walk.
    pub(crate) walk_restarts_superseded: [u64; 2],
    pub(crate) pin_superseded_pending: [bool; 2],
    /// The worst bound a held frame's magnification took since the last frame record
    /// (`frame_plan::hold_floor`; record `hold_floor`, U39), cleared when it is written.
    pub(crate) hold_floor_pending: [u8; 2],
    /// U39: each view's magnification (log2) at its last built frame (NaN before the first), that
    /// frame's step (|change|), the frame it was taken on, and whether the view's HELD frame now
    /// stands across a jump (`frame_plan::hold_jump_next`): set by a frame that jumped in
    /// (`frame_plan::is_jump_in`), cleared by a latch.
    pub(crate) hold_l2_last: [f64; 2],
    pub(crate) hold_step_last: [f64; 2],
    pub(crate) hold_seen_frame: [u64; 2],
    pub(crate) hold_jump: [bool; 2],
    /// A held picture standing across a jump is on screen (`hold_transform_for` with the jump
    /// bound), and the new view's picture has not replaced it yet: the palette window it was shown
    /// under when the jump came (`None` inside: classic colors) and the user's coloring then
    /// (`norm_user_sig`). It is drawn under that window until it goes — a snap to the nearest
    /// nucleus (`finish_nav_jump` → `invalidate_refs`) wipes the live one — and the new picture
    /// waits for its own window (`decide::PresentInputs::await_map`, until `jump_map_until`, app
    /// micros) and arrives as a cut, not a dissolve from the old view's colors. `shown_held`: the
    /// last frame showed a held picture (a hold snapshot or a reprojection).
    pub(crate) jump_win: [Option<(Option<(f32, f32)>, u64)>; 2],
    pub(crate) jump_map_until: [Option<u64>; 2],
    pub(crate) shown_held: [bool; 2],
    /// A stepped Home is under way (`HomeSteps`): a held frame is shown no smaller than full size
    /// (`frame_plan::home_step_hold_scale`), not shrunk by the thousands of octaves to the stop.
    pub(crate) hold_home_step: [bool; 2],
    /// Frames since start by the bound their held frame's magnification took (indexed by
    /// `frame_plan::hold_floor` code; 0 = no hold transform), and the frames the jump floor BOUND
    /// while the view was moving — U39's failure, a clamped transform sliding against the view.
    pub(crate) hold_floor_frames: [[u64; 5]; 2],
    pub(crate) hold_bound_moving: [u64; 2],
    /// The walk's NUMBER: +1 at every restart of the walk (`bp_chunk_tiling`, and a pin's start or
    /// discard). A counted pass carries it (`MandelbrotParams::chunk_walk`), and its reading is
    /// believed only for the same number — a new walk starts with every pixel running.
    pub(crate) chunk_walk_epoch: [u64; 2],
    /// `(walk, cursor, running)` from the walk's counted readings (`walk_running_feed`): after the
    /// pass that ended at `cursor`, at most `running` texels were still iterating. A pixel never
    /// restarts within a walk, so this bounds every LATER pass of that walk (`walk_charged_px`).
    pub(crate) chunk_running: [Option<(u64, u32, u32)>; 2],
    /// This frame's pass: the walk number to count under (0 = no count), and the texels it was
    /// CHARGED for when that was fewer than the frame's (0 = the whole frame) — so the step
    /// accounting that pairs with its timing describes the pass as it was sized.
    pub(crate) chunk_count_walk: [u64; 2],
    pub(crate) chunk_charged_px: [u64; 2],
    pub(crate) chunk_pending: [bool; 2],
    /// Motion-presentation observability (design/mode2-chunking.md §11, asserted by
    /// `--motiontest`). Counted only DURING INTERACTION at a chunk-eligible perturbation view
    /// that already had frozen content: `adopt_partial` = frozen-texture latches that adopted a
    /// texture whose chunk progression was mid-flight (the §9 regression — under-iterated content
    /// becomes the held frame and is reprojected as if it were real detail); `adopt_complete` =
    /// latches/adoptions of complete content (during motion, this is streamed detail — its floor
    /// is the anti-freeze assertion). `chunk_motion_frames` counts the frames those assertions
    /// cover (anti-vacuity: a run with none tested nothing). `dirty_shown` counts frames that
    /// DISPLAYED the live texture while it diverged from the frozen bookkeeping during
    /// interaction — must stay 0 once the pinned refresh lands.
    pub(crate) adopt_partial: [u64; 2],
    pub(crate) adopt_complete: [u64; 2],
    pub(crate) chunk_motion_frames: [u64; 2],
    pub(crate) dirty_shown: [u64; 2],
    /// Pinned refreshes adopted short of their ask because their PICTURE was done
    /// (`PinVerdict::AdoptConverged`, the autopilot's Speed priority) — kept apart from
    /// `adopt_partial`, whose zero is the §9 assertion, and from `adopt_complete`.
    /// THE BUDGET-BLIND TRIPWIRE's state, PER VIEW (see `render::budget_blind`).
    /// `blind_slow_frames` counts consecutive frames the WALL says were slow; `blind_slow_readings`
    /// counts readings the budget controller judged slow for that view in that same run;
    /// `blind_warned` fires the warning once per episode. A view's three reset when its budget
    /// SHRINKS (`render::blind_reset_on` — growth used to reset them too, finding U15), and all
    /// views' when the wall is comfortably quick again.
    ///
    /// ⚠Per view since beta.113: they were window-wide while the warning printed view 0's state,
    /// so in dual view one panel's healthy reading silenced the other panel's warning.
    ///
    /// ⭐⭐**The two can disagree, and when they do the controller is steering blind.** A GPU
    /// timestamp measures the dispatch, not the queue it is sitting in: on the 2026-09-21 RX
    /// 6800 XT device loss the wall showed twenty frames of 200–1027 ms while every reading the
    /// controller received was short enough to discard, so the budget never moved and the frame
    /// was never chunked. Nothing in the app noticed the divergence; this pair is what notices.
    pub(crate) blind_slow_frames: [u32; 2],
    pub(crate) blind_slow_readings: [u32; 2],
    pub(crate) blind_warned: [bool; 2],
    pub(crate) adopt_converged: [u64; 2],
    /// Pinned walks that completed with no escaped pixel (`PinStop::Blank`): the frame that was
    /// NOT put on screen. Counted for the harnesses; the consecutive count lives in `content`.
    pub(crate) blank_walks_total: [u64; 2],
    /// What the GPU says about the CONTENT of each view's textures, and the per-view sink it
    /// arrives through — see `render::ContentTrack`.
    pub(crate) content: [crate::render::ContentTrack; 2],
    pub(crate) content_sink: [fractadyne_gpu::ContentSink; 2],
    /// Frames of "what did we actually present" logging still owed at the START of the current
    /// glide, per view. Refilled to [`GLIDE_PROBE_FRAMES`] whenever the view is not interacting,
    /// spent while it is.
    ///
    /// ⭐**Bounded by the question it answers.** The 2026-09-17 report is "it goes black when
    /// pressing space to zoom initially" — a claim about the first fraction of a second of a
    /// glide, not about a dive in progress. A probe that logged every held frame would write
    /// thousands of lines through a long dive and bury the very frames being asked about, so this
    /// one covers exactly the opening of each glide and then goes quiet until the key is released.
    pub(crate) glide_probe_left: [u32; 2],
    /// A pinned refresh in flight per view (option C, design/mode2-chunking.md §10-§11): the
    /// chunked refresh renders across frames at this captured view while the display keeps
    /// reprojecting the previous complete frozen texture; adopted only on completion.
    pub(crate) pin: [Option<crate::render::PinnedRefresh>; 2],
    /// The live iteration texture diverged from the frozen bookkeeping (a pin dispatched into it
    /// and has not adopted): while interacting, the display must serve the hold snapshot, never
    /// the texture. Cleared by adoption, by any real (non-pin) latch, and at the settle edge.
    pub(crate) chunk_dirty: [bool; 2],
    /// The last chunk range actually DISPATCHED per view — what a backpressure-paced frame
    /// re-emits verbatim so the GPU's (key, tile, chunk, probe) triple stays unchanged and no
    /// pass runs (the zero-work hold, chunking's version of the zero-area tile). `None` = no
    /// dispatch since the last progression reset.
    pub(crate) chunk_last_range: [Option<[u32; 2]>; 2],
    /// Wall price of the last settled chunk pass: the frame interval measured one frame AFTER
    /// the dispatch (the dispatch frame's own dt predates its submission). Feeds
    /// `render::chunk_step_factor`, which sizes the next pass from what the last one actually
    /// cost — the signal that keeps working when a saturated queue starves the GPU timestamps.
    /// 0.0 = no pass measured since the progression (re)started.
    pub(crate) chunk_pass_dt: [f64; 2],
    /// PRICE-SERIALIZED WALKING (design/mode2-chunking.md §12): the one pass a settled walk may
    /// have in flight — (size, cursor band, accumulated wall ms). Priced and released when a
    /// quick frame proves the queue drained; only then may the next pass launch.
    /// `(size, band, accumulated_wall_ms, already_shed)`. The last flag is the wall-clock
    /// retreat's latch: a pass whose accumulation crosses the lethal band sheds the ledger ONCE,
    /// without releasing the next dispatch. See the `acc >= lethal` branch in `render.rs`.
    pub(crate) chunk_inflight: [Option<(u32, u8, f64, bool)>; 2],
    /// The regional license ledger: per cursor band, the largest pass size whose wall price came
    /// in AT or under the target (quartered on a cliff price; see `render::chunk_band_update`).
    /// Survives same-sig restarts — re-crossing the wrap-storm band with amnesia was the kill —
    /// and clears when the sig changes.
    pub(crate) chunk_bands: [[u32; crate::tunables::CHUNK_BANDS]; 2],
    /// The band-cost memory (`decide::WalkLedger::band_ms`, `PIN_SPAN_PRICED`): per band, the GPU-timed
    /// cost of a pin pass's iterations there, those iterations, and the reference length it was
    /// measured against. Doubled where the licenses are halved, cleared where they are.
    pub(crate) chunk_band_ms: [[f32; crate::tunables::CHUNK_BANDS]; 2],
    pub(crate) chunk_band_ms_iters: [[u32; crate::tunables::CHUNK_BANDS]; 2],
    pub(crate) chunk_band_ms_len: [[u32; crate::tunables::CHUNK_BANDS]; 2],
    pub(crate) chunk_band_ms_px: [[u32; crate::tunables::CHUNK_BANDS]; 2],
    /// The pixels each parked pin pass ran at (`decide::WalkLedger::late_px`).
    pub(crate) chunk_late_px: [[u32; render::decide::LATE_MAX]; 2],
    /// The pixels each parked VALUE refresh pass ran at, 0 for an ordinary pin's
    /// (`decide::WalkLedger::late_value_px`).
    pub(crate) chunk_late_value_px: [[u32; render::decide::LATE_MAX]; 2],
    /// The settled walk's license past the view's escape onset, in work (`decide::WalkLedger::
    /// onset_work`, `WALK_ONSET`): cleared and shed with the band licenses.
    pub(crate) chunk_onset_work: [u64; 2],
    /// The pixels each band's license was earned over by a settled pass (`decide::WalkLedger::band_px`).
    pub(crate) chunk_band_px: [[u32; crate::tunables::CHUNK_BANDS]; 2],
    /// The view's ESCAPE ONSET: the lowest escape iteration its counter readings have seen (0 = none
    /// yet), forgotten when the view — its f64 center and magnification and its settings
    /// (`walk_onset_key`) — changes.
    pub(crate) walk_onset: [u32; 2],
    pub(crate) walk_onset_key: [u64; 2],
    /// The frame `walk_onset` was last forgotten at: only readings of dispatches since feed it.
    pub(crate) walk_onset_from: [u64; 2],
    /// The settled pass in flight's first live iteration and the pixels it was charged for
    /// (`decide::DispatchState::inflight_lo`, `inflight_px`).
    pub(crate) chunk_inflight_lo: [u32; 2],
    pub(crate) chunk_inflight_px: [u64; 2],
    /// A step-bounded settled walk (`WALK_STEPS`): its last pass's cap and its passes' caps summed
    /// (`decide::DispatchState::step_cap`, `step_sum`); its last priced pass's cap and wall (`decide::WalkLedger::step_cap_last`,
    /// `step_wall_last`); and THIS frame's pass's cap (0 = an iteration window), which
    /// `bp_finish_params` hands the GPU.
    pub(crate) walk_step_cap: [u32; 2],
    pub(crate) walk_step_sum: [u64; 2],
    pub(crate) chunk_step_cap_last: [u32; 2],
    pub(crate) chunk_step_wall_last: [f64; 2],
    pub(crate) chunk_step_cap_now: [u32; 2],
    /// Budget-climb probe (see `MandelbrotParams::probe_nonce`): bumped on settled frames while
    /// the budget is unconverged so the GPU re-measures — breaks the resolution-floor deadlock
    /// where budget growth is too small to re-key the frame and the climb freezes.
    pub(crate) probe_nonce: [u32; 2],
    /// Present-gating ("prefer detail" stage B): the view's display is currently serving the hold
    /// snapshot while a composite builds invisibly. Engaged when compose work starts on a settled
    /// prefer-detail view; dropped — revealing the completed frame whole — when nothing composes.
    pub(crate) hold_active: [bool; 2],
    /// The hold snapshot's display transform `(uv_off_x, uv_off_y, uv_scale)`, captured ONCE at
    /// snapshot time from the view that drew it (`RefCache::drawn_view`: the snapshot holds the
    /// PRE-motion frame, but that record is overwritten by the very first compose iterate — so the
    /// transform must be pinned here or later gate frames would mis-place the hold at identity).
    pub(crate) hold_uv: [[f32; 3]; 2],
    /// The hold snapshot's turn against the view (`frame_plan::hold_turn`; `[0, 0]`: none).
    pub(crate) hold_turn: [[f32; 2]; 2],
    /// The view that drew the picture in the hold: `RefCache::drawn_view` as the snapshot was taken,
    /// or a worker frame's own. What a direct view's hold is placed by again when the view moves
    /// under it (Undo or a bookmark while the one before is still being calculated: no gesture
    /// breaks the hold there, and a direct view needs no reference, so no freeze does either).
    pub(crate) hold_view: [Option<DrawnView>; 2],
    /// The values of the custom formula the picture in the hold is of (`RefCache::shown_values` as the
    /// snapshot was taken; `None`: not known, or a second card's frame). Only recorded: the frame
    /// record's values on screen (`value_refresh::on_screen`).
    pub(crate) hold_values: [Option<u64>; 2],
    /// The live texture holds a picture a value refresh drew (`PinnedRefresh::value`, adopted), until
    /// another frame is latched over it.
    pub(crate) texture_value_pic: [bool; 2],
    /// The hold snapshot is of such a picture: the frame it was taken on (`None`: it is not). A walk at
    /// rest shows its own picture over it once that has converged (`value_refresh::walk_converged`).
    pub(crate) hold_value_pic: [Option<u64>; 2],
    /// True while a view's settle grid has tiles left — holds the AA ramp and keeps repaints coming.
    pub(crate) tile_pending: [bool; 2],
    /// Progressive on-settle supersampling (deep-zoom despeckle): samples folded so far, whether the
    /// accumulation stage is active for this view, the current sample's sub-pixel jitter, and the
    /// per-frame command handed to the GPU via `MandelbrotParams`. See `drive_accumulation`.
    pub(crate) accum_count: [u32; 2],
    /// The run's goal (`accum_goal`): `accum_target()`, or fewer once the time cap
    /// (`ACCUM_TIME_CAP_MS`) ended it; and when the run began (`diag::elapsed_ms`).
    pub(crate) accum_goal: [u32; 2],
    pub(crate) accum_begin_ms: [u64; 2],
    pub(crate) accum_active: [bool; 2],
    /// A run is DUE for this view but has not begun: accumulation is allowed here and
    /// `drive_accumulation` is waiting for the settle to finish. `--shot` waits on it — between
    /// the settle and `begin` nothing is in flight and no run is active, and a capture there is the
    /// unaveraged frame. Only `drive_accumulation` sets it, so a view that never accumulates (an
    /// L-system, Life) never reads due.
    pub(crate) accum_due: [bool; 2],
    /// Settled frames in a row `drive_accumulation` has held a run back for an undecided iteration
    /// limit or color range (`accum_inputs_pending`; the waiver's count), and when that wait began
    /// (`diag::elapsed_ms`; the begin line's note).
    pub(crate) accum_gate_wait: [u32; 2],
    pub(crate) accum_gate_since: [Option<u64>; 2],
    /// When a run began to hold its next sample back for the thumbnails drawn from this one
    /// (`accum_waits_for_thumbnails`, `diag::elapsed_ms`), until they are done.
    pub(crate) accum_thumbs_since: [Option<u64>; 2],
    /// What sample 0's iterate read beyond the view (mode, caps, orbit, series, BLA): the run's
    /// inputs, and the worker's template. A later fold that read others mixes two renders into the
    /// average; `accum_confirm` says so, once per run (`accum_key_warned`).
    pub(crate) accum_key: [String; 2],
    pub(crate) accum_key_warned: [bool; 2],
    /// The accumulator's own count (`MandelbrotParams::accum_folds`), checked once against
    /// `accum_count` when a run converges (`accum_folds_checked`): a sample the app counted but the
    /// GPU never folded, or folded twice, would otherwise pass as a converged average.
    pub(crate) accum_gpu_folds: [std::sync::Arc<std::sync::atomic::AtomicU32>; 2],
    pub(crate) accum_folds_checked: [bool; 2],
    /// The current sample has been folded; the NEXT frame advances (re-arms the grid for the next
    /// jitter). Split across two frames so the fold reads the completed frame before a re-arm
    /// re-iterates over `tex_view`.
    pub(crate) accum_committed: [bool; 2],
    pub(crate) accum_jitter: [[f32; 2]; 2],
    /// The sample index `accum_jitter` was taken for (`AccumCmd::sample`).
    pub(crate) accum_sample: [u32; 2],
    pub(crate) accum_cmd: [AccumCmd; 2],
    /// Supersampling on a SECOND GPU (`gpu_worker`, design/multi-gpu-live.md L2). `accum_run`: the
    /// run's id, bumped whenever a run starts or stops, so a late sample of an old run is dropped.
    /// `accum_next`: the next sample index to hand out — this device and the worker share the
    /// jitter sequence, so every index is rendered once, by one of them; `accum_free`: indices a
    /// failed worker job gave back. `accum_template`: the settled frame (sample 0's params) the
    /// worker renders its samples from. `accum_ext_ready`: worker samples waiting to fold;
    /// `accum_ext_attach`: the one handed to this frame's params (`build_params` takes it).
    pub(crate) accum_run: [u64; 2],
    pub(crate) accum_next: [u32; 2],
    pub(crate) accum_free: [Vec<u32>; 2],
    pub(crate) accum_template: [Option<fractadyne_gpu::MandelbrotParams>; 2],
    pub(crate) accum_ext_ready: [Vec<std::sync::Arc<fractadyne_gpu::AccumSample>>; 2],
    pub(crate) accum_ext_attach: [Option<std::sync::Arc<fractadyne_gpu::AccumSample>>; 2],
    /// The worker's job in flight: (view, run, sample index).
    pub(crate) worker_job: Option<(usize, u64, u32)>,
    /// The accumulation run whose reference was found over the second device's budget (logged once).
    pub(crate) worker_budget_note: [u64; 2],
    /// The accumulation run the second device refused a sample of ([`PerfState::worker_failed`]).
    pub(crate) worker_refused: [Option<u64>; 2],
    /// Motion refreshes on the worker (`motion_worker`): the job in flight, the finished frame
    /// waiting to be adopted, the job counter, the worker's resolution (a fraction of the panel),
    /// and the current motion's counts.
    pub(crate) live_job: [Option<motion_worker::LiveTicket>; 2],
    pub(crate) live_ready: [Option<motion_worker::LiveDelivery>; 2],
    pub(crate) live_gen: u64,
    pub(crate) live_res: [f64; 2],
    /// The size of the last worker frame delivered (`motion_worker::live_res_after`).
    pub(crate) live_res_size: [Option<[u32; 2]>; 2],
    pub(crate) live_stats: [motion_worker::LiveStats; 2],
    /// Worker frames adopted since the start (`--zoomtest` reads it).
    pub(crate) live_adopted_total: [u64; 2],
    /// The color-state signature (`accum_color_sig`) the running average was started under, and
    /// the supersampling factor its samples are rendered at. The average is a COLOR texture, so
    /// any change to how a frame is colored — palette, cycle/offset, method, effects, live
    /// normalization, AA — makes every folded sample stale: the run restarts. Likewise a sample at
    /// a different `ss` than sample 0 would fold a differently-filtered image into the mean.
    pub(crate) accum_sig: [u64; 2],
    /// The normalization part of `accum_sig` (`accum_norm_sig`), so a restart can say whether the
    /// coloring changed or the live-normalization range moved; and why the last run ended, for the
    /// next `begin` line (`None` once said). A field session restarted a converged run every
    /// ~0.5 s on a still view (2026-10-16), and nothing said why.
    pub(crate) accum_norm_sig: [u64; 2],
    pub(crate) accum_end_why: [Option<String>; 2],
    /// The frame from which the pre-switch floatexp probe may run again (`pre_switch_probe`).
    pub(crate) pre_switch_probe_next: u64,
    pub(crate) accum_ss: [u32; 2],
    /// The view sample 0 of the running average was folded at — (log2 magnification, f64
    /// center, rotation) — so a later fold at ANOTHER view is caught and logged (always, no trace flag):
    /// that is the one way a converged average shows a translucent copy of another location,
    /// and the field report of 2026-09-16 could not be reproduced in the harness.
    pub(crate) accum_view0: [(f64, f64, f64, f64); 2],
    /// What the GPU reports the iteration texture's pixels are WHOLLY drawn at (`u64::MAX` = older
    /// pixels may remain under the newest writes). ⭐This is the provenance check the other two
    /// guards cannot make: `accum_fold_clean` rules on the FRAME and `accum_view0` on the
    /// VIEWPORT, and a texture carried across a view change by a resize passes both while still
    /// showing the previous location underneath. Written by the paint callback, read a frame
    /// later — which is in time, because accumulation only ever starts on a settled view.
    pub(crate) content_stamp: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// The stamp `build_params` last handed the GPU for each view, so the reading above can be
    /// compared against the view it describes rather than against whatever is current now.
    pub(crate) content_stamp_asked: [u64; 2],
    /// One log line per waiting episode, not per frame: a settle can spend many frames with the
    /// texture not yet wholly its own, and a user's session log is the thing being protected here.
    pub(crate) content_wait_logged: [bool; 2],
    /// Previous frame's view per panel — magnification, full-precision center, and the navigation
    /// epoch it was taken at — for the jump tripwire in `track_view_jump`.
    pub(crate) view_prev: [Option<(f64, fractadyne_core::BigFloat, fractadyne_core::BigFloat, u64)>; 2],
    /// Bumped by `record_nav`, i.e. by every DELIBERATE jump, so the tripwire can tell one from a
    /// move nothing asked for.
    pub(crate) nav_epoch: u64,
    /// One jump line per episode rather than per frame.
    pub(crate) view_jump_logged: [bool; 2],
    /// `frame_idx` of the last frame that spent its tile: one budget-sized tile per submission, so
    /// two deep views can't pair their dispatches past the watchdog.
    pub(crate) tile_turn: u64,
    /// `frame_idx` of each view's last interacting frame / last re-iterating floatexp dispatch.
    /// A settle tile HOLDS while the OTHER view is on either marker: a budget-sized tile must not
    /// share a submission with the other view's budget-sized frame (two ~TDR_BUDGET_MS dispatches
    /// pair up toward the watchdog), and a grid must not hog ~1 fps frames while the user is
    /// actively working in the other panel.
    pub(crate) interact_frame: [u64; 2],
    pub(crate) fe_iter_frame: [u64; 2],
    /// Bumped (to `frame_idx`) by any motion/reproject/autopilot frame; part of the tile-grid key,
    /// standing in for the view position (the f64 center is degenerate at depth).
    pub(crate) view_gen: [u64; 2],
    /// TDR step budget in force on the last frame that actually re-iterated, per view. A reproject
    /// frame re-samples that frame's frozen texture, so it must reproduce its exact resolution or the
    /// color-pass aspect-fit `fit = out_res / frozen_screen_dim` drifts off 1 (the v0.1.44/46
    /// magnify/shrink bugs). Since the budget is now adaptive, reproject frames reuse the stored value
    /// rather than recomputing from a moving one.
    pub(crate) frozen_budget: [u64; 2],
    /// Whether the per-adapter dispatch ceiling (`calibration`) bound this view's last dispatch
    /// budget — kept only so the log records each change rather than every frame.
    pub(crate) ceiling_bound: [bool; 2],
    /// Iterate-key `(ss, resolution, orbit_id)` submitted last frame per view — change detection
    /// for probe arming (a probe is only valid on a frame that actually re-iterates).
    pub(crate) aa_last_key: [(u32, [u32; 2], u64); 2],
    /// Raw (un-smoothed) last frame interval in ms — the motion-res controller needs the actual
    /// spike a real re-iterate frame caused, which the EMA `frame_ms` smooths away.
    pub(crate) last_dt_ms: f64,
    /// Whether that interval was owed: the frame before asked for this one (`diag::Frame`). When it
    /// did not, the interval is the app waiting for input, which says nothing about cost.
    pub(crate) gap_due: bool,
    /// Consecutive frames that submitted no new GPU work yet took ≥ the chunk-drain threshold —
    /// the present-throttle detector (see `render::present_throttle_step`). Window-wide, not
    /// per-view: presents belong to the window.
    pub(crate) present_throttle: u32,
    /// Whether each view's LAST built frame really re-iterated (vs reprojected a held frame) —
    /// stamped at the end of `build_params`; the motion-res controller adapts only on the
    /// interval that follows a real frame.
    pub(crate) prev_real: [bool; 2],
    /// Live MAXITER-counter sink per view (GPU → app, see `MandelbrotParams::maxiter_count`):
    /// written `count + 1` a couple frames after a full-frame iterate; drained with `swap(0)`.
    pub(crate) maxiter_sink: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// ADAPTIVE LIVE ITERATION BUDGET per view: multiplier on `zoom_iter_cap` for SETTLED frames.
    /// Near Misiurewicz spars the local escape counts exceed the live cap's 256/octave slope, so
    /// the settled view shows smooth "capped blobs" where an export shows dendrites; the probe
    /// controller below raises this while raising measurably reduces the capped-pixel fraction.
    pub(crate) iter_boost: [f64; 2],
    /// Last `(boost, capped fraction)` measurement — the probe's "did the raise help?" baseline.
    pub(crate) iter_probe: [Option<(f64, f64)>; 2],
    /// True once raising has been shown not to help (true interior in view — e.g. inside a
    /// minibrot): stop probing, revert to where the fruitless run began. Cleared with the view.
    pub(crate) iter_plateau: [bool; 2],
    /// Last settled measurement of the capped-pixel fraction, the budget it was measured at, and
    /// whether the app could still raise that budget itself. Fed by every valid settled reading
    /// (not just the probe's), so the status-bar limit diagnostic works at a manually-set budget
    /// where the probe never runs. `None` while moving.
    pub(crate) capped_frac: [Option<f64>; 2],
    pub(crate) budget_measured: [u32; 2],
    pub(crate) budget_maxed: [bool; 2],
    /// The probe climbed to the full appetite and the frame was STILL essentially all-capped —
    /// deep interior, or a view needing more than the app can give. Either way nothing more can
    /// be done here, so the boost reverts (same flat image, far cheaper) and the status bar says
    /// so rather than leaving a black screen unexplained.
    pub(crate) iter_exhausted: [bool; 2],
    /// Consecutive raises that bought nothing, and the boost the run started from.
    ///
    /// A single unhelpful raise does NOT mean "interior". Measured at the 3.3e61× three-spar: the
    /// capped fraction sits at exactly 100% through ×1.6 AND ×2.6, then collapses to 12% at ×4.1.
    /// Latching after one flat step reverted straight back to a black screen, so the probe now
    /// has to see several flat steps in a row before concluding there is nothing to find.
    pub(crate) iter_stall: [u8; 2],
    pub(crate) iter_stall_base: [f64; 2],
    /// One fresh appetite re-pick has been tried for this settle. When a settled view is capped at
    /// the full appetite, the reference may be a poor motion-time pick (the view center, which
    /// escapes early and covers this view badly) that the settled path reuse-extended instead of
    /// re-picking; a fresh pick at the appetite runs the deep-perturb engine and finds a better one.
    /// Bounded to once per settle — if the appetite-picked reference is STILL all-capped the view is
    /// genuinely interior and the revert stands. Cleared with the view (motion / `invalidate_refs`).
    pub(crate) iter_repicked: [bool; 2],
    /// The adaptive climb's VERDICT: the budget at which a current reading that reached the ask last
    /// arrived and left the boost where it was. `None` once anything moves the boost (motion, the
    /// reference seed, a raise, a revert, the appetite re-pick) until the next such reading.
    /// `iter_planned`: the budget the last frame planned (before `iter_cap`). Supersampling begins
    /// only when the two agree (`accum_inputs_pending`).
    pub(crate) iter_verdict: [Option<u32>; 2],
    pub(crate) iter_planned: [u32; 2],
    /// Escape-range sink per view (GPU → app: packed `(min_bits << 32) | max_bits` f32 bits of the
    /// frame's escaped smooth-iter range; drained with `swap(u64::MAX)`).
    pub(crate) norm_sink: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// The orbit trap's palette window per view, from the GPU (`fractadyne_gpu::trap_window` of
    /// the frame's trap-value histogram): packed `(lo_bits << 32) | hi_bits`, drained with
    /// `swap(u64::MAX)` into `trap_pal`.
    pub(crate) trap_sink: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// The palette window "Always fit range" gives the orbit-trap method, per view
    /// (`render::trap_window_feed`), and the one SHOWN, gliding toward it as `norm_shown` does
    /// toward `norm_pal`. Smooth's windows are escape counts; these are the trap's own values.
    pub(crate) trap_pal: [Option<(f32, f32)>; 2],
    pub(crate) trap_shown: [Option<(f32, f32)>; 2],
    /// The view (`norm_sig`: center, depth and iterations run) `trap_pal` was last taken at, at rest;
    /// 0 for one taken from a moving view. At rest on that same view the window is held
    /// (`render::value_window_feed`).
    pub(crate) trap_sig: [u64; 2],
    /// Equalize colors for the orbit trap (coloring plan C6c): the distribution of the trap's values
    /// per view, from the GPU (`fractadyne_gpu::trap_quantiles`, published with the window), fed
    /// under the window's own decision (taken with a window taken, kept with one kept) and the one
    /// SHOWN, gliding to it as `trap_shown` does (`render::eq_glide`). Boxed: a kilobyte each.
    pub(crate) trap_dist_sink: [fractadyne_gpu::TrapDistSink; 2],
    pub(crate) trap_eq_fed: [Option<Box<fractadyne_core::coloring::Quantiles>>; 2],
    pub(crate) trap_eq_shown: [Option<Box<fractadyne_core::coloring::Quantiles>>; 2],
    /// The INSIDE's trap window per view (C4): its sink (`fractadyne_gpu::CTR_TRAP_HIST_IN`), the
    /// window fed and the one shown, and the view it was taken at, exactly as the trap's above.
    pub(crate) inside_sink: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    pub(crate) inside_pal: [Option<(f32, f32)>; 2],
    pub(crate) inside_shown: [Option<(f32, f32)>; 2],
    pub(crate) inside_sig: [u64; 2],
    /// The layer's fit per view (`layer_fit`): its sink (`fractadyne_gpu::CTR_STAT_HIST`), the
    /// range the next frames bin each statistic over, and per statistic (`[stripe, triangle]`) the
    /// window fed and the one shown, the view it was taken at, and whether it came from a resolved
    /// reading.
    pub(crate) stat_sink: [fractadyne_gpu::StatFitSink; 2],
    pub(crate) stat_range: [fractadyne_gpu::StatHistRange; 2],
    pub(crate) stat_fed: [[Option<(f32, f32)>; 2]; 2],
    pub(crate) stat_shown: [[Option<(f32, f32)>; 2]; 2],
    pub(crate) stat_sig: [[u64; 2]; 2],
    pub(crate) stat_resolved: [[bool; 2]; 2],
    /// Live sink for the escape field's LOCAL GRADIENT — `(Σ|Δ|×16) << 32 | (samples + 1)`. The
    /// auto-normalization predicate keys on this rather than on the escape RANGE: aliasing is a
    /// local property (how far the palette moves between neighboring pixels), not a global one.
    pub(crate) grad_sink: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// Live sink for the log₂ HISTOGRAM of the same steps (`fractadyne_gpu::CTR_GRAD_HIST`), per
    /// view. Published from the same armed frame as `grad_sink`, so the same signature covers it.
    pub(crate) hist_sink: [fractadyne_gpu::GradHistSink; 2],
    /// Live sink for `(rebase + 1) << 32 | (bla_skip + 1)` per view — how effective BLA actually
    /// is on the frames the user is looking at. Until beta.48 only the offline paths could see
    /// this, and a reference whose BLA skips nothing cost ~1 s a frame unnoticed.
    pub(crate) work_sink: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// The armed frame's step accounting (`MandelbrotParams::step_out`: loop trips executed and
    /// iterations advanced), taken by the live-render panel's tachometer.
    pub(crate) step_stats: [fractadyne_gpu::StepSink; 2],
    /// Echo sink for the view signature of the frame that SUBMITTED the norm/gradient readings.
    ///
    /// ⭐⭐The readings land 2-3 frames after their render, and the signature used to be computed
    /// from the viewport AT DRAIN TIME — so at a jump the old view's in-flight reading adopted
    /// under the NEW view's signature, and a decide-once-and-hold mapping could lock onto a range
    /// measured somewhere else. `0` = nothing echoed yet (a frame that armed no counter readback),
    /// in which case the drain falls back to the live signature exactly as before.
    pub(crate) norm_sig_sink: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2],
    /// This frame's live-normalization signature, computed when the budget is drained and read
    /// again when the render params are built later in the SAME frame — so the value that travels
    /// to the GPU is the signature of the render it travels with.
    pub(crate) norm_sig_submit: [u64; 2],
    /// The signature of the last COMPLETE reading drained per view (a pass that reached the walk's
    /// end, at the view on screen), whether it held escapes or not: the reading the color range
    /// locks on and the iteration climb decides on. A finished walk re-sends its empty tail until
    /// one lands (`tail_retries` per walk, at most `render::TAIL_READ_RETRIES`).
    pub(crate) walk_read_sig: [u64; 2],
    pub(crate) tail_retries: [u32; 2],
    /// Whether this frame's escape-range reading will describe the whole picture going on screen (an
    /// unchunked pass, a displayed one-pass motion preview, or the pass that completes a chunked
    /// walk — not a pinned refresh's or a settled walk's earlier passes), decided where the chunk
    /// window and the pin are chosen and carried to the GPU with the params like `norm_sig_submit`.
    pub(crate) norm_complete_submit: [bool; 2],
    /// Whether this frame's pass is a moving view's preview of part of its walk
    /// (`render::norm_short_preview`): its readings go out under a signature of their own.
    pub(crate) norm_preview_submit: [bool; 2],
    /// Echo sink for that flag, stored with `norm_sig_sink`. ⭐A mid-walk reading's top is only as
    /// high as the walk has reached, so it may widen the palette window but never narrow it, and it
    /// may never decide a settled view's mapping — see the drain in render.rs.
    pub(crate) norm_complete_sink: [std::sync::Arc<std::sync::atomic::AtomicBool>; 2],
    /// Live sink for the FINE escape histogram (`fractadyne_gpu::CTR_NORM_HIST`) per view,
    /// published with the range in `norm_sink`: the palette window's top is a quantile of it.
    pub(crate) norm_hist_sink: [fractadyne_gpu::NormHistSink; 2],
    /// The base the next frame's fine escape histogram is measured from: the bottom of the view's
    /// last escape-range reading (0 before the first), so its buckets are finest where the picture is.
    pub(crate) norm_base: [f32; 2],
    /// The count base each view asks its frames to store their counts at (coloring plan D2,
    /// `fractadyne_gpu::live_count_base`, from the view's escape-range readings); 0 after a jump.
    pub(crate) count_base: [u32; 2],
    /// EMA-smoothed escaped smooth-iter range per view — the live auto-normalization input.
    pub(crate) norm_range: [Option<(f32, f32)>; 2],
    /// The PALETTE's window per view: fed by the same readings under the same rules as
    /// `norm_range`, with the top taken where most of the picture has escaped
    /// (`render::norm_palette_top`) rather than at its slowest pixel. The colors follow this one
    /// (`norm_shown` glides to it); `norm_range` keeps the true top for what it sizes — a moving
    /// frame's walk, a refresh's end, the autopilot.
    pub(crate) norm_pal: [Option<(f32, f32)>; 2],
    /// The view signature `norm_range`/`norm_grad` were DECIDED for, and whether that decision
    /// is locked. The live mapping is decided once per view and held while the view refines —
    /// see `norm_feed_decision` (render.rs) for the whole story.
    pub(crate) norm_sig: [u64; 2],
    pub(crate) norm_locked: [bool; 2],
    /// Whether the view last rested normalized: a moving one keeps that verdict (`render::alias_limit`).
    pub(crate) norm_rested: [bool; 2],
    /// EMA-smoothed MEAN |Δ smooth-iter| between neighboring escaped pixels, per view. Kept for the
    /// trace and the harness fields; the guard no longer DECIDES on it (see `norm_hist`).
    pub(crate) norm_grad: [Option<f32>; 2],
    /// The palette map each view was last drawn under, and the window it came from (`bp_finish_params`):
    /// the dual view's Julia pane takes the set's when linked (coloring plan C11), and the uitest's
    /// `julia-linked` steps read both.
    pub(crate) view_map: [Option<(crate::render::NormMap, Option<(f32, f32)>)>; 2],
    /// EMA-smoothed step histogram per view, as fractions of the sampled pairs — what the
    /// live-normalization guard decides on, through `render::alias_fraction`. Held as the
    /// distribution rather than as a verdict so that moving the cycle slider re-decides at once,
    /// from the picture already measured.
    pub(crate) norm_hist: [Option<[f32; fractadyne_gpu::GRAD_HIST_BUCKETS]>; 2],
    /// The escaped pixels' log₂ iteration histogram of this view's last COMPLETE walk (a reading
    /// whose cursor reached the ask) — the distribution `MOTION_NEED_QUANTILE` sizes a moving frame
    /// against. Only complete walks: a moving preview walks `[0, step]` and would report only the
    /// escapes it reached, which is exactly the bias to keep out of a quantile. Held while moving.
    pub(crate) esc_hist: [Option<fractadyne_gpu::EscHist>; 2],
    /// The top of that same complete walk's escapes (smooth iterations), per view: what a moving
    /// frame is sized to reach under `MOTION_NEED_SOURCE=1` (U24) — a property of the view, set
    /// only by a walk that reached its ask, never by the moving frame being sized.
    pub(crate) esc_top: [Option<f32>; 2],
    /// The iteration ask each view was last planned at (on a frame that iterates), persisting across
    /// frames: what a content reading's cursor must reach to describe a complete walk.
    pub(crate) planned_ask: [u32; 2],
    /// A moving frame's sizing this frame, per view: `[need, ladder target, pre-ladder scale]` —
    /// how far its walk had to reach (`render::motion_need`), the scale `visible_res_target` asked
    /// for, and `res_scale` before the ladder's rung was applied. Zero when the frame was not sized
    /// as a moving frame. For the frame record (`vis_need`, `vis_target`, `vis_pre_scale`).
    pub(crate) vis_sizing: [[f64; 3]; 2],
    /// Discarded budget readings pooled per view until representative (`READING_POOL`,
    /// `render::pool_step`).
    pub(crate) reading_pool: [render::ReadingPool; 2],
    /// The palette window actually SHOWN, gliding toward `norm_range` (the fed target) a fixed
    /// fraction per frame. The target moves in steps — one per escape-range reading, every few
    /// frames — and a step is a visible color snap: measured on an 8-octave glide, one frame
    /// moved the window by 109% of its own width. The eye reads that as the colors "bouncing
    /// around"; gliding turns the same information into a continuous drift. See
    /// `render::norm_glide_step`.
    pub(crate) norm_shown: [Option<(f32, f32)>; 2],
    /// Equalize colors (coloring plan C6): the escape values' distribution as the palette window's
    /// feed took it, a quantile function fed under the window's own decision (adopted at rest,
    /// eased in while moving, held; `render::eq_feed`), and the one SHOWN, gliding to it as the
    /// window does (`render::eq_glide`). Boxed: a kilobyte each.
    pub(crate) eq_fed: [Option<Box<fractadyne_core::coloring::Quantiles>>; 2],
    pub(crate) eq_shown: [Option<Box<fractadyne_core::coloring::Quantiles>>; 2],
    /// W6 (U43): the palette window a hold snapshot keeps while it is served — the live window when
    /// it was copied, or a worker frame's own — with the user's coloring then (`norm_user_sig`).
    /// `None` inside: drawn in the classic coloring.
    pub(crate) hold_norm: [Option<(Option<(f32, f32)>, u64)>; 2],
    /// The palette window each view was last DRAWN with, gliding from one picture's window to the
    /// next's (`render::drawn_norm_step`).
    pub(crate) norm_drawn: [Option<render::DrawnNorm>; 2],
    /// The color box (`aa_filter`) the live texture was last shown with, and the one a hold
    /// snapshot keeps while it is served (U43's rule for the box).
    pub(crate) shown_aa: [Option<u32>; 2],
    pub(crate) hold_aa: [Option<u32>; 2],
    /// The palette map each view was last drawn under, and any dissolve from a map of another kind
    /// (`render::palette_fade_step`).
    pub(crate) palette_fade: [render::PaletteFadeState; 2],
    /// The palette phase each view carries so a sliding window keeps the picture's colors
    /// (`render::phase_carry_step`).
    pub(crate) palette_phase: [render::PhaseCarry; 2],
    /// This view's frames are currently chunk-governed (`chunk_over`), stamped every
    /// `build_params`. The norm drain keys on THIS, not on the cursor: escape readings lag their
    /// dispatches by 2-3 frames, so a completed walk's LAST band lands with the cursor already at
    /// the ask — classified by cursor it read as a whole-frame range and dragged the palette
    /// window onto one band (field report round two: "flashed correct coloring briefly, then
    /// flat"). Classified by regime it accumulates, and same-view stragglers folding into the
    /// next walk's accumulator are harmless.
    pub(crate) chunk_governed: [bool; 2],
    /// Adaptive deep-motion resolution scale (AIMD), driven by `frame_ms` in `build_params`. The
    /// WORK_BUDGET `res_scale` sizes moving frames from the *no-BLA-skip* cost and over-shrinks them
    /// where the BLA skips; this measured scale grows toward native while frames stay near vsync and
    /// backs off when they run long. Only deep perturbation motion reads it.
    ///
    /// ⭐PER VIEW (U56). It was one scale stepped only by view 0's frames, so the dual view's second
    /// panel moved at a resolution decided by the first panel's frames — and while only the second
    /// panel moved (the Julia panel under a moving cursor), nothing stepped it at all.
    pub(crate) motion_res: [f64; 2],
    /// Has `motion_res` been stepped on a REAL frame's own interval yet (in the current arithmetic
    /// mode)? Until it has, an unpinned refresh is sized by the rate model's opening guess; once
    /// it has, that guess is retired and this measured loop owns the size. A model that keeps
    /// bounding a measurement after the measurement exists is the bug this flag ends — see the
    /// `rate_res_cap` block in `render.rs`. Per view, as `motion_res` is.
    pub(crate) motion_res_measured: [bool; 2],
    /// Resolution cap that keeps a MOVING frame able to commit a pixel at all, per view.
    ///
    /// ⭐⭐**BLANK IS NOT CHEAP, IT IS FREE — so every controller sized by frame TIME reads a blank
    /// frame as headroom.** `motion_res` grows while frames are quick; a frame whose walk never
    /// reaches this view's first escape is the quickest frame there is and commits nothing, so the
    /// AIMD sharpens it and the next one is even less able to finish. Measured on a user's 2^800
    /// dive (build 3413, 2026-09-20, iterations pinned at 10,000): pixels escape at ~4471, a motion
    /// pass walked a median of **550**, only **5%** of motion walks reached the band, and 36% of
    /// the recorded video — 4.8 s of 13.6, in episodes up to 1.9 s — was a canvas of one flat
    /// color. The picture reappearing somewhere else after each blank is what was reported as
    /// panning; a dive that never gains detail cannot read as a zoom.
    ///
    /// This is the same shape of feedback as `motion_res`, but on the quantity that decides whether
    /// there is a picture: iterations actually walked against iterations needed. It is applied
    /// BENEATH `min_motion_res` and `prefer_detail` on purpose — both buy sharpness, and a blank
    /// frame has none to sell (the user's floor of 0.83 and `prefer_detail`'s native refresh were
    /// between them forbidding the only trade that produces an image: 0.351, i.e. 515×386).
    pub(crate) visible_res: [f64; 2],
    /// Step budget the last MOTION pass was given, per view — what `visible_res_target` sizes
    /// pixels against. Recorded BEFORE the growth limiter, which bounds how fast the step may
    /// climb rather than how much work the frame may do. Motion-only: a PIN pass walks a
    /// deliberately small band per dispatch and accumulates over many of them, so its step says
    /// nothing about whether a single moving frame can reach an escape on its own.
    pub(crate) motion_pass_steps_last: [u64; 2],
    /// THIS FRAME'S RECORD per view, filled IN PLACE by the code that decides each value — the
    /// plan by `bp_finish_params`, the reading by `apply_iterate_measurement`, the counters by the
    /// content drain — then completed and emitted once at the end of `update` and reset. See
    /// `diag::frame_record` for why nothing in it is recomputed at the emit.
    pub(crate) rec: [diag::frame_record::FrameRecord; 2],
    /// Wall time of the last `emit_frame_records`, µs — carried into the NEXT frame's record.
    pub(crate) rec_us: f32,
    /// Rate limits for the accumulation's `begin` / `abandoned` lines, per view (see
    /// `diag::LineLimiter`; every begin is still counted in the frame record).
    pub(crate) accum_begin_line: [diag::LineLimiter; 2],
    pub(crate) accum_abandon_line: [diag::LineLimiter; 2],
    /// `converged` too: a run restarted every second (an animated palette) converges every second.
    pub(crate) accum_converged_line: [diag::LineLimiter; 2],
}

impl Perf {

    /// Whether a reading landing now straddles this view's last mode switch. A measurement is
    /// DEFERRED, so in the first frames after a switch it may price the OLD mode's dispatch; see
    /// `render::Meter::record_mode_rate`.
    fn straddles_switch(&self, v: usize) -> bool {
        let since = self.frame_idx.saturating_sub(self.mode_switch_frame[v]);
        self.mode_switch_frame[v] != u64::MAX && since < 3
    }

    /// See `render::Meter::worst_rate_steps_per_ms`.
    pub(crate) fn worst_rate_steps_per_ms(&self, v: usize) -> Option<f64> {
        self.meter.worst_rate_steps_per_ms(v, self.budget_mode[v])
    }

    /// See `render::Meter::record_mode_rate`.
    fn record_mode_rate(&mut self, v: usize, ms: f64, steps: u64) {
        let straddles = self.straddles_switch(v);
        self.meter.record_mode_rate(v, self.budget_mode[v], straddles, ms, steps, diag::elapsed_s());
    }

    /// See `render::Meter::motion_rate_now`.
    pub(crate) fn motion_rate_now(&self, v: usize) -> f64 {
        self.meter.motion_rate_now(v, self.budget_mode[v])
    }

    /// See `render::Meter::frame_rate_now`.
    pub(crate) fn frame_rate_now(&self, v: usize) -> f64 {
        self.meter.frame_rate_now(v, self.budget_mode[v])
    }

    /// See `render::Meter::record_motion_rate`.
    fn record_motion_rate(&mut self, v: usize, ms: f64, steps: u64, shape: ReadShape) {
        let straddles = self.straddles_switch(v);
        let knee = crate::calibration::knee_px();
        self.meter.record_motion_rate(v, self.budget_mode[v], straddles, ms, steps, shape.pin, shape.samples, knee);
    }

    /// Everything a GPU TIMESTAMP reading feeds besides the safety budget: the per-mode
    /// pessimistic rate, the smoothness rate, and the pinned pass's own price (the first reading
    /// whose nominal steps are the pass's — a deduped re-dispatch of the same range runs no
    /// iterate and produces no reading, so the first match is the real pass). ONE function so
    /// the headless harnesses, which keep their own copy of the controller loop, cannot drift
    /// from the app on which consumers a reading reaches (see `--livetest`).
    /// `shape`: what the reading timed, from its provenance (W8 rung 1c).
    pub(crate) fn record_gpu_reading(&mut self, v: usize, ms: f64, steps: u64, shape: ReadShape) {
        self.record_mode_rate(v, ms, steps);
        self.record_motion_rate(v, ms, steps, shape);
        if steps > 0 && steps == self.pin_pass_steps[v] && self.pin_pass_gpu_ms[v] < 0.0 {
            self.pin_pass_gpu_ms[v] = ms;
        }
    }

    /// Price a WHOLE refresh from its own GPU timestamp (see `refresh_price`): the reading must
    /// carry the frame and nominal step count `full_pass` recorded at a complete single-pass
    /// dispatch, so a settle tile, a chunk pass or a deduped re-dispatch can never stand in for it.
    pub(crate) fn note_refresh_reading(&mut self, v: usize, ms: f64, steps: u64, frame: u64) {
        if steps == 0 || !(ms > 0.0) || !ms.is_finite() {
            return;
        }
        let hit = self.full_pass[v]
            .iter()
            .position(|p| p.is_some_and(|(f, s, _)| f == frame && s == steps));
        let Some(i) = hit else { return };
        let (_, _, at) = self.full_pass[v][i].take().unwrap();
        let read = ms * 1.0e6 / steps as f64;
        let ns = render::bounded_price_drop(self.refresh_price[v], read, at);
        self.refresh_price[v] = Some(RefreshPrice { ns, frame, at });
        if diag::trace_on("live") {
            diag::trace(
                "live",
                format!(
                    "refresh-price v={v} f={} from={frame} mode={} {ms:.2}ms steps={steps} ns/step={read:.5}{}",
                    self.frame_idx,
                    at.mode,
                    if ns != read { format!(" (drop bounded: {ns:.5})") } else { String::new() },
                ),
            );
        }
    }

    /// Remember a complete single-pass dispatch so its reading can price the live-refresh gate.
    pub(crate) fn record_full_pass(&mut self, v: usize, frame: u64, steps: u64, at: PriceView) {
        let ring = &mut self.full_pass[v];
        ring.rotate_right(1);
        ring[0] = Some((frame, steps, at));
    }

    /// A harness that renders each frame SYNCHRONOUSLY (a readback that waits for the queue)
    /// has, by the time the frame returns, completed every dispatch the GUI would learn about
    /// through `on_submitted_work_done`. It has no event loop to arm those callbacks, so it
    /// retires the pin gate here instead — otherwise pins wait `PIN_COMPLETION_TIMEOUT_US` per
    /// pass for a completion that never arrives and every glide's pin drifts out before it can
    /// adopt. The stamp is "now": the pass finished before the readback did.
    pub(crate) fn retire_synchronous_dispatches(&mut self, v: usize) {
        self.pin_inflight[v] = 0;
        self.pin_reg_pending[v] = 0;
        self.pin_done[v].store(0, std::sync::atomic::Ordering::Relaxed);
        self.pin_done_at[v].store(app_micros(), std::sync::atomic::Ordering::Relaxed);
        self.view_reg_pending[v] = false;
        if let Ok(mut d) = self.view_done[v].lock() {
            d.seq = self.view_reg_seq[v];
        }
        self.view_priced_seq[v] = self.view_reg_seq[v];
    }

    /// The last completed registration of this view's work (see `view_reg_pending`).
    pub(crate) fn view_last_done(&self, v: usize) -> render::ViewDone {
        self.view_done[v].lock().map(|d| *d).unwrap_or_default()
    }

    /// The supersampling run's goal for view `v`: `accum_target()`, or what the time cap ended the run
    /// at (`accum_time_capped`). Before any run began, the target.
    pub(crate) fn accum_goal(&self, v: usize) -> u32 {
        match self.accum_goal[v] {
            0 => accum_target(),
            g => g,
        }
    }

    /// Stops view `v`'s share of supersampling on the worker GPU: a new run (a sample of the old one
    /// that comes back is not this run's), no template, no indices to give back, and the finished
    /// samples not yet counted dropped — with the one attached to this frame's fold. Returns the
    /// worker job to cancel, (view, run), when the worker is rendering one of this view's.
    pub(crate) fn accum_worker_stop(&mut self, v: usize) -> Option<(usize, u64)> {
        self.accum_run[v] = self.accum_run[v].wrapping_add(1);
        self.accum_template[v] = None;
        self.accum_free[v].clear();
        self.accum_ext_ready[v].clear();
        self.accum_ext_attach[v] = None;
        self.worker_job.filter(|&(w, ..)| w == v).map(|(w, run, _)| (w, run))
    }

    /// The second device could not render sample `index` of view `v`'s run: the index goes back, and the
    /// window's card renders the rest of the run. Asked again, it refused again at once: a view it could
    /// not take filled the log with 18,000 lines in 19 minutes (2026-12-25). `true`: the run's first.
    pub(crate) fn worker_failed(&mut self, v: usize, index: u32) -> bool {
        self.accum_free[v].push(index);
        self.worker_refused[v].replace(self.accum_run[v]) != Some(self.accum_run[v])
    }

    /// Whether the second device may be asked for a sample of view `v`'s run ([`Self::worker_failed`]).
    pub(crate) fn worker_may(&self, v: usize) -> bool {
        self.worker_refused[v] != Some(self.accum_run[v])
    }

    /// The time cap ends view `v`'s run at the `count` samples it holds (`accum_time_capped`): that
    /// is its goal now, and the worker stops ([`Perf::accum_worker_stop`]). A worker sample counted
    /// this frame and attached to its fold is one of the `count`, so it stays attached: the worker's
    /// fold asks for its next index right after counting one, and dropped there the run ended a
    /// sample short of its count ("converged at 8 samples, but the average holds 7", 2026-10-21).
    /// Returns the worker job to cancel.
    pub(crate) fn accum_cap(&mut self, v: usize, count: u32) -> Option<(usize, u64)> {
        self.accum_goal[v] = count;
        let counted = self.accum_ext_attach[v].take();
        let job = self.accum_worker_stop(v);
        self.accum_ext_attach[v] = counted;
        job
    }

    /// Registrations of this view's work not yet confirmed complete.
    pub(crate) fn view_outstanding(&self, v: usize) -> u64 {
        self.view_reg_seq[v].saturating_sub(self.view_last_done(v).seq)
    }


    /// WALL-CLOCK CUT for the smoothness pacer, run at every frame-interval capture. The GPU
    /// timestamp behind `record_motion_rate` lands 2–3 frames after its dispatch; the interval
    /// that follows a motion / pin pass is available NOW, and a long one is proof the pass was
    /// over-sized (it includes the present wait, i.e. it errs toward cutting). Any dispatch in
    /// the last two frames is a candidate (frame latency 1 puts a heavy pass's cost one interval
    /// late), so the cut can fire on the wrong frame's cost — the conservative direction; the
    /// estimate recovers at `MOTION_RATE_GROW` per representative reading.
    pub(crate) fn motion_wall_cut(&mut self, v: usize, dt_ms: f64) {
        if self.fe_steps_last[v] == 0 || !(dt_ms > 0.0) {
            return;
        }
        if self.frame_idx.saturating_sub(self.fe_dispatch_frame[v]) > 2 {
            return;
        }
        let moving = self.view_dispatch_moving[v];
        let pin = self.view_dispatch_pin[v];
        let (samples, knee) = (self.view_dispatch_samples[v], crate::calibration::knee_px());
        if self.meter.motion_wall_cut(v, self.budget_mode[v], self.fe_steps_last[v], dt_ms, moving, pin, samples, knee) {
            self.motion_step_last[v] = (self.motion_step_last[v] / 2).max(1);
            self.motion_work_last[v] = (self.motion_work_last[v] / 2).max(1);
        }
    }

    /// How many frames of BLA suppression `FRACTADYNE_BLA_DROP_FRAMES` asks for after a mode
    /// switch. Zero (the default, and any unparseable value) disables the instrument entirely.
    /// Read once: this is consulted per frame and an env lookup per frame is a silly cost.
    pub(crate) fn bla_drop_frames() -> u32 {
        crate::tunables::instrument("FRACTADYNE_BLA_DROP_FRAMES")
    }

    /// `FRACTADYNE_REF_ESCAPE_AT=N`: every installed reference is truncated to N samples and
    /// marked escaped (see `render::escape_instrument`). Zero, the default, disables it.
    pub(crate) fn ref_escape_at() -> u32 {
        crate::tunables::instrument("FRACTADYNE_REF_ESCAPE_AT")
    }

    /// `FRACTADYNE_SEED_BUDGET=N`: the session's first frame installs a frame budget of N million
    /// steps as if it had been learned (see the call site in `render`). Zero, the default, disables it.
    pub(crate) fn seed_budget() -> u32 {
        crate::tunables::instrument("FRACTADYNE_SEED_BUDGET")
    }

    /// `FRACTADYNE_DEAD_MAN_AT=N`: the wall-clock dead-man fires on frame N for every view as if that
    /// frame had been blind-slow, so the state it leaves (bootstrap budget, not converged, growth
    /// latched until a quick frame) can be reproduced at will. Zero, the default, disables it.
    pub(crate) fn dead_man_at() -> u32 {
        crate::tunables::instrument("FRACTADYNE_DEAD_MAN_AT")
    }

    /// `FRACTADYNE_POISON_VIEW_AT=N`: frame N's view gets a NaN scale after the autopilot's step,
    /// for `FractadyneApp::view_guard` to catch. Zero, the default, disables it.
    pub(crate) fn poison_view_at() -> u32 {
        crate::tunables::instrument("FRACTADYNE_POISON_VIEW_AT")
    }

    /// A floatexp rate measured before the view reaches floatexp (`pre_switch_probe`): the opening
    /// guess's rate in `mode` until the mode measures its own, and nothing else (`Meter::opening_rate`).
    pub(crate) fn record_opening_rate(&mut self, v: usize, mode: u32, rate: f64) {
        self.meter.record_opening_rate(v, mode, rate);
    }

    /// This view has a measured rate in `mode`, or an opening rate for it.
    pub(crate) fn mode_rate_known(&self, v: usize, mode: u32) -> bool {
        self.meter.worst_rate_steps_per_ms(v, mode).is_some() || self.meter.has_opening_rate(v, mode)
    }

    /// The OPENING GUESS for view `v` in its current mode: the rate-derived guess
    /// (`render::Meter::bootstrap_steps`, at most `TDR_BOOTSTRAP_STEPS`), raised to the CALIBRATED
    /// OPENING where the adapter's calibration vouches for one in this mode
    /// (`calibration::opening_for`: `TDR_BOOTSTRAP_MS` at the card's worst measured per-step cost).
    ///
    /// ⭐The 4e8 cap on the rate-derived guess was the only bound on an unpriced dispatch when it was
    /// set; on a calibrated card in direct and df32 the ceiling now is one, so the cap only cost
    /// resolution: the maintainer's 0.3.0 session (2026-11-18) opened df32 at 4e8 = 258×174 px of a
    /// 2941×1988 panel at the 2^13.3 crossing — the "flash" — where the calibration allows 1.45e9.
    pub(crate) fn bootstrap_steps(&self, v: usize) -> u64 {
        let guess = self.meter.bootstrap_steps(v, self.budget_mode[v]);
        let guess = match self.calibrated_open[v.min(1)] {
            (m, open) if m == self.budget_mode[v] => guess.max(open),
            _ => guess,
        };
        // …and, until the new mode's budget measures anything, to the CROSS-MODE OPENING
        // (`cross_open`): the leaving mode's rate on these very pixels, at the calibrated ratio.
        match self.cross_open[v.min(1)] {
            (m, open) if m == self.budget_mode[v] && self.fe_budget[v] == 0 => guess.max(open),
            _ => guess,
        }
    }

    /// The rate-derived guess alone, never raised by the calibration: the DEAD-MAN's retreat target
    /// (`render::dead_man_budget`), which fires when the readings have stopped explaining the wall
    /// clock and so wants the most conservative size this view has.
    pub(crate) fn bootstrap_steps_measured(&self, v: usize) -> u64 {
        self.meter.bootstrap_steps(v, self.budget_mode[v])
    }

    /// May a PAIRED reading (its own `iterate_steps`) of view `v` price the budget on a frame that
    /// reprojected? Where the calibration bounds the mode (`calibrated_mode`), and on a Julia plane in
    /// any mode, whose nominal steps are real (`julia_plane`). The maintainer's Julia panel crossed
    /// into floatexp (uncalibrated) at 2^93.1 and kept its 16x16 opening for the whole of the motion
    /// that followed, every reading turned away (b6953, 2026-11-19).
    pub(crate) fn paired_reading_prices(&self, v: usize) -> bool {
        self.calibrated_mode(v) || self.julia_plane[v.min(1)]
    }

    /// Whether view `v`'s current mode is one the calibration bounds (`calibrated_open` stamped for
    /// it, non-zero): the licence for `render::calibrated_climb`.
    pub(crate) fn calibrated_mode(&self, v: usize) -> bool {
        let (m, open) = self.calibrated_open[v.min(1)];
        m == self.budget_mode[v] && open > 0
    }
}

impl Default for Perf {
    fn default() -> Self {
        Self {
            // ⚠The real answer comes from the session; this only covers the paths that build a
            // `Perf` without one (tests, `..Perf::default()` spreads).
            enabled: false,
            status_bar_h: 0.0,
            layout: LayoutRects::default(),
            status_bar_texts: Vec::new(),
            bar_work: None,
            last_frame: None,
            frame_ms: 0.0,
            frame_period_ms: 0.0,
            cpu_ms: 0.0,
            recompute_ms: 0.0,
            recompute_total: 0,
            rate_count: 0,
            build_count: 0,
            builds_per_s: 0.0,
            prefetch_count: 0,
            lookahead_installs: 0,
            overtaken_installs: [0, 0],
            other_values_refs: [0, 0],
            value_seq: [(0, 0); 2],
            value_refresh: crate::tunables::cost().value_refresh >= 1,
            value_motion: crate::tunables::cost().value_refresh == 2,
            value_limits: Default::default(),
            values_set: [0, 0],
            build_storm_warned: false,
            rate_t0: None,
            recompute_per_s: 0.0,
            last_mode: 0,
            last_eff_iter: 0,
            last_precision: 0,
            last_orbit_len: 0,
            last_sa_skip: 0,
            last_sa_skip_v: [0; 2],
            series_share: [None; 2],
            series_drops: [0; 2],
            last_res_v: [[0; 2]; 2],
            frame_idx: 0,
            aa_probe: [None, None],
            aa_measured: [None, None],
            aa_last_key: [(1, [0, 0], 0), (1, [0, 0], 0)],
            // Unknown until measured — the first floatexp frame uses the hardware-agnostic bootstrap.
            fe_budget: [0, 0],
            iterate_ms: [Default::default(), Default::default()],
            iterate_steps: [Default::default(), Default::default()],
            pass_clock_sink: [Default::default(), Default::default()],
            pass_clock_prev_t1: [0.0, 0.0],
            iterate_frame: [Default::default(), Default::default()],
            extra_ms: [Default::default(), Default::default()],
            extra_steps: [Default::default(), Default::default()],
            extra_frame: [Default::default(), Default::default()],
            iterate_armed: [Default::default(), Default::default()],
            live_ms: [Default::default(), Default::default()],
            live_steps: [Default::default(), Default::default()],
            live_frame: [Default::default(), Default::default()],
            iterate_prov: [Default::default(), Default::default()],
            live_prov: [Default::default(), Default::default()],
            gpu_ran: [Default::default(), Default::default()],
            unpriced_since: [None, None],
            view_drawn: [0, 0],
            shown_since: [None, None],
            starve_trips: 0,
            pixels_stamp: [
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
            ],
            gpu_hold: [Default::default(), Default::default()],
            timer_states: [Default::default(), Default::default()],
            reuse_refused: [false, false],
            prov: [Default::default(); 2],
            gpu_ran_frames: [std::collections::VecDeque::new(), std::collections::VecDeque::new()],
            gpu_ran_why: [[0; 7]; 2],
            walk_no_state: [0, 0],
            hold_verified_sent: [(0, false); 2],
            hold_checked: [0, 0],
            live_pass: [false, false],
            witness: Default::default(),
            witness_pending: [None, None],
            fe_steps_last: [0, 0],
            refresh_price: [None, None],
            full_pass: [[None; 8]; 2],
            live_probe_after: [0, 0],
            live_probe_misses: [0, 0],
            live_no: [0, 0],
            last_iterate_ms: [0.0, 0.0],
            fe_budget_ok: [false, false],
            ts_reading_frame: [0, 0],
            last_dpi: crate::render::DpiState::default(),
            fe_dispatch_frame: [0, 0],
            mem_ss_cap: [0, 0],
            wall_fallback: false,
            full_inflight: [0, 0],
            full_reg_pending: [0, 0],
            full_done: [
                std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
                std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
            ],
            jam_log_at: None,
            mem_rss: 0,
            mem_peak: 0,
            mem_total: None,
            mem_poll: None,
            prev_body_ms: 0.0,
            offscreen_ms: 0.0,
            prev_offscreen_ms: 0.0,
            wall_probe: [None, None],
            wall_cap: [0, 0],
            wall_excused: [0, 0],
            wall_quick: [0; 3],
            wall_excused_line: [diag::LineLimiter::default(), diag::LineLimiter::default()],
            other_work: other_work::OtherWork::default(),
            other_work_line: diag::LineLimiter::default(),
            update_done_at: 0,
            view_priced_seq: [0, 0],
            fed_frame: [0, 0],
            first_unfed_dispatch: [0, 0],
            admission: [(0, render::AdmitBound::Learned, true); 2],
            admission_line: Default::default(),
            ts_supported: false,
            budget_mode: [u32::MAX, u32::MAX],
            mode_switch_frame: [u64::MAX, u64::MAX],
            calibrated_open: [(u32::MAX, 0); 2],
            price_w: [1.0; 2],
            julia_plane: [false; 2],
            cross_open: [(u32::MAX, 0); 2],
            meter: render::Meter::default(),
            zoom_oct_s: 0.0,
            last_l2: 0.0,
            julia_zoom_oct_s: 0.0,
            julia_last_l2: 0.0,
            motion_step_last: [0, 0],
            motion_work_last: [0, 0],
            pin_inflight: [0, 0],
            pin_reg_pending: [0, 0],
            pin_frames_last: [0, 0],
            pin_res_last: [1.0, 1.0],
            pin_done_at: [
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            ],
            pin_dispatch_at: [0, 0],
            pin_escapes: [0, 0],
            retreat_last: [None, None],
            retreat_pending: [0, 0],
            probe_ms: -1.0,
            view_reg_pending: [false, false],
            view_dispatch_at: [0, 0],
            view_dispatch_steps: [0, 0],
            view_dispatch_moving: [false, false],
            view_dispatch_pin: [false, false],
            view_dispatch_samples: [0, 0],
            view_reg_seq: [0, 0],
            view_reg_at: [0, 0],
            view_overdue_logged: [0, 0],
            grid_wait_from: [None, None],
            view_done: Default::default(),
            pin_pass_steps: [0, 0],
            pin_pass_frame: [0, 0],
            pin_pass_gpu_ms: [-1.0, -1.0],
            chunk_late: [[None; render::decide::LATE_MAX]; 2],
            late_readings: [Vec::new(), Vec::new()],
            pin_done: [
                std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
                std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
            ],
            cap_sleep_ms: 0.0,
            ui_compile_ms: 0.0,
            shader_wait: Default::default(),
            shaders_missed: 0,
            startup_probe_ms: 0.0,
            bla_suppress_until: [0, 0],
            tile_state: [None, None],
            grid_done: [None, None],
            tile_pending: [false, false],
            accum_count: [0, 0],
            accum_goal: [0, 0],
            accum_begin_ms: [0, 0],
            accum_active: [false, false],
            accum_due: [false, false],
            accum_gate_wait: [0, 0],
            accum_gate_since: [None, None],
            accum_thumbs_since: [None, None],
            accum_key: [String::new(), String::new()],
            accum_key_warned: [false, false],
            accum_gpu_folds: Default::default(),
            accum_folds_checked: [false, false],
            accum_committed: [false, false],
            accum_jitter: [[0.0, 0.0], [0.0, 0.0]],
            accum_sample: [0, 0],
            accum_run: [0, 0],
            accum_next: [0, 0],
            accum_free: [Vec::new(), Vec::new()],
            accum_template: [None, None],
            accum_ext_ready: [Vec::new(), Vec::new()],
            accum_ext_attach: [None, None],
            worker_job: None,
            worker_budget_note: [u64::MAX, u64::MAX],
            worker_refused: [None, None],
            live_job: [None, None],
            live_ready: [None, None],
            live_gen: 0,
            live_res: [motion_worker::LIVE_RES_START; 2],
            live_res_size: [None; 2],
            live_stats: Default::default(),
            live_adopted_total: [0, 0],
            accum_cmd: [AccumCmd::default(), AccumCmd::default()],
            accum_sig: [0, 0],
            accum_norm_sig: [0, 0],
            accum_end_why: [None, None],
            pre_switch_probe_next: 0,
            accum_ss: [1, 1],
            accum_view0: [(0.0, 0.0, 0.0, 0.0), (0.0, 0.0, 0.0, 0.0)],
            content_stamp: [
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
            ],
            content_stamp_asked: [u64::MAX; 2],
            content_wait_logged: [false, false],
            view_prev: [None, None],
            nav_epoch: 0,
            view_jump_logged: [false, false],
            actuators: None,
            chunk_cursor: [0, 0],
            chunk_idx: [0, 0],
            chunk_sig: [render::WalkSig::NONE; 2],
            chunk_walk_view: [render::WalkSig::NONE; 2],
            chunk_walk_end: [0, 0],
            walk_state_gone: [false, false],
            walk_again: [None, None],
            walk_restarts: [0, 0],
            walk_restart_pending: [false, false],
            walk_restarts_superseded: [0, 0],
            pin_superseded_pending: [false, false],
            hold_floor_pending: [0, 0],
            hold_l2_last: [f64::NAN; 2],
            hold_step_last: [f64::NAN; 2],
            hold_seen_frame: [u64::MAX; 2],
            hold_jump: [false, false],
            jump_win: [None, None],
            jump_map_until: [None, None],
            shown_held: [false, false],
            hold_home_step: [false, false],
            hold_floor_frames: [[0; 5]; 2],
            hold_bound_moving: [0, 0],
            chunk_walk_epoch: [0, 0],
            chunk_running: [None, None],
            chunk_count_walk: [0, 0],
            chunk_charged_px: [0, 0],
            chunk_pending: [false, false],
            adopt_partial: [0, 0],
            adopt_complete: [0, 0],
            glide_probe_left: [GLIDE_PROBE_FRAMES; 2],
            chunk_motion_frames: [0, 0],
            dirty_shown: [0, 0],
            blind_slow_frames: [0, 0],
            blind_slow_readings: [0, 0],
            blind_warned: [false, false],
            adopt_converged: [0, 0],
            blank_walks_total: [0, 0],
            content: [Default::default(), Default::default()],
            content_sink: [
                std::sync::Arc::new(std::sync::Mutex::new(None)),
                std::sync::Arc::new(std::sync::Mutex::new(None)),
            ],
            pin: [None, None],
            chunk_dirty: [false, false],
            chunk_last_range: [None, None],
            chunk_pass_dt: [0.0, 0.0],
            chunk_inflight: [None, None],
            chunk_bands: [[0; crate::tunables::CHUNK_BANDS], [0; crate::tunables::CHUNK_BANDS]],
            chunk_band_ms: [[0.0; crate::tunables::CHUNK_BANDS]; 2],
            chunk_band_ms_iters: [[0; crate::tunables::CHUNK_BANDS]; 2],
            chunk_band_ms_len: [[0; crate::tunables::CHUNK_BANDS]; 2],
            chunk_band_ms_px: [[0; crate::tunables::CHUNK_BANDS]; 2],
            chunk_late_px: [[0; render::decide::LATE_MAX]; 2],
            chunk_late_value_px: [[0; render::decide::LATE_MAX]; 2],
            chunk_onset_work: [0; 2],
            chunk_band_px: [[0; crate::tunables::CHUNK_BANDS]; 2],
            walk_onset: [0; 2],
            walk_onset_key: [0; 2],
            walk_onset_from: [0; 2],
            chunk_inflight_lo: [0; 2],
            chunk_inflight_px: [0; 2],
            walk_step_cap: [0; 2],
            walk_step_sum: [0; 2],
            chunk_step_cap_last: [0; 2],
            chunk_step_wall_last: [0.0; 2],
            chunk_step_cap_now: [0; 2],
            probe_nonce: [0, 0],
            hold_active: [false, false],
            hold_uv: [[0.0, 0.0, 1.0], [0.0, 0.0, 1.0]],
            hold_turn: [[0.0; 2]; 2],
            hold_view: [None, None],
            hold_values: [None, None],
            texture_value_pic: [false, false],
            hold_value_pic: [None, None],
            tile_turn: u64::MAX,
            interact_frame: [0, 0],
            fe_iter_frame: [0, 0],
            view_gen: [0, 0],
            frozen_budget: [0, 0],
            ceiling_bound: [false, false],
            last_dt_ms: 0.0,
            gap_due: true,
            present_throttle: 0,
            prev_real: [false, false],
            maxiter_sink: [
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
            ],
            iter_boost: [1.0, 1.0],
            iter_probe: [None, None],
            iter_plateau: [false, false],
            capped_frac: [None, None],
            budget_measured: [0, 0],
            budget_maxed: [false, false],
            iter_exhausted: [false, false],
            iter_stall: [0, 0],
            iter_stall_base: [1.0, 1.0],
            iter_repicked: [false, false],
            iter_verdict: [None, None],
            iter_planned: [0, 0],
            norm_sink: [
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
            ],
            grid_seq: 0,
            grid_piece: [None, None],
            grid_read_sink: [Default::default(), Default::default()],
            grid_due: [None, None],
            grid_read: [None, None],
            trap_sink: [
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
            ],
            trap_pal: [None, None],
            trap_shown: [None, None],
            trap_sig: [0, 0],
            trap_dist_sink: [Default::default(), Default::default()],
            trap_eq_fed: [None, None],
            trap_eq_shown: [None, None],
            inside_sink: [
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
            ],
            inside_pal: [None, None],
            inside_shown: [None, None],
            inside_sig: [0, 0],
            stat_sink: [Default::default(), Default::default()],
            stat_range: [Default::default(), Default::default()],
            stat_fed: [[None; 2]; 2],
            stat_shown: [[None; 2]; 2],
            stat_sig: [[0; 2]; 2],
            stat_resolved: [[false; 2]; 2],
            grad_sink: [
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            ],
            hist_sink: [
                std::sync::Arc::new(std::sync::Mutex::new(None)),
                std::sync::Arc::new(std::sync::Mutex::new(None)),
            ],
            work_sink: [
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            ],
            step_stats: [Default::default(), Default::default()],
            norm_sig_sink: [
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
                std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            ],
            norm_sig_submit: [0; 2],
            walk_read_sig: [0; 2],
            tail_retries: [0; 2],
            norm_complete_submit: [true; 2],
            norm_preview_submit: [false; 2],
            norm_complete_sink: [
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            ],
            norm_hist_sink: [
                std::sync::Arc::new(std::sync::Mutex::new(None)),
                std::sync::Arc::new(std::sync::Mutex::new(None)),
            ],
            norm_base: [0.0; 2],
            count_base: [0; 2],
            norm_range: [None, None],
            norm_pal: [None, None],
            norm_sig: [0, 0],
            norm_locked: [false, false],
            norm_rested: [false, false],
            norm_grad: [None, None],
            view_map: [None, None],
            norm_hist: [None, None],
            esc_hist: [None, None],
            esc_top: [None, None],
            planned_ask: [0, 0],
            vis_sizing: [[0.0; 3]; 2],
            reading_pool: [render::ReadingPool::default(); 2],
            norm_shown: [None, None],
            eq_fed: [None, None],
            eq_shown: [None, None],
            hold_norm: [None, None],
            norm_drawn: [None, None],
            shown_aa: [None, None],
            hold_aa: [None, None],
            palette_fade: Default::default(),
            palette_phase: Default::default(),
            chunk_governed: [false, false],
            motion_res: [0.6, 0.6],
            visible_res: [1.0, 1.0],
            motion_pass_steps_last: [0, 0],
            motion_res_measured: [false, false],
            rec: [Default::default(), Default::default()],
            rec_us: 0.0,
            accum_begin_line: Default::default(),
            accum_abandon_line: Default::default(),
            accum_converged_line: Default::default(),
        }
    }
}

pub(crate) fn ema(prev: f64, sample: f64) -> f64 {
    if prev <= 0.0 {
        sample
    } else {
        prev * 0.9 + sample * 0.1
    }
}

/// Microseconds since the first call — a process-wide monotonic clock that a GPU completion
/// callback (any thread) and the frame loop can both read, for pricing a pass by its real
/// completion time (`Perf::pin_done_at`).
pub(crate) fn app_micros() -> u64 {
    use std::sync::OnceLock;
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_micros() as u64
}

/// Zoom-appropriate iteration cap. A very high manual iteration count over-resolves the
/// boundary's sub-pixel "dust" into per-pixel noise (and starves the render budget); this
/// caps the count at a generous, zoom-scaled value so normal auto-iteration is never
/// limited but an inflated base is. Used for both the live view and exports so they match.
/// Zoom-appropriate iteration cap from the zoom **octaves** (`log2(magnification)`), taken
/// directly so it stays finite past 1e308× where `magnification()` saturates to `∞`.
pub(crate) fn zoom_iter_cap(octaves: f64) -> u32 {
    let o = octaves.max(0.0);
    (ZOOM_ITER_BASE + o * ZOOM_ITER_PER_OCTAVE).min(u32::MAX as f64) as u32
}
