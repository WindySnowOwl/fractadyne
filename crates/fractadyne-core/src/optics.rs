//! Mirrors and lenses: elements that turn the orbits crossing them (design/optics.md).
//!
//! Each step takes z to w = f(z, c) (with the masses' pull, if any). The hop from z to w is read as
//! a straight ray; where it first meets an element, at q, the rest of the hop r = w − q is turned,
//! and the hop goes on from q:
//!
//! ```text
//! mirror   r' = u² · conj(r)            u the mirror's unit tangent at q
//! lens     the slope of r against the lens's axis changes by −h/f, its length kept
//! ```
//!
//! by a share `use · strength` of the whole turn (r + k (r' − r)). The share fades in with the way
//! flown since the last meeting that counted and out toward an element's ends (softness σ, §2), and
//! a hop spends a budget of [`BUDGET`] meetings by how much each counted. Both make the hop
//! continuous wherever σ > 0, which is what lets a deep view's pixels be worked as small differences
//! from one reference orbit ([`Optics::delta_hop`], §3).
//!
//! The hop is written once, generic over the arithmetic ([`Arith`]): `f64` for the CPU twin and
//! [`Hp`] (arbitrary precision) for the deep reference, which also records each meeting
//! ([`Stage`]) for the difference step.
//!
//! ⛔**Every bit counts at depth**, as for the masses: an element's settings are `f64`, and
//! everything derived from them ([`Geom`]) is worked out with + − × ÷ and √ only (correctly
//! rounded on every machine), then converted to arbitrary precision exactly.

use crate::bignum::RM;
use astro_float::BigFloat;

/// The most elements a picture takes (as the masses: four).
pub const ELEMENTS_MAX: usize = 4;
/// The meetings a hop may spend, each costing its fade (design §2 rule 2).
pub const BUDGET: f64 = 4.0;
/// The most meetings a hop looks for, whatever the budget left.
pub const MEETINGS_MAX: usize = 8;
/// The softness a picture starts with (design §10 item 5).
pub const SOFTNESS_DEFAULT: f64 = 0.25;
/// The softness's reach; 0 is a hard edge.
pub const SOFTNESS_MAX: f64 = 1.0;
/// An arc's bulge, tan(θ/4) of the angle θ it spans, is kept between these (in size): below, the
/// arc is all but a line; above, all but a full circle (4·atan(20) ≈ 337°).
pub const BULGE_MIN: f64 = 0.01;
pub const BULGE_MAX: f64 = 20.0;
/// A lens's focal length, a parabola's (vertex to focus) and its half-width are at least this.
pub const LENGTH_MIN: f64 = 1e-3;

/// What an element is, and where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// A flat mirror from a to b.
    Line { ax: f64, ay: f64, bx: f64, by: f64 },
    /// A mirror on a circle's arc from a to b. `bulge` = tan(θ/4) of the angle θ it spans; positive
    /// bulges to the left of the way from a to b, negative to the right (1: a half circle).
    Arc {
        ax: f64,
        ay: f64,
        bx: f64,
        by: f64,
        bulge: f64,
    },
    /// A parabolic mirror: its vertex, its focus (the axis runs from one to the other, and the
    /// mirror opens toward the focus) and its half-width across the axis.
    Parabola {
        vx: f64,
        vy: f64,
        fx: f64,
        fy: f64,
        half: f64,
    },
    /// A thin lens from a to b; a negative focal length spreads instead of focusing.
    Lens {
        ax: f64,
        ay: f64,
        bx: f64,
        by: f64,
        focal: f64,
    },
}

/// One element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Element {
    pub shape: Shape,
    /// How much of the turn it gives: 0 nothing, 1 the whole.
    pub strength: f64,
}

impl Element {
    /// Held to what the arithmetic takes: `None` for a place that is not finite or an element of no
    /// size (ends, or vertex and focus, together); a strength that is not finite is 0; a bulge,
    /// focal length or half-width kept to its range, its sign kept (0 counts as positive).
    pub fn held(self) -> Option<Element> {
        let fin = |v: &[f64]| v.iter().all(|x| x.is_finite());
        let apart = |ax: f64, ay: f64, bx: f64, by: f64| (bx - ax).hypot(by - ay) > LENGTH_MIN;
        let at_least = |v: f64, min: f64| {
            let v = if v.is_finite() { v } else { min };
            if v < 0.0 {
                v.min(-min)
            } else {
                v.max(min)
            }
        };
        let shape = match self.shape {
            Shape::Line { ax, ay, bx, by } => {
                (fin(&[ax, ay, bx, by]) && apart(ax, ay, bx, by)).then_some(self.shape)?
            }
            Shape::Arc {
                ax,
                ay,
                bx,
                by,
                bulge,
            } => {
                (fin(&[ax, ay, bx, by]) && apart(ax, ay, bx, by)).then_some(())?;
                let b = at_least(bulge, BULGE_MIN);
                Shape::Arc {
                    ax,
                    ay,
                    bx,
                    by,
                    bulge: b.clamp(-BULGE_MAX, BULGE_MAX),
                }
            }
            Shape::Parabola {
                vx,
                vy,
                fx,
                fy,
                half,
            } => {
                (fin(&[vx, vy, fx, fy]) && apart(vx, vy, fx, fy)).then_some(())?;
                Shape::Parabola {
                    vx,
                    vy,
                    fx,
                    fy,
                    half: at_least(half, LENGTH_MIN).abs(),
                }
            }
            Shape::Lens {
                ax,
                ay,
                bx,
                by,
                focal,
            } => {
                (fin(&[ax, ay, bx, by]) && apart(ax, ay, bx, by)).then_some(())?;
                Shape::Lens {
                    ax,
                    ay,
                    bx,
                    by,
                    focal: at_least(focal, LENGTH_MIN),
                }
            }
        };
        let strength = if self.strength.is_finite() {
            self.strength
        } else {
            0.0
        };
        Some(Element { shape, strength })
    }

