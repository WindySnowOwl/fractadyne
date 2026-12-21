//! GPU validation self-test (`--selftest`): renders controlled views and cross-checks the
//! render paths against each other, against arbitrary-precision/CPU oracles, and against
//! golden images. Writes a verifiable Markdown report. (Exact numeric ground truth lives in
//! `fractadyne-core` unit tests; this validates the visual/render pipeline.)

use crate::{
    gather_system_info, mandel_escapes, utc_string, version_string, ColoringLabel, FractadyneApp,
    FractalKind,
};
use fractadyne_core::Viewport;

/// Plain-f64 **smooth** Mandelbrot dwell, matching the shader exactly (bailout 256,
/// `smooth = iter + 1 − log₂(½·ln|z|² / ln2)`). f64 is dead-accurate at the depths the
/// self-test uses, so this is independent ground truth for the GPU perturbation path.
fn mandel_smooth_f64(cx: f64, cy: f64, max: u32) -> Option<f32> {
    const BAIL2: f64 = 256.0 * 256.0;
    let (mut zx, mut zy) = (0.0_f64, 0.0_f64);
    for iter in 1..=max {
        let (nzx, nzy) = (zx * zx - zy * zy + cx, 2.0 * zx * zy + cy);
        zx = nzx;
        zy = nzy;
        let m2 = zx * zx + zy * zy;
        if m2 > BAIL2 {
            let nu = (m2.ln() * 0.5 / std::f64::consts::LN_2).ln() / std::f64::consts::LN_2;
            return Some(iter as f32 + 1.0 - nu as f32);
        }
    }
    None
}

/// FNV-1a 64-bit checksum (no deps) — a content fingerprint for golden images so a
/// third party can confirm they're looking at the same reference bytes.
/// The outline trap's drawing in the self-tests (coloring plan F4, part 4): a closed triangle and an
/// open zigzag across it, a shape none of the built-in ones is.
fn selftest_outline() -> fractadyne_core::outline::Outline {
    let tri = vec![[0.0, 1.0], [0.866, -0.5], [-0.866, -0.5], [0.0, 1.0]];
    let zig = vec![[-0.6, 0.2], [-0.2, -0.1], [0.2, 0.2], [0.6, -0.1]];
    fractadyne_core::outline::Outline::from_paths(&[tri, zig]).expect("the self-test's outline")
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Golden tolerances when running on the SAME GPU the goldens were blessed on: essentially
/// exact, with just enough room for driver-level noise.
const GOLDEN_MAX_STRICT: u32 = 10;
const GOLDEN_MEAN_STRICT: f64 = 2.0;

/// Golden tolerance when running on a DIFFERENT GPU from the one that blessed them.
///
/// Cross-vendor floating point legitimately disagrees: fma contraction, rounding, and — as the
/// 2026-08-14 measurements showed — whether the shader compiler preserves the df32 error-free
/// transforms at all. A pixel one iteration either side of an escape boundary lands somewhere
/// else entirely in a cycling palette, so `maxΔ` saturates at 255 on a perfectly healthy render
/// and is useless here; only the MEAN carries signal.
///
/// Calibrated against real hardware rather than guessed. An RX 6800 XT (whose Vulkan compiler
/// keeps the transforms, so its arithmetic differs from the reference 3080's by more than
/// rounding) produced meanΔ ≤ 0.1 on seven of the seventeen goldens, 0.5–0.9 on five, 2.8–4.6 on
/// three, and 19.15 / 16.51 on the two deep multibrots. This threshold sits above that worst
/// legitimate case while staying far below a structurally wrong render — an all-black or
/// misframed image scores 100+, so the check still catches real breakage.
///
/// This mode is INFORMATIONAL, never a release gate: the gate is exact-on-the-reference-GPU, and
/// the report always prints the numbers so a human can judge.
const GOLDEN_MEAN_CROSS_GPU: f64 = 24.0;

/// A check group: runs its checks, pushing each into the suite as it is judged.
type Group = fn(&mut crate::FractadyneApp, &eframe::wgpu::Device, &eframe::wgpu::Queue, &mut Suite);

/// Whether a group runs in a bare `--selftest` or only when `--selftest-filter` names it
/// (`OPT_IN_GROUPS`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Gate {
    Always,
    OptIn,
}

/// Every check group in the order `run_selftest` runs them, before the goldens and bench-matrix.
/// Each lives in its own file under `harness/selftest/` (hygiene stage 7e; until then they were
/// one 17,000-line function).
#[rustfmt::skip]
const RUN_ORDER: &[(&str, Gate, Group)] = &[
    ("speed-probe", Gate::Always, crate::FractadyneApp::group_speed_probe),
    ("iter-chunk", Gate::Always, crate::FractadyneApp::group_iter_chunk),
    ("live-split", Gate::Always, crate::FractadyneApp::group_live_split),
    ("cycle-check", Gate::Always, crate::FractadyneApp::group_cycle_check),
    ("cycle-check", Gate::Always, crate::FractadyneApp::group_cycle_check_2),
    ("honest-step", Gate::Always, crate::FractadyneApp::group_honest_step),
    ("julia-critical", Gate::Always, crate::FractadyneApp::group_julia_critical),
    ("iter-chunk", Gate::Always, crate::FractadyneApp::group_iter_chunk_2),
    ("worker", Gate::Always, crate::FractadyneApp::group_worker),
    ("renorm", Gate::Always, crate::FractadyneApp::group_renorm),
    ("ref-reuse", Gate::Always, crate::FractadyneApp::group_ref_reuse),
    ("ref-overlap", Gate::Always, crate::FractadyneApp::group_ref_overlap),
    ("orbit-cache", Gate::Always, crate::FractadyneApp::group_orbit_cache),
    ("view-thumb", Gate::Always, crate::FractadyneApp::group_view_thumb),
    ("deep-location", Gate::OptIn, crate::FractadyneApp::group_deep_location),
    ("export-contain", Gate::Always, crate::FractadyneApp::group_export_contain),
    ("width-independence", Gate::Always, crate::FractadyneApp::group_width_independence),
    ("colour-box", Gate::Always, crate::FractadyneApp::group_colour_box),
    ("de-pixels", Gate::Always, crate::FractadyneApp::group_de_pixels),
    ("de-dip", Gate::Always, crate::FractadyneApp::group_de_dip),
    ("palette-fade", Gate::Always, crate::FractadyneApp::group_palette_fade),
    ("iter-chunk", Gate::Always, crate::FractadyneApp::group_iter_chunk_3),
    ("fe-df32-probe", Gate::OptIn, crate::FractadyneApp::group_fe_df32_probe),
    ("numeric", Gate::Always, crate::FractadyneApp::group_numeric),
    ("symmetry", Gate::Always, crate::FractadyneApp::group_symmetry),
    ("abs-family", Gate::Always, crate::FractadyneApp::group_abs_family),
    ("custom-formula", Gate::Always, crate::FractadyneApp::group_custom_formula),
    ("custom-dip", Gate::Always, crate::FractadyneApp::group_custom_dip),
    ("life", Gate::Always, crate::FractadyneApp::group_life),
    ("lsystem", Gate::Always, crate::FractadyneApp::group_lsystem),
    ("multibrot-sa", Gate::Always, crate::FractadyneApp::group_multibrot_sa),
    ("multibrot-sa", Gate::Always, crate::FractadyneApp::group_multibrot_sa_2),
    ("bla", Gate::Always, crate::FractadyneApp::group_bla),
    ("aux-bla", Gate::Always, crate::FractadyneApp::group_aux_bla),
    ("aux-series", Gate::Always, crate::FractadyneApp::group_aux_series),
    ("angle", Gate::Always, crate::FractadyneApp::group_angle),
    ("band-texture", Gate::Always, crate::FractadyneApp::group_band_texture),
    ("stat-layer", Gate::Always, crate::FractadyneApp::group_stat_layer),
    ("stat-layer-fit", Gate::Always, crate::FractadyneApp::group_stat_layer_fit),
    ("stat-bump", Gate::Always, crate::FractadyneApp::group_stat_bump),
    ("stat-gloss", Gate::Always, crate::FractadyneApp::group_stat_gloss),
    ("count-base", Gate::Always, crate::FractadyneApp::group_count_base),
    ("view-rotation", Gate::Always, crate::FractadyneApp::group_view_rotation),
    ("trap-tail-zero", Gate::Always, crate::FractadyneApp::group_trap_tail_zero),
    ("trap-tail-repeat", Gate::Always, crate::FractadyneApp::group_trap_tail_repeat),
    ("trap-windows", Gate::Always, crate::FractadyneApp::group_trap_windows),
    ("trap-walk", Gate::Always, crate::FractadyneApp::group_trap_walk),
    ("formula-params", Gate::Always, crate::FractadyneApp::group_formula_params),
    ("formula-slice", Gate::Always, crate::FractadyneApp::group_formula_slice),
    ("trap-fit-view", Gate::Always, crate::FractadyneApp::group_trap_fit_view),
    ("basins", Gate::Always, crate::FractadyneApp::group_basins),
    ("period-inside", Gate::Always, crate::FractadyneApp::group_period_inside),
    ("settled-basins", Gate::Always, crate::FractadyneApp::group_settled_basins),
    ("mass-motion", Gate::Always, crate::FractadyneApp::group_mass_motion),
    ("optics", Gate::Always, crate::FractadyneApp::group_optics),
    ("angle-colorings", Gate::Always, crate::FractadyneApp::group_angle_colorings),
    ("orbit-shape", Gate::Always, crate::FractadyneApp::group_orbit_shape),
    ("main-stack", Gate::Always, crate::FractadyneApp::group_main_stack),
    ("trap-tail", Gate::Always, crate::FractadyneApp::group_trap_tail),
    ("trap-place", Gate::Always, crate::FractadyneApp::group_trap_place),
    ("consistency", Gate::Always, crate::FractadyneApp::group_consistency),
    ("counters", Gate::Always, crate::FractadyneApp::group_counters),
    ("catalog", Gate::Always, crate::FractadyneApp::group_catalog),
    ("live-res", Gate::Always, crate::FractadyneApp::group_live_res),
    ("retreat", Gate::Always, crate::FractadyneApp::group_retreat),
    ("worker-families", Gate::Always, crate::FractadyneApp::group_worker_families),
    ("walk-state", Gate::Always, crate::FractadyneApp::group_walk_state),
    ("value-stop", Gate::Always, crate::FractadyneApp::group_value_stop),
    ("value-drawn", Gate::Always, crate::FractadyneApp::group_value_drawn),
    ("value-false-stop", Gate::Always, crate::FractadyneApp::group_value_false_stop),
    ("value-motion", Gate::Always, crate::FractadyneApp::group_value_motion),
    ("hold-view", Gate::Always, crate::FractadyneApp::group_hold_view),
    ("expmap", Gate::Always, crate::FractadyneApp::group_expmap),
    ("assemble", Gate::Always, crate::FractadyneApp::group_assemble),
    ("settings-quarantine", Gate::Always, crate::FractadyneApp::group_settings_quarantine),
    ("iter-budget", Gate::Always, crate::FractadyneApp::group_iter_budget),
    ("nr-zoom", Gate::Always, crate::FractadyneApp::group_nr_zoom),
    ("nr-zoom", Gate::Always, crate::FractadyneApp::group_nr_zoom_2),
    ("ref-pick", Gate::Always, crate::FractadyneApp::group_ref_pick),
    ("coords", Gate::Always, crate::FractadyneApp::group_coords),
    ("curated-poi", Gate::Always, crate::FractadyneApp::group_curated_poi),
    ("script", Gate::Always, crate::FractadyneApp::group_script),
    ("metadata", Gate::Always, crate::FractadyneApp::group_metadata),
    ("display", Gate::Always, crate::FractadyneApp::group_display),
    ("view-coloring", Gate::Always, crate::FractadyneApp::group_view_coloring),
    ("band-seams", Gate::Always, crate::FractadyneApp::group_band_seams),
    ("palette-aa", Gate::Always, crate::FractadyneApp::group_palette_aa),
    ("color-sig", Gate::Always, crate::FractadyneApp::group_color_sig),
    ("color-sig", Gate::Always, crate::FractadyneApp::group_color_sig_2),
    ("round-trip", Gate::Always, crate::FractadyneApp::group_round_trip),
    ("coloring-reset", Gate::Always, crate::FractadyneApp::group_coloring_reset),
    ("fringe", Gate::Always, crate::FractadyneApp::group_fringe),
    ("lanes", Gate::Always, crate::FractadyneApp::group_lanes),
    ("hook", Gate::Always, crate::FractadyneApp::group_hook),
    ("transfer", Gate::Always, crate::FractadyneApp::group_transfer),
    ("palette-adjust", Gate::Always, crate::FractadyneApp::group_palette_adjust),
    ("equalize", Gate::Always, crate::FractadyneApp::group_equalize),
    ("tour-equalize", Gate::Always, crate::FractadyneApp::group_tour_equalize),
    ("video-equalize", Gate::Always, crate::FractadyneApp::group_video_equalize),
    ("tour-formula-values", Gate::Always, crate::FractadyneApp::group_tour_formula_values),
    ("tour-coloring", Gate::Always, crate::FractadyneApp::group_tour_coloring),
    ("tour-trap-fit", Gate::Always, crate::FractadyneApp::group_tour_trap_fit),
    ("tour-frame-view", Gate::Always, crate::FractadyneApp::group_tour_frame_view),
    ("trap-equalize", Gate::Always, crate::FractadyneApp::group_trap_equalize),
    ("lossy-formats", Gate::Always, crate::FractadyneApp::group_lossy_formats),
    ("palette-oklab", Gate::Always, crate::FractadyneApp::group_palette_oklab),
    ("edges", Gate::Always, crate::FractadyneApp::group_edges),
    ("equipotentials", Gate::Always, crate::FractadyneApp::group_equipotentials),
    ("relief", Gate::Always, crate::FractadyneApp::group_relief),
    ("julia-link", Gate::Always, crate::FractadyneApp::group_julia_link),
    ("coloring-matrix-quick", Gate::Always, crate::FractadyneApp::group_coloring_matrix_quick),
    ("appearance", Gate::Always, crate::FractadyneApp::group_appearance),
    ("replay", Gate::Always, crate::FractadyneApp::group_replay),
    ("checklist", Gate::Always, crate::FractadyneApp::group_checklist),
];

