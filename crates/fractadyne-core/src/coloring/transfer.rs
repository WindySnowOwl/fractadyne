//! The palette map's transfer and equalization: `Transfer`, the quantiles, the CDF and the equalization knots and remap.


/// How a palette map shapes a value before the palette (coloring plan C2): the value's height above
/// the map's floor `lo`, d = max(v − lo, 0), becomes T(d), which the map's rate and Offset then place
/// on the palette. Every T is 0 at 0, so the floor keeps its color whatever the curve. A normalized
/// map (Normalize deep colors, Always fit range) takes its rate from T over the window's span, so
/// the window holds the same number of palette sweeps under every curve and only where the bands
/// fall changes: the roots and the logs widen the bands far from the set and narrow them near it,
/// where the counts crowd; Square does the opposite. Linear keeps v itself (`v·rate + offset`), as
/// the map always has.
///
/// ⚠The GPU numbers are fixed, not the table's order: 0 and 1 (linear, log) are what every frame
/// and video map was drawn with before the others existed (`ColorU.norm_mode`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Transfer {
    #[default]
    Linear,
    Sqrt,
    Cbrt,
    Root4,
    Log,
    LogLog,
    Square,
}

impl Transfer {
    /// Every curve, in the order a list shows them.
    pub const ALL: [Transfer; 7] =
        [Transfer::Linear, Transfer::Sqrt, Transfer::Cbrt, Transfer::Root4, Transfer::Log, Transfer::LogLog, Transfer::Square];
    /// The persisted key.
    pub const fn key(self) -> &'static str {
        match self {
            Transfer::Linear => "linear",
            Transfer::Sqrt => "sqrt",
            Transfer::Cbrt => "cbrt",
            Transfer::Root4 => "root4",
            Transfer::Log => "log",
            Transfer::LogLog => "loglog",
            Transfer::Square => "square",
        }
    }
    /// The curve a key names, if any.
    pub fn parse_key(s: &str) -> Option<Transfer> {
        Transfer::ALL.into_iter().find(|t| t.key() == s)
    }
    /// Its GPU number (`norm_mode`): fixed, see the type.
    pub const fn gpu_id(self) -> u32 {
        match self {
            Transfer::Linear => 0,
            Transfer::Log => 1,
            Transfer::Sqrt => 2,
            Transfer::Cbrt => 3,
            Transfer::Root4 => 4,
            Transfer::LogLog => 5,
            Transfer::Square => 6,
        }
    }
    /// The curve a GPU number stands for.
    pub fn from_gpu_id(id: u32) -> Option<Transfer> {
        Transfer::ALL.into_iter().find(|t| t.gpu_id() == id)
    }
    /// T(d) for a height d ≥ 0 above the floor, as the color pass's `transfer_of` computes it
    /// (Linear: d itself; a map that is linear does not subtract its floor, see the type).
    pub fn apply(self, d: f64) -> f64 {
        let d = d.max(0.0);
        match self {
            Transfer::Linear => d,
            Transfer::Sqrt => d.sqrt(),
            Transfer::Cbrt => d.cbrt(),
            Transfer::Root4 => d.sqrt().sqrt(),
            Transfer::Log => (d + 1.0).ln(),
            Transfer::LogLog => ((d + 1.0).ln() + 1.0).ln(),
            Transfer::Square => d * d,
        }
    }
    /// dT/dd at d ≥ 0, as the color pass's `transfer_slope` (the palette anti-aliasing's footprint
    /// is the map's rate times it). The roots' slopes are taken at d ≥ 1e-6: unbounded at 0.
    pub fn slope(self, d: f64) -> f64 {
        let d = d.max(0.0);
        let r = d.max(1.0e-6);
        match self {
            Transfer::Linear => 1.0,
            Transfer::Sqrt => 0.5 / r.sqrt(),
            Transfer::Cbrt => r.powf(-2.0 / 3.0) / 3.0,
            Transfer::Root4 => 0.25 * r.powf(-0.75),
            Transfer::Log => 1.0 / (d + 1.0),
            Transfer::LogLog => 1.0 / ((d + 1.0) * ((d + 1.0).ln() + 1.0)),
            Transfer::Square => 2.0 * d,
        }
    }
    /// The height d ≥ 0 whose T(d) is `y` ≥ 0: [`Self::apply`]'s inverse, for a fitted window's
    /// coordinate back to its escape value (the equalizing table, C6).
    pub fn inverse(self, y: f64) -> f64 {
        let y = y.max(0.0);
        match self {
            Transfer::Linear => y,
            Transfer::Sqrt => y * y,
            Transfer::Cbrt => y * y * y,
            Transfer::Root4 => (y * y) * (y * y),
            Transfer::Log => y.exp_m1(),
            Transfer::LogLog => y.exp_m1().exp_m1(),
            Transfer::Square => y.sqrt(),
        }
    }
}

