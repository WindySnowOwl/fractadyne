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
/// A mirror's bounce ([`Element::bounce`]) is kept between these: −1 slides along the mirror, 3 leaves
/// it four times as fast as it came.
pub const BOUNCE_MIN: f64 = -1.0;
pub const BOUNCE_MAX: f64 = 3.0;

/// Which side of an element acts (the user, 2026-12-15: "one side is reflective and the other side is
/// transparent, like a 1 way mirror"). The FRONT of a line mirror or a lens is the left of the way from
/// its first end to its second; of an arc or a parabola, its hollow (the side of the circle's center, of
/// the focus). A ray from a side that does not act passes straight on, but it is still a meeting: it
/// spends its share of the budget and of the way flown as one that turns would. Where a ray grazes the
/// element its side flips, and the turn there is nothing on either side; if only a turning meeting
/// spent the budget, the meetings after it in the hop would jump there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    /// Both sides act (the default).
    #[default]
    Both,
    /// Only a ray coming from the front is turned.
    Front,
    /// Only a ray coming from the back is turned.
    Back,
}

impl Side {
    /// 0, 1 and 2, for keys and the card's rows.
    pub fn index(self) -> u8 {
        match self {
            Side::Both => 0,
            Side::Front => 1,
            Side::Back => 2,
        }
    }

    /// Its word in text (view files, tours, the command line): `both`, `front` or `back`.
    pub fn word(self) -> &'static str {
        match self {
            Side::Both => "both",
            Side::Front => "front",
            Side::Back => "back",
        }
    }

    /// The side a word names, in any case.
    pub fn from_word(w: &str) -> Option<Side> {
        match w.trim().to_ascii_lowercase().as_str() {
            "both" => Some(Side::Both),
            "front" => Some(Side::Front),
            "back" => Some(Side::Back),
            _ => None,
        }
    }
}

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
    /// Which side turns a ray ([`Side`]): both, or one, the other letting rays through.
    pub side: Side,
    /// A mirror's bounce (the user, 2026-12-15: "positive makes the point travel farther, negative
    /// less, neutral behaves as it does now"): how hard the rest of a hop leaves the mirror. The part of
    /// it across the mirror comes back 1 + bounce times as fast, the part along the mirror is kept: 0 is
    /// the mirror's own reflection, −1 slides along it, 1 leaves twice as fast. Only that part changes,
    /// so a ray that grazes the mirror (where a curve's meeting comes and goes) is barely touched and
    /// the hop stays continuous. The reflection less the rest is all across the mirror, so the bounce
    /// scales the turn by 1 + bounce/2 ([`Element::geom`]'s strength). A lens has none (0).
    pub bounce: f64,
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
        let bounce = match shape {
            Shape::Lens { .. } => 0.0,
            _ if self.bounce.is_finite() => self.bounce.clamp(BOUNCE_MIN, BOUNCE_MAX),
            _ => 0.0,
        };
        Some(Element {
            shape,
            strength,
            side: self.side,
            bounce,
        })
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

    /// What the arithmetic needs, worked out once ([`Geom`]). A mirror's strength there carries its
    /// bounce: the turn's share 1 + bounce/2 of what it was (the reflection less the rest lies across
    /// the mirror, and the bounce scales that part), exactly the strength itself at bounce 0.
    pub fn geom(&self) -> Geom {
        let k = match self.shape {
            Shape::Lens { .. } => self.strength,
            _ if self.bounce == 0.0 => self.strength,
            _ => self.strength * (1.0 + 0.5 * self.bounce),
        };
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
                    side: self.side,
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
                    side: self.side,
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
                    side: self.side,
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
    pub side: Side,
}

/// A picture's elements: up to [`ELEMENTS_MAX`], and the softness of all of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Optics {
    list: Vec<Element>,
    softness: f64,
}