    /// Its kind and every setting, in a fixed order (for keys).
    fn numbers(&self) -> (u8, [f64; 5]) {
        match self.shape {
            Shape::Line { ax, ay, bx, by } => (0, [ax, ay, bx, by, 0.0]),
            Shape::Arc {
                ax,
                ay,
                bx,
                by,
                bulge,
            } => (1, [ax, ay, bx, by, bulge]),
            Shape::Parabola {
                vx,
                vy,
                fx,
                fy,
                half,
            } => (2, [vx, vy, fx, fy, half]),
            Shape::Lens {
                ax,
                ay,
                bx,
                by,
                focal,
            } => (3, [ax, ay, bx, by, focal]),
        }
    }

    /// What the arithmetic needs, worked out once ([`Geom`]).
    pub fn geom(&self) -> Geom {
        let k = self.strength;
        match self.shape {
            Shape::Line { ax, ay, bx, by } | Shape::Lens { ax, ay, bx, by, .. } => {
                let (dx, dy) = (bx - ax, by - ay);
                let len = (dx * dx + dy * dy).sqrt();
                let focal = match self.shape {
                    Shape::Lens { focal, .. } => focal,
                    _ => 0.0,
                };
                Geom {
                    kind: if focal == 0.0 { Kind::Line } else { Kind::Lens },
                    a: (ax, ay),
                    u: (dx / len, dy / len),
                    len,
                    extra: focal,
                    mid: ((ax + bx) * 0.5, (ay + by) * 0.5),
                    strength: k,
                }
            }
            Shape::Arc {
                ax,
                ay,
                bx,
                by,
                bulge,
            } => {
                // The chord's left normal n; the arc's middle is n·(bulge·L/2) off the chord's, its
                // radius L(1 + bulge²)/(4|bulge|), and its center that far back from its middle.
                let (dx, dy) = (bx - ax, by - ay);
                let l = (dx * dx + dy * dy).sqrt();
                let (nx, ny) = (-dy / l, dx / l);
                let h = bulge.abs();
                let rho = l * (1.0 + h * h) / (4.0 * h);
                let sg = if bulge < 0.0 { -1.0 } else { 1.0 };
                let (mx, my) = (nx * sg, ny * sg);
                let sag = h * l * 0.5;
                let (cx, cy) = (
                    (ax + bx) * 0.5 + mx * (sag - rho),
                    (ay + by) * 0.5 + my * (sag - rho),
                );
                Geom {
                    kind: Kind::Arc,
                    a: (cx, cy),
                    u: (mx, my),
                    len: rho,
                    extra: h,
                    mid: (0.0, 0.0),
                    strength: k,
                }
            }
            Shape::Parabola {
                vx,
                vy,
                fx,
                fy,
                half,
            } => {
                let (dx, dy) = (fx - vx, fy - vy);
                let f = (dx * dx + dy * dy).sqrt();
                Geom {
                    kind: Kind::Parabola,
                    a: (vx, vy),
                    u: (dx / f, dy / f),
                    len: f,
                    extra: half,
                    mid: (0.0, 0.0),
                    strength: k,
                }
            }
        }
    }
}

/// An element's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Line,
    Arc,
    Parabola,
    Lens,
}

/// An element as the arithmetic reads it, every value from the settings by + − × ÷ and √.
///
/// | kind     | `a`      | `u`                         | `len`            | `extra`        |
/// | -------- | -------- | --------------------------- | ---------------- | -------------- |
/// | line     | its start| unit direction a → b        | its length       |                |
/// | lens     | its start| unit direction a → b        | its length       | focal length   |
/// | arc      | center   | unit direction to its middle| radius           | \|bulge\|      |
/// | parabola | vertex   | unit axis, vertex → focus   | focal length     | half-width     |
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geom {
    pub kind: Kind,
    pub a: (f64, f64),
    pub u: (f64, f64),
    pub len: f64,
    pub extra: f64,
    /// A lens's middle.
    pub mid: (f64, f64),
    pub strength: f64,
}

/// A picture's elements: up to [`ELEMENTS_MAX`], and the softness of all of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Optics {
    list: Vec<Element>,
    softness: f64,
}

impl Optics {
    /// Each element held ([`Element::held`]; one that is not kept is left out), the first
    /// [`ELEMENTS_MAX`] kept; the softness held to 0..=[`SOFTNESS_MAX`] (not a number: the default).
    pub fn new(list: impl IntoIterator<Item = Element>, softness: f64) -> Optics {
        let list = list
            .into_iter()
            .filter_map(Element::held)
            .take(ELEMENTS_MAX)
            .collect();
        let softness = if softness.is_finite() {
            softness.clamp(0.0, SOFTNESS_MAX)
        } else {
            SOFTNESS_DEFAULT
        };
        Optics { list, softness }
    }

    pub fn list(&self) -> &[Element] {
        &self.list
    }

    pub fn softness(&self) -> f64 {
        self.softness
    }

    /// Whether any element turns an orbit. Without one the step is the fractal's own, bit for bit.
    pub fn active(&self) -> bool {
        self.list.iter().any(|e| e.strength != 0.0)
    }

