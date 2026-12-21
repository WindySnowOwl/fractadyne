//! The orbit-shape method: `ShapeKind`, the shape window and ramps, `ShapeSum` and `shape_term`.


/// What the orbit-shape method colors by (coloring plan F3; the prototype's definitions and
/// checks, `local/research_notes/Fractal coloring methods/prototype/orbitshape/`). With the step
/// `d_n = z_n − z_{n−1}` and the turn `θ_n = arg(d_n · conj d_{n−1})`, each a mean over the orbit
/// (Path length the weighted sum itself, [`ShapeKind::totals`]):
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum ShapeKind {
    /// `|θ| / π`: how sharply the orbit turns, 0 straight on, 1 straight back (the curvature
    /// average).
    #[default]
    Spike,
    /// `sin θ`: which way and how fast it turns, counterclockwise positive; 0 straight on and
    /// straight back alike (the plain signed angle drew seams where an orbit doubles back).
    Swirl,
    /// `½ Im(conj z_{n−1} · z_n)`: the signed area the orbit encloses about 0, a step.
    Area,
    /// `½ |Im(conj z_{n−1} · z_n)|`: the area it sweeps about 0 either way, a step.
    Swept,
    /// `|z_n|`: how far from 0 the orbit stays, on average (the mean |z| Jux colors by; asked for in
    /// the Fractal Forums thread on Julia outlines, 0.4.0-beta.2). Weighed as the areas are, so a
    /// settled orbit stops counting and the mean does not hang on the iteration limit.
    Modulus,
    /// `|d_n|`: how far the orbit moves a step, on average (coloring plan §15, the user's "total
    /// length of the orbits"). Weighed as the swept area is.
    Step,
    /// `Σ |d_n|`, NOT divided: the length of the whole path while it counts ([`Self::totals`]), its
    /// terms weighed as Mean step's. Colored by its log (`shape_value`).
    Path,
}

impl ShapeKind {
    pub const ALL: [ShapeKind; 7] = [
        ShapeKind::Spike,
        ShapeKind::Swirl,
        ShapeKind::Area,
        ShapeKind::Swept,
        ShapeKind::Modulus,
        ShapeKind::Step,
        ShapeKind::Path,
    ];
    /// The persisted key (session, view files, farm, `--orbit-shape`).
    pub const fn key(self) -> &'static str {
        match self {
            ShapeKind::Spike => "spike",
            ShapeKind::Swirl => "swirl",
            ShapeKind::Area => "area",
            ShapeKind::Swept => "swept",
            ShapeKind::Modulus => "modulus",
            ShapeKind::Step => "step",
            ShapeKind::Path => "path",
        }
    }
    /// Its statistic is the weighted sum itself, not the mean ([`ShapeSum::stat`]): Path length.
    pub const fn totals(self) -> bool {
        matches!(self, ShapeKind::Path)
    }
    pub fn parse_key(s: &str) -> Option<ShapeKind> {
        ShapeKind::ALL.into_iter().find(|k| k.key() == s)
    }
    /// Its GPU number (`IterUniforms::shape_kind`) in this build. Never store it.
    pub const fn gpu_id(self) -> u32 {
        self as u32
    }
    /// It reads the turn (spike, swirl): its terms start at the second step and weigh by both
    /// steps' lengths ([`shape_step_ramp`]). Else the area's or the modulus's: from the first step,
    /// by its one.
    pub const fn turning(self) -> bool {
        matches!(self, ShapeKind::Spike | ShapeKind::Swirl)
    }
    /// Its values have a sign (the way round: swirl, area); the mirror image `conj c` negates them.
    pub const fn signed(self) -> bool {
        matches!(self, ShapeKind::Swirl | ShapeKind::Area)
    }
}

/// The weight an orbit-shape term takes from each of its points: 1 while `|z| ≤ 2`, a smoothstep down
/// to 0 at `|z| = 4` (`mag2` = `|z|²`). An escaping orbit's terms so fade out continuously in `c`:
/// no band seams, and no blend at the escape's fraction as the stripe takes.
pub fn shape_window(mag2: f64) -> f64 {
    if mag2 <= 4.0 {
        return 1.0;
    }
    if mag2 >= 16.0 {
        return 0.0;
    }
    let t = (4.0 - mag2.sqrt()) * 0.5;
    t * t * (3.0 - 2.0 * t)
}

/// The weight a term takes from a step, by its length against where it lands (`rel2` =
/// `|d|² / |z|²`): 0 for a step under 1e-5 of `|z|`, 1 over 1e-4 (a smoothstep in `log10 rel2`). An
/// orbit settling on a cycle so stops counting: its turns become rounding noise (in the shader's
/// f32 a step is only good to ~1e-7 of `|z|`), and every further area term, about 0 at weight 1,
/// would dilute the mean, which then hung on the iteration limit. (The prototype, in f64, ramped
/// the turns by absolute length and stopped the orbit at a fixed point instead.)
pub fn shape_step_ramp(rel2: f64) -> f64 {
    if rel2 >= 1.0e-8 {
        return 1.0;
    }
    if rel2 <= 1.0e-10 {
        return 0.0;
    }
    let t = (rel2.log10() + 10.0) * 0.5;
    t * t * (3.0 - 2.0 * t)
}

/// `|d|² / |z|²` for a step `d` landing at `z`, as [`shape_step_ramp`] takes it (a step landing on
/// 0 counts as long).
pub fn shape_rel2(d: [f64; 2], z: [f64; 2]) -> f64 {
    (d[0] * d[0] + d[1] * d[1]) / (z[0] * z[0] + z[1] * z[1]).max(1.0e-30)
}