/// None, at the default softness: what every reader builds for a text without elements, so a
/// picture's masses read back equal to what was written.
impl Default for Optics {
    fn default() -> Optics {
        Optics {
            list: Vec::new(),
            softness: SOFTNESS_DEFAULT,
        }
    }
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
            eat(u64::from(e.side.index()));
            eat(e.bounce.to_bits());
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
            None,
        );
        (e.x, e.y)
    }

    /// [`Optics::hop`] and the corners of its path: where it met an element that turned it, in order
    /// (the orbit overlay draws a step through them, design step 7). A meeting a one-way element lets
    /// through is no corner: the path runs straight on there.
    pub fn hop_path(&self, z: (f64, f64), w: (f64, f64)) -> ((f64, f64), Vec<(f64, f64)>) {
        let g = self.geoms();
        let mut corners = Vec::new();
        if g.is_empty() {
            return (w, corners);
        }
        let e = hop(
            &g,
            self.softness,
            &P::new(z.0, z.1),
            &P::new(w.0, w.1),
            None,
            Some(&mut corners),
        );
        ((e.x, e.y), corners)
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
            None,
        );
        ((e.x.v, e.y.v), rec)
    }

    /// The Mandelbrot set's orbit of `c` with these elements at `p` bits, z ← hop(z, z² + c) from
    /// 0: the first n with |z_n| > `radius`, None within `n_max`. Every pixel its own orbit, the
    /// deep reference's own step: the self-test's truth for deep pixels.
    pub fn escape_hp(
        &self,
        cx: &BigFloat,
        cy: &BigFloat,
        n_max: u32,
        radius: f64,
        p: usize,
    ) -> Option<u32> {
        let p = p.max(64);
        let (mut zx, mut zy) = (BigFloat::from_f64(0.0, p), BigFloat::from_f64(0.0, p));
        for n in 1..=n_max {
            let xy = zx.mul(&zy, p, RM);
            let wx = zx
                .mul(&zx, p, RM)
                .sub(&zy.mul(&zy, p, RM), p, RM)
                .add(cx, p, RM);
            let wy = xy.add(&xy, p, RM).add(cy, p, RM);
            ((zx, zy), _) = self.hop_hp(&zx, &zy, &wx, &wy, p);
            let (fx, fy) = (crate::to_f64(&zx), crate::to_f64(&zy));
            if fx.hypot(fy) > radius {
                return Some(n);
            }
        }
        None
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

// ---- what a reference orbit's hops met (design step 4) -----------------------------------------

/// One meeting of a reference hop: its root (exact, from the hop at the build's precision), which
/// element (of [`Optics::geoms`]) and which of its roots.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Meeting {
    pub r: Root<f64>,
    pub elem: u8,
    pub root: u8,
}

impl Meeting {
    pub fn of(h: &Hit<f64>) -> Meeting {
        Meeting {
            r: h.r,
            elem: h.elem as u8,
            root: h.root as u8,
        }
    }
}

/// A root of the reference's that is close to a boundary (t near 0 or 1, s near 0 or 1: within
/// [`FIX_MARGIN`]), or a curve the reference's ray only just grazes, as the build found it exactly:
/// worked out again from rounded values it could fall on the wrong side, and a pixel beside it would
/// then meet the element when its own orbit does not, or not when it does (design §13). `root` 2 is a
/// grazing curve's discriminant, `disc` (its roots, if any, follow as fixes of their own).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fix {
    pub stage: u8,
    pub elem: u8,
    pub root: u8,
    pub r: Root<f64>,
    pub disc: f64,
}

/// How close to a boundary a reference root must be for its exact value to be kept ([`Fix`]): far
/// above the card's error in working it out again (its additions keep no error term, design §12 item 6).
pub const FIX_MARGIN: f64 = 1e-4;

/// What each step of a reference orbit met: step n (from Z_n to Z_{n+1}) holds
/// `meetings[start[n]..start[n + 1]]` and `fixes[fix_start[n]..fix_start[n + 1]]`. All the deep
/// difference step stores: the rest of each stage (its start, its end, every element's roots, the
/// fade's state) it works out again from Z_n, the step's end before the hop and these (design §13).
/// That end is Z_{n+1} where the step met nothing; `ends` holds it, in order, for each step that met
/// something.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpticsTrace {
    pub start: Vec<u32>,
    pub meetings: Vec<Meeting>,
    pub fix_start: Vec<u32>,
    pub fixes: Vec<Fix>,
    pub ends: Vec<(f64, f64)>,
}

impl OpticsTrace {
    /// How many steps it holds.
    pub fn steps(&self) -> usize {
        self.start.len().saturating_sub(1)
    }

