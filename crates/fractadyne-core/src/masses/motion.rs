//! The masses in orbit (design/masses.md §9, §18; the user, 2026-12-08: "Could we add orbital
//! simulations for the masses?"). Each mass moves in the field the other masses make at its place:
//! the field the fractal's orbits feel ([`Masses::force`]: its pull, push and swirl, the falloff and
//! the softness). A pinned mass stays put (a sun). Masses that meet pass through each other: the
//! softening keeps a close pass finite (the user: "pass through").
//!
//! ⛔**The same bytes on every machine** (design §9 item 2): a fixed step, kick-drift-kick leapfrog,
//! in `f64` with sums, products, quotients and square roots only (no `mul_add`, no transcendental
//! function, no `hypot`), so the farm's clients, PLUTO and an export agree on where every mass is at
//! time t. The step is a power of two, so `t / dt` is exact.
//!
//! A picture's motion is its masses' start ([`Masses`], as the panel and a view file hold them), each
//! mass's start velocity and pin ([`Body`]), and a time ([`Motion::t`]). The masses at t come from
//! stepping the start ([`Track`], with checkpoints for scrubbing back).

use super::{Falloff, Mass, Masses, MASSES_MAX};

/// The latest time a motion takes. Past it a time is held there: stepping to it costs at most
/// `T_MAX / DT_MIN` steps (about 16 million, under a second), once, and checkpoints keep it.
pub const T_MAX: f64 = 1000.0;
/// Steps over the quickest turn the masses can make ([`step_for`]).
pub const STEPS_PER_TURN: f64 = 64.0;
/// The finest step (2⁻¹⁴): a strength far past the sliders' reach with the least softness would ask
/// for a finer one, and is stepped at this, still the same bytes everywhere.
pub const DT_MIN: f64 = 1.0 / 16384.0;
/// The step when no mass pulls (each drifts at its velocity).
const DT_FREE: f64 = 1.0 / 64.0;
/// A checkpoint every this many steps.
const CHECKPOINT_STEPS: u64 = 4096;
/// 3√3/2: under 1/r² the pull peaks at 2|g|/(3√3 s²), at s/√2 from the mass.
const TAU2_SPACE: f64 = 2.598_076_211_353_316;

/// One mass's motion: its velocity at the start, and whether it is pinned (it stays put, whatever its
/// velocity and the pulls on it).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Body {
    pub vx: f64,
    pub vy: f64,
    pub pinned: bool,
}

impl Body {
    /// A velocity that is not finite is 0.
    pub fn held(self) -> Body {
        let finite_or_0 = |v: f64| if v.is_finite() { v } else { 0.0 };
        Body {
            vx: finite_or_0(self.vx),
            vy: finite_or_0(self.vy),
            ..self
        }
    }

    /// Whether it says nothing: no velocity and not pinned.
    pub fn is_default(&self) -> bool {
        !self.pinned && self.vx == 0.0 && self.vy == 0.0
    }
}

/// The masses' motion: each mass's [`Body`], by its place in [`Masses::list`], and the time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    pub bodies: [Body; MASSES_MAX],
    /// How far along the masses are, from 0 (where they start) to [`T_MAX`].
    pub t: f64,
}

impl Motion {
    /// Each body held ([`Body::held`]); the time held to 0..=[`T_MAX`] (not a number: 0).
    pub fn held(self) -> Motion {
        let t = if self.t.is_finite() {
            self.t.clamp(0.0, T_MAX)
        } else {
            0.0
        };
        Motion {
            bodies: self.bodies.map(Body::held),
            t,
        }
    }

    /// Whether it says anything about the first `n` masses: a time, a velocity or a pin. Without, the
    /// masses stand where they are set, and a view file writes no motion.
    pub fn is_set(&self, n: usize) -> bool {
        self.t != 0.0 || self.bodies.iter().take(n).any(|b| !b.is_default())
    }

    /// Mass `i` removed: the bodies after it move down a place.
    pub fn remove(&mut self, i: usize) {
        if i < MASSES_MAX {
            self.bodies[i..].rotate_left(1);
            self.bodies[MASSES_MAX - 1] = Body::default();
        }
    }
}

