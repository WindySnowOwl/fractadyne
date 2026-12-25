//! Pricing the work: the tile cap, the card's measured step cost, the trap, masses and optics step weights, `StepPricer` and `ChunkPricer`, with their tests.


/// Render `req` offscreen and read the colored image back to the CPU. Synchronous
/// (blocks until the GPU finishes). Single-texture for now, so the result is clamped
/// to the device's max 2D texture dimension (e.g. 8192); supersampling is reduced if
/// `resolution × ss` would exceed it.
/// Wall-priced tile cap for the NEXT export tile (design/mode2-chunking.md §12, offline
/// flavor). The static tile bound prices work NOMINALLY (`tile²·ss²·iter`), and nominal is not
/// real: at a wrap-storm view (BLA skips nothing, rebases every few hundred iterations) a
/// nominally-budgeted tile runs seconds — crash-1787194989 was 64²-px thumbnail tiles at
/// 6.55e10 nominal racing the live walk. Every tile's WALL time is already observable (the loop
/// polls Wait per tile), so the next tile halves when this one ran hot and doubles back when
/// clearly cheap — bounded oscillation-free by the [16, static-bound] clamp. The FIRST tile of a
/// render is still nominal-priced (no observation yet): that single opening overshoot is the
/// recorded residual, and it is one tile, not a sustained sequence.
pub(crate) fn export_tile_cap(cap: u32, wall_ms: f64, ceiling: u32) -> u32 {
    /// Past this, halve: comfortably under the ~900 ms band even if the NEXT (halved) tile is
    /// as mispriced as this one was.
    const HOT_MS: f64 = 500.0;
    /// Under this, double: a clearly-cheap region should not pay 4× the tile count forever.
    const CHEAP_MS: f64 = 100.0;
    let next = if !wall_ms.is_finite() || wall_ms < 0.0 {
        cap
    } else if wall_ms > HOT_MS {
        cap / 2
    } else if wall_ms < CHEAP_MS {
        cap.saturating_mul(2)
    } else {
        cap
    };
    next.clamp(16, ceiling.max(16))
}

/// [`export_tile_cap`] for a whole render, with a memory of what halving bought.
///
/// ⭐**A tile's wall is not always its area's.** Where every pixel runs a long chain of iterations
/// (a minibrot's interior at 200,000), a tile takes as long as ONE pixel's chain, whatever its size,
/// until the tile is big enough to fill the card. Halving such a tile does not shorten it; it only
/// doubles how many the frame pays. The RTX 3070 at the coloring matrix's 9.3e78 minibrot with
/// Decomposition (no BLA): a chain of ~550 ms, just past [`export_tile_cap`]'s 500 ms, so its tiles
/// halved from 132 to 16 px, each still ~550 ms, 462 tiles where 2 would do: 28.7-30.2 s against the
/// plain CLI render's 1.8 s on the same card (2026-11-15). The RTX 3080's chain sits under 500 ms, so
/// it never halved: the "20x slower card" was this cliff. So when a hot tile's successor, at most
/// half its area, is not even a quarter faster, the cap goes back to the larger tile and does not
/// halve below it again: those tiles were no slower and no less safe. A tile in the lethal band
/// ([`SERIAL_MAX_MS`]) still halves whatever the floor, as before.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TileCap {
    pub(crate) cap: u32,
    ceiling: u32,
    /// Halving below this was seen not to help (16 until then).
    floor: u32,
    /// The last tile, when it ran hot: its area (px), its wall (ms) and the cap it was cut at.
    last_hot: Option<(u64, f64, u32)>,
}

/// Past this a tile halves whatever [`TileCap`] has learned: the lethal band's edge (the app's
/// `TDR_LETHAL_MS`, 0.9 s), where no "it would be no faster" argument is worth the watchdog.
pub(crate) const SERIAL_MAX_MS: f64 = 900.0;

impl TileCap {
    pub(crate) fn new(ceiling: u32) -> Self {
        Self { cap: ceiling, ceiling, floor: 16, last_hot: None }
    }

    /// One tile of `area` px, cut at the current cap, took `wall_ms`: set the cap for the next.
    pub(crate) fn observe(&mut self, area: u64, wall_ms: f64) {
        const HOT_MS: f64 = 500.0;
        let was = self.cap;
        let hot = wall_ms.is_finite() && wall_ms > HOT_MS;
        if hot && wall_ms < SERIAL_MAX_MS {
            if let Some((pa, pw, pcap)) = self.last_hot {
                if pcap > was && area.saturating_mul(2) <= pa && wall_ms >= 0.75 * pw {
                    self.floor = self.floor.max(pcap.min(self.ceiling));
                    self.cap = self.floor;
                    self.last_hot = None;
                    return;
                }
            }
        }
        let next = export_tile_cap(was, wall_ms, self.ceiling);
        self.cap = if wall_ms >= SERIAL_MAX_MS { next } else { next.max(self.floor) };
        self.last_hot = hot.then_some((area, wall_ms, was));
    }
}

/// One-time gate for the export tile trace: `FRACTADYNE_TRACE` containing `tile` prints one
/// stderr line per export tile (origin, size, wall, cap) — the offline counterpart of the app's
/// live `tile` trace category, so a tile-cost curve can be captured without a debugger.
pub(crate) fn tile_trace_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("FRACTADYNE_TRACE")
            .map(|v| v.split(',').any(|c| c.trim() == "tile"))
            .unwrap_or(false)
    })
}

#[cfg(test)]
#[path = "../../tests/unit/export/pricing/tile_cap.rs"]
mod tile_cap;