/// The check groups `--selftest-list` prints: every `want("…")` tag in this file
/// (`every_want_group_is_listed`), so a group can be found and run on its own. Kept compact by hand
/// (rustfmt would set every tag on a line of its own, a hundred lines).
#[rustfmt::skip]
pub(crate) const GROUPS: &[&str] = &[
    "numeric", "symmetry", "abs-family", "custom-formula", "custom-dip", "life", "lsystem", "multibrot-sa", "bla", "aux-bla", "aux-series", "angle", "trap-place",
    "consistency", "counters", "iter-budget", "iter-chunk", "renorm", "live-split", "worker", "nr-zoom", "coords",
    "curated-poi", "ref-pick", "ref-reuse", "ref-overlap", "orbit-cache", "script", "metadata", "view-coloring",
    "display", "catalog", "goldens", "bench-matrix", "live-res", "appearance", "band-seams", "palette-aa",
    "checklist", "replay", "settings-quarantine", "expmap", "assemble", "de-pixels", "de-dip",
    "colour-box", "cycle-check", "export-contain", "honest-step", "julia-critical", "palette-fade", "retreat", "view-thumb",
    "width-independence", "coloring-matrix-quick", "color-sig", "coloring-reset", "julia-link", "fringe", "round-trip",
    "lanes", "hook", "transfer", "edges", "equipotentials", "relief", "equalize", "palette-oklab",
    "tour-equalize", "video-equalize", "trap-equalize", "lossy-formats", "tour-trap-fit", "tour-frame-view", "trap-tail",
    "band-texture",
    "stat-layer", "stat-layer-fit", "stat-bump", "stat-gloss", "count-base", "view-rotation", "basins", "main-stack",
    "angle-colorings", "walk-state", "worker-families", "hold-view", "trap-tail-zero", "trap-fit-view",
    "trap-tail-repeat", "formula-params", "tour-formula-values", "formula-slice", "value-stop", "value-drawn",
    "value-false-stop", "value-motion", "trap-windows", "trap-walk",
    "period-inside", "orbit-shape", "speed-probe", "palette-adjust", "tour-coloring",
    "settled-basins",
    "mass-motion", "optics",
];

/// A Multibrot 7 minibrot with the reference inside it, for the df32 loop's exact-repeat checks:
/// its center, and the height of a view that frames it (the minibrot is 3.3e-8 across).
const MB7_MINIBROT: [&str; 2] = ["0.77409898094802687130", "0.24418224534626276068"];
const MB7_MINIBROT_SPAN: f64 = 5.54e-8;
/// A Multibrot 4 Julia set most of whose iterations, in the direct loop, are the inside's, for the
/// checks that time the exact-repeat check there.
const MB4_JULIA_C: (f64, f64) = (0.3229505482631078, 0.9832962099634425);

/// Groups that run ONLY when named. ⛔Kept out of `GROUPS` so a bare `--selftest` never pays for
/// them — each costs minutes, not milliseconds. Which means a full run never runs them either: it
/// says so at its end (`opt_in_not_run`), and the release checklist requires each to have been run
/// once per release (its Release gates rows, `run:--selftest --selftest-filter NAME`). Every `opt_in("…")` in
/// this file must be named here (`every_opt_in_group_is_registered`).
pub(crate) const OPT_IN_GROUPS: &[(&str, &str)] = &[
    (
        "deep-location",
        "the deepest tracked location (9.98e60205×) — ~9 HOURS: a ~200,000-bit orbit to a 2,000,000 ask",
    ),
    (
        "fe-df32-probe",
        "diagnostic: where df32 and floatexp disagree, which one a bignum oracle sides with (~1 min)",
    ),
];

/// The golden set that judges a card, and how (W8, per-card sets).
///
/// The goldens are exact on the card that blessed them and only cross-GPU-tolerant elsewhere, so a
/// card compared against another card's images can never go red on a few wrong pixels — and the
/// card that fails was exactly the one judged loosely. A card may therefore have its OWN set,
/// `validation/golden/<adapter slug>/`, whose `BLESSED-GPU.txt` names it; the set in
/// `validation/golden/` itself stays the REFERENCE card's (the release gate's, declared in
/// `scripts/release_checklist.py`), and the only set the release packages ship.
#[derive(Debug, PartialEq)]
struct GoldenSet {
    /// Where this card's goldens are read from.
    dir: std::path::PathBuf,
    /// Compared at the strict tolerance (this card blessed `dir`).
    strict: bool,
    /// `dir` is this card's own set, not the reference.
    own: bool,
}

fn marker_names(dir: &std::path::Path, gpu: &str) -> Option<bool> {
    let g = std::fs::read_to_string(dir.join("BLESSED-GPU.txt")).ok()?;
    let g = g.trim();
    (!g.is_empty()).then(|| g == gpu.trim())
}

/// The set that judges `gpu` under `golden` (the reference folder): its own set when one exists,
/// else the reference set — strict when the reference was blessed on this card, and also when its
/// marker is absent (a missing file must never silently loosen the gate).
fn golden_set_in(golden: &std::path::Path, gpu: &str) -> GoldenSet {
    let own = golden.join(crate::calibration::slug(gpu));
    if marker_names(&own, gpu) == Some(true) {
        return GoldenSet { dir: own, strict: true, own: true };
    }
    GoldenSet { dir: golden.to_path_buf(), strict: marker_names(golden, gpu) != Some(false), own: false }
}

/// Where `--bless` on `gpu` writes. Blessing on the reference card (or before any bless) writes
/// the reference set; on any other card it writes that card's OWN set, which moves nothing. Only
/// `--bless-new-adapter` overwrites the reference set from another card — that MOVES the release
/// gate's reference adapter, so it takes the flag, and `scripts/checklist_coverage.py` holds the
/// marker to the checklist's declared `REFERENCE_ADAPTER`.
fn bless_dir_in(golden: &std::path::Path, gpu: &str, new_adapter: bool) -> std::path::PathBuf {
    if new_adapter || marker_names(golden, gpu) != Some(false) {
        golden.to_path_buf()
    } else {
        golden.join(crate::calibration::slug(gpu))
    }
}

/// The opt-in groups a run with this `--selftest-filter` does NOT run (the rule `opt_in` applies).
fn opt_in_not_run(filter: Option<&str>) -> Vec<&'static str> {
    OPT_IN_GROUPS
        .iter()
        .map(|(g, _)| *g)
        .filter(|g| !filter.is_some_and(|f| g.to_ascii_lowercase().contains(f)))
        .collect()
}

/// Runs `work` on a thread of its own (`name`) and waits for it here, stamping liveness (`alive`)
/// only when `steps()` has moved since the last look, every `poll`: progress is life, a stall is
/// not, so a build that wedges still lets the watchdog's stall clock run out (the export progress
/// pump's rule, `diag::progress_pump`). `note` hears the count every 30 s while it moves. `None`
/// when the thread could not start or panicked.
///
/// The self-test is one call on the frame loop's thread, so that thread still waits; what changes
/// is that it waits alive. The deep-location reference was built ON that thread, which stamped
/// nothing for 6,707 s: the watchdog's 224 `possible hang` lines failed the run's log check though
/// its check passed (release gate step 146 on beta.21, 2026-10-24).
fn wait_alive<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
    steps: impl Fn() -> u64,
    mut alive: impl FnMut(),
    mut note: impl FnMut(u64),
    poll: std::time::Duration,
) -> Option<T> {
    let handle = std::thread::Builder::new().name(name.to_owned()).spawn(work).ok()?;
    let mut last = steps();
    let mut noted = std::time::Instant::now();
    while !handle.is_finished() {
        std::thread::sleep(poll);
        let now = steps();
        if now != last {
            last = now;
            alive();
            if noted.elapsed() >= std::time::Duration::from_secs(30) {
                noted = std::time::Instant::now();
                note(now);
            }
        }
    }
    handle.join().ok()
}

/// Per-channel 8-bit image difference: `(max abs, mean abs)`. Mismatched sizes → worst.
fn img_diff(a: &[u8], b: &[u8]) -> (u32, f64) {
    if a.len() != b.len() || a.is_empty() {
        return (255, 255.0);
    }
    let (mut max, mut sum) = (0u32, 0u64);
    for (&x, &y) in a.iter().zip(b) {
        let d = (x as i32 - y as i32).unsigned_abs();
        if d > max {
            max = d;
        }
        sum += d as u64;
    }
    (max, sum as f64 / a.len() as f64)
}


/// Frame predicates for the appearance checks (design/checklist-automation.md).
///
/// The manual checklist says things like "coloring visibly changes and produces a coherent image
/// (no all-black, all-white, or uniform flat frame)". These turn that into numbers.
///
/// ⚠A differential check ("A and B differ") is worthless on its own: it passes when one of them
/// is a blank frame, which is the failure it was written to catch. `coherent` must be asserted on
/// BOTH sides first, and every caller below does. The coloring matrix judges its cells by the same
/// three (`coloring_matrix`).
pub(crate) mod frame {
    /// Rec.709 luma of an RGBA8 buffer, one byte per pixel out.
    fn luma(px: &[u8]) -> Vec<f32> {
        px.chunks_exact(4)
            .map(|p| 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32)
            .collect()
    }

    /// Tonal spread and how many 16-level buckets are occupied. A real fractal frame has both;
    /// all-black, all-white and uniform-flat frames have neither.
    pub(crate) fn coherence(px: &[u8]) -> (f32, usize) {
        let l = luma(px);
        if l.is_empty() {
            return (0.0, 0);
        }
        let mean = l.iter().sum::<f32>() / l.len() as f32;
        let var = l.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / l.len() as f32;
        let mut buckets = [0u32; 16];
        for v in &l {
            buckets[((v / 16.0) as usize).min(15)] += 1;
        }
        // A bucket counts only if it holds ≥0.5% of the frame, so dithering noise in an otherwise
        // flat frame cannot fake tonal range.
        let floor = (l.len() as f32 * 0.005) as u32;
        (var.sqrt(), buckets.iter().filter(|&&c| c > floor).count())
    }

    /// Does this look like a rendered image rather than a flat fill?
    ///
    /// The bar is FLATNESS, which is what the checklist row asks for - "no all-black,
    /// all-white, or uniform flat frame" - not prettiness. A first attempt at stddev ≥ 6 with
    /// ≥ 3 buckets rejected orbit-trap and binary renders, which are legitimately low-contrast
    /// at a shallow view; tightening past the stated requirement would have turned a real
    /// check into a taste argument. `the flat-frame control is rejected` pins the other end,
    /// so this cannot be loosened into something that accepts everything.
    ///
    /// Occupied-bucket count is NOT part of the verdict. It was, and it failed the binary
    /// render: two-tone output puts nearly every pixel in one 16-level band while being far
    /// from the other, giving stddev 10.6 across a single bucket. Spread alone separates that
    /// cleanly from the flat control's 0.3 - a 30x margin - and does not punish an image for
    /// having few distinct tones, which is not what "flat" means.
    pub(crate) fn coherent(px: &[u8]) -> bool {
        let (sd, b) = coherence(px);
        let _ = b; // reported as diagnostics; the verdict is spread alone, see above
        sd >= 1.0
    }

    /// Mean absolute per-channel difference. Same-size buffers only.
    pub(crate) fn distance(a: &[u8], b: &[u8]) -> f64 {
        if a.len() != b.len() || a.is_empty() {
            return f64::INFINITY;
        }
        let mut sum = 0u64;
        for (x, y) in a.iter().zip(b) {
            sum += (*x as i32 - *y as i32).unsigned_abs() as u64;
        }
        sum as f64 / a.len() as f64
    }

    /// A frame reduced to the means of `runs` equal runs of its leading bytes, to compare many
    /// frames pair by pair: 190 palettes make 17,955 pairs, which frame against frame took minutes.
    /// ⭐The distance of two signatures is at most the [`distance`] of the bytes they cover (a run's
    /// mean moves no more than its bytes do, on average), so a pair the signatures call different
    /// IS different; a check on signatures is the same check, made stricter.
    pub(crate) fn signature(px: &[u8], runs: usize) -> Vec<f32> {
        let run = px.len() / runs.max(1);
        if run == 0 {
            return px.iter().map(|&b| b as f32).collect();
        }
        px.chunks_exact(run)
            .take(runs)
            .map(|c| (c.iter().map(|&b| b as u64).sum::<u64>() as f64 / run as f64) as f32)
            .collect()
    }

    /// Mean absolute difference of two [`signature`]s, on the byte scale of [`distance`].
    pub(crate) fn signature_distance(a: &[f32], b: &[f32]) -> f64 {
        if a.len() != b.len() || a.is_empty() {
            return f64::INFINITY;
        }
        a.iter().zip(b).map(|(x, y)| (x - y).abs() as f64).sum::<f64>() / a.len() as f64
    }

    /// Mean absolute luma step between horizontally adjacent pixels — the aliasing measure from
    /// the live-normalization work. High means salt-and-pepper speckle; low means smooth bands.
    /// Doubles as an edge-energy measure for the anti-aliasing rows.
    pub(super) fn neighbour_step(px: &[u8], w: u32) -> f64 {
        let l = luma(px);
        let w = w as usize;
        if w < 2 || l.len() < w * 2 {
            return 0.0;
        }
        let (mut sum, mut n) = (0.0f64, 0u64);
        for row in l.chunks_exact(w) {
            for pair in row.windows(2) {
                sum += (pair[1] - pair[0]).abs() as f64;
                n += 1;
            }
        }
        if n == 0 { 0.0 } else { sum / n as f64 }
    }
}

/// A check as it ran: SKIPPED when the slow-GPU guard refused a pass it needed (`slow_gpu`), which
/// is neither a pass nor a failure of the code under test.
struct Ran {
    check: SelfCheck,
    /// Why it did not run, when it did not.
    skipped: Option<String>,
    /// The dearest pass the guard priced while it ran, ms.
    peak_ms: f64,
    /// Wall time since the previous check was pushed: this check's own time, setup included.
    wall_ms: u128,
}

/// The guard's refusal count when the last check was pushed: a refusal since then belongs to the
/// next check pushed, which is the one whose work was refused (the checks run one at a time).
static GUARD_SEEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Catch up with refusals that belong to no check (the goldens keep their own count).
fn guard_sync() {
    GUARD_SEEN.store(fractadyne_gpu::dispatch_guard::refusals(), std::sync::atomic::Ordering::Relaxed);
}

