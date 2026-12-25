//! **Every critical number, in one place.**
//!
//! Raised as a user requirement (2026-08-09): *"I don't like having critical numbers buried in
//! random blocks of code."* Each constant here is a value some incident set, and the doc comment
//! that records that incident travels WITH the value — the reasoning is the point, not the digits.
//! They were moved verbatim out of `render.rs` and `main.rs`; the call sites are unchanged, because
//! both modules re-export this one (`pub(crate) use crate::tunables::*`).
//!
//! ⚠**What this file is NOT.** It is not a configuration surface. The defaults are the only tested
//! path — the self-test, the goldens, `--bench-matrix` and `--livetest` all run at these values, and
//! a build that ships different ones has not been tested by any of them. The debug override
//! mechanism (`--set NAME=VALUE`) exists so a field diagnosis can move one number for one run; it
//! logs loudly at startup and stamps every crash report, so a report from an overridden run can
//! never masquerade as stock behavior.
//!
//! ⭐**The bug history says the values are mostly NOT what breaks** (TODO.md, "tunables ... are
//! individually well-reasoned and collectively fragile"). Five shapes account for everything that
//! has gone wrong here, and only the last is "a constant is wrong":
//!
//! 1. A measured loop with a path where the measurement never arrives, falling back on a bootstrap
//!    constant that then BINDS something important. The dominant family by a wide margin.
//! 2. A wrong cost model — nominal steps ignore BLA skipping and latency-bound interiors, so
//!    `steps ∝ time` is false exactly where it is relied upon.
//! 3. Inconsistent capability gating (five of six `is_fe` sites).
//! 4. Unbounded waits and retries.
//! 5. A constant tuned at one depth failing at the next.
//!
//! So when a number here looks wrong, check first whether the loop that reads it is measuring at
//! all. ⚠And when changing one, test at e55/e61/e63/e72/e82/e94 — never at one depth (shape 5).

#![allow(dead_code)] // every value is read through the re-exports, not from this module directly

use std::sync::OnceLock;

// ----------------------------------------------------------------------------
// Debug overrides (`--set NAME=VALUE`)
// ----------------------------------------------------------------------------
//
// The frame-cost controller's twelve numbers are the ones every incident in this ledger involved —
// six device losses, the 16×16 collapse, the settled-resolution ceiling — and they are the ones a
// field diagnosis most often needs to move for ONE run ("does this reproduce at a 400 ms target?").
// They are therefore read through `cost()` rather than as constants, and the `*_DEFAULT` consts
// below are what `cost()` returns when nothing is overridden.
//
// ⚠**Why only these twelve.** An override is a promise that every read of the value goes through
// one place; the rest of the module is plain constants, and reading a constant is checked by the
// compiler to be exactly the documented value. Widening this set is one line each — but each line
// converts a compile-time guarantee into a runtime one, so it should be earned by a diagnosis that
// actually needed it.
//
// ⚠**The thirteenth: `BLA_EPS`.** Added 2026-08-18 because the peer comparison against Imagina
// (which ships `LAThresholdScale = 2^-24` against our 1e-6 ~ 2^-20, from the author who is
// simultaneously the speed and the accuracy reference) asks a question only an A/B can answer: is
// the accuracy margin free? Without an override that experiment is a REBUILD PER VALUE, which is
// exactly the "needs to move for ONE run" case this mechanism exists for. Note `--selftest` does not
// refuse to run under an override — it fails one check ("tunables are stock") and still reports every
// golden's delta, so the comparison is readable while the run remains unquotable as a clean gate.

/// The runtime-overridable set: the frame-cost family, plus `bla_eps`. Field names are the
/// lower-case constant names, so `--set TDR_BUDGET_MS=500` and `cost().tdr_budget_ms` are obviously
/// the same knob.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cost {
    pub tdr_budget_ms: f64,
    pub tdr_explicit_budget_ms: f64,
    pub tdr_latency_accept_ms: f64,
    pub tdr_grow_max: f64,
    pub tdr_shrink_max: f64,
    pub tdr_lethal_ms: f64,
    /// `--recordtest`'s limit on the record's own p99 cost (`RECORD_COST_PPM_DEFAULT`).
    pub record_cost_ppm: f64,
    /// §5.8's reference fitness (`REUSE_MAX_WRAPS_DEFAULT`; 0 = off).
    pub reuse_max_wraps: f64,
    pub tdr_bootstrap_steps: u64,
    pub tdr_bootstrap_ms: f64,
    pub mode_rate_unknown_margin: f64,
    pub tdr_min_steps: u64,
    pub tdr_steps_ceil: u64,
    pub explicit_steps_ceil: u64,
    pub motion_unpriced_max: u64,
    pub explicit_dispatch_cap: u64,
    pub tdr_max_tiles: u64,
    pub tdr_tiles_ceil: u64,
    /// Per-pass fixed GPU cost, ms (`PASS_FIXED_MS_DEFAULT`; 0 = off).
    pub pass_fixed_ms: f64,
    /// Fraction of the picture a moving frame is sized to reach (`MOTION_NEED_QUANTILE_DEFAULT`).
    pub motion_need_quantile: f64,
    /// Where a moving frame's escape top comes from (`MOTION_NEED_SOURCE_DEFAULT`; U24).
    pub motion_need_source: u64,
    /// Fraction of the picture the live palette window's top reaches (`NORM_TOP_QUANTILE_DEFAULT`).
    pub norm_top_quantile: f64,
    /// Pool discarded budget readings (`READING_POOL_DEFAULT`; 0 = off, 1 = on).
    pub reading_pool: u64,
    /// The wall-clock dead-man (`DEAD_MAN_DEFAULT`; 0 = off, 1 = on).
    pub dead_man: u64,
    /// The per-adapter dispatch ceiling (`DISPATCH_CEILING_DEFAULT`; 0 = off, 1 = on).
    pub dispatch_ceiling: u64,
    /// One settle tile in flight per view (`SETTLE_SERIALIZE_DEFAULT`; 0 = off, 1 = on).
    pub settle_serialize: u64,
    /// B4's admission sizes each dispatch (`ADMISSION_DEFAULT`; 0 = recorded only, 1 = on).
    pub admission: u64,
    /// The pin gate's wait scales with the frame interval (`PIN_TIMEOUT_SCALED_DEFAULT`; 0 = the
    /// flat `PIN_COMPLETION_TIMEOUT_US`, 1 = scaled).
    pub pin_timeout_scaled: u64,
    /// The mode-2 df32 tail phase (`TAIL_DF32_DEFAULT`; 0 = off, 1 = on).
    pub tail_df32: u64,
    /// The direct loops' exact-repeat check (`CYCLE_CHECK_DEFAULT`; 0 = off, 1 = on).
    pub cycle_check: u64,
    /// A Julia view's inside pixels stop at its cycle (`CYCLE_STOP_DEFAULT`; 0 = off, 1 = on).
    pub cycle_stop: u64,
    /// A deep stripe, triangle or trap frame carries the whole G-buffer (`GBUFFER_DEEP_DEFAULT`;
    /// 0 = off, 1 = on).
    pub gbuffer_deep: u64,
    /// The direct loops' honest step past the critical point (`HONEST_STEP_DEFAULT`; 0 = off, 1 = on).
    pub honest_step: u64,
    /// How often the window redraws while it waits on a background export, ms
    /// (`EXPORT_POLL_MS_DEFAULT`; 0 = every frame, as before 0.3.0-beta.27).
    pub export_poll_ms: u64,
    /// The overlapped pick + center build (`REF_OVERLAP_DEFAULT`; 0 = off, 1 = on).
    pub ref_overlap: u64,
    /// A `--render`'s reference started before the window (`EARLY_REF_DEFAULT`; 0 = off, 1 = on).
    pub early_ref: u64,
    /// Occupancy-sized export tiles (`TILE_OCCUPANCY_DEFAULT`; 0 = off, 1 = on).
    pub tile_occupancy: u64,
    /// Cheap moving perturbation frames render live (`LIVE_REFRESH_DEFAULT`; 0 = off, 1 = on).
    pub live_refresh: u64,
    /// Reference-orbit length cap in samples (`ORBIT_LEN_CAP_DEFAULT`; 0 = from the GPU's limit).
    pub orbit_len_cap: u64,
    /// The renormalized step (`RENORM_DEFAULT`; 0 = off, 1 = on).
    pub renorm: u64,
    /// Packed tails in the step-bounded export tiles (`TILE_PACK_DEFAULT`; 0 = off, 1 = on).
    pub tile_pack: u64,
    /// The u-space BLA for the renormalized step (`RENORM_BLA_DEFAULT`; 0 = off, 1 = on).
    pub renorm_bla: u64,
    /// The reference orbit's precision schedule (`ORBIT_SCHEDULE_DEFAULT`; 0 = off, 1 = on).
    pub orbit_schedule: u64,
    /// An export's pick may take a nucleus in the view as its reference (`NUCLEUS_REF_DEFAULT`;
    /// 0 = off, 1 = on).
    pub nucleus_ref: u64,
    /// The live view's pick may too, while `nucleus_ref` is on (`NUCLEUS_REF_LIVE_DEFAULT`;
    /// 0 = off, 1 = on).
    pub nucleus_ref_live: u64,
    /// A tour's series walk recorded once per reference (`SA_TRACE_DEFAULT`; 0 = off, 1 = on).
    pub sa_trace: u64,
    /// Outside a tour, the longest series walk recorded for reuse, steps (`SA_TRACE_LIVE_STEPS_DEFAULT`;
    /// 0 = off).
    pub sa_trace_live_steps: u64,
    /// The growth limiter counts work, not iterations (`GROWTH_IN_WORK_DEFAULT`; 0 = iterations).
    pub growth_in_work: u64,
    /// A cheap GPU-timed pin pass lets the next grow by the band lane (`PIN_GROWTH_LANE_DEFAULT`).
    pub pin_growth_lane: u64,
    /// Floatexp measured before a dive reaches it (`PRE_SWITCH_PROBE_DEFAULT`; 0 = off).
    pub pre_switch_probe: u64,
    /// The start-up speed probe (`STARTUP_PROBE_DEFAULT`; 0 = off, 1 = a card the calibration table
    /// has no entry for, its reading saved per power state, 2 = every card, always measured).
    pub startup_probe: u64,
    /// The df32 perturbation band renders floatexp, BLA as configured (`BAND_FLOATEXP_DEFAULT`;
    /// 0 = df32, 1 = floatexp).
    pub band_floatexp: u64,
    /// A settled mode-2 walk runs step-bounded passes (`WALK_STEPS_DEFAULT`; 0 = iteration windows).
    pub walk_steps: u64,
    /// A settled mode-2 walk charges the pixels still running (`CHUNK_CHARGE_DEFAULT`; 0 = off).
    pub chunk_charge: u64,
    /// Test hook: deterministic uneven settled-walk windows (`CHUNK_SHUFFLE_DEFAULT`; 0 = off).
    pub chunk_shuffle: u64,
    /// Motion refreshes on the second graphics card (`WORKER_MOTION_DEFAULT`; 0 = off, 1 = on).
    pub worker_motion: u64,
    /// Experiment: this card yields to any recent frame of the second card's (`WORKER_YIELD_DEFAULT`).
    pub worker_yield: u64,
    /// A deep view redraws while a custom formula's values change, as far as it is built
    /// (`VALUE_REFRESH_DEFAULT`; 0 = off, 1 = stages 1 and 2, 2 = stage 3 too).
    pub value_refresh: u64,
    /// For tests: the longest side a value refresh may have, px (`VALUE_REFRESH_SIDE_DEFAULT`; 0 = no
    /// limit).
    pub value_side: u64,
    /// For tests: a value pass that took this long or longer, ms, stops value refreshes until the
    /// view is still (`VALUE_CUT_OUT_MS_DEFAULT`).
    pub value_cut_out_ms: f64,
    /// The wall each of the second card's walk passes is sized for, ms (`WORKER_PASS_MS_DEFAULT`).
    pub worker_pass_ms: f64,
    /// How far past the view the autopilot's first Misiurewicz stage solves, octaves
    /// (`MISI_FIRST_STAGE_OCT_DEFAULT`).
    pub misi_first_stage_oct: f64,
    /// The share of one pin pass a pass across several bands may take (`PIN_BAND_SPAN_DEFAULT`;
    /// 0 = off).
    pub pin_band_span: f64,
    /// A span is bounded by its bands' measured costs, not their licenses (`PIN_SPAN_PRICED_DEFAULT`;
    /// 0 = by licenses).
    pub pin_span_priced: u64,
    /// Live iterate timers that may be armed at once (`TIMER_SLOTS_DEFAULT`; 1 = one, as before).
    pub timer_slots: u64,
    /// A reactive reference build overtaken while it ran is dropped (`REF_OVERTAKEN_DROP_DEFAULT`;
    /// 0 = installed, as before).
    pub ref_overtaken_drop: u64,
    /// The settled walk's pass is released by its GPU completion (`WALK_SERIALIZE_DEFAULT`; 0 = by
    /// a quick frame, as before).
    pub walk_serialize: u64,
    /// The settled walk enters the view's escape-onset region under that region's own license
    /// (`WALK_ONSET_DEFAULT`; 0 = under the octave bands' licenses alone, as before).
    pub walk_onset: u64,
    /// The on-settle supersampling stops after this much wall time, ms, once it holds
    /// `ACCUM_MIN_SAMPLES` (`ACCUM_TIME_CAP_MS_DEFAULT`; 0 = only the sample count ends it).
    pub accum_time_cap_ms: u64,
    /// The widest piece of a strip a zoom video's assembly window holds, texels
    /// (`ASSEMBLE_PIECE_MAX_DEFAULT`; 0 = the card's texture limit).
    pub assemble_piece_max: u64,
    /// BLA per-step linear tolerance. The one non-frame-cost member, and it is here rather than in a
    /// second override channel because duplicating the machinery for a single value would be worse.
    /// See the note above on what earns a place in this set.
    pub bla_eps: f64,
}

impl Default for Cost {
    fn default() -> Self {
        Self {
            tdr_budget_ms: TDR_BUDGET_MS_DEFAULT,
            tdr_explicit_budget_ms: TDR_EXPLICIT_BUDGET_MS_DEFAULT,
            tdr_latency_accept_ms: TDR_LATENCY_ACCEPT_MS_DEFAULT,
            tdr_grow_max: TDR_GROW_MAX_DEFAULT,
            tdr_shrink_max: TDR_SHRINK_MAX_DEFAULT,
            tdr_lethal_ms: TDR_LETHAL_MS_DEFAULT,
            record_cost_ppm: RECORD_COST_PPM_DEFAULT,
            reuse_max_wraps: REUSE_MAX_WRAPS_DEFAULT,
            tdr_bootstrap_steps: TDR_BOOTSTRAP_STEPS_DEFAULT,
            tdr_bootstrap_ms: TDR_BOOTSTRAP_MS_DEFAULT,
            mode_rate_unknown_margin: MODE_RATE_UNKNOWN_MARGIN_DEFAULT,
            tdr_min_steps: TDR_MIN_STEPS_DEFAULT,
            tdr_steps_ceil: TDR_STEPS_CEIL_DEFAULT,
            explicit_steps_ceil: EXPLICIT_STEPS_CEIL_DEFAULT,
            motion_unpriced_max: MOTION_UNPRICED_MAX_DEFAULT,
            explicit_dispatch_cap: EXPLICIT_DISPATCH_CAP_DEFAULT,
            tdr_max_tiles: TDR_MAX_TILES_DEFAULT,
            tdr_tiles_ceil: TDR_TILES_CEIL_DEFAULT,
            pass_fixed_ms: PASS_FIXED_MS_DEFAULT,
            motion_need_quantile: MOTION_NEED_QUANTILE_DEFAULT,
            motion_need_source: MOTION_NEED_SOURCE_DEFAULT,
            norm_top_quantile: NORM_TOP_QUANTILE_DEFAULT,
            reading_pool: READING_POOL_DEFAULT,
            dead_man: DEAD_MAN_DEFAULT,
            dispatch_ceiling: DISPATCH_CEILING_DEFAULT,
            settle_serialize: SETTLE_SERIALIZE_DEFAULT,
            admission: ADMISSION_DEFAULT,
            pin_timeout_scaled: PIN_TIMEOUT_SCALED_DEFAULT,
            tail_df32: TAIL_DF32_DEFAULT,
            cycle_check: CYCLE_CHECK_DEFAULT,
            cycle_stop: CYCLE_STOP_DEFAULT,
            gbuffer_deep: GBUFFER_DEEP_DEFAULT,
            honest_step: HONEST_STEP_DEFAULT,
            export_poll_ms: EXPORT_POLL_MS_DEFAULT,
            ref_overlap: REF_OVERLAP_DEFAULT,
            early_ref: EARLY_REF_DEFAULT,
            tile_occupancy: TILE_OCCUPANCY_DEFAULT,
            live_refresh: LIVE_REFRESH_DEFAULT,
            orbit_len_cap: ORBIT_LEN_CAP_DEFAULT,
            renorm: RENORM_DEFAULT,
            tile_pack: TILE_PACK_DEFAULT,
            renorm_bla: RENORM_BLA_DEFAULT,
            orbit_schedule: ORBIT_SCHEDULE_DEFAULT,
            nucleus_ref: NUCLEUS_REF_DEFAULT,
            nucleus_ref_live: NUCLEUS_REF_LIVE_DEFAULT,
            sa_trace: SA_TRACE_DEFAULT,
            sa_trace_live_steps: SA_TRACE_LIVE_STEPS_DEFAULT,
            growth_in_work: GROWTH_IN_WORK_DEFAULT,
            pin_growth_lane: PIN_GROWTH_LANE_DEFAULT,
            pre_switch_probe: PRE_SWITCH_PROBE_DEFAULT,
            startup_probe: STARTUP_PROBE_DEFAULT,
            band_floatexp: BAND_FLOATEXP_DEFAULT,
            walk_steps: WALK_STEPS_DEFAULT,
            chunk_charge: CHUNK_CHARGE_DEFAULT,
            chunk_shuffle: CHUNK_SHUFFLE_DEFAULT,
            worker_motion: WORKER_MOTION_DEFAULT,
            worker_yield: WORKER_YIELD_DEFAULT,
            value_refresh: VALUE_REFRESH_DEFAULT,
            value_side: VALUE_REFRESH_SIDE_DEFAULT,
            value_cut_out_ms: VALUE_CUT_OUT_MS_DEFAULT,
            worker_pass_ms: WORKER_PASS_MS_DEFAULT,
            misi_first_stage_oct: MISI_FIRST_STAGE_OCT_DEFAULT,
            pin_band_span: PIN_BAND_SPAN_DEFAULT,
            pin_span_priced: PIN_SPAN_PRICED_DEFAULT,
            timer_slots: TIMER_SLOTS_DEFAULT,
            ref_overtaken_drop: REF_OVERTAKEN_DROP_DEFAULT,
            walk_serialize: WALK_SERIALIZE_DEFAULT,
            walk_onset: WALK_ONSET_DEFAULT,
            accum_time_cap_ms: ACCUM_TIME_CAP_MS_DEFAULT,
            assemble_piece_max: ASSEMBLE_PIECE_MAX_DEFAULT,
            bla_eps: BLA_EPS,
        }
    }
}

static ACTIVE: OnceLock<Cost> = OnceLock::new();
static APPLIED: OnceLock<Vec<String>> = OnceLock::new();

/// The frame-cost tunables in force. Defaults unless `apply_overrides` ran with something.
#[inline]
pub(crate) fn cost() -> &'static Cost {
    ACTIVE.get_or_init(Cost::default)
}

/// One line for logs and crash reports. `stock` is the normal answer, and it is printed rather
/// than omitted on purpose: a crash report that says nothing about tunables cannot be told apart
/// from one written by a build that did not have this mechanism.
pub(crate) fn status_line() -> String {
    let mut parts = Vec::new();
    if let Some(v) = APPLIED.get().filter(|v| !v.is_empty()) {
        parts.push(format!("{} OVERRIDE(S) — {}", v.len(), v.join(", ")));
    }
    for (name, value) in instruments() {
        parts.push(format!("INSTRUMENT {name}={value}"));
    }
    if parts.is_empty() {
        "stock".to_string()
    } else {
        parts.join("; ")
    }
}