/// Iteration-window pricing for the per-tile chunked iterate — the actuator the area cap cannot
/// be (crash-1787292746): a dwell-bound tile is LATENCY-bound, so its wall is
/// `max_dwell / serial_chain_rate` regardless of tile area (measured: a 20x20 tile cost the same
/// 0.5 s as the 50x50 beside it). Only splitting the ITERATION range bounds the dispatch. Windows
/// are wall-priced like the area cap (halve hot, double cheap), and every tile OPENS at a window
/// bounded by the worst serial cost observed so far this render (`worst_ms_per_iter`, a
/// high-water mark seeded from a pessimistic 1M iters/s serial floor) — so the first tile of a
/// dwell cliff can overshoot the target band at most by the ratio of the true serial rate to the
/// worst observed one, instead of arbitrarily (the "first tile is nominal-priced" hole, closed).
pub(crate) const CHUNK_HOT_MS: f64 = 400.0;
/// Under this, the next window doubles — a settled-cheap tile sweeps its range in a few passes.
const CHUNK_CHEAP_MS: f64 = 100.0;
/// Opening-window serial-rate floor, iters/ms (1M iters/s). Pessimistic on purpose: on hardware
/// where the true serial chain rate is lower, the FIRST hot chunk halves the window and raises
/// the high-water mark, so subsequent openings tighten; the exposure is one bounded overshoot.
pub(crate) const CHUNK_SERIAL_FLOOR_IPMS: f64 = 1000.0;
/// A trap frame's chunk pass (`ExportRequest::trap_chunks`): what one segment of an outline's
/// scan may add to an iteration along one pixel's chain, ms. Measured 2026-12-03 on the RTX 3080 where
/// every step scans a full 192-entry list: ~14 us a step at 1k, 4k and 16k px alike, ~0.073 us a
/// segment; 0.5 us leaves ~7x for slower cards, and every later window is priced from measured walls.
pub(crate) const TRAP_SEG_SERIAL_MS: f64 = 5.0e-4;
/// The same for any other trap shape: the circle measured ~0.3 us a step a trap there.
pub(crate) const TRAP_SHAPE_SERIAL_MS: f64 = 2.0e-3;
/// What one segment of an outline's scan adds to a pixel-step at full occupancy, in the card's direct
/// steps: measured ~0.53 there (a full 192-entry scan 5.5e-7 ms a step at 512x512, the calibrated
/// direct step 5.35e-9).
pub(crate) const TRAP_SEG_STEPS: f64 = 1.0;
/// The same for any other trap shape, in an export's chunk pass (`card_step_ms_priced`): a guard on a
/// pass's length, not an estimate (two circles measured ~2.4 direct steps with the step itself). The
/// live view prices each shape at its measured cost instead ([`trap_shape_steps`]).
pub(crate) const TRAP_SHAPE_STEPS: f64 = 8.0;
/// Window floor in the NORMAL cost regime: keeps the pass count bounded (a 4M ask is at most
/// ~244 passes) — per-pass fixed overhead is ~1 ms, so the floor bounds chunking overhead well
/// under the serial work it prices.
///
/// ⚠⚠**This is a SOFT floor — it yields to the hot budget** (see [`ChunkPricer::window_floor`]).
/// Device loss 2026-09-12: at a deep rebase-heavy interior view (mode 0, ~5.2M iters, 5K×ss4) the
/// serial cost hit ~0.107 ms/iter, so even the minimum 16,384-iter window cost **~1,750 ms** — 4.4×
/// the 400 ms target and past the ~2 s driver watchdog. The pricer had correctly computed a
/// ~3,700-iter window from the observed rate, but `.max(CHUNK_MIN_ITERS)` inflated it back to the
/// lethal 16,384 every pass, and the device was lost after ~500 s of ~1.8 s chunks (reproduced
/// headlessly, exit-2, twice). A fixed iteration floor is a fixed floor on cost only if the
/// per-iteration cost is bounded, and it is not. The floor now drops below 16,384 exactly when the
/// worst observed serial rate says 16,384 iters would exceed `CHUNK_HOT_MS`.
const CHUNK_MIN_ITERS: u32 = 16_384;
/// The HARD floor: the window never drops below this however hot the location, so the pass count
/// stays bounded even in a pathological interior (a 5.2M ask is then at most ~20k passes). If a
/// single 256-iter dispatch still exceeds the watchdog, only lowering the RESOLUTION can help, and
/// that is the frame-cost controller's job, not the chunker's.
pub(crate) const CHUNK_ABS_MIN: u32 = 256;

/// ⭐⭐OCCUPANCY-SIZED, STEP-BOUNDED MODE-2 TILES (beta.150). The tiled loops sized a tile so that
/// `tile² · ss² · max_iter` fit the work budget, i.e. as if every pixel ran every iteration. At
/// 1.2e148 (800k iterations) that is a 158-px tile, 25k pixels, against the ~262k this card needs in
/// flight to be busy; the tiles run one after another, and each cost ~25 ms whatever its area,
/// because a tile's wall is its slowest pixel's chain of dependent steps. Measured on the RTX 3080
/// at 1080p, same steps, same pixels: 56/79/112/158-px tiles took 16.9/9.0/5.3/2.4 s of GPU iterate.
///
/// Growing the tile needs another bound on a dispatch, and in mode 2 an iteration window is not
/// one: BLA skips ~250 iterations a step at that view, so a window's nominal work says little about
/// its cost, and a window sized for the worst case (no skipping; measured ~0.1 ns per floatexp step
/// on a busy card) would split a frame into thousands of passes. Mode-2 tiles therefore grow to
/// [`OCC_TILE_SAMPLES`] per side and run STEP-BOUNDED passes ([`TileChunker::run_tile_steps`]):
/// each pixel stops after `step_cap` executed steps, and passes repeat until none is running. One
/// step's cost has a ceiling, so `area × step_cap` bounds a pass whatever BLA does, and
/// [`StepPricer`] keeps passes in the `CHUNK_CHEAP_MS`..`CHUNK_HOT_MS` band from their measured
/// walls. Where the passes split never changes a pixel (the note at `step_cap` in the shader), and
/// mode 2's chunked and single-pass entry points agree bit for bit, so `render_iter_tiled`, which
/// picks its entry point lazily, can use it too. Modes 0/1 have no BLA, their nominal work is close
/// to their real work, and they keep their tiles.
///
/// ⭐2048, not the first 1024: once a thinning tile packs its running pixels ([`Packer`]), what a
/// tile still pays for being a tile is its last few pixels — one chain of dependent steps, run
/// once per tile and one tile after another — and every pass's fixed submit-and-read cost. Fewer,
/// larger tiles pay both fewer times. Measured at 4K on the RTX 3080 (packing on, 12 tiles of
/// 960×720 against 4 of 1920×1080, same images): 1.2e148 2.99 → 2.54 s of iterate, 4.2e275
/// 0.71 → 0.56 s, the ladder's period-951,094 minibrot 9.16 → 9.05 s, the longest pass 176 ms
/// either way. The tile state is allocated at the tile's own size, not a square of this side
/// (`render_export` and `render_iter_tiled`): 265 MB at 1920×1080, where a 2048² square would
/// take 537.
const OCC_TILE_SAMPLES: u32 = 2048;

/// Row height (or column width) that splits `extent` into equal parts no larger than `tile`. The
/// tile loops' own rule — `tile`-sized from the origin, the remainder last, and no tile wider than
/// its row is tall — left a 1080-px frame at 1024-px tiles with a 56-px last row cut into 35 tiles
/// of 56², each as latency-bound as the small tiles this replaces (37 tiles, measured). Equal
/// parts give that frame four 960×540 tiles.
pub(crate) fn balanced_extent(extent: u32, tile: u32) -> u32 {
    let parts = extent.div_ceil(tile.max(1)).max(1);
    extent.div_ceil(parts).max(1)
}

