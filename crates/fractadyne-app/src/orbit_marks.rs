//! A tour's orbits: how a keyframe asks for them ([`OrbitLook`]) and what they are drawn with, the same
//! marks in live playback and in rendered frames (design/masses.md §20; the user, 2026-12-13: "can we
//! add some views of the orbits themselves getting warped by the masses?").
//!
//! A path joins each step of an orbit to the next, thick and warm where it starts and thin where it has
//! got to, as the window's own overlay draws the orbit under the cursor. Dots mark only where each step
//! lands: an orbit that circles for ever (a Siegel disk's) lands all along a closed curve, which lines
//! between its steps would cover. Several orbits at once each have a color. Behind either, the same
//! orbits without the masses can show faint and gray, so what the masses do to them can be seen. A step
//! a mirror or lens turned bends where it met it (design/optics.md step 7).

use crate::mass_markers::tour_scale;
use crate::FractadyneApp;
use eframe::egui;
use fractadyne_core::Viewport;

/// An orbit's points, in the plane or in a viewport's pixels.
pub(crate) type Points = Vec<(f64, f64)>;
/// An orbit's points and each step's corners, where mirrors and lenses turned it (empty without them:
/// `Masses::orbit_path`).
pub(crate) type Path = (Points, Vec<Points>);

/// The polyline `l` cut at `part` of its length (0 to 1): a line's own way, `a + (b − a)·part`, so a
/// step with no corner is cut as it always was.
fn cut(l: &mut Points, part: f64) {
    if l.len() == 2 {
        let (a, b) = (l[0], l[1]);
        l[1] = (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part);
        return;
    }
    let len = |a: (f64, f64), b: (f64, f64)| (b.0 - a.0).hypot(b.1 - a.1);
    let total: f64 = l.windows(2).map(|s| len(s[0], s[1])).sum();
    let mut left = total * part;
    for k in 0..l.len() - 1 {
        let (a, b) = (l[k], l[k + 1]);
        let seg = len(a, b);
        if left <= seg {
            let f = if seg > 0.0 { left / seg } else { 0.0 };
            l.truncate(k + 1);
            l.push((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f));
            return;
        }
        left -= seg;
    }
}
/// A point's orbit, that many steps of it.
type OrbitOf<'a> = &'a dyn Fn((f64, f64), usize) -> Points;

/// The most steps of an orbit a tour draws, and the most orbits at once.
pub(crate) const STEPS_MAX: f64 = 4000.0;
pub(crate) const COUNT_MAX: u32 = 64;
/// The steps drawn until a keyframe says.
const STEPS_DEFAULT: f64 = 96.0;
/// An orbit is drawn until it is this far out, squared (|z| = 4).
const FAR2: f64 = 16.0;

/// Sizes before a tour's scale ([`tour_scale`]), in the window's points: a path's width where it starts
/// and where it has got to, its dots' radius, the gray copy's width, and the radius of [`OrbitLook::dots`].
const PATH_WIDE: f32 = 2.2;
const PATH_THIN: f32 = 0.5;
const PATH_DOT: f32 = 1.9;
const UNBENT_WIDTH: f32 = 0.8;
const DOT_R: f32 = 0.8;
/// How much smaller a path is drawn where several are.
const SEVERAL: f32 = 0.6;

const START: [f32; 3] = [1.0, 0.94, 0.38];
const END: [f32; 3] = [1.0, 0.19, 0.53];
const FIRST: [f32; 3] = [0.25, 0.88, 0.38];
const TIP: [f32; 3] = [1.0, 0.31, 0.25];
const GRAY: [f32; 3] = [0.74, 0.78, 0.84];
const WHITE: [f32; 3] = [1.0; 3];

/// How a keyframe's orbit is drawn, and how many are (tour format 10).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OrbitLook {
    /// How many steps of each orbit, a part of one included: the path's last piece is that much of it.
    pub(crate) steps: f64,
    /// How many orbits, for points evenly spaced from the orbit point to `to`.
    pub(crate) count: u32,
    pub(crate) to: Option<(f64, f64)>,
    /// Dots where each step lands, without the path between them.
    pub(crate) dots: bool,
    /// The same orbits without the masses, behind.
    pub(crate) unbent: bool,
}