    /// Add one step's meetings and fixes, from its stages ([`Optics::hop_hp`]).
    pub fn push_step(&mut self, stages: &[Stage]) {
        if self.start.is_empty() {
            self.start.push(0);
            self.fix_start.push(0);
        }
        for h in stages.iter().filter_map(|s| s.hit) {
            self.meetings.push(Meeting::of(&h));
        }
        if let Some(first) = stages.first().filter(|s| s.hit.is_some()) {
            self.ends.push(first.w);
        }
        for (k, st) in stages.iter().enumerate() {
            for (i, (rs, aux)) in st.roots.iter().enumerate() {
                let fix = |root: u8, r: Root<f64>, disc: f64| Fix {
                    stage: k as u8,
                    elem: i as u8,
                    root,
                    r,
                    disc,
                };
                // A ray of no length (an orbit settled on its point: A = B = disc = 0, or B² below
                // f64's range) grazes nothing: `0 <= 0` once made every settled step keep two fixes
                // and lose the card's skip (2026-12-15).
                let grazing = aux.len() == 5
                    && aux[0] > 0.0
                    && aux[1] * aux[1] > 0.0
                    && aux[3].abs() <= FIX_MARGIN * aux[1] * aux[1];
                if grazing {
                    let zero = Root {
                        t: 0.0,
                        s: 0.0,
                        tc: 0.0,
                        sc: 0.0,
                    };
                    self.fixes.push(fix(2, zero, aux[3]));
                }
                for (j, r) in rs.iter().enumerate() {
                    if let Some(r) = r {
                        if grazing || r.margin() < FIX_MARGIN {
                            self.fixes.push(fix(j as u8, *r, f64::NAN));
                        }
                    }
                }
            }
        }
        self.start.push(self.meetings.len() as u32);
        self.fix_start.push(self.fixes.len() as u32);
    }

    /// Step n's meetings and fixes (none past the end).
    pub fn step(&self, n: usize) -> (&[Meeting], &[Fix]) {
        let span = |s: &[u32]| match (s.get(n), s.get(n + 1)) {
            (Some(&a), Some(&b)) => Some((a as usize, b as usize)),
            _ => None,
        };
        (
            span(&self.start).map_or(&[][..], |(a, b)| &self.meetings[a..b]),
            span(&self.fix_start).map_or(&[][..], |(a, b)| &self.fixes[a..b]),
        )
    }
}

impl Optics {
    /// The stages of a reference hop from z to w (both `f64`, as the card holds them), rebuilt from its
    /// `meetings` and `fixes`: each stage's roots worked out again, then the fixes' exact ones put in
    /// (a grazing curve's discriminant first, its roots then only as fixed), and the meeting's own; the
    /// fade's state stepped on as the hop does.
    pub fn stages_of(
        &self,
        z: (f64, f64),
        w: (f64, f64),
        meetings: &[Meeting],
        fixes: &[Fix],
    ) -> Vec<Stage> {
        let g = self.geoms();
        let soft = self.softness;
        let (mut z, mut w) = (P::new(z.0, z.1), P::new(w.0, w.1));
        let (mut left, mut flown, mut rest) = (BUDGET, 0.0, 1.0);
        let mut out = Vec::with_capacity(meetings.len() + 1);
        for k in 0..=meetings.len() {
            let d = w.sub(&z);
            let mut roots: Vec<StageRoots> = g
                .iter()
                .map(|e| {
                    let r = roots(e, &z, &d);
                    (r.r, r.aux)
                })
                .collect();
            let here = fixes.iter().filter(|f| usize::from(f.stage) == k);
            for f in here.clone().filter(|f| f.root == 2) {
                if let Some(rs) = roots.get_mut(usize::from(f.elem)) {
                    rs.1[3] = f.disc;
                    rs.1[4] = f.disc.max(0.0).sqrt();
                    rs.0 = [None, None];
                }
            }
            for f in here.filter(|f| f.root < 2) {
                if let Some(rs) = roots.get_mut(usize::from(f.elem)) {
                    rs.0[usize::from(f.root)] = Some(f.r);
                }
            }
            let hit = meetings.get(k).map(|m| {
                let (i, j) = (usize::from(m.elem), usize::from(m.root));
                if let Some(rs) = roots.get_mut(i) {
                    rs.0[j] = Some(m.r);
                }
                Hit {
                    r: m.r,
                    elem: i,
                    root: j,
                }
            });
            out.push(Stage {
                z: z.f64(),
                w: w.f64(),
                d: d.f64(),
                roots,
                hit,
                left,
                flown,
                rest,
            });
            let Some(h) = hit else { break };
            let e = &g[h.elem];
            let q = z.add(&d.scale(&h.r.t));
            let r = d.scale(&h.r.tc);
            flown += h.r.t * rest;
            rest *= h.r.tc;
            let f = fade(&(flown / (flown + rest)), &h.r.s, &h.r.sc, soft);
            flown *= 1.0 - f;
            let used = f.min(left);
            if acts(e, h.root, d.cross(&d.c(e.u)).sign()) {
                w = w.add(&turn(e, &q, &r).sub(&r).scale(&(used * e.strength)));
            }
            z = q;
            left -= used;
        }
        out
    }