/// Tile side, output px, for a step-bounded render: never smaller than the nominal-work tile.
pub(crate) fn occupancy_tile(by_work: u32, ss: u32) -> u32 {
    by_work.max(OCC_TILE_SAMPLES / ss.max(1))
}

/// ⭐THE CARD'S MEASURED COST OF ONE PIXEL-STEP, ms, per precision mode (direct, df32, floatexp;
/// f64 bits, 0 = unknown): the app's start-up speed check and dispatch ceiling
/// (`set_card_step_ms`). An export sizes its tiles ([`export_plan`]) and the first passes of its
/// pricers from it, so that on a slow card one pass stays near [`CHUNK_HOT_MS`].
///
/// Why (Eris, Intel HD Graphics 4400, OpenGL, 2026-11-10): the export's own sizing assumed a fast
/// card. The tile is bounded by a nominal-work budget of 2e10 steps (~112 s at that card's 5.6e-6 ms
/// a df32 step), the chunked iterate's window by a SERIAL cost per iteration and never below
/// [`CHUNK_ABS_MIN`] iterations, and the step-bounded passes by a 1.5 ns prior and
/// [`STEP_MAX_PX_STEPS`] (~3.4 s at 5.6 ns). A 3840x5841 2x-supersampled dual export there ran passes
/// the log priced at 2.7-2.9 s; it came back all black, and the window's next frame then waited in the
/// driver forever (dev.13-dev.16, `--shot … --export-live`). On a fast card the tile bound is above
/// every tile the nominal-work budget already allows; the opening window changes only for a tile at
/// that budget, priced worse than one window can hold (df32 on the RTX 3080: two windows, not one).
static CARD_STEP_MS: [std::sync::atomic::AtomicU64; 3] =
    [std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0)];

/// Record the card's measured worst cost of one pixel-step in `mode` (0 df32, 1 direct, 2 floatexp:
/// the app's `RenderMode` numbers), ms; 0 or anything not finite and positive forgets it.
pub fn set_card_step_ms(mode: u32, ms: f64) {
    if let Some(slot) = CARD_STEP_MS.get(mode as usize) {
        let v = if ms.is_finite() && ms > 0.0 { ms } else { 0.0 };
        slot.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }
}

/// The card's cost of one pixel-step in `mode`, ms, where the app has measured it.
pub fn card_step_ms(mode: u32) -> Option<f64> {
    let v = f64::from_bits(CARD_STEP_MS.get(mode as usize)?.load(std::sync::atomic::Ordering::Relaxed));
    (v.is_finite() && v > 0.0).then_some(v)
}

/// ⭐What one step of a frame that measures traps costs, in steps of the same frame without them, on
/// this card in `mode` (the live half of the trap windows, 2026-12-08): 1, plus what each trap adds
/// in the card's direct steps (`steps`: each trap's [`trap_steps`]), over the card's step in `mode`.
/// A trap's distance is the same f32 arithmetic in every mode, so a deep frame's dearer step makes the
/// trap a smaller share of it. The live view prices each of a trap frame's pixels as this many and the
/// twin prices its walks the same, so a pass is sized for the trap's cost and its readings stay in
/// plain steps. Before the card is measured a direct or df32 step counts as one direct step, the
/// dearest guess, and a floatexp step as [`TRAP_FE_DIRECT_STEPS`].
pub fn trap_step_weight(mode: u32, steps: impl IntoIterator<Item = f64>) -> f64 {
    trap_step_weight_of(mode, steps.into_iter().sum())
}

/// What one trap adds to a step, in the card's direct steps, for [`trap_step_weight`]: an outline whose
/// step reads up to `scan` segments (its longest cell list, the most a step reads) at
/// [`TRAP_SEG_STEPS`] each; any other shape, and an outline with no drawing (which measures as the
/// point), its measured cost placed at `place` ([`trap_place_steps`]).
pub fn trap_steps(
    shape: fractadyne_core::coloring::TrapType,
    place: fractadyne_core::coloring::TrapPlace,
    scan: u32,
) -> f64 {
    if shape == fractadyne_core::coloring::TrapType::Outline && scan > 0 {
        f64::from(scan) * TRAP_SEG_STEPS
    } else {
        trap_place_steps(shape, place)
    }
}

/// What `shape` placed at `place` adds to a step, in the card's direct steps: its measured cost with
/// its count ([`trap_shape_steps`]), and the square plate's own, one mode or two (its settings are the
/// placement's, not the count's).
pub fn trap_place_steps(
    shape: fractadyne_core::coloring::TrapType,
    place: fractadyne_core::coloring::TrapPlace,
) -> f64 {
    use fractadyne_core::coloring::{DrumShape, TrapType};
    if shape == TrapType::Drum && place.waves.drum == DrumShape::Square {
        // Eight sines and cosines a mode, measured as the others in its own tier (2026-12-10, six rounds
        // against Smooth's 61): one mode 1.41 (147.5 ms), two 1.63 (161.0).
        if place.waves.mode2.is_some() {
            1.8
        } else {
            1.5
        }
    } else if shape == TrapType::Drum && place.waves.mode2.is_some() {
        // The round drum with two modes: two table reads, an atan2 and four sines and cosines, measured
        // 2.11 the same way (192.3 ms against Smooth's 62, six rounds, 2026-12-10).
        2.5
    } else {
        trap_shape_steps(shape, place.count(shape))
    }
}

/// What an outline trap whose step reads `segments` of its lists on average adds to a step, in the
/// card's direct steps (the call itself, its cell's lookup and its transform, then each segment), for
/// [`trap_step_weight_of`].
pub fn trap_outline_steps(segments: f64) -> f64 {
    TRAP_OUTLINE_CALL_STEPS + segments.max(0.0) * TRAP_SEG_STEPS
}

/// What an outline trap's step costs before it reads a segment, in the card's direct steps: its
/// transform, its cell's lookup and the first bound, the steps that read none. Measured on the RTX
/// 3080 (2026-12-08, direct exports, the trefoil on both traps, iterate against Smooth's): the user's
/// 12-03 view at 942x735, 12,894 iterations, 8.3 plain steps a step, where this prices 10.7 from its
/// sample orbits; the seahorse valley at 2e6x, 320x200, 9.5 at 100,000 iterations and 12 at 20,000,
/// where it prices 7.9. Within a third either way; the live budget learns the rest.
const TRAP_OUTLINE_CALL_STEPS: f64 = 2.0;