/// Intervals of the equalizing remap's table (coloring plan C6): `R(u)` is held at
/// u = j / `EQ_KNOTS`, j = 0..=`EQ_KNOTS`. 256 put the remap within 0.07 of a palette sweep of the
/// exact rank-order map on six views from 1x to 9.3e78x (the prototype, 2026-11-23); 128 left 0.25
/// at a shallow view whose fitted window is linear and most of whose pixels sit near its floor.
pub const EQ_KNOTS: usize = 256;

/// Intervals of the quantile function a view's escape values are held as ([`Quantiles`]).
pub const EQ_QUANTILES: usize = 256;

/// A view's escaped values held as their QUANTILE FUNCTION (coloring plan C6): `q[i]` is the value
/// by which share i / [`EQ_QUANTILES`] of the escaped pixels had escaped, `q[0]` the lowest and the
/// last the highest; never decreasing. Unlike a histogram it needs no base, so two can be blended
/// knot by knot, and a blend moves each share of the picture rather than each value: the live view
/// eases one reading into the next this way.
pub type Quantiles = [f32; EQ_QUANTILES + 1];

/// The [`Quantiles`] of `sorted` (ascending, finite), exactly: knot i at rank i / [`EQ_QUANTILES`]
/// of the way from the first value to the last, interpolated between the two values it falls
/// between. `None` for no values.
pub fn quantiles_of_sorted(sorted: &[f32]) -> Option<Quantiles> {
    let n = sorted.len();
    if n == 0 {
        return None;
    }
    let mut q = [0.0f32; EQ_QUANTILES + 1];
    for (i, k) in q.iter_mut().enumerate() {
        let r = (n - 1) as f64 * i as f64 / EQ_QUANTILES as f64;
        let j = (r.floor() as usize).min(n - 1);
        let f = r - j as f64;
        let hi = sorted[(j + 1).min(n - 1)] as f64;
        *k = (sorted[j] as f64 + (hi - sorted[j] as f64) * f) as f32;
    }
    Some(q)
}

/// The [`Quantiles`] of weighted values (coloring plan C6b): `atoms` are `(value, weight)` pairs
/// (reordered by value here), each standing for `weight` of the picture at its value. Knot i is
/// the value by which share i / [`EQ_QUANTILES`] of the weight lies, each atom's weight centered on
/// its value (the midpoint rule) and linear between atoms; the first knot is `lo` and the last
/// `hi`, the lowest and highest values the atoms summarize. A zoom video reads a frame's
/// distribution this way from its strips' block summaries, a block's values weighted by the area
/// its texels cover in the frame. `None` when the atoms weigh nothing.
pub fn quantiles_of_weighted(atoms: &mut [(f32, f64)], lo: f32, hi: f32) -> Option<Quantiles> {
    atoms.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = atoms.iter().map(|a| a.1).sum();
    if !(total > 0.0) || !(hi >= lo) {
        return None;
    }
    // Each atom's weight centered on it: the share below its middle.
    let mut mid = Vec::with_capacity(atoms.len());
    let mut acc = 0.0;
    for a in atoms.iter() {
        mid.push((acc + a.1 / 2.0) / total);
        acc += a.1;
    }
    let mut q = [0.0f32; EQ_QUANTILES + 1];
    q[0] = lo;
    q[EQ_QUANTILES] = hi;
    let (first, last) = (0, atoms.len() - 1);
    let mut j = 0usize;
    for (i, k) in q.iter_mut().enumerate().take(EQ_QUANTILES).skip(1) {
        let s = i as f64 / EQ_QUANTILES as f64;
        while j < mid.len() && mid[j] < s {
            j += 1;
        }
        let between = |a: f64, b: f64, sa: f64, sb: f64| a + (b - a) * ((s - sa) / (sb - sa).max(1.0e-300)).clamp(0.0, 1.0);
        *k = if j == first {
            between(lo as f64, atoms[first].0 as f64, 0.0, mid[first])
        } else if j > last {
            between(atoms[last].0 as f64, hi as f64, mid[last], 1.0)
        } else {
            between(atoms[j - 1].0 as f64, atoms[j].0 as f64, mid[j - 1], mid[j])
        } as f32;
    }
    // Never decreasing and inside [lo, hi], whatever rounding did.
    let mut floor = lo;
    for k in q.iter_mut() {
        *k = k.clamp(floor, hi);
        floor = *k;
    }
    Some(q)
}