/// Where every mass is, and how fast it moves (the first `n` entries for `n` masses).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub p: [(f64, f64); MASSES_MAX],
    pub v: [(f64, f64); MASSES_MAX],
}

/// The largest power of two at most `x` (positive and normal), from its bits.
fn pow2_floor(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & 0xFFF0_0000_0000_0000)
}

/// The fixed step for `masses` (design §9 item 2): the quickest turn any of them can make, over
/// [`STEPS_PER_TURN`], down to a power of two, at least [`DT_MIN`]. A body at the distance where mass
/// k's pull peaks turns in about τ = √(s / a), a the peak pull: |g|/(2s) under 1/r (τ² = 2s²/|g|),
/// 2|g|/(3√3 s²) under 1/r² (τ² = 3√3 s³/(2|g|)). So a close pass stays accurate.
pub fn step_for(masses: &Masses) -> f64 {
    let mut best: Option<f64> = None;
    for m in masses.list() {
        let a = (m.pull * m.pull + m.swirl * m.swirl).sqrt();
        if a == 0.0 {
            continue;
        }
        let tau2 = match masses.falloff {
            Falloff::Plane => 2.0 * m.soft * m.soft / a,
            Falloff::Space => TAU2_SPACE * m.soft * m.soft * m.soft / a,
        };
        if best.is_none_or(|b| tau2 < b) {
            best = Some(tau2);
        }
    }
    match best {
        None => DT_FREE,
        Some(tau2) => pow2_floor(tau2.sqrt() / STEPS_PER_TURN).max(DT_MIN),
    }
}

/// The masses' paths from a start: steps them at [`step_for`]'s step, keeps a checkpoint every
/// [`CHECKPOINT_STEPS`] steps and the latest step it reached, so playing on costs a few steps a frame
/// and scrubbing back starts from a checkpoint. Every time gives the same bytes however it is reached:
/// from the start, from a checkpoint or from the latest step.
#[derive(Clone, Debug)]
pub struct Track {
    start: Masses,
    bodies: [Body; MASSES_MAX],
    dt: f64,
    checkpoints: Vec<State>,
    latest: (u64, State),
}

impl Track {
    /// The track of `masses` from their start, by their motion's bodies (its time aside).
    pub fn new(masses: &Masses) -> Track {
        let motion = *masses.motion();
        let mut s = State {
            p: [(0.0, 0.0); MASSES_MAX],
            v: [(0.0, 0.0); MASSES_MAX],
        };
        for (j, m) in masses.list().iter().enumerate() {
            let b = motion.bodies[j];
            s.p[j] = (m.x, m.y);
            s.v[j] = if b.pinned { (0.0, 0.0) } else { (b.vx, b.vy) };
        }
        Track {
            start: masses.at_rest(),
            bodies: motion.bodies,
            dt: step_for(masses),
            checkpoints: vec![s],
            latest: (0, s),
        }
    }

    /// Whether this is the track of `masses` from their start: every bit of every setting the motion
    /// depends on the same (the masses, their falloff and bodies; the time aside). The orbits' momentum
    /// and the mirrors and lenses are not compared: they do not move the masses. So a track kept across
    /// a change to them has them as they were ([`Track::masses_of`] gives the start's): a caller takes
    /// those from its own masses.
    pub fn is_for(&self, masses: &Masses) -> bool {
        let motion = masses.motion();
        let n = masses.list().len();
        let bits = |m: &Mass| [m.x, m.y, m.pull, m.swirl, m.soft].map(f64::to_bits);
        let body = |b: &Body| (b.vx.to_bits(), b.vy.to_bits(), b.pinned);
        masses.falloff == self.start.falloff
            && n == self.start.list().len()
            && masses
                .list()
                .iter()
                .zip(self.start.list())
                .all(|(a, b)| bits(a) == bits(b))
            && motion.bodies[..n]
                .iter()
                .zip(&self.bodies[..n])
                .all(|(a, b)| body(a) == body(b))
    }

    /// The step this track takes.
    pub fn dt(&self) -> f64 {
        self.dt
    }