    /// A key for the picture's caches: every setting's exact bits (FNV-1a), 0 when none is active.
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
        eat(self.softness.to_bits());
        eat(self.list.len() as u64);
        for e in &self.list {
            let (kind, v) = e.numbers();
            eat(u64::from(kind));
            for x in v {
                eat(x.to_bits());
            }
            eat(e.strength.to_bits());
        }
        h.max(1)
    }

    /// The active elements, ready for the arithmetic.
    pub fn geoms(&self) -> Vec<Geom> {
        self.list
            .iter()
            .filter(|e| e.strength != 0.0)
            .map(Element::geom)
            .collect()
    }

    /// The hop from z to w in `f64` (the CPU twin): where it ends.
    pub fn hop(&self, z: (f64, f64), w: (f64, f64)) -> (f64, f64) {
        let g = self.geoms();
        if g.is_empty() {
            return w;
        }
        let e = hop(
            &g,
            self.softness,
            &P::new(z.0, z.1),
            &P::new(w.0, w.1),
            None,
        );
        (e.x, e.y)
    }

    /// The hop from z to w at `p` bits (the deep reference), and each stage of it for
    /// [`Optics::delta_hop`]. Settings enter exactly.
    pub fn hop_hp(
        &self,
        zx: &BigFloat,
        zy: &BigFloat,
        wx: &BigFloat,
        wy: &BigFloat,
        p: usize,
    ) -> ((BigFloat, BigFloat), Vec<Stage>) {
        let p = p.max(64);
        let h = |v: &BigFloat| Hp { v: v.clone(), p };
        let mut rec = Vec::new();
        let g = self.geoms();
        let e = hop(
            &g,
            self.softness,
            &P { x: h(zx), y: h(zy) },
            &P { x: h(wx), y: h(wy) },
            Some(&mut rec),
        );
        ((e.x.v, e.y.v), rec)
    }

    /// The pixel's hop less the reference's, in `f64`: the pixel's ray is the reference's (`stages`,
    /// from [`Optics::hop_hp`]) plus `dz` at its start and `dw` at its end. Every difference is
    /// worked out from the differences, never as a difference of two full values (design §3).
    pub fn delta_hop(&self, stages: &[Stage], dz: (f64, f64), dw: (f64, f64)) -> (f64, f64) {
        let g = self.geoms();
        if g.is_empty() || stages.is_empty() {
            return dw;
        }
        let d = delta_hop(
            &g,
            self.softness,
            stages,
            P::new(dz.0, dz.1),
            P::new(dw.0, dw.1),
        );
        (d.x, d.y)
    }
}

// ---- the arithmetic ------------------------------------------------------------------------------

/// The arithmetic a hop is worked in: `f64` or [`Hp`].
pub trait Arith: Clone + std::fmt::Debug {
    /// `v` in this arithmetic (at this value's precision).
    fn of(&self, v: f64) -> Self;
    fn add(&self, o: &Self) -> Self;
    fn sub(&self, o: &Self) -> Self;
    fn mul(&self, o: &Self) -> Self;
    fn div(&self, o: &Self) -> Self;
    fn sqrt(&self) -> Self;
    /// −1, 0 or 1.
    fn sign(&self) -> i32;
    fn f64(&self) -> f64;
}

impl Arith for f64 {
    fn of(&self, v: f64) -> f64 {
        v
    }
    fn add(&self, o: &f64) -> f64 {
        self + o
    }
    fn sub(&self, o: &f64) -> f64 {
        self - o
    }
    fn mul(&self, o: &f64) -> f64 {
        self * o
    }
    fn div(&self, o: &f64) -> f64 {
        self / o
    }
    fn sqrt(&self) -> f64 {
        f64::sqrt(*self)
    }
    fn sign(&self) -> i32 {
        if *self > 0.0 {
            1
        } else if *self < 0.0 {
            -1
        } else {
            0
        }
    }
    fn f64(&self) -> f64 {
        *self
    }
}

/// A number at `p` bits.
#[derive(Clone, Debug)]
pub struct Hp {
    pub v: BigFloat,
    pub p: usize,
}

impl Arith for Hp {
    fn of(&self, v: f64) -> Hp {
        Hp {
            v: BigFloat::from_f64(v, self.p),
            p: self.p,
        }
    }
    fn add(&self, o: &Hp) -> Hp {
        Hp {
            v: self.v.add(&o.v, self.p, RM),
            p: self.p,
        }
    }
    fn sub(&self, o: &Hp) -> Hp {
        Hp {
            v: self.v.sub(&o.v, self.p, RM),
            p: self.p,
        }
    }
    fn mul(&self, o: &Hp) -> Hp {
        Hp {
            v: self.v.mul(&o.v, self.p, RM),
            p: self.p,
        }
    }
    fn div(&self, o: &Hp) -> Hp {
        Hp {
            v: self.v.div(&o.v, self.p, RM),
            p: self.p,
        }
    }
    fn sqrt(&self) -> Hp {
        Hp {
            v: self.v.sqrt(self.p, RM),
            p: self.p,
        }
    }
    fn sign(&self) -> i32 {
        if self.v.is_zero() {
            0
        } else if self.v.is_negative() {
            -1
        } else {
            1
        }
    }
    fn f64(&self) -> f64 {
        crate::to_f64(&self.v)
    }
}

/// A point or a vector in the plane, in an arithmetic.
#[derive(Clone, Debug)]
pub struct P<N> {
    pub x: N,
    pub y: N,
}