/// Two held distributions combined knot by knot (coloring plan C6b): knot i of the result is
/// `f(a[i], b[i])`, kept never decreasing. With `f` a blend, each share of the picture moves from
/// its value in one to its value in the other, as the live view eases one reading into the next: a
/// tour blends its keyframes' distributions so, and a zoom video its octaves'.
pub fn quantiles_zip(a: &Quantiles, b: &Quantiles, f: impl Fn(f32, f32) -> f32) -> Quantiles {
    let mut q = [0.0f32; EQ_QUANTILES + 1];
    let mut floor = f32::NEG_INFINITY;
    for (i, k) in q.iter_mut().enumerate() {
        *k = f(a[i], b[i]).max(floor);
        floor = *k;
    }
    q
}

/// The share of the escaped pixels at or below `v` under the held distribution `q`: the quantile
/// function inverted, linear between its knots; 0 below the lowest value, 1 from the highest. A run
/// of equal knots (many pixels at one value) counts whole once `v` reaches it.
pub fn cdf_at(q: &Quantiles, v: f64) -> f64 {
    let hi = q.partition_point(|&x| (x as f64) <= v);
    if hi == 0 {
        return 0.0;
    }
    if hi > EQ_QUANTILES {
        return 1.0;
    }
    let (a, b) = (q[hi - 1] as f64, q[hi] as f64);
    ((hi - 1) as f64 + (v - a) / (b - a)) / EQ_QUANTILES as f64
}

/// The equalizing remap of a fitted palette window (coloring plan C6), as its [`EQ_KNOTS`] + 1
/// knots: the fitted map puts value v at u in [0, 1] across the window `[lo, top]` (u = (v − lo) /
/// (top − lo) for `Transfer::Linear`, T(v − lo) / T(top − lo) for a curve); the knot at u is the
/// share of the picture at or below that v, as a share of what lies at or below `top`. So R(0) is 0
/// when the window starts at the lowest value, R(1) = 1, and R climbs fastest where the pixels
/// crowd: a palette laid on R gives each color about the same area of the picture.
/// An empty share at `top` (nothing measured below it) gives the identity, R(u) = u.
pub fn eq_knots(q: &Quantiles, lo: f64, top: f64, t: Transfer) -> [f32; EQ_KNOTS + 1] {
    let mut k = [0.0f32; EQ_KNOTS + 1];
    let span = top - lo;
    let c_top = cdf_at(q, top);
    if !(span > 0.0) || !(c_top > 0.0) {
        for (j, x) in k.iter_mut().enumerate() {
            *x = j as f32 / EQ_KNOTS as f32;
        }
        return k;
    }
    let t_span = t.apply(span);
    let mut last = 0.0f32;
    for (j, x) in k.iter_mut().enumerate() {
        let u = j as f64 / EQ_KNOTS as f64;
        let v = match t {
            Transfer::Linear => lo + u * span,
            t => lo + t.inverse(u * t_span),
        };
        // Never decreasing and inside [0, 1], whatever rounding did.
        last = ((cdf_at(q, v) / c_top) as f32).clamp(last, 1.0);
        *x = last;
    }
    k[EQ_KNOTS] = 1.0;
    k
}

/// R(u) from its knots ([`eq_knots`]): linear between them; outside [0, 1] it goes on at slope 1
/// from its ends, so values past the window keep cycling at the fitted rate, as they always have.
pub fn eq_remap(k: &[f32; EQ_KNOTS + 1], u: f64) -> f64 {
    if u <= 0.0 {
        return k[0] as f64 + u;
    }
    if u >= 1.0 {
        return k[EQ_KNOTS] as f64 + (u - 1.0);
    }
    let x = u * EQ_KNOTS as f64;
    let i = (x.floor() as usize).min(EQ_KNOTS - 1);
    let f = x - i as f64;
    k[i] as f64 + (k[i + 1] as f64 - k[i] as f64) * f
}

/// dR/du ([`eq_remap`]'s slope): the interval's, 1 outside [0, 1].
pub fn eq_slope(k: &[f32; EQ_KNOTS + 1], u: f64) -> f64 {
    if !(0.0..1.0).contains(&u) {
        return 1.0;
    }
    let i = ((u * EQ_KNOTS as f64).floor() as usize).min(EQ_KNOTS - 1);
    (k[i + 1] as f64 - k[i] as f64) * EQ_KNOTS as f64
}

/// The equalized coordinate (coloring plan C6, the color pass's `equalized`): `x` is the fitted
/// map's coordinate before its offset, `sweeps · u`; the result mixes it with the remap,
/// (1 − `share`) · x + `share` · sweeps · R(u). `share` 0 is the fitted map itself, 1 histogram
/// coloring.
pub fn equalized(x: f64, share: f64, sweeps: f64, k: &[f32; EQ_KNOTS + 1]) -> f64 {
    if !(sweeps > 0.0) {
        return x;
    }
    (1.0 - share) * x + share * sweeps * eq_remap(k, x / sweeps)
}