    /// Each mass's acceleration at places `p`: the field the other masses make there, as
    /// [`Masses::force`] sums it for an orbit (the same terms in the same order); none for a pinned
    /// mass.
    fn accel(&self, p: &[(f64, f64); MASSES_MAX]) -> [(f64, f64); MASSES_MAX] {
        let list = self.start.list();
        let mut a = [(0.0, 0.0); MASSES_MAX];
        for j in 0..list.len() {
            if self.bodies[j].pinned {
                continue;
            }
            let (mut fx, mut fy) = (0.0, 0.0);
            for (k, m) in list.iter().enumerate() {
                if k == j {
                    continue;
                }
                let (ax, ay) = (p[k].0 - p[j].0, p[k].1 - p[j].1);
                let d = ax * ax + ay * ay + m.soft * m.soft;
                let w = match self.start.falloff {
                    Falloff::Plane => 1.0 / d,
                    Falloff::Space => 1.0 / (d * d.sqrt()),
                };
                fx += (m.pull * ax - m.swirl * ay) * w;
                fy += (m.pull * ay + m.swirl * ax) * w;
            }
            a[j] = (fx, fy);
        }
        a
    }

    /// One kick-drift-kick step of `h` from `s`, with `a` the accelerations at `s` (left as the ones
    /// at the new places).
    fn kdk(&self, s: &mut State, a: &mut [(f64, f64); MASSES_MAX], h: f64) {
        let n = self.start.list().len();
        let kick = |v: &mut [(f64, f64); MASSES_MAX], a: &[(f64, f64); MASSES_MAX]| {
            for (v, a) in v.iter_mut().zip(a).take(n) {
                *v = (v.0 + 0.5 * h * a.0, v.1 + 0.5 * h * a.1);
            }
        };
        kick(&mut s.v, a);
        for (p, v) in s.p.iter_mut().zip(&s.v).take(n) {
            *p = (p.0 + h * v.0, p.1 + h * v.1);
        }
        *a = self.accel(&s.p);
        kick(&mut s.v, a);
    }

    /// Where the masses are at time `t` (held to 0..=[`T_MAX`]) and how fast they move: `t / dt`
    /// whole steps (exact: the step is a power of two), from the nearest point below already reached,
    /// then one step of what is left.
    pub fn state_at(&mut self, t: f64) -> State {
        let t = if t.is_finite() {
            t.clamp(0.0, T_MAX)
        } else {
            0.0
        };
        let n = (t / self.dt).floor() as u64;
        let k = (n / CHECKPOINT_STEPS).min(self.checkpoints.len() as u64 - 1);
        let (mut at, mut s) = if self.latest.0 <= n && self.latest.0 >= k * CHECKPOINT_STEPS {
            self.latest
        } else {
            (k * CHECKPOINT_STEPS, self.checkpoints[k as usize])
        };
        let mut a = self.accel(&s.p);
        while at < n {
            self.kdk(&mut s, &mut a, self.dt);
            at += 1;
            if at % CHECKPOINT_STEPS == 0 && at / CHECKPOINT_STEPS == self.checkpoints.len() as u64
            {
                self.checkpoints.push(s);
            }
        }
        self.latest = (at, s);
        let h = t - n as f64 * self.dt;
        if h > 0.0 {
            self.kdk(&mut s, &mut a, h);
        }
        s
    }

    /// Each mass's place at `n + 1` evenly spaced times from `t0` to `t1` (both ends; `t0` ≤ `t1`),
    /// stepped once through from the nearest point below `t0`: the trail behind the masses.
    pub fn path(&mut self, t0: f64, t1: f64, n: usize) -> Vec<[(f64, f64); MASSES_MAX]> {
        let n = n.max(1);
        (0..=n)
            .map(|k| self.state_at(t0 + (t1 - t0) * k as f64 / n as f64).p)
            .collect()
    }

    /// The masses at time `t`, without a motion: the start's, each at its place then (a place that is
    /// not finite, which the softening keeps from happening, stays where the mass started).
    pub fn masses_at(&mut self, t: f64) -> Masses {
        let s = self.state_at(t);
        self.masses_of(&s)
    }