    /// A lower bound on how far the segment from z to w keeps from every active element (0 where it
    /// may touch one): a pixel whose start and end both lie nearer the reference's than this meets
    /// nothing, as its whole segment lies that near the reference's (the card skips its difference
    /// step there, design §13).
    pub fn clearance(&self, z: (f64, f64), w: (f64, f64)) -> f64 {
        let (z, w) = (v(z), v(w));
        self.geoms()
            .iter()
            .map(|g| clearance(g, &z, &w))
            .fold(f64::INFINITY, f64::min)
    }

    /// [`Optics::delta_hop`] from a reference hop's stored meetings and fixes ([`Optics::stages_of`]):
    /// what the card's deep difference step computes, in `f64`.
    pub fn delta_hop_from(
        &self,
        z: (f64, f64),
        w: (f64, f64),
        (meetings, fixes): (&[Meeting], &[Fix]),
        dz: (f64, f64),
        dw: (f64, f64),
    ) -> (f64, f64) {
        self.delta_hop(&self.stages_of(z, w, meetings, fixes), dz, dw)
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

/// How near the nearer end the place `s` along an element is (`sc` = 1 − s, kept apart).
fn near_end<N: Arith>(s: &N, sc: &N) -> N {
    if s.sub(&s.of(0.5)).sign() < 0 {
        s.clone()
    } else {
        sc.clone()
    }
}

/// The share of the turn a meeting gives at `x` (the way flown, F / (F + R)) and `s` (where along
/// the element, `sc` = 1 − s), before its strength.
fn fade<N: Arith>(x: &N, s: &N, sc: &N, soft: f64) -> N {
    if soft == 0.0 {
        return x.of(1.0);
    }
    ramp(&x.div(&x.of(soft))).mul(&ramp(&near_end(s, sc).mul(&s.of(2.0 / soft))))
}

/// A root: where along the ray (t) and along the element (s), with their distances to 1 (tc = 1 − t,
/// sc = 1 − s) kept apart, so a root a hair short of an end, or a hop that ends a hair short of an
/// element, keeps every digit there (design §13: an end decided wrong by 1e-16 is an error of 1e-32
/// at any depth).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Root<N> {
    pub t: N,
    pub s: N,
    pub tc: N,
    pub sc: N,
}

impl<N: Arith> Root<N> {
    fn of(t: N, s: N) -> Root<N> {
        let (tc, sc) = (t.of(1.0).sub(&t), s.of(1.0).sub(&s));
        Root { t, s, tc, sc }
    }

    fn f64(&self) -> Root<f64> {
        Root {
            t: self.t.f64(),
            s: self.s.f64(),
            tc: self.tc.f64(),
            sc: self.sc.f64(),
        }
    }