impl P<f64> {
    pub fn new(x: f64, y: f64) -> P<f64> {
        P { x, y }
    }
}

impl<N: Arith> P<N> {
    fn c(&self, v: (f64, f64)) -> P<N> {
        P {
            x: self.x.of(v.0),
            y: self.x.of(v.1),
        }
    }
    fn add(&self, o: &P<N>) -> P<N> {
        P {
            x: self.x.add(&o.x),
            y: self.y.add(&o.y),
        }
    }
    fn sub(&self, o: &P<N>) -> P<N> {
        P {
            x: self.x.sub(&o.x),
            y: self.y.sub(&o.y),
        }
    }
    fn scale(&self, k: &N) -> P<N> {
        P {
            x: self.x.mul(k),
            y: self.y.mul(k),
        }
    }
    /// The complex product.
    fn mulc(&self, o: &P<N>) -> P<N> {
        P {
            x: self.x.mul(&o.x).sub(&self.y.mul(&o.y)),
            y: self.x.mul(&o.y).add(&self.y.mul(&o.x)),
        }
    }
    fn conj(&self) -> P<N> {
        P {
            x: self.x.clone(),
            y: self.x.of(0.0).sub(&self.y),
        }
    }
    fn neg(&self) -> P<N> {
        let z = self.x.of(0.0);
        P {
            x: z.sub(&self.x),
            y: z.sub(&self.y),
        }
    }
    fn dot(&self, o: &P<N>) -> N {
        self.x.mul(&o.x).add(&self.y.mul(&o.y))
    }
    fn cross(&self, o: &P<N>) -> N {
        self.x.mul(&o.y).sub(&self.y.mul(&o.x))
    }
    fn abs2(&self) -> N {
        self.dot(self)
    }
    fn f64(&self) -> (f64, f64) {
        (self.x.f64(), self.y.f64())
    }
}

fn ramp<N: Arith>(x: &N) -> N {
    if x.sign() <= 0 {
        x.of(0.0)
    } else if x.sub(&x.of(1.0)).sign() >= 0 {
        x.of(1.0)
    } else {
        x.mul(x).mul(&x.of(3.0).sub(&x.add(x)))
    }
}

/// ramp(x + dx) − ramp(x), with no difference of two full values where both are on the curve.
fn dramp(x: f64, dx: f64) -> f64 {
    let y = x + dx;
    if x > 0.0 && x < 1.0 && y > 0.0 && y < 1.0 {
        dx * (3.0 * (2.0 * x + dx) - 2.0 * (3.0 * x * x + 3.0 * x * dx + dx * dx))
    } else {
        ramp(&y) - ramp(&x)
    }
}

fn near_end<N: Arith>(s: &N) -> N {
    if s.sub(&s.of(0.5)).sign() < 0 {
        s.clone()
    } else {
        s.of(1.0).sub(s)
    }
}

/// The share of the turn a meeting gives at `x` (the way flown, F / (F + R)) and `s` (where along
/// the element), before its strength.
fn fade<N: Arith>(x: &N, s: &N, soft: f64) -> N {
    if soft == 0.0 {
        return x.of(1.0);
    }
    ramp(&x.div(&x.of(soft))).mul(&ramp(&near_end(s).mul(&s.of(2.0 / soft))))
}

// ---- one element ---------------------------------------------------------------------------------

/// Where a ray from z along d meets an element: up to two roots (t along the ray, s along the
/// element), and what the difference step needs.
#[derive(Clone, Debug)]
struct RootsN<N> {
    r: [Option<(N, N)>; 2],
    /// Line and lens: `[D]`; curves: `[A, B, G, disc, √disc]` (√disc 0 when disc ≤ 0).
    aux: Vec<N>,
}

/// A curve's ray as the quadratic A t² + 2 B t + G = 0.
fn quad<N: Arith>(g: &Geom, z: &P<N>, d: &P<N>) -> (N, N, N) {
    let p = z.sub(&z.c(g.a));
    if g.kind == Kind::Arc {
        let rho = z.x.of(g.len);
        return (d.abs2(), p.dot(d), p.abs2().sub(&rho.mul(&rho)));
    }
    let oc = z.c(g.u).conj();
    let (pp, nn) = (p.mulc(&oc), d.mulc(&oc));
    let f2 = z.x.of(2.0 * g.len);
    (
        nn.y.mul(&nn.y),
        pp.y.mul(&nn.y).sub(&f2.mul(&nn.x)),
        pp.y.mul(&pp.y).sub(&f2.add(&f2).mul(&pp.x)),
    )
}

/// Where along a curve the point q on it is: 0 to 1 between its ends.
fn along<N: Arith>(g: &Geom, q: &P<N>) -> N {
    let v = q.sub(&q.c(g.a));
    let half = q.x.of(0.5);
    if g.kind == Kind::Arc {
        // tan(φ/2) of the angle φ from the arc's middle, = cross(m, v) / (ρ + m·v) on the circle;
        // ±|bulge| at the ends. Behind the circle's far side it is no place on the arc.
        let m = q.c(g.u);
        let den = q.x.of(g.len).add(&m.dot(&v));
        if den.sign() <= 0 {
            return q.x.of(1e30);
        }
        return half.add(&half.mul(&m.cross(&v).div(&den)).div(&q.x.of(g.extra)));
    }
    half.add(&half.mul(&q.c(g.u).cross(&v)).div(&q.x.of(g.extra)))
}