/// The Result column of a skipped check: what was refused.
fn skip_reason(refused: u64) -> String {
    let more = if refused > 1 { format!(" ({refused} passes refused)") } else { String::new() };
    match fractadyne_gpu::dispatch_guard::last_refusal() {
        Some(r) => format!(
            "SKIPPED — not run on this GPU: a pass priced at up to {:.0} ms ({:.2e} nominal steps, mode {}), over the {:.0} ms limit{more}",
            r.est_ms, r.steps as f64, r.mode, r.limit_ms
        ),
        None => format!("SKIPPED — a pass was refused on this GPU{more}"),
    }
}

/// A check group's dealings with the slow-GPU guard: how many of its passes were refused, and how
/// many checks it reported (and skipped) meanwhile. ⚠Many checks report only when their render
/// SUCCEEDS (`if let (Some(a), Some(b)) = …`): on a card the guard refuses, they do not appear at all
/// (a GT 710-speed simulation reported 351 of 547). The per-check SKIPPED rows cannot count those;
/// a group with refused passes is reported as INCOMPLETE instead, whatever shape its checks take.
#[derive(Clone, Debug, Default, PartialEq)]
struct GroupTally {
    tag: String,
    refused: u64,
    reported: u64,
    skipped: u64,
    /// Renders that failed with a GPU error while the group ran ([`RENDER_ERRORS`]).
    errors: u64,
}