    /// The start's masses at the places of `s` (one of this track's states), without a motion.
    pub fn masses_of(&self, s: &State) -> Masses {
        let list = self.start.list().iter().enumerate().map(|(j, m)| {
            let (x, y) = s.p[j];
            if x.is_finite() && y.is_finite() {
                Mass { x, y, ..*m }
            } else {
                *m
            }
        });
        Masses::new(list, self.start.falloff, self.start.momentum())
            .with_optics(self.start.optics().clone())
    }
}

/// The masses at their motion's time made a new start (time 0): each mass where it is then, each body
/// with its velocity then. What a drag at a time past 0 starts from: the mass is picked up where it is.
pub fn rebased(masses: &Masses) -> Masses {
    let motion = *masses.motion();
    let mut track = Track::new(masses);
    let s = track.state_at(motion.t);
    let moved = track.masses_at(motion.t);
    let mut bodies = motion.bodies;
    for (j, b) in bodies.iter_mut().enumerate().take(masses.list().len()) {
        if !b.pinned {
            (b.vx, b.vy) = s.v[j];
        }
    }
    moved.with_motion(Motion { bodies, t: 0.0 })
}

/// The motions offered ready made (design §9 item 5), round the Mandelbrot set's middle (−0.5, 0).
/// All but the rosette loop: after [`Preset::period`] every mass is back where it started, so a tour or
/// a zoom video can play one period and repeat without a jump.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// Two equal pulls circling their middle (1/r).
    Binary,
    /// A pull on a circle round a pinned, stronger pull (1/r).
    Planet,
    /// The planet started slower: under 1/r its orbit turns as it goes, a rosette that never loops.
    Rosette,
    /// Three equal pulls on a triangle turning as one (1/r; under 1/r² it breaks up within ten turns).
    Triangle,
    /// Three equal pulls chasing each other round a figure eight (1/r²; the softened system's own
    /// periodic start, found by a shooting search: design §18).
    Eight,
}

/// ⛔The figure eight at time [`EIGHT_PIN_T`], as these bytes on every machine (design §9 item 2): the
/// key (`Masses::key`, every bit of every place) of `Preset::Eight` moved to that time, recorded on the
/// RTX 3080 box. A unit test and the self-test `mass-motion` (on whatever machine runs it: PLUTO's
/// cards, a farm client) hold the integrator to it; a deliberate change to its arithmetic records a new
/// one.
pub const EIGHT_PIN_KEY: u64 = 0x64e6_0ee0_0928_01cb;
/// The time [`EIGHT_PIN_KEY`] is at: past a checkpoint (12.3 / 2⁻⁹ = 6297.6 steps, the first at 4096)
/// and between steps.
pub const EIGHT_PIN_T: f64 = 12.3;

/// The presets' softness.
const PRESET_SOFT: f64 = 0.05;
/// The presets' middle.
const MIDDLE: (f64, f64) = (-0.5, 0.0);
/// The figure eight's start under 1/r² with softness 0.05 and pulls 0.012 (design §18): mass 1 at
/// the middle + (A, B), mass 2 at the middle − (A, B), mass 3 at the middle; mass 3's velocity
/// (VC, VD), the others' half of it backwards; its period. Found from Simó's start scaled to 0.55
/// (closing within 0.06) by least squares over this very step (`scratchpad` prototype `proto.py
/// eight`): it closes within 1e-11 after a period.
const EIGHT: [f64; 5] = [
    0.518_247_905_472_933_6,
    -0.134_501_110_049_744_77,
    -0.140_441_852_623_229_47,
    -0.126_503_502_741_300_62,
    22.725_052_718_365_75,
];

impl Preset {
    pub const ALL: [Preset; 5] = [
        Preset::Binary,
        Preset::Planet,
        Preset::Rosette,
        Preset::Triangle,
        Preset::Eight,
    ];