    /// Whether it is a meeting past `tmin`: 0 < t − tmin, t ≤ 1, 0 ≤ s ≤ 1.
    fn inside(&self, tmin: &N) -> bool {
        self.t.sub(tmin).sign() > 0
            && self.tc.sign() >= 0
            && self.s.sign() >= 0
            && self.sc.sign() >= 0
    }
}

impl Root<f64> {
    /// How close to a boundary it is: the least of t, 1 − t, s and 1 − s in size.
    fn margin(&self) -> f64 {
        self.t
            .abs()
            .min(self.tc.abs())
            .min(self.s.abs())
            .min(self.sc.abs())
    }
}

// ---- one element ---------------------------------------------------------------------------------

/// Where a ray from z along d meets an element: up to two roots (t along the ray, s along the
/// element), and what the difference step needs.
#[derive(Clone, Debug)]
struct RootsN<N> {
    r: [Option<Root<N>>; 2],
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
            r: [Some(Root::of(t, s)), None],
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
        r[j] = Some(Root::of(t, s));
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

/// Whether a meeting turns the ray ([`Side`]). From the front means, for a line or a lens, d × u > 0
/// (`dn`'s sign: d the ray, u the element's direction a → b); for a curve, the root on which the ray
/// leaves the hollow: root 1, where the curve's quadratic (negative in the hollow) rises through 0.
fn acts(g: &Geom, root: usize, dn: i32) -> bool {
    let front = match g.kind {
        Kind::Line | Kind::Lens => dn > 0,
        Kind::Arc | Kind::Parabola => root == 1,
    };
    match g.side {
        Side::Both => true,
        Side::Front => front,
        Side::Back => !front,
    }
}

/// turn(q, r) − r for a line mirror, as −2i·u·(u × r): no difference of two full values, so it stays
/// exact where r nearly runs along the mirror (where a one-way mirror's side flips).
fn line_rest(u: &V, r: &V) -> V {
    let c = u.cross(r);
    P::new(2.0 * c * u.y, -2.0 * c * u.x)
}

/// A meeting: its root, which element, which of its roots.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit<N> {
    pub r: Root<N>,
    pub elem: usize,
    pub root: usize,
}

/// The first meeting past `tmin`. The element the ray has just left (`last`) has a root at tmin
/// that is no meeting: the one of its roots nearest tmin is passed over.
fn pick<N: Arith>(cands: &[[Option<Root<N>>; 2]], last: Option<usize>, tmin: &N) -> Option<Hit<N>> {
    let mut best: Option<Hit<N>> = None;
    for (i, rs) in cands.iter().enumerate() {
        let skip = if last == Some(i) {
            rs.iter()
                .enumerate()
                .filter_map(|(j, r)| r.as_ref().map(|r| ((r.t.f64() - tmin.f64()).abs(), j)))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, j)| j)
        } else {
            None
        };
        for (j, r) in rs.iter().enumerate() {
            let Some(r) = r else { continue };
            if Some(j) == skip {
                continue;
            }
            if r.inside(tmin) && best.as_ref().is_none_or(|b| r.t.sub(&b.r.t).sign() < 0) {
                best = Some(Hit {
                    r: r.clone(),
                    elem: i,
                    root: j,
                });
            }
        }
    }
    best
}

// ---- the hop ---------------------------------------------------------------------------------

/// One element's roots in a [`Stage`]: up to two, and its `aux` ([`RootsN`]).
pub type StageRoots = ([Option<Root<f64>>; 2], Vec<f64>);

/// One stage of a reference hop: the ray as it stood, what every element made of it, and the
/// meeting it took (none on the last stage), in `f64` for the difference step.
#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    pub z: (f64, f64),
    pub w: (f64, f64),
    pub d: (f64, f64),
    /// Per element.
    pub roots: Vec<StageRoots>,
    /// The meeting taken.
    pub hit: Option<Hit<f64>>,
    /// The budget left, the way flown F and what was left of the hop R, as the stage began.
    pub left: f64,
    pub flown: f64,
    pub rest: f64,
}

/// The hop from z to w: where it ends; with `rec`, each stage of it; with `corners`, each place a
/// meeting turned it.
fn hop<N: Arith>(
    g: &[Geom],
    soft: f64,
    z: &P<N>,
    w: &P<N>,
    mut rec: Option<&mut Vec<Stage>>,
    mut corners: Option<&mut Vec<(f64, f64)>>,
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
                            r.r.clone().map(|o| o.map(|r| r.f64())),
                            r.aux.iter().map(Arith::f64).collect(),
                        )
                    })
                    .collect(),
                hit: hit.as_ref().map(|h| Hit {
                    r: h.r.f64(),
                    elem: h.elem,
                    root: h.root,
                }),
                left: left.f64(),
                flown: flown.f64(),
                rest: rest.f64(),
            });
        }
        let Some(h) = hit else { return w };
        let e = &g[h.elem];
        let q = z.add(&d.scale(&h.r.t));
        let r = w.sub(&q);
        flown = flown.add(&h.r.t.mul(&rest));
        rest = rest.mul(&h.r.tc);
        let f = fade(&flown.div(&flown.add(&rest)), &h.r.s, &h.r.sc, soft);
        flown = flown.mul(&f.of(1.0).sub(&f));
        let used = if f.sub(&left).sign() <= 0 {
            f
        } else {
            left.clone()
        };
        let k = used.mul(&used.of(e.strength));
        if acts(e, h.root, d.cross(&z.c(e.u)).sign()) {
            w = w.add(&turn(e, &q, &r).sub(&r).scale(&k));
            if let Some(c) = corners.as_deref_mut() {
                c.push(q.f64());
            }
        }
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