/// Whether a curve's root takes the form (±√disc − B)/A rather than G/(−B ∓ √disc): the one that
/// adds two numbers of one sign.
fn first_form(b_sign: i32, sg: i32) -> bool {
    (b_sign <= 0) == (sg > 0)
}

fn roots<N: Arith>(g: &Geom, z: &P<N>, d: &P<N>) -> RootsN<N> {
    let zero = z.x.of(0.0);
    if matches!(g.kind, Kind::Line | Kind::Lens) {
        let u = z.c(g.u);
        let dn = d.cross(&u);
        if dn.sign() == 0 {
            return RootsN {
                r: [None, None],
                aux: vec![dn],
            };
        }
        let p = z.c(g.a).sub(z);
        let t = p.cross(&u).div(&dn);
        let s = p.cross(d).div(&dn.mul(&z.x.of(g.len)));
        return RootsN {
            r: [Some((t, s)), None],
            aux: vec![dn],
        };
    }
    let (a, b, gg) = quad(g, z, d);
    let disc = b.mul(&b).sub(&a.mul(&gg));
    if disc.sign() <= 0 {
        return RootsN {
            r: [None, None],
            aux: vec![a, b, gg, disc, zero],
        };
    }
    let sq = disc.sqrt();
    let mut r = [None, None];
    for (j, sg) in [-1, 1].into_iter().enumerate() {
        let sgn = z.x.of(f64::from(sg));
        let t = if first_form(b.sign(), sg) {
            if a.sign() == 0 {
                continue;
            }
            sgn.mul(&sq).sub(&b).div(&a)
        } else {
            let den = zero.sub(&b).sub(&sgn.mul(&sq));
            if den.sign() == 0 {
                continue;
            }
            gg.div(&den)
        };
        let s = along(g, &z.add(&d.scale(&t)));
        r[j] = Some((t, s));
    }
    RootsN {
        r,
        aux: vec![a, b, gg, disc, sq],
    }
}

/// u², u the mirror's unit tangent at q.
fn tangent2<N: Arith>(g: &Geom, q: &P<N>) -> P<N> {
    match g.kind {
        Kind::Arc => {
            let n = q.sub(&q.c(g.a)).scale(&q.x.of(1.0 / g.len));
            n.mulc(&n).neg()
        }
        Kind::Parabola => {
            let tau = q.c(g.u).cross(&q.sub(&q.c(g.a))).div(&q.x.of(2.0 * g.len));
            let one = q.x.of(1.0);
            let i = one.div(&tau.mul(&tau).add(&one));
            let lt = P {
                x: tau.mul(&tau).sub(&one).mul(&i),
                y: tau.add(&tau).mul(&i),
            };
            let o = q.c(g.u);
            o.mulc(&o).mulc(&lt)
        }
        _ => {
            let u = q.c(g.u);
            u.mulc(&u)
        }
    }
}

/// The rest of the hop, r, turned at q.
fn turn<N: Arith>(g: &Geom, q: &P<N>, r: &P<N>) -> P<N> {
    if g.kind != Kind::Lens {
        return tangent2(g, q).mulc(&r.conj());
    }
    let u = q.c(g.u);
    let h = q.sub(&q.c(g.mid)).dot(&u);
    let (rt, rn) = (r.dot(&u), u.cross(r));
    if rn.sign() == 0 {
        return r.clone();
    }
    let an = if rn.sign() < 0 {
        r.x.of(0.0).sub(&rn)
    } else {
        rn.clone()
    };
    let sl = rt.div(&an).sub(&h.div(&q.x.of(g.extra)));
    let one = q.x.of(1.0);
    let sc = r.abs2().div(&sl.mul(&sl).add(&one)).sqrt();
    let nn = if rn.sign() < 0 {
        q.x.of(0.0).sub(&sc)
    } else {
        sc.clone()
    };
    u.mulc(&P {
        x: sl.mul(&sc),
        y: nn,
    })
}

/// A meeting: where along the ray and the element, which element, which of its roots.
#[derive(Clone, Debug)]
struct HitN<N> {
    t: N,
    s: N,
    elem: usize,
    root: usize,
}

/// The first meeting past `tmin`. The element the ray has just left (`last`) has a root at tmin
/// that is no meeting: the one of its roots nearest tmin is passed over.
fn pick<N: Arith>(cands: &[[Option<(N, N)>; 2]], last: Option<usize>, tmin: &N) -> Option<HitN<N>> {
    let mut best: Option<HitN<N>> = None;
    for (i, rs) in cands.iter().enumerate() {
        let skip = if last == Some(i) {
            rs.iter()
                .enumerate()
                .filter_map(|(j, r)| r.as_ref().map(|(t, _)| ((t.f64() - tmin.f64()).abs(), j)))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, j)| j)
        } else {
            None
        };
        for (j, r) in rs.iter().enumerate() {
            let Some((t, s)) = r else { continue };
            if Some(j) == skip {
                continue;
            }
            let one = t.of(1.0);
            let inside = t.sub(tmin).sign() > 0
                && t.sub(&one).sign() <= 0
                && s.sign() >= 0
                && s.sub(&one).sign() <= 0;
            if inside && best.as_ref().is_none_or(|b| t.sub(&b.t).sign() < 0) {
                best = Some(HitN {
                    t: t.clone(),
                    s: s.clone(),
                    elem: i,
                    root: j,
                });
            }
        }
    }
    best
}

// ---- the hop ---------------------------------------------------------------------------------