/// Was `--set NAME=...` given for this tunable? For values whose stock source is not the constant
/// (`PASS_FIXED_MS` is calibrated per adapter, `calibration::pass_fixed_ms`): an override must
/// still win, so the reader has to know one was made.
pub(crate) fn overridden(name: &str) -> bool {
    APPLIED
        .get()
        .is_some_and(|v| v.iter().any(|s| s.split(' ').next() == Some(name)))
}

/// Are the tunables stock? The gates assert this: a self-test or benchmark run under an override
/// has measured a build nobody ships. So has one with a diagnostic INSTRUMENT armed.
pub(crate) fn is_stock() -> bool {
    APPLIED.get().is_none_or(|v| v.is_empty()) && instruments().is_empty()
}

// ----------------------------------------------------------------------------
// The live G-buffer's share of the card's memory
// ----------------------------------------------------------------------------

/// ⭐⭐**THE LIVE VIEWS' G-BUFFERS MAY HOLD AT MOST 1/`LIVE_GBUFFER_VRAM_DIVISOR` OF THE CARD'S
/// MEMORY AT REST** (`render::live_ss_cap`), split evenly between the panes of a dual view.
///
/// A live view's iteration and statistics targets are `LIVE_GBUFFER_TEXEL_BYTES` a texel, and a
/// texel is a pixel times ss². Nothing bounded that but the device's largest texture side, so the
/// user's dual view on a 5048-pixel-wide window (2026-11-20, a 10 GB RTX 3080, AA 4×) held
/// 2638×2060 and 1937×2060 panes at ss 4: 4.5 GiB of G-buffer at rest, and as much again whenever
/// a present-gated compose snapshots it (`hold_copy`) or a resize seeds a new pair from the old.
/// Beside the desktop, Photoshop and a second device on the same card, that spilled into system
/// memory, and the session ran out of it (peak 33 GB) as a budget cut redrew both panes.
///
/// A third keeps the resting G-buffer at a third of the card, so a snapshot or a seed on top of it
/// still fits beside everything else the card is drawing. On that 3080 it gives the dual view ss 3
/// (2.7 GB), a single 4K view ss 3 and a single 1920×1200 view its full ss 4. The quality a lower ss
/// gives up, the settle's progressive supersampling recovers at the panel's own resolution.
pub(crate) const LIVE_GBUFFER_VRAM_DIVISOR: u64 = 3;
/// Bytes a live G-buffer texel holds: the iteration and statistics targets, `Rgba32Float` each.
pub(crate) const LIVE_GBUFFER_TEXEL_BYTES: u64 = 32;
/// The memory a card whose size cannot be read is taken to have (`sysinfo::gpu_vram_bytes` 0).
pub(crate) const LIVE_GBUFFER_UNKNOWN_VRAM_MB: u64 = 4096;

/// The diagnostic instruments, each armed by an environment variable (design §6.7). Every one
/// deliberately perturbs the live path to put it in a regime that has killed devices, so a run
/// with one armed has — like an override — measured a build nobody ships, and says so in
/// [`status_line`] (hence in the frame record's header, the self-test and `--recordtest`).
pub(crate) const INSTRUMENTS: &[&str] = &[
    "FRACTADYNE_REF_ESCAPE_AT",
    "FRACTADYNE_BLA_DROP_FRAMES",
    "FRACTADYNE_PASS_CLOCK",
    "FRACTADYNE_SEED_BUDGET",
    // The wall-clock dead-man fires on frame N (`Perf::dead_man_at`), to reproduce what it leaves.
    "FRACTADYNE_DEAD_MAN_AT",
    // Frame N's view gets a NaN scale, as three field sessions' did, so `FractadyneApp::view_guard`
    // and `--logcheck`'s `unusable-view` rule can be seen to fire (W8's meta-gate arm).
    "FRACTADYNE_POISON_VIEW_AT",
    // A render-farm client sends its first N frames corrupted, so `--farmtest` can prove the
    // controller's verification catches them (`farm::client::CORRUPT_INSTRUMENT`).
    "FRACTADYNE_FARM_CORRUPT_FRAMES",
    // Start-up's shader worker waits N ms first, as after an update, when the driver's cache is cold
    // (`startup_shaders::SLOW_INSTRUMENT`).
    "FRACTADYNE_SLOW_STARTUP_SHADERS_MS",
    // A render-farm client with `--when-idle` counts as in use for the first N seconds of its first
    // frame, so `--farmtest` can prove the frame goes back to the farm (`farm::client::IN_USE_INSTRUMENT`).
    "FRACTADYNE_FARM_IN_USE_FOR",
    // The autopilot's staged Misiurewicz solve fails stage N, so the dive's handling of a failed
    // refinement can be run (`autopilot::run_misi_stages`).
    "FRACTADYNE_MISI_FAIL_STAGE",
    // Any value > 0: the live view colors every frame again instead of keeping a still frame's
    // colored picture (`MandelbrotParams::color_keep`), for an A/B of the GPU load on a still view.
    "FRACTADYNE_NO_COLOR_KEEP",
];

/// The armed instruments and their values: set, parseable and non-zero. Read once — they are
/// consulted per frame.
/// Whether the fault-injection and test instruments are honored: `FRACTADYNE_DEV=1` in the
/// environment (the harnesses that use them set it when they spawn the app). A shipped binary
/// otherwise ignores a crash-on-demand, a poisoned view or corrupted farm frames asked for by
/// whatever set its environment (hygiene stage 6, SEC-09). `FRACTADYNE_CONFIG_DIR`,
/// `FRACTADYNE_LOG_DIR` and `FRACTADYNE_LANG_DIR` are not instruments and stay as they are.
/// An environment value parsed as `T`, or `default` when the variable is absent; a value that is
/// present but unreadable is LOGGED and falls back too, where it used to fall back in silence
/// (hygiene stage 6, APP-10: `FRACTADYNE_ACCUM_TARGET=24x` rendered 24 samples and said nothing).
pub(crate) fn env_parse<T: std::str::FromStr>(name: &str, default: T) -> T {
    match std::env::var(name) {
        Ok(s) => s.trim().parse::<T>().unwrap_or_else(|_| {
            crate::diag::log_line("env", &format!("{name}={s:?} is not readable as a value; using the default"));
            default
        }),
        Err(_) => default,
    }
}

pub(crate) fn dev_knobs() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("FRACTADYNE_DEV").is_some_and(|v| v == "1"))
}