/// ⭐What a trap shape other than the outline adds to a step, in the card's direct steps, drawn with
/// `count` (`TrapPlace::count`: the square wave's harmonics, the sine wave's overlaid ones). Measured
/// on the RTX 3080 (2026-12-08: direct exports of the neck between the cardioid and the period-2 bulb
/// at 1e3x, 800x500, 50,000 iterations, nearly every pixel a whole orbit, each shape's iterate time
/// against Smooth's, three times interleaved): 0.37 to 0.43 the point, circle, cross, line and sine;
/// 0.47 to 0.52 the square, hexagon and star; 0.61 the S curve; 0.76 the sinc; the square wave 0.9 +
/// 0.096 a harmonic (1.38 at 5, 3.96 at 32); the sine with harmonics overlaid 0.72 + 0.117 a harmonic
/// (0.95 at 2, 4.4 at 32). A point trap with the inside's own beside it measured 0.53 for the two.
/// Each price is a fifth or so above its measurement. ⛔Not the export guard's 8 a trap
/// ([`TRAP_SHAPE_STEPS`]): priced at that, a point trap with the inside's own was 17 steps a step
/// before the card's calibration where it costs 1.5, and dev.65 cut such frames into many small
/// passes (PLUTO's RTX 3070 had not drawn the walk's method-cost-df32-trap step by its 3 s cap,
/// 2026-12-08).
pub fn trap_shape_steps(shape: fractadyne_core::coloring::TrapType, count: u32) -> f64 {
    use fractadyne_core::coloring::TrapType;
    let n = f64::from(count.max(1));
    match shape {
        TrapType::SquareWave => 1.0 + 0.12 * n,
        TrapType::Sine if count > 1 => 0.9 + 0.14 * n,
        TrapType::Sinc => 0.9,
        // The vibrating ring (coloring plan §12): its atan2, sine and cosine measured 1.34 the same way
        // (2026-12-10: 146 ms against Smooth's 62.5, three rounds interleaved; the circle 0.37 in the
        // same runs, as above), whatever its lobes.
        TrapType::RingWave => 1.5,
        // The ripples: measured 0.80 the same way (112 ms against Smooth's 62, six rounds), whatever
        // their rings; with their code in the tier the square wave's frames +0.1%, the ring's +1.3%.
        TrapType::Ripples => 0.9,
        // The vibrating polygon: an atan2 and two edges' sines and cosines, measured 2.65 the same way
        // (224 ms against Smooth's 61, six rounds).
        TrapType::PolygonWave => 3.0,
        // The round drum in one mode: an atan2 and a sine, measured 1.38 the same way (149.9 ms against
        // Smooth's 63, six rounds, 2026-12-10), whatever its mode.
        TrapType::Drum => 1.5,
        TrapType::SCurve => 0.75,
        TrapType::Square | TrapType::Hexagon | TrapType::Star => 0.6,
        _ => 0.5,
    }
}

/// ⭐What the masses add to a step, in the card's direct steps (design/masses.md step 3): 0 without
/// one that moves an orbit. Measured on the RTX 3080 (2026-12-10: direct exports of an all-interior
/// view, the exact-repeat check off, 800x500 at 4,000 iterations, three rounds interleaved, masses far
/// off with tiny pulls so the picture stays the plain one's): 1, 2, 3 and 4 masses cost 1.22, 1.71,
/// 2.22 and 2.71 plain steps a step under 1/r, and 1.32, 1.93, 2.55 and 3.14 under 1/r² (its square
/// root). Priced a little above.
pub fn masses_steps(masses: Option<&fractadyne_core::masses::Masses>) -> f64 {
    use fractadyne_core::masses::Falloff;
    let pull = match masses.filter(|m| m.pulls()) {
        None => 0.0,
        Some(m) => {
            let k = m.list().len().clamp(1, 4) - 1;
            match m.falloff {
                Falloff::Plane => [0.25, 0.75, 1.25, 1.75][k],
                Falloff::Space => [0.35, 1.0, 1.6, 2.2][k],
            }
        }
    };
    pull + optics_steps(masses)
}

/// How many mirrors and lenses turn the orbits (0 to 4).
fn optics_count(masses: Option<&fractadyne_core::masses::Masses>) -> usize {
    masses.map_or(0, |m| m.optics().geoms().len())
}

/// ⭐What the mirrors and lenses add to a direct step, in the card's direct steps (design/optics.md
/// step 3): 0 without an active element. Measured on the RTX 3080 (2026-12-14, `price_optics.sh`: direct
/// renders of the all-inside view, 800x500 at 4,000 iterations, the exact-repeat check off, three rounds
/// interleaved; plain 13.9 ms): an element no orbit reaches costs its tests, 1.2 to 1.4 plain steps a
/// step for a line, arc or lens and 2.6 for a parabola, four 5.5; a line through the point the orbits
/// spiral into, met nearly every step, 2.7; four such 12.1. Priced a little above the worst.
pub fn optics_steps(masses: Option<&fractadyne_core::masses::Masses>) -> f64 {
    match optics_count(masses) {
        0 => 0.0,
        n => [4.0, 7.0, 10.0, 13.0][n.min(4) - 1],
    }
}

/// ⭐What one step with `masses` costs in mode `mode`'s own plain steps (the live budget's unit): 1
/// without one that moves an orbit. Direct mode's is [`masses_steps`] as a trap's extra is priced
/// ([`trap_step_weight_of`]). ⛔Not that conversion in the perturbation modes: ΔF (`masses_delta_df`,
/// `masses_delta_fe`) is arithmetic in the mode's own number form, and a direct step's extra scaled
/// down by the card's step ratio priced a floatexp ΔF at almost nothing. Measured on the RTX 3080
/// (2026-12-10, design/masses.md §13): an all-inside Julia view (every pixel runs every step: the
/// exact-repeat check and the cycle stop off), plain without BLA, the df32 tail or the renormalized
/// step, against masses far off with tiny pulls; cost per EXECUTED step. df32 (mode 0): plain 0.043
/// ns, 1 mass 0.34, 4 masses 0.98; floatexp (mode 2): plain 0.10, 1 mass 0.40, 4 masses 1.08 (either
/// falloff). Priced a little above, linear in the count between.
pub fn masses_step_weight(mode: u32, masses: Option<&fractadyne_core::masses::Masses>) -> f64 {
    let Some(m) = masses.filter(|m| m.active()) else {
        return 1.0;
    };
    if mode == 1 {
        return trap_step_weight_of(1, masses_steps(Some(m)));
    }
    let k = m.list().len().clamp(1, 4) - 1;
    let pull = match mode {
        _ if !m.pulls() => 1.0,
        0 => [8.5, 13.5, 18.5, 23.5][k],
        _ => [4.25, 6.5, 8.75, 11.0][k],
    };
    pull + optics_deep_steps(mode, Some(m))
}