/// One element's roots in a [`Stage`]: up to two (t, s), and its `aux` ([`RootsN`]).
pub type StageRoots = ([Option<(f64, f64)>; 2], Vec<f64>);

/// One stage of a reference hop: the ray as it stood, what every element made of it, and the
/// meeting it took (none on the last stage), in `f64` for the difference step.
#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    pub z: (f64, f64),
    pub w: (f64, f64),
    pub d: (f64, f64),
    /// Per element.
    pub roots: Vec<StageRoots>,
    /// The meeting taken: (t, s, element, root).
    pub hit: Option<(f64, f64, usize, usize)>,
    /// The budget left, the way flown F and what was left of the hop R, as the stage began.
    pub left: f64,
    pub flown: f64,
    pub rest: f64,
}

/// The hop from z to w: where it ends; with `rec`, each stage of it.
fn hop<N: Arith>(
    g: &[Geom],
    soft: f64,
    z: &P<N>,
    w: &P<N>,
    mut rec: Option<&mut Vec<Stage>>,
) -> P<N> {
    let (mut z, mut w) = (z.clone(), w.clone());
    let mut last = None;
    let mut left = z.x.of(BUDGET);
    let (mut flown, mut rest) = (z.x.of(0.0), z.x.of(1.0));
    let tmin = z.x.of(0.0);
    for m in 0..=MEETINGS_MAX {
        let d = w.sub(&z);
        let rs: Vec<RootsN<N>> = g.iter().map(|e| roots(e, &z, &d)).collect();
        let cands: Vec<_> = rs.iter().map(|r| r.r.clone()).collect();
        let hit = if left.sign() > 0 && m < MEETINGS_MAX {
            pick(&cands, last, &tmin)
        } else {
            None
        };
        if let Some(rec) = rec.as_deref_mut() {
            rec.push(Stage {
                z: z.f64(),
                w: w.f64(),
                d: d.f64(),
                roots: rs
                    .iter()
                    .map(|r| {
                        (
                            r.r.clone().map(|o| o.map(|(t, s)| (t.f64(), s.f64()))),
                            r.aux.iter().map(Arith::f64).collect(),
                        )
                    })
                    .collect(),
                hit: hit.as_ref().map(|h| (h.t.f64(), h.s.f64(), h.elem, h.root)),
                left: left.f64(),
                flown: flown.f64(),
                rest: rest.f64(),
            });
        }
        let Some(h) = hit else { return w };
        let e = &g[h.elem];
        let q = z.add(&d.scale(&h.t));
        let r = w.sub(&q);
        flown = flown.add(&h.t.mul(&rest));
        rest = rest.mul(&h.t.of(1.0).sub(&h.t));
        let f = fade(&flown.div(&flown.add(&rest)), &h.s, soft);
        flown = flown.mul(&f.of(1.0).sub(&f));
        let used = if f.sub(&left).sign() <= 0 {
            f
        } else {
            left.clone()
        };
        let k = used.mul(&used.of(e.strength));
        w = w.add(&turn(e, &q, &r).sub(&r).scale(&k));
        z = q;
        last = Some(h.elem);
        left = left.sub(&used);
    }
    w
}

// ---- the difference step ---------------------------------------------------------------------

type V = P<f64>;

fn v(p: (f64, f64)) -> V {
    P::new(p.0, p.1)
}

/// A pixel's root: (t, s, dt, ds) with dt and ds `None` where only the pixel has the root.
type PxRoot = Option<(f64, f64, Option<f64>, f64)>;

/// Every root of the pixel's ray (the stage's plus `dz` at its start, `dd` along it) at one element.
fn droots(g: &Geom, st: &Stage, i: usize, dz: &V, dd: &V) -> [PxRoot; 2] {
    let (rs, aux) = &st.roots[i];
    let (z, d) = (v(st.z), v(st.d));
    let full = d.add(dd);
    if matches!(g.kind, Kind::Line | Kind::Lens) {
        let Some((t, s)) = rs[0] else {
            return [None, None];
        };
        let u = v(g.u);
        let dd_n = dd.cross(&u);
        let den = aux[0] + dd_n;
        if den == 0.0 {
            return [None, None];
        }
        let dt = (-dz.cross(&u) - t * dd_n) / den;
        let ds = ((v(g.a).sub(&z).cross(dd) - dz.cross(&full)) / g.len - s * dd_n) / den;
        return [Some((t + dt, s + ds, Some(dt), ds)), None];
    }
    let (a, b, gg, disc, sq) = (aux[0], aux[1], aux[2], aux[3], aux[4]);
    let p = z.sub(&v(g.a));
    let (da, db, dg) = if g.kind == Kind::Arc {
        (
            dd.dot(&d.scale(&2.0).add(dd)),
            dz.dot(&full) + p.dot(dd),
            dz.dot(&p.scale(&2.0).add(dz)),
        )
    } else {
        let oc = v(g.u).conj();
        let (pp, nn, dp, dn) = (p.mulc(&oc), d.mulc(&oc), dz.mulc(&oc), dd.mulc(&oc));
        let f2 = 2.0 * g.len;
        (
            dn.y * (2.0 * nn.y + dn.y),
            dp.y * (nn.y + dn.y) + pp.y * dn.y - f2 * dn.x,
            dp.y * (2.0 * pp.y + dp.y) - 2.0 * f2 * dp.x,
        )
    };
    let ddisc = db * (2.0 * b + db) - (da * (gg + dg) + a * dg);
    let nd = disc + ddisc;
    if nd <= 0.0 {
        return [None, None];
    }
    let n_sq = nd.sqrt();
    let (nb, na, ng) = (b + db, a + da, gg + dg);
    let mut out = [None, None];
    for (j, sg) in [-1i32, 1].into_iter().enumerate() {
        let sgf = f64::from(sg);
        let first = first_form(nb.sign(), sg);
        let den = if first { na } else { -nb - sgf * n_sq };
        if den == 0.0 {
            continue;
        }
        let Some((t, s)) = rs[j] else {
            let t = if first {
                (sgf * n_sq - nb) / na
            } else {
                ng / den
            };
            out[j] = Some((
                t,
                along(g, &v(st.z).add(dz).add(&full.scale(&t))),
                None,
                0.0,
            ));
            continue;
        };
        let d_sq = ddisc / (n_sq + sq);
        let dt = if first != first_form(b.sign(), sg) {
            (if first { sgf * n_sq - nb } else { ng }) / den - t
        } else if first {
            (sgf * d_sq - db - t * da) / den
        } else {
            (dg + t * (db + sgf * d_sq)) / den
        };
        let dq = dz.add(&dd.scale(&t)).add(&full.scale(&dt));
        let ds = if g.kind == Kind::Arc {
            let m = v(g.u);
            let vv = z.add(&d.scale(&t)).sub(&v(g.a));
            let (num, den2) = (m.cross(&vv), g.len + m.dot(&vv));
            let (dnum, dden) = (m.cross(&dq), m.dot(&dq));
            if den2 <= 0.0 || den2 + dden <= 0.0 || dden.abs() > 0.5 * den2 {
                // Far round the circle (or behind it): the pixel's own place.
                along(g, &z.add(dz).add(&full.scale(&(t + dt)))) - s
            } else {
                0.5 * ((dnum - num / den2 * dden) / (den2 + dden)) / g.extra
            }
        } else {
            0.5 * v(g.u).cross(&dq) / g.extra
        };
        out[j] = Some((t + dt, s + ds, Some(dt), ds));
    }
    out
}

