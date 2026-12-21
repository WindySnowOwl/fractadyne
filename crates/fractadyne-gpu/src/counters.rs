//! The GPU event counters and what the live path reads back from them: the slot indices, the histograms (normalization, statistics, traps, gradients), the step statistics, the provenance and the content readings, and their sinks.

use super::*;

/// GPU event-counter slot names (design/diagnostics.md D3.3). One `array<atomic<u32>>`
/// storage buffer bound at iterate-pass binding 2; the shader tallies per fragment in
/// registers and commits one `atomicAdd` per slot at fragment end, so the cost is a few
/// atomics per pixel — negligible next to the iteration loop. This is the "did the code
/// path actually execute?" detector (the F4 dead-NaN-marker lesson): a render that claims
/// to exercise rebasing/extended samples/BLA must show nonzero counts.
pub const COUNTER_SLOTS: usize = CTR_STAT_HIST + 2 * STAT_HIST_BUCKETS;
/// Slot indices (keep in sync with mandelbrot.wgsl's `CTR_*` constants).
pub const CTR_REBASE: usize = 0; // Zhuoran rebases taken (mode 2)
pub const CTR_EXT_SAMPLE: usize = 1; // extended-range orbit samples decoded (mode 2)
pub const CTR_GLITCH: usize = 2; // Pauldelbrot glitch flags raised (glitch_on=1)
pub const CTR_BLA_SKIP: usize = 3; // BLA multi-step skips taken
pub const CTR_MAXITER: usize = 4; // pixels that exhausted max_iter (interior/undecided)
pub const CTR_ESC_MIN: usize = 5; // min escaped smooth-iter (f32 bits; seeded 0xFFFFFFFF per frame)
pub const CTR_ESC_MAX: usize = 6; // max escaped smooth-iter (f32 bits)
/// Escaped pixels in the frame, sampled on a 4x4 grid and scaled back up by
/// [`ESC_COUNT_SUBSAMPLE`] when published. The app's content check reads it: a resolved frame
/// whose walk has not reached the view's first escape is one flat interior color, and nothing
/// else on the wire distinguishes that frame from a finished one. Published as a
/// [`ContentReading`] with the frame's tag and cursor.
///
/// ⚠**Subsampled for the same reason `CTR_ESC_MIN`/`MAX` are** — see the shader's
/// `esc_count_commit`. An un-subsampled version of this counter is one atomic address taking an
/// increment from every escaped fragment, which on an exterior-heavy frame is the whole frame
/// serialized on one address.
pub const CTR_ESC_COUNT: usize = 7;
/// The 4x4 grid `esc_count_commit` samples on; keep in sync with the shader's
/// `CTR_ESC_SUBSAMPLE`. The published count is the raw tally times this.
pub const ESC_COUNT_SUBSAMPLE: u32 = 16;
pub const CTR_GRAD_SUM: usize = 8; // Σ|Δ smooth-iter| between adjacent escaped pixels, ×16 clamped
pub const CTR_GRAD_N: usize = 9; // samples in CTR_GRAD_SUM
/// First of [`GRAD_HIST_BUCKETS`] slots holding a log₂ HISTOGRAM of the same per-pair step
/// `|Δ smooth-iter|` that `CTR_GRAD_SUM` totals: bucket 0 = steps under one iteration, bucket
/// `b ≥ 1` = `[2^(b-1), 2^b)`, the last bucket open-ended.
///
/// ⭐⭐**Why a histogram when the mean already exists.** Aliasing is LOCAL, and a mean is not. The
/// live-normalization guard used `mean step × cycle > 0.5`, and a panel that is half smooth exterior
/// (steps ≈ 0) and half dense body (steps far past Nyquist) has its signal cut in half by the
/// smooth half — measured 2026-09-19 on a 1.08e66 Julia panel: mean-based `phase/px 0.494` against a
/// 0.5 threshold, declined, while the body visibly speckled. What decides whether a view reads as
/// noise is how much of it aliases, so the guard needs the FRACTION of pairs whose step passes
/// Nyquist — and that depends on the palette cycle, which only the app knows. Hence a histogram:
/// the shader records the distribution once, and the app reads it against the cycle in force,
/// including after the cycle slider moves, without waiting for a new render.
pub const CTR_GRAD_HIST: usize = 10;
/// Number of log₂ buckets in the step histogram (see [`CTR_GRAD_HIST`]). Covers steps up to 2^10
/// iterations per pixel with room to spare: the guard's Nyquist step is `0.5 / cycle`, which for the
/// Smooth method's `0.004 + slider·0.06` spans roughly 8 to 125.
pub const GRAD_HIST_BUCKETS: usize = 12;
/// One frame's step histogram, as read back.
pub type GradHist = [u32; GRAD_HIST_BUCKETS];

