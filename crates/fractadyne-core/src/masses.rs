//! Masses: points that pull, push or swirl the orbits like gravity (design/masses.md, 0.4.0-beta.2).
//!
//! A mass sits at p in the orbit's plane with a strength g = pull + i·swirl and a softness s. Each
//! step of the orbit adds every mass's pull to the fractal's own step:
//!
//! ```text
//! z ← f(z, c) + Σ F(z),    F(z) = g (p − z) / D^k,    D = |p − z|² + s²
//! ```
//!
//! with k = 1 under the plane's own gravity (1/r, [`Falloff::Plane`]) and k = 3/2 under space's
//! (1/r², [`Falloff::Space`]). This module holds the settings, the pull in `f64` (the CPU twin) and
//! in arbitrary precision (the deep reference orbit), and the pull's change between a reference
//! orbit's Z and a pixel's Z + δ in a form with no cancellation (the perturbation step, design §2
//! point 3).
//!
//! ⛔**Every bit counts at depth** (design §10 item 3): past about 1e16x the picture depends on the
//! exact `f64` value of every setting here, so they are kept as `f64` and converted to arbitrary
//! precision exactly ([`BigFloat::from_f64`] at 53 bits or more), never through a decimal.

use crate::bignum::RM;
use astro_float::BigFloat;

pub mod motion;

/// The most masses a picture takes (the user, 2026-12-08: four, "for now").
pub const MASSES_MAX: usize = 4;
/// The pull's and the swirl's slider reach, either way (design §10 item 6: 0.2 already warps the
/// whole set). Typed values may go further.
pub const PULL_MAX: f64 = 0.2;
pub const SWIRL_MAX: f64 = 0.2;
/// The softness's slider range; [`SOFT_MIN`] is also its floor (design §10 item 6 and §7 risk 2:
/// the step's slope near a mass grows as 1/s² under 1/r and 1/s³ under 1/r²).
pub const SOFT_MIN: f64 = 0.01;
pub const SOFT_MAX: f64 = 0.2;
/// The most momentum an orbit keeps of its last pull (below 1: an orbit's velocity stays bounded).
pub const MOMENTUM_MAX: f64 = 0.95;

/// One mass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mass {
    /// Where it sits, in the plane the orbit moves in.
    pub x: f64,
    pub y: f64,
    /// g's real part: positive pulls the orbit toward the mass, negative pushes it away.
    pub pull: f64,
    /// g's imaginary part: the pull turned sideways, round the mass.
    pub swirl: f64,
    /// s: the distance at which the pull is strongest; it keeps the pull finite at the mass.
    pub soft: f64,
}

impl Mass {
    /// A new mass (design §10 item 6): pulling 0.05 with softness 0.05, at the set's top.
    pub const NEW: Mass = Mass { x: 0.0, y: 0.8, pull: 0.05, swirl: 0.0, soft: 0.05 };

    /// Held to what the arithmetic takes: `None` for a position that is not finite; a strength that
    /// is not finite is 0, and the softness at least [`SOFT_MIN`] (a NaN softness is the floor).
    pub fn held(self) -> Option<Mass> {
        if !(self.x.is_finite() && self.y.is_finite()) {
            return None;
        }
        let finite_or_0 = |v: f64| if v.is_finite() { v } else { 0.0 };
        let soft = if self.soft.is_finite() { self.soft.max(SOFT_MIN) } else { SOFT_MIN };
        Some(Mass { pull: finite_or_0(self.pull), swirl: finite_or_0(self.swirl), soft, ..self })
    }

    /// Whether it moves no orbit (no pull and no swirl).
    pub fn is_still(&self) -> bool {
        self.pull == 0.0 && self.swirl == 0.0
    }
}

/// How a mass's pull falls off with distance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Falloff {
    /// The plane's own gravity, 1/r: F = g (p − z) / D.
    #[default]
    Plane,
    /// Space's, 1/r²: F = g (p − z) / D^(3/2). Sharper close in, shorter reaching.
    Space,
}