/// ⭐What the mirrors and lenses add to a step in the perturbation modes, in the mode's own plain
/// steps (design/optics.md §13): 0 without an active element. Measured on the RTX 3080 (2026-12-15,
/// `price4b2.sh`, as the masses' were: an all-inside Julia view at 1e10x and 1e40x, every pixel every
/// step, per EXECUTED step; plain 0.044 ns in df32, 0.10 in floatexp): elements no orbit nears cost
/// 0.25 and 0.46 ns (the clearance's skip, but a pipeline carrying the whole step: most of it is
/// that); a line met nearly every step (`price4b.sh`'s line through the attracting point) 9.2 times
/// the skip in df32 and 6.3 in floatexp, four 15.4 and 13.2: 53 and 88 plain steps in df32, 28 and
/// 59 in floatexp. Priced at the met case, a little above.
pub fn optics_deep_steps(mode: u32, masses: Option<&fractadyne_core::masses::Masses>) -> f64 {
    match optics_count(masses) {
        0 => 0.0,
        n if mode == 0 => [55.0, 68.0, 80.0, 92.0][n.min(4) - 1],
        n => [30.0, 40.0, 50.0, 62.0][n.min(4) - 1],
    }
}

/// ⭐What one iteration with `masses` may cost along ONE pixel's chain in mode `mode`, ms: what opens a
/// chunk pass's first window ([`ExportRequest::chunk_serial_ms`]). A frame with masses is latency
/// bound like a trap frame: on the RTX 3080 a 16x16 render (about one warp group) of an all-inside
/// view costs per step, with 1 and 4 masses, 1.5 and 2.0 us direct, 5.6 and 15 us in df32, 8.7 and
/// 23 us in floatexp (plain: 0.33, 1.0 and 2.5), against the plain opening's 1 us. Four times that,
/// as the trap shapes' leave room for slower cards; every later window is priced from measured walls.
pub fn masses_serial_ms(mode: u32, masses: Option<&fractadyne_core::masses::Masses>) -> f64 {
    let Some(m) = masses.filter(|m| m.active()) else {
        return 0.0;
    };
    let k = m.list().len().clamp(1, 4) - 1;
    // The mirrors and lenses along one chain, direct (2026-12-14, `price2.sh`: a 16x16 render of the
    // all-inside view at 200,000 iterations, per step): plain 0.13 us, a parabola no orbit reaches 1.0,
    // a line met nearly every step 1.06, four met 7.0. Four times that, as the masses' are.
    let optics = match mode {
        1 => [5.0e-3, 1.2e-2, 2.0e-2, 2.8e-2][optics_count(Some(m)).clamp(1, 4) - 1],
        // Deep (2026-12-15, a 16x16 render of the all-inside view at 50,000 iterations, per step): a line
        // met nearly every step 22.6 us in df32 and 26.0 in floatexp, four met 41.8 and 55.5. Four
        // times that.
        0 => [9.0e-2, 1.2e-1, 1.45e-1, 1.7e-1][optics_count(Some(m)).clamp(1, 4) - 1],
        _ => [1.05e-1, 1.45e-1, 1.85e-1, 2.25e-1][optics_count(Some(m)).clamp(1, 4) - 1],
    };
    let optics = if optics_count(Some(m)) == 0 {
        0.0
    } else {
        optics
    };
    if !m.pulls() {
        return optics;
    }
    optics
        + match mode {
            1 => [6.0e-3, 6.7e-3, 7.3e-3, 8.0e-3][k],
            0 => [2.2e-2, 3.5e-2, 4.8e-2, 6.1e-2][k],
            _ => [3.5e-2, 5.3e-2, 7.2e-2, 9.0e-2][k],
        }
}

/// ⭐What one step with `masses` costs in the card's DIRECT steps (`card_step_ms(1)`: the dispatch
/// ceiling's calibrated direct step, 5.35e-9 ms on the RTX 3080), the unit of the nominal tile
/// budget and the card's tile bound: 1 without. Measured on the RTX 3080 at full occupancy
/// (1024x768, an all-inside Julia view, every pixel every step, design/masses.md §13): one mass
/// 0.052 ns a step direct, 0.29 in df32, 0.23 in floatexp; four masses about 1.2, 2.9 and 2.7 times
/// that (the 320x200 readings' ratios). ⛔At the nominal budget's 2e10 steps, a floatexp tile with
/// four masses priced as one direct step a step would run about 13 s; an export chunks such a frame
/// (its windows bound a dispatch), and this prices its windows' throughput.
pub fn masses_direct_steps(mode: u32, masses: Option<&fractadyne_core::masses::Masses>) -> f64 {
    let Some(m) = masses.filter(|m| m.active()) else {
        return 1.0;
    };
    let k = m.list().len().clamp(1, 4) - 1;
    let optics = match (mode, optics_count(Some(m))) {
        (_, 0) => 0.0,
        (1, _) => optics_steps(Some(m)),
        // Deep: the met case's cost per step above (2.3 and 3.9 ns in df32, 2.9 and 6.1 in floatexp, for
        // one and four) in the unit the masses' prices imply (0.29 ns in df32 = 60 direct steps).
        (0, n) => [500.0, 600.0, 700.0, 820.0][n.min(4) - 1],
        (_, n) => [620.0, 840.0, 1060.0, 1300.0][n.min(4) - 1],
    };
    if !m.pulls() {
        return 1.0 + optics;
    }
    optics
        + match mode {
            1 => [11.0, 11.5, 12.5, 13.0][k],
            0 => [60.0, 95.0, 130.0, 165.0][k],
            _ => [48.0, 75.0, 100.0, 125.0][k],
        }
}

/// [`trap_step_weight`] for traps that add `extra` of the card's direct steps to a step between them
/// ([`trap_outline_steps`], [`trap_shape_steps`]).
pub fn trap_step_weight_of(mode: u32, extra: f64) -> f64 {
    if !extra.is_finite() || extra <= 0.0 {
        return 1.0;
    }
    let ratio = match (card_step_ms(1), card_step_ms(mode)) {
        (Some(direct), Some(step)) => (direct / step).min(1.0),
        _ if mode == 2 => 1.0 / TRAP_FE_DIRECT_STEPS,
        _ => 1.0,
    };
    1.0 + extra * ratio
}