/// First of [`ESC_HIST_BUCKETS`] slots holding a log₂ HISTOGRAM of the escaped pixels' smooth
/// iteration counts, on the same 4x4 grid as `CTR_ESC_COUNT` (written only by `fs_resolve`, i.e.
/// chunked frames): bucket `b` = `[2^b, 2^(b+1))`, bucket 0 also taking anything under one
/// iteration, the last bucket open-ended.
///
/// ⭐**Why.** A moving frame is sized so a single pass walks the view's escape range to its TOP
/// (`norm_range.hi`) — the slowest pixel of the picture. Deep, a few stragglers set that top far
/// above where nearly all of the picture has escaped, and on a slow card that sizes the frame at
/// the ladder's floor (the RX 6800 XT, 2026-09-26: 278×197 while zooming). The distribution lets
/// the sizing ask how far the walk must go for MOST of the picture (`MOTION_NEED_QUANTILE`).
/// Same contention class as `CTR_ESC_COUNT`: the same samples, spread over up to 24 addresses
/// instead of one.
pub const CTR_ESC_HIST: usize = CTR_GRAD_HIST + GRAD_HIST_BUCKETS;
/// Number of log₂ buckets in the escape histogram: up to 2^24 (16.7M) iterations.
pub const ESC_HIST_BUCKETS: usize = 24;
/// One frame's escape histogram, as read back.
pub type EscHist = [u32; ESC_HIST_BUCKETS];

/// ⭐STEP ACCOUNTING, on a fixed 1-in-64 pixel grid (the shader's `step_commit`): how many loop
/// trips the perturbation loops EXECUTED against how many iterations they ADVANCED. `CTR_BLA_SKIP`
/// counts skips taken, not work done, so without these nothing says how many iterations one
/// executed step delivers — the number a comparison with another renderer's skip scheme needs
/// (local plan, 2026-09-27: Imagina delivers 100–750 per step at the deep corpus scenes). The four
/// sums are two-word `(lo, hi)`: a 4K frame's sampled iterations pass 2^32. Read with [`StepStats`].
pub const CTR_STEP_PX: usize = CTR_ESC_HIST + ESC_HIST_BUCKETS; // sampled fragments that ran a loop
pub const CTR_STEP_EXEC: usize = CTR_STEP_PX + 1; // lo/hi: loop trips (BLA skips + full steps)
pub const CTR_STEP_ITER: usize = CTR_STEP_EXEC + 2; // lo/hi: iterations advanced
pub const CTR_STEP_FULL: usize = CTR_STEP_ITER + 2; // lo/hi: full (one-iteration) steps
/// lo/hi: mode-2 full steps taken in the df32 TAIL PHASE (`TAIL_DF32_MIN` in the shader,
/// beta.141) — the share of mode-2 work no longer paying floatexp's cost. (beta.137–140 counted
/// full steps with |δz| ≥ 2^-100 here, the measurement that justified the phase.)
pub const CTR_STEP_BIG: usize = CTR_STEP_FULL + 2;
/// Pixels a step-capped mode-2 chunk pass left still running (beta.150; `step_cap` in the shader).
/// Cleared before and read after every such pass by the export's step-bounded runner, which stops
/// when it reads 0. Only ever nonzero under a cap.
pub const CTR_CHUNK_RUNNING: usize = CTR_STEP_BIG + 2;
/// Pixels that took THE RENORMALIZED STEP ([`Renorm`]), counted on the step-accounting grid — the
/// proof it ran, comparable with `CTR_STEP_PX`.
pub const CTR_RENORM: usize = CTR_CHUNK_RUNNING + 1;

/// First of [`NORM_HIST_BUCKETS`] slots: a FINE histogram of the escaped pixels' smooth iteration
/// counts, for the live palette window (the shader's `norm_hist_commit`, on the 4x4 grid of the
/// escape-range commit, in `fs_resolve` and the single-pass iterates). Bucket `b` holds the values
/// `v` with `floor(NORM_HIST_PER_OCTAVE · log₂(max(v − base, 0) + 1)) = b`, the last open-ended,
/// where `base` is the frame's [`MandelbrotParams::norm_base`]: the app passes the bottom of the
/// view's last reading, so the buckets are finest where the picture is and a narrow deep band
/// (`[181573, 182297]`) still spans a hundred of them.
///
/// ⭐**Why.** The window's top was the frame's MAXIMUM escape, and with any interior in view the
/// slowest escaping pixels sit just under the iteration ask. A user's zoom to 2^127 (2026-10-25)
/// had the top at 91-100% of the ask from 2^93 on while 99% of the picture escaped within ~2,500
/// iterations of the bottom of a 77,000-wide window: the picture went near-black, and every move
/// of the ask re-spread the palette. A quantile of this histogram is the top MOST of the picture
/// reaches ([`NormHist::quantile`]).
pub const CTR_NORM_HIST: usize = CTR_RENORM + 1;
/// Buckets per doubling of `v − base + 1` in the [`CTR_NORM_HIST`] histogram: 4.4% of the distance
/// from the base per bucket, interpolated inside it.
pub const NORM_HIST_PER_OCTAVE: usize = 16;
/// Buckets in the [`CTR_NORM_HIST`] histogram: 26 doublings, up to 2^26 (67M) iterations above the base.
pub const NORM_HIST_BUCKETS: usize = NORM_HIST_PER_OCTAVE * 26;