/// −1, 0 or 1 (a line's or lens's d × u, for [`acts`]).
fn sgn(x: f64) -> i32 {
    Arith::sign(&x)
}

/// A pixel's root, and its differences from the reference's (`dt` `None` where only the pixel has
/// the root).
#[derive(Clone, Copy, Debug)]
struct Px {
    r: Root<f64>,
    dt: Option<f64>,
    ds: f64,
}
type PxRoot = Option<Px>;

/// The pixel's root from the reference's and the differences: t + dt, 1 − t − dt, s + ds, 1 − s − ds.
fn px_of(big: &Root<f64>, dt: f64, ds: f64) -> Px {
    Px {
        r: Root {
            t: big.t + dt,
            s: big.s + ds,
            tc: big.tc - dt,
            sc: big.sc - ds,
        },
        dt: Some(dt),
        ds,
    }
}

/// Every root of the pixel's ray (the stage's plus `dz` at its start, `dd` along it) at one element.
fn droots(g: &Geom, st: &Stage, i: usize, dz: &V, dd: &V) -> [PxRoot; 2] {
    let (rs, aux) = &st.roots[i];
    let (z, d) = (v(st.z), v(st.d));
    let full = d.add(dd);
    if matches!(g.kind, Kind::Line | Kind::Lens) {
        let u = v(g.u);
        let Some(big) = rs[0] else {
            // The reference's ray has no root here (it runs along the element, or has no length: its
            // hop ended ON the element). The pixel's own ray may still meet it: its root directly.
            let zp = z.add(dz);
            let dn = full.cross(&u);
            if dn == 0.0 {
                return [None, None];
            }
            let p = v(g.a).sub(&zp);
            let r = Root::of(p.cross(&u) / dn, p.cross(&full) / (dn * g.len));
            return [
                Some(Px {
                    r,
                    dt: None,
                    ds: 0.0,
                }),
                None,
            ];
        };
        let dd_n = dd.cross(&u);
        let den = aux[0] + dd_n;
        if den == 0.0 {
            return [None, None];
        }
        let dt = (-dz.cross(&u) - big.t * dd_n) / den;
        let ds = ((v(g.a).sub(&z).cross(dd) - dz.cross(&full)) / g.len - big.s * dd_n) / den;
        return [Some(px_of(&big, dt, ds)), None];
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
        let Some(big) = rs[j] else {
            let t = if first {
                (sgf * n_sq - nb) / na
            } else {
                ng / den
            };
            let s = along(g, &v(st.z).add(dz).add(&full.scale(&t)));
            out[j] = Some(Px {
                r: Root::of(t, s),
                dt: None,
                ds: 0.0,
            });
            continue;
        };
        let (t, s) = (big.t, big.s);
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
                // Far round the circle (or behind it): the pixel's own place, and 1 − s from it.
                let own = along(g, &z.add(dz).add(&full.scale(&(t + dt))));
                let mut p = px_of(&big, dt, own - s);
                p.r.sc = 1.0 - own;
                out[j] = Some(p);
                continue;
            } else {
                0.5 * ((dnum - num / den2 * dden) / (den2 + dden)) / g.extra
            }
        } else {
            0.5 * v(g.u).cross(&dq) / g.extra
        };
        out[j] = Some(px_of(&big, dt, ds));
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