/// A floatexp step in direct steps where the card's own cost was never measured, which is every card
/// with a calibration entry (`set_card_step_ms`: the start-up's speed check runs only on the others):
/// far under the ~1,300 the self-test's speed check reads on the RTX 3080 (all interior, BLA and the
/// series off), so a deep trap step is priced dear, never cheap. At one direct step, the guess for
/// the other modes, a 1000-segment ring's deep step priced at 385 plain steps where it costs one or
/// two, and every deep pass of it would have been hundreds of times too short.
const TRAP_FE_DIRECT_STEPS: f64 = 64.0;

/// The tile side, output px, at which one pass of `window` iterations over the tile's samples costs
/// [`CHUNK_HOT_MS`] at `ms_per_step` (at least 16 px).
pub(crate) fn card_tile_side(ms_per_step: f64, window: u32, ss: u32) -> u32 {
    let samples = (CHUNK_HOT_MS / (ms_per_step * f64::from(window.max(1)))).max(1.0);
    ((samples.sqrt() as u32) / ss.max(1)).max(16)
}

/// How much dearer a later step of a climbing tile ([`climb_ask`]) may be than those already run: a
/// mirror met at every step costs about nine times one that no orbit nears ([`optics_deep_steps`]).
const CLIMB_RISE: f64 = 9.0;
/// The longest a climbing pass may take if its new steps all turn out that dear: well inside the
/// watchdog's 2 s.
const CLIMB_WORST_MS: f64 = 1200.0;

/// ⭐The iterations a tile that runs WHOLE may ask for next, once a pass of `ask` took `ms` and left
/// points neither escaped nor found inside: `full` where that is safe. `None`: no worthwhile step up is
/// ([`TileRenderer::tile_climbing`] then cuts the tile). `serial_ms`: the request's price for one
/// iteration along one chain ([`ExportRequest::masses_serial_ms`]), with its margin for slower cards.
///
/// The pass before ran the same first `ask` iterations, so they cost `ms` again; it holds
/// [`CHUNK_HOT_MS`] at the price it measured, and [`CLIMB_WORST_MS`] should every new iteration cost
/// [`CLIMB_RISE`] times that (or the request's own price, if less).
pub(crate) fn climb_ask(ask: u32, full: u32, ms: f64, serial_ms: f64) -> Option<u32> {
    if ask >= full {
        return None;
    }
    // A pass too short to time (or a clock that failed) is priced as the request is.
    let price = if ms.is_finite() && ms > 0.0 { ms / f64::from(ask.max(1)) } else { serial_ms };
    let worst = (price * CLIMB_RISE).min(serial_ms.max(price));
    let by_price = CHUNK_HOT_MS / price;
    let by_worst = f64::from(ask) + (CLIMB_WORST_MS - ms.max(0.0)).max(0.0) / worst;
    let next = by_price.min(by_worst).min(f64::from(full)) as u32;
    (next >= full || next >= ask.saturating_add(ask / 4).saturating_add(1)).then_some(next)
}

#[cfg(test)]
#[path = "../../tests/unit/export/pricing/climb.rs"]
mod climb;

/// The wall a step-bounded pass is sized for, at the worst per-step cost seen so far.
const STEP_TARGET_MS: f64 = 200.0;
/// The per-step cost assumed before any pass is measured, ns per active pixel-step: well above the
/// worst the RTX 3080 has shown (0.42 all-floatexp with BLA off, 0.77 in a BLA pass that included
/// the pipeline's first use, 0.13–0.5 typical at 1.2e148), so the first pass of a render — the
/// unobserved one — runs ~100 ms or less there and has room for a slower card.
const STEP_PRIOR_NS: f64 = 1.5;
/// Pixel-steps (`running × step_cap`) no pass may exceed, whatever was measured: the bound on a pass
/// whose steps turn out costlier than every step before it (a new tile, a new kind of step). At the
/// worst cost measured, 0.77 ns, it is ~460 ms. Public for the selftest, which holds
/// `max_dispatch_work` to it.
pub const STEP_MAX_PX_STEPS: f64 = 6.0e8;
/// The most steps a FOLLOWING pass ([`StepPricer::cap_for`]) may ask of a pixel. A thin tail is one
/// chain of dependent steps at 2–7 µs a step whatever its pixel count, so [`STEP_MAX_PX_STEPS`] over
/// a few running pixels bounds nothing; 32,768 such steps are ~230 ms at the slowest chain measured.
/// The ladder's period-951,094 minibrot asked at most ~10,000 (4K, RTX 3080, 2026-10-19).
const STEP_MAX_FOLLOW_CAP: f64 = 32_768.0;
/// A pass's step cap is never below this: a bounded pass count even on a pathological card.
pub(crate) const STEP_MIN_CAP: u32 = 16;
/// The floor under a pass target (`ExportRequest::pass_ms`, [`StepPricer::cap_for`]): on the RX
/// 6800 XT a 16-step pass over a busy 9.3e78× tile took 15 ms at p90 and 30 at p99 against an 8 ms
/// target (PLUTO, 2026-10-09), so the export's floor was itself the stall.
const STEP_MIN_CAP_TARGET: u32 = 2;
/// A pass prices steps only when this many pixels were active in it. With fewer, the card is not
/// busy and the wall is one pixel's chain, not per-step cost (measured up to 1,500 ns per
/// pixel-step at a few hundred active pixels), which would shrink every later cap for nothing.
const STEP_PRICE_MIN_ACTIVE: u64 = 131_072;

/// Cross-render-tile pricing for the step-bounded passes: the worst observed cost per ACTIVE
/// pixel-step (it only rises), and the cap that puts a pass at [`STEP_TARGET_MS`] at that cost.
/// Priced per pixel-step rather than per pass so a new tile, whose pixels are all active again,
/// opens at the cost the last busy pass showed instead of at whatever its nearly-finished tail
/// happened to allow. A worker GPU's mode-2 walks are priced by one too (`LiveTwin::walk`).
#[derive(Clone, Debug)]
pub(crate) struct StepPricer {
    worst_ns: f64,
    measured: bool,
    /// The wall a pass is sized for, ms ([`STEP_TARGET_MS`] unless `ExportRequest::pass_ms`).
    target_ms: f64,
    /// Under a pass target: the last [`STEP_RECENT`] priced passes, whose MEDIAN prices the next
    /// one instead of the worst ever seen. A pass's wall runs from its submission to its readback,
    /// so on a card shared with the window it includes waiting behind the window's frames: on the
    /// RTX 3080 (2026-10-09) one cold first pass read 9.2 ns a step and the rest 0.15 with a 10 ms
    /// wait every few passes, and the worst-ever price held a 9.3e78× sample at the 16-step floor
    /// for 14,400 passes. The worst-ever rule is a margin against the watchdog for passes sized in
    /// hundreds of ms; a pass target is milliseconds, where even a 20× underprice stays far from it.
    recent: Option<Vec<f64>>,
    /// Under a pass target: the last pass's cap and wall, which size the next pass of the same
    /// tile ([`Self::cap_for`]).
    last: Option<(u32, f64)>,
    /// The most pixel-steps one pass may ask: [`STEP_MAX_PX_STEPS`], lower on a card measured slow
    /// ([`Self::with_card`]).
    max_px_steps: f64,
}