/// The group open now: its tag and the counters' readings when it opened, so [`close_group`] can
/// take the differences.
struct GroupOpen {
    tag: String,
    refused: u64,
    reported: u64,
    skipped: u64,
    errors: u64,
}
static GROUP_OPEN: std::sync::Mutex<Option<GroupOpen>> = std::sync::Mutex::new(None);
/// Closed groups, one row per tag (a tag that opens again adds to its row), in first-seen order.
static GROUP_TALLIES: std::sync::Mutex<Vec<GroupTally>> = std::sync::Mutex::new(Vec::new());
/// Checks pushed, and of them skipped (`push_ran`).
static REPORTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SKIPPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Renders that failed with a GPU error (`GPU ERROR` in the log). ⭐Each counts as one more check
/// the run did not pass: many checks report only when their render succeeds (`if let Some(px) =
/// render(..)`), so a wgpu error left no row behind, the suite shrank by that check and the
/// verdict stayed green (hygiene review 2026-12-19, HRN-14). A failed golden shows in its own row
/// and here.
pub(crate) static RENDER_ERRORS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A render that failed: the `[selftest] GPU ERROR (what): e` line it always printed, and one more
/// in [`RENDER_ERRORS`], unless the slow-GPU guard refused the pass (`TooSlowForThisGpu`): a
/// refusal is the guard's own count and makes its group INCOMPLETE, not a failed check, since an
/// uncalibrated card is allowed them. Every render site here and in the group files calls this.
pub(crate) fn gpu_error(e: &fractadyne_gpu::GpuError, what: &str) {
    if !matches!(e, fractadyne_gpu::GpuError::TooSlowForThisGpu { .. }) {
        RENDER_ERRORS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    eprintln!("[selftest] GPU ERROR ({what}): {e}");
}

/// Close the open group, if any, into [`GROUP_TALLIES`].
fn close_group() {
    use std::sync::atomic::Ordering::Relaxed;
    let open = GROUP_OPEN.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(o) = open {
        let t = GroupTally {
            tag: o.tag,
            refused: fractadyne_gpu::dispatch_guard::refusals() - o.refused,
            reported: REPORTED.load(Relaxed) - o.reported,
            skipped: SKIPPED.load(Relaxed) - o.skipped,
            errors: RENDER_ERRORS.load(Relaxed) - o.errors,
        };
        let mut groups = GROUP_TALLIES.lock().unwrap_or_else(|e| e.into_inner());
        add_tally(&mut groups, t);
    }
}

/// Add `t` to its tag's row, or start one.
fn add_tally(groups: &mut Vec<GroupTally>, t: GroupTally) {
    match groups.iter_mut().find(|g| g.tag == t.tag) {
        Some(g) => {
            g.refused += t.refused;
            g.reported += t.reported;
            g.skipped += t.skipped;
            g.errors += t.errors;
        }
        None => groups.push(t),
    }
}

/// A group gate (`want` / `opt_in`) let `tag` run: it is the open group from here.
fn enter_group(tag: &str) {
    use std::sync::atomic::Ordering::Relaxed;
    close_group();
    *GROUP_OPEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(GroupOpen {
        tag: tag.to_string(),
        refused: fractadyne_gpu::dispatch_guard::refusals(),
        reported: REPORTED.load(Relaxed),
        skipped: SKIPPED.load(Relaxed),
        errors: RENDER_ERRORS.load(Relaxed),
    });
}

/// The groups the guard refused a pass in, or a render failed with a GPU error in, the goldens
/// aside (each golden reports a row whatever happens to its render).
fn incomplete_groups(groups: &[GroupTally]) -> Vec<GroupTally> {
    groups.iter().filter(|g| (g.refused > 0 || g.errors > 0) && g.tag != "goldens").cloned().collect()
}

/// One row of the validation report.
/// Stream each check result the moment it lands (design/diagnostics.md D2.3): a suite that
/// buffers everything to the end cannot name its slow or hung check — this one names it live,
/// with the elapsed time since the previous check (which includes this check's own setup).
fn push_check(checks: &mut Vec<Ran>, last: &mut std::time::Instant, c: SelfCheck) {
    let now = fractadyne_gpu::dispatch_guard::refusals();
    let prev = GUARD_SEEN.swap(now, std::sync::atomic::Ordering::Relaxed);
    let skipped = (now > prev).then(|| skip_reason(now - prev));
    push_ran(checks, last, c, skipped);
}

/// [`push_check`] for a check computed in a batch before any of it was pushed (bench-matrix): the
/// caller knows whether a pass of THIS check was refused.
fn push_judged(checks: &mut Vec<Ran>, last: &mut std::time::Instant, c: SelfCheck, refused: bool) {
    guard_sync();
    push_ran(checks, last, c, refused.then(|| skip_reason(1)));
}

fn push_ran(checks: &mut Vec<Ran>, last: &mut std::time::Instant, c: SelfCheck, skipped: Option<String>) {
    let ms = last.elapsed().as_millis();
    *last = std::time::Instant::now();
    let peak_ms = fractadyne_gpu::dispatch_guard::take_peak_ms();
    eprintln!(
        "[selftest {:>7}ms] {} {} — {}",
        ms,
        match (&skipped, c.pass) {
            (Some(_), _) => "SKIP",
            (None, true) => "PASS",
            (None, false) => "FAIL",
        },
        c.name,
        skipped.as_deref().unwrap_or(&c.result)
    );
    if crate::diag::trace_on("guard") {
        crate::diag::trace("guard", format!("{peak_ms:.1} ms, the dearest pass priced in '{}' ({})", c.name, c.params));
    }
    // "Last completed check" is what the watchdog/crash report names when the NEXT check
    // wedges — exactly how the 2-hour F10 hog was identified.
    crate::diag::breadcrumb(format!("selftest: after '{}'", c.name));
    REPORTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if skipped.is_some() {
        SKIPPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    checks.push(Ran { check: c, skipped, peak_ms, wall_ms: ms });
}

/// Resolve a repo-relative data path (D2.6/F12): prefer the CWD (the normal repo-root
/// invocation), else walk up from the executable (target/release/… → repo root) looking
/// for the `validation/` tree. A suite run from another directory must not silently lose
/// whole check categories — callers still fail LOUDLY if the file is absent everywhere.
pub(crate) fn anchored(rel: &str) -> std::path::PathBuf {
    let cwd = std::path::PathBuf::from(rel);
    if cwd.exists() || std::path::Path::new("validation").exists() {
        return cwd;
    }
    if let Ok(exe) = std::env::current_exe() {
        for dir in exe.ancestors().skip(1) {
            if dir.join("validation").exists() {
                return dir.join(rel);
            }
        }
    }
    cwd
}

/// `render_iter` that PRINTS a GPU error instead of swallowing it (design/diagnostics.md
/// D2.5/F11): the suite's checks skip on `None`, so without this a device-level failure
/// silently shrank the check count instead of naming itself.
/// A built-in family's boundary point between `c = 0` (inside) and the first of `outside`·{1, 2, 4}
/// that escapes, by 48 bisections of the f64 orbit (`fractadyne_core::orbit_points`) — a view rich
/// in escaping pixels for a family nobody hand-picked one for.
fn family_boundary(formula: u32, outside: (f64, f64), budget: u32) -> Option<(f64, f64)> {
    let bail2 = 256.0 * 256.0;
    let escapes = |c: (f64, f64)| {
        let pts = fractadyne_core::orbit_points((0.0, 0.0), c, formula, budget as usize, bail2);
        pts.last().is_some_and(|z| z.0 * z.0 + z.1 * z.1 > bail2)
    };
    let mut inside = (0.0, 0.0);
    let mut outside = [1.0, 2.0, 4.0].iter().map(|k| (outside.0 * k, outside.1 * k)).find(|&o| escapes(o))?;
    if escapes(inside) {
        return None;
    }
    for _ in 0..48 {
        let mid = ((inside.0 + outside.0) * 0.5, (inside.1 + outside.1) * 0.5);
        if escapes(mid) {
            outside = mid
        } else {
            inside = mid
        }
    }
    Some(inside)
}

/// A view for the abs-family checks: a boundary point ([`family_boundary`] along a ray from 0)
/// whose view at `mag` (3/mag wide) has smooth escaping pixels to compare. A boundary can be dust
/// there — Burning Ship 3's third-quadrant ray lands in a stretch that is noise at 30×, every pixel
/// "steep" — so the rays are tried in turn, third quadrant first (where the |Im| folds engage), and
/// the first is taken whose view, sampled 24 × 24 on the CPU, has at least 15% samples that escape
/// within 2 iterations of their neighbors ONE CHECK PIXEL away (`px` of the view's width), the
/// test the check's own "steep" applies. Where no ray reaches that (a hairy boundary — Multibrot 7,
/// the Tricorns), the ray with the most such samples, if 2% or more.
fn family_view(formula: u32, mag: f64, px: u32, budget: u32) -> Option<(f64, f64)> {
    const G: usize = 24;
    let bail2 = 256.0 * 256.0;
    let dwell = |c: (f64, f64)| {
        let pts = fractadyne_core::orbit_points((0.0, 0.0), c, formula, budget as usize, bail2);
        pts.last().filter(|z| z.0 * z.0 + z.1 * z.1 > bail2).map(|_| pts.len() as i64)
    };
    let mut best: Option<(usize, (f64, f64))> = None;
    // Never along a symmetry axis: on the real axis an orbit stays real, so the |Im| folds never
    // engage, and a Tricorn's axes end in parabolic points (Tricorn 3 at 0.3849, and at 0.3849i by
    // its fourfold symmetry: interior beside stripes of escape time diverging, every pixel "steep").
    // The families' axes lie at whole multiples of 30°, 36° or 45°; rays at 3.75° past a multiple
    // of 7.5° meet none of them. Forty-eight of them: Tricorn 3's best of 24 was a view of 625
    // comparable pixels, where the direct path's f32-quantized c (two ulps a pixel at |c| ≈ 1, the
    // shader compiler folds df32 to f32) moved the mean past the bound.
    for t in (0..48).map(|k| (183.75 + 7.5 * k as f64).to_radians()) {
        let Some(at) = family_boundary(formula, (t.cos(), t.sin()), budget) else { continue };
        let span = 3.0 / mag;
        let step = span / f64::from(px);
        let smooth = (0..G * G)
            .filter(|&k| {
                let (i, j) = ((k % G) as f64, (k / G) as f64);
                let p = (at.0 + span * ((i + 0.5) / G as f64 - 0.5), at.1 + span * (0.5 - (j + 0.5) / G as f64));
                let Some(v) = dwell(p) else { return false };
                [(step, 0.0), (0.0, step)].iter().all(|&(dx, dy)| dwell((p.0 + dx, p.1 + dy)).is_some_and(|w| (w - v).abs() <= 2))
            })
            .count();
        if smooth * 100 >= G * G * 15 {
            return Some(at);
        }
        if best.is_none_or(|(n, _)| smooth > n) {
            best = Some((smooth, at));
        }
    }
    best.filter(|(n, _)| n * 100 >= G * G * 2).map(|(_, at)| at)
}

/// Deep points of the fold families, good to ~2^-112, whose 1e-30 neighborhood is mostly STABLE
/// (a sub-pixel nudge leaves a pixel's count alone) — the core's `FOLD_DEEP_FIXTURES`, which record
/// how they were found. A fold's chaotic boundary is noise at any depth (bisected points first tried
/// had no stable pixel at all), and a check there would compare noise with noise.
const FOLD_DEEP: [(FractalKind, &str, &str); 16] = [
    (FractalKind::Celtic, "-7.523183301672266119158619702700220349889660622278404512203e-1", "-2.14835958763750446308384443362044395573177458962387293481e-1"),
    (FractalKind::Celtic3, "-1.390111097603047035481381903268406231192188759277730469272e-1", "-1.208364211005726539769261155232087101766648293103934130593e+0"),
    (FractalKind::Buffalo3, "4.608237148512231691928989032718950631004591668346324319821e-1", "1.154303315171477277006095095403463761887149114811342024179e-1"),
    (FractalKind::Buffalo5, "4.029273516218120856749052413703955216672657505935849857889e-1", "-5.821723262584372350783097339293223693418500863674671803413e-1"),
    (FractalKind::BurningShip, "1.510426975372399155276004915912049480568178198670688953146e-1", "4.221360602684940155668847406639261668137033173647796363826e-1"),
    (FractalKind::Tricorn, "-1.245181750030167260019164378722004235435653851940847122794e+0", "-2.037605720180463320107795585296334647328774720528326395773e-2"),
    (FractalKind::Buffalo, "-1.510426975372401197787866671960570444323379772291351660331e-1", "4.221360602684941728921263977360891137815433991908003217154e-1"),
    (FractalKind::BurningShip3, "-9.15383227746129862363246806792022038019889900108861939843e-1", "-1.665596356636845051404128728242821066413195064087217571441e-1"),
    (FractalKind::BurningShip4, "-1.059059912399875949806604684756823369616419345477182022818e+0", "-6.941445398749050928167618993678418040977879789587693625044e-2"),
    (FractalKind::BurningShip5, "-1.069304830077022750409631353845070556935692686852387744345e+0", "-7.008594136830775532707863552269324262159198773198077894119e-2"),
    (FractalKind::Tricorn3, "-8.301165086600040786410117965340966101130685955529819862755e-1", "-7.279926396365465868944042532991377115141048551447173006979e-1"),
    (FractalKind::Tricorn4, "-2.596843675593252253654911553479302337079929899170186367197e-1", "-5.265878052427495866136872211038079448051950717593488419814e-1"),
    (FractalKind::Tricorn5, "-9.033536580960661097439171803785319140128294786602977017732e-1", "-4.272544604520101032739291828337394992900827230127916689602e-1"),
    (FractalKind::Celtic4, "-4.234565860024477641147504048357300264219746679250861041278e-1", "-4.09820898134915444566944199392919060263917505185772053164e-1"),
    (FractalKind::Celtic5, "-2.281553024011103909013555011760308970573078526808823516802e-1", "-5.773582579137733907699085669559048183803546885637493650668e-1"),
    (FractalKind::Buffalo4, "-3.071721506556603906348160925396570822822053282996192416967e-1", "4.14173699729186134054547251993249825273527878456300080967e-1"),
];

/// Deep boundary points of Multibrot 3–8, good to ~2^-112 — the core's fixtures
/// (`MULTIBROT_DEEP_FIXTURES` in its tests, and `scorer_matches_oracle_multibrot_6_to_8`, which
/// records how they were found). A [`family_boundary`] point is f64, good to ~1e-15 and garbage
/// past that: at 1e30× its reference escapes early and every pixel with it, so a chunked render
/// agrees trivially (the corpus-07 note in "iter-chunk"). These keep their digits, and their 1e-30
/// neighbors escape hundreds to thousands of steps apart.
const MULTIBROT_DEEP: [(FractalKind, &str, &str); 6] = [
    (
        FractalKind::Multibrot3,
        "-7.542988421659047012682575462407727648742957195599927956575e-2",
        "1.150837642332408274574812674609472971463521952952769779238e+0",
    ),
    (
        FractalKind::Multibrot4,
        "6.332712744727028788597360205303212675970690061507204539421e-1",
        "2.149666311355967986884147897121404542351347657064834463711e-1",
    ),
    (
        FractalKind::Multibrot5,
        "6.077504591516768732823798182613786336218861548355426472285e-1",
        "3.983406962035189108405800236915385332818636675353539031671e-2",
    ),
    (
        FractalKind::Multibrot6,
        "6.857394901829179081616429758180505352925479174432123629563e-1",
        "4.494574077574449791211463579695434838514006741731437234958e-2",
    ),
    (
        FractalKind::Multibrot7,
        "8.476326589810416770591545692023465481479590290010075317289e-1",
        "1.686046188662333201185254044899073603644196631087163205889e-1",
    ),
    (
        FractalKind::Multibrot8,
        "7.83482963062576633425633295165828974709342271037759608728e-1",
        "2.659566285584885991743283420348254644023437952052363285336e-1",
    ),
];

/// A power family's iteration texture at `req`'s view as the CPU computes it — the f64 orbit of
/// each pixel center by the built-in's own step and policy (escape at 256, at 128 for Multibrot 8;
/// the smooth value unclamped, as the shader's) — in `render_iter`'s layout (the smooth value at
/// every fourth float, −1 for interior). The truth a deep check judges a perturbation render by
/// where the direct path's f32 c is too coarse.
fn cpu_family_iter(req: &fractadyne_gpu::ExportRequest, formula: u32, n: u32) -> Vec<f32> {
    let nn = n as usize;
    let d = f64::from(fractadyne_core::formula::power(formula));
    let bail2 = if formula == fractadyne_core::formula::MULTIBROT8 { 128.0 * 128.0 } else { 256.0 * 256.0 };
    let centre = (req.center[0] as f64 + req.center[2] as f64, req.center[1] as f64 + req.center[3] as f64);
    let scale = 2f64.powi(req.delta_exp);
    let (sx, sy) = (req.span_mantissa.x / n as f64, req.span_mantissa.y / n as f64);
    let budget = req.max_iter as usize;
    let rows: Vec<usize> = (0..nn).collect();
    let threads = std::thread::available_parallelism().map_or(4, |t| t.get());
    let parts: Vec<Vec<f32>> = std::thread::scope(|s| {
        let handles: Vec<_> = rows
            .chunks(nn.div_ceil(threads).max(1))
            .map(|part| {
                s.spawn(move || {
                    let mut out = Vec::with_capacity(part.len() * nn * 4);
                    for &j in part {
                        for i in 0..nn {
                            let c = (
                                centre.0 + sx * ((i as f64 + 0.5) - n as f64 * 0.5) * scale,
                                centre.1 + sy * (n as f64 * 0.5 - (j as f64 + 0.5)) * scale,
                            );
                            let pts = fractadyne_core::orbit_points((0.0, 0.0), c, formula, budget, bail2);
                            let (x, y) = *pts.last().unwrap();
                            let m2 = x * x + y * y;
                            let v = if m2 > bail2 {
                                (pts.len() - 1) as f64 + 1.0 - (m2.ln() * 0.5 / 2f64.ln()).ln() / d.ln()
                            } else {
                                -1.0
                            };
                            out.extend_from_slice(&[v as f32, 0.0, 0.0, 0.0]);
                        }
                    }
                    out
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("a CPU thread panicked")).collect()
    });
    parts.concat()
}

/// Record the request a check actually sends as the crash report's manifest. The export builder
/// records its own as it builds (`current_export_request_for`), BEFORE a check overrides the size,
/// supersampling and iteration count: a GT 710's report (2026-11-01) read `size=3840x3840 ss=2
/// iter=2106`, the session's export settings, for a 220x220 pass of 50,000 iterations.
fn note_request(what: &str, req: &fractadyne_gpu::ExportRequest) {
    crate::diag::set_manifest(format!(
        "SELFTEST {what}: mode={} iter={} orbit_len={} sa_skip={} bla_on={} delta_exp={} span_m=({:.6e},{:.6e}) size={}x{} ss={}",
        req.mode,
        req.max_iter,
        req.orbit_len,
        req.sa_skip,
        req.bla_on,
        req.delta_exp,
        req.span_mantissa.x,
        req.span_mantissa.y,
        req.width,
        req.height,
        req.ss,
    ));
}

fn st_render_iter(
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
    req: &fractadyne_gpu::ExportRequest,
) -> Option<Vec<f32>> {
    note_request("render_iter", req);
    match fractadyne_gpu::render_iter(device, queue, req) {
        Ok(r) => Some(r.pixels),
        Err(e) => {
            crate::harness::selftest::gpu_error(&e, "render_iter");
            None
        }
    }
}

struct SelfCheck {
    category: &'static str,
    name: String,
    params: String,
    result: String,
    threshold: &'static str,
    pass: bool,
}

/// Machine-readable validation catalog (`validation/catalog.toml`) — locations with
/// independently verifiable answers, consumed by `--selftest` (Phase 6.1 / 6.6).
#[derive(serde::Deserialize, Default)]
struct Catalog {
    #[serde(default)]
    nucleus: Vec<NucleusEntry>,
    #[serde(default)]
    membership: Vec<MemberEntry>,
}

#[derive(serde::Deserialize)]
struct NucleusEntry {
    name: String,
    #[serde(default)]
    fractal: Option<String>,
    center_x: String,
    center_y: String,
    zoom: f64,
    period: u32,
    #[serde(default)]
    nucleus_x: Option<String>,
    #[serde(default)]
    nucleus_y: Option<String>,
}

#[derive(serde::Deserialize)]
struct MemberEntry {
    name: String,
    center_x: String,
    center_y: String,
    interior: bool,
}

/// One golden image's result row (hygiene stage 5, HRN-20: a 7-tuple read as `g.4` and `g.6`).
/// `status` is "" for a golden compared normally; else SKIPPED, CROSS-GPU, MISSING GOLDEN,
/// SIZE MISMATCH or RENDER ERROR, which the report prints in place of a pixel difference.
struct GoldenResult {
    name: String,
    max_d: u32,
    mean_d: f64,
    checksum: u64,
    pass: bool,
    reproduce: String,
    status: &'static str,
}

/// Seahorse Valley — detailed at every depth tested; coordinate precise enough.
const SX: &str = "-0.743643887037151";
const SY: &str = "0.131825904205330";
const N: u32 = 220;

/// Validation corpus location 07 (43 digits): structure-rich at 9.3e27×, where it escapes
/// on every pixel. Used by the df32-ceiling checks and the fe-df32-probe; see (C) below.
const CRX: &str = crate::harness::corpus_view::CORPUS_07_RE;
const CRY: &str = crate::harness::corpus_view::CORPUS_07_IM;

/// A square request at the seahorse, then caller overrides the mode. Takes the app
/// explicitly (no captured `self` borrow) so checks can flip `render_cfg` knobs — e.g.
/// `use_bla`, which since the SA⊂BLA gate also decides whether SA is computed — between calls.
/// ⚠`mag` here is NOT the view magnification. This sets units_per_pixel from a 3-unit span
/// while `Viewport::magnification()` measures against REFERENCE_HEIGHT = 4, so the view
/// this builds sits at 4/3 × `mag`. Harmless for checks that just want "deep" (the labels
/// below are nominal), but it silently defeats anything testing a THRESHOLD: a crossover
/// check written at 7.9e27 renders at 1.06e28 and lands on the far side of the 1e28 switch.
/// Scale by 3/4 when you need a specific magnification.
fn make(app: &crate::FractadyneApp, cx: &str, cy: &str, mag: f64) -> fractadyne_gpu::ExportRequest {
    let mut vp = Viewport::new(N as f64, N as f64);
    vp.center_x = fractadyne_core::parse_bf(cx).unwrap();
    vp.center_y = fractadyne_core::parse_bf(cy).unwrap();
    vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (N as f64 * mag));
    vp.precision = fractadyne_core::precision_for_magnification(mag);
    let mut req = app.current_export_request_for(&vp, false);
    req.width = N;
    req.height = N;
    req.ss = 1;
    req
}

/// Mean |Δ| of the smooth-iteration channel over pixels that escaped in both, plus
/// the fraction differing by > 2 iterations (tolerates rare perturbation glitches).
fn compare(a: &[f32], b: &[f32]) -> (f64, f64) {
    let (mut sum, mut n, mut big) = (0.0f64, 0u64, 0u64);
    for i in 0..(a.len() / 4) {
        let (ra, rb) = (a[i * 4], b[i * 4]);
        if ra >= 0.0 && rb >= 0.0 {
            let d = (ra - rb).abs() as f64;
            sum += d;
            n += 1;
            if d > 2.0 {
                big += 1;
            }
        }
    }
    if n == 0 { (f64::INFINITY, 1.0) } else { (sum / n as f64, big as f64 / n as f64) }
}

/// Only the dwell (smooth-iter) channel needs to be finite; DE/normal channels can
/// legitimately overflow to ±inf when a mode is pushed past its range.
fn finite(px: &[f32]) -> bool {
    px.iter().step_by(4).all(|v| v.is_finite())
}

/// Independent integer-escape (`n`) bignum oracle for one (center, mag) view vs the
/// GPU `px`, on a sparse grid (slow on purpose). Each sample is classified:
///   • both interior (CPU None, GPU < 0), or both escaped with the same n (|Δsmooth|<0.5)
///   • boundary — ±1 iteration, or within a band of max_iter (dwell ill-conditioned)
///   • mismatch — n off by ≥2, or interior/escaped disagreement away from the boundary.
/// Returns (checked, agree, boundary, mismatch). `max` MUST equal the GPU's max_iter
/// and bailout 256² so the integer counts are directly comparable.
fn oracle(cx_s: &str, cy_s: &str, mag: f64, max: u32, px: &[f32]) -> (u64, u64, u64, u64) {
    let prec = fractadyne_core::precision_for_magnification(mag);
    let cx = fractadyne_core::parse_bf(cx_s).unwrap();
    let cy = fractadyne_core::parse_bf(cy_s).unwrap();
    let step = (3.0 / mag) / N as f64;
    let half = N as f64 / 2.0;
    let nn = N as usize;
    let at = |ii: usize, jj: usize| px[(jj * nn + ii) * 4];
    let gstep = (N / 5).max(1) as usize; // ~5×5 sparse grid
    let (mut checked, mut agree, mut boundary, mut mism) = (0u64, 0u64, 0u64, 0u64);
    let mut j = 0usize;
    while j < nn {
        let mut i = 0usize;
        while i < nn {
            let g = at(i, j);
            // Boundary detection from the GPU texture itself: a sample whose 4-neighbors
            // flip interior↔exterior or jump in dwell is in an ill-conditioned region,
            // where a sub-ULP coordinate difference legitimately flips n — exclude it.
            let mut steep = false;
            for (di, dj) in [(1isize, 0isize), (-1, 0), (0, 1), (0, -1)] {
                let (ni, nj) = (i as isize + di, j as isize + dj);
                if ni >= 0 && nj >= 0 && (ni as usize) < nn && (nj as usize) < nn {
                    let gn = at(ni as usize, nj as usize);
                    let flip = (g < 0.0) != (gn < 0.0);
                    let jump = g >= 0.0 && gn >= 0.0 && (g - gn).abs() > 2.0;
                    if flip || jump {
                        steep = true;
                    }
                }
            }
            checked += 1;
            if steep {
                boundary += 1;
                i += gstep;
                continue;
            }
            let cre = fractadyne_core::add_f64(&cx, ((i as f64 + 0.5) - half) * step, prec);
            let cim = fractadyne_core::add_f64(&cy, (half - (j as f64 + 0.5)) * step, prec);
            let cpu = fractadyne_core::naive_dwell_bf(&cre, &cim, max, 65536.0, prec);
            // Smooth region: GPU and CPU must agree exactly (same n).
            match (g >= 0.0, cpu) {
                (false, None) => agree += 1,
                (true, Some((_n, smooth))) if (g - smooth).abs() < 0.75 => agree += 1,
                _ => mism += 1,
            }
            i += gstep;
        }
        j += gstep;
    }
    (checked, agree, boundary, mism)
}

/// The coloring the tour-equalize and video-equalize checks (coloring plan C6b) both run under:
/// smooth, point sampled, unity, no effects, 2 whole sweeps, Equalize colors at 100%; the
/// session's restored after.
fn c6b_setup(app: &mut crate::FractadyneApp) {
    app.coloring.hook.turn_off();
    app.coloring.color_method = crate::ColorMethod::Smooth;
    app.coloring.interior = Some(crate::InteriorMode::Solid);
    app.coloring.use_custom_palette = false;
    app.coloring.use_duotone = false;
    app.coloring.use_binary = false;
    app.coloring.palette_idx = fractadyne_color::preset_by_id("unity").unwrap_or(0);
    app.coloring.palette_adjust = fractadyne_color::adjust::PaletteAdjust::NEUTRAL;
    app.coloring.palette_oklab = false;
    app.coloring.palette_aa = false;
    app.coloring.iter_div = 1;
    app.coloring.normalize_fit = false;
    app.coloring.transfer = fractadyne_core::coloring::Transfer::Linear;
    app.coloring.wrap = fractadyne_core::coloring::Wrap::Repeat;
    app.coloring.steps = 0;
    app.coloring.cycle = 0.25;
    app.coloring.offset = 0.0;
    app.coloring.equalize = 1.0;
    app.effects.light = false;
    app.effects.de = false;
}

/// What the check groups share as they run (hygiene stage 7e): the checks so far, when the last
/// one was pushed (each check's time is from the one before it), and the card's speed profile.
struct Suite {
    checks: Vec<Ran>,
    last_check_t: std::time::Instant,
    profile: crate::harness::slow_gpu::SpeedProfile,
}

impl FractadyneApp {
    /// GPU validation suite (`--selftest`): renders controlled views and cross-checks the
    /// render paths against each other and against invariants. Prints a report; returns
    /// true iff every check passed. This validates the *visual/render* pipeline; exact
    /// numeric ground truth lives in `fractadyne-core`'s unit tests.
    pub(crate) fn run_selftest(&mut self, device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue) -> bool {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        // HERMETIC BASELINE (design/diagnostics.md D2.1): reset every config field the checks
        // read to documented values, so nothing leaks in from the live session. Three real
        // incidents came from ad-hoc per-check pinning: a stripe session gated SA off (v0.2.1,
        // 58/60), a staged session disabled series_approx (v0.2.6, 58/61), and a 500k-max_iter
        // session turned the "SA seed vs full iteration" SA-off arm and the CPU bignum oracles
        // into a 2+-hour suite once v0.2.5 stopped capping explicit counts. `--selftest` exits
        // via process::exit without saving the session, so no restore is needed.
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.dual = false;
        self.render_cfg.auto_iter = true; // depth-scaled counts, as every check was designed for
        self.render_cfg.max_iter = 4000;
        self.render_cfg.series_approx = true;
        self.render_cfg.use_bla = true;
        self.render_cfg.glitch_correct = true; // exports set glitch_on:0; pinned for completeness
        self.coloring.color_method = crate::ColorMethod::Smooth;
        self.coloring.use_custom_palette = false;
        self.coloring.use_binary = false;
        self.coloring.use_duotone = false;
        // Equalize colors (C6) changes every normalized check's colors: off unless a check asks.
        self.coloring.equalize = 0.0;
        // Blend in OKLab (C7) changes every palette's colors: off unless a check asks.
        self.coloring.palette_oklab = false;
        // A moved trap (F4) changes every trap check's colors: each shape at the origin, unturned
        // and of size 1, unless a check asks.
        self.coloring.trap_place = crate::TrapPlace::DEFAULT;
        // ...and the inside measures the method's trap, unless a check gives it its own.
        self.coloring.interior_trap = None;
        self.coloring.interior_trap_place = crate::TrapPlace::DEFAULT;
        // The trap's tail (F4 part 5) changes every trap check's colors, and a band texture (E1) or a
        // statistic layer (E3) every Smooth check's (the goldens' among them): off unless a check
        // asks. (Added with E3, 2026-11-26: neither was reset before, so a session with one on
        // failed the goldens.)
        self.coloring.trap_tail = false;
        self.coloring.band_texture = fractadyne_core::coloring::BandTexture::None;
        self.coloring.band_texture_near = 0.0;
        self.coloring.stat_layer = fractadyne_core::coloring::BandTexture::None;
        self.coloring.stat_bump = fractadyne_core::coloring::BandTexture::None;
        self.coloring.stat_gloss = fractadyne_core::coloring::BandTexture::None;
        // The angle colorings and the rays (D1) change every picture: off unless a check asks.
        self.coloring.angle_phase = 0.0;
        self.coloring.binary_decomposition = false;
        self.coloring.rays = false;
        self.effects.de = false;
        self.effects.light = false;
        // D2.2: echo the effective config so any residual leak is visible in the report
        // itself (the two hermeticity incidents were only diagnosable by guessing).
        let cfg_echo = format!(
            "fractal={:?} julia={} auto_iter={} max_iter={} sa={} bla={} glitch={} color={:?}",
            self.fractal,
            self.julia_mode,
            self.render_cfg.auto_iter,
            self.render_cfg.max_iter,
            self.render_cfg.series_approx,
            self.render_cfg.use_bla,
            self.render_cfg.glitch_correct,
            self.coloring.color_method,
        );
        eprintln!("[selftest] config: {cfg_echo}");

        // D2.7: `--selftest-filter <substr>` runs only the check groups (and goldens) whose
        // tag or name matches; `--selftest-list` prints the group tags and exits. Groups
        // share config state at their boundaries (F13), so a filtered verdict is for
        // ITERATION, not release gating — the summary says so when a filter is active.
        // The flags come from `new()` (the EXPANDED args), NOT std::env::args(), so
        // `@response-file` expansion is honored (raw args would silently drop them).
        let filter: Option<String> = self.selftest.filter.clone();
        if self.selftest.list {
            println!("selftest groups (use with --selftest-filter <substr>):");
            for g in GROUPS {
                println!("  {g}");
            }
            println!("opt-in groups (run ONLY when named, and NOT part of a bare --selftest):");
            for (g, why) in OPT_IN_GROUPS {
                println!("  {g}  — {why}");
            }
            crate::exit(0);
        }
        // Say where a bless will write BEFORE spending the suite on it (`bless_dir_in`).
        if self.selftest.bless {
            let golden = anchored("validation/golden");
            let to = bless_dir_in(&golden, &self.gpu_name, self.selftest.bless_new_adapter);
            eprintln!(
                "[selftest] --bless on {} writes {}{}",
                self.gpu_name,
                to.display(),
                if to == golden && marker_names(&golden, &self.gpu_name) == Some(false) {
                    " — MOVING the reference set to this card (--bless-new-adapter)"
                } else if to != golden {
                    " — this card's own set (the reference set is untouched)"
                } else {
                    ""
                }
            );
        }
        // ⭐THE CARD'S SPEED FIRST (`slow_gpu`, 2026-11-01): a GT 710 lost its device in this suite's
        // third check, a single pass sized on an RTX 3080. A card with no calibration entry of its
        // own that is slower than the suite is sized for gets the dispatch guard; a check whose pass
        // it refuses is SKIPPED instead of resetting the driver (and the user's desktop with it). On
        // a faster card, or one with its own entry, every pass still runs (`Policy::new`).
        // Every mode, not just direct (2026-11-01: one probe of direct mode misjudged the RX 6800 XT,
        // and the next question would have been the other modes): the guard prices each mode by
        // its own measurement, and the report carries all three with the GPU's clock beside the wall.
        let profile = self.measure_speed_profile(device, queue);
        let speed = profile
            .modes
            .iter()
            .find(|m| m.0 == 1)
            .map(|m| m.2.clone())
            .unwrap_or_else(|| Err("direct mode was not measured".to_string()));
        let simulated = match crate::harness::slow_gpu::simulation() {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[selftest] {e}");
                crate::exit(2);
            }
        };
        let own_entry = crate::calibration::own_entry();
        let policy = match (&speed, simulated) {
            (_, Some(sim)) => {
                let mut p = crate::harness::slow_gpu::Policy::new(sim.ms_per_step, true, own_entry);
                p.preview = !sim.gate;
                p
            }
            (Ok(m), None) => crate::harness::slow_gpu::Policy::new(m.ms_per_step, false, own_entry),
            // Unmeasured: every pass is refused (a price that is not a number never admits), so a
            // card that could not be timed is not driven into the timeout either.
            (Err(_), None) => crate::harness::slow_gpu::Policy::new(f64::NAN, false, own_entry),
        }
        .with_profile(&profile);
        let calibrated = {
            let c = crate::calibration::init(&self.gpu_name);
            Some((c.costs.direct, c.costs.df32_pert, c.own_entry))
        };
        let profile_lines = profile.lines(&self.gpu_name, calibrated);
        for l in profile_lines.lines() {
            eprintln!("[selftest] speed {}", l.trim_start());
            crate::diag::log_line("selftest", &format!("speed {}", l.trim_start()));
        }
        if let Err(e) = &speed {
            eprintln!("[selftest] GPU speed NOT MEASURED: {e}");
        }
        policy.install();
        guard_sync();
        let _ = fractadyne_gpu::dispatch_guard::take_peak_ms();
        let speed_line = policy.describe(speed.as_ref().ok());
        eprintln!("[selftest] GPU speed: {speed_line}");
        crate::diag::log_line("selftest", &format!("GPU speed: {speed_line}"));

        // (A filter that runs ZERO checks is rejected AFTER the suite — see the guard just
        // before the report is written. Doing it post-hoc matches on what actually ran, so
        // it can't drift from the group/golden name lists the way a pre-flight check would.)
        let want = |tag: &str| -> bool {
            let on = filter.as_ref().is_none_or(|f| tag.to_ascii_lowercase().contains(f.as_str()));
            if on {
                enter_group(tag);
            }
            on
        };
        // ⛔⭐⭐**OPT-IN groups run ONLY when the filter NAMES them** — the opposite of `want`,
        // which runs everything when there is no filter. For a check whose cost is minutes rather
        // than milliseconds, "on unless excluded" is the wrong default: it would turn the gate
        // people run constantly into one they learn to skip, and a skipped gate is no gate.
        let opt_in = |tag: &str| -> bool {
            let on = filter.as_ref().is_some_and(|f| tag.to_ascii_lowercase().contains(f.as_str()));
            if on {
                enter_group(tag);
            }
            on
        };
        if let Some(f) = &filter {
            eprintln!("[selftest] FILTERED RUN (--selftest-filter {f}): group state is shared — use full runs for verdicts");
        }

        let mut suite = Suite { checks: Vec::new(), last_check_t: std::time::Instant::now(), profile };
        // The check groups, in RUN_ORDER (hygiene stage 7e: one file each in harness/selftest/).
        for &(tag, gate, group) in RUN_ORDER {
            let on = match gate {
                Gate::Always => want(tag),
                Gate::OptIn => opt_in(tag),
            };
            if on {
                group(self, device, queue, &mut suite);
            }
        }

        let Suite { mut checks, mut last_check_t, .. } = suite;

        // ---- golden-image regression ----
        // Every render-affecting field is pinned explicitly below (per spec + hard-coded coloring
        // state), so the goldens depend only on the spec and never on the loaded session / current
        // defaults. Fields gated off here (light/de/duotone/binary, orbit-trap) don't reach the
        // output, so their sub-parameters are left as-is.
        let bless = self.selftest.bless; // from new()'s expanded args (honors @response-file)
        let args = crate::effective_args();
        let report_path = args
            .iter()
            .position(|a| a == "--out" || a == "-o")
            .and_then(|i| args.get(i + 1))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| anchored("validation/report.md"));
        let out_base = report_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        // Canonical committed reference set — always read (and, on --bless, write) the goldens from
        // `validation/golden`, regardless of where --out writes the report. The old
        // `out_base/golden` derivation silently reported "no golden" (a fake maxΔ 255 fail) when
        // --out pointed away from validation/. The `current/` side-by-side renders still go by --out.
        // `anchored` (D2.6) finds the repo tree when the suite runs from another directory.
        let golden_dir = anchored("validation/golden");
        // Per card (W8): the set that judges this card, and where a bless writes.
        let golden_set = golden_set_in(&golden_dir, &self.gpu_name);
        let bless_dir = bless_dir_in(&golden_dir, &self.gpu_name, self.selftest.bless_new_adapter);
        let current_dir = out_base.join("current");
        let _ = std::fs::create_dir_all(&golden_dir);
        if bless {
            let _ = std::fs::create_dir_all(&bless_dir);
        }
        if !bless {
            let _ = std::fs::create_dir_all(&current_dir);
        }
        // (name, fractal, cx, cy, zoom, iter, method, palette). The Mandelbrot views exercise deep
        // zoom / coloring; the per-family overviews guard each formula's escape dispatch across the
        // CPU orbit and the direct-mode shader. (The deep-zoom views are all Mandelbrot, so without
        // these a non-Mandelbrot formula regression would render wrong yet pass — see fractal.rs.)
        // (name, fractal, center_x, center_y, zoom, max_iter, color_method, palette_idx, relief)
        type GoldenSpec =
            (&'static str, FractalKind, &'static str, &'static str, f64, u32, crate::ColorMethod, usize, bool);
        let specs: &[GoldenSpec] = &[
            ("home", FractalKind::Mandelbrot, "-0.5", "0.0", 1.0, 800, crate::ColorMethod::Smooth, 0, false),
            ("seahorse", FractalKind::Mandelbrot, SX, SY, 2.0e3, 1500, crate::ColorMethod::Smooth, 1, false),
            ("seahorse-stripe-1e6", FractalKind::Mandelbrot, SX, SY, 1.0e6, 4000, crate::ColorMethod::Stripe, 1, false),
            // ⭐⭐RELIEF LIGHTING — the ONLY golden that turns it on, added 2026-08-25 because
            // nothing covered it at all. A change to the shading math altered every relief-lit
            // image in the app and this suite stayed 17/17, which is the definition of an
            // uncovered feature. ⚠`light_anim` MUST be pinned off below: "Rotate light" advances
            // the angle with wall-clock time, so an animated light makes the golden
            // non-deterministic exactly the way `palette_anim` would.
            ("seahorse-relief-1e6", FractalKind::Mandelbrot, SX, SY, 1.0e6, 4000, crate::ColorMethod::Smooth, 1, true),
            ("elephant", FractalKind::Mandelbrot, "0.2925755", "-0.0149977", 1.5e3, 1500, crate::ColorMethod::Smooth, 2, false),
            ("multibrot3", FractalKind::Multibrot3, "0.0", "0.0", 0.8, 800, crate::ColorMethod::Smooth, 0, false),
            ("multibrot4", FractalKind::Multibrot4, "0.0", "0.0", 0.8, 800, crate::ColorMethod::Smooth, 0, false),
            ("multibrot5", FractalKind::Multibrot5, "0.0", "0.0", 0.8, 800, crate::ColorMethod::Smooth, 0, false),
            ("tricorn", FractalKind::Tricorn, "0.0", "0.0", 0.8, 800, crate::ColorMethod::Smooth, 0, false),
            ("burning-ship", FractalKind::BurningShip, "-0.5", "-0.5", 0.7, 800, crate::ColorMethod::Smooth, 0, false),
            ("celtic", FractalKind::Celtic, "-0.5", "0.0", 0.8, 800, crate::ColorMethod::Smooth, 0, false),
            ("buffalo", FractalKind::Buffalo, "-0.5", "-0.5", 0.7, 800, crate::ColorMethod::Smooth, 0, false),
            ("phoenix", FractalKind::Phoenix, "0.0", "0.0", 0.7, 800, crate::ColorMethod::Smooth, 0, false),
            ("newton", FractalKind::Newton, "0.0", "0.0", 0.7, 400, crate::ColorMethod::Smooth, 0, false),
            // The power families (design/power-families.md), one overview per shape: every power is
            // the same generic code with its own (shape, d), and each is held to its generated module
            // and the CPU by the custom-formula and abs-family groups, so a golden apiece would add
            // ~33 MB of history for no case those checks do not already make.
            ("multibrot7", FractalKind::Multibrot7, "0.0", "0.0", 1.2, 800, crate::ColorMethod::Smooth, 0, false),
            ("burning-ship3", FractalKind::BurningShip3, "0.0", "0.0", 1.2, 800, crate::ColorMethod::Smooth, 0, false),
            ("tricorn4", FractalKind::Tricorn4, "0.0", "0.0", 1.2, 800, crate::ColorMethod::Smooth, 0, false),
            ("celtic5", FractalKind::Celtic5, "0.0", "0.0", 1.2, 800, crate::ColorMethod::Smooth, 0, false),
            ("buffalo3", FractalKind::Buffalo3, "0.0", "0.0", 1.2, 800, crate::ColorMethod::Smooth, 0, false),
            // Deep mode-0 (df32 perturbation, 1e6×) views at a bisected boundary coordinate (see
            // core's dump_deep_boundary_coords). These exercise the bignum reference orbit (step_bf)
            // + series approximation + the df32-perturbation shader branch — the deep pipeline the
            // shallow overviews don't touch. Limited to the polynomial families: the abs families
            // (Burning Ship / Celtic / Buffalo) show fold glitch-speckle at deep perturbation zoom
            // (awaiting multi-reference glitch correction), and Tricorn/Phoenix need better deep
            // coordinates — a clean deep tier for those (and a mode-2 / floatexp tier) is future work.
            ("mandelbrot-1e6", FractalKind::Mandelbrot, "-7.219621882920463979621343199249635039400777157391994056859e-1", "2.406540627640154659873781066416545013133592385797331352286e-1", 1.0e6, 3000, crate::ColorMethod::Smooth, 0, false),
            ("multibrot3-1e6", FractalKind::Multibrot3, "2.19533102209775940218788168856401426185991366731348781648e-1", "7.317770073659198278104833118192370226116695264984596408352e-1", 1.0e6, 3000, crate::ColorMethod::Smooth, 0, false),
            ("multibrot4-1e6", FractalKind::Multibrot4, "2.28757960884408080137002307307431367850187620104115769219e-1", "7.625265362813602953424916065993043372187655480595946595141e-1", 1.0e6, 3000, crate::ColorMethod::Smooth, 0, false),
            ("multibrot5-1e6", FractalKind::Multibrot5, "2.320768669674853369085651557338865001525750889159483426277e-1", "7.735895565582844849904484291320284693154748744446630197764e-1", 1.0e6, 3000, crate::ColorMethod::Smooth, 0, false),
            // ⭐The first golden PAST 1e6× — the period-998 Seahorse minibrot at its own atom size
            // (~1.6e15×), the new "Seahorse minibrot ·998" Navigate-menu destination. Every other
            // deep golden stops at 1e6×, so nothing gated the perturbation pipeline at the depth the
            // whole app exists for. Safe as a golden because this is the `render_export` path — one
            // arithmetic backend, byte-identical (why the F3 corpus holds maxD 0), df32 perturbation
            // (mode 0), well below the ~1e300× floatexp tier whose LIVE rendering is hardware-varying.
            // 25k iter: enough that the minibrot's exterior escapes and the body resolves rather than
            // flooding black (the adaptive appetite here is ~12k — see the black-minibrot arc).
            ("seahorse-998", FractalKind::Mandelbrot, "-0.7436438870371588707780645434936425750476099623212550602141", "0.1318259042053122928210973548747672652629885996790429749374", 1.597e15, 25000, crate::ColorMethod::Smooth, 1, false),
        ];
        // ⭐CUSTOM FORMULAS (design/custom-formulas.md), one per path a generated module can take:
        // the direct step with f32 functions; the df32 perturbed step with functions, `log`
        // (`DiffLog`), a complex power (`DiffPow`) and `sqrt` (`DiffSqrt`); the floatexp step at
        // 1e40× and at 1e100×. Deep views are the custom-formula group's own: bisected in bignum,
        // checked decidable and stable. The "cut" view sits ON the negative real axis, so half its
        // pixels take the other branch of the power; `z^p1`'s seam there is the formula's own
        // discontinuity (a complex exponent has no conjugate symmetry), matched by bignum at 0 of
        // 1,024 samples, and a power that never saw the crossing broke this golden (meanΔ 43).
        // `√(z⁴ + c)` IS the Mandelbrot set in w = z² — its seahorse renders as the built-in's
        // does, through a sqrt with the cut crossed at every turn. The log view is `log(z + 1)`'s,
        // whose argument stays off the cut: the group's crossing log (`log(z + 0.5)`) is chaos at
        // any structured depth, which a golden must not be. Short iteration counts where functions
        // run: their long orbits are chaos no single-precision GPU follows alike, and a golden must
        // hold on another card.
        // (name, source, params, center_x, center_y, zoom, max_iter, palette_idx)
        type CustomGoldenSpec =
            (&'static str, &'static str, &'static [(f64, f64)], &'static str, &'static str, f64, u32, usize);
        let custom_specs: &[CustomGoldenSpec] = &[
            ("custom-sincos", "z = sin(z) + cos(z)*cos(z + pi) + c", &[], "0.0", "0.0", 0.45, 100, 0),
            ("custom-sincos-1e6", "z = sin(z) + cos(z)*cos(z + pi) + c", &[], "0.8433651341985982", "0.6559506599322431", 1.0e6, 150, 0),
            ("custom-log-1e6", "z = z^2 + 0.3*log(z + 1) + c", &[], "3.12358602939656217655721264291684642451682702136906079104549174840776970540901e-1", "2.4294558006417705509271924826816340358332255239354372640620070150641041095696e-1", 1.0e6, 200, 1),
            ("custom-cpow-cut-1e5", "z = z^p1 + c", &[(2.2, 0.3)], "-8.74282550499493813679694360896665518897154704382566209070609675180207887024153e-1", "0.0", 1.0e5, 200, 0),
            ("custom-sqrt-seahorse-1e6", "z = sqrt(z^4 + c)", &[], SX, SY, 1.0e6, 1500, 0),
            ("custom-zpc-1e40", "z = z^2 + p1*z + c", &[(0.25, -0.1)], "2.5825378554724790808958856226538137436477114325577125141614518618614686040981e-1", "2.00864055425637292686986232460580778294541444653850380864716747871520178888717e-1", 1.0e40, 2000, 2),
            ("custom-zsq-spiral-1e100", "z = z^2 + c", &[], "-2.8041054305504546698407770028983979273643258419006230007410381499044388400475119315630293940283589087269554184451138185325406436e-2", "6.94892753899652385892994339498967288039114990163797857613653087250435024223067409755982283759024506296110477464801459921366328420e-1", 1.0e100, 60000, 0),
        ];
        // ⭐THE 0.4.0 COLORINGS (user 2026-12-08: golden images for the new colorings before
        // 0.4.0-beta.1). Each one's math is held to its definition by its own group; a golden is what
        // catches the picture changing between builds with every check still passing, as relief once
        // did. Each is set on top of the pins below by its setup and taken off after it (the settings
        // as they were before it, and the Julia view's), so the goldens above render as they always
        // have. The flags are the CLI's for the same picture, for the line that reproduces it.
        // (name, fractal, cx, cy, zoom, iter, method, palette, the CLI flags, the setup)
        type ColoringGoldenSpec = (
            &'static str,
            FractalKind,
            &'static str,
            &'static str,
            f64,
            u32,
            crate::ColorMethod,
            usize,
            &'static str,
            fn(&mut crate::FractadyneApp),
        );
        let coloring_specs: &[ColoringGoldenSpec] = &[
            (
                "seahorse-angle-rays-1e6",
                FractalKind::Mandelbrot,
                SX,
                SY,
                1.0e6,
                4000,
                crate::ColorMethod::Smooth,
                1,
                "--angle-phase 0.75 --equipotential-rays",
                |a| {
                    a.coloring.angle_phase = 0.75;
                    a.coloring.rays = true;
                },
            ),
            (
                "seahorse-equipotentials-edge-1e6",
                FractalKind::Mandelbrot,
                SX,
                SY,
                1.0e6,
                4000,
                crate::ColorMethod::Smooth,
                1,
                "--equipotentials --edge",
                |a| {
                    a.effects.grid = true;
                    a.effects.edge = true;
                },
            ),
            (
                "seahorse-orbit-shape",
                FractalKind::Mandelbrot,
                SX,
                SY,
                2.0e3,
                1500,
                crate::ColorMethod::OrbitShape,
                1,
                "--orbit-shape spike",
                |a| {
                    a.coloring.orbit_shape = fractadyne_core::coloring::ShapeKind::Spike;
                },
            ),
            (
                "seahorse-trap-text",
                FractalKind::Mandelbrot,
                SX,
                SY,
                2.0e3,
                1500,
                crate::ColorMethod::OrbitTrap,
                1,
                "--trap outline --trap-text Fd",
                |a| {
                    a.coloring.trap_type = crate::TrapType::Outline;
                    if let Ok((o, n)) = crate::trap_text::text_outline_in(
                        "Fd",
                        &crate::trap_text::FontChoice::Builtin(0),
                    ) {
                        a.coloring.set_outline(Some(o), n);
                    }
                },
            ),
            (
                "julia-rabbit-basins",
                FractalKind::Mandelbrot,
                "0.0",
                "0.0",
                0.8,
                2000,
                crate::ColorMethod::Smooth,
                0,
                "--julia --julia-c -0.123 0.745 --interior basin",
                |a| {
                    a.julia_mode = true;
                    a.julia_c = (-0.123, 0.745);
                    a.coloring.interior = Some(crate::InteriorMode::Basin);
                },
            ),
            (
                "period-inside",
                FractalKind::Mandelbrot,
                "-0.5",
                "0.0",
                1.0,
                2000,
                crate::ColorMethod::Smooth,
                0,
                "--interior period",
                |a| {
                    a.coloring.interior = Some(crate::InteriorMode::Period);
                },
            ),
        ];
        type GoldenExtra = Option<(&'static str, fn(&mut crate::FractadyneApp))>;
        type GoldenRow = (
            GoldenSpec,
            Option<(&'static str, &'static [(f64, f64)])>,
            GoldenExtra,
        );
        let all_specs: Vec<GoldenRow> =
            specs
                .iter()
                .map(|s| (*s, None, None))
                .chain(custom_specs.iter().map(
                    |&(name, src, params, cx, cy, zoom, iter, palette)| {
                        (
                            (
                                name,
                                FractalKind::Custom,
                                cx,
                                cy,
                                zoom,
                                iter,
                                crate::ColorMethod::Smooth,
                                palette,
                                false,
                            ),
                            Some((src, params)),
                            None,
                        )
                    },
                ))
                .chain(coloring_specs.iter().map(
                    |&(name, fractal, cx, cy, zoom, iter, method, palette, flags, setup)| {
                        (
                            (name, fractal, cx, cy, zoom, iter, method, palette, false),
                            None,
                            Some((flags, setup)),
                        )
                    },
                ))
                .collect();
        // A coloring golden's settings to put back before the next golden (and after the last).
        let mut undo: Option<(fractadyne_state::ColoringSpec, bool, (f64, f64))> = None;
        // 1920x1080, raised from 320x240 (2026-08-22). 27x the pixels: a rendering
        // regression that survives 2M pixels is not one worth calling a golden, and the
        // old 76,800-pixel frames were coarse enough that fine filament structure fell
        // between samples entirely.
        //
        // NOT 4K, deliberately. 17 goldens at 3840x2160 is ~100-200 MB of tracked binary in
        // a PUBLIC repo and git keeps every version, so each re-bless doubles it - and
        // `--selftest` is the gate run constantly, where 108x the pixels is felt on every
        // run. 1080p buys the detection sensitivity without either cost.
        //
        // WARNING: GOLDEN_MEAN_* tolerances were calibrated at 320x240. A mean over 2M
        // pixels is a different statistic from a mean over 76,800 - a localized defect is
        // diluted 27x in the mean while maxD is unchanged. If a cross-GPU run starts
        // passing things it used to catch, the MEAN bound is why; re-derive it rather than
        // assuming it carried over.
        let (gw, gh) = (1920u32, 1080u32);
        // (name, max Δ, mean Δ, checksum, pass, reproduce, status). `status` is "" for a normal
        // compared golden (show maxΔ/meanΔ); otherwise a distinct reason (MISSING / SIZE MISMATCH /
        // RENDER ERROR) so those never masquerade as a pixel-diff failure.
        let mut goldens: Vec<GoldenResult> = Vec::new();
        // The dearest pass the guard priced in a golden render, ms, and which (for the summary).
        let mut golden_peak: (f64, String) = (0.0, String::new());
        // Are we on the card these goldens were blessed on? An ABSENT marker means strict — a
        // missing file must never silently loosen the release gate; it only ever loosens when we
        // positively know the hardware differs. (Goldens blessed before this file existed simply
        // stay strict until the next --bless, which is the safe direction.) A card with its own set
        // is strict against it (`golden_set_in`).
        let blessed_gpu = std::fs::read_to_string(golden_dir.join("BLESSED-GPU.txt"))
            .ok()
            .map(|s| s.trim().to_string());
        let cross_gpu = !golden_set.strict;
        if !bless && golden_set.own {
            eprintln!(
                concat!(
                    "[selftest] goldens: this card's own set, {} (strict); a golden missing from it is ",
                    "compared against the reference set's with the cross-GPU tolerance."
                ),
                golden_set.dir.display()
            );
        }
        if !bless {
            if let Some(g) = &blessed_gpu {
                if cross_gpu {
                    eprintln!(
                        "[selftest] goldens were blessed on {g}; this is {}. Comparing with the \
                         cross-GPU tolerance (meanΔ ≤ {GOLDEN_MEAN_CROSS_GPU}) — differences \
                         within it are EXPECTED, not defects.",
                        self.gpu_name
                    );
                }
            }
        }
        for &((name, fractal, cx, cy, zoom, iter, method, palette, relief), custom, extra) in
            &all_specs
        {
            if let Some((spec, julia, c)) = undo.take() {
                self.apply_coloring_spec(&spec);
                (self.julia_mode, self.julia_c) = (julia, c);
            }
            // A filter matches goldens by group tag or by individual spec name
            // (`--selftest-filter multibrot3-1e6` re-renders one golden in seconds).
            if !(want("goldens") || filter.as_ref().is_some_and(|f| name.contains(f.as_str()))) {
                continue;
            }
            self.fractal = fractal;
            if let Some((src, params)) = custom {
                match crate::custom_formula::CustomFormula::compile(src, params) {
                    Ok(c) => self.custom = Some(std::sync::Arc::new(c)),
                    Err(e) => {
                        goldens.push(GoldenResult {
                            name: name.to_string(),
                            max_d: 0,
                            mean_d: 0.0,
                            checksum: 0,
                            pass: false,
                            reproduce: format!("formula does not compile: {e}"),
                            status: "RENDER ERROR",
                        });
                        continue;
                    }
                }
            }
            self.julia_mode = false;
            self.coloring.color_method = method;
            self.coloring.palette_idx = palette;
            self.coloring.use_custom_palette = false;
            self.coloring.use_duotone = false;
            self.coloring.use_binary = false;
            self.coloring.cycle = 0.27;
            self.coloring.offset = 0.1;
            self.coloring.stripe_freq = 6.0;
            self.coloring.trap_type = crate::TrapType::Point; // orbit-trap shape — unused by smooth/stripe, pinned for determinism
            // Pin the palette animation OFF: active_stops() returns the *random* palette when this is
            // Random, so leaving it at whatever the loaded session had would make the goldens
            // non-deterministic (random colors) regardless of palette_idx.
            self.anim.palette_anim = crate::PaletteAnim::Off;
            self.julia_c = (0.0, 0.0); // unused (julia off) — pinned so nothing leaks from the session
            // Relief lighting is OFF for every golden except the one that exists to cover it.
            // Angle and strength are pinned rather than inherited: both are session state, and a
            // golden that renders at whatever angle the last session left would drift on every
            // bless. `light_anim` off for the same reason `palette_anim` is — it is a clock.
            self.effects.light = relief;
            self.effects.light_angle = 2.281f32.to_degrees(); // the 2.281 radians it was blessed at
            self.effects.light_height = 1.2;
            self.effects.light_anim = false;
            self.effects.de = false;
            self.render_cfg.auto_iter = false;
            self.render_cfg.max_iter = iter;
            if let Some((_, setup)) = extra {
                undo = Some((self.coloring_spec(), self.julia_mode, self.julia_c));
                setup(self);
            }
            let mut vp = Viewport::new(gw as f64, gh as f64);
            vp.center_x = fractadyne_core::parse_bf(cx).unwrap();
            vp.center_y = fractadyne_core::parse_bf(cy).unwrap();
            vp.units_per_pixel = fractadyne_core::FloatExp::from_f64(3.0 / (gh as f64 * zoom));
            vp.precision = fractadyne_core::precision_for_magnification(zoom);
            // The view's own Julia setting (pinned off above; `julia-rabbit-basins` turns it on).
            let mut req = self.current_export_request_for(&vp, self.julia_mode);
            req.width = gw;
            req.height = gh;
            req.ss = 1;
            // The palette fitted to the frame where an export fits it (the orbit's shape always, the
            // trap with "Always fit range"), as `--render` does: without it the orbit-shape golden was
            // drawn at the trap's fixed rate, nearly one color, and not the picture its line makes.
            // No golden before the 0.4.0 colorings fits (none is a trap or the orbit's shape).
            if self.trap_fit_wanted() {
                let _ = self.fit_trap_to_frame(
                    device,
                    queue,
                    &mut req,
                    &std::sync::atomic::AtomicBool::new(false),
                );
            }
            let family = match custom {
                Some((src, [])) => format!("--formula \"{src}\""),
                Some((src, params)) => format!(
                    "--formula \"{src}\" --formula-params \"{}\"",
                    params.iter().map(|(re, im)| format!("{re},{im}")).collect::<Vec<_>>().join(";")
                ),
                None => format!("--fractal \"{}\"", fractal.name()),
            };
            let reproduce = format!(
                "fractadyne --render --out {name}.png {family} --center {cx} {cy} \
                 --zoom {zoom} --size {gw} --iter {iter} --ss 1 --method {} --palette {palette} \
                 --no-watermark{}",
                method.key(),
                extra.map_or(String::new(), |(flags, _)| format!(" {flags}"))
            );
            let progress = std::sync::atomic::AtomicU32::new(0);
            let cancel = std::sync::atomic::AtomicBool::new(false);
            let refused_before = fractadyne_gpu::dispatch_guard::refusals();
            let rendered = fractadyne_gpu::render_export(device, queue, &req, &progress, &cancel);
            let peak = fractadyne_gpu::dispatch_guard::take_peak_ms();
            if peak > golden_peak.0 {
                golden_peak = (peak, name.to_string());
            }
            let refused = fractadyne_gpu::dispatch_guard::refusals() - refused_before;
            match rendered {
                // The slow-GPU guard refused a pass of it: not run, not a render error.
                Err(_) if refused > 0 => {
                    goldens.push(GoldenResult { name: name.to_string(), max_d: 0, mean_d: 0.0, checksum: 0, pass: false, reproduce: skip_reason(refused), status: "SKIPPED" });
                }
                Ok(r) => {
                    // Must match `write_png` exactly (same dither, same width) or every golden
                    // fails on the conversion rather than on the render.
                    let srgb = fractadyne_export::to_srgb8_dithered(&r.pixels, r.width);
                    let sum = fnv1a64(&srgb);
                    if bless {
                        let png_path = bless_dir.join(format!("{name}.png"));
                        let _ = fractadyne_export::write_png(&png_path, r.width, r.height, &r.pixels, Some(&reproduce));
                        goldens.push(GoldenResult { name: name.to_string(), max_d: 0, mean_d: 0.0, checksum: sum, pass: true, reproduce, status: "" });
                        // Record WHICH GPU blessed these, so a later run on different hardware can
                        // tell "this is a different card" from "this is broken" and widen its
                        // tolerance accordingly. Written once per bless, beside the images.
                        let _ = std::fs::write(bless_dir.join("BLESSED-GPU.txt"), &self.gpu_name);
                    } else {
                        let cur_path = current_dir.join(format!("{name}.png"));
                        let _ = fractadyne_export::write_png(&cur_path, r.width, r.height, &r.pixels, Some(&reproduce));
                        // This card's own golden when its set has one; a golden added since the set
                        // was blessed falls back to the reference image, judged cross-GPU.
                        let own_png = golden_set.dir.join(format!("{name}.png"));
                        let (png_path, cross) = if golden_set.own && !own_png.exists() {
                            (golden_dir.join(format!("{name}.png")), true)
                        } else {
                            (own_png, cross_gpu)
                        };
                        match fractadyne_export::read_png_rgba8(&png_path) {
                            Ok((w, h, gpx)) if w == r.width && h == r.height => {
                                let (max, mean) = img_diff(&srgb, &gpx);
                                // On the blessing GPU, hold to the strict tolerance. On any other,
                                // compare on the mean alone against the cross-GPU threshold — see
                                // the constants for why maxΔ carries no signal off-reference, and
                                // label the row so a pass is never mistaken for an exact match.
                                let (pass, status) = if cross {
                                    (mean <= GOLDEN_MEAN_CROSS_GPU, "CROSS-GPU")
                                } else {
                                    (max <= GOLDEN_MAX_STRICT && mean <= GOLDEN_MEAN_STRICT, "")
                                };
                                goldens.push(GoldenResult { name: name.to_string(), max_d: max, mean_d: mean, checksum: sum, pass, reproduce, status });
                            }
                            // Golden exists but was recorded at a different size — not a render diff.
                            Ok((w, h, _)) => goldens.push(GoldenResult {
                                name: name.to_string(),
                                max_d: 0,
                                mean_d: 0.0,
                                checksum: sum,
                                pass: false,
                                reproduce: format!("{reproduce}  [golden is {w}×{h}, expected {}×{}]", r.width, r.height),
                                status: "SIZE MISMATCH",
                            }),
                            // No golden on disk at the canonical path (or unreadable) — needs an initial --bless.
                            Err(_) => goldens.push(GoldenResult {
                                name: name.to_string(),
                                max_d: 0,
                                mean_d: 0.0,
                                checksum: sum,
                                pass: false,
                                reproduce: format!("{reproduce}  [no golden at {} — run --selftest --bless]", png_path.display()),
                                status: "MISSING GOLDEN",
                            }),
                        }
                    }
                }
                Err(e) => goldens.push(GoldenResult { name: name.to_string(), max_d: 0, mean_d: 0.0, checksum: 0, pass: false, reproduce: format!("render failed: {e}"), status: "RENDER ERROR" }),
            }
        }
        // Their refusals are counted there, not against the next check pushed.
        guard_sync();
        // The last coloring golden's settings off again.
        if let Some((spec, julia, c)) = undo.take() {
            self.apply_coloring_spec(&spec);
            (self.julia_mode, self.julia_c) = (julia, c);
        }
        // The custom goldens leave a custom formula selected; nothing after them should inherit it.
        self.custom = None;
        self.fractal = FractalKind::Mandelbrot;

        // bench-matrix rendering-pipeline sanity check (design/bench-matrix.md): assert each
        // deterministic path's EXACT signature (mode / skip / orbit-len / eff-iter / GPU event
        // counters) matches the blessed baseline. This is the machine-independent algorithmic-
        // regression tripwire — any build touching the rendering pipeline that changes a path's
        // executed work trips it here. Runs LAST: it dirties render config (fractal / coloring /
        // deep zoom) and nothing after needs the clean hermetic state.
        if want("bench-matrix") {
            // This card's own baseline when it has one (exact), else the reference card's
            // (informational) — see `bench_matrix_selftest_checks`.
            // Computed together, then pushed: each says whether a pass of its own was refused.
            for mc in self.bench_matrix_selftest_checks(device, queue) {
                let refused = mc.refused;
                push_judged(&mut checks, &mut last_check_t, SelfCheck {
                    category: "bench-matrix",
                    name: mc.name,
                    params: "path signature vs baseline".to_string(),
                    result: mc.detail,
                    threshold: "exact",
                    pass: mc.pass,
                }, refused);
            }
        }

        // A filter that matched no group and no golden runs zero checks; with the `0 == 0`
        // pass math below that would print "ALL CHECKS PASSED", exit 0, and overwrite the
        // committed report — a false green for any script keyed on the exit code (and it
        // catches `--selftest-filter` with a missing value that swallowed the next flag).
        // Fail loudly WITHOUT rewriting the report.
        if filter.is_some() && checks.is_empty() && goldens.is_empty() {
            eprintln!(
                "[selftest] --selftest-filter '{}' matched no checks or goldens — nothing ran. \
                 Use --selftest-list for the group tags.",
                filter.as_deref().unwrap_or("")
            );
            crate::exit(2);
        }

        // ---- build the human-readable + verifiable report ----
        let sys = gather_system_info(None);
        // A SKIPPED check (or golden) leaves the counts on a card the suite is not sized for; on a
        // card with its own calibration entry it counts as a failure (`slow_gpu::skips_fail`).
        let skips_fail = crate::harness::slow_gpu::skips_fail(policy.own_entry, policy.preview);
        let checks_skipped = checks.iter().filter(|r| r.skipped.is_some()).count();
        let gold_skipped = goldens.iter().filter(|g| g.status == "SKIPPED").count();
        let checks_pass = checks.iter().filter(|r| r.skipped.is_none() && r.check.pass).count();
        let checks_total = if skips_fail { checks.len() } else { checks.len() - checks_skipped };
        let gold_pass = goldens.iter().filter(|g| g.pass).count();
        let gold_total = if skips_fail { goldens.len() } else { goldens.len() - gold_skipped };
        let skipped_total = checks_skipped + gold_skipped;
        let skip_note = if skipped_total == 0 {
            String::new()
        } else {
            format!(
                ", {skipped_total} skipped (too slow for this GPU{})",
                if skips_fail { "; counted as failures on this calibrated card" } else { "" }
            )
        };
        // The dearest pass the guard priced: what this run asked of the card at its worst.
        let dearest = checks
            .iter()
            .map(|r| (r.peak_ms, r.check.name.as_str()))
            .chain(std::iter::once((golden_peak.0, golden_peak.1.as_str())))
            .fold((0.0f64, ""), |a, b| if b.0 > a.0 { b } else { a });
        let refused_total = fractadyne_gpu::dispatch_guard::refusals();
        fractadyne_gpu::dispatch_guard::remove();
        close_group();
        let incomplete = incomplete_groups(&GROUP_TALLIES.lock().unwrap_or_else(|e| e.into_inner()));
        // On a calibrated card ANY refusal fails the run: a refused pass whose check reports only on
        // success leaves no SKIPPED row behind to count, so each incomplete group counts as one more
        // failed check there (the Diagnostics panel reads the counts, not the verdict word).
        let checks_total = if skips_fail { checks_total + incomplete.len() } else { checks_total };
        // A render that failed with a GPU error is a check the run did not pass, on every card: its
        // check reported nothing (HRN-14), so it is counted here.
        let render_errors = RENDER_ERRORS.load(std::sync::atomic::Ordering::Relaxed) as usize;
        let checks_total = checks_total + render_errors;
        let ok = checks_pass == checks_total
            && (bless || gold_pass == gold_total)
            && !(skips_fail && refused_total > 0);
        let skip_note = if incomplete.is_empty() {
            skip_note
        } else if skip_note.is_empty() {
            format!(", {} group(s) incomplete (too slow for this GPU)", incomplete.len())
        } else {
            skip_note.replacen(" skipped (", &format!(" skipped, {} group(s) incomplete (", incomplete.len()), 1)
        };
        let guard_line = format!(
            "slow-GPU guard: {refused_total} pass(es) refused; the dearest pass priced was {:.0} ms ({}), against a {:.0} ms limit",
            dearest.0,
            if dearest.1.is_empty() { "none" } else { dearest.1 },
            crate::harness::slow_gpu::LIMIT_MS
        );

        let mut md = String::new();
        md.push_str("# Fractadyne validation report\n\n");
        md.push_str(&format!("- **Version:** {}\n", version_string()));
        md.push_str(&format!("- **Generated:** {} (unix {ts})\n", utc_string(ts)));
        md.push_str(&format!("- **GPU:** {}\n", self.gpu_name));
        md.push_str(&format!("- **GPU speed:** {speed_line}\n"));
        md.push_str(&format!(
            "- **CPU:** {} ({} cores / {} threads, L2 {} KB, L3 {} KB)\n",
            sys.cpu, sys.physical, sys.logical, sys.l2_kb, sys.l3_kb
        ));
        md.push_str(&format!("- **OS:** {}\n", crate::machine::os_line()));
        md.push_str(&format!("- **Config:** {cfg_echo}\n"));
        if let Some(f) = &filter {
            md.push_str(&format!(
                "- **⚠ FILTERED RUN** (`--selftest-filter {f}`): partial suite, groups share state — not a release verdict\n"
            ));
        }
        md.push_str(&format!("- **Mode:** {}\n\n", if bless { "BLESS (recording references)" } else { "VALIDATE" }));
        md.push_str(
            "All checks use exact mathematics (arbitrary-precision dwell, closed-form \
             properties) or internal cross-checks — no external data. Anyone can reproduce \
             a golden image with the listed command and compare it to `golden/`.\n\n",
        );
        md.push_str("## Numeric, deep-zoom & invariant checks\n\n");
        md.push_str("| Category | Check | Parameters | Result | Threshold | Verdict |\n");
        md.push_str("|---|---|---|---|---|---|\n");
        // A `|` in a cell (a formula's `|z|`) would split the row: escape it.
        let cell = |s: &str| s.replace('|', "\\|");
        for r in &checks {
            let c = &r.check;
            md.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} |\n",
                cell(c.category),
                cell(&c.name),
                cell(&c.params),
                cell(r.skipped.as_deref().unwrap_or(&c.result)),
                cell(c.threshold),
                match (&r.skipped, c.pass) {
                    (Some(_), _) => "⏭ SKIPPED",
                    (None, true) => "✅ PASS",
                    (None, false) => "❌ FAIL",
                }
            ));
        }
        md.push_str(&format!("\n**{checks_pass}/{checks_total} checks passed.**"));
        if render_errors > 0 {
            md.push_str(&format!(
                " ⚠ {render_errors} render(s) failed with a GPU error (the log's `GPU ERROR` lines); each counts as a check not passed, since its check could report nothing."
            ));
        }
        if checks_skipped > 0 {
            md.push_str(&format!(
                " {checks_skipped} skipped: a pass of each would have run too long on this GPU{}.",
                if skips_fail { ", counted as failures on this calibrated card" } else { "" }
            ));
        }
        md.push_str(&format!("\n\n{guard_line}.\n\n"));
        if !incomplete.is_empty() {
            md.push_str(
                "### Not run in full on this GPU\n\n\
                 The slow-GPU guard refused passes in these groups. A check that reports only when its \
                 render succeeds does not appear in the table above, so these groups' lists are \
                 incomplete on this GPU.\n\n\
                 | Group | Passes refused | Checks reported | of them skipped |\n|---|---|---|---|\n",
            );
            for g in &incomplete {
                md.push_str(&format!("| {} | {} | {} | {} |\n", g.tag, g.refused, g.reported, g.skipped));
            }
            md.push('\n');
        }
        // 6.5 Documented oracle scope — state plainly what is independently checked, and
        // where it is *not*, so a reviewer knows exactly where to aim scrutiny.
        md.push_str(
            "## Coverage & scope\n\n\
             What each oracle independently verifies, and its validity range:\n\n\
             - **Naive bignum dwell** (arbitrary precision, no perturbation/reference): exact \
             integer escape count at **any depth** — the only fully independent deep-zoom \
             oracle. Tested 1e6×–1e30× across the real render modes (df32 + floatexp).\n\
             - **CPU f64 dwell**: exact only to ~f64 coordinate resolution (≲1e13×); used for \
             the shallow cross-check.\n\
             - **floatexp ↔ df32 agreement**: internal consistency in the overlap band; not an \
             external oracle by itself.\n\
             - **Reference independence**: oracle-free glitch detection (multi-reference \
             majority); confirms the chosen reference is clean, doesn't prove a coordinate.\n\
             - **Symmetries / landmarks / consistency / derivative checks**: exact mathematics, \
             any depth, but each only constrains the property it tests.\n\
             - **Catalog**: full-precision locations with externally known answers (period, \
             nucleus, membership) — reproduce independently from `validation/catalog.toml`.\n\n\
             **Not independently oracle-checked:** non-Mandelbrot family *dwell* at depth \
             (only their symmetry is checked); interior-coloring/decomposition exactness; \
             coloring beyond the integer dwell. Aim scrutiny there.\n\n",
        );
        md.push_str(&format!("## Golden images ({gw}×{gh})\n\n"));
        md.push_str(&format!(
            "Stored in `{}`. {} pixel tolerance: max ≤ 10, mean ≤ 2.0 (8-bit sRGB).\n\n",
            if bless { bless_dir.display() } else { golden_set.dir.display() },
            if bless { "Recorded this run." } else { "Compared against; current renders written to `current/` for side-by-side review." }
        ));
        md.push_str("| Image | Max Δ | Mean Δ | Checksum (FNV-1a) | Verdict | Reproduce |\n");
        md.push_str("|---|---|---|---|---|---|\n");
        for g in &goldens {
            let verdict = if bless {
                "📷 recorded"
            } else if g.pass && g.status == "CROSS-GPU" {
                // A pass on the loose mean against another card's image is not a match.
                "✅ within the cross-GPU tolerance"
            } else if g.pass {
                "✅ match"
            } else if g.status == "SKIPPED" {
                "⏭ SKIPPED"
            } else if !g.status.is_empty() {
                g.status // MISSING GOLDEN / SIZE MISMATCH / RENDER ERROR — not a pixel diff
            } else {
                "❌ differ"
            };
            md.push_str(&format!(
                "| {} | {} | {:.3} | `{:016x}` | {} | `{}` |\n",
                g.name, g.max_d, g.mean_d, g.checksum, verdict, g.reproduce
            ));
        }
        md.push_str(&format!(
            "\n**{}/{} golden images {}.**\n\n## Summary\n\n{}\n",
            gold_pass, gold_total,
            if bless { "recorded" } else { "within tolerance" },
            match (ok, skipped_total) {
                (true, 0) => "✅ ALL CHECKS PASSED".to_string(),
                (true, n) => format!("✅ NO FAILURES — {n} skipped: this GPU is too slow for them (see GPU speed above)"),
                (false, _) => "❌ FAILURES PRESENT — see table above".to_string(),
            }
        ));
        // A full run never runs the opt-in groups, and "ALL CHECKS PASSED" must not read as if it
        // had: name what was not run, and how to run it.
        let not_run = opt_in_not_run(filter.as_deref());
        let not_run_line = (!not_run.is_empty()).then(|| {
            format!(
                concat!(
                    "Opt-in groups NOT run: {} (each runs only when named: --selftest --selftest-filter NAME; ",
                    "the release checklist requires each once per release)."
                ),
                not_run.join(", ")
            )
        });
        if let Some(l) = &not_run_line {
            md.push_str(&format!("\n{l}\n"));
        }
        // The machine, its speed in every mode, and where the run's time went: the next questions
        // about a tester's run, answered in the same report (2026-11-01). Nothing here names the
        // user or the computer (`machine` module header).
        md.push_str("\n## Machine\n\n```text\n");
        md.push_str(&crate::machine::profile_text(&sys, self.render_state.as_ref(), None, 30));
        md.push_str("```\n\n## GPU speed by mode\n\n```text\n");
        md.push_str(&profile_lines);
        md.push_str("```\n\n## Slowest checks\n\n");
        let total_ms: u128 = checks.iter().map(|r| r.wall_ms).sum();
        md.push_str(&format!(
            "{} checks took {:.1} s in all; the ten slowest:\n\n| Check | Parameters | Time |\n|---|---|---|\n",
            checks.len(),
            total_ms as f64 / 1000.0
        ));
        let mut slowest: Vec<&Ran> = checks.iter().collect();
        slowest.sort_by_key(|r| std::cmp::Reverse(r.wall_ms));
        for r in slowest.iter().take(10) {
            md.push_str(&format!(
                "| {} | {} | {:.1} s |\n",
                r.check.name.replace('|', "/"),
                r.check.params.replace('|', "/"),
                r.wall_ms as f64 / 1000.0
            ));
        }

        if let Err(e) = std::fs::write(&report_path, &md) {
            eprintln!("Failed to write report to {}: {e}", report_path.display());
        }

        // ---- concise stdout summary ----
        println!("\nFractadyne self-test — {}\n{}", if bless { "BLESS" } else { "VALIDATE" }, "=".repeat(48));
        for r in &checks {
            let c = &r.check;
            match &r.skipped {
                Some(why) => println!("  [SKIP] {} — {why}", c.name),
                None => println!("  [{}] {} — {}", if c.pass { "PASS" } else { "FAIL" }, c.name, c.result),
            }
        }
        for g in &goldens {
            let label = if g.status == "SKIPPED" { "SKIP" } else if bless { "REC " } else if g.pass { "PASS" } else { "FAIL" };
            if g.status.is_empty() {
                println!("  [{label}] golden {} — maxΔ {} meanΔ {:.2}", g.name, g.max_d, g.mean_d);
            } else {
                // Distinct reason (MISSING / SIZE MISMATCH / RENDER ERROR) — not a pixel-diff fail.
                println!("  [{label}] golden {} — {}", g.name, g.status);
            }
        }
        println!("{}", "=".repeat(48));
        // ⚠The in-app Diagnostics panel parses this line (`parse_selftest_verdict`): the counts come
        // first, and anything after the goldens' count is free text.
        println!("checks {checks_pass}/{checks_total}, goldens {gold_pass}/{gold_total}{skip_note} — {}",
            if ok { "OK" } else { "FAILURES PRESENT" });
        println!("GPU speed: {speed_line}");
        println!("{guard_line}");
        if !incomplete.is_empty() {
            let list: Vec<String> = incomplete.iter().map(|g| format!("{} ({} refused, {} GPU errors)", g.tag, g.refused, g.errors)).collect();
            println!("groups not run in full on this GPU: {}", list.join(", "));
        }
        if render_errors > 0 {
            println!("renders failed with a GPU error: {render_errors} (each counted as a check not passed)");
        }
        crate::diag::log_line("selftest", &guard_line);
        if let Some(l) = &not_run_line {
            println!("{l}");
        }
        // What compiling pipelines cost this run: seconds where the driver's shader cache missed
        // (cold, or full: 2026-10-16), milliseconds where it answered (`fractadyne_gpu::pipeline_compile`).
        let compile_line = format!(
            "pipelines: {} created, {:.1} s compiling, longest {} ms",
            fractadyne_gpu::pipeline_compile::compiles_done(),
            fractadyne_gpu::pipeline_compile::compile_ms_total() as f64 / 1000.0,
            fractadyne_gpu::pipeline_compile::compile_ms_max(),
        );
        println!("{compile_line}");
        crate::diag::log_line("gpu", &compile_line);
        println!("report → {}\n", report_path.display());
        ok
    }
}

#[cfg(test)]
#[path = "../../tests/unit/harness/selftest/opt_in_tests.rs"]
mod opt_in_tests;

#[cfg(test)]
#[path = "../../tests/unit/harness/selftest/group_tally_tests.rs"]
mod group_tally_tests;

#[cfg(test)]
#[path = "../../tests/unit/harness/selftest/wait_alive_tests.rs"]
mod wait_alive_tests;

#[cfg(test)]
#[path = "../../tests/unit/harness/selftest/frame_signature_tests.rs"]
mod frame_signature_tests;

mod count_base;
mod formula_params;
mod formula_slice;
mod hold_view;
mod round_trip;
mod speed_rounds;
mod stat_layer_fit;
mod tour_coloring;
mod tour_formula_values;
mod tour_frame_view;
mod tour_trap_fit;
mod trap_fit_view;
mod trap_tail_repeat;
mod trap_tail_zero;
mod trap_walk;
mod trap_windows;
mod value_drawn;
mod value_false_stop;
mod value_motion;
mod value_stop;
mod view_rotation;
mod angle_colorings;
mod basins;
mod orbit_shape;
mod main_stack;
mod walk_state;
mod worker_families;

// The inside by its period (coloring plan D3), in a group of its own so the list above keeps its order.
mod period_inside;
// A custom formula's settled orbits, their basins and the distance to them (design/custom-formulas.md §12).
mod settled_basins;
mod mass_motion;
mod optics;
// The check groups lifted out of run_selftest (hygiene stage 7e), in RUN_ORDER's order.
mod speed_probe;
mod iter_chunk;
mod live_split;
mod cycle_check;
mod honest_step;
mod julia_critical;
mod worker;
mod renorm;
mod ref_reuse;
mod ref_overlap;
mod orbit_cache;
mod view_thumb;
mod deep_location;
mod export_contain;
mod width_independence;
mod colour_box;
mod de_pixels;
mod de_dip;
mod palette_fade;
mod fe_df32_probe;
mod numeric;
mod symmetry;
mod abs_family;
mod custom_formula;
mod custom_dip;
mod life;
mod lsystem;
mod multibrot_sa;
mod bla;
mod aux_bla;
mod aux_series;
mod angle;
mod band_texture;
mod stat_layer;
mod stat_bump;
mod stat_gloss;
mod trap_tail;
mod trap_place;
mod consistency;
mod counters;
mod catalog;
mod live_res;
mod retreat;
mod expmap;
mod assemble;
mod settings_quarantine;
mod iter_budget;
mod nr_zoom;
mod ref_pick;
mod coords;
mod curated_poi;
mod script;
mod metadata;
mod display;
mod view_coloring;
mod band_seams;
mod palette_aa;
mod color_sig;
mod coloring_reset;
mod fringe;
mod lanes;
mod hook;
mod transfer;
mod palette_adjust;
mod equalize;
mod tour_equalize;
mod video_equalize;
mod trap_equalize;
mod lossy_formats;
mod palette_oklab;
mod edges;
mod equipotentials;
mod relief;
mod julia_link;
mod coloring_matrix_quick;
mod appearance;
mod replay;
mod checklist;