/// One orbit's running orbit-shape sums, as the shader's `aux_step` keeps them (the CPU twin: the
/// definitions' tests, the BLA nodes' lanes, the self-test's judge). [`Self::step`] folds each
/// point from the first after `z0`; [`Self::mean`] is the statistic.
#[derive(Clone, Copy, Debug)]
pub struct ShapeSum {
    pub kind: ShapeKind,
    /// The weighted sum of the terms, and the sum of their weights.
    pub sum: f64,
    pub weight: f64,
    prev: [f64; 2],
    prev_d: [f64; 2],
    /// [`shape_rel2`] of `d_{n−1}`, negative before the first step (no turn yet).
    prev_rel2: f64,
    /// The window at `z_{n−1}` and at `z_{n−2}`.
    w_prev: f64,
    w_prev2: f64,
    /// What each step keeps of the sums before it: 1 for the whole orbit, `1 − 1/length` with a
    /// tail window ([`Self::with_tail`]).
    keep: f64,
}

impl ShapeSum {
    /// Before the orbit's first step, from `z0`.
    pub fn new(kind: ShapeKind, z0: [f64; 2]) -> ShapeSum {
        ShapeSum {
            kind,
            sum: 0.0,
            weight: 0.0,
            prev: z0,
            prev_d: [0.0, 0.0],
            prev_rel2: -1.0,
            w_prev: shape_window(z0[0] * z0[0] + z0[1] * z0[1]),
            w_prev2: 1.0,
            keep: 1.0,
        }
    }

    /// Over a tail window of `len` iterations (the shader's with `aux_on`'s tail bit): each step
    /// keeps `1 − 1/len` of both sums before it, so the last `len` or so weigh most. 0: the whole
    /// orbit.
    pub fn with_tail(mut self, len: u32) -> ShapeSum {
        self.keep = if len == 0 {
            1.0
        } else {
            1.0 - 1.0 / f64::from(len.clamp(1, 1 << 20))
        };
        self
    }

    /// Fold the orbit's next point `z`.
    pub fn step(&mut self, z: [f64; 2]) {
        let (term, w) = shape_term(
            self.kind,
            self.prev,
            z,
            self.prev_d,
            self.prev_rel2,
            self.w_prev,
            self.w_prev2,
        );
        self.sum = self.sum * self.keep + w * term;
        self.weight = self.weight * self.keep + w;
        let d = [z[0] - self.prev[0], z[1] - self.prev[1]];
        self.w_prev2 = self.w_prev;
        self.w_prev = shape_window(z[0] * z[0] + z[1] * z[1]);
        self.prev = z;
        self.prev_d = d;
        self.prev_rel2 = shape_rel2(d, z);
    }

    /// The mean of the terms by their weights, or 0 when nothing has weighed (an orbit that left
    /// `|z| < 4` at once).
    pub fn mean(&self) -> f64 {
        if self.weight > 0.0 {
            self.sum / self.weight
        } else {
            0.0
        }
    }

    /// The statistic the kind colors by: the weighted sum for a kind that [`ShapeKind::totals`]
    /// (Path length), else [`Self::mean`]. The shader's lane holds it mapped (`shape_value`).
    pub fn stat(&self) -> f64 {
        if self.kind.totals() {
            self.sum
        } else {
            self.mean()
        }
    }
}

/// The term the step `p → z` adds to a `kind` sum, and its weight: `pd` the step before (`pd_rel2`
/// its [`shape_rel2`], negative for none), `w_p` and `w_pp` the windows at `p` and at the point
/// before it. The shader's `shape_term` is this in f32.
pub fn shape_term(
    kind: ShapeKind,
    p: [f64; 2],
    z: [f64; 2],
    pd: [f64; 2],
    pd_rel2: f64,
    w_p: f64,
    w_pp: f64,
) -> (f64, f64) {
    let wz = shape_window(z[0] * z[0] + z[1] * z[1]);
    let d = [z[0] - p[0], z[1] - p[1]];
    let ramp = shape_step_ramp(shape_rel2(d, z));
    if kind.turning() {
        if pd_rel2 < 0.0 {
            return (0.0, 0.0);
        }
        // d · conj(pd): the same argument as d / pd.
        let xr = d[0] * pd[0] + d[1] * pd[1];
        let xi = d[1] * pd[0] - d[0] * pd[1];
        let th = xi.atan2(xr);
        let w = w_pp * w_p * wz * ramp * shape_step_ramp(pd_rel2);
        let term = if kind == ShapeKind::Spike {
            th.abs() / std::f64::consts::PI
        } else {
            th.sin()
        };
        (term, w)
    } else if kind == ShapeKind::Modulus {
        // |z| where the step lands, weighed by that point alone.
        ((z[0] * z[0] + z[1] * z[1]).sqrt(), wz * ramp)
    } else if matches!(kind, ShapeKind::Step | ShapeKind::Path) {
        // The step's length, weighed by both its ends as the areas are.
        ((d[0] * d[0] + d[1] * d[1]).sqrt(), w_p * wz * ramp)
    } else {
        // Im(conj p · z): twice the signed triangle (0, p, z).
        let a = p[0] * z[1] - p[1] * z[0];
        let term = if kind == ShapeKind::Area {
            0.5 * a
        } else {
            0.5 * a.abs()
        };
        (term, w_p * wz * ramp)
    }
}