/// turn at (Q + dq, R + dr) less turn at (Q, R).
fn dturn(g: &Geom, q: &V, r: &V, dq: &V, dr: &V) -> V {
    match g.kind {
        Kind::Line => tangent2(g, q).mulc(&dr.conj()),
        Kind::Arc => {
            let i = 1.0 / g.len;
            let (n, dn) = (q.sub(&v(g.a)).scale(&i), dq.scale(&i));
            dn.mulc(&n.scale(&2.0).add(&dn))
                .mulc(&r.add(dr).conj())
                .add(&n.mulc(&n).mulc(&dr.conj()))
                .neg()
        }
        Kind::Parabola => {
            let o = v(g.u);
            let tau = o.cross(&q.sub(&v(g.a))) / (2.0 * g.len);
            let dtau = o.cross(dq) / (2.0 * g.len);
            let nt = tau + dtau;
            // (n + i)/(n − i) − (t + i)/(t − i) = −2i·dτ / ((n − i)(t − i)).
            let m = P::new(nt * tau - 1.0, -(nt + tau));
            let k = 2.0 * dtau / m.abs2();
            let du = P::new(-k * m.y, -k * m.x);
            o.mulc(&o)
                .mulc(&du)
                .mulc(&r.add(dr).conj())
                .add(&tangent2(g, q).mulc(&dr.conj()))
        }
        Kind::Lens => {
            let u = v(g.u);
            let (h, dh) = (q.sub(&v(g.mid)).dot(&u), dq.dot(&u));
            let (rt, rn, drt, drn) = (r.dot(&u), u.cross(r), dr.dot(&u), u.cross(dr));
            if rn * (rn + drn) <= 0.0 {
                return turn(g, &q.add(dq), &r.add(dr)).sub(&turn(g, q, r));
            }
            let sg = rn.signum();
            let (an, dan) = (rn * sg, drn * sg);
            let ra = rt / an;
            let s = ra - h / g.extra;
            let ds = (drt - ra * dan) / (an + dan) - dh / g.extra;
            let (l2, dl2) = (r.abs2(), dr.dot(&r.scale(&2.0).add(dr)));
            let (gm, dgm) = (s * s + 1.0, ds * (2.0 * s + ds));
            let c2 = l2 / gm;
            let dc2 = (dl2 - c2 * dgm) / (gm + dgm);
            let sc = c2.sqrt();
            let dsc = dc2 / ((c2 + dc2).sqrt() + sc);
            u.mulc(&P::new(ds * (sc + dsc) + s * dsc, sg * dsc))
        }
    }
}