/// Passes in the median a pass target prices from ([`StepPricer::recent`]).
const STEP_RECENT: usize = 9;

impl StepPricer {
    pub(crate) fn new() -> Self {
        Self::for_pass(None)
    }
    /// Passes sized for `pass_ms` (`ExportRequest::pass_ms`), else for [`STEP_TARGET_MS`].
    pub(crate) fn for_pass(pass_ms: Option<f64>) -> Self {
        let target = pass_ms.filter(|m| m.is_finite() && *m > 0.0);
        let target_ms = target.map_or(STEP_TARGET_MS, |m| m.min(STEP_TARGET_MS));
        Self {
            worst_ns: STEP_PRIOR_NS,
            measured: false,
            target_ms,
            recent: target.map(|_| Vec::new()),
            last: None,
            max_px_steps: STEP_MAX_PX_STEPS,
        }
    }
    /// The card's measured cost per pixel-step (`card_step_ms`), where there is one: the first pass
    /// is priced at it if it is above [`STEP_PRIOR_NS`] (the prior is replaced by the first
    /// measurement either way), and no pass asks more than [`CHUNK_HOT_MS`] of steps at it.
    pub(crate) fn with_card(mut self, ms_per_step: Option<f64>) -> Self {
        if let Some(c) = ms_per_step.filter(|c| c.is_finite() && *c > 0.0) {
            self.worst_ns = self.worst_ns.max(c * 1.0e6);
            self.max_px_steps = self.max_px_steps.min(CHUNK_HOT_MS / c);
        }
        self
    }
    /// Size passes for `pass_ms` from here on (as [`Self::for_pass`]; a garbage target changes
    /// nothing).
    pub(crate) fn set_pass_ms(&mut self, pass_ms: f64) {
        if pass_ms.is_finite() && pass_ms > 0.0 {
            self.target_ms = pass_ms.min(STEP_TARGET_MS);
            if self.recent.is_none() {
                self.recent = Some(Vec::new());
            }
        }
    }
    /// The cost a pass is priced at, ns per active pixel-step.
    fn price_ns(&self) -> f64 {
        match &self.recent {
            Some(r) if r.len() >= 3 => {
                let mut v = r.clone();
                v.sort_by(|a, b| a.total_cmp(b));
                v[v.len() / 2]
            }
            _ => self.worst_ns,
        }
    }
    /// The step cap for a pass over `area` samples.
    fn cap(&self, area: u64) -> u32 {
        let px_steps = (self.target_ms * 1.0e6 / self.price_ns()).min(self.max_px_steps);
        (px_steps / area.max(1) as f64).clamp(STEP_MIN_CAP as f64, u32::MAX as f64) as u32
    }
    /// The step cap for the next pass over a tile of `area` samples, `active` of them still
    /// running; `fresh` = its first pass. A tile's first pass is priced over the whole area (all of
    /// it runs), and every later pass FOLLOWS the one before: `cap × target / wall`, at most
    /// doubling. One model cannot price both ends of a tile: a busy pass costs its running pixels'
    /// steps, a thinning tail one pixel's chain of dependent steps, whatever few pixels run (sized
    /// by its running pixels, a 9.3e78× tail asked ~27,000 steps and took 100–220 ms, RTX 3080,
    /// 2026-10-09). The last wall measures whichever it is.
    ///
    /// Without a pass target (the export): every pass is [`Self::cap`], the worst price seen,
    /// until the tile's TAIL — fewer than [`STEP_PRICE_MIN_ACTIVE`] pixels running, the card no
    /// longer busy — which follows from the pass before, with [`STEP_MAX_PX_STEPS`] held against
    /// its running pixels and at most [`STEP_MAX_FOLLOW_CAP`] steps. A tail is one pixel's chain of
    /// dependent steps whatever its cap, and at the worst price the ladder's period-951,094
    /// minibrot spent ~600 passes of 43–58 steps in its tails (4K: 2.5 s of ~8 on the RX 6800 XT,
    /// 2026-10-19). Following everywhere was tried first and lost while the card is busy: on the
    /// RX 6800 XT a pass of 289 steps cost 0.20–0.22 ns a step against 0.16 at 135 (1.2e148, 4K),
    /// and a long pass in which half the tile escapes runs unpacked to its end, so 1.2e148 took 5%
    /// longer. Following cannot run away: the pixels still running ran the whole last cap, so a
    /// pass that doubles it does at most twice their work. Under a target the floor is
    /// [`STEP_MIN_CAP_TARGET`].
    pub(crate) fn cap_for(&self, area: u64, active: u64, fresh: bool) -> u32 {
        if self.recent.is_none() {
            return match self.last {
                Some((cap, wall)) if !fresh && active < STEP_PRICE_MIN_ACTIVE && wall.is_finite() && wall > 0.0 => {
                    let floor = STEP_MIN_CAP as f64;
                    let ceiling = (self.max_px_steps / active.max(1) as f64).min(STEP_MAX_FOLLOW_CAP).max(floor);
                    (cap as f64 * (self.target_ms / wall).min(2.0)).clamp(floor, ceiling) as u32
                }
                _ => self.cap(area),
            };
        }
        let floor = STEP_MIN_CAP_TARGET as f64;
        match self.last {
            Some((cap, wall)) if !fresh && wall.is_finite() && wall > 0.0 => {
                (cap as f64 * (self.target_ms / wall).min(2.0)).clamp(floor, u32::MAX as f64) as u32
            }
            _ => {
                let px_steps = (self.target_ms * 1.0e6 / self.price_ns()).min(self.max_px_steps);
                (px_steps / area.max(1) as f64).clamp(floor, u32::MAX as f64) as u32
            }
        }
    }
    /// Record a pass: `active` pixels ran up to `cap` steps in `wall_ms`. The first measurement
    /// REPLACES the prior (the prior is a guess, not evidence); later ones can only raise it.
    pub(crate) fn observe(&mut self, wall_ms: f64, active: u64, cap: u32) {
        if wall_ms.is_finite() && wall_ms > 0.0 && cap > 0 {
            self.last = Some((cap, wall_ms)); // any pass, busy or a tail (`cap_for`)
        }
        if !wall_ms.is_finite() || wall_ms <= 0.0 || active < STEP_PRICE_MIN_ACTIVE || cap == 0 {
            return;
        }
        let ns = wall_ms * 1.0e6 / (active as f64 * cap as f64);
        self.worst_ns = if self.measured { self.worst_ns.max(ns) } else { ns };
        self.measured = true;
        if let Some(r) = self.recent.as_mut() {
            r.push(ns);
            if r.len() > STEP_RECENT {
                r.remove(0);
            }
        }
    }
}