/// One frame's [`CTR_NORM_HIST`] histogram, with the base its buckets were measured from.
#[derive(Clone, Debug, PartialEq)]
pub struct NormHist {
    /// The frame's [`MandelbrotParams::norm_base`].
    pub base: f32,
    /// [`NORM_HIST_BUCKETS`] counts.
    pub counts: Vec<u32>,
}

/// Where the live path publishes a [`NormHist`] (`MandelbrotParams::norm_hist_out`).
pub type NormHistSink = Arc<std::sync::Mutex<Option<NormHist>>>;

/// The [`CTR_NORM_HIST`] bucket of escape value `v` measured from `base` — the shader's
/// `norm_hist_commit`, for the reader and its tests.
pub fn norm_hist_bucket(v: f32, base: f32) -> usize {
    let x = (v - base).max(0.0) + 1.0;
    (x.log2() * NORM_HIST_PER_OCTAVE as f32).floor().clamp(0.0, (NORM_HIST_BUCKETS - 1) as f32) as usize
}

impl NormHist {
    /// From a counter readback.
    pub fn from_slots(slots: &[u32; COUNTER_SLOTS], base: f32) -> Self {
        NormHist { base, counts: slots[CTR_NORM_HIST..CTR_NORM_HIST + NORM_HIST_BUCKETS].to_vec() }
    }

    /// Samples counted.
    pub fn total(&self) -> u64 {
        self.counts.iter().map(|&c| c as u64).sum()
    }

    /// The escape value by which fraction `q` of the sampled pixels had escaped, interpolated
    /// log-linearly inside its bucket (the buckets are log-spaced). `None` for an empty histogram
    /// or a `q` outside `(0, 1]`.
    pub fn quantile(&self, q: f64) -> Option<f64> {
        if !(q > 0.0 && q <= 1.0) {
            return None;
        }
        let total = self.total();
        if total == 0 {
            return None;
        }
        let want = q * total as f64;
        let mut cum = 0.0;
        let per = NORM_HIST_PER_OCTAVE as f64;
        for (b, &c) in self.counts.iter().enumerate() {
            let next = cum + c as f64;
            if c > 0 && next >= want {
                let frac = ((want - cum) / c as f64).clamp(0.0, 1.0);
                return Some(self.base as f64 + ((b as f64 + frac) / per).exp2() - 1.0);
            }
            cum = next;
        }
        Some(self.base as f64 + (self.counts.len() as f64 / per).exp2() - 1.0)
    }

    /// The sampled escapes as a quantile function (coloring plan C6, Equalize colors): knot i the
    /// value by which share i / `EQ_QUANTILES` had escaped ([`Self::quantile`], log-linear inside a
    /// bucket), kept inside the reading `[lo, hi]` and never decreasing; the first knot is `lo`.
    /// `None` with fewer than 64 samples, too few to be a distribution.
    pub fn quantiles(&self, lo: f32, hi: f32) -> Option<fractadyne_core::coloring::Quantiles> {
        use fractadyne_core::coloring::EQ_QUANTILES;
        if self.total() < 64 || !(hi >= lo) {
            return None;
        }
        let mut q = [lo; EQ_QUANTILES + 1];
        let mut last = lo;
        for (i, k) in q.iter_mut().enumerate().skip(1) {
            let v = self.quantile(i as f64 / EQ_QUANTILES as f64)? as f32;
            last = v.clamp(last, hi);
            *k = last;
        }
        Some(q)
    }
}

#[cfg(test)]
#[path = "../tests/unit/counters/norm_hist_tests.rs"]
mod norm_hist_tests;

