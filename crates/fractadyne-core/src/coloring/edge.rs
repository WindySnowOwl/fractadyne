//! Edge shading, grid lines, the angle forms and rays, and relief lighting's slope, diffuse and highlight.


/// How edge shading (coloring plan C3) fades out with the distance to the set. A texel `d` output
/// pixels from the set takes the edge color at the weight [`edge_weight`], `strength · (1 − f(x))`
/// with x = min(d / width, 1): all of it at the set, none `width` pixels out. Linear is Chéritat's
/// blend (t = d / (thickness · pixel)); Square root keeps the line thin with a long soft tail;
/// Square widens it; Smooth eases both ends; Hard is Chéritat's thickness test, every texel nearer
/// than `width` fully shaded (a supersampled pixel averages its texels, so even that line is
/// anti-aliased). The GPU numbers are the list's order (`ColorU.edge_curve`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum EdgeCurve {
    #[default]
    Linear,
    Sqrt,
    Square,
    Smooth,
    Hard,
}

impl EdgeCurve {
    /// Every curve, in the order a list shows them.
    pub const ALL: [EdgeCurve; 5] = [EdgeCurve::Linear, EdgeCurve::Sqrt, EdgeCurve::Square, EdgeCurve::Smooth, EdgeCurve::Hard];
    /// The persisted key.
    pub const fn key(self) -> &'static str {
        match self {
            EdgeCurve::Linear => "linear",
            EdgeCurve::Sqrt => "sqrt",
            EdgeCurve::Square => "square",
            EdgeCurve::Smooth => "smooth",
            EdgeCurve::Hard => "hard",
        }
    }
    /// The curve a key names, if any.
    pub fn parse_key(s: &str) -> Option<EdgeCurve> {
        EdgeCurve::ALL.into_iter().find(|c| c.key() == s)
    }
    /// Its GPU number (`ColorU.edge_curve`, the shader's `edge_curve_of`).
    pub const fn gpu_id(self) -> u32 {
        match self {
            EdgeCurve::Linear => 0,
            EdgeCurve::Sqrt => 1,
            EdgeCurve::Square => 2,
            EdgeCurve::Smooth => 3,
            EdgeCurve::Hard => 4,
        }
    }
    pub fn from_gpu_id(id: u32) -> Option<EdgeCurve> {
        EdgeCurve::ALL.into_iter().find(|c| c.gpu_id() == id)
    }
    /// f(x) for x in 0..=1 (clamped into it): 0 at the set, 1 at the shading's width.
    pub fn apply(self, x: f64) -> f64 {
        let x = x.clamp(0.0, 1.0);
        match self {
            EdgeCurve::Linear => x,
            EdgeCurve::Sqrt => x.sqrt(),
            EdgeCurve::Square => x * x,
            EdgeCurve::Smooth => x * x * (3.0 - 2.0 * x),
            EdgeCurve::Hard => {
                if x >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}

/// The narrowest edge shading, in output pixels (the shader divides by the width).
pub const EDGE_WIDTH_MIN: f32 = 0.05;

/// The share of the edge color in a texel `d_px` output pixels from the set (coloring plan C3), as
/// the color pass's `edge_shaded` mixes it: `strength · (1 − curve(min(d_px / width, 1)))`, 0 to 1.
pub fn edge_weight(d_px: f64, width: f64, strength: f64, curve: EdgeCurve) -> f64 {
    let x = (d_px / width.max(EDGE_WIDTH_MIN as f64)).clamp(0.0, 1.0);
    (strength * (1.0 - curve.apply(x))).clamp(0.0, 1.0)
}

// ---- Equipotential lines (coloring plan C10) ----
// Lines along the levels of the smooth count μ, drawn `width` output pixels wide and kept about
// `spacing` output pixels apart wherever they are: a texel's distance from the set d (output pixels)
// gives μ's gradient, |∇μ| = 1 / (d · ln p) (the stored distance, |z|·ln|z| / |dz/dc|, is G / |∇G| for
// the Green's function G, and μ = −log_p G + const), so a texel is d · ln p pixels from the level one
// count away. Each texel draws the lines at the multiples of 1/L, L the power of two that puts them
// `spacing` to twice that apart there, and fades in the next level's extra lines (2L) as the spacing
// widens toward 2 · spacing: the finer set holds the coarser one, so nothing pops as the view zooms,
// and the lines stay visible at every depth (the coloring research's level-of-detail grid: 1.1 to
// 1.5 px lines at eight depths in its prototype). The color pass's `grid_shaded` is this.

/// The narrowest spacing of the equipotential lines, in output pixels.
pub const GRID_SPACING_MIN: f32 = 1.0;
/// The smallest tap a line's coverage is filtered over, in output pixels (the shader divides by it).
pub const GRID_TAP_MIN: f64 = 1.0e-3;
/// The lines fade in from `GRID_SET_FADE.0` to `GRID_SET_FADE.1` output pixels from the set: nearer,
/// μ's levels crowd into the filaments' dust.
pub const GRID_SET_FADE: (f64, f64) = (0.5, 2.0);
/// The lines fade out as μ's own f32 step, in output pixels, grows from `GRID_PRECISION_FADE.0` to
/// `GRID_PRECISION_FADE.1`: the count is stored as an f32 (`iter + 1 − ν`), whose step is about
/// |μ| · 2^-23, so far from the set at a high count (a million iterations: 1/16 of one) a line's
/// position moves in steps of whole pixels, and it would be drawn as a staircase of blocks.
pub const GRID_PRECISION_FADE: (f64, f64) = (0.25, 1.0);

/// WGSL's `smoothstep`.
fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much of a tap `tap` output pixels across, centered `dist` output pixels from a line's
/// center, the line `width` pixels wide covers: the exact box-filtered line, so over any one line the
/// coverage adds up to its width whatever the tap (a supersampled pixel's texels, a progressive
/// sample's share), and the line keeps its width at every anti-aliasing level.
pub fn grid_cover(dist: f64, width: f64, tap: f64) -> f64 {
    let r = tap.max(GRID_TAP_MIN);
    let lo = (dist - 0.5 * r).max(-0.5 * width);
    let hi = (dist + 0.5 * r).min(0.5 * width);
    ((hi - lo) / r).clamp(0.0, 1.0)
}

/// The line color's share in a texel (coloring plan C10), as the color pass's `grid_shaded` mixes it:
/// `mu` its smooth count, `d_px` its distance from the set and `tap` its size, in output pixels;
/// `ln_p` the log of the formula's escape degree; the lines `spacing` and `width` output pixels, at
/// `strength`. 0 to 1.
pub fn grid_weight(mu: f64, d_px: f64, ln_p: f64, spacing: f64, width: f64, strength: f64, tap: f64) -> f64 {
    if ln_p <= 0.0 {
        return 0.0;
    }
    // Output pixels per count.
    let s = d_px * ln_p;
    let lev = (s / spacing.max(GRID_SPACING_MIN as f64)).max(1.0e-30).log2();
    let l0 = lev.floor().clamp(-60.0, 60.0);
    let fr = (lev - l0).clamp(0.0, 1.0);
    let lines = l0.exp2();
    let cover = |n: f64| {
        let f = ((n * mu + 0.5).rem_euclid(1.0) - 0.5).abs() / n;
        grid_cover(f * s, width, tap)
    };
    let c = cover(lines).max(smoothstep(0.0, 1.0, fr) * cover(2.0 * lines));
    let near = smoothstep(GRID_SET_FADE.0, GRID_SET_FADE.1, d_px);
    let q = mu.abs() * (-23.0f64).exp2() * s;
    let precise = 1.0 - smoothstep(GRID_PRECISION_FADE.0, GRID_PRECISION_FADE.1, q);
    (strength * c * near * precise).clamp(0.0, 1.0)
}

// ---- The escaping orbit's angle (coloring plan D1) ----
//
// Three colorings by the argument of z_N, the orbit's first iterate past the escape radius, over any
// method: Angle phase turns the palette along each band of the escape count (the palette position
// plus `phase` times the angle in turns), Binary decomposition darkens the half of each cell whose
// z_N is below the real axis, and the Rays are lines of constant external angle among the
// equipotential lines.
//
// How fast the angle turns on screen needs no lane of its own. The distance estimate is
// d = |z| ln|z| / |dz/dc|, and |grad arg z| = |dz/dc| / |z|, so |grad arg z| = ln|z_N| / d exactly.
// ln|z_N| comes from the count's fraction: the count is N + 1 - nu with nu = log_p(log2|z_N|), and
// the escape radius R puts nu within one of its floor log_p(log2 R) (`AngleForm::nu_floor`), so the
// fraction gives nu whatever whole number N, and the frame's count base, add.
//
// The rays. Far out z_N is the Böttcher coordinate's p^N-th power, so the angle in band N is
// a_N = p^N theta mod 1 of the external angle theta, and the rays theta = j/M are the lines
// a_N = i/K, K = M / p^N: p times fewer a turn in each band further in, where the angle turns p
// times faster, so each ray goes on from its own line in the band before. The levels are the powers
// of a base b of which p is a power (2 for degrees 2, 4 and 8, else p itself), so that a level's K
// is another level's in every band. A texel takes the K that puts its lines `spacing` to b times
// that apart and fades the next level in, as the equipotential lines do; K below 1 cannot be drawn
// without theta's higher digits, so those texels take the lines a_N = 0, faded by how many times too
// dense they are.

/// The most palette cycles a turn of the angle takes (Angle phase), either way round.
pub const ANGLE_PHASE_MAX: f32 = 4.0;
/// How much Binary decomposition darkens its half until it is set.
pub const BINARY_STRENGTH_DEFAULT: f32 = 0.5;

/// How much the period's shading darkens its colors inside by default (coloring plan D3): fully,
/// the prototype's look the user chose (2026-12-06).
pub const PERIOD_STRENGTH_DEFAULT: f32 = 1.0;
/// The angle lane's f32 step, in turns: where a step is a pixel or more the rays, which the angle
/// places, fade as the equipotential lines do for the count's ([`GRID_PRECISION_FADE`]).
pub const ANGLE_STEP: f64 = 1.0 / 8388608.0;
/// The most rays a turn (2^24): past it a whole number of lines is no longer an f32. The precision
/// fade has taken them out before that.
pub const RAYS_MAX: f64 = 16777216.0;

/// The angle of z_N in turns, 0 to 1 counterclockwise from the positive real axis, from the angle
/// lane (`atan2 / 2 pi + 0.5`); `None` where the lane is exactly 0, as in every texel of a frame that
/// carries no angle (the one real angle it stands for is the negative real axis approached from
/// below, to the last bit).
pub fn angle_turn(lane: f64) -> Option<f64> {
    (lane != 0.0).then(|| (lane + 0.5).rem_euclid(1.0))
}

/// What the angle colorings need of a formula ([`AngleForm::of`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AngleForm {
    /// The log of its escape degree p, 0 where it has no distance estimate (no slope, no rays, and
    /// the binary half not filtered).
    pub ln_p: f64,
    /// The floor of nu = log_p(log2|z_N|) at its escape radius: nu is from here to one above.
    pub nu_floor: f64,
    /// The base of the rays' levels: 2 where p is a power of 2, else p (0 without a degree).
    pub ray_base: f64,
}

impl AngleForm {
    /// No degree: no distance estimate to take the angle's slope from.
    pub const NONE: AngleForm = AngleForm { ln_p: 0.0, nu_floor: 0.0, ray_base: 0.0 };

    /// Degree `power`, iterated to the escape radius `bailout`.
    pub fn new(power: u32, bailout: f64) -> Self {
        let ln_p = (power as f64).ln();
        let ray_base = if power.is_power_of_two() { 2.0 } else { power as f64 };
        AngleForm { ln_p, nu_floor: bailout.log2().ln() / ln_p, ray_base }
    }

    /// `formula`'s.
    pub fn of(formula: u32) -> Self {
        if crate::formula::caps(formula).distance_estimate {
            Self::new(crate::formula::power(formula), crate::formula::bailout(formula))
        } else {
            Self::NONE
        }
    }

    /// nu from the smooth count `mu`, known to any whole number (so stored less the frame's count
    /// base, too).
    pub fn nu(&self, mu: f64) -> f64 {
        self.nu_floor + ((-mu).rem_euclid(1.0) - self.nu_floor).rem_euclid(1.0)
    }

    /// How fast the angle turns at a texel `d_px` output pixels from the set, in turns an output
    /// pixel: ln|z_N| / (2 pi d). 0 without a degree.
    pub fn slope(&self, mu: f64, d_px: f64) -> f64 {
        if self.ln_p <= 0.0 {
            return 0.0;
        }
        std::f64::consts::LN_2 * (self.nu(mu) * self.ln_p).exp() / (std::f64::consts::TAU * d_px)
    }
}

/// How much of a tap that spans `w` turns, centered at `turn`, has z_N below the real axis (the
/// angle between a half and a whole turn): the box-filtered half, so a cell narrower than a pixel
/// comes out half covered rather than as noise.
pub fn binary_below(turn: f64, w: f64) -> f64 {
    if w < 0.25 {
        // How far inside the half the center is, negative outside it. Not the difference of
        // integrals below, which loses the edge of a cell thousands of pixels wide to rounding.
        let inside = 0.25 - ((turn - 0.25).rem_euclid(1.0) - 0.5).abs();
        return (0.5 + inside / w.max(1.0e-12)).clamp(0.0, 1.0);
    }
    let sum = |x: f64| 0.5 * x.floor() + (x.rem_euclid(1.0) - 0.5).max(0.0);
    ((sum(turn + 0.5 * w) - sum(turn - 0.5 * w)) / w).clamp(0.0, 1.0)
}

/// How many rays a turn level `k` draws: `base`^k, 1 for a level below 0, and for a level past
/// [`RAYS_MAX`] the last one under it. Multiplied out, not `exp`: a GPU's is a few rays off at the
/// fine levels, and a level must be a whole power for its rays to go on across the bands.
pub fn ray_lines(base: f64, k: f64) -> f64 {
    let mut n = 1.0;
    let mut i = 0.0;
    while i < k && n * base <= RAYS_MAX {
        n *= base;
        i += 1.0;
    }
    n
}

/// The line color's share in a texel under the rays, as the color pass's `grid_shaded` mixes it:
/// [`grid_weight`]'s terms, with `turn` the texel's angle. 0 to 1.
#[allow(clippy::too_many_arguments)] // a texel's three lanes and the lines' four settings
pub fn ray_weight(turn: f64, mu: f64, d_px: f64, form: &AngleForm, spacing: f64, width: f64, strength: f64, tap: f64) -> f64 {
    let slope = form.slope(mu, d_px);
    if slope <= 0.0 {
        return 0.0;
    }
    // K lines a turn are 1 / (K slope) pixels apart.
    let lev = -(slope * spacing.max(GRID_SPACING_MIN as f64)).ln() / form.ray_base.ln();
    let k0 = lev.floor();
    let fr = lev - k0;
    let cover = |k: f64| {
        let lines = ray_lines(form.ray_base, k);
        let f = ((lines * turn + 0.5).rem_euclid(1.0) - 0.5).abs() / lines;
        grid_cover(f / slope, width, tap) * form.ray_base.powf(k.min(0.0))
    };
    let c = cover(k0).max(smoothstep(0.0, 1.0, fr) * cover(k0 + 1.0));
    let near = smoothstep(GRID_SET_FADE.0, GRID_SET_FADE.1, d_px);
    // The count's step decides the level (through nu), the angle's where the line is.
    let count = 1.0 - smoothstep(GRID_PRECISION_FADE.0, GRID_PRECISION_FADE.1, mu.abs() * (-23.0f64).exp2() * d_px * form.ln_p);
    let angle = 1.0 - smoothstep(GRID_PRECISION_FADE.0, GRID_PRECISION_FADE.1, ANGLE_STEP / slope);
    (strength * c * near * count * angle).clamp(0.0, 1.0)
}

// ---- Relief lighting: the slope from the distance and the highlight (coloring plan C5) ----
//
// The relief light shades the surface whose horizontal direction of steepest ascent is the stored
// slope normal `n` (a unit 2-vector, the direction of z / (dz/dc)). With a slope `k` (rise over
// run) the surface normal is (k·n, 1), and the light, `light_angle` round and `h` up (the Relief
// setting: h = tan of the light's elevation), is (l, h). The diffuse shade is their dot product,
// scaled so a face turned to the light is 1: (k·(n·l) + h) / (k + h). At k = 1 that is the classic
// relief, (n·l + h) / (1 + h), exactly. From the distance, the slope is `steep_px / d` with d the
// distance from the set in output pixels: 45 degrees `steep_px` pixels from the set, steeper nearer
// and flat far away, so the shading gathers at the set's edges, the background stays evenly lit, and
// it looks the same at every depth. The highlight is Blinn-Phong on that surface, viewed from
// straight above: (N·H)^shininess, H halfway between the light and the eye. It sits where the
// surface tilts halfway toward the light, (90 degrees - the light's elevation) / 2, which a surface
// of one slope at 45 degrees never does at the default light; so the highlight goes with the slope
// from the distance.

/// The steepest slope the relief takes from the distance (a texel a millionth of `steep_px` from the
/// set): enough that the shade is the light's horizontal part alone.
pub const RELIEF_SLOPE_MAX: f64 = 1.0e6;

/// The relief's slope (rise over run) at `d_px` output pixels from the set: `steep_px / d_px`, or 1
/// everywhere (the classic relief) when `steep_px` is 0 or less. 0 where the distance is unknown
/// (`d_px` not finite: a flat, evenly lit surface).
pub fn relief_slope(d_px: f64, steep_px: f64) -> f64 {
    if steep_px <= 0.0 {
        return 1.0;
    }
    if !d_px.is_finite() {
        return 0.0;
    }
    (steep_px / d_px.max(1.0e-30)).clamp(0.0, RELIEF_SLOPE_MAX)
}

/// The diffuse shade, 0 to 1, of a slope `k` whose direction is at cosine `dn` to the light's, the
/// light `h` up (`light_height`): (k·dn + h) / (k + h), 1 on a face turned to the light.
pub fn relief_diffuse(dn: f64, k: f64, h: f64) -> f64 {
    ((k * dn + h) / (k + h)).clamp(0.0, 1.0)
}

/// The highlight, 0 to 1: Blinn-Phong (N·H)^shininess on the surface of slope `k` along the unit
/// direction `n`, the light at `light_angle` radians and `h` up, the eye straight above.
pub fn relief_highlight(n: [f64; 2], k: f64, light_angle: f64, h: f64, shininess: f64) -> f64 {
    let norm = |v: [f64; 3]| {
        let m = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / m, v[1] / m, v[2] / m]
    };
    let l = norm([light_angle.cos(), light_angle.sin(), h]);
    let half = norm([l[0], l[1], l[2] + 1.0]);
    let nn = norm([n[0] * k, n[1] * k, 1.0]);
    let c = (nn[0] * half[0] + nn[1] * half[1] + nn[2] * half[2]).max(0.0);
    c.powf(shininess)
}

/// Where the highlight peaks, in output pixels from the set, on a slope facing the light: the
/// distance at which the slope from the distance tilts halfway toward the light, `steep_px` /
/// tan((90 degrees - elevation) / 2), the elevation atan(`h`).
pub fn relief_highlight_at(steep_px: f64, h: f64) -> f64 {
    let tilt = 0.5 * (std::f64::consts::FRAC_PI_2 - h.atan());
    steep_px / tilt.tan()
}