/// Cross-tile pricing state for the chunked iterate. One per render; both tiled loops carry it.
pub(crate) struct ChunkPricer {
    /// High-water mark of observed `wall_ms / window_iters` — an upper bound on the serial cost
    /// per iteration. Only ever rises: a cheap (BLA-skipping, parallel-bound) chunk must never
    /// re-widen the openings that protect the next dwell-bound tile.
    worst_ms_per_iter: f64,
    /// The band a window is held in, ms: [`CHUNK_HOT_MS`] and [`CHUNK_CHEAP_MS`], or twice and half
    /// `ExportRequest::pass_ms`.
    hot_ms: f64,
    cheap_ms: f64,
}

impl ChunkPricer {
    pub(crate) fn new() -> Self {
        Self::for_pass(None)
    }
    /// Windows held around `pass_ms` (`ExportRequest::pass_ms`), else in the export's own band.
    pub(crate) fn for_pass(pass_ms: Option<f64>) -> Self {
        let (hot_ms, cheap_ms) = match pass_ms.filter(|m| m.is_finite() && *m > 0.0) {
            Some(m) => ((2.0 * m).min(CHUNK_HOT_MS), (0.5 * m).min(CHUNK_CHEAP_MS)),
            None => (CHUNK_HOT_MS, CHUNK_CHEAP_MS),
        };
        Self { worst_ms_per_iter: 1.0 / CHUNK_SERIAL_FLOOR_IPMS, hot_ms, cheap_ms }
    }
    /// The card's measured cost per pixel-step (`card_step_ms`) over a tile of `tile_samples`: one
    /// iteration of the whole tile costs at least that on a card whose throughput, not one pixel's
    /// chain, bounds the pass, so the opening window is priced from it where it is the higher.
    /// A trap frame's worst serial cost of one iteration (`ExportRequest::trap_serial_ms`), where it
    /// is the higher: the first window opens no wider than that allows.
    pub(crate) fn with_serial(mut self, ms_per_iter: f64) -> Self {
        if ms_per_iter.is_finite() && ms_per_iter > 0.0 {
            self.worst_ms_per_iter = self.worst_ms_per_iter.max(ms_per_iter);
        }
        self
    }
    pub(crate) fn with_card(mut self, ms_per_step: Option<f64>, tile_samples: u64) -> Self {
        if let Some(c) = ms_per_step.filter(|c| c.is_finite() && *c > 0.0) {
            self.worst_ms_per_iter = self.worst_ms_per_iter.max(c * tile_samples as f64);
        }
        self
    }
    /// The window floor for the current worst observed rate. Normally [`CHUNK_MIN_ITERS`], but
    /// when the worst serial rate says that many iters would exceed [`CHUNK_HOT_MS`] it yields
    /// down to the hot-budget window — never below the hard [`CHUNK_ABS_MIN`]. This is what lets a
    /// deep interior view price a sub-16k window instead of pinning at a lethal floor (device loss
    /// 2026-09-12). In the normal cost regime `hot_window >= CHUNK_MIN_ITERS`, so the floor is
    /// exactly `CHUNK_MIN_ITERS` and every window size — and therefore every rendered pixel — is
    /// unchanged (`render_iter_chunked` is bit-identical for any window; the IterChunk goldens
    /// pin that).
    fn window_floor(&self) -> u32 {
        let hot_window = (self.hot_ms / self.worst_ms_per_iter) as u32;
        CHUNK_MIN_ITERS.min(hot_window).max(CHUNK_ABS_MIN)
    }
    /// Opening window for a tile: the largest window that stays under `CHUNK_HOT_MS` even if some
    /// pixel runs it fully serial at the worst rate seen so far. No `CHUNK_MIN_ITERS` floor here —
    /// `w` already IS that budget window, and flooring it UP is precisely what made a hot location
    /// lethal; the hard `CHUNK_ABS_MIN` still bounds the pass count.
    pub(crate) fn open(&self, max_iter: u32) -> u32 {
        let w = (self.hot_ms / self.worst_ms_per_iter) as u32;
        w.max(CHUNK_ABS_MIN).min(max_iter.max(1))
    }
    /// Record a chunk's measured wall. Garbage walls (NaN/negative) are ignored.
    pub(crate) fn observe(&mut self, window: u32, wall_ms: f64) {
        if window > 0 && wall_ms.is_finite() && wall_ms > 0.0 {
            self.worst_ms_per_iter = self.worst_ms_per_iter.max(wall_ms / window as f64);
        }
    }
    /// Next window within the same tile: halve hot, double cheap, hold the band between. Doubling
    /// past the opening bound is allowed on purpose — within one tile the pixels are the same, so
    /// a cheap chunk is direct evidence the survivors are skipping, not grinding. The floor is the
    /// rate-aware [`window_floor`](Self::window_floor) — `run_tile` calls `observe` before `next`,
    /// so the worst rate is current — which is what actually lets a hot chunk shrink below 16,384
    /// instead of halving down and being floored straight back up.
    pub(crate) fn next(&self, window: u32, wall_ms: f64, max_iter: u32) -> u32 {
        let next = if !wall_ms.is_finite() || wall_ms < 0.0 {
            window
        } else if wall_ms > self.hot_ms {
            window / 2
        } else if wall_ms < self.cheap_ms {
            window.saturating_mul(2)
        } else {
            window
        };
        next.max(self.window_floor().min(max_iter.max(1))).min(max_iter.max(1))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/export/pricing/chunk_pricer.rs"]
mod chunk_pricer;

#[cfg(test)]
#[path = "../../tests/unit/export/pricing/step_pricer.rs"]
mod step_pricer;

#[cfg(test)]
#[path = "../../tests/unit/export/pricing/trap_price.rs"]
mod trap_price;