impl Default for OrbitLook {
    fn default() -> Self {
        OrbitLook { steps: STEPS_DEFAULT, count: 1, to: None, dots: false, unbent: false }
    }
}

impl OrbitLook {
    /// Whether a keyframe asked for anything but the one orbit as it always was.
    pub(crate) fn is_set(&self) -> bool {
        *self != OrbitLook::default()
    }

    /// `ease` of the way to `b`'s: the steps and the last point glide, the rest steps at its keyframe.
    pub(crate) fn toward(&self, b: &OrbitLook, ease: f64) -> OrbitLook {
        OrbitLook {
            steps: self.steps + (b.steps - self.steps) * ease,
            to: match (self.to, b.to) {
                (Some(x), Some(y)) => Some((x.0 + (y.0 - x.0) * ease, x.1 + (y.1 - x.1) * ease)),
                (x, _) => x,
            },
            ..*self
        }
    }

    /// The points whose orbits are drawn, from `point`.
    fn points(&self, point: (f64, f64)) -> Vec<(f64, f64)> {
        match self.to {
            Some(to) if self.count > 1 => (0..self.count)
                .map(|k| {
                    let t = f64::from(k) / f64::from(self.count - 1);
                    (point.0 + (to.0 - point.0) * t, point.1 + (to.1 - point.1) * t)
                })
                .collect(),
            _ => vec![point],
        }
    }
}

/// A piece of a path, in the viewport's pixels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stroke {
    pub(crate) a: (f64, f64),
    pub(crate) b: (f64, f64),
    pub(crate) width: f32,
    pub(crate) rgb: [f32; 3],
    pub(crate) alpha: f32,
}

/// Where a step lands, in the viewport's pixels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Dot {
    pub(crate) at: (f64, f64),
    pub(crate) r: f32,
    pub(crate) rgb: [f32; 3],
    pub(crate) alpha: f32,
}

/// Everything a tour's orbits are drawn with: the strokes in order, then the dots on them.
#[derive(Debug, Default)]
pub(crate) struct OrbitMarks {
    pub(crate) strokes: Vec<Stroke>,
    pub(crate) dots: Vec<Dot>,
}