/// The pixel's hop less the reference's. Where only one of them has a meeting, the other's ray is
/// kept beside it without a jump (design §3 rule 3): the pixel's bent ray is replaced by the straight
/// one with the same end that passes the same meeting (its start moves by t/(1 − t) of the bend, and
/// only meetings past t count), and a pixel the reference alone leaves behind moves its start up its
/// own ray by the reference's t.
fn delta_hop(g: &[Geom], soft: f64, stages: &[Stage], mut dz: V, mut dw: V) -> V {
    let (mut j, mut last, mut met) = (0usize, None, 0usize);
    let (mut dleft, mut dflown, mut drest, mut tmin) = (0.0, 0.0, 0.0, 0.0);
    let mut own: Option<(f64, f64, usize, usize)> = None;
    let mut fresh = true;
    for _ in 0..2 * MEETINGS_MAX + 1 {
        let st = &stages[j.min(stages.len() - 1)];
        let dd = dw.sub(&dz);
        let px: Vec<[PxRoot; 2]> = g
            .iter()
            .enumerate()
            .map(|(i, e)| droots(e, st, i, &dz, &dd))
            .collect();
        if fresh {
            own = if st.left + dleft > 0.0 && met < MEETINGS_MAX {
                let cands: Vec<[Option<(f64, f64)>; 2]> = px
                    .iter()
                    .map(|rs| rs.map(|r| r.map(|(t, s, _, _)| (t, s))))
                    .collect();
                pick(&cands, last, &tmin).map(|h| (h.t, h.s, h.elem, h.root))
            } else {
                None
            };
            fresh = false;
        }
        let (flown, rest, left) = (st.flown, st.rest, st.left);
        if own.is_none() && st.hit.is_none() {
            return dw;
        }
        let f1p = own.map(|o| flown + dflown + o.0 * (rest + drest));
        let wp = own.map(|o| {
            fade(
                &(f1p.unwrap() / (flown + dflown + rest + drest)),
                &o.1,
                soft,
            )
        });
        let f1r = st.hit.map(|h| flown + h.0 * rest);
        let xr = f1r.map(|f| f / (flown + rest));
        let wr = st.hit.map(|h| fade(&xr.unwrap(), &h.1, soft));
        let joint = match (own, st.hit) {
            (Some(o), Some(h)) => {
                o.2 == h.2 && o.3 == h.3 && matches!(px[o.2][o.3], Some((_, _, Some(_), _)))
            }
            _ => false,
        };
        if joint {
            let (big_t, big_s, i, root) = st.hit.unwrap();
            let Some((_, s, Some(dt), ds)) = px[i][root] else {
                unreachable!()
            };
            let e = &g[i];
            let (z, d, w) = (v(st.z), v(st.d), v(st.w));
            let full = d.add(&dd);
            let q = z.add(&d.scale(&big_t));
            let dq = dz.add(&dd.scale(&big_t)).add(&full.scale(&dt));
            let (r, dr) = (w.sub(&q), dw.sub(&dq));
            let df1 = dflown + drest * big_t + dt * (rest + drest);
            let (wr, xr, f1r) = (wr.unwrap(), xr.unwrap(), f1r.unwrap());
            let dfade = if soft == 0.0 {
                0.0
            } else {
                let dm_all = dflown + drest;
                let dx = (df1 - xr * dm_all) / (flown + rest + dm_all);
                let (a, da) = (ramp(&(xr / soft)), dramp(xr / soft, dx / soft));
                let hh = 2.0 / soft;
                let m = near_end(&big_s);
                let dm = if (big_s < 0.5) == (s < 0.5) {
                    if big_s < 0.5 {
                        ds
                    } else {
                        -ds
                    }
                } else {
                    near_end(&s) - m
                };
                let (b, db) = (ramp(&(m * hh)), dramp(m * hh, dm * hh));
                da * b + (a + da) * db
            };
            let used = wr.min(left);
            let (nw, nl) = (wr + dfade, left + dleft);
            let dused = if wr <= left && nw <= nl {
                dfade
            } else if wr > left && nw > nl {
                dleft
            } else {
                nw.min(nl) - used
            };
            let ee = turn(e, &q, &r).sub(&r);
            let de = dturn(e, &q, &r, &dq, &dr).sub(&dr);
            dw = dw.add(
                &de.scale(&(used * e.strength))
                    .add(&ee.add(&de).scale(&(dused * e.strength))),
            );
            dz = dq;
            dflown = df1 * (1.0 - wr) - dfade * (f1r + df1);
            drest = drest * (1.0 - big_t) - dt * (rest + drest);
            (last, j, fresh, tmin, met) = (Some(i), j + 1, true, 0.0, met + 1);
            dleft -= dused;
        } else if st.hit.is_none() || (own.is_some() && wp.unwrap() <= wr.unwrap()) {
            let (t, _, i, _) = own.unwrap();
            let e = &g[i];
            let full = v(st.d).add(&dd);
            let rest_t = 1.0 - t;
            let used = wp.unwrap().min(left + dleft);
            if rest_t > 0.0 {
                let r = full.scale(&rest_t);
                let ee = turn(e, &v(st.z).add(&dz).add(&full.scale(&t)), &r)
                    .sub(&r)
                    .scale(&(used * e.strength));
                dw = dw.add(&ee);
                dz = dz.sub(&ee.scale(&(t / rest_t)));
            }
            dflown -= wp.unwrap() * f1p.unwrap();
            (last, fresh, tmin, met) = (Some(i), true, t, met + 1);
            dleft -= used;
        } else {
            let (big_t, _, i, _) = st.hit.unwrap();
            let e = &g[i];
            let rest_t = 1.0 - big_t;
            let used = wr.unwrap().min(left);
            let d = v(st.d);
            let r = d.scale(&rest_t);
            dw = dw.sub(
                &turn(e, &v(st.z).add(&d.scale(&big_t)), &r)
                    .sub(&r)
                    .scale(&(used * e.strength)),
            );
            dz = dz.add(&dd.scale(&big_t));
            dflown += drest * big_t + wr.unwrap() * f1r.unwrap();
            drest *= rest_t;
            j += 1;
            dleft += used;
            if rest_t > 0.0 {
                tmin = (tmin - big_t) / rest_t;
                own = own.map(|o| ((o.0 - big_t) / rest_t, o.1, o.2, o.3));
            }
        }
    }
    dw
}

#[cfg(test)]
#[path = "../tests/unit/optics/tests.rs"]
mod tests;