/// First of [`TRAP_HIST_BUCKETS`] slots holding a histogram of the ORBIT TRAP's colored value,
/// −log₂ of each orbit's nearest approach to the trap (the shader's `trap_hist_commit`), for
/// "Always fit range" with the orbit-trap method: fixed buckets of 1/[`TRAP_HIST_PER_UNIT`] from
/// [`TRAP_HIST_LO`], on the escape histogram's 4x4 grid, interior pixels included.
///
/// ⭐**A histogram, not a min and max.** At a Multibrot 7 view of 0.77404 + 0.24417i ×21,000
/// (2026-11-06) the values ran 0.80 to 10.35 while 99% of the pixels sat under 4.33, and a pixel
/// on a nucleus reaches 66 (the shader's 1e-20 floor): a window from the extremes would leave the picture
/// as flat as no fitting at all. [`trap_window`] takes quantiles.
pub const CTR_TRAP_HIST: usize = CTR_NORM_HIST + NORM_HIST_BUCKETS;
/// The value at the bottom of [`CTR_TRAP_HIST`]'s first bucket: −log₂ 256, the escape radius.
pub const TRAP_HIST_LO: f32 = -8.0;
/// Buckets per unit of the trap's value in [`CTR_TRAP_HIST`].
pub const TRAP_HIST_PER_UNIT: f32 = 16.0;
/// Buckets in [`CTR_TRAP_HIST`]: up to 68, past the shader's 1e-20 floor (66.4).
pub const TRAP_HIST_BUCKETS: usize = 1216;
/// The quantiles of the trap's values the palette window spans ([`trap_window`]).
pub const TRAP_WINDOW_QUANTILES: (f64, f64) = (0.005, 0.995);

/// First of [`TRAP_HIST_BUCKETS`] slots holding the same histogram as [`CTR_TRAP_HIST`] over the
/// INTERIOR pixels alone (coloring plan C4): the window "Fit to the inside's range" spreads the
/// inside's palette over, which the whole frame's values would set by the outside's.
pub const CTR_TRAP_HIST_IN: usize = CTR_TRAP_HIST + TRAP_HIST_BUCKETS;
/// The quantiles of the inside's trap values its fitted palette spans: the research prototype's
/// 1st and 99th percentiles (design/coloring-plan.md C4).
pub const INSIDE_WINDOW_QUANTILES: (f64, f64) = (0.01, 0.99);

/// The orbit's shape's mean as its aux lane holds it, the fit counts it and the color pass maps it
/// (the shader's `shape_value`, coloring plan F3): a fixed map per kind into the trap histogram's
/// domain ([`TRAP_HIST_LO`] up), linear for the turns (spike 0..1, swirl −1..1); for the areas,
/// which run from about 0.005 (a deep view's spread) to 1, linear below about 0.03 and logarithmic
/// above (`asinh(30 v)`), so one histogram resolves them all; linear for the modulus, 0 to 2.5 (the
/// weights fade past |z| = 2, so its mean stays under about 2.5); the mean step as the areas, 0 to 4
/// (coloring plan §15: 0.003 to 3.4 on the prototype's views); Path length's statistic, its sum
/// (`ShapeSum::stat`), by log10 from 1e-3 (−8) to 1e8 (68). `stat` is the kind's statistic.
pub fn shape_value(kind: fractadyne_core::coloring::ShapeKind, stat: f64) -> f64 {
    use fractadyne_core::coloring::ShapeKind;
    match kind {
        ShapeKind::Spike => -8.0 + 76.0 * stat,
        ShapeKind::Swirl => 30.0 + 38.0 * stat,
        ShapeKind::Area => 30.0 + 9.2 * (30.0 * stat).asinh(),
        ShapeKind::Swept => -8.0 + 18.4 * (30.0 * stat).asinh(),
        ShapeKind::Modulus => -8.0 + 30.4 * stat,
        ShapeKind::Step => -8.0 + 13.8 * (30.0 * stat).asinh(),
        ShapeKind::Path => 12.7 + 6.9 * stat.max(1.0e-3).log10(),
    }
}
/// Pixels that escaped below the frame's count base ([`CountBase`], coloring plan D2), stored as 0:
/// a base set too high. Every pixel, not a grid: one is enough to make the frame wrong.
pub const CTR_BELOW_BASE: usize = CTR_TRAP_HIST_IN + TRAP_HIST_BUCKETS;

/// First of two histograms of [`STAT_HIST_BUCKETS`] slots, of the statistics the layer, the bump
/// and the gloss draw over the escaped pixels (the shader's `stat_hist_commit`, on the 4x4 grid):
/// the stripe average's, then the triangle inequality's. Each is binned over the range the frame
/// was given ([`StatHistRange`]), and read by [`stat_reading`].
pub const CTR_STAT_HIST: usize = CTR_BELOW_BASE + 1;
/// Buckets in each of [`CTR_STAT_HIST`]'s histograms.
pub const STAT_HIST_BUCKETS: usize = 512;
/// The range both statistics fall in, a little wider: the stripe average is a mean of
/// `0.5 + 0.5 sin`, the triangle inequality's of a ratio in 0 to 1.
pub const STAT_FULL_RANGE: (f32, f32) = (-0.01, 1.01);