pub(crate) fn instruments() -> &'static [(&'static str, u32)] {
    static ARMED: OnceLock<Vec<(&'static str, u32)>> = OnceLock::new();
    ARMED.get_or_init(|| {
        if !dev_knobs() {
            return Vec::new();
        }
        INSTRUMENTS
            .iter()
            .filter_map(|name| {
                std::env::var(name)
                    .ok()
                    .and_then(|s| s.trim().parse::<u32>().ok())
                    .filter(|v| *v > 0)
                    .map(|v| (*name, v))
            })
            .collect()
    })
}

/// One instrument's value, 0 when it is not armed.
pub(crate) fn instrument(name: &str) -> u32 {
    instruments().iter().find(|(n, _)| *n == name).map_or(0, |(_, v)| *v)
}

/// One `--set` arm: the knob's field set from the parsed value, the former value returned as the
/// `was` text (hygiene stage 4b, APP-12: about 190 arms wrote these five tokens out by hand).
macro_rules! knob {
    ($c:ident . $f:ident, $parse:ident) => {{
        let p = $c.$f;
        $c.$f = $parse()?;
        p.to_string()
    }};
}

/// Apply `NAME=VALUE` pairs collected from `--set`. Call ONCE, before anything renders.
///
/// Errors are fatal by design — a typo'd knob that silently did nothing would send a diagnosis
/// chasing a change that never happened. Values must be finite and positive; beyond that the
/// ranges are deliberately generous, because the point of the mechanism is to reach values the
/// shipped defaults refuse (including dangerous ones: setting a 3-second budget to reproduce a
/// device loss on purpose is a legitimate use, and the log line says so).
pub(crate) fn apply_overrides(pairs: &[(String, String)]) -> Result<(), String> {
    let mut c = Cost::default();
    let mut applied = Vec::new();
    for (name, raw) in pairs {
        let key = name.to_ascii_uppercase();
        let f = || -> Result<f64, String> {
            raw.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v > 0.0)
                .ok_or_else(|| format!("--set {key}: '{raw}' is not a positive finite number"))
        };
        let u = || -> Result<u64, String> {
            raw.parse::<u64>()
                .ok()
                .filter(|v| *v > 0)
                .ok_or_else(|| format!("--set {key}: '{raw}' is not a positive integer"))
        };
        let was: String = match key.as_str() {
            "TDR_BUDGET_MS" => knob!(c.tdr_budget_ms, f),
            "TDR_EXPLICIT_BUDGET_MS" => knob!(c.tdr_explicit_budget_ms, f),
            "TDR_LATENCY_ACCEPT_MS" => knob!(c.tdr_latency_accept_ms, f),
            "TDR_GROW_MAX" => knob!(c.tdr_grow_max, f),
            "TDR_SHRINK_MAX" => knob!(c.tdr_shrink_max, f),
            "TDR_LETHAL_MS" => knob!(c.tdr_lethal_ms, f),
            "REUSE_MAX_WRAPS" => {
                let p = c.reuse_max_wraps;
                let v = f()?;
                // 0 is off; a positive value is how many times the ask may run past an escaped
                // orbit's end. Below 1 would refuse an escaped orbit the ask does not even reach.
                if !(v == 0.0 || v >= 1.0) {
                    return Err(format!("--set REUSE_MAX_WRAPS: '{raw}' is not 0 (off) or a wrap count of at least 1"));
                }
                c.reuse_max_wraps = v;
                p.to_string()
            }
            "RECORD_COST_PPM" => {
                let p = c.record_cost_ppm;
                let v = f()?;
                if !(v > 0.0) {
                    return Err(format!("--set RECORD_COST_PPM: '{raw}' is not a positive share (parts per million of a 60 Hz frame)"));
                }
                c.record_cost_ppm = v;
                p.to_string()
            }
            "BLA_EPS" => {
                let p = c.bla_eps;
                let v = f()?;
                // A non-positive tolerance makes every BLA radius zero (no skip ever taken, silently
                // ~5x slower at depth); >= 1 makes them absurdly permissive and the render wrong.
                // Both are refusals rather than clamps: a debug knob that quietly means something
                // else than what was typed is how a measurement gets misattributed.
                if !(v > 0.0 && v < 1.0) {
                    return Err(format!("--set BLA_EPS={v}: must be in (0, 1)"));
                }
                c.bla_eps = v;
                p.to_string()
            }
            "TDR_BOOTSTRAP_STEPS" => knob!(c.tdr_bootstrap_steps, u),
            "TDR_BOOTSTRAP_MS" => knob!(c.tdr_bootstrap_ms, f),
            "MODE_RATE_UNKNOWN_MARGIN" => knob!(c.mode_rate_unknown_margin, f),
            "TDR_MIN_STEPS" => knob!(c.tdr_min_steps, u),
            "TDR_STEPS_CEIL" => knob!(c.tdr_steps_ceil, u),
            "EXPLICIT_STEPS_CEIL" => knob!(c.explicit_steps_ceil, u),
            "MOTION_UNPRICED_MAX" => knob!(c.motion_unpriced_max, u),
            "EXPLICIT_DISPATCH_CAP" => knob!(c.explicit_dispatch_cap, u),
            "TDR_MAX_TILES" => knob!(c.tdr_max_tiles, u),
            "TDR_TILES_CEIL" => knob!(c.tdr_tiles_ceil, u),
            "PASS_FIXED_MS" => {
                let p = c.pass_fixed_ms;
                // The one tunable where 0 is a real value — "off", the proportional price — since
                // the default is on and an A/B needs its control.
                let v = raw
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .ok_or_else(|| format!("--set PASS_FIXED_MS: '{raw}' is not a non-negative number"))?;
                // At or above the pass target there is no variable time left to size a pass in.
                if v >= MOTION_PASS_MS {
                    return Err(format!("--set PASS_FIXED_MS={v}: must be below MOTION_PASS_MS ({MOTION_PASS_MS} ms)"));
                }
                c.pass_fixed_ms = v;
                p.to_string()
            }
            "READING_POOL" => {
                let p = c.reading_pool;
                c.reading_pool = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set READING_POOL: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "DEAD_MAN" => {
                let p = c.dead_man;
                c.dead_man = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set DEAD_MAN: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "DISPATCH_CEILING" => {
                let p = c.dispatch_ceiling;
                c.dispatch_ceiling = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set DISPATCH_CEILING: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "SETTLE_SERIALIZE" => {
                let p = c.settle_serialize;
                c.settle_serialize = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set SETTLE_SERIALIZE: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "PIN_TIMEOUT_SCALED" => {
                let p = c.pin_timeout_scaled;
                c.pin_timeout_scaled = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set PIN_TIMEOUT_SCALED: '{raw}' is not 0 (flat) or 1 (scaled)")),
                };
                p.to_string()
            }
            "ADMISSION" => {
                let p = c.admission;
                c.admission = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set ADMISSION: '{raw}' is not 0 (recorded only) or 1 (on)")),
                };
                p.to_string()
            }
            "SA_TRACE" => {
                let p = c.sa_trace;
                c.sa_trace = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set SA_TRACE: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "ORBIT_SCHEDULE" => {
                let p = c.orbit_schedule;
                c.orbit_schedule = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set ORBIT_SCHEDULE: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "NUCLEUS_REF" => {
                let p = c.nucleus_ref;
                c.nucleus_ref = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set NUCLEUS_REF: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "NUCLEUS_REF_LIVE" => {
                let p = c.nucleus_ref_live;
                c.nucleus_ref_live = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set NUCLEUS_REF_LIVE: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "RENORM_BLA" => {
                let p = c.renorm_bla;
                c.renorm_bla = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set RENORM_BLA: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "CHUNK_CHARGE" => {
                let p = c.chunk_charge;
                c.chunk_charge = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set CHUNK_CHARGE: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "CHUNK_SHUFFLE" => {
                let p = c.chunk_shuffle;
                c.chunk_shuffle = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set CHUNK_SHUFFLE: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "WORKER_PASS_MS" => {
                let p = c.worker_pass_ms;
                c.worker_pass_ms = raw
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && (1.0..=400.0).contains(v))
                    .ok_or_else(|| format!("--set WORKER_PASS_MS: '{raw}' is not a number of ms from 1 to 400"))?;
                p.to_string()
            }
            "MISI_FIRST_STAGE_OCT" => {
                let p = c.misi_first_stage_oct;
                c.misi_first_stage_oct = raw
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && (1.0..=100_000.0).contains(v))
                    .ok_or_else(|| format!("--set MISI_FIRST_STAGE_OCT: '{raw}' is not a number of octaves from 1 to 100000"))?;
                p.to_string()
            }
            "STARTUP_PROBE" => {
                let p = c.startup_probe;
                c.startup_probe = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    "2" => 2,
                    _ => {
                        return Err(format!(
                            "--set STARTUP_PROBE: '{raw}' is not 0 (off), 1 (uncalibrated cards) or 2 (every card)"
                        ))
                    }
                };
                p.to_string()
            }
            "PRE_SWITCH_PROBE" => {
                let p = c.pre_switch_probe;
                c.pre_switch_probe = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set PRE_SWITCH_PROBE: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "BAND_FLOATEXP" => {
                let p = c.band_floatexp;
                c.band_floatexp = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set BAND_FLOATEXP: '{raw}' is not 0 (df32) or 1 (floatexp)")),
                };
                p.to_string()
            }
            "WALK_STEPS" => {
                let p = c.walk_steps;
                c.walk_steps = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set WALK_STEPS: '{raw}' is not 0 (iteration windows) or 1 (step-bounded)")),
                };
                p.to_string()
            }
            "GROWTH_IN_WORK" => {
                let p = c.growth_in_work;
                c.growth_in_work = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set GROWTH_IN_WORK: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "PIN_GROWTH_LANE" => {
                let p = c.pin_growth_lane;
                c.pin_growth_lane = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set PIN_GROWTH_LANE: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "SA_TRACE_LIVE_STEPS" => {
                let p = c.sa_trace_live_steps;
                c.sa_trace_live_steps = raw
                    .parse::<u64>()
                    .ok()
                    .filter(|v| *v <= u64::from(u32::MAX))
                    .ok_or_else(|| format!("--set SA_TRACE_LIVE_STEPS: '{raw}' is not a step count (0 = off)"))?;
                p.to_string()
            }
            "REF_OVERTAKEN_DROP" => {
                let p = c.ref_overtaken_drop;
                c.ref_overtaken_drop = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set REF_OVERTAKEN_DROP: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "WALK_SERIALIZE" => {
                let p = c.walk_serialize;
                c.walk_serialize = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set WALK_SERIALIZE: '{raw}' is not 0 (a quick frame) or 1 (completion)")),
                };
                p.to_string()
            }
            "WALK_ONSET" => {
                let p = c.walk_onset;
                c.walk_onset = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set WALK_ONSET: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "ASSEMBLE_PIECE_MAX" => {
                let p = c.assemble_piece_max;
                c.assemble_piece_max = match raw.parse::<u64>() {
                    Ok(v) if v == 0 || (16..=u32::MAX as u64).contains(&v) => v,
                    _ => return Err(format!("--set ASSEMBLE_PIECE_MAX: '{raw}' is not a width in texels of at least 16 (0 = the card's limit)")),
                };
                p.to_string()
            }
            "ACCUM_TIME_CAP_MS" => {
                let p = c.accum_time_cap_ms;
                c.accum_time_cap_ms = raw
                    .parse::<u64>()
                    .ok()
                    .ok_or_else(|| format!("--set ACCUM_TIME_CAP_MS: '{raw}' is not a time in ms (0 = off)"))?;
                p.to_string()
            }
            "TIMER_SLOTS" => {
                let p = c.timer_slots;
                c.timer_slots = raw
                    .parse::<u64>()
                    .ok()
                    .filter(|n| (1..=fractadyne_gpu::TIMER_RING as u64).contains(n))
                    .ok_or_else(|| format!("--set TIMER_SLOTS: '{raw}' is not a count of timers from 1 to {}", fractadyne_gpu::TIMER_RING))?;
                p.to_string()
            }
            "PIN_SPAN_PRICED" => {
                let p = c.pin_span_priced;
                c.pin_span_priced = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set PIN_SPAN_PRICED: '{raw}' is not 0 (by licenses) or 1 (by costs)")),
                };
                p.to_string()
            }
            "PIN_BAND_SPAN" => {
                let p = c.pin_band_span;
                c.pin_band_span = raw
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                    .ok_or_else(|| format!("--set PIN_BAND_SPAN: '{raw}' is not a share of a pass from 0 (off) to 1"))?;
                p.to_string()
            }
            "VALUE_REFRESH" => {
                let p = c.value_refresh;
                c.value_refresh = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    "2" => 2,
                    _ => return Err(format!("--set VALUE_REFRESH: '{raw}' is not 0 (off), 1 (stages 1 and 2) or 2 (stage 3 too)")),
                };
                p.to_string()
            }
            "VALUE_REFRESH_SIDE" => {
                let p = c.value_side;
                c.value_side = raw
                    .parse::<u64>()
                    .ok()
                    .filter(|v| *v == 0 || (16..=16_384).contains(v))
                    .ok_or_else(|| format!("--set VALUE_REFRESH_SIDE: '{raw}' is not 0 (no limit) or a side of 16 to 16384 px"))?;
                p.to_string()
            }
            "VALUE_CUT_OUT_MS" => {
                let p = c.value_cut_out_ms;
                c.value_cut_out_ms = raw
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && (0.0..=1000.0).contains(v))
                    .ok_or_else(|| format!("--set VALUE_CUT_OUT_MS: '{raw}' is not a number of ms from 0 to 1000"))?;
                p.to_string()
            }
            "WORKER_YIELD" => {
                let p = c.worker_yield;
                c.worker_yield = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set WORKER_YIELD: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "WORKER_MOTION" => {
                let p = c.worker_motion;
                c.worker_motion = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set WORKER_MOTION: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "TILE_PACK" => {
                let p = c.tile_pack;
                c.tile_pack = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set TILE_PACK: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "RENORM" => {
                let p = c.renorm;
                c.renorm = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set RENORM: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "TAIL_DF32" => {
                let p = c.tail_df32;
                c.tail_df32 = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set TAIL_DF32: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "CYCLE_CHECK" => {
                let p = c.cycle_check;
                c.cycle_check = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set CYCLE_CHECK: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "CYCLE_STOP" => {
                let p = c.cycle_stop;
                c.cycle_stop = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => {
                        return Err(format!(
                            "--set CYCLE_STOP: '{raw}' is not 0 (off) or 1 (on)"
                        ))
                    }
                };
                p.to_string()
            }
            "GBUFFER_DEEP" => {
                let p = c.gbuffer_deep;
                c.gbuffer_deep = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set GBUFFER_DEEP: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "HONEST_STEP" => {
                let p = c.honest_step;
                c.honest_step = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set HONEST_STEP: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "EXPORT_POLL_MS" => {
                let p = c.export_poll_ms;
                c.export_poll_ms = raw
                    .parse::<u64>()
                    .ok()
                    .filter(|v| *v <= 1000)
                    .ok_or_else(|| format!("--set EXPORT_POLL_MS: '{raw}' is not a number of ms from 0 (every frame) to 1000"))?;
                p.to_string()
            }
            "REF_OVERLAP" => {
                let p = c.ref_overlap;
                c.ref_overlap = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set REF_OVERLAP: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "EARLY_REF" => {
                let p = c.early_ref;
                c.early_ref = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set EARLY_REF: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "TILE_OCCUPANCY" => {
                let p = c.tile_occupancy;
                c.tile_occupancy = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set TILE_OCCUPANCY: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "LIVE_REFRESH" => {
                let p = c.live_refresh;
                c.live_refresh = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set LIVE_REFRESH: '{raw}' is not 0 (off) or 1 (on)")),
                };
                p.to_string()
            }
            "ORBIT_LEN_CAP" => {
                let p = c.orbit_len_cap;
                c.orbit_len_cap = parse_orbit_len_cap(raw)?;
                p.to_string()
            }
            "NORM_TOP_QUANTILE" => {
                let p = c.norm_top_quantile;
                let v = f()?;
                if !(v > 0.0 && v <= 1.0) {
                    return Err(format!("--set NORM_TOP_QUANTILE={v}: a fraction above 0, at most 1 (1 = the top of the range)"));
                }
                c.norm_top_quantile = v;
                p.to_string()
            }
            "MOTION_NEED_QUANTILE" => {
                let p = c.motion_need_quantile;
                let v = f()?;
                if v > 1.0 {
                    return Err(format!("--set MOTION_NEED_QUANTILE={v}: a fraction, at most 1 (1 = the whole picture)"));
                }
                c.motion_need_quantile = v;
                p.to_string()
            }
            "MOTION_NEED_SOURCE" => {
                let p = c.motion_need_source;
                c.motion_need_source = match raw.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(format!("--set MOTION_NEED_SOURCE: '{raw}' is not 0 (the palette window) or 1 (the last complete walk)")),
                };
                p.to_string()
            }
            _ => return Err(format!("--set {key}: not an overridable tunable ({})", OVERRIDABLE)),
        };
        applied.push(format!("{key} {was} → {raw}"));
    }
    // The floor must stay under the ceiling whatever was typed, or the clamp in `budget_step`
    // panics on an inverted range — a debugging tool that crashes the app is not one.
    if c.tdr_min_steps > c.tdr_steps_ceil || c.tdr_min_steps > c.explicit_steps_ceil {
        return Err("--set: TDR_MIN_STEPS must not exceed TDR_STEPS_CEIL / EXPLICIT_STEPS_CEIL"
            .to_string());
    }
    if c.tdr_max_tiles > c.tdr_tiles_ceil {
        return Err("--set: TDR_MAX_TILES must not exceed TDR_TILES_CEIL".to_string());
    }
    // Zero would clamp every motion frame to the bootstrap forever — an app that looks broken is
    // not a diagnostic setting. To disable the gate for a bisection, set it large (e.g. 999).
    if c.motion_unpriced_max == 0 {
        return Err("--set: MOTION_UNPRICED_MAX must be at least 1 (use a large value to disable)"
            .to_string());
    }
    let _ = ACTIVE.set(c);
    let _ = APPLIED.set(applied);
    Ok(())
}

/// The names `--set` accepts, for the error message and `--help`.
pub(crate) const OVERRIDABLE: &str = "TDR_BUDGET_MS, TDR_EXPLICIT_BUDGET_MS, \
    TDR_LATENCY_ACCEPT_MS, TDR_GROW_MAX, TDR_SHRINK_MAX, TDR_LETHAL_MS, TDR_BOOTSTRAP_STEPS, \
    TDR_BOOTSTRAP_MS, MOTION_UNPRICED_MAX, \
    MODE_RATE_UNKNOWN_MARGIN, TDR_MIN_STEPS, TDR_STEPS_CEIL, EXPLICIT_STEPS_CEIL, \
    EXPLICIT_DISPATCH_CAP, TDR_MAX_TILES, TDR_TILES_CEIL, BLA_EPS, PASS_FIXED_MS, MOTION_NEED_QUANTILE, MOTION_NEED_SOURCE, READING_POOL, \
    DEAD_MAN, DISPATCH_CEILING, SETTLE_SERIALIZE, ADMISSION, PIN_TIMEOUT_SCALED, TAIL_DF32, CYCLE_CHECK, CYCLE_STOP, HONEST_STEP, EXPORT_POLL_MS, REF_OVERLAP, EARLY_REF, TILE_OCCUPANCY, LIVE_REFRESH, \
    ORBIT_LEN_CAP, RENORM, TILE_PACK, RENORM_BLA, ORBIT_SCHEDULE, NUCLEUS_REF, NUCLEUS_REF_LIVE, SA_TRACE, CHUNK_CHARGE, \
    CHUNK_SHUFFLE, WORKER_MOTION, WORKER_YIELD, VALUE_REFRESH, VALUE_REFRESH_SIDE, VALUE_CUT_OUT_MS, WORKER_PASS_MS, MISI_FIRST_STAGE_OCT, RECORD_COST_PPM, REUSE_MAX_WRAPS, PIN_BAND_SPAN, REF_OVERTAKEN_DROP, SA_TRACE_LIVE_STEPS, GROWTH_IN_WORK, PIN_GROWTH_LANE, PRE_SWITCH_PROBE, STARTUP_PROBE, BAND_FLOATEXP, WALK_STEPS, PIN_SPAN_PRICED, TIMER_SLOTS, \
    WALK_SERIALIZE, WALK_ONSET, ACCUM_TIME_CAP_MS, NORM_TOP_QUANTILE, ASSEMBLE_PIECE_MAX";

#[cfg(test)]
#[path = "../tests/unit/tunables/override_tests.rs"]
mod override_tests;

// ----------------------------------------------------------------------------
// GPU watchdog: the frame-cost budget controller
// ----------------------------------------------------------------------------

/// GPU time a settled floatexp frame is aimed at. Short enough that the UI thread keeps pumping
/// messages between frames (Windows paints a window "Not Responding" after ~5 s), so an
/// unaffordable view degrades in resolution instead of hanging.
///
/// ⭐**900 → 400 on 2026-08-16, after the SECOND field device loss converged on the same band.**
/// The old value's claim to be "comfortably under the ~2 s GPU watchdog" was the whole problem: the
/// controller does not approach a target from below and stop, it CONVERGES on it, so a 900 ms
/// target means steady-state dispatches of ~900 ms — and this file already documents ~0.9 s as the
/// start of the lethal band (see `TDR_EXPLICIT_BUDGET_MS`, cut to 400 ms for exactly that reason
/// after three Event-153 losses). The auto regime was left at 900 on the reasoning that auto-iter
/// counts are the PREDICTABLE case. Two field reports on an RX 6800 XT refute that, by two
/// unrelated routes:
///
///  1. **2026-08-15, at a mode 0→2 crossover.** Growth ×1.5 off the opening guess produced a
///     1038 ms dispatch two frames after the switch; device lost on the next submit.
///  2. **2026-08-16, at a SETTLED tiled view 1770 frames from any switch** (zoom 3.4e38,
///     `settled=true`, `tile=true`). A reference install moved `ref_len` 181,313 → 195,520 — 8%
///     longer — and per-frame nominal cost jumped 27× to 7.546e11 against a converged
///     `budget=3.000e11`. With tiling that is ~2.5e11 per tile, which measured **1033 ms and
///     1026 ms** on that card. Two frames later the device was gone.
///
/// The routes differ; the destination does not. Both died at ~1030 ms, both were the controller
/// working as specified. A target is a promise about steady state, so the target itself has to sit
/// outside the lethal band — no amount of care on the approach fixes aiming at it.
///
/// 400 ms matches the explicit regime and keeps the >2× margin its comment argues for. ⚠It is now
/// EQUAL to `TDR_EXPLICIT_BUDGET_MS` rather than above it; the two regimes differ in how
/// predictable their cost is, but the hardware's lethal band does not care which regime asked, so
/// one common target is the honest expression of it. ⚠It also sits BELOW
/// `TDR_LATENCY_ACCEPT_MS` (600 ms), which brings the latency-floor guard in `budget_step` into the
/// auto regime for the first time — see that constant.
///
/// ⚠**Where the budget binds, this costs settled resolution**, and that is the point: a view that
/// cannot be drawn in 400 ms is drawn smaller instead of risking the device.
///
/// Measured, not assumed: `--livetest` came back **24/24, 0 drifted** — no re-blessing needed. At
/// its 480×270 the deep holds never approach the ceiling, so the target never binds there. ⚠Read
/// that as "the gate does not exercise this", NOT as "the change is free": the 2026-08-16 loss was
/// a **2247×1485** settled tiled frame, and no gate renders live at that size (design/torture-suite
/// G3). The resolution cost lands at full-window deep views, which is exactly where no automated
/// coverage currently exists.
pub(crate) const TDR_BUDGET_MS_DEFAULT: f64 = 400.0;

/// How many FULL-SIZE dispatches (>= 0.7x the learned budget — `budget_step`'s own
/// representativeness threshold) may sit in the GPU queue UNCOMPLETED (per
/// `Queue::on_submitted_work_done`) before motion frames stop
/// submitting more and dispatch at the rate-derived bootstrap instead.
///
/// The budget walk is sound per reading, but readings lag their dispatches by 2-3 frames, and the
/// budget is NOMINAL: a home sweep moves the nominal-to-real ratio ~5x, so a budget converged in
/// one regime prices fantasy in the next even when every reading is honest. Radeon autodive,
/// 2026-08-20 (`crash-1787263152-0`): the home turn stacked FIVE unpriced 6e10 dispatches
/// (frames 989-996, body ~0, outside ~500 ms each); the cliff made each 1.0-1.25 s real, and the
/// emergency retreat's first reading landed behind three more of them — the shape `budget_step`'s
/// retreat comment records as "it died after three".
///
/// ⚠Three, not two — two was MEASURED to sit INSIDE healthy pipelining: readings lag their
/// dispatches by 2-3 frames, so ordinary motion holds 2-3 unpriced dispatches at steady state,
/// and at max=2 one 3080 autodive engaged the gate 1,323 times — clamping (and logging) every
/// third frame of normal operation. Three clears the healthy latency and still caps the backlog
/// two under the observed five-deep kill. The settled walk needs none of this because it already
/// serializes (<= 1 unpriced pass, `CHUNK_DRAIN_DT_MS`).
pub(crate) const MOTION_UNPRICED_MAX_DEFAULT: u64 = 3;

/// Per-measurement budget change limits. Growth is capped well under 2× so the next frame cannot leap
/// from the target into the watchdog; shrink is allowed to halve at once.
///
/// The budget is retargeted by the measured-time RATIO, deliberately without modeling cost as
/// `steps ∝ time`. That model is false at deep interior views: every pixel runs the full iteration
/// count on a dependent chain, so a small frame is LATENCY-bound (~89.9k iterations ≈ 415 ms here no
/// matter how few pixels) and only becomes throughput-bound once it saturates GPU occupancy. Assuming
/// proportionality made the loop conclude a shrunk frame should be fast, and it drove the view to a
/// postage stamp trying to reach a target that no resolution could reach. A ratio search needs no such
/// assumption — it just walks toward whatever size actually measures near the target.
pub(crate) const TDR_GROW_MAX_DEFAULT: f64 = 1.5;

/// Most the budget may shrink on ONE reading. Bounded for the same reason growth is: the ratio
/// search should walk, not lurch, or it oscillates between a postage stamp and an unaffordable
/// frame. ⚠**Bypassed above `TDR_LETHAL_MS`** — see there; a cap on how fast you can retreat is a
/// liability once you are already standing in the fire.
pub(crate) const TDR_SHRINK_MAX_DEFAULT: f64 = 0.5;

/// ⭐The measured frame time at which the budget controller stops easing and retreats in ONE step.
///
/// This band has been prose in half a dozen comments in this file ("~0.9 s", "the lethal band")
/// since the first Event-153 losses; naming it makes it testable and overridable.
///
/// **Why a single-step retreat.** `TDR_SHRINK_MAX` caps a reading at ×0.5, which is right while
/// walking toward a target and actively harmful past this point. The 2026-08-16 device loss
/// (`reports/fractadyne-report.-2026-08-16a.txt`) measured **1033 ms** against a target that wanted
/// ×0.39; clamped to ×0.5 that needs two or more readings, readings are deferred ~2 frames, and
/// every frame in between is another ~1 s dispatch. **The device died after three.** The controller
/// was not mispricing after the first reading — it had already seen the danger and was retreating
/// too slowly to survive its own recovery.
///
/// Above this threshold the shrink uses the raw `target/ms` ratio, still floored by
/// `TDR_MIN_STEPS`. Overshooting into a frame that is too small is cheap and self-correcting
/// (the next reading grows it back at ×1.5); overshooting into the watchdog is not.
pub(crate) const TDR_LETHAL_MS_DEFAULT: f64 = 900.0;

/// `--recordtest`'s limit on the frame record's own cost: its p99 per-frame emit, as parts per
/// million of a 60 Hz frame (5,000 = the design's 0.5%, W1). A tunable only so that the meta-gate can
/// drive the cost check red for its own reason (`scripts/gate_selfcheck.py`); a run under it is not
/// stock, so it can never PASS.
pub(crate) const RECORD_COST_PPM_DEFAULT: f64 = 5000.0;

/// §5.8 REFERENCE FITNESS (W9; design/live-render-robustness.md): refuse to reuse an ESCAPED
/// reference — live or from the disk cache — when the iteration ask runs more than this many times
/// past its end, so a fresh pick replaces it. The 2026-09-21 field loss reused an orbit that escaped
/// at 655 against an ask of 4,627: 7.06 wraps, every pixel rebasing past the end ~7 times.
/// ⭐**0 = OFF, the default.** It changes which reference a view gets, so it flips on only when the
/// grand tour's reference-rebuild rate stays within 10% of beta.112, the goldens are byte-identical
/// and `--bench-matrix` shows no algorithmic drift.
pub(crate) const REUSE_MAX_WRAPS_DEFAULT: f64 = 0.0;

/// Cost of the very first frame in a mode, before any measurement exists — the OPENING GUESS, not a
/// floor. Everything above it is measured, not assumed.
///
/// ⚠**Its old claim, "a few ms even on a GPU orders of magnitude slower", is FALSE in the
/// floatexp / no-BLA regime, and believing it cost six device losses.** Measured 2026-08-09 on an
/// RTX 3080 at the three-spar dive, `mode=2` with `orbit_len=626` (an escaped reference so short
/// that BLA skips nothing and real cost tracks the nominal count instead of being a small fraction
/// of it): the old 4e8 value measured **~1070 ms**, over half the ~2 s driver watchdog on a
/// current discrete part and therefore NEGATIVE margin on anything slower. A nominal step is not a
/// fixed amount of work — that is the standing lesson of this file — so no constant expressed in
/// steps can be "a few ms" everywhere.
///
/// ⚠**Lowering it does not help and is not free — TRIED 4e8 → 1e8, REVERTED.** It did not prevent
/// the device loss (the run died anyway, at 69×54 and 9.86e7 steps), because the cost that kills is
/// not reachable by this constant — see the mode-2 throughput collapse in TODO.md. And it cost real
/// resolution: `--livetest` caught the `seahorse-2` checkpoint dropping **480×270 → 100×56**. The
/// guess is a starting point the controller climbs from at ×1.5 per reading, so starting 4× lower
/// costs ~4 frames of coarseness at every checkpoint that has not converged yet. See
/// `TDR_MIN_STEPS` for the change that does matter.
/// ⭐As of 2026-08-15 this is a CEILING on the opening guess, not the guess itself: `bootstrap_steps`
/// derives the guess from a measured per-step RATE and clamps it here. A card that has never been
/// measured still starts exactly where it always did; a card (or regime) measured to be slower
/// starts lower. See `TDR_BOOTSTRAP_MS` for why, and note that this is the fix the paragraph above
/// asks for by name — "no constant expressed in steps can be 'a few ms' everywhere" is a statement
/// that the guess must be denominated in TIME and converted with a rate.
/// ⭐As of 2026-11-18 it caps only the RATE-DERIVED guess: on a card with its own calibration entry,
/// in direct and df32, the opening is raised to `TDR_BOOTSTRAP_MS` at the card's WORST measured
/// per-step cost (`calibration::opening_for`) — the time-denominated guess this paragraph asks for,
/// converted with the one rate that is an upper bound on cost rather than an average of it. The
/// dead-man still retreats to the capped guess (`Perf::bootstrap_steps_measured`).
pub(crate) const TDR_BOOTSTRAP_STEPS_DEFAULT: u64 = 400_000_000;

/// ⭐Wall-clock the OPENING GUESS aims at, in ms. `bootstrap_steps` converts it to a nominal step
/// count with a measured per-step rate, which is the only way the guess can mean the same thing on
/// hardware and in regimes it was not calibrated on — the standing lesson recorded under
/// `TDR_BOOTSTRAP_STEPS`.
///
/// **The field report this comes from** (2026-08-15, RX 6800 XT / Vulkan, beta.104,
/// `reports/fractadyne-report-2026-08-15.txt`): a mode 0→2 switch at frame 4298 correctly reset the
/// budget to unmeasured; frame 4300 then dispatched **3.922e8** steps — the 4e8 guess — and two
/// frames later a ×1.5 growth to 6.000e8 measured **1038 ms** and lost the device. That is the same
/// ~1070 ms this file already records for 4e8 in `mode=2` with no BLA, reproduced on a second
/// vendor. `bla_skip=0` on both post-switch frames: immediately after the crossover there is no
/// valid BLA tree, so nominal steps ARE real cost.
///
/// 40 ms is deliberately the value that reproduces `TDR_BOOTSTRAP_STEPS` on the dev card in the
/// BLA-live regime, so the common path is unchanged: the derived guess only bites where the
/// measured rate is genuinely worse. ⚠It must stay far under `TDR_LATENCY_ACCEPT_MS` — an opening
/// dispatch is the one nobody has priced yet, and the whole point is that it cannot be the frame
/// that kills the device.
pub(crate) const TDR_BOOTSTRAP_MS_DEFAULT: f64 = 40.0;

/// ⭐Safety divisor for the FIRST entry into an arithmetic mode this device has never measured, when
/// the only rate available was earned in a different mode. Per-step cost is not comparable across
/// modes — the field report above measured mode 0 at ~8.6e7 steps/ms and mode 2 (no BLA) at
/// ~5.7e5, a ratio of about **152×** — so another mode's rate is an upper bound on speed, never an
/// estimate, and must be divided down before it sizes a dispatch.
///
/// 256 is one binary step past the single ratio ever measured, chosen asymmetrically on purpose:
/// being too conservative costs a few coarse frames while the controller re-climbs at ×1.5 (the
/// cost `TDR_BOOTSTRAP_STEPS` already documents for a low guess), while being too optimistic once
/// costs the device. The very first reading in the new mode replaces this estimate with a real one.
pub(crate) const MODE_RATE_UNKNOWN_MARGIN_DEFAULT: f64 = 256.0;

/// ⭐Absolute floor the measured budget may fall to. The clamp's lower bound used to be
/// `TDR_BOOTSTRAP_STEPS`, which meant **the controller could not shrink below the opening guess no
/// matter what it measured** — and where that guess is worth 780 ms rather than a few ms, the app
/// sat submitting ~0.8 s dispatches back to back during a fast dive, roughly 2× from the ~2 s
/// driver watchdog, in the one regime where cost is least predictable. Six device losses, each
/// matched 1:1 by an `nvlddmkm` Event 153, all within seconds of entering that regime; the last
/// one at `146x115  steps=4.598e8  budget=4.625e8` — the controller had grown the budget from the
/// bootstrap because a frame measured 780 ms against a 900 ms target, i.e. it was working exactly
/// as designed and the design had no way down.
///
/// A safety valve must be able to move in the direction of safety. 100× below the opening guess is
/// far enough to reach single-digit milliseconds in the worst regime measured, and the resolution
/// shrink's own 16×16 floor still bounds how small a frame can get.
pub(crate) const TDR_MIN_STEPS_DEFAULT: u64 = 4_000_000;

/// Nominal-step bound for EXPLICIT-count dispatches (auto-iter off) while the cost model is still
/// UNMEASURED. Three device losses in one release cycle shared the shape "controller converges
/// explicit-count dispatches toward the 900 ms target; ~0.9–1.3 s of unpreemptible fragment work
/// intermittently loses the device" (crash-1786499093 Direct, crash-1786506241 mode-0
/// rebase-grind, crash-1786538140 mode-2 settle tiles) — the `nvlddmkm` Event-153 marginality of
/// the beta.48 saga, reproduced at will. 2e10 nominal is ~60–200 ms real even with ZERO skip —
/// safely under any watchdog — which is exactly the guarantee an unmeasured dispatch needs.
/// Applied to the budget-climb probe's stop and to the tiling gate's "arm once the cap region is
/// reached" predicate. Auto-iter views are untouched.
///
/// ⚠It is NOT the bound on a MEASURED explicit budget. Shipped as a flat cap on `tdr_steps`, it
/// silently priced every skip-heavy dispatch at its zero-skip worst case: a scripted dive at a
/// 5111×2158 window (2026-08-12 field report) ran cap-sized dispatches that measured **54.3 ms**
/// against the ~900 ms target — 4× of safe headroom spent rendering 26-pixel blocks — while the
/// frame budget sat frozen above the cap discarding every reading as undersized (`(settling)`
/// forever). Measured cost is the real currency: `budget_step` in the explicit regime converges
/// on `TDR_EXPLICIT_BUDGET_MS` real and is ceilinged by `EXPLICIT_STEPS_CEIL`.
pub(crate) const EXPLICIT_DISPATCH_CAP_DEFAULT: u64 = 20_000_000_000;

/// Real-milliseconds target for MEASURED explicit-count dispatches. The lethal band starts around
/// ~0.9 s (three reproduced Event-153 losses); 400 ms keeps a >2× margin while roughly tripling
/// the per-dispatch work the old flat nominal cap allowed in skip-heavy regimes.
///
/// ⚠It used to be "deliberately below the auto-iter `TDR_BUDGET_MS`", on the reasoning that
/// explicit counts are where skip effectiveness is least predictable. As of 2026-08-16 the two are
/// EQUAL: two field device losses arrived through the auto regime at ~1030 ms, so the premise that
/// auto is the safe one did not survive contact. Unpredictability decides how much MARGIN you need;
/// the lethal band decides where the ceiling is, and it is the same band for both regimes.
///
/// ⚠It MUST sit above the deep view's per-dispatch LATENCY FLOOR. Shipped first at 200 ms and
/// caught by `--livetest` (the grand tour's six deep holds collapsed 480×270 → 16×16): a 16×16
/// mode-2 dispatch at a 250k pixel ask measures ~250–330 ms *no matter how few pixels* — 256
/// threads on 250k-step dependent chains is latency-bound, the codebase's oldest banked lesson —
/// so every reading at the floor read "slow", the controller shrank to `TDR_MIN_STEPS`, and the
/// pinned budget read back as converged (`next == cur ⇒ ok`). 400 ms clears the floor measured
/// here; the floor GUARD in `budget_step` is what keeps a deeper/slower view from cornering
/// itself when even 400 ms is below its floor.
pub(crate) const TDR_EXPLICIT_BUDGET_MS_DEFAULT: f64 = 400.0;

/// Ceiling on a latency floor the guard in `budget_step` may HOLD at (rather than shrink away
/// from). Between the 400 ms target and here, a small slow dispatch is treated as an accepted
/// latency floor; past here it is watchdog-relevant and the shrink proceeds. Sits well under the
/// ~0.9 s lethal band and above every floor measured so far (250–330 ms at the grand tour's
/// 250k–1.2M holds).
///
/// ⚠**This now applies to the AUTO regime as well, which it did not before 2026-08-16.** The old
/// note here said the accept bound "keeps this guard out of the AUTO regime entirely: auto's `slow`
/// starts at 900 ms, already past it". Lowering `TDR_BUDGET_MS` to 400 makes auto's `slow` start at
/// 400 ms, so a small auto dispatch measuring 400–600 ms is now HELD rather than shrunk. That is
/// the intended behavior in both regimes — a latency-bound frame cannot be made faster by making
/// it smaller — but it is a real change to auto, and it is recorded here because the previous
/// sentence would otherwise read as still true.
pub(crate) const TDR_LATENCY_ACCEPT_MS_DEFAULT: f64 = 600.0;

/// Nominal ceiling for a MEASURED explicit budget: 3× `EXPLICIT_DISPATCH_CAP`, so even a total
/// skip collapse between one measurement and the next (nominal = real, the worst case nominal
/// denomination guarantees) prices at ~180–600 ms — under the lethal band with margin. Growth
/// from the cap to here takes ~3 measured readings at ×1.5, each a real timing.
pub(crate) const EXPLICIT_STEPS_CEIL_DEFAULT: u64 = 60_000_000_000;

/// Never exceed this even if a view measures absurdly cheap (a lone quick interval shouldn't uncork a
/// multi-second dispatch).
pub(crate) const TDR_STEPS_CEIL_DEFAULT: u64 = 300_000_000_000;


// ----------------------------------------------------------------------------
// GPU watchdog: the tiled settle
// ----------------------------------------------------------------------------

/// FLOOR on the budget-sized dispatches a tiled settle may spend sharpening one frame — the count
/// this was a fixed constant at, kept so nothing regresses below the behavior it produced. It is
/// also what a view with a still-CLIMBING budget gets, so its grid completes quickly and can
/// re-form sharper; `settle_max_tiles` grants a converged view what its frame actually needs.
pub(crate) const TDR_MAX_TILES_DEFAULT: u64 = 16;

/// Cap on tiles per grid when a tile takes the whole budget, whatever the frame asks for (tiles held
/// smaller may be more: `TILES_CHEAP_MAX`) — not a cost bound (each tile is independently
/// budget-sized, so the count cannot trip the watchdog). It IS the wall-clock envelope of a settle,
/// though: 512 dispatches at the explicit
/// regime's `TDR_EXPLICIT_BUDGET_MS` target is ~3.5 minutes of background sharpening on a view the
/// user is parked at, one dispatch per frame, abandoned the moment they touch anything. Views whose
/// tiles measure far under the target (the common case — a budget pinned at `EXPLICIT_STEPS_CEIL`
/// measures 12–57 ms per tile here) spend seconds, not minutes.
pub(crate) const TDR_TILES_CEIL_DEFAULT: u64 = 512;

/// How many times `TDR_TILES_CEIL` a grid may hold when the dispatch ceiling keeps each tile under the
/// learned budget (`render::settle::tile_limit`). Each tile is one frame at least, so 4,096 of them
/// are one to two minutes at 60 frames a second however little work they carry.
pub(crate) const TILES_CHEAP_MAX: u64 = 8;


// ----------------------------------------------------------------------------
// Motion: hold, refresh and reprojection
// ----------------------------------------------------------------------------

pub(crate) const REFRESH_OCTAVES: f64 = 0.5;

pub(crate) const REFRESH_MAX_SECS: f64 = 0.15;

pub(crate) const REFRESH_MIN_DRIFT: f64 = 0.02;

/// ⭐LIVE REFRESH (`render::live_refresh_verdict`): the GPU ms of iterate work one DISPLAYED frame
/// may carry for a moving df32 refresh to render live instead of holding and reprojecting. The
/// prediction is this view's last measured whole-refresh price (ns per nominal step) times this
/// frame's nominal steps; a refresh predicted at `k` × this renders in `k` split passes, one per
/// frame (`LIVE_SPLIT_MAX`). 4.5 ms keeps a 120 Hz display fed: the iterate is not the frame's only
/// GPU or CPU work — every-frame refreshes priced at 8 ms ran 10–12 ms apart (85–95 fps) on the
/// RTX 3080, and frames shrunk to 6 ms ran at 98 fps.
pub(crate) const LIVE_REFRESH_MS: f64 = 4.5;
/// The most SPLIT passes one live refresh may take (a split pin, `PinnedRefresh::split`): each
/// renders one checkerboard set of the frame, an even share of its cost, and the hold serves the
/// last complete frame until all have run. So a refresh up to this × `LIVE_REFRESH_MS` (36 ms)
/// renders live, a new picture every that-many frames with no pass longer than the share; dearer
/// ones take the reuse hold and the pinned walk, as before. More passes mean an older held frame
/// (at most twice this many frames), still well under the old path's stretch: just past the df32
/// switch a short escaped reference with no BLA prices the frame at 25–37 ms for a second at a
/// time. (0.3.0-beta.2 drew a refresh of up to 12 ms as ONE pass every second or third frame: a
/// pass longer than a display refresh holds up the frames behind it, and the frames over 20 ms
/// doubled.)
pub(crate) const LIVE_SPLIT_MAX: u32 = 8;
/// The most GPU ms one split SET may be predicted to cost once the occupancy knee is counted
/// (`render::split_sets`): a set of `px/k` pixels costs the frame's price × max(1/k, knee/px), because
/// under the knee a pass costs its iterations over the knee's pixels whatever its own. Split into
/// `⌈price / LIVE_REFRESH_MS⌉` sets, a frame far over the knee meets the share; one near it cannot,
/// and a set that costs over this is no smoother than the pinned walk. 1.5× the share: on the RTX
/// 3080 (knee 262k) at 1457×1102, sevenths and eighths of 27–36 ms frames ran at ~0.18–0.20 of the
/// frame, 5–7 ms, and kept a 120 Hz glide at 115–120 fps (0.3.0-beta.3); on the RX 6800 XT (knee 524k)
/// at 1262×724 even halves cost ~0.6 of a 15–27 ms frame.
pub(crate) const LIVE_SPLIT_SET_MAX_MS: f64 = 1.5 * LIVE_REFRESH_MS;
/// A live frame keeps the calibrated dispatch CEILING (the one bound nothing learned may raise): one
/// whose nominal steps exceed it renders shrunk to fit — but no smaller than this fraction of its
/// size on each axis. Below it a stretched fresh frame is no sharper than the held complete one, so
/// the hold and the pinned walk take over.
pub(crate) const LIVE_MIN_SCALE: f64 = 0.75;
/// With no price for this mode and navigation epoch (a mode switch, a jump), ONE single-pass
/// refresh PROBES it: shrunk to a `TDR_BOOTSTRAP_MS` share of the calibrated dispatch ceiling — at
/// most 40 ms even all-interior at the adapter's worst measured step cost — and its own reading
/// then prices the frames after it. A probe shrunk past this fraction of its size on each axis is
/// not run: it would measure its own overhead rather than the frame (right after a mode switch a
/// 29×22 probe read 0.044 ns a step against the full frame's 0.0002). Lower than `LIVE_MIN_SCALE`
/// because a probe is shown for one frame, where a priced frame is shown for every frame of a glide.
pub(crate) const LIVE_PROBE_MIN_SCALE: f64 = 0.35;
/// A price measured on a frame under this fraction of the current frame's pixels (a shrunk probe)
/// only BOUNDS the current frame: per step a smaller frame is dearer — its warps span more of the
/// fractal and diverge more, and it sits near the occupancy knee. Measured at a mode switch: a
/// 0.4-scale probe at 0.0037 ns a step against 0.0008 for the full frames after it. Below
/// `LIVE_MIN_SCALE`² (0.5625), so a live frame shrunk for smoothness still prices its successor.
pub(crate) const LIVE_PRICE_SIZE_MIN: f64 = 0.5;
/// A bound (see `LIVE_PRICE_SIZE_MIN`, `LIVE_PRICE_STALE_OCT`) predicting at most this many ms
/// earns one FULL-SIZE refresh, in up to `LIVE_SPLIT_MAX` split passes, spaced like a probe, to
/// measure the frame itself: a bound was the one thing keeping the glide on the hold. Past it a
/// bound earns a probe, and past twice it nothing until it lapses. Both scale by the dearest frame
/// the adapter can render live at the frame's size over the 36 ms it can with no occupancy knee in
/// the way (`render::live_max_ms`; 0.3.0-beta.7): 48 ms on the RTX 3080 at 1457×1102, ~16 on the RX
/// 6800 XT at 1262×724, where bounds of 35–51 ms had re-probed every few dozen frames for nothing.
pub(crate) const LIVE_REPROBE_MS: f64 = 48.0;
/// A price predicting more than this × the dearest frame the adapter can render live at this size
/// (`render::live_max_ms`) proves the view cannot render live: a stale one earns no probe, and one
/// stale past `LIVE_PRICE_STALE_OCT` still stands, however deep the zoom has gone, until the render
/// mode or navigation epoch changes or its prediction falls under this (0.3.0-beta.8). On the RX
/// 6800 XT at 1280×800 (~12 ms live max) glide views measured 27–37 ms and each probe that re-found
/// that was a 26–33 ms frame, 3–4 a glide. On the RTX 3080 (36 ms) the dearest measured, 55 ms just
/// past the df32 switch, is 1.5× — and the first df32 frames of a glide once cost ~5× those a
/// second later, so a view there must keep its probes: 2×, not less.
pub(crate) const LIVE_HOPE_X: f64 = 2.0;
/// Frames between probes: a probe's reading lands 2–3 frames after its dispatch. Doubles for each
/// probe since the last priced live frame (up to 32×), so a view that measures dear, or a card
/// whose readings never pair, cannot flash a shrunk probe every few frames.
pub(crate) const LIVE_PROBE_WAIT_FRAMES: u64 = 8;
/// A whole-refresh price describes this view for this many frames after the dispatch it measured
/// (live frames re-price every few frames, a pinned walk every walk). Older is no price.
pub(crate) const LIVE_PRICE_FRESH_FRAMES: u64 = 12;
/// …and within this many octaves of the depth it was measured at.
pub(crate) const LIVE_PRICE_MAX_OCT: f64 = 0.5;
/// A price past those windows is STALE, but within this many octaves it still licenses a frame it
/// prices at one displayed frame's share (`LIVE_REFRESH_MS`), whose own reading re-prices — so a
/// glide that briefly fell back to the hold returns to live without a shrunk probe. Farther, and
/// only a probe may price the view.
pub(crate) const LIVE_PRICE_STALE_OCT: f64 = 4.0;
/// One reading may lower this view's price (same mode and navigation epoch, within
/// `LIVE_PRICE_STALE_OCT`) by at most this factor; a dearer one replaces it at once. A glide's cost
/// moves a few percent a frame, so a reading far under the last is a mis-paired timestamp, not the
/// view: on the RX 6800 XT (0.3.0-beta.5) the second set of every 2-set reprobe read 0.25 ms for 4e9
/// steps, 50–80× under the set before it, and priced the next four frames at 0.5 ms that each took
/// 19–33 ms. The largest real drop seen, a 0.4-scale probe's price to the full frame after it, was
/// 4.6× — two readings at this bound.
pub(crate) const LIVE_PRICE_DROP_MAX: f64 = 4.0;

/// Target GPU time of ONE motion / pinned-refresh chunk pass, ms (design/live-zoom-smoothing.md
/// P-A). The frame budget (`TDR_BUDGET_MS`, 400 ms real) is a SAFETY bound; before this constant
/// existed it also SIZED every motion pass, so a refresh right after a jump or a mode switch was a
/// single 200–445 ms dispatch (measured 2026-09-16: 1e26 → 1e32 at 1.0× ran 26 fps with 89 frames
/// over 100 ms, while the same band inside a continuous dive ran 17.7 ms — the continuous dive
/// only escaped because the motion-jam gate happened to clamp it to bootstrap-size passes). A
/// pass is now sized from the MEASURED nominal-steps-per-ms of the current mode
/// (`Perf::motion_rate`) to land near this; the TDR budget stays the ceiling. 10 ms leaves the
/// color pass and the present inside a 16.7 ms frame.
pub(crate) const MOTION_PASS_MS: f64 = 10.0;

/// The part of every GPU pass's time that does NOT scale with its steps, ms — clearing and storing
/// the chunk-state attachments and the resolve (design/live-render-robustness.md §5.2). 0 = off: a
/// motion pass's price is proportional to its steps.
///
/// ⭐NOW A CALIBRATION (W3, 2026-10-13): what the pacing reads is `calibration::pass_fixed_ms()`,
/// the adapter's `pass_fixed_ms` in `validation/calibration/ceilings.toml` (else the table
/// default's), measured by `--chunk-sweep`'s wall-clock fit. This constant is the value before the
/// adapter is known, and `--set PASS_FIXED_MS` still overrides everything (the A/B arm). The sweep
/// measures 0.19–0.22 ms on the RTX 3080 at two views and cannot resolve the RX 6800 XT's from its
/// noise (fits of -0.06 to 0.28 ms): ⚠the "~1 ms on the RX 6800 XT" below was read off live
/// readings that pair with the wrong dispatch on that card, and the wall clock does not bear it out.
///
/// ⭐WHY IT MATTERS ON SOME CARDS. The motion rate is learned from readings of mostly SMALL passes.
/// On the RX 6800 XT (2026-09-26, 594 readings at the 2026-09-21 crash view) a pass of 1.6e7 steps
/// took a median 1.14 ms while large passes cost 7.8 ms per billion steps — about 1 ms of every
/// small pass is fixed. Priced proportionally, that makes steps look ~7× dearer than they are, so
/// each 10 ms motion pass is sized at a fraction of what fits, and the moving frame drops to the
/// lowest resolution rung (278×197 at a 2788×1974 window; "zooming goes to low detail").
///
/// With it set, a reading's rate is taken over its time LESS the fixed part (`variable_pass_ms`),
/// and a pass is sized to `MOTION_PASS_MS` less it (`motion_pass_steps_fixed`). Both are bounded:
/// at most three quarters of a reading, or of the target, is ever attributed to the fixed part, so a
/// value set too high can at most quadruple the rate — the [0.25×, 4×] clamp §5.2 specifies.
/// Must be below `MOTION_PASS_MS`; `--set PASS_FIXED_MS=0` turns it off (the A/B's control).
///
/// ⭐The default 0.2 ms is the RTX 3080's measured fixed cost and the CONSERVATIVE end: on the
/// RTX 3080 (three interleaved pairs at 2^800, 2026-09-26) it doubled the pixels of a moving frame
/// (visible scale 0.18 → 0.25) with frame time, >33 ms frames and the screen gate unchanged, and
/// on the RX 6800 XT, whose fixed cost is ~1 ms, even 1.0 ms changed nothing but the learned rate
/// (2.2×) — so 0.2 under-corrects there and harms nothing. §5.2 wants the per-adapter value from a
/// CALIBRATION file written by `--chunk-sweep`; until then this one value serves every card.
pub(crate) const PASS_FIXED_MS_DEFAULT: f64 = 0.2;

/// How much of the picture a MOVING frame is sized to show, as the fraction of the view's escaped
/// pixels its one-pass walk must reach (`render::motion_need`). 1.0 = all of it — the top of the
/// escape range, the shipped behavior. Below 1, the iteration by which that fraction had escaped
/// on the view's last complete walk (`Perf::esc_hist`), never above the top.
///
/// ⭐WHY. Deep, a few stragglers put the top of the range far above where nearly all of the picture
/// has escaped, and sizing to the top leaves a slow card on the ladder's floor (the RX 6800 XT at
/// ~10k iterations, 2026-09-26: the fixed-cost price raised its motion rate 2.2× and the frame
/// stayed at 0.10). ⚠The pixels past the quantile are unfinished in the moving frame — the
/// blank-frame lesson is why this is a measured setting, not a default: the screen gate decides.
pub(crate) const MOTION_NEED_QUANTILE_DEFAULT: f64 = 1.0;

/// How far up the picture's escape values the live palette window's TOP reaches, as the fraction
/// of the view's escaped pixels below it (`render::norm_palette_top`, from the fine histogram
/// `fractadyne_gpu::CTR_NORM_HIST`). 1.0 = the top of the escape range, as shipped until
/// 2026-10-25. Only the colors follow it: the escape RANGE (`Perf::norm_range`) keeps its true top
/// for what it sizes — a moving frame's walk, a refresh's end, the autopilot.
///
/// ⭐0.98, measured on the user's 2026-10-25 path (2^80 → 2^127): where a minibrot's fringe sets
/// the maximum the picture escapes far below it — at 2^92.9, 98% by 2,538 and 99% by 2,636 against
/// a maximum of 32,634 — and where none does the quantile is near the top anyway (2^100.5: 12,414
/// against 14,010). Moving frames there sample only ~600-1,000 pixels on the grid, and the 98th
/// percentile leaves a dozen above it where the 99.5th would rest on three.
pub(crate) const NORM_TOP_QUANTILE_DEFAULT: f64 = 0.98;

/// Where the escape TOP a moving frame is sized to reach comes from (`render::motion_need`; U24,
/// design/live-render-robustness.md §3.3). 0: the palette normalization window's top, which the
/// moving frame's own one-pass preview feeds — a guess reading a value downstream of what it sizes
/// (P3). 1: the top of the view's last COMPLETE walk (`Perf::esc_top`). The A/B arm while the screen
/// gate decides which sizes a moving frame better.
pub(crate) const MOTION_NEED_SOURCE_DEFAULT: u64 = 0;

/// 1 = pool the GPU readings the frame-budget rule would discard until together they are
/// representative, and price the budget on the pool (`render::pool_step`); 0 = off, the behavior
/// before beta.129. ON from beta.129: it is the first change here that moves the frame BUDGET — the
/// safety controller — rather than a motion pass inside it, so it waited for (1) the escaped-
/// reference storm on the RX 6800 XT (9 runs, budget at most 1.48e10, 10× under the 2026-09-21
/// loss, no lethal or stall line) and (2) the timing witness: no budget reading on either card
/// was too short, and the impossible ones are now refused (`timing_witness`).
pub(crate) const READING_POOL_DEFAULT: u64 = 1;

/// 1 = the WALL-CLOCK DEAD-MAN (design §5.1, §8): when the budget-blind tripwire latches — eight
/// wall-slow frames with no reading the controller judged slow — the view's budget is derated to
/// its bootstrap, so every dispatch path (chunk passes, the shrink, the tiles) sizes from a bound
/// the hardware has not refuted, and budget GROWTH is refused until the latch clears on a frame
/// under half `TDR_BUDGET_MS`. 0 = report only, the behavior before beta.131. It needs no theory of
/// why the controller is blind: that is its point (the 2026-09-21 cost may sit outside every timed
/// pass). ⚠The derate on engaging is a deviation from §5.1's letter, which only bounded dispatches
/// WHILE latched: the latch clears on the first fast frame, and a budget left stale then re-arms
/// the same eight slow frames — each cycle a fresh chance at the lethal band.
pub(crate) const DEAD_MAN_DEFAULT: u64 = 1;

/// 1 = the per-adapter DISPATCH CEILING (design §5.1; `calibration`): no live dispatch in direct or
/// df32-perturbation mode exceeds the nominal steps this adapter's calibration allows, whatever the
/// learned budget says. It is the one term nothing learned can raise, and it exists for the FIRST
/// dispatch of a stale budget, which the dead-man (acting on the frame after) cannot bound — on
/// 2026-09-27 PLUTO hung on a 2.0 s whole-frame dispatch that a 1.515e11 learned budget sized.
/// 0 = off, for the before/after measurement only; the values themselves are calibration, not
/// tunables (§5.2).
pub(crate) const DISPATCH_CEILING_DEFAULT: u64 = 1;

/// 1 = SETTLE-TILE SERIALIZATION (`render::settle_tile_waits`): a view's next settle tile waits
/// until the GPU confirms the view's previous work complete (`on_submitted_work_done`), so at most
/// one tile is in the queue per view. Tiles used to go out one per frame and queue behind one
/// another: four on the RX 6800 XT, and the stall surfaced two and three frames later (357, 713,
/// 495 ms; budget trap, 2026-10-12). 0 = the old one-per-frame cadence, for the before/after
/// measurement and as a field fallback.
pub(crate) const SETTLE_SERIALIZE_DEFAULT: u64 = 1;

/// 1 = B4's ADMISSION sizes each dispatch (design/live-render-robustness.md §5.1;
/// `render::admit`): a chunk pass, a settle tile, an un-chunked frame or a live refresh carries at
/// most the learned size bounded by the wall-clock cap (set only after a slow frame) and, while no
/// reading has fed the learned budget for `CONFIDENT_FRAMES`, by the opening guess. Planning (ss,
/// the tile allowance) keeps the learned size: the admission bounds what goes out, not what is
/// aimed for. 0 = computed and recorded only (the shadow of `c3907dd`), for the before/after
/// measurement and as a field fallback.
pub(crate) const ADMISSION_DEFAULT: u64 = 1;

/// 1 = the pin gate waits for a pass's completion callback up to `PIN_TIMEOUT_FRAMES` frame
/// intervals (at least `PIN_COMPLETION_TIMEOUT_US`, at most `SETTLE_COMPLETION_TIMEOUT_US`) once
/// that callback is registered; the flat `PIN_COMPLETION_TIMEOUT_US` then applies only to a pass
/// whose callback never was (a harness without the event loop). Design §5.6, findings U3/U47: a
/// flat 170 ms released the next pin pass onto a queue still running the last on exactly the
/// hardware whose passes outlive it. 0 = the flat timeout, for the before/after measurement and as
/// a field fallback; the frame record's `pin_escapes` counts each release either way.
pub(crate) const PIN_TIMEOUT_SCALED_DEFAULT: u64 = 1;

/// How many frame intervals the pin gate waits for a registered completion (`PIN_TIMEOUT_SCALED`).
/// A pass that long in the queue has stretched the frames around it (presents wait on the queue),
/// so four of them is past the pass itself rather than a guess at it (design §5.6).
pub(crate) const PIN_TIMEOUT_FRAMES: f64 = 4.0;

/// Seconds over which `Meter::mode_rate`'s pessimistic minimum may at most double once readings
/// say the mode has got faster (U23; `render::mode_rate_step`). Slow enough that a storm still in
/// progress keeps it low (its own readings re-lower it at once), fast enough that a session is not
/// sized by its worst minute forever: a 20× drop recovers in ~45 s of readings.
pub(crate) const MODE_RATE_DOUBLING_S: f64 = 10.0;

/// Frames a settle grid waits, at most, for the learned budget to be confident before it freezes
/// its tile geometry (`next_settle_tile`). A grid's geometry is fixed for its whole life, and a
/// view is often unconfident for the first frames of a settle (its readings were sparse in
/// motion), so sizing the grid then would fix the opening guess for every tile: 5.4e7 steps
/// against 1.45e10 on the RTX 3080 trap. The coarse arm frame's own reading usually lands two or
/// three frames later; past this the grid starts at the admitted size.
pub(crate) const GRID_CONFIDENCE_WAIT_FRAMES: u64 = 30;

/// 1 = the mode-2 df32 TAIL PHASE (beta.141; `TAIL_DF32_MIN` in mandelbrot.wgsl): a Mandelbrot
/// full step whose |δz| has grown past 2^-60 runs in df32 instead of floatexp. The step counters
/// (beta.137) found 84–100% of mode-2 full steps in that range at every deep corpus scene. 0 = the
/// all-floatexp loop, for the before/after measurement.
pub(crate) const TAIL_DF32_DEFAULT: u64 = 1;

/// 1 = THE EXACT-REPEAT CHECK in the direct loops and the df32 perturbation loop (`cycle_check_on`
/// in mandelbrot.wgsl): a pixel whose state repeats bit for bit (z; or the reference index, reduced
/// into the reference's own cycle by `ref_fold`, and δz) can never escape, so it ends as interior
/// at the repeat instead of at `max_iter`, with the same output, orbit statistics included (the
/// trap's nearest approach is final by the repeat; with its tail on, the orbit's last cycle is run
/// and the hits before it aged to there, `aux_past_repeat`). A Multibrot 8 Julia set at 267,346 iterations
/// (2026-11-06, RTX 3080, 1080x1512) took 6,777 ms with it off and 11 ms with it on; a Multibrot 7
/// orbit-trap view at 6.4e6× and 250,000 iterations (2026-11-07, 1920x1200 ×2) took 56.9 s of GPU
/// time off and 12.4 s on; bit for bit the same pictures. 0 = every interior pixel runs to
/// `max_iter`, for the before/after measurement.
pub(crate) const CYCLE_CHECK_DEFAULT: u64 = 1;

/// 1 = a Julia view's inside pixels stop once settled within a radius of its attracting cycle that
/// the period's map sends into a smaller copy of itself (coloring plan D4 point 3; the app's `cycle_stop_for`,
/// the shader's `cycle_stop_at`), where the inside needs nothing more from the orbit. In a deep Julia
/// view the exact-repeat check never fires, and the inside ran to the limit: the rabbit at its α
/// point, 70% inside, took 4.9 s at 80,000 iterations at 1e30x (RTX 3080, 2026-12-07). 0 = every
/// inside pixel runs to `max_iter`, for the before/after measurement.
pub(crate) const CYCLE_STOP_DEFAULT: u64 = 1;

/// 1 = a floatexp frame colored by stripe, triangle or a trap carries the WHOLE G-BUFFER (all three
/// statistics; `ColorMethod::orbit_stats_at`, coloring plan B3), so a switch among them recolors
/// instead of iterating again. The user's choice (2026-11-11). The price per deep frame, GPU
/// iterate time (coloring matrix medians over 25 views): +2-4% on the RTX 3080 and 3070; +2-7% on
/// the RX 6800 XT (stripe +2%, triangle +4%, the traps +6-7%), measured with this switch over four
/// alternated whole runs, the unaffected cells within 2%. The matrix's paired renders could not
/// price it there: the later pair read 10-36% slower whichever set it held. 0 = each frame carries
/// only what its method reads, for the before/after measurement.
pub(crate) const GBUFFER_DEEP_DEFAULT: u64 = 1;

/// How often the window redraws while it waits on a background export (its progress bar), ms,
/// rather than every frame (0).
///
/// ⭐**An export shares the window's device, and every frame the window draws holds it up.** The
/// Export dialog's route renders on a worker thread with the window's own device and queue, and
/// while the poll repainted every frame (to move a progress bar) each export pass waited behind
/// the window's frames, though the live view drew nothing: a Multibrot 8 side-by-side export
/// (2026-11-07, RTX 3080, 1920×3070 a panel, about 3,600 passes) took 99.8 s, against 17 s
/// rendered synchronously, the same image bit for bit. A smaller one's tiles had a median wall of
/// 75 ms against 2.2 ms. Repainting every 100 ms instead: 17.3 s, and a 2.1 ms median. Input
/// still repaints at once, so the window answers as before.
pub(crate) const EXPORT_POLL_MS_DEFAULT: u64 = 100;

/// 1 = THE HONEST STEP PAST THE CRITICAL POINT in the direct loops (`honest_step` in
/// mandelbrot.wgsl): in a Multibrot 3–8 Julia set, once z^d falls below 2^-16 of |c| a pixel iterates on
/// barrier-protected df32 instead of the plain-f32 ops, so the orbits that pass near 0 no longer
/// round onto c's own and stall there as false interior. A Multibrot 8 Julia set at
/// c ≈ 0.32295 + 0.98330i (2026-11-06, 540x756) went from 380 false-interior pixels to none, and
/// from 96.9% to 98.5% of its pixels within one iteration of double precision. 0 = the plain ops
/// throughout, for the before/after measurement.
pub(crate) const HONEST_STEP_DEFAULT: u64 = 1;

/// 1 = THE RENORMALIZED STEP (`fractadyne_core::RenormStep`, `rn_*` in mandelbrot.wgsl): near a
/// minibrot a pixel takes a whole period per step as u ↦ u² + c′. An approximation held to 2^-24
/// per step, so not byte-identical to the perturbation loop. 0 = every pixel iterates as before,
/// for the before/after measurement.
pub(crate) const RENORM_DEFAULT: u64 = 1;

/// 1 = PACKED TAILS (`Packer` in fractadyne-gpu's export.rs): once at most half of a step-bounded
/// tile still runs, its running pixels move into a dense grid so their passes stop idling the lanes
/// beside them. Byte-identical either way (selftest `iter-chunk`). 0 = every pass runs the whole
/// tile, for the before/after measurement.
pub(crate) const TILE_PACK_DEFAULT: u64 = 1;

/// 1 = a settled mode-2 chunk walk charges each pass for the pixels still RUNNING (a counted
/// upper bound from the walk's own readings, at least the occupancy knee) instead of every pixel,
/// so its late passes cover more iterations under the same worst-case model (`walk_charged_px` in
/// render.rs). 0 = every pass is charged the whole frame, as before 2026-10-07.
pub(crate) const CHUNK_CHARGE_DEFAULT: u64 = 1;

/// TEST HOOK, 0 in use. 1 = every settled walk pass's window is scaled by a fixed pseudo-random
/// factor in [50%, 97%] chosen by its pass index — uneven window sequences that repeat exactly from
/// run to run, to test that where a walk's passes split never changes a pixel.
pub(crate) const CHUNK_SHUFFLE_DEFAULT: u64 = 0;

/// 1 = while the view moves, a second graphics card in use (Settings ▸ Rendering ▸ Second graphics
/// card, or `--worker-gpu`) also renders motion refreshes, which the window adopts as the frame it
/// reprojects when they are newer than the one on screen (`motion_worker`, design/multi-gpu-live.md
/// L3). 0 = the second card renders settle samples only, for the before/after measurement.
pub(crate) const WORKER_MOTION_DEFAULT: u64 = 1;

/// Experiment (the A4-with-a-second-GPU question, 2026-10-16). 1 = while the view moves and a
/// frame of the second card's is on screen and recent, this card holds it rather than rendering,
/// even where its own refresh would be sharper (`worker_hold` in `build_params`): it starts no pin,
/// so none is superseded. The offers to the second card go on. 0 = the stock rule, which holds only
/// when this card's refresh could not show the view better. Measures whether this card's pins slow
/// the second card when they share one GPU.
pub(crate) const WORKER_YIELD_DEFAULT: u64 = 0;

/// A deep view redraws while a slider or a tour changes a custom formula's values
/// (design/custom-formulas.md 4.10, `render::value_refresh`), as far as it is built: 1 = while it
/// moves, such a view draws one set of values at a time, with that set's own reference, and a
/// pinned refresh stops before any pass on other values than its own (`PinStop::Values`). The
/// reuse hold still keeps the old picture. ⚠Where frames are so slow that a drag is taken as
/// stopped, a stop can start a refresh of one pass while the view moves, with this off too. With
/// it on, as many stops can, or more where references are slow to build (`value-false-stop`).
///
/// 2 = stage 3 too: while it moves, the view keeps the picture on screen only if it is of the
/// values it draws, and otherwise starts a new one, under limits that hold for such refreshes only
/// (`value_refresh::Limits`): one pass at a time, and a pass still running past the pin gate's wait
/// stops the refresh; the first pass no larger than the start-up budget, and the rest no larger than
/// a cap that only the refresh's own GPU readings let grow (at the stop, the motion's readings); and
/// none at all until the view is still once a pass has taken `value_refresh::CUT_OUT_MS` or more.
///
/// ON BY DEFAULT since 2026-12-06 (the user, after its steps 2 to 4 on four cards: the RTX 3080, this
/// PC's RTX 3070, PLUTO's RX 6800 XT and RTX 3070). On a slow card, a view all inside the set brings
/// the stopped values' picture up to the 3 s stop cap (`value_refresh::SETTLE_MS`) later than with it
/// off; elsewhere it comes up in 0.2-1.3 s where off kept the old picture 1-28 s.
pub(crate) const VALUE_REFRESH_DEFAULT: u64 = 2;

/// For tests of stage 3 (`VALUE_REFRESH` 2): the longest side, px, a value refresh may have (its
/// resolution is scaled down to it, `frame_plan::value_side_scale`). Tests start at 32 and double. 0 = no
/// limit.
pub(crate) const VALUE_REFRESH_SIDE_DEFAULT: u64 = 0;

/// Stage 3's cut-out (`value_refresh::Limits::timed`): a value pass that took this long or longer,
/// ms, stops value refreshes until the view is still. A setting so a test can make a fast card cut
/// out as a slow one does (PLUTO's RTX 3070, 2026-12-02).
pub(crate) const VALUE_CUT_OUT_MS_DEFAULT: f64 = 50.0;

/// The wall, ms, each pass of the second card's motion-refresh walk is sized for (`WalkPricer`;
/// the measurements are at `fractadyne_gpu::WALK_PASS_MS`). One pass is one draw, which the GPU does
/// not interrupt: on a card that also draws the desktop, a long pass holds up its composition.
pub(crate) const WORKER_PASS_MS_DEFAULT: f64 = fractadyne_gpu::WALK_PASS_MS;

/// How far past the view, octaves, the autopilot's FIRST Misiurewicz stage solves
/// (`autopilot::misi_stages`): the dive starts once it lands, so it is cheap, and later stages
/// double the depth while the dive runs. At the user's 2^1198.7 dive (a 262,196-iteration orbit) it
/// solved in 17 s, and the stages after it stayed ahead of the dive. A small value is the way to
/// make a dive catch its solve up (the hold, `--set MISI_FIRST_STAGE_OCT=16`).
pub(crate) const MISI_FIRST_STAGE_OCT_DEFAULT: f64 = 256.0;

/// 1 = THE U-SPACE BLA (`fractadyne_core::renorm_bla_gpu`): the renormalized step skips along its
/// own u-reference by a BLA tree, as the main loop skips along the orbit. An approximation held to
/// `BLA_EPS` per skip, like the z-space tree. 0 = one u-step per `len` iterations, for the
/// before/after measurement.
pub(crate) const RENORM_BLA_DEFAULT: u64 = 1;

/// 1 = THE PRECISION SCHEDULE (`fractadyne_core::SchedState`): a Mandelbrot reference orbit computes
/// each step at the bits it needs, `p0 + log2|Z| − log2|dZ/dc| + 64`, which falls as the derivative
/// grows. Its samples were byte-identical to the full-precision build's at the ladder's 1e30000
/// path, in half the time. 0 = every step at full precision, for the before/after measurement.
pub(crate) const ORBIT_SCHEDULE_DEFAULT: u64 = 1;

/// 1 = AN EXPORT MAY TAKE A NUCLEUS AS ITS REFERENCE (`fractadyne_core::best_reference_diag_nucleus`):
/// when the view's center does not survive the render and its orbit passed a nucleus inside the
/// view, the pick refines that nucleus and takes it, a reference whose orbit closes at one period,
/// instead of scoring the other candidates and building a survivor's whole orbit. The deeper
/// Cerebral Spin (bench scene 63) took 6.8 s with its center 52 px from a period-104,572 nucleus.
/// 0 = the plain pick, for the before/after measurement (`--pick-audit` compares the two).
pub(crate) const NUCLEUS_REF_DEFAULT: u64 = 1;

/// 1 = THE LIVE VIEW'S PICK MAY TAKE A NUCLEUS TOO, by the same rule as an export's, while
/// `NUCLEUS_REF` is on (the live, hold and tour-lookahead builds alike, so one may serve another).
/// 0 = the live view picks as before 2026-11-03, exports unaffected: a switch for the live view
/// alone, should a nucleus reference misbehave somewhere only the live view goes (motion,
/// refreshes, reuse across frames).
pub(crate) const NUCLEUS_REF_LIVE_DEFAULT: u64 = 1;

/// 1 = A TOUR'S SERIES WALK ONCE PER REFERENCE (`fractadyne_core::set_sa_trace_cache`, `--render-tour`
/// processes only): the walk is recorded once and each frame replays its stop rules over the record
/// — byte-identical skips and coefficients. A 4K frame of the 1.82e5001 dive spent ~9 s of CPU on
/// the walk, every frame, once its iteration count passed twice the reference's length. 0 = every
/// frame walks, for the before/after measurement.
pub(crate) const SA_TRACE_DEFAULT: u64 = 1;

/// Outside a `--render-tour` process (the live view, `--render`, the harnesses), a reference's series
/// walk is recorded for reuse when it is at most this many steps (`fractadyne_core::
/// set_sa_trace_cache_limited`); 0 = every build walks, for the before/after measurement. A live dive
/// rebuilds one point's orbit and BLA every fraction of an octave, and an orbit that escapes early
/// has the walk forced on (`sa_short_escaper`): 151–163 ms of each ~180 ms build at 2^250 on a 4×
/// dive, the same walk each time. A record walks to the orbit's end at ~90 bytes a step, so a long
/// orbit is walked plainly: 65,536 steps is ~6 MB a record, two kept.
pub(crate) const SA_TRACE_LIVE_STEPS_DEFAULT: u64 = 65_536;

/// 1 = the moving / pin walk's growth limiter ("at most double the previous pass") compares WORK,
/// iterations × pixels charged at no fewer than the occupancy knee (`decide_walk_price`), so a pin
/// at a fraction of the moving frames' pixels does not restart its doubling from their iteration
/// count. 0 = iterations, as before. Measured (RTX 3080, alternated, the P-G rows): the 4×
/// continuous dive's picture lags 0.64–0.69 octaves against 0.70–0.72 with ~20 more refreshes
/// adopted, the hand-over 0.32–0.40 against 0.40–0.41. Counted in raw pixels (no knee) a small pin
/// looked cheap and df32 pins stalled for up to 119 frames.
pub(crate) const GROWTH_IN_WORK_DEFAULT: u64 = 1;

/// EXPERIMENT, off by default (2026-10-17). 1 = a pin pass the GPU timed within an eighth of the pin
/// target lets the next grow by the band ledger's proportional lane (×4..×16) instead of ×2
/// (`decide_walk_price`). 0 = ×2 a frame. Meant for the first floatexp pin after the 2^93 switch;
/// measured (RTX 3080, eight runs on, alternated): the jump row's worst lag no better than off
/// (1.39–2.99 against 1.22–2.22 octaves), because what holds that pin is the switch's opening
/// budget (4e6 steps, re-climbing ×1.5 a reading: 8 iterations a pass at 813×606, lifted to the
/// 256 pin floor), not the limiter; and the df32 stalls of the runs the pacer throttled ~20% were
/// worst with it on (8.95, 3.17, 3.08 octaves against 1.57–1.96 off).
pub(crate) const PIN_GROWTH_LANE_DEFAULT: u64 = 0;

/// 1 = within `PRE_SWITCH_OCT` below the floatexp switch, while zooming in, floatexp passes of the
/// current view with BLA and the series skip off are timed on a worker thread
/// (`FractadyneApp::pre_switch_probe`), and the switch opens its budget at that rate
/// (`Meter::opening_rate`, the opening only). 0 = the switch opens unmeasured (df32's rate over
/// `MODE_RATE_UNKNOWN_MARGIN`), as before.
pub(crate) const PRE_SWITCH_PROBE_DEFAULT: u64 = 1;

/// ⭐THE START-UP SPEED PROBE (`render::speed_probe`, 2026-11-10). 1 = on a card the calibration
/// table has no entry for, the first frame times one small all-interior pass per precision mode
/// through the live renderer's pipelines and (a) opens each mode's budget at that rate
/// (`Meter::opening_rate`, the opening only) and (b) lowers the dispatch ceiling to the card's
/// measured worst cost per step where that is slower than the table default. It can only lower
/// either, and changes nothing on a card faster than the defaults assume. Its reading is saved per
/// card, driver, build and power state (`speed-checks.toml`, `render::speed_probe::saved`), and a
/// later launch in the same state uses it at once and re-checks one mode in the background
/// (`render::speed_probe::recheck`) instead of measuring all three. 2 = on every
/// card, measured at every launch and never saved (an experiment: a calibrated card's own entry is
/// the base it may lower). 0 = off, as before.
///
/// Why: Intel HD Graphics 4400 (Eris, 2026-11-10, `--zoomtest 3` at 2^103): nothing measured, the
/// first frame opened at `TDR_BOOTSTRAP_STEPS` (4e8) and its 1.9e8 floatexp steps took **1354 ms**
/// on a 2 s watchdog, and the default ceiling (twice the RX 6800 XT) let a direct dispatch run
/// ~100 s there.
pub(crate) const STARTUP_PROBE_DEFAULT: u64 = 1;

/// 1 = the LIVE view renders the df32 perturbation band (`1e4×` to `PERT_FE_THRESHOLD`) as floatexp
/// perturbation with BLA, wherever the BLA applies (`FractadyneApp::live_render_mode`, `band_bla`);
/// exports keep df32. 0 = df32 as before (mode 0 has no BLA, so the band iterates every step). With
/// `WALK_STEPS` it settles the user's dive at 2^70 in 2.0–2.2 s on the RTX 3070 against 6.4–7.6, and
/// in 2.9–3.5 s on the RX 6800 XT against 11 (PLUTO, 2026-10-30). ⛔Not without `WALK_STEPS`: walked by
/// iteration windows it gained nothing (24.5 / 22.0 s of settled walks against 23.6 on the RTX 3080)
/// and ran one 978 ms pass where the BLA stopped skipping.
pub(crate) const BAND_FLOATEXP_DEFAULT: u64 = 1;

/// 1 = a SETTLED mode-2 walk in the window runs step-bounded passes: each runs the whole rest of the
/// walk and stops every pixel after a step cap that follows the last pass's wall
/// (`decide_walk_dispatch`, `render::walk_step_cap`), as the export's and a worker GPU's walks do;
/// the walk ends when a reading says no pixel runs. 0 = iteration windows, whose cost the BLA makes
/// non-uniform: at the user's 2^60 view under `BAND_FLOATEXP` a window grown on a cheap stretch ran
/// 978 ms. The 2^704 settle view, held: 4.0 → 2.1 s on the RTX 3070, 5.4 → 3.5 on the RX 6800 XT,
/// passes ≤ 266 ms (PLUTO, 2026-10-30).
pub(crate) const WALK_STEPS_DEFAULT: u64 = 1;

/// The share of the settled pass target (`TDR_BUDGET_MS`, `TDR_EXPLICIT_BUDGET_MS`) a step-bounded
/// pass is sized for (`WALK_STEPS`): following the last wall can at most double a pass, so half
/// keeps the worst case at the target.
pub(crate) const WALK_STEP_TARGET_SHARE: f64 = 0.5;

/// How far below the floatexp switch (octaves) a dive measures floatexp (`PRE_SWITCH_PROBE`): at
/// 4× (~2.6 oct/s) about 0.8 s ahead, time for a probe and a retry.
pub(crate) const PRE_SWITCH_OCT: f64 = 2.0;

/// Nominal steps of each pre-switch probe pass: at the occupancy knee's size (262,144 px on the RTX
/// 3080) about 30 iterations, ~14 ms at the slowest floatexp rate measured without BLA (5.7e5
/// steps/ms, the RX 6800 XT, 2026-08-15). The probe runs `PRE_SWITCH_PROBE_REPS` + 2 of them once
/// per approach, on a worker thread, in the window's queue.
pub(crate) const PRE_SWITCH_PROBE_STEPS: u64 = 8_000_000;

/// Timed passes of a pre-switch probe (after one untimed pass that warms its pipeline); it counts
/// the slowest. On the RTX 3080 the same 512² × 30 pass read ~3.0 ms in 9 probes and 0.6–1.1 ms in
/// 4 (2026-10-18), the two passes of a probe always agreeing; the first floatexp passes after the
/// switch measured 1.6e6–1.0e7 steps/ms, so the 3 ms reading (2.5e6) is the one to believe.
pub(crate) const PRE_SWITCH_PROBE_REPS: u32 = 2;

/// Frames before a pre-switch probe that was not counted (unrepresentative, or no reference to
/// borrow) is tried again.
pub(crate) const PRE_SWITCH_PROBE_RETRY_FRAMES: u64 = 60;

/// The least a no-BLA floatexp step is taken to cost against a df32 step at the same view, as a
/// divisor on this view's measured df32 rate: a pre-switch probe reading faster than that is not
/// believed (`pre_switch_probe_rate`). Measured at 2^91: ~11× on the RTX 3080 (the first real
/// floatexp passes after the switch, 2.6–18.5×); ~152× in the RX 6800 XT field loss. Probes read 2×
/// four times in thirteen (2026-10-18), which would have opened the switch at the 4e8 ceiling.
pub(crate) const PRE_SWITCH_FLOATEXP_RATIO_MIN: f64 = 8.0;

/// 1 = the OVERLAPPED pick + build (render.rs `pick_and_build`): the view center's orbit build and
/// series walk run beside the pick, and the pick's center rescue reads its score off that build.
/// Byte-identical to the sequential order (selftest `ref-overlap`); only the wall-clock differs.
/// 0 = the sequential order, for the before/after measurement.
pub(crate) const REF_OVERLAP_DEFAULT: u64 = 1;

/// 1 = a plain `--render` starts its reference build in `main`, before eframe creates the window
/// and GPU device (render.rs `start_early_cli_reference`); the export takes it only when its own
/// inputs match exactly. 0 = the build starts when the export asks, for the before/after
/// measurement.
pub(crate) const EARLY_REF_DEFAULT: u64 = 1;

/// 1 = export tiles sized for GPU occupancy where the chunked iterate is in scope, with the work
/// budget bounding each chunk dispatch instead of each tile (`OCC_TILE_SAMPLES` in
/// fractadyne-gpu's export.rs). 0 = tiles sized by nominal work (`tile² · ss² · max_iter`), for the
/// before/after measurement.
pub(crate) const TILE_OCCUPANCY_DEFAULT: u64 = 1;

/// 1 = a moving df32 frame whose whole refresh is measured cheap (`LIVE_REFRESH_MS` a pass, up to
/// `LIVE_SPLIT_MAX` passes) renders live, as a direct-mode frame is, instead of the reuse hold and
/// the pinned chunk walk (`render::live_refresh_verdict`). 0 = the hold/pin path for every moving
/// perturbation frame, for the before/after measurement.
pub(crate) const LIVE_REFRESH_DEFAULT: u64 = 1;

/// 0 = the reference-orbit length cap is derived from this GPU's storage-binding limit
/// (`render::init_orbit_len_cap`) — ~6.1 M samples on a large adapter, ~758 k at 128 MB. Any other
/// value pins the cap to exactly that many samples, and a value above what this GPU can hold is
/// REFUSED at startup rather than quietly lowered.
///
/// ⭐Why it is a knob: the cap decides where a deep reference that never escapes is TRUNCATED, and
/// a truncated reference renders differently from a longer one (pixels rebase past its end). Two
/// machines with different GPUs therefore render the same deep-interior frame differently. A render
/// farm passes the smallest cap among its machines to every one of them, so all truncate alike
/// (design/remote-rendering.md §9). Refused rather than clamped because a clamp would reintroduce
/// exactly the per-machine difference the knob exists to remove.
pub(crate) const ORBIT_LEN_CAP_DEFAULT: u64 = 0;

/// Smallest cap `--set ORBIT_LEN_CAP` accepts — the floor `init_orbit_len_cap` already applies.
pub(crate) const ORBIT_LEN_CAP_MIN: u64 = 4096;

/// Validate a `--set ORBIT_LEN_CAP` value: a whole number of samples in
/// `ORBIT_LEN_CAP_MIN ..= u32::MAX`. Pure, so the range is pinned by test without touching the
/// process-wide override state.
pub(crate) fn parse_orbit_len_cap(raw: &str) -> Result<u64, String> {
    match raw.trim().parse::<u64>() {
        Ok(v) if (ORBIT_LEN_CAP_MIN..=u32::MAX as u64).contains(&v) => Ok(v),
        Ok(v) => Err(format!(
            "--set ORBIT_LEN_CAP={v}: must be between {ORBIT_LEN_CAP_MIN} and {} samples",
            u32::MAX
        )),
        Err(_) => Err(format!("--set ORBIT_LEN_CAP: '{raw}' is not a whole number of samples")),
    }
}

/// The most a held frame may MAGNIFY before its refresh lands, octaves — the zoom-rate-aware half
/// of the refresh sizing. At `zoom_oct_s` octaves per second the refresh has `HELD_MAX_OCT /
/// zoom_oct_s` seconds, i.e. that many `MOTION_PASS_MS` passes, and the refresh RESOLUTION is
/// sized so the whole ask fits in them (`refresh_res_cap`): a fast zoom trades sharpness for
/// cadence, a slow one gets its detail back. 0.5 = a 1.41× held frame, the same figure the
/// presenter's `REFRESH_OCTAVES` refresh trigger uses, so the two policies agree.
pub(crate) const HELD_MAX_OCT: f64 = 0.5;

/// The most a held frame may magnify when the view arrived by an instantaneous JUMP, octaves.
///
/// ⭐**A held frame stops carrying information long before it stops being a valid transform.** The
/// reprojection may legitimately magnify the last good frame while a fresh reference builds, and
/// [`HELD_MAX_OCT`] keeps that small during continuous motion by sizing refreshes to land in time.
/// A jump has no cadence to size: a 100× click-to-zoom moves the view 6.64 octaves in one frame and
/// the reference rebuild takes ~158 ms (measured 2026-09-18 at 2^174), so for ~8 frames the display
/// was the old frame magnified 100× — an 11×11-pixel patch of a 1084-pixel panel, stretched out. A
/// flat field, and BLACK whenever that patch happened to be dark, which is why the report was
/// "sometimes the screen goes black" rather than always. 3 octaves keeps ~135 px of real content on
/// screen, which reads as a blocky version of where you clicked instead of nothing at all.
///
/// ⛔**Applies to jumps ONLY**, and that restriction is the whole design. Flooring the scale during a
/// DIVE was tried and reverted: `uv_off` is `px · scale`, so a scale clamped above its true value
/// translates the held frame too far, and with the view still moving it visibly slides frame to
/// frame — the reason the continuous floor sits all the way down at 2^-40. A jump is static by
/// construction, so there is no motion for a clamped transform to slide against.
///
/// ⛔**…but a static offset that is too far is still too far.** Until 2026-10-31 the offset was
/// taken at the clamped scale too: 12.5 times too far after a 100× click, so a click more than
/// about 4% of the width off center put the held picture off the screen, and the screen showed the
/// frame's average color until the new picture arrived. The offset is now always the true one
/// (`frame_plan::hold_transform`): the bound magnifies about the clicked point.
///
/// ⚠"A jump" is decided by `frame_plan::hold_jump_next`: some frame since the held one was latched
/// zoomed in suddenly (`frame_plan::is_jump_in`: a step from rest, not a glide at any speed). It
/// used to be "no zoom velocity", which only Space writes, so every auto-zoom dive, wheel zoom, Home
/// glide and tour took this floor and slid (U39).
pub(crate) const HELD_JUMP_MAX_OCT: f64 = 3.0;

/// How soon a view's work comes back when it is no work to speak of, as a share of the time at which
/// the wall-clock cap acts (`TDR_LATENCY_ACCEPT_MS`, 600 ms: so 60 ms). A job at least as large as a
/// late one must have come back this soon, with nothing ahead of it, before the late one may be put
/// down to what it waited behind (`render::wall_price`): late by ten times or more at that size. A
/// card where no job that size has come back this soon never has one excused.
pub(crate) const WALL_QUICK_SHARE: f64 = 0.1;

/// The longest a held picture standing across a jump stays up, once the new view's compose is done,
/// waiting for the new view's palette window (`decide::PresentInputs::await_map`), seconds. The
/// window comes from the compose's own escape-range reading, back a few frames after its last pass
/// (3 frames, 48 ms, after a 100× click at 2^429 on the RTX 3080); a reading that never comes must
/// not keep the new picture off the screen.
pub(crate) const JUMP_MAP_WAIT_S: f64 = 0.25;

/// The share of a view's neighboring pixel pairs that must step past Nyquist (see
/// `render::ALIAS_PHASE_LIMIT`) before "Normalize deep colors" engages on its own. Read against the
/// step histogram by `render::alias_fraction`.
///
/// ⭐**Measured, not chosen** (2026-09-19, `--zoomtest` settle with `FRACTADYNE_TRACE=gpu`, the
/// SETTLED reading per panel; files in `local/`):
///
/// | view | must | alias fraction |
/// |---|---|---|
/// | 1.08e66 dual, **Julia** panel (the report: visibly speckled) | engage | **0.076** |
/// | 1.08e66 dual, Mandelbrot panel | engage | 0.241 |
/// | 9.15e9 dual, Julia / Mandelbrot | engage | 0.057 / 0.362 |
/// | home at 500,000 iterations, cycle 0.27 (the FLAT-GRAY regression) | **decline** | **0.017** (max 0.025 over the run) |
/// | 1e28 at cycle 0 | decline | 0.001 |
///
/// 0.04 sits near the log-midpoint of the gap between the worst must-decline reading (0.025) and the
/// lowest must-engage one (0.057): 1.6× clear of the first, 1.9× clear of the reported panel.
///
/// ⛔**The mean it replaces sat 1% from its line on the reported panel** (0.494 vs 0.5), which is
/// what "sometimes it normalizes, sometimes not" was: a reading wobbling across the threshold from
/// one render to the next. Keep the margins in the table above; a change that shrinks either of
/// them has recreated that. ⚠Two recorded calibration views could NOT be re-measured because their
/// coordinates were never saved — the 9.83e27 "confetti" view (mean step 60.56 at cycle 0.27, so
/// nearly every pair passes the 24.7-iteration Nyquist step: engages by a wide margin) and the
/// 19.88× "cities at night" dual view (mean step 4.9, genuinely aliasing by the old reading; UNVERIFIED
/// under this statistic). Save a `.fdn` with the next report.
pub(crate) const ALIAS_FRACTION_LIMIT: f32 = 0.04;

/// The share under which a MOVING view that last rested normalized gives that up (`render::alias_limit`).
/// Its previews read 0.70 to 0.80 of what the view reads at rest (0.032 for 0.046, 0.035 for 0.045, 0.039
/// for 0.049; `--shot` and `--zoomtest` traces, 2026-12-23), so a view just over the limit moves at 0.028.
/// No lower than the highest reading of a view that must decline (0.025, in the table above).
pub(crate) const ALIAS_FRACTION_KEEP: f32 = 0.025;

/// A refresh may take at most this long regardless of zoom rate, seconds — at slow rates the
/// octave budget alone would allow multi-second pins (0.17 oct/s at the slider's bottom = 3 s),
/// and a refresh cadence below ~4/s reads as stepping even when nothing is magnified much.
pub(crate) const REFRESH_TARGET_S: f64 = 0.25;

/// Opening iteration step of a motion / pinned-refresh progression in a mode with no measured
/// pass yet, and the base of its growth limiter: a pass may at most DOUBLE its predecessor. The
/// rate estimate lags a dispatch by 2–3 frames, so without the limiter a cheap 256-iteration pass
/// primed a 5,762-iteration one that cost 257 ms (traced 2026-09-16, floatexp entry at 1e28.4);
/// doubling meets a cost cliff with at most one ~2× overshoot, which the wall-clock cut
/// (`Perf::motion_wall_cut`) then halves the next frame. 512 iterations at a native 1.6 Mpx frame
/// is 8e8 nominal steps — ~4 ms in the dearest regime measured on the dev box.
pub(crate) const MOTION_STEP_OPEN: u32 = 512;

/// The most a single reading may cut the motion rate by — a wall-clock interval
/// (`Perf::motion_wall_cut`) or a GPU timestamp (`Perf::record_motion_rate`) alike.
///
/// ⭐⭐**ONE INTERVAL IS NOT A MEASUREMENT OF THE MOTION RATE.** The cut reads the frame interval
/// after any dispatch of the last two frames, and that comment already concedes it "errs toward
/// cutting" and "can fire on the wrong frame's cost". At 2^800 (user capture, 2026-09-20) the
/// dispatch it blamed was a PIN pass — 8×10⁸ steps walked past the BLA-skippable range, at a
/// per-step cost nothing like the motion frames' — and its interval cut the motion budget
/// **6–9× in one event** (1.35e9 → 1.5e8). The motion frame after each cut walked ~500
/// iterations against a view that escapes at ~4700, committed nothing, and painted one flat
/// color. A rate that halves is still a cut; a rate that is slashed nine-fold on the evidence of
/// one interval the pass may not even own is an over-reaction the recovery (`MOTION_RATE_GROW`)
/// then spends many frames undoing. Repeated slow intervals still ratchet the rate down through
/// this bound one event at a time, so a genuinely slow regime is still found — just not on one
/// reading. The TDR ceiling (`tdr_steps`) is untouched: this paces smoothness, not safety.
pub(crate) const MOTION_CUT_MAX: f64 = 2.0;

/// The most one motion pass may RAISE the motion rate (`render::bounded_motion_lift`), the mirror
/// of `MOTION_CUT_MAX`. The lift used to be unbounded and any dispatch counted, so a still settle
/// tile lifted the rate 350× in one frame (U40). At one lift per motion frame, ×2 is still ×1000 in
/// ten frames: the hint recovers from a cut within a glide.
pub(crate) const MOTION_LIFT_MAX: f64 = 2.0;

/// Price target for a PINNED-refresh pass, ms — the pin is priced and serialized by the same
/// ledger as the settled walk (`chunk_inflight`, `chunk_band_license`, `chunk_step_factor`),
/// because the nominal-steps rate alone mispriced it twice in one trace: in a fast-escape region
/// a 256-iteration sliver reads as ~0.2 ms and primes a 7,000-iteration pass that costs 100 ms
/// (the GPU cost is the longest pixel CHAIN there, not the step sum). The price is the wall time
/// from the pass's dispatch to its COMPLETION callback (`Perf::pin_inflight`), minus the
/// `PIN_PASS_FRAMES` intervals of pipeline latency every pass pays even when it is free — so a
/// pass that finished inside its own frame prices ~0 (×2 fast lane), one extra frame holds
/// (+25 %), two extra frames drift down, past four is a cliff (÷4) — the ledger's own rules.
pub(crate) const MOTION_PIN_TARGET_MS: f64 = 20.0;

/// Present intervals between a pin pass's dispatch and the earliest frame its completion can
/// be observed (submit after `update`, register the callback next frame, observe the frame
/// after): the latency subtracted from a pass's price, and the cadence a pin can dispatch at —
/// one pass per this many frames — which the refresh-resolution sizing accounts for.
pub(crate) const PIN_PASS_FRAMES: u32 = 2;

/// Frames a pin waits for its pass's GPU timestamp reading before pricing it from the completion
/// stamp instead (readings land 2–3 frames after their dispatch; a sink that never delivers
/// must not wedge the pin).
pub(crate) const PIN_PRICE_WAIT_FRAMES: u64 = 5;

/// Pin passes allowed in the GPU queue at once on a device that gives GPU timestamps: TWO, each
/// priced by the reading that names its dispatch frame (`WalkLedger::late`, the deferred feed);
/// one where the completion stamp is the only price ([`pin_inflight_max`]).
///
/// ⭐**Two again, now that both are priced (W8 rung 1d, 2026-10-15).** One in flight (below) bought
/// "every pass priced", but it is a pass every two frames on both cards, and on the RX 6800 XT,
/// whose passes are dearer, the pins fell behind: a 1x glide on the (49,3) spiral adopted 130–144
/// refreshes against beta.18's 290–314 and the screen lagged 0.84–0.94 octaves against 0.24–0.27.
/// Two in flight restored beta.18's figures there, and on the RTX 3080 the same glide lagged 0.20
/// against 0.29–0.33 octaves — but the motiontest adopted 13–20 against 42–45, because each new pass
/// overwrote the record of the one before it and only 26 passes were priced across 70 pins. So the
/// record no longer is overwritten: a pass still in flight when the next goes out is parked and
/// priced by its own reading.
///
/// ⚠It was two, on the evidence that strict serialization made a pass every third frame and at
/// 4.0× a 60k-iteration refresh outlived the 2-octave drift abandon. That was before a pass could
/// be priced by its completion: with two in flight a new pass went out every frame, a reading
/// paired only to the latest, and in a traced `--motiontest` 34 of 622 pin passes were priced
/// ("the ledger learns from every other pass" was not so), so the band licenses barely grew and
/// passes stayed small. One in flight, every pass priced, on the RTX 3080 (2026-10-12, interleaved):
/// the motiontest adopts 43–44 complete refreshes a run against 12–16; a 20-octave zoomtest's
/// frame on screen lags the view 0.11 against 0.30 octaves (worst 1.5× against 2.1× magnified)
/// with twice the pinned refreshes adopted; at 4.0× it lags 0.55–0.65 against 0.77–0.89 octaves
/// with as many adopted. Fewer passes are dispatched, so the GPU does less for it.
pub(crate) const PIN_INFLIGHT_MAX: u32 = 2;

/// EXPERIMENT, off by default (2026-10-17). Above 0: a pinned refresh's pass that covers its whole
/// start band runs on through the next bands while each has prices of its own and their licenses,
/// shared, take no more than this share of one pass (`pin_span_end`). 0 = every pin pass stops at the
/// end of the band it started in, one octave band per frame.
///
/// Measured on the P-G rows (RTX 3080, interleaved, same exe): at 1 the 4× continuous dive's picture
/// lags the view 0.59–0.64 octaves on average against 0.74–0.80 off, with more refreshes adopted —
/// but the spanned passes run over their price where costs jump: in a deep 1× stretch (2^245–2^305)
/// one run priced them at a median 28.5 ms (p90 68.6) against the 20 ms pin target, 73 frames over
/// 33 ms against 1. A band's license grows ×16 on a cheap price; a span spends several such licenses
/// at once, past the growth limiter's ×2 a frame that absorbs the same overshoots one band at a time.
/// In the df32 hand-over (2^10–2^26) the refreshes sat at the visible ladder's floor (147 px wide) in
/// 7 of 10 runs with spans, 1 of 8 without. At 0.5 the 4× gain mostly went (0.71–0.72).
pub(crate) const PIN_BAND_SPAN_DEFAULT: f64 = 0.0;

/// EXPERIMENT, off by default (2026-10-18). 1 = a span (`PIN_BAND_SPAN` above 0) runs on through the
/// next bands while the GPU-timed costs of those bands (`WalkLedger::band_ms`: what a whole pass over
/// each cost the last time it was priced) sum to no more than that share of the pin target
/// (`pin_span_end_priced`), instead of their licenses' shares. A license is a price extrapolated
/// ×4–×16; a cost is what the band took. At 2^260 on the (49,3) spiral every band's pass cost
/// 1.1–1.7 ms whatever its length, and one band a pass made each pin nine passes and twelve frames
/// (held ~1.1 octaves at 4×). 0 = spans bounded by licenses, as before.
pub(crate) const PIN_SPAN_PRICED_DEFAULT: u64 = 0;

/// (2026-10-18; a candidate default, under test): how many of a view's live iterate timers
/// (`fractadyne_gpu::TIMER_RING`) may be armed at once. A reading lands two frames after its pass
/// and a timer is armed only when idle, so with one, at a pass a frame, every other pass goes
/// untimed: half of a 4× dive's pin passes were never priced (2,020–2,520 a dive, every arm of
/// §7.8), and two thirds of priced spans (§7.10). 3 times every pass: the first timer is armed
/// exactly as when it was the only one and
/// feeds everything it fed; the others time the passes it is too busy for and PRICE PIN PASSES ONLY
/// (`MandelbrotParams::extra_ms`). ⚠Fed to every controller term — the budget's ×1.5 climb a reading,
/// the motion EMA, the latched minimum — three timers made the 1× deep dive's picture 4× older and
/// 92 of its frames run over 33 ms (2026-10-18, RTX 3080): those terms were tuned on one timer.
pub(crate) const TIMER_SLOTS_DEFAULT: u64 = 3;

/// 1 = the SETTLED WALK's pass in flight is released by its GPU COMPLETION (`Perf::view_reg_seq` /
/// `view_done`, the settle tiles' signal), not by the next quick frame. ⚠The frame interval after a
/// pass is no proof it finished: the swap chain hides a pass's cost for two frames, so a pass read
/// "drained" at ~10 ms, its successor went out, and at the user's 2^704 view at 5120×2054
/// (2026-10-20) up to four full passes stood in the queue when the walk reached its dense band:
/// 947 and 1,011 ms frames, in-flight passes to 1,865 ms. The pins (`Perf::pin_inflight`) and the
/// tiles (`SETTLE_SERIALIZE`) had each learned this; the walk had not. 0 = the quick frame, for the
/// before/after measurement and as a field fallback.
pub(crate) const WALK_SERIALIZE_DEFAULT: u64 = 1;

/// 1 = the settled walk treats the view's ESCAPE ONSET as a boundary of its own
/// (`render::walk_onset_start`: 0.99 × the lowest escape the view's readings have seen): a pass stops
/// at it, and past it carries no more than that region's license (`decide::WalkLedger::onset_licence`),
/// which opens at the floor and is earned by its own passes' prices like a band's. A band's license
/// is one number for a whole octave, and the cost is not uniform inside one: at the 2^704 view band
/// 10 ([131k, 262k)) is nearly free up to ~200k and ~100× dearer past it, where the pixels begin to
/// escape. The license earned on the cheap front carried a 32,585-iteration pass into the dear part,
/// the lethal retreat shed every band, and the next supersampling sample re-earned it there and did it
/// again: one ~1 s pass a sample. (A per-band memory of the worst cost was tried first: held to the
/// dear part's cost, band 10's cheap front crawled at 572 iterations a pass, 2.2× slower samples.)
/// The region's license counts WORK (iterations × the pixels a pass is charged for); while no escape
/// has been seen, an escaped reference's length stands in for the onset (the first walk of a fresh
/// view); and a band's license remembers the pixels it was earned over and is scaled down for a
/// pass charged for more (`decide::WalkLedger::band_px`): a count of iterations holds only at the
/// pixels it was priced at, and in the tail the running pixels fall ~5× inside one band. The
/// region's license is priced against half the target (`render::WALK_ONSET_TARGET_SHARE`).
/// 0 = the octave bands alone, in iterations.
pub(crate) const WALK_ONSET_DEFAULT: u64 = 1;

/// The on-settle supersampling stops after this much wall time, ms, once it holds
/// [`ACCUM_MIN_SAMPLES`] (main.rs `accum_goal`). Each sample is a full re-render: 24 of them are
/// ~10–15 s at a typical deep view, but ~2 minutes at the 2^704 view at 5120×2054 (4–6 s a sample;
/// 2026-10-20, the user: "It seems to continue working after settling for a while"). 0 = only the
/// sample count (`accum_target`) ends the run.
pub(crate) const ACCUM_TIME_CAP_MS_DEFAULT: u64 = 20_000;

/// The widest piece of a strip a zoom video's assembly window holds (`fractadyne_gpu::strip_pieces`),
/// texels: 0 = the card's texture limit, the only reason a strip is held in pieces. A smaller value
/// puts a small dive's strips in pieces, to compare its frames with the whole strips' (they are the
/// same, sample for sample: the selftest's assemble group and `design/zoom-video.md` §8.6).
pub(crate) const ASSEMBLE_PIECE_MAX_DEFAULT: u64 = 0;

/// The least a supersampling run holds before its time cap may end it ([`ACCUM_TIME_CAP_MS_DEFAULT`]):
/// a costly view still gets some de-speckle.
pub(crate) const ACCUM_MIN_SAMPLES: u32 = 4;

/// 1 = a reactive reference build that another install overtook while it ran is dropped instead
/// of installed over it (`render::reactive_build_overtaken`). 0 = it is installed, as before, for
/// the before/after measurement.
pub(crate) const REF_OVERTAKEN_DROP_DEFAULT: u64 = 1;

/// [`PIN_INFLIGHT_MAX`] where the device gives GPU timestamps; one where it does not, since there a
/// pass is priced by its completion, which two in flight would rarely let it see alone.
pub(crate) fn pin_inflight_max(timestamps: bool) -> u32 {
    if timestamps {
        PIN_INFLIGHT_MAX
    } else {
        1
    }
}

/// Wall time after which a pin pass still "in flight" is deemed complete, microseconds. The
/// completion callback is registered in `update`; a headless harness (`--livetest`,
/// `--divetest`) never runs it, and a lost device never fires it — measured on the grand-tour
/// livetest: every glide pin stuck at its opening pass, abandoned on drift every ~0.3–1.3 s,
/// and the wall-shed retreat firing 36 times where the unpaced build fired 6. Ten frames' worth
/// is far past any pass the pacer would size; the gate reopens on it.
pub(crate) const PIN_COMPLETION_TIMEOUT_US: u64 = 170_000;

/// Wall time after which a view's registered work still "in the queue" no longer holds its next
/// settle tile, microseconds (`render::settle_tile_waits`). A settle tile is sized to ~TDR_BUDGET_MS
/// and the RX 6800 XT ran them to ~0.8 s, so this must sit past any pass that can still be running:
/// three seconds is beyond the Windows watchdog (2 s), and a completion that late is a lost device
/// or a callback that is not coming, not a slow tile. Releasing then cannot stack onto a live pass.
pub(crate) const SETTLE_COMPLETION_TIMEOUT_US: u64 = 3_000_000;

/// Registrations of a view's work outstanding at which its next settle tile waits whatever the
/// evidence (`render::settle_tile_waits`). Below it a tile goes out only when the last completed
/// work was cheap and representative. Three, not two as for pins (`PIN_INFLIGHT_MAX`): a completion
/// is noticed two to three frames after its dispatch, so one cheap tile per frame keeps two
/// registrations outstanding, and at two the RTX 3080's cheap stripe tiles reached full
/// resolution 34% later than unpaced (0.91 against 0.68 s).
pub(crate) const SETTLE_INFLIGHT_MAX: u64 = 3;

/// Dispatch-to-completion time under which a view's last completed work counts as cheap enough for
/// the next settle tile to queue behind its successor, ms. Completion is observed at the queue's
/// poll cadence (~two frames: a 1.7 ms pin pass reads 33.5 ms), so this sits well above that and
/// well below a budget-sized tile (~TDR_BUDGET_MS); the chunk walk's "quick" is the same 100 ms.
pub(crate) const SETTLE_PIPELINE_MS: f64 = 100.0;

/// Pinned refresh (option C, design/mode2-chunking.md §10-§11): a chunked view's refresh runs its
/// progression across frames at a PINNED view while the display reprojects the previous complete
/// frame. Abandon the pin when the LIVE view zooms this many octaves past it — the detail it would
/// land is already a whole refresh interval stale, and re-pinning at the live view is cheaper than
/// finishing. Must sit well above REFRESH_OCTAVES × (pin length in refresh cadences), or a fast
/// dive abandons every pin and no detail ever lands (the option-B freeze by another road).
pub(crate) const PIN_ABANDON_OCTAVES: f64 = 2.0;

/// Same, for PAN drift, in live view-spans: past this the pinned content is out of the picture.
pub(crate) const PIN_ABANDON_SPANS: f64 = 1.5;

/// Same, for a TURN, in degrees (design/view-rotation.md R4b): a pin renders at its own angle and
/// the display turns its frame to the view's, so a turn costs only the corners the turned frame
/// leaves uncovered. Generous, as the pan's is: the autopilot's counter-rotation of a Misiurewicz
/// dive turns the view a little every frame (`c = i`: 45 degrees every 2.5 octaves, so about 36
/// over a pin's `PIN_ABANDON_OCTAVES`), and a tight bound would stop its every walk.
pub(crate) const PIN_ABANDON_DEGREES: f64 = 60.0;

/// Age backstop, frames. Not a cadence: the budget controller measures every pin pass, so even a
/// bootstrap-collapsed 256-step opening grows ×1.5 per measured pass and completes in ~20–25
/// frames; a pin this old means measurements stopped resolving, and holding a stale pin open
/// forever would magnify the held frame without limit (the recorded ever-larger-blocks shape).
pub(crate) const PIN_MAX_FRAMES: u64 = 240;

/// CONTENT VERIFICATION (design/verified-present.md). A frame counts as a picture when at least
/// this fraction of its pixels have escaped (`render::content_has_detail`). The frame being kept
/// off the screen has ZERO — a walk short of the view's first escape resolves every pixel to
/// the interior color — so this is margin, not a quality bar: 0.1% of a 1456×1102 frame is
/// 1,600 pixels, a thin filament in an otherwise interior view.
///
/// ⭐Calibrated in the MIDDLE of its range (W6, U57; P10's rule — a calibration checked only at its
/// extremes once regressed the middle). Over 1,723 settled MAXITER readings at their ask on the RTX
/// 3080 (the uitest, the motiontest, five zoomtests, the escaped-reference rung, and minibrot and
/// nucleus ladders), the fraction is BIMODAL: 512 exactly 0, and the lowest picture 1.05% (the
/// 9.3e78 minibrot). Nothing lies between, so 0.1% sits in an empty gap with 10× to spare; the six
/// lowest views are pinned (`render::content_policy`'s `the_content_bar_sits_in_the_measured_gap`).
pub(crate) const CONTENT_MIN_ESCAPED: f64 = 0.001;

/// `RefreshPolicy::Converged`: the later of two readings of one walk must come from a pass at
/// least this factor further along the iteration axis…
pub(crate) const CONVERGE_CURSOR_GROWTH: f64 = 1.25;
/// …and add no more than this fraction of the escaped pixels already seen…
pub(crate) const CONVERGE_TOLERANCE: f64 = 0.01;
/// …plus this fraction of the frame, for stragglers (a few pixels escaping late in a large
/// frame must not hold up a picture that is otherwise done).
pub(crate) const CONVERGE_TOLERANCE_PX: f64 = 0.0005;
/// `RefreshPolicy::Converged`, the fast path: a walk that passed the view's last known
/// escape-range top by this factor has the picture (the readings that fed the top were taken at
/// neighboring views; the margin covers the drift between them).
pub(crate) const RANGE_TOP_MARGIN: f64 = 1.25;

/// A reference install at a DIFFERENT point aborts a pinned refresh (`PinStop::Orbit`: the stored
/// per-pixel state cannot resume against another orbit). While a pin is younger than this many
/// frames the install is parked and lands the frame the pin ends. Measured on a user's 2^584
/// dive at 4×: 26 of 50 pins were aborted by lookahead installs, most of them just short of the
/// view's escape band, and every restart began a second of blank walking. The lookahead runs
/// `PREFETCH_RUNWAY_S` ahead, so half a second of parking costs it nothing.
pub(crate) const PIN_INSTALL_DEFER_FRAMES: u64 = 30;

/// The autopilot's Quality priority paces the zoom so the held frame never magnifies past
/// `HELD_MAX_OCT` before the next resolved frame lands (`autopilot::quality_speed_cap`). The
/// pace never drops below this fraction of the zoom-speed setting: a governor with no floor
/// stalls when refreshes stop, and a stalled dive cannot produce the refresh that would release it.
pub(crate) const QUALITY_MIN_SPEED_FRAC: f64 = 0.1;

/// PRICE-SERIALIZED WALKING (design/mode2-chunking.md §12; crash-1787183518/-587 and five repro
/// deaths behind it): the settled chunk walk holds AT MOST ONE unpriced pass in flight. A
/// dispatched pass accumulates the following frame intervals until a frame comes back quicker
/// than this — proof the queue drained — and that sum is the pass's wall price. A quick frame
/// really is proof: with one pass in flight, nothing else can be blocking the present. This is
/// the one cost signal saturation cannot silence (the GPU timestamps arm only when nothing is in
/// flight, which is exactly never on a saturated queue — the fatal sessions contain not a single
/// lethal reading while ~1 s frames flowed).
pub(crate) const CHUNK_DRAIN_DT_MS: f64 = 100.0;

/// Regional price memory: the walk's license ledger is kept per cursor BAND (this many bands over
/// [0, ask)), because the cost of one ask is REGIONAL — the wrap-storm band at cur ≈ orbit_len
/// runs ~10-70× the cold rate, and a license earned on the cold side is exactly what killed the
/// device on the hot side. Bands survive same-sig restarts (every hold/refresh cycle restarts the
/// walk; re-crossing the storm with amnesia re-rolled the dice dozens of times a session) and
/// clear when the sig changes (another view's prices describe another walk).
pub(crate) const CHUNK_BANDS: usize = 16;

/// Hard drift ceiling for reusing a cached reference: a point beyond this fraction of a span
/// off-center is re-anchored (fresh pick) instead. Held at the `out_of_view` gate that already
/// filters the caller, so a reused reference is never worse than one the live path already trusts.
pub(crate) const REUSE_MAX_DRIFT: f64 = 0.7;


// ----------------------------------------------------------------------------
// Reference lookahead and pacing
// ----------------------------------------------------------------------------

/// Slack (octaves) on "the dive has arrived at this slot's target" — the width of the old install
/// window, kept so a pump landing just short of a target still installs instead of waiting a frame.
pub(crate) const PREFETCH_REACH_SLACK: f64 = 0.14;

/// Slot spacing (octaves). Sets the ACTIVE reference's peak lag between installs: an
/// install restores lag ≈ 1.0, and the next slot becomes installable when the view reaches
/// its window ⇒ peak active lag = 1.0 + spacing − 0.14. That peak MUST stay below
/// `PACE_LAG_LO` (1.5) and `DEEP_LAG_HOLD` (1.8), or the tail of every inter-install
/// interval rhythmically clips the pacer / freeze-reproject zones — the residual "visible
/// jerkiness from ~e400" with 1.0 spacing (peak 1.86: below ~e400 the reactive path patched
/// the tail in ~10–30 ms, past it builds cost 70–130 ms and lose the race at the fast dive
/// phase). 0.5 ⇒ peak lag ≈ 1.36 — clear of both thresholds.
pub(crate) const PREFETCH_OCT: f64 = 0.5;

/// Lookahead depth (slots × PREFETCH_OCT octaves = ~3 octaves, ~0.3 s of runway at the
/// fastest ~10 oct/s phase vs 0.1–0.6 s per build; consumption 2 installs/octave). Each
/// build's candidate scoring already fans out across all cores, so concurrent slots briefly
/// oversubscribe threads — harmless for compute-bound bursts.
pub(crate) const PREFETCH_SLOTS: usize = 6;

/// Time runway (seconds) the INTERACTIVE lookahead keeps queued ahead of a glide, so the queue
/// scales with the user's zoom-rate slider instead of covering a fixed 3 octaves: at 1.0×
/// (0.67 oct/s) `PREFETCH_SLOTS` already spans ~4.5 s; at 4.0× (2.67 oct/s) the same six slots
/// last 1.1 s — shorter than a deep build — so the slot count grows toward `PREFETCH_SLOTS_MAX`.
/// Spacing stays `PREFETCH_OCT` (the lag-safe value above); only the queue LENGTH moves.
pub(crate) const PREFETCH_RUNWAY_S: f64 = 3.0;

/// Ceiling on the rate-scaled interactive queue. Each held slot keeps a finished reference orbit
/// resident (megabytes at depth), and `PREFETCH_MAX_INFLIGHT` still bounds the CPU side.
pub(crate) const PREFETCH_SLOTS_MAX: usize = 12;

/// ⭐How many lookahead builds may be IN FLIGHT at once, as opposed to how many slots the
/// queue holds. Previously unbounded: the refill loop below spawns until the queue is
/// full, so whenever the queue drained it started six builds in the same millisecond —
/// visible in every crash log as five `building reference [lookahead]` lines sharing a
/// timestamp.
///
/// That is not the cheap burst the old comment assumed. `best_reference`'s candidate
/// scoring uses `std::thread::scope` with `available_parallelism()` threads PER CALL — a
/// fresh set each time, not a shared pool — so six concurrent builds put six times the
/// core count of bignum work up against the render thread. Measured on the 2026-08-09
/// 08:33 device loss, with the frame budget already pinned to the bootstrap so the GPU had
/// almost nothing to do: **8 frames in 3.8 s — ~475 ms per frame — for a 135×106 frame
/// doing 4e8 steps**, which is ~10 ms of GPU work on the dev 3080. The frames were not
/// GPU-bound; the main thread was starved.
///
/// Two is enough to keep a build overlapping the one being consumed while leaving the
/// machine to the renderer. The queue still covers its full depth — slots simply fill in
/// sequence instead of all at once.
pub(crate) const PREFETCH_MAX_INFLIGHT: usize = 2;

/// How far ahead (tour seconds) a hold build may start. Deep extensions cost 25–90 s of
/// wall clock; the pacer only ever DILATES tour time, so the real lead is at least this.
pub(crate) const HOLD_PREFETCH_LEAD_S: f64 = 120.0;

pub(crate) const DIVE_PROBE_S: f64 = 0.25;

pub(crate) const DEEP_LAG_HOLD: f64 = 1.8;


// ----------------------------------------------------------------------------
// Reference building and arithmetic
// ----------------------------------------------------------------------------

/// Extra orbit precision above the depth's exact requirement, so successive DEEPER rebuilds within
/// this band can extend the cached orbit (see [`try_reuse_reference`]) instead of recomputing it.
/// ⚠Not byte-neutral everywhere (measured 2026-10-17, `precision_tail` in fractadyne-core): a
/// bounded orbit (a minibrot's) stores the same df32 samples at any of these precisions, but an
/// orbit on a repelling cycle (a Misiurewicz point's) parts from a higher-precision build where its
/// rounding has grown into the samples, and escapes earlier: misiurewicz-4-1 at 1,416 / 1,721 /
/// 2,033 samples for the need, +128 and +256 bits. Each is a valid orbit to within its precision.
pub(crate) const REF_PREC_HEADROOM: usize = 128;

/// An orbit whose build took less than this is not written to the on-disk orbit cache
/// (`refcache_persist`) — a 5 ms orbit is not worth a 4 MB file, and a dive at moderate depth
/// would otherwise write one every rebuild. Only a NEW identity is held to it: a longer build of
/// an orbit already on disk always replaces it, however quick the extension was. At the live cap
/// this admits builds from roughly e300-e1000 on, where a rebuild first becomes something you wait
/// for.
pub(crate) const ORBIT_CACHE_MIN_BUILD_MS: f64 = 1000.0;

/// Default size limit of the on-disk orbit cache, in MB (user-settable in File ▸ Settings ▸
/// Reference cache…). One live-cap orbit is ~4 MB, so this holds ~250 extreme locations; a
/// full-quality 2,000,000-iteration orbit is 32 MB.
pub(crate) const ORBIT_CACHE_DEFAULT_MB: u32 = 1024;

/// BLA per-step linear tolerance (drops δz² with relative error ≤ this). Smaller ⇒ more
/// accurate but fewer/smaller skips; 1e-6 keeps pixel error negligible while still merging.
pub(crate) const BLA_EPS: f64 = 1.0e-6;


// ----------------------------------------------------------------------------
// Glitch correction
// ----------------------------------------------------------------------------

pub(crate) const CORRECT_WORK_BUDGET: u64 = 2_000_000_000;

/// Total CPU cost budget for one glitch-corrected render's reference builds — the front
/// build when the caller's request cannot be cloned, plus every correction pass's fresh
/// orbit + BLA tree — in **steps × bits²**, the unit `SA_COST_BUDGET` and
/// `DETECT_STEP_BUDGET` established for arbitrary-precision walks. Replaces the CPU half
/// of the old `GLITCH_CORRECT_BUDGET` wall clock (120 s): a wall-clock cut lands wherever
/// machine load happens to put it, and two runs of the SAME binary at 2.37e4000× differed
/// by 3–101 bytes with counters swinging 5% — a determinism contract cannot contain a
/// load-dependent stage. 3e14 ≈ the old 120 s intent on the dev machine (measured: the
/// e4001 detector walk spent ~8e13 in ~65 s at 13.4k bits).
pub(crate) const GLITCH_CPU_BUDGET: u64 = 300_000_000_000_000;

/// Total GPU **nominal-step** budget (glitched pixels × iterations, summed over the
/// correction passes) for one glitch-corrected render — the GPU half of the same
/// conversion. The BASE render is deliberately not priced: it is the frame itself (the
/// fallback renders it uncorrected anyway, so declining it saves nothing), and nominal
/// steps overprice a BLA/SA-skipping deep frame by orders of magnitude. Passes run with
/// SA off and a fresh per-pass BLA, so nominal is honest there. 4e12 ≈ ~80 s at the
/// ~50 Gsteps/s a no-skip corrective regime measures on the dev card — the regime the old
/// wall clock existed to bound (the corpus-14/15 dark-dendrite cores). Benign passes are
/// orders of magnitude under this; per-dispatch TDR safety is separate and unchanged
/// (`CORRECT_WORK_BUDGET` tiles each dispatch).
pub(crate) const GLITCH_GPU_BUDGET: u64 = 4_000_000_000_000;


// ----------------------------------------------------------------------------
// Reference caps and build-rate limits
// ----------------------------------------------------------------------------

/// Ceiling on the LIVE preview's reference-orbit LENGTH (samples) **while interacting**. At
/// extreme depth a non-escaping tip yields a full ~500k-iter reference — a ~4M-node BLA whose
/// build/upload per dive-refresh is what froze the window on boot/settle historically. Capping the
/// REFERENCE (not the pixel iteration) keeps every motion-path build cheap.
///
/// CRUCIAL: it must sit ABOVE the moderate-depth reference build (`ref_build_iter` ≈ `gpu_iter` +
/// headroom, ≈184k at ~1e205×). A reference that ESCAPES below the cap builds complete
/// (`partial=false`), so pixels iterate to the full `gpu_iter` by REBASING past it and the border
/// resolves. But truncating a reference that would have escaped just above the cap flips it to
/// `partial=true`, and the render then clamps `max_iter` to the (short) orbit length — leaving a
/// smooth, unresolved border (the ~1e205× session point escaped at 100002 and a 100k cap truncated
/// it 2 iterations early).
///
/// **SETTLED views are no longer bound by this** (`live_orbit_cap`, since the 6.3e63× spar blobs):
/// the adaptive iteration boost raises settled budgets past 256k at Misiurewicz spar fields, whose
/// near-neutral references are long-lived at ANY depth — the old "only bites past ~1e290×"
/// assumption was wrong there — and a partial reference shorter than the budget clamps pixels
/// into blobs. A settled build follows its budget instead; the device storage-binding cap
/// (`init_orbit_len_cap`, orbit + BLA sized together) is the remaining bound, so GPU memory stays
/// safe. Export keeps the full appetite (`orbit_len_cap = u32::MAX`).
pub(crate) const LIVE_REF_CAP: u32 = 256_000;

/// Reference builds per second that mean a spin rather than a workload. Healthy playback spawns
/// one reactive build plus at most `PREFETCH_SLOTS` lookahead builds per INSTALL, and installs run
/// ~2/octave — single digits per second even on the fastest dive. Set an order of magnitude above
/// that so it can only fire on a genuine runaway.
pub(crate) const BUILD_STORM_PER_S: u32 = 60;

/// Hard ceiling on lookahead reference builds per second (`playback_ref_prefetch`). A backstop, not
/// a policy: the queue's own bookkeeping should keep it near one build per install, and three
/// separate defects have each turned it into a spin. Well above any legitimate rate.
pub(crate) const PREFETCH_BUILDS_PER_S: u32 = 30;

/// Max iterates drawn by the interactive orbit overlay (shallow f64 path).
pub(crate) const ORBIT_MAX: usize = 512;

/// Deep (bignum) orbit cap — large enough to run past where nearby points' orbits
/// diverge (≈ the reference orbit's escape length) so the overlay responds to the
/// cursor; bounded for cost. Cached so it only recomputes when the cursor/view moves.
pub(crate) const ORBIT_MAX_DEEP: u32 = 8192;

/// Upper bound on a loaded/pasted `.fdn` location blob (untrusted input). An ordinary one is well
/// under 1 KB; this caps parse work without rejecting anything legitimate.
///
/// ⛔**It must hold everything the app itself writes** (review 2026-11-16, finding 14): at 256 KiB a
/// Life view's inline pattern (`MAX_VIEW_PATTERN`, 128 KiB) plus a custom gradient (up to ~86 KB at
/// 512 segments) plus a thumbnail (~66 KB) came to ~280 KB, and the app refused its own file and hid
/// it from the gallery. 1 MiB holds the largest of each (an L-system's `MAX_VIEW_SYSTEM` included).
pub(crate) const SHARE_MAX: usize = 1024 * 1024;


// ----------------------------------------------------------------------------
// Tour pacing
// ----------------------------------------------------------------------------

/// Deep-dive pipeline pacing window (octaves of `last_depth_lag`): below `LO` the dive runs at
/// full speed; above `HI` it's fully held (just under the mode-2 stale-reference spin/freeze
/// threshold ≈ 3 octaves); in between it proportionally slows. Shared by the script-playback
/// clock dilation (`advance_playback`) and the interactive zoom-velocity damping
/// (`paced_zoom_vel`) so both degrade the same way: the image stays sharp, the dive slows.
pub(crate) const PACE_LAG_LO: f64 = 1.5;

pub(crate) const PACE_LAG_HI: f64 = 2.8;


// ----------------------------------------------------------------------------
// Iteration budget
// ----------------------------------------------------------------------------

/// Hard ceiling on the user-settable iteration count (the Iterations slider max and the live
/// budget clamps). Was 500,000 — which the 2.6e72× Misiurewicz spar outgrew (measured: 33% of
/// samples still capped at 500k, ZERO at 1M — the view was fully resolvable, the app just refused
/// to try). Peer deep-zoomers (KF / Fraktaler-3 / Imagina) treat iterations as effectively
/// unbounded and users routinely run millions; 10M covers the depths our reference/precision
/// stack actually reaches. Live-path safety does NOT come from this number: per-frame cost is
/// bounded by the work budget / tiled settle / motion-res machinery, and non-escaping references
/// keep the `LIVE_REF_CAP` clamp (freeze guard). The AUTO appetite has its own tighter ceiling in
/// `recommended_max_iter`.
pub(crate) const MAX_ITER_LIMIT: u32 = 10_000_000;

// A location file's parser (`.kfr`, Imagina text) must not cut a count the app would accept: it
// once capped at 1,000,000 under this 10,000,000. Raise this, and that has to rise with it.
const _: () = assert!(fractadyne_core::LOCATION_MAX_ITERATIONS >= MAX_ITER_LIMIT);

/// Minimum fraction of a 56×56 coarse-preview probe that must ESCAPE for the preview to be worth
/// installing over the reprojected previous frame. Measured poles: a deep Misiurewicz view at the
/// preview's 16,384-iteration cap escapes NOTHING (0.0000 — solid black), while any view the
/// preview genuinely serves escapes most of the frame (corpus 06/08: the preview is
/// indistinguishable from the full render). 2% sits far from both.
pub(crate) const COARSE_PREVIEW_MIN_ESCAPED: f64 = 0.02;

/// Ceiling on the adaptive iteration boost multiplier. The old ×16 was a wall the Misiurewicz
/// spar family outgrew by ~1e82×: `zoom_iter_cap` there is ~72k, so even a maxed boost stopped at
/// ~1.15M while the field genuinely needs several million — the probe was still measuring "capped,
/// and raising helps" when the ceiling cut it off. 256× lets `zoom_iter_cap × boost` reach
/// `MAX_ITER_LIMIT` at any depth where that appetite is real; runaway protection is the job of the
/// stall/plateau evidence logic and the frame-budget machinery (cost-based), not this number.
pub(crate) const ITER_BOOST_MAX: f64 = 256.0;

/// Consecutive fruitless raises the adaptive iteration probe must see before it concludes the
/// view is genuinely interior and stops (see `build_params`). Three, because the measured worst
/// case — the 3.3e61× three-spar — stays at 100% capped through two raises before resolving on
/// the third. Too low and a starved view latches to a black screen; too high and a true interior
/// pays a few extra settle frames before reverting.
pub(crate) const ITER_STALL_LIMIT: u8 = 3;

/// Max GPU work per render (texels × iterations) before the OS GPU watchdog (TDR)
/// risks a device-lost crash. Supersampling auto-reduces to stay under this.
pub(crate) const WORK_BUDGET: u64 = 60_000_000_000;

/// The zoom-appropriate iteration cap, `ZOOM_ITER_BASE + octaves × ZOOM_ITER_PER_OCTAVE`
/// (`zoom_iter_cap`). It is what AUTO-iteration is allowed to ask for before the adaptive boost
/// multiplies it; an explicit count bypasses it entirely (`live_iter_budget`). Written inline until
/// 2026-08-15 — exactly the "critical number buried in a random block of code" this module exists
/// to end, and one the ledger refers to constantly as "2000 + 256/octave".
///
/// ⚠It is a CEILING on the ask, not an estimate of what a view needs: deep Misiurewicz spar fields
/// need multiples of it (hence `ITER_BOOST_MAX`), while a shallow escape-heavy view never
/// approaches it. Changing the slope moves every auto-iter view at every depth at once, so it is
/// the single riskiest number here to retune — test at e55/e61/e63/e72/e82/e94, never at one depth.
pub(crate) const ZOOM_ITER_BASE: f64 = 2000.0;
pub(crate) const ZOOM_ITER_PER_OCTAVE: f64 = 256.0;


// ----------------------------------------------------------------------------
// Arithmetic-mode thresholds
// ----------------------------------------------------------------------------

/// Magnification at/above which perturbation switches from the fast df32 δ to the
/// floatexp δ. df32 stays clean to ~1e30×; cross over before then with margin.
pub(crate) const PERT_FE_THRESHOLD: f64 = 1.0e28;

/// Magnification at/above which a JULIA view leaves direct mode for perturbation. Far below the
/// Mandelbrot threshold (1e4) because their direct-mode precision differs structurally: a
/// Mandelbrot pixel re-injects its df32 `c` EVERY iteration, so the per-pixel identity survives
/// f32 rounding noise; a Julia pixel's identity lives only in `z0`, entered once — measured
/// (2026-08-13, `--juliadive` + user report at J 4,362×): speckle from ~530×, hard
/// iteration-plateau "tessellation" patches by ~1000–4000×, healthy again at ≥1e4 where
/// perturbation takes over. 1e2 keeps a wide margin below the first measurable degradation;
/// perturbation is exact at any depth and the Julia reference machinery is the same one deep
/// dual views already use.
pub(crate) const PERT_JULIA_THRESHOLD: f64 = 1.0e2;


// ----------------------------------------------------------------------------
// Navigation timing
// ----------------------------------------------------------------------------

/// Continuous-zoom tuning.
pub(crate) const ZOOM_RATE: f64 = 0.462; // ln(2)/1.5 ≈ ~2× magnification per 1.5 s at full speed

/// Keep anti-aliasing off for this long after the last interaction, so rapid zoom
/// steps don't each trigger a full-AA render (which felt laggy).
pub(crate) const SETTLE_DELAY: f64 = 0.18;