impl Falloff {
    /// The power of r it falls off as (the command line's `--mass-falloff 1|2`).
    pub fn power(self) -> u8 {
        match self {
            Falloff::Plane => 1,
            Falloff::Space => 2,
        }
    }

    pub fn from_power(p: u8) -> Option<Falloff> {
        match p {
            1 => Some(Falloff::Plane),
            2 => Some(Falloff::Space),
            _ => None,
        }
    }
}

/// An orbit's points and each step's corners ([`Masses::orbit_path`]).
pub type OrbitPath = (Vec<(f64, f64)>, Vec<Vec<(f64, f64)>>);

/// A picture's masses: up to [`MASSES_MAX`], how their pull falls off, the momentum an orbit keeps
/// (design §1; momentum's step is step 8's), and their motion in each other's fields (§9, step 9);
/// and the mirrors and lenses ([`crate::optics::Optics`], design/optics.md), which travel with the
/// masses (the user, 2026-12-14: one list, the masses bending a hop before the elements turn it):
/// every path that carries the masses carries them, and a frame with either takes the masses'
/// pipelines and paths.
///
/// With a motion the list is where the masses START: a picture iterates with them where the motion
/// has them at its time ([`Masses::moved`]), and only those (no motion of their own) ever reach a
/// renderer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Masses {
    list: Vec<Mass>,
    pub falloff: Falloff,
    momentum: f64,
    motion: motion::Motion,
    optics: crate::optics::Optics,
}

impl Masses {
    /// Each mass held ([`Mass::held`]; one whose position is not finite is left out), the first
    /// [`MASSES_MAX`] kept; the momentum held to 0..=[`MOMENTUM_MAX`] (not a number: 0). No motion:
    /// [`Masses::with_motion`] gives them one.
    pub fn new(list: impl IntoIterator<Item = Mass>, falloff: Falloff, momentum: f64) -> Masses {
        let list = list
            .into_iter()
            .filter_map(Mass::held)
            .take(MASSES_MAX)
            .collect();
        let momentum = if momentum.is_finite() {
            momentum.clamp(0.0, MOMENTUM_MAX)
        } else {
            0.0
        };
        Masses {
            list,
            falloff,
            momentum,
            motion: motion::Motion::default(),
            optics: crate::optics::Optics::default(),
        }
    }

    /// The same masses with `optics`, the mirrors and lenses.
    pub fn with_optics(mut self, optics: crate::optics::Optics) -> Masses {
        self.optics = optics;
        self
    }

    /// The mirrors and lenses.
    pub fn optics(&self) -> &crate::optics::Optics {
        &self.optics
    }

    /// The same masses with `motion` (held, [`motion::Motion::held`]; its bodies by their places in
    /// the list).
    pub fn with_motion(mut self, motion: motion::Motion) -> Masses {
        self.motion = motion.held();
        self
    }

    pub fn list(&self) -> &[Mass] {
        &self.list
    }

    pub fn momentum(&self) -> f64 {
        self.momentum
    }

    /// Their motion: each mass's start velocity and pin, and the time.
    pub fn motion(&self) -> &motion::Motion {
        &self.motion
    }

    /// Whether the motion says anything ([`motion::Motion::is_set`]): a time, a velocity or a pin.
    pub fn moving(&self) -> bool {
        self.motion.is_set(self.list.len())
    }

    /// The masses standing where the list has them, without the motion.
    pub fn at_rest(&self) -> Masses {
        Masses {
            motion: motion::Motion::default(),
            ..self.clone()
        }
    }

    /// The masses where the motion has them at its time, without the motion ([`motion::Track`]): what
    /// a picture iterates with. At time 0, where they start.
    pub fn moved(&self) -> Masses {
        if self.motion.t == 0.0 {
            self.at_rest()
        } else {
            motion::Track::new(self).masses_at(self.motion.t)
        }
    }