/// Where a frame bins each statistic the layer's fit reads ([`CTR_STAT_HIST`]): per lane (the
/// stripe average, the triangle inequality's) the value at the bottom of the first bucket and the
/// buckets a unit; a lane at `None` is not counted.
///
/// ⭐**A range the app moves, not a fixed one.** Deep, a whole orbit's average varies by a few
/// thousandths across the view (0.0236 to 0.0261 at the e4000 spiral, 2^1661), which buckets over
/// 0 to 1 hold in one or two. The first frame bins over [`STAT_FULL_RANGE`]; each reading then sets
/// the next frames' range about what it found ([`next_stat_range`]), so the next reading resolves
/// the spread in a hundred buckets or more.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StatHistRange {
    pub lanes: [Option<(f32, f32)>; 2],
}

impl StatHistRange {
    /// A lane over the whole of [`STAT_FULL_RANGE`].
    pub fn full() -> (f32, f32) {
        let (lo, hi) = STAT_FULL_RANGE;
        (lo, STAT_HIST_BUCKETS as f32 / (hi - lo))
    }
    /// The shader's `stat_hist` row: `(lo, per)` a lane, `per` 0 for a lane not counted.
    pub(crate) fn row(&self) -> [f32; 4] {
        let [a, b] = self.lanes.map(|l| l.unwrap_or((0.0, 0.0)));
        [a.0, a.1, b.0, b.1]
    }
}

/// One statistic's distribution over a frame's escaped pixels ([`stat_reading`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StatReading {
    pub median: f32,
    pub p1: f32,
    pub p99: f32,
    /// How many pixels it counted (the 4x4 grid's).
    pub samples: u64,
    /// Whether it ran off the range it was binned over: 1% of its samples or more in an end bucket,
    /// which holds everything past the range.
    pub ran_off: bool,
    /// Whether that range resolved it: it did not run off, and its 1st to 99th percentiles span at
    /// least [`STAT_RESOLVED_BUCKETS`] buckets.
    pub resolved: bool,
}

impl StatReading {
    /// Its fit as a window centered on its median, its 1st to 99th percentiles wide: what the app
    /// holds and glides (`fractadyne_core::coloring::StatFit::of_window`).
    pub fn window(&self) -> (f32, f32) {
        let half = 0.5 * (self.p99 - self.p1);
        (self.median - half, self.median + half)
    }
}

/// The buckets a statistic's 1st to 99th percentiles must span for its reading to be resolved.
pub const STAT_RESOLVED_BUCKETS: f32 = 32.0;

/// What a frame's statistics histograms read, each with the range it was binned over: published by
/// the frame that counted them (`MandelbrotParams::stat_fit_out`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StatReadings {
    pub lanes: [Option<StatReading>; 2],
    pub range: StatHistRange,
}

pub type StatFitSink = Arc<std::sync::Mutex<Option<StatReadings>>>;

/// The distribution in one of [`CTR_STAT_HIST`]'s histograms, binned over `(lo, per)`: its median
/// and 1st and 99th percentiles, each interpolated inside the bucket it falls in. `None` for fewer
/// than 64 samples (no frame that counts it, or too few escaped pixels to say).
pub fn stat_reading(hist: &[u32], (lo, per): (f32, f32)) -> Option<StatReading> {
    let total: u64 = hist.iter().map(|&n| u64::from(n)).sum();
    if total < 64 || per.is_nan() || per <= 0.0 || hist.is_empty() {
        return None;
    }
    let (lo, per) = (f64::from(lo), f64::from(per));
    let at = |frac: f64| -> f64 {
        let want = frac * total as f64;
        let mut cum = 0.0;
        for (k, &n) in hist.iter().enumerate() {
            let next = cum + f64::from(n);
            if n > 0 && next >= want {
                let inside = ((want - cum) / f64::from(n)).clamp(0.0, 1.0);
                return lo + (k as f64 + inside) / per;
            }
            cum = next;
        }
        lo + hist.len() as f64 / per
    };
    let (median, p1, p99) = (at(0.5), at(0.01), at(0.99));
    let ends = u64::from(hist[0]).max(u64::from(hist[hist.len() - 1]));
    let ran_off = ends as f64 >= 0.01 * total as f64;
    let resolved = !ran_off && (p99 - p1) * per >= f64::from(STAT_RESOLVED_BUCKETS);
    Some(StatReading {
        median: median as f32,
        p1: p1 as f32,
        p99: p99 as f32,
        samples: total,
        ran_off,
        resolved,
    })
}