/// The color of orbit `k` of `n`: round the wheel from red through violet and blue to green.
fn hue(k: usize, n: usize) -> [f32; 3] {
    let a = k as f32 / n as f32 * 5.0;
    [0.0, 2.1, 4.2].map(|o| 0.6 + 0.4 * (a + o).cos())
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// What the orbits of `point` (and the points beside it, [`OrbitLook::count`]) are drawn with over `vp`,
/// at `scale` of the viewport's pixels to one of the window's points. `orbit(point, steps)` gives an
/// orbit as the picture has it, with each step's corners, and `unbent`, where the masses bend it, as
/// it is without them.
pub(crate) fn orbit_marks(
    vp: &Viewport,
    point: (f64, f64),
    look: &OrbitLook,
    scale: f32,
    orbit: impl Fn((f64, f64), usize) -> Path,
    unbent: Option<OrbitOf>,
) -> OrbitMarks {
    let points = look.points(point);
    let whole = look.steps.max(0.0).floor();
    let part = (look.steps - whole).clamp(0.0, 1.0);
    let steps = whole as usize + usize::from(part > 0.0);
    // Where each step lands on the picture, the last one only `part` of the way there.
    let on_picture = |zs: Points| -> Points {
        let cut = part > 0.0 && zs.len() == steps + 1;
        let mut at: Points = zs.iter().map(|&z| vp.pixel_of_f64(z)).collect();
        if cut {
            let n = at.len();
            let (a, b) = (at[n - 2], at[n - 1]);
            at[n - 1] = (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part);
        }
        at
    };
    let mut out = OrbitMarks::default();
    let several = points.len() > 1;
    let k = if several { SEVERAL * scale } else { scale };
    if let Some(unbent) = unbent.filter(|_| look.unbent) {
        for &p in &points {
            let at = on_picture(unbent(p, steps));
            if look.dots {
                out.dots.extend(at.iter().map(|&at| Dot { at, r: DOT_R * scale * 0.8, rgb: GRAY, alpha: 0.3 }));
            } else {
                out.strokes.extend(at.windows(2).map(|s| Stroke {
                    a: s[0],
                    b: s[1],
                    width: UNBENT_WIDTH * scale,
                    rgb: GRAY,
                    alpha: 0.55,
                }));
            }
        }
    }
    for (i, &p) in points.iter().enumerate() {
        let (zs, corners) = orbit(p, steps);
        // Each step's path on the picture, through its corners, the last one cut as the steps say.
        let px = |z: &(f64, f64)| vp.pixel_of_f64(*z);
        let mut paths: Vec<Points> = zs
            .windows(2)
            .enumerate()
            .map(|(j, s)| {
                let mut l = vec![px(&s[0])];
                l.extend(corners.get(j).into_iter().flatten().map(px));
                l.push(px(&s[1]));
                l
            })
            .collect();
        if part > 0.0 && zs.len() == steps + 1 {
            if let Some(l) = paths.last_mut() {
                cut(l, part);
            }
        }
        // Where each step lands (the last where it is cut).
        let at: Points = match paths.last() {
            Some(last) => paths
                .iter()
                .map(|l| l[0])
                .chain(last.last().copied())
                .collect(),
            None => zs.iter().map(px).collect(),
        };
        let own = hue(i, points.len());
        if look.dots {
            out.dots.extend(at.iter().map(|&at| Dot { at, r: DOT_R * scale, rgb: own, alpha: 0.95 }));
            continue;
        }
        let last = (at.len().max(2) - 1) as f32;
        for (j, l) in paths.iter().enumerate() {
            let t = j as f32 / last;
            out.strokes.extend(l.windows(2).map(|s| Stroke {
                a: s[0],
                b: s[1],
                width: (PATH_WIDE + (PATH_THIN - PATH_WIDE) * t) * k,
                rgb: if several { own } else { mix(START, END, t) },
                alpha: 0.92 - 0.45 * t,
            }));
        }
        for (j, &q) in at.iter().enumerate() {
            let t = j as f32 / last;
            let r = PATH_DOT * k * (1.0 - 0.55 * t);
            out.dots.push(Dot { at: q, r, rgb: WHITE, alpha: 0.9 });
        }
        if !several {
            if let (Some(&first), Some(&tip)) = (at.first(), at.last()) {
                out.dots.push(Dot { at: first, r: PATH_DOT * k * 1.6, rgb: FIRST, alpha: 1.0 });
                out.dots.push(Dot { at: tip, r: PATH_DOT * k * 1.4, rgb: TIP, alpha: 1.0 });
            }
        }
    }
    out
}

/// The part of the line from `a` to `b` inside a `w` by `h` picture and `margin` round it (Liang and
/// Barsky), or `None` where none is. An orbit's far steps land millions of pixels off a deep view, past
/// what a painter's `f32` or a walk along the line can take.
fn clipped(a: (f64, f64), b: (f64, f64), (w, h): (f64, f64), margin: f64) -> Option<((f64, f64), (f64, f64))> {
    let d = (b.0 - a.0, b.1 - a.1);
    if !(a.0.is_finite() && a.1.is_finite() && d.0.is_finite() && d.1.is_finite()) {
        return None;
    }
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    let edges = [
        (-d.0, a.0 + margin),
        (d.0, w + margin - a.0),
        (-d.1, a.1 + margin),
        (d.1, h + margin - a.1),
    ];
    for (p, q) in edges {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else if p < 0.0 {
            t0 = t0.max(q / p);
        } else {
            t1 = t1.min(q / p);
        }
    }
    let at = |t: f64| (a.0 + d.0 * t, a.1 + d.1 * t);
    (t0 <= t1).then(|| (at(t0), at(t1)))
}

impl OrbitMarks {
    /// Into a rendered pane: RGBA as it is displayed (sRGB), `w` by `h`, smooth-edged. The pixel at
    /// column x covers x to x + 1 of the viewport's pixel coordinates.
    pub(crate) fn stamp(&self, px: &mut [f32], w: u32, h: u32) {
        let mut put = |x: i64, y: i64, rgb: [f32; 3], a: f32| {
            if a > 0.0 && x >= 0 && y >= 0 && x < i64::from(w) && y < i64::from(h) {
                let i = (y as usize * w as usize + x as usize) * 4;
                for (c, v) in px[i..i + 3].iter_mut().zip(rgb) {
                    *c += (v - *c) * a;
                }
            }
        };
        for s in &self.strokes {
            // Thinner than a pixel: one pixel wide and that much fainter.
            let half = (s.width * 0.5).max(0.5);
            let faint = (s.width * 0.5 / half).min(1.0);
            let Some((a, b)) = clipped(s.a, s.b, (f64::from(w), f64::from(h)), f64::from(half) + 2.0) else {
                continue;
            };
            let d = (b.0 - a.0, b.1 - a.1);
            let len = d.0.hypot(d.1).max(1.0e-9);
            // Along the longer way, a pixel at a time, the few pixels across the line at each.
            let flat = d.0.abs() >= d.1.abs();
            let (u0, u1, v0, slope) = if flat {
                (a.0, b.0, a.1, d.1 / if d.0 == 0.0 { 1.0 } else { d.0 })
            } else {
                (a.1, b.1, a.0, d.0 / d.1)
            };
            let across = (f64::from(half) + 1.0) * len / d.0.abs().max(d.1.abs()).max(1.0e-9);
            let end = f64::from(half) + 1.0;
            let (lo, hi) = (u0.min(u1) - end, u0.max(u1) + end);
            for u in lo.floor() as i64..=hi.ceil() as i64 {
                let mid = v0 + (u as f64 + 0.5 - u0) * slope;
                for v in (mid - across).floor() as i64..=(mid + across).ceil() as i64 {
                    let (x, y) = if flat { (u, v) } else { (v, u) };
                    let p = (x as f64 + 0.5 - a.0, y as f64 + 0.5 - a.1);
                    let t = ((p.0 * d.0 + p.1 * d.1) / (len * len)).clamp(0.0, 1.0);
                    let off = (p.0 - d.0 * t).hypot(p.1 - d.1 * t) as f32;
                    put(x, y, s.rgb, (half - off + 0.5).clamp(0.0, 1.0) * s.alpha * faint);
                }
            }
        }
        for o in &self.dots {
            let reach = f64::from(o.r) + 1.0;
            let inside = |c: f64, n: u32| c > -reach && c < f64::from(n) + reach;
            if !(inside(o.at.0, w) && inside(o.at.1, h)) {
                continue;
            }
            for y in (o.at.1 - reach).floor() as i64..=(o.at.1 + reach).ceil() as i64 {
                for x in (o.at.0 - reach).floor() as i64..=(o.at.0 + reach).ceil() as i64 {
                    let off = (x as f64 + 0.5 - o.at.0).hypot(y as f64 + 0.5 - o.at.1) as f32;
                    put(x, y, o.rgb, (o.r - off + 0.5).clamp(0.0, 1.0) * o.alpha);
                }
            }
        }
    }

    /// Onto the window, `rect` showing the viewport the marks are for at `ppp` of its pixels a point.
    pub(crate) fn paint(&self, painter: &egui::Painter, rect: egui::Rect, ppp: f64) {
        let size = (f64::from(rect.width()) * ppp, f64::from(rect.height()) * ppp);
        let at = |p: (f64, f64)| rect.min + egui::vec2((p.0 / ppp) as f32, (p.1 / ppp) as f32);
        let color = |rgb: [f32; 3], a: f32| {
            let [r, g, b] = rgb.map(|v| (v * 255.0).round() as u8);
            egui::Color32::from_rgba_unmultiplied(r, g, b, (a * 255.0).round() as u8)
        };
        for s in &self.strokes {
            if let Some((a, b)) = clipped(s.a, s.b, size, f64::from(s.width) + 2.0) {
                let stroke = egui::Stroke::new(s.width / ppp as f32, color(s.rgb, s.alpha));
                painter.line_segment([at(a), at(b)], stroke);
            }
        }
        for o in &self.dots {
            let r = f64::from(o.r);
            if o.at.0 > -r && o.at.1 > -r && o.at.0 < size.0 + r && o.at.1 < size.1 + r {
                painter.circle_filled(at(o.at), o.r / ppp as f32, color(o.rgb, o.alpha));
            }
        }
    }
}

impl FractadyneApp {
    /// The orbit the picture has at `point`, in `f64`: from 0 with the point as c, or, in a Julia view and
    /// for Newton's method, from the point. Bent by `masses` where given; a custom formula steps by its
    /// own text.
    pub(crate) fn orbit_from(
        &self,
        point: (f64, f64),
        is_julia: bool,
        masses: Option<&fractadyne_core::masses::Masses>,
        steps: usize,
        far2: f64,
    ) -> Vec<(f64, f64)> {
        self.orbit_path_from(point, is_julia, masses, steps, far2).0
    }

    /// [`Self::orbit_from`] with each step's corners: where the mirrors and lenses turned it
    /// (`Masses::orbit_path`; none without them).
    pub(crate) fn orbit_path_from(
        &self,
        point: (f64, f64),
        is_julia: bool,
        masses: Option<&fractadyne_core::masses::Masses>,
        steps: usize,
        far2: f64,
    ) -> Path {
        let formula = self.fractal.formula_id();
        let (z0, c) = if is_julia {
            (point, self.julia_c)
        } else if fractadyne_core::formula::caps(formula).convergent {
            (point, (0.0, 0.0))
        } else {
            ((0.0, 0.0), point)
        };
        if let Some(cf) = self.custom.as_ref().filter(|_| self.fractal == crate::FractalKind::Custom) {
            // The core's id-keyed step would fall back to Mandelbrot for id 1000; the IR interpreter
            // iterates the formula itself. Along its slice, at this point: the formula's own orbit, not
            // the one the shader iterates, which a tilted start moves.
            let (start, params) = cf.at(c);
            let z0 = if is_julia { z0 } else { start };
            return (
                fractadyne_core::ir::orbit_points(&cf.formula, z0, c, &params, steps, far2)
                    .unwrap_or_default(),
                Vec::new(),
            );
        }
        match masses {
            Some(m) => m.orbit_path(z0, c, formula, steps, far2),
            None => (
                fractadyne_core::orbit_points(z0, c, formula, steps, far2),
                Vec::new(),
            ),
        }
    }

    /// What a tour's orbits at `point` are drawn with over `vp`, whose picture is `lines` pixels tall.
    fn tour_orbit_marks(&self, vp: &Viewport, is_julia: bool, point: (f64, f64), look: &OrbitLook, lines: f32) -> OrbitMarks {
        let masses = self.masses_now();
        let plain = |p, n| self.orbit_from(p, is_julia, None, n, FAR2);
        let plain: OrbitOf = &plain;
        orbit_marks(
            vp,
            point,
            look,
            tour_scale(lines),
            |p, n| self.orbit_path_from(p, is_julia, masses.as_ref(), n, FAR2),
            masses.as_ref().map(|_| plain),
        )
    }

    /// A tour frame's orbits on its pane showing `vp`: at the orbit point, if it shows one, drawn as it
    /// says.
    pub(crate) fn stamp_tour_orbits(
        &self,
        (point, look): (Option<(f64, f64)>, OrbitLook),
        px: &mut [f32],
        w: u32,
        h: u32,
        vp: &Viewport,
        is_julia: bool,
    ) {
        if let Some(point) = point {
            self.tour_orbit_marks(vp, is_julia, point, &look, h as f32).stamp(px, w, h);
        }
    }

    /// The playing tour's orbits in the window, on the pane `rect`, where its keyframes say how they are
    /// drawn ([`OrbitLook::is_set`]): as its rendered frames have them. Whether it drew them; a tour that
    /// only names a point has the overlay the cursor has ([`Self::draw_orbit`]).
    pub(crate) fn tour_orbits_drawn(&self, painter: &egui::Painter, rect: egui::Rect, ppp: f64) -> bool {
        let look = self.anim.tour_orbit_look;
        let Some(point) = self.anim.tour_orbit.filter(|_| look.is_set()) else {
            return false;
        };
        let is_julia = self.julia_mode && !self.dual;
        self.tour_orbit_marks(&self.viewport, is_julia, point, &look, rect.height() * ppp as f32)
            .paint(painter, rect, ppp);
        true
    }
}

#[cfg(test)]
#[path = "../tests/unit/orbit_marks/tests.rs"]
mod tests;