    /// Whether any mass moves an orbit, or any mirror or lens turns one. Without either the step is
    /// the fractal's own, bit for bit: the renderers leave the terms out rather than add zeros.
    pub fn active(&self) -> bool {
        self.pulls() || self.optics.active()
    }

    /// Whether any MASS moves an orbit (the mirrors and lenses aside).
    pub fn pulls(&self) -> bool {
        self.list.iter().any(|m| !m.is_still())
    }

    /// A key for the picture's caches: every setting's exact bits (FNV-1a over them), and 0 when no
    /// mass moves an orbit and no element turns one ([`Masses::active`]), the key of no masses at all.
    /// Two settings a bit apart are two keys (design §10 item 3: at depth a bit changes the picture).
    /// A motion that says anything is in it too (a renderer only ever sees masses [`Masses::moved`],
    /// which have none), and the elements' key while one is active; masses without one keep the key
    /// they had before the elements came (the self-test pins one).
    pub fn key(&self) -> u64 {
        if !self.active() {
            return 0;
        }
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |v: u64| {
            for b in v.to_le_bytes() {
                h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
        };
        eat(u64::from(self.falloff.power()));
        eat(self.momentum.to_bits());
        eat(self.list.len() as u64);
        for m in &self.list {
            for v in [m.x, m.y, m.pull, m.swirl, m.soft] {
                eat(v.to_bits());
            }
        }
        if self.moving() {
            eat(self.motion.t.to_bits());
            for b in &self.motion.bodies[..self.list.len()] {
                eat(b.vx.to_bits());
                eat(b.vy.to_bits());
                eat(u64::from(b.pinned));
            }
        }
        if self.optics.active() {
            eat(self.optics.key());
        }
        h.max(1)
    }

    /// Σ F(z) in `f64` (the CPU twin).
    pub fn force(&self, zx: f64, zy: f64) -> (f64, f64) {
        let (mut fx, mut fy) = (0.0, 0.0);
        for m in &self.list {
            let (ax, ay) = (m.x - zx, m.y - zy);
            let d = ax * ax + ay * ay + m.soft * m.soft;
            let w = match self.falloff {
                Falloff::Plane => 1.0 / d,
                Falloff::Space => 1.0 / (d * d.sqrt()),
            };
            fx += (m.pull * ax - m.swirl * ay) * w;
            fy += (m.pull * ay + m.swirl * ax) * w;
        }
        (fx, fy)
    }

    /// A point's orbit with the masses, in `f64`, for the orbit overlay: `z₀, z₁, …` as
    /// [`crate::orbit_points`] gives them without masses (its `formula`, `max_points` and `bailout2`),
    /// each step the fractal's own and then the masses' (with momentum, the velocity they build up,
    /// design §17), and then the mirrors and lenses' turn of that hop. Masses that move no orbit and
    /// no element give the plain orbit, bit for bit. The masses as they stand: a motion's are
    /// [`Masses::moved`] first.
    pub fn orbit_points(
        &self,
        z0: (f64, f64),
        c: (f64, f64),
        formula: u32,
        max_points: usize,
        bailout2: f64,
    ) -> Vec<(f64, f64)> {
        self.orbit_path(z0, c, formula, max_points, bailout2).0
    }

    /// [`Masses::orbit_points`] and each step's corners: where the mirrors and lenses turned the step
    /// from `pts[n]` to `pts[n + 1]`, in order (none for a step that met nothing, and none at all
    /// without an active element). The orbit overlay draws each step through its corners (design/optics.md
    /// step 7).
    pub fn orbit_path(
        &self,
        z0: (f64, f64),
        c: (f64, f64),
        formula: u32,
        max_points: usize,
        bailout2: f64,
    ) -> OrbitPath {
        if !self.active() {
            return (
                crate::orbit_points(z0, c, formula, max_points, bailout2),
                Vec::new(),
            );
        }
        let mut corners = Vec::new();
        let mut pts = vec![z0];
        let (mut z, mut v) = (z0, (0.0, 0.0));
        for _ in 0..max_points {
            let f = self.force(z.0, z.1);
            v = (self.momentum * v.0 + f.0, self.momentum * v.1 + f.1);
            // The families that take masses all step through the one shared step.
            let Some(s) = crate::fractal::trait_step(formula, &z.0, &z.1, &c.0, &c.1, ()) else {
                break;
            };
            let w = (s.0 + v.0, s.1 + v.1);
            z = if self.optics.active() {
                let (end, turned) = self.optics.hop_path(z, w);
                corners.push(turned);
                end
            } else {
                w
            };
            pts.push(z);
            if z.0 * z.0 + z.1 * z.1 > bailout2 {
                break;
            }
        }
        (pts, corners)
    }

    /// Σ F(z) in arbitrary precision at `p` bits (the deep reference orbit). Each setting enters
    /// exactly (`f64` → `BigFloat` at `p` ≥ 53 bits is exact).
    pub fn force_bf(&self, zx: &BigFloat, zy: &BigFloat, p: usize) -> (BigFloat, BigFloat) {
        let p = p.max(64);
        let mut fx = BigFloat::from_f64(0.0, p);
        let mut fy = BigFloat::from_f64(0.0, p);
        for m in &self.list {
            let ax = BigFloat::from_f64(m.x, p).sub(zx, p, RM);
            let ay = BigFloat::from_f64(m.y, p).sub(zy, p, RM);
            let s = BigFloat::from_f64(m.soft, p);
            let d = ax.mul(&ax, p, RM).add(&ay.mul(&ay, p, RM), p, RM).add(&s.mul(&s, p, RM), p, RM);
            let den = match self.falloff {
                Falloff::Plane => d,
                Falloff::Space => d.mul(&d.sqrt(p, RM), p, RM),
            };
            let (gr, gi) = (BigFloat::from_f64(m.pull, p), BigFloat::from_f64(m.swirl, p));
            let nx = gr.mul(&ax, p, RM).sub(&gi.mul(&ay, p, RM), p, RM);
            let ny = gr.mul(&ay, p, RM).add(&gi.mul(&ax, p, RM), p, RM);
            fx = fx.add(&nx.div(&den, p, RM), p, RM);
            fy = fy.add(&ny.div(&den, p, RM), p, RM);
        }
        (fx, fy)
    }

    /// ΔF = Σ F(Z + δ) − F(Z) in `f64`, in a form whose every term is of order δ, so nothing
    /// subtracts two nearly equal values however small δ is (design §2 point 3). With d = p − Z,
    /// D = |d|² + s², D' = |d − δ|² + s² and D − D' = 2 Re(d δ̄) − |δ|² (computed as that, not as
    /// a difference):
    ///
    /// ```text
    /// 1/r:   ΔF = g (d (D − D') − δ D) / (D D')
    /// 1/r²:  ΔF = g (d (D − D') (D² + D D' + D'²) / (D^(3/2) + D'^(3/2)) − δ D^(3/2)) / (D^(3/2) D'^(3/2))
    /// ```
    ///
    /// (the second from D^(3/2) − D'^(3/2) = (D³ − D'³) / (D^(3/2) + D'^(3/2)) and
    /// D³ − D'³ = (D − D')(D² + D D' + D'²)). The GPU's perturbation step writes the same.
    pub fn delta_force(&self, zx: f64, zy: f64, dx: f64, dy: f64) -> (f64, f64) {
        let (mut fx, mut fy) = (0.0, 0.0);
        for m in &self.list {
            let (ax, ay) = (m.x - zx, m.y - zy);
            let s2 = m.soft * m.soft;
            let d = ax * ax + ay * ay + s2;
            let (bx, by) = (ax - dx, ay - dy);
            let d1 = bx * bx + by * by + s2;
            let diff = 2.0 * (ax * dx + ay * dy) - (dx * dx + dy * dy);
            let (nx, ny, den) = match self.falloff {
                Falloff::Plane => (ax * diff - dx * d, ay * diff - dy * d, d * d1),
                Falloff::Space => {
                    let (d32, d132) = (d * d.sqrt(), d1 * d1.sqrt());
                    let k = diff * (d * d + d * d1 + d1 * d1) / (d32 + d132);
                    (ax * k - dx * d32, ay * k - dy * d32, d32 * d132)
                }
            };
            fx += (m.pull * nx - m.swirl * ny) / den;
            fy += (m.pull * ny + m.swirl * nx) / den;
        }
        (fx, fy)
    }

    /// The masses' linear part at `z`, for the BLA (design/masses.md §2 point 4, §16): the real 2×2
    /// Jacobian of Σ F (row-major, acting on `(re, im)`), a bound `b` on what it leaves out, and
    /// the reach `cap` that bound holds within:
    ///
    /// ```text
    /// |ΣF(z + δ) − ΣF(z) − J·δ| ≤ b·|δ|²   while |δ| ≤ cap
    /// ```
    ///
    /// With d = p − z, D = |d|² + s² and F = g·d·D^(−k) (k = 1 for 1/r, 3/2 for 1/r²), the Jacobian is
    /// M(g)·(−D^(−k)·I + 2k·D^(−k−1)·d·dᵀ), M(g) the multiply by g = pull + i·swirl. The second
    /// derivative of d·D^(−k) in a unit direction is at most (6k + 4k(k+1))·D^(−k−½) (each term
    /// bounded with |d| ≤ √D), and while |δ| ≤ √D/8 every point between z and z + δ has D at least
    /// (7/8)²·D (D(δ) ≥ (|d| − |δ|)² + s² ≥ D·(1 − 1/8)² for |d| ≤ √D), so the remainder is at most
    /// ½·|g|·(6k + 4k(k+1))·(8/7)^(2k+1)·D^(−k−½)·|δ|²: 10.5·|g|·D^(−3/2) for 1/r (7·1.4927),
    /// 20.5·|g|·D^(−2) for 1/r² (12·1.7060). `cap` is the least √D/8 over the masses: far above the
    /// radii the BLA meets in practice, and the looser √D/2 would cost a factor of 8 to 16 in `b`.
    pub fn linear_part(&self, zx: f64, zy: f64) -> ([f64; 4], f64, f64) {
        let (k, c) = match self.falloff {
            Falloff::Plane => (1.0, 10.5),
            Falloff::Space => (1.5, 20.5),
        };
        let mut j = [0.0; 4];
        let mut b = 0.0;
        let mut cap = f64::INFINITY;
        for m in &self.list {
            let (ax, ay) = (m.x - zx, m.y - zy);
            let d = ax * ax + ay * ay + m.soft * m.soft;
            let rd = d.sqrt();
            // D^(−k) and 2k·D^(−k−1).
            let w = match self.falloff {
                Falloff::Plane => 1.0 / d,
                Falloff::Space => 1.0 / (d * rd),
            };
            let w1 = 2.0 * k * w / d;
            let l = [
                -w + w1 * ax * ax,
                w1 * ax * ay,
                w1 * ax * ay,
                -w + w1 * ay * ay,
            ];
            let (gr, gi) = (m.pull, m.swirl);
            j[0] += gr * l[0] - gi * l[2];
            j[1] += gr * l[1] - gi * l[3];
            j[2] += gi * l[0] + gr * l[2];
            j[3] += gi * l[1] + gr * l[3];
            b += c * gr.hypot(gi) * w / rd;
            cap = cap.min(0.125 * rd);
        }
        (j, b, cap)
    }
}

#[cfg(test)]
#[path = "../tests/unit/masses/tests.rs"]
mod tests;