/// The range the next frames bin a statistic over after a reading `r` binned over `cur`: the
/// reading's 1st to 99th percentiles and as much again each side, at least 8 of `cur`'s buckets
/// across (so a reading one or two buckets held is widened enough to hold it again), within
/// [`STAT_FULL_RANGE`]. The whole range again when there was no reading, or when it ran off the end
/// of `cur`.
pub fn next_stat_range(r: Option<&StatReading>, cur: (f32, f32)) -> (f32, f32) {
    let full = StatHistRange::full();
    let Some(r) = r else { return full };
    if r.ran_off || cur.1.is_nan() || cur.1 <= 0.0 || !r.p1.is_finite() || !r.p99.is_finite() {
        return full;
    }
    let spread = r.p99 - r.p1;
    let width = spread
        .max(8.0 / cur.1)
        .max(fractadyne_core::coloring::STAT_FIT_MIN_WIDTH);
    let (flo, fhi) = STAT_FULL_RANGE;
    let lo = (r.p1 - width).max(flo);
    let hi = (r.p99 + width).min(fhi);
    if hi.is_nan() || lo.is_nan() || hi <= lo {
        return full;
    }
    (lo, STAT_HIST_BUCKETS as f32 / (hi - lo))
}

/// The palette window `(lo, hi)` of a [`CTR_TRAP_HIST`] histogram: the values at quantiles `q.0`
/// and `q.1` of its samples, interpolated inside the bucket each falls in. `None` for fewer than 16
/// samples (no orbit-trap frame, or one too small to say) or a window narrower than one bucket.
pub fn trap_window(hist: &[u32], q: (f64, f64)) -> Option<(f32, f32)> {
    let total: u64 = hist.iter().map(|&n| n as u64).sum();
    if total < 16 {
        return None;
    }
    let at = |frac: f64| -> f64 {
        let want = frac * total as f64;
        let mut cum = 0.0;
        for (k, &n) in hist.iter().enumerate() {
            let next = cum + n as f64;
            if n > 0 && next >= want {
                let inside = ((want - cum) / n as f64).clamp(0.0, 1.0);
                return TRAP_HIST_LO as f64 + (k as f64 + inside) / TRAP_HIST_PER_UNIT as f64;
            }
            cum = next;
        }
        TRAP_HIST_LO as f64 + hist.len() as f64 / TRAP_HIST_PER_UNIT as f64
    };
    let (lo, hi) = (at(q.0) as f32, at(q.1) as f32);
    (hi - lo >= 1.0 / TRAP_HIST_PER_UNIT).then_some((lo, hi))
}

/// The distribution of the orbit trap's values in a [`CTR_TRAP_HIST`] histogram, as Equalize colors
/// holds one (coloring plan C6c): knot i the value by which share i / `EQ_QUANTILES` of the samples
/// lie, linear inside the bucket it falls in, the first and last knots the outer edges of the lowest
/// and highest buckets holding any. `None` under [`trap_window`]'s 16 samples. Prototyped against
/// every pixel's exact value (four views, the point and cross traps, 1x to 21,000x): the
/// equalizing remap within 0.032 of a palette sweep, 0.0035 on average over the pixels.
pub fn trap_quantiles(hist: &[u32]) -> Option<fractadyne_core::coloring::Quantiles> {
    use fractadyne_core::coloring::EQ_QUANTILES;
    let total: u64 = hist.iter().map(|&n| n as u64).sum();
    if total < 16 {
        return None;
    }
    let edge = |k: usize| TRAP_HIST_LO as f64 + k as f64 / TRAP_HIST_PER_UNIT as f64;
    let first = hist.iter().position(|&n| n > 0)?;
    let last = hist.iter().rposition(|&n| n > 0)?;
    let mut q = [0.0f32; EQ_QUANTILES + 1];
    q[0] = edge(first) as f32;
    q[EQ_QUANTILES] = edge(last + 1) as f32;
    let (mut k, mut before) = (first, 0u64);
    for (i, x) in q.iter_mut().enumerate().take(EQ_QUANTILES).skip(1) {
        let want = i as f64 / EQ_QUANTILES as f64 * total as f64;
        // The bucket the share falls in: the first whose cumulative count reaches it.
        while k < last && ((before + hist[k] as u64) as f64) < want {
            before += hist[k] as u64;
            k += 1;
        }
        let inside = ((want - before as f64) / (hist[k].max(1)) as f64).clamp(0.0, 1.0);
        *x = (edge(k) + inside / TRAP_HIST_PER_UNIT as f64) as f32;
    }
    // Never decreasing, whatever rounding did.
    for i in 1..q.len() {
        q[i] = q[i].max(q[i - 1]);
    }
    Some(q)
}

/// Where the live path publishes the orbit trap's distribution ([`trap_quantiles`],
/// `MandelbrotParams::trap_dist_out`).
pub type TrapDistSink = Arc<std::sync::Mutex<Option<fractadyne_core::coloring::Quantiles>>>;