    /// Its key in a tour or on the command line.
    pub fn key(self) -> &'static str {
        match self {
            Preset::Binary => "binary",
            Preset::Planet => "planet",
            Preset::Rosette => "rosette",
            Preset::Triangle => "triangle",
            Preset::Eight => "eight",
        }
    }

    pub fn from_key(key: &str) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| p.key() == key)
    }

    /// Its masses and their motion at time 0, and its period (`None` for the rosette).
    fn build(self) -> (Vec<Mass>, Falloff, [Body; MASSES_MAX], Option<f64>) {
        use std::f64::consts::PI;
        let s = PRESET_SOFT;
        let (cx, cy) = MIDDLE;
        let mass = |x: f64, y: f64, pull: f64| Mass {
            x,
            y,
            pull,
            swirl: 0.0,
            soft: s,
        };
        let body = |vx: f64, vy: f64| Body {
            vx,
            vy,
            pinned: false,
        };
        let mut bodies = [Body::default(); MASSES_MAX];
        match self {
            Preset::Binary => {
                let (g, r) = (0.05, 0.45);
                // Each feels the other's 1/r pull from 2r away; a circle wants v²/r of it.
                let a = g * 2.0 * r / (4.0 * r * r + s * s);
                let v = (a * r).sqrt();
                bodies[0] = body(0.0, v);
                bodies[1] = body(0.0, -v);
                let list = vec![mass(cx + r, cy, g), mass(cx - r, cy, g)];
                (list, Falloff::Plane, bodies, Some(2.0 * PI * r / v))
            }
            Preset::Planet | Preset::Rosette => {
                let (gs, gp, r) = (0.08, 0.03, 0.9);
                let v = match self {
                    Preset::Planet => r * (gs / (r * r + s * s)).sqrt(),
                    _ => 0.75 * gs.sqrt(),
                };
                bodies[0] = Body {
                    pinned: true,
                    ..Body::default()
                };
                bodies[1] = body(0.0, v);
                let list = vec![mass(cx, cy, gs), mass(cx + r, cy, gp)];
                let period = (self == Preset::Planet).then(|| 2.0 * PI * r / v);
                (list, Falloff::Plane, bodies, period)
            }
            Preset::Triangle => {
                let (g, r) = (0.04, 0.6);
                let h = 3.0_f64.sqrt() / 2.0;
                // Each feels the other two from r√3 away; toward the middle, √3 times one pull.
                let d = r * 3.0_f64.sqrt();
                let net = 3.0_f64.sqrt() * g * d / (d * d + s * s);
                let v = (r * net).sqrt();
                bodies[0] = body(0.0, v);
                bodies[1] = body(-v * h, -v * 0.5);
                bodies[2] = body(v * h, -v * 0.5);
                let list = vec![
                    mass(cx + r, cy, g),
                    mass(cx - r * 0.5, cy + r * h, g),
                    mass(cx - r * 0.5, cy - r * h, g),
                ];
                (list, Falloff::Plane, bodies, Some(2.0 * PI * r / v))
            }
            Preset::Eight => {
                let [a, b, vc, vd, period] = EIGHT;
                let g = 0.012;
                bodies[0] = body(-vc / 2.0, -vd / 2.0);
                bodies[1] = body(-vc / 2.0, -vd / 2.0);
                bodies[2] = body(vc, vd);
                let list = vec![
                    mass(cx + a, cy + b, g),
                    mass(cx - a, cy - b, g),
                    mass(cx, cy, g),
                ];
                (list, Falloff::Space, bodies, Some(period))
            }
        }
    }

    /// Its masses, with their motion at time 0.
    pub fn setup(self) -> Masses {
        let (list, falloff, bodies, _) = self.build();
        Masses::new(list, falloff, 0.0).with_motion(Motion { bodies, t: 0.0 })
    }

    /// The preset whose motion `masses` start as (every mass's setting and body, bit for bit; the
    /// time and the orbits' momentum aside), if any: their motion then loops with its period.
    pub fn of(masses: &Masses) -> Option<Preset> {
        Preset::ALL
            .into_iter()
            .find(|p| Track::new(&p.setup()).is_for(masses))
    }

    /// The time after which every mass is back where it started, moving as it started; `None` for
    /// the rosette, which never comes back.
    pub fn period(self) -> Option<f64> {
        self.build().3
    }
}

#[cfg(test)]
#[path = "../../tests/unit/masses/motion/tests.rs"]
mod tests;