/// How far p is from the segment a–b.
fn point_seg(p: &V, a: &V, b: &V) -> f64 {
    let ab = b.sub(a);
    let l2 = ab.abs2();
    let t = if l2 > 0.0 {
        (p.sub(a).dot(&ab) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.sub(&a.add(&ab.scale(&t))).abs2().sqrt()
}

/// How far apart the segments p1–p2 and q1–q2 are: 0 where they cross or touch (or lie on one line).
fn seg_seg(p1: &V, p2: &V, q1: &V, q2: &V) -> f64 {
    let side = |a: &V, b: &V, c: &V| b.sub(a).cross(&c.sub(a));
    let (o1, o2) = (side(p1, p2, q1), side(p1, p2, q2));
    let (o3, o4) = (side(q1, q2, p1), side(q1, q2, p2));
    if o1 * o2 <= 0.0 && o3 * o4 <= 0.0 {
        return 0.0;
    }
    point_seg(p1, q1, q2)
        .min(point_seg(p2, q1, q2))
        .min(point_seg(q1, p1, p2))
        .min(point_seg(q2, p1, p2))
}

/// A lower bound on how far the segment z–w keeps from one element: a line or lens exactly; an arc,
/// from its whole circle; a parabola, from the box its arc fills (across ±half-width, along the axis
/// to half-width²/4f).
fn clearance(g: &Geom, z: &V, w: &V) -> f64 {
    let a = v(g.a);
    let u = v(g.u);
    match g.kind {
        Kind::Line | Kind::Lens => seg_seg(z, w, &a, &a.add(&u.scale(&g.len))),
        Kind::Arc => {
            let near = point_seg(&a, z, w);
            let far = z.sub(&a).abs2().sqrt().max(w.sub(&a).abs2().sqrt());
            if near > g.len {
                near - g.len
            } else if far < g.len {
                g.len - far
            } else {
                0.0
            }
        }
        Kind::Parabola => {
            let n = P::new(-u.y, u.x);
            let depth = g.extra * g.extra / (4.0 * g.len);
            let inside = |p: &V| {
                let q = p.sub(&a);
                let (x, y) = (n.dot(&q), u.dot(&q));
                x.abs() <= g.extra && (0.0..=depth).contains(&y)
            };
            if inside(z) || inside(w) {
                return 0.0;
            }
            let c = |x: f64, y: f64| a.add(&n.scale(&x)).add(&u.scale(&y));
            let k = [
                c(-g.extra, 0.0),
                c(g.extra, 0.0),
                c(g.extra, depth),
                c(-g.extra, depth),
            ];
            (0..4)
                .map(|i| seg_seg(z, w, &k[i], &k[(i + 1) % 4]))
                .fold(f64::INFINITY, f64::min)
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
    let mut own: Option<Hit<f64>> = None;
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
                let cands: Vec<[Option<Root<f64>>; 2]> =
                    px.iter().map(|rs| rs.map(|p| p.map(|p| p.r))).collect();
                pick(&cands, last, &tmin)
            } else {
                None
            };
            fresh = false;
        }
        let (flown, rest, left) = (st.flown, st.rest, st.left);
        if own.is_none() && st.hit.is_none() {
            return dw;
        }
        let f1p = own.map(|o| flown + dflown + o.r.t * (rest + drest));
        let wp = own.map(|o| {
            fade(
                &(f1p.unwrap() / (flown + dflown + rest + drest)),
                &o.r.s,
                &o.r.sc,
                soft,
            )
        });
        let f1r = st.hit.map(|h| flown + h.r.t * rest);
        let xr = f1r.map(|f| f / (flown + rest));
        let wr = st.hit.map(|h| fade(&xr.unwrap(), &h.r.s, &h.r.sc, soft));
        let joint = match (own, st.hit) {
            (Some(o), Some(h)) => {
                o.elem == h.elem
                    && o.root == h.root
                    && matches!(px[o.elem][o.root], Some(Px { dt: Some(_), .. }))
            }
            _ => false,
        };
        if joint {
            let h = st.hit.unwrap();
            let (big, i) = (h.r, h.elem);
            let (big_t, big_s) = (big.t, big.s);
            let Some(Px {
                r: p,
                dt: Some(dt),
                ds,
            }) = px[i][h.root]
            else {
                unreachable!()
            };
            let s = p.s;
            let e = &g[i];
            let (z, d) = (v(st.z), v(st.d));
            let full = d.add(&dd);
            let q = z.add(&d.scale(&big_t));
            let dq = dz.add(&dd.scale(&big_t)).add(&full.scale(&dt));
            // The rest of the reference's hop as D (1 − T), not W − Q: exactly 0 where its hop ends on
            // the element, where W − Q would be rounding noise against the pixel's own small rest.
            let (r, dr) = (d.scale(&big.tc), dw.sub(&dq));
            let df1 = dflown + drest * big_t + dt * (rest + drest);
            let (wr, xr, f1r) = (wr.unwrap(), xr.unwrap(), f1r.unwrap());
            let dfade = if soft == 0.0 {
                0.0
            } else {
                let dm_all = dflown + drest;
                let dx = (df1 - xr * dm_all) / (flown + rest + dm_all);
                let (a, da) = (ramp(&(xr / soft)), dramp(xr / soft, dx / soft));
                let hh = 2.0 / soft;
                let m = near_end(&big_s, &big.sc);
                let dm = if (big_s < 0.5) == (s < 0.5) {
                    if big_s < 0.5 {
                        ds
                    } else {
                        -ds
                    }
                } else {
                    near_end(&s, &p.sc) - m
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
            // Which of them turns: the same for a curve (the same root), for a line or lens by the
            // side each ray comes from, which differ only where the reference's nearly runs along it.
            let line = matches!(e.kind, Kind::Line | Kind::Lens);
            let dn_r = st.roots[i].1[0];
            let g_r = acts(e, h.root, if line { sgn(dn_r) } else { 0 });
            let g_p = if line {
                acts(e, h.root, sgn(dn_r + dd.cross(&v(e.u))))
            } else {
                g_r
            };
            let k = e.strength;
            match (g_r, g_p) {
                (true, true) => {
                    let ee = turn(e, &q, &r).sub(&r);
                    let de = dturn(e, &q, &r, &dq, &dr).sub(&dr);
                    dw = dw.add(&de.scale(&(used * k)).add(&ee.add(&de).scale(&(dused * k))));
                }
                (false, true) => {
                    // The pixel's whole turn: the reference's ray passed.
                    let rp = r.add(&dr);
                    let ep = if e.kind == Kind::Line {
                        line_rest(&v(e.u), &rp)
                    } else {
                        turn(e, &q.add(&dq), &rp).sub(&rp)
                    };
                    dw = dw.add(&ep.scale(&((used + dused) * k)));
                }
                (true, false) => {
                    // The reference's whole turn, less: the pixel's ray passed.
                    let er = if e.kind == Kind::Line {
                        line_rest(&v(e.u), &r)
                    } else {
                        turn(e, &q, &r).sub(&r)
                    };
                    dw = dw.sub(&er.scale(&(used * k)));
                }
                (false, false) => {}
            }
            dz = dq;
            dflown = df1 * (1.0 - wr) - dfade * (f1r + df1);
            drest = drest * big.tc - dt * (rest + drest);
            (last, j, fresh, tmin, met) = (Some(i), j + 1, true, 0.0, met + 1);
            dleft -= dused;
        } else if st.hit.is_none() || (own.is_some() && wp.unwrap() <= wr.unwrap()) {
            let o = own.unwrap();
            let (t, i) = (o.r.t, o.elem);
            let e = &g[i];
            let full = v(st.d).add(&dd);
            let rest_t = o.r.tc;
            let used = wp.unwrap().min(left + dleft);
            if rest_t > 0.0 && acts(e, o.root, sgn(full.cross(&v(e.u)))) {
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
            let h = st.hit.unwrap();
            let (big_t, i) = (h.r.t, h.elem);
            let e = &g[i];
            let rest_t = h.r.tc;
            let used = wr.unwrap().min(left);
            let d = v(st.d);
            let r = d.scale(&rest_t);
            if acts(e, h.root, sgn(st.roots[i].1[0])) {
                dw = dw.sub(
                    &turn(e, &v(st.z).add(&d.scale(&big_t)), &r)
                        .sub(&r)
                        .scale(&(used * e.strength)),
                );
            }
            dz = dz.add(&dd.scale(&big_t));
            dflown += drest * big_t + wr.unwrap() * f1r.unwrap();
            drest *= rest_t;
            j += 1;
            dleft += used;
            if rest_t > 0.0 {
                tmin = (tmin - big_t) / rest_t;
                // On the reference's ray from its meeting: t' = (t − T)/(1 − T), so 1 − t' = (1 − t)/(1 − T).
                own = own.map(|mut o| {
                    o.r.t = (o.r.t - big_t) / rest_t;
                    o.r.tc /= rest_t;
                    o
                });
            }
        }
    }
    dw
}

#[cfg(test)]
#[path = "../tests/unit/optics/tests.rs"]
mod tests;