#[cfg(test)]
#[path = "../tests/unit/counters/trap_hist_tests.rs"]
mod trap_hist_tests;

#[cfg(test)]
#[path = "../tests/unit/counters/stat_hist_tests.rs"]
mod stat_hist_tests;

/// Where a frame's [`StepStats`] are published for the app (`MandelbrotParams::step_out`).
pub type StepSink = Arc<std::sync::Mutex<Option<StepStats>>>;

/// A counter readback's step accounting (see [`CTR_STEP_PX`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StepStats {
    pub sampled_px: u64,
    pub executed: u64,
    pub iterations: u64,
    pub full: u64,
    pub big: u64,
    /// Sampled pixels that took THE RENORMALIZED STEP ([`CTR_RENORM`]).
    pub renorm_px: u64,
}

impl StepStats {
    pub fn from_slots(s: &[u32; COUNTER_SLOTS]) -> Self {
        let w = |i: usize| (s[i + 1] as u64) << 32 | s[i] as u64;
        StepStats {
            sampled_px: s[CTR_STEP_PX] as u64,
            executed: w(CTR_STEP_EXEC),
            iterations: w(CTR_STEP_ITER),
            full: w(CTR_STEP_FULL),
            big: w(CTR_STEP_BIG),
            renorm_px: s[CTR_RENORM] as u64,
        }
    }
    /// The same from u64 totals SUMMED over tiles or passes (the export path's `counters`): each
    /// half of a pair was summed on its own, so a pair is `hi·2³² + lo` with `lo` already wide.
    pub fn from_u64_slots(s: &[u64; COUNTER_SLOTS]) -> Self {
        let w = |i: usize| (s[i + 1] << 32).wrapping_add(s[i]);
        StepStats {
            sampled_px: s[CTR_STEP_PX],
            executed: w(CTR_STEP_EXEC),
            iterations: w(CTR_STEP_ITER),
            full: w(CTR_STEP_FULL),
            big: w(CTR_STEP_BIG),
            renorm_px: s[CTR_RENORM],
        }
    }
    /// Iterations advanced per executed loop trip (0 when nothing executed).
    pub fn iters_per_step(&self) -> f64 {
        if self.executed == 0 { 0.0 } else { self.iterations as f64 / self.executed as f64 }
    }
}

/// Rebuild the full step histogram from a counter readback.
///
/// ⭐**Bucket 0 (steps under one iteration) is DERIVED, not counted.** The shader skips its atomic
/// because in any smooth region nearly every sample lands there, making it one hot address
/// serialized across the whole frame. Every sample that reaches the histogram also increments
/// `CTR_GRAD_N`, in the same branch, so `N − Σ(buckets 1..)` is exactly the count the atomic would
/// have produced.
///
/// ⚠**This is a design choice, NOT a measured speed-up — do not cite it as one.** It was first
/// written up as recovering "+4–7 ms on the chunked bench-matrix segments", and the A/B disproved
/// that: with it the non-histogram segments (tricorn, burning ship…) moved by the same few ms, the
/// per-pixel term of the bench's fit held at 0.93–0.96× in every run including `main`, and the
/// fixed per-segment term drifted by ~1 ms between two runs of the SAME build. A single control run
/// cannot separate a 2 ms effect from that drift.
pub fn grad_hist_from_slots(slots: &[u32; COUNTER_SLOTS]) -> GradHist {
    let mut h: GradHist = [0; GRAD_HIST_BUCKETS];
    h.copy_from_slice(&slots[CTR_GRAD_HIST..CTR_GRAD_HIST + GRAD_HIST_BUCKETS]);
    let counted: u32 = h[1..].iter().fold(0u32, |a, &c| a.saturating_add(c));
    h[0] = slots[CTR_GRAD_N].saturating_sub(counted);
    h
}

#[cfg(test)]
#[path = "../tests/unit/counters/grad_hist_tests.rs"]
mod grad_hist_tests;
/// Where the live path publishes a [`GradHist`]. A mutex rather than the packed-`AtomicU64` idiom of
/// the other sinks because twelve counts do not fit one word; it is touched once per readback.
pub type GradHistSink = Arc<std::sync::Mutex<Option<GradHist>>>;

/// WHICH DISPATCH a reading measured (design/live-render-robustness.md §5.5, W6). The app sets it on
/// every frame's params ([`MandelbrotParams::provenance`]); each reading captures it when it is ARMED,
/// with the pass's own nominal steps, frame and shader iteration count, and publishes it with the
/// reading. A reading lands 2-3 frames after its pass, so without this a consumer can only guess which
/// dispatch it describes; with it, the consumer compares what it steers against what was measured and
/// counts what it refuses, rather than dropping it silently.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Provenance {
    /// The app's frame that dispatched the pass ([`MandelbrotParams::pass_frame`]).
    pub frame: u64,
    pub view: u8,
    /// The pass's nominal steps ([`MandelbrotParams::nominal_steps`]).
    pub pass_steps: u64,
    /// The iteration texture's size and supersampling.
    pub res: [u32; 2],
    pub ss: u32,
    /// The app's frame kind and walk signature (opaque here: codes and a word).
    pub kind: u8,
    pub walk_sig: u64,
    /// The view the pass drew ([`MandelbrotParams::view_stamp`]).
    pub view_stamp: u64,
    /// The frame's iteration ask, and the count the shader actually ran to (`max_iter`): below the
    /// ask under a missing or partial reference, above it under the SA-skip rescue. A reading taken
    /// where the two differ judges the shader's cap, not the ask.
    pub ask: u32,
    pub shader_iter: u32,
}

/// Where a timing reading's [`Provenance`] is published (stored BEFORE the reading's milliseconds).
pub type ProvenanceSink = Arc<std::sync::Mutex<Provenance>>;

/// Why a frame RAN an iterate pass ([`MandelbrotParams::ran_out`], W6/U14): the GPU re-iterates when
/// any of these changed since its last pass, and serves the texture otherwise.
pub mod ran_why {
    /// No previous pass to compare with: a new orbit or BLA tree, a resize, the first frame.
    pub const FORCED: u64 = 1;
    pub const KEY: u64 = 2;
    pub const TILE: u64 = 4;
    pub const CHUNK: u64 = 8;
    pub const PROBE: u64 = 16;
    pub const SPLIT: u64 = 32;
    /// Not a reason: the pass iterated NOTHING — a chunked walk's empty tail (`[end, end)`), re-sent
    /// for the climb's probe once a walk ends. It arms no iterate timer (there is no cost to
    /// measure), so no timing will ever answer it, and the timestamps-starved check must not wait.
    pub const EMPTY: u64 = 64;
    /// Not a reason: the pass resumed a walk whose per-pixel state this view no longer holds
    /// (`resumes_without_state`), so it ran on a blank one. A finished walk's empty tail then draws
    /// every pixel as inside: a black picture that nothing re-dispatched (2026-11-29).
    pub const NO_STATE: u64 = 128;
}

/// What the display gate did with a hold the app asked for (`MandelbrotParams::hold_out`, W6): the
/// low byte of `pass_frame << 8 | bits`, 0 when no hold was asked for.
pub mod hold_why {
    /// The display served the snapshot.
    pub const SERVED: u64 = 1;
    /// None to serve (a cold start, or an unverified texture the app would not snapshot): live.
    pub const NO_SNAPSHOT: u64 = 2;
    /// The app's content verdict on the snapshot was not a picture (`hold_verified` false): live.
    pub const UNVERIFIED: u64 = 4;
    /// The snapshot's pixels were not the view the app named for them (`HoldState::stamp_ok`): live.
    pub const STAMP: u64 = 8;
}

/// One armed frame's CONTENT, as read back: how many of its pixels have escaped, tagged with the
/// app's [`MandelbrotParams::content_tag`] for the render that produced it and the iteration
/// cursor that render's pass ended at. The app decides from this whether the texture may be shown
/// or snapshotted (`escaped == 0` is the flat-color frame), and whether a chunked walk's picture
/// has stopped changing between two passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentReading {
    pub tag: u64,
    /// `chunk_range` end of the armed pass (`max_iter` for a single-pass frame).
    pub cursor: u32,
    pub escaped: u32,
    /// Pixel count of the armed frame (resolution × ss²).
    pub px: u32,
    /// The frame's escaped smooth-iter range as f32 bits (`min == u32::MAX` = none), the same
    /// subsampled reading the palette normalization uses — carried for the trace.
    pub esc_min_bits: u32,
    pub esc_max_bits: u32,
    /// The escaped pixels' log₂ iteration histogram from the same readback ([`CTR_ESC_HIST`]);
    /// all zero for a single-pass frame, which never runs `fs_resolve`.
    pub esc_hist: EscHist,
    /// The chunk walk the armed pass belonged to ([`MandelbrotParams::chunk_walk`]) when it counted
    /// its running pixels; 0 = it did not, and `running` means nothing.
    pub walk: u64,
    /// Texels (resolution × ss²) the armed pass left still RUNNING ([`CTR_CHUNK_RUNNING`]).
    pub running: u32,
    /// The dispatch this reading measured (W6).
    pub prov: Provenance,
}

/// Where the live path publishes a [`ContentReading`] — the `GradHistSink` idiom, one lock per
/// readback, `take()`n by the app's drain.
pub type ContentSink = Arc<std::sync::Mutex<Option<ContentReading>>>;
