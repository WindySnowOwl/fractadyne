//! The mirrors and lenses in the Masses section and on the view (design/optics.md step 6). The rows: up
//! to four elements, each with its two points (a parabola's vertex and focus), its bulge, focal length
//! or half-width, its strength and the side it acts from, and a button that removes it; a menu that
//! adds one of each kind; and their softness, one for all. Each number is a slider and the exact field,
//! as the masses' are: past about 1e16x every bit of a setting is another picture. On the view each
//! element is drawn where it is, a one-way one hatched on the side it lets through (a mirror's back);
//! dragged by its body it moves, by its ends it stretches, and by its third handle it bends (an arc's
//! middle), focuses (a lens's focal point) or widens (a parabola's end).

use super::mass_pick::{self, Pick};
use super::masses_panel::{value_row, MARKER_LOG2_MAG_MAX};
use crate::theme::BRAND_ACCENT;
use crate::FractadyneApp;
use fractadyne_core::optics::{
    Element, Kind, Optics, Shape, Side, BOUNCE_MAX, BOUNCE_MIN, ELEMENTS_MAX, SOFTNESS_DEFAULT,
    SOFTNESS_MAX,
};

/// How near a press must land to an element or one of its handles, in points, to drag it instead of
/// the view.
const REACH: f32 = 9.0;
/// A handle's radius, in points.
const HANDLE_R: f32 = 4.0;
/// An element's line, in points, and the dark edge under it.
const LINE_W: f32 = 1.5;
const EDGE_ALPHA: u8 = 110;
/// A one-way element's hatching: a tick this long every so many points, on the side it lets through.
const HATCH_STEP: f32 = 9.0;
const HATCH_LEN: f32 = 6.0;
/// A lens's arrowheads, in points.
const HEAD: f32 = 7.0;
/// How many pieces a curve is first cut in, and the longest a piece drawn on screen is, in points.
const CURVE_STEPS: usize = 64;
const REFINE: f64 = 6.0;
/// How far beyond a pane its elements are followed, in points (a line's dark edge and its hatching).
const SCREEN_MARGIN: f32 = 24.0;

/// A plane point.
type Pt = (f64, f64);

/// The part of an element a drag holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Grip {
    /// Its body: the whole moves.
    Body,
    /// Its first point (a parabola's vertex).
    A,
    /// Its second point (a parabola's focus).
    B,
    /// Its shape: an arc's middle (the bulge), a lens's focal point, a parabola's end (its half-width).
    Shape,
}

/// An element being dragged.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ElementDrag {
    /// Which element.
    index: usize,
    /// Whether on the dual view's Julia pane.
    julia_pane: bool,
    grip: Grip,
    /// The element as the press found it, and the plane point pressed: the drag moves from these.
    from: Element,
    pressed: Pt,
    /// In a deep view, the element as it shows until the release puts it in place.
    shown: Option<Element>,
}

/// An element's kind.
pub(crate) fn kind_of(e: &Element) -> Kind {
    match e.shape {
        Shape::Line { .. } => Kind::Line,
        Shape::Arc { .. } => Kind::Arc,
        Shape::Parabola { .. } => Kind::Parabola,
        Shape::Lens { .. } => Kind::Lens,
    }
}

/// The kinds, as the Add menu offers them.
const KINDS: [Kind; 4] = [Kind::Line, Kind::Arc, Kind::Parabola, Kind::Lens];

/// A folded mirror's or lens's header line: its two points, as its rows name them.
fn element_summary(e: &Element) -> String {
    use mass_pick::short;
    let ((ax, ay), (bx, by)) = points(e);
    let (ax, ay, bx, by) = (short(ax), short(ay), short(bx), short(by));
    if kind_of(e) == Kind::Parabola {
        tr!(optics_summary_parabola, ax = ax, ay = ay, bx = bx, by = by)
    } else {
        tr!(optics_summary, ax = ax, ay = ay, bx = bx, by = by)
    }
}

/// A kind's name in the panel.
fn kind_name(k: Kind) -> String {
    match k {
        Kind::Line => tr!(optics_kind_line),
        Kind::Arc => tr!(optics_kind_arc),
        Kind::Parabola => tr!(optics_kind_parabola),
        Kind::Lens => tr!(optics_kind_lens),
    }
}

/// A side's name in the panel.
fn side_name(s: Side) -> String {
    match s {
        Side::Both => tr!(optics_side_both),
        Side::Front => tr!(optics_side_front),
        Side::Back => tr!(optics_side_back),
    }
}

/// An element's letter, on the view and in the panel: A to D (the masses are numbered).
pub(crate) fn letter(i: usize) -> String {
    char::from(b'A' + (i.min(25)) as u8).to_string()
}

/// A new element of `kind` beside `list`: where the prototype's pictures had it (design §10 item 5),
/// off the set's edge, at strength 1 acting from both sides; shifted 0.3 for each of its kind there.
pub(crate) fn new_element(kind: Kind, list: &[Element]) -> Element {
    let d = 0.3 * list.iter().filter(|e| kind_of(e) == kind).count() as f64;
    let shape = match kind {
        Kind::Line => Shape::Line {
            ax: -1.05,
            ay: 0.55 - d,
            bx: -0.15,
            by: 0.95 - d,
        },
        Kind::Arc => Shape::Arc {
            ax: -1.09 - d,
            ay: -0.58,
            bx: -1.09 - d,
            by: 0.58,
            bulge: 0.36,
        },
        Kind::Parabola => Shape::Parabola {
            vx: -1.45 - d,
            vy: 0.0,
            fx: -0.95 - d,
            fy: 0.0,
            half: 0.9,
        },
        Kind::Lens => Shape::Lens {
            ax: -0.7 - d,
            ay: -0.6,
            bx: -0.7 - d,
            by: 0.6,
            focal: 0.5,
        },
    };
    Element {
        shape,
        strength: 1.0,
        side: Side::Both,
        bounce: 0.0,
    }
}

/// Its two points: a line's, lens's or arc's ends, a parabola's vertex and focus.
fn points(e: &Element) -> (Pt, Pt) {
    match e.shape {
        Shape::Line { ax, ay, bx, by }
        | Shape::Arc { ax, ay, bx, by, .. }
        | Shape::Lens { ax, ay, bx, by, .. } => ((ax, ay), (bx, by)),
        Shape::Parabola { vx, vy, fx, fy, .. } => ((vx, vy), (fx, fy)),
    }
}

/// `e` with its two points at `a` and `b`, the rest kept.
fn with_points(e: &Element, (ax, ay): Pt, (bx, by): Pt) -> Element {
    let shape = match e.shape {
        Shape::Line { .. } => Shape::Line { ax, ay, bx, by },
        Shape::Arc { bulge, .. } => Shape::Arc {
            ax,
            ay,
            bx,
            by,
            bulge,
        },
        Shape::Lens { focal, .. } => Shape::Lens {
            ax,
            ay,
            bx,
            by,
            focal,
        },
        Shape::Parabola { half, .. } => Shape::Parabola {
            vx: ax,
            vy: ay,
            fx: bx,
            fy: by,
            half,
        },
    };
    Element { shape, ..*e }
}

/// Its third number (a bulge, focal length or half-width; none for a line), and `e` with it at `v`.
fn extra(e: &Element) -> Option<f64> {
    match e.shape {
        Shape::Line { .. } => None,
        Shape::Arc { bulge, .. } => Some(bulge),
        Shape::Lens { focal, .. } => Some(focal),
        Shape::Parabola { half, .. } => Some(half),
    }
}
fn with_extra(e: &Element, v: f64) -> Element {
    let shape = match e.shape {
        Shape::Arc { ax, ay, bx, by, .. } => Shape::Arc {
            ax,
            ay,
            bx,
            by,
            bulge: v,
        },
        Shape::Lens { ax, ay, bx, by, .. } => Shape::Lens {
            ax,
            ay,
            bx,
            by,
            focal: v,
        },
        Shape::Parabola { vx, vy, fx, fy, .. } => Shape::Parabola {
            vx,
            vy,
            fx,
            fy,
            half: v,
        },
        s => s,
    };
    Element { shape, ..*e }
}

/// The point `t` (−1 to 1) of the way along its curve, in the plane: a line's or lens's straight from
/// its first point to its second, an arc's by its angle from its middle, a parabola's across its axis.
pub(crate) fn curve_at(e: &Element, t: f64) -> Pt {
    let g = e.geom();
    match g.kind {
        Kind::Line | Kind::Lens => {
            // Its ends exactly at -1 and 1.
            let ((ax, ay), (bx, by)) = points(e);
            if t <= -1.0 {
                return (ax, ay);
            }
            if t >= 1.0 {
                return (bx, by);
            }
            let f = 0.5 * (t + 1.0);
            (ax + (bx - ax) * f, ay + (by - ay) * f)
        }
        Kind::Arc => {
            // bulge = tan(θ/4) of the angle θ it spans: half of it is 2·atan(bulge).
            let (sn, cs) = (2.0 * g.extra.atan() * t).sin_cos();
            (
                g.a.0 + g.len * (g.u.0 * cs - g.u.1 * sn),
                g.a.1 + g.len * (g.u.0 * sn + g.u.1 * cs),
            )
        }
        Kind::Parabola => {
            let n = (-g.u.1, g.u.0);
            let y = g.extra * t;
            let x = y * y / (4.0 * g.len);
            (g.a.0 + g.u.0 * x + n.0 * y, g.a.1 + g.u.1 * x + n.1 * y)
        }
    }
}

/// The part of the segment `a`–`b` inside the box `(x0, y0, x1, y1)` (Liang and Barsky), in f64: at
/// depth an element's ends lie far beyond what an f32 holds to the pixel.
fn clip(a: Pt, b: Pt, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> Option<(Pt, Pt)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [
        (-dx, a.0 - x0),
        (dx, x1 - a.0),
        (-dy, a.1 - y0),
        (dy, y1 - a.1),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
            continue;
        }
        let r = q / p;
        if p < 0.0 {
            if r > t1 {
                return None;
            }
            t0 = t0.max(r);
        } else {
            if r < t0 {
                return None;
            }
            t1 = t1.min(r);
        }
    }
    Some((
        (a.0 + t0 * dx, a.1 + t0 * dy),
        (a.0 + t1 * dx, a.1 + t1 * dy),
    ))
}

/// How far the segment `a`–`b`'s bounding box keeps from the box: 0 where they overlap. A lower bound on
/// the segment's own distance.
fn box_gap(a: Pt, b: Pt, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> f64 {
    let gx = (x0 - a.0.max(b.0)).max(a.0.min(b.0) - x1).max(0.0);
    let gy = (y0 - a.1.max(b.1)).max(a.1.min(b.1) - y1).max(0.0);
    gx.hypot(gy)
}

/// Its curve on a pane, given where plane points fall on screen (`at`, in f64 points), as screen lines
/// inside `rect` and a margin: a straight element clipped, a curve followed in pieces finer where they
/// near the pane (at depth only a sliver of it is there), each piece no longer than [`REFINE`] points.
fn screen_curve(e: &Element, rect: egui::Rect, at: impl Fn(Pt) -> Pt) -> Vec<Vec<egui::Pos2>> {
    let r = rect.expand(SCREEN_MARGIN);
    let bx = (
        f64::from(r.min.x),
        f64::from(r.min.y),
        f64::from(r.max.x),
        f64::from(r.max.y),
    );
    let s = |t: f64| at(curve_at(e, t));
    let mut pieces: Vec<Vec<egui::Pos2>> = Vec::new();
    let mut cur: Vec<egui::Pos2> = Vec::new();
    let pos = |p: Pt| egui::pos2(p.0 as f32, p.1 as f32);
    let emit =
        |a: Pt, b: Pt, cur: &mut Vec<egui::Pos2>, pieces: &mut Vec<Vec<egui::Pos2>>| match clip(
            a, b, bx,
        ) {
            Some((p, q)) => {
                if cur.last().is_none_or(|l| l.distance(pos(p)) > 0.01) {
                    if cur.len() > 1 {
                        pieces.push(std::mem::take(cur));
                    }
                    cur.clear();
                    cur.push(pos(p));
                }
                cur.push(pos(q));
            }
            None => {
                if cur.len() > 1 {
                    pieces.push(std::mem::take(cur));
                }
                cur.clear();
            }
        };
    if matches!(kind_of(e), Kind::Line | Kind::Lens) {
        emit(s(-1.0), s(1.0), &mut cur, &mut pieces);
    } else {
        let step = 2.0 / CURVE_STEPS as f64;
        let mut stack: Vec<(f64, f64, Pt, Pt, u32)> = (0..CURVE_STEPS)
            .rev()
            .map(|k| {
                let t0 = -1.0 + step * k as f64;
                (t0, t0 + step, s(t0), s(t0 + step), 0)
            })
            .collect();
        while let Some((t0, t1, a, b, depth)) = stack.pop() {
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            if len <= REFINE || depth >= 64 {
                emit(a, b, &mut cur, &mut pieces);
                continue;
            }
            // A piece bends from its chord by less than its length: farther than that, none of it shows.
            if box_gap(a, b, bx) > len {
                emit(a, a, &mut cur, &mut pieces);
                continue;
            }
            let tm = 0.5 * (t0 + t1);
            let m = s(tm);
            stack.push((tm, t1, m, b, depth + 1));
            stack.push((t0, tm, a, m, depth + 1));
        }
    }
    if cur.len() > 1 {
        pieces.push(cur);
    }
    pieces
}

/// Where its third handle is ([`Grip::Shape`]): an arc's middle, a lens's focal point on its front
/// side (behind for a spreading lens), a parabola's end. None for a line.
fn shape_point(e: &Element) -> Option<Pt> {
    let g = e.geom();
    let n = (-g.u.1, g.u.0);
    match e.shape {
        Shape::Line { .. } => None,
        Shape::Arc { .. } => Some((g.a.0 + g.len * g.u.0, g.a.1 + g.len * g.u.1)),
        Shape::Lens { focal, .. } => Some((g.mid.0 + n.0 * focal, g.mid.1 + n.1 * focal)),
        Shape::Parabola { half, .. } => {
            let x = half * half / (4.0 * g.len);
            Some((
                g.a.0 + g.u.0 * x + n.0 * half,
                g.a.1 + g.u.1 * x + n.1 * half,
            ))
        }
    }
}

/// A point its front faces (core `Side`): a line's or lens's left of the way from its first point to
/// its second, a curve's hollow (an arc's center, a parabola's focus).
fn front_point(e: &Element) -> Pt {
    let g = e.geom();
    match g.kind {
        Kind::Line | Kind::Lens => (g.mid.0 - g.u.1 * g.len, g.mid.1 + g.u.0 * g.len),
        Kind::Arc => g.a,
        Kind::Parabola => (g.a.0 + g.u.0 * g.len, g.a.1 + g.u.1 * g.len),
    }
}

/// `e` reshaped by its third handle at `p`: an arc bent through it, a lens focused there (its focal
/// length the distance in front, negative behind), a parabola as wide as it is from the axis.
fn reshaped(e: &Element, p: Pt) -> Element {
    let ((ax, ay), (bx, by)) = points(e);
    let (dx, dy) = (bx - ax, by - ay);
    let l = dx.hypot(dy).max(1e-300);
    let (nx, ny) = (-dy / l, dx / l);
    let (mx, my) = ((ax + bx) * 0.5, (ay + by) * 0.5);
    match e.shape {
        // The middle's distance to the left of the chord is bulge·L/2.
        Shape::Arc { .. } => with_extra(e, 2.0 * ((p.0 - mx) * nx + (p.1 - my) * ny) / l),
        Shape::Lens { .. } => with_extra(e, (p.0 - mx) * nx + (p.1 - my) * ny),
        Shape::Parabola { .. } => with_extra(e, ((p.0 - ax) * nx + (p.1 - ay) * ny).abs()),
        Shape::Line { .. } => *e,
    }
}

/// Where a drag puts the element: `d.from` moved, stretched or reshaped by the pointer's way from the
/// press to `at`; `None` where the arithmetic would refuse it (its two points together).
fn dragged(d: &ElementDrag, at: Pt) -> Option<Element> {
    let e = d.from;
    let (dx, dy) = (at.0 - d.pressed.0, at.1 - d.pressed.1);
    let (a, b) = points(&e);
    let shift = |p: Pt| (p.0 + dx, p.1 + dy);
    let out = match d.grip {
        Grip::Body => with_points(&e, shift(a), shift(b)),
        Grip::A => with_points(&e, shift(a), b),
        Grip::B => with_points(&e, a, shift(b)),
        Grip::Shape => reshaped(&e, shift(shape_point(&e)?)),
    };
    out.held()
}

/// How far `p` is from the segment `a`–`b`, in points.
fn to_segment(p: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let (ap, ab) = (p - a, b - a);
    let t = (ap.dot(ab) / ab.length_sq().max(1.0e-12)).clamp(0.0, 1.0);
    (ap - ab * t).length()
}

/// The lines of the hatching along a screen curve `pts`, on the side away from `front` (`toward`
/// false) or toward it: a tick every [`HATCH_STEP`] points, slanted back along the curve; `k` times
/// as long and as far apart.
fn hatching(pts: &[egui::Pos2], front: egui::Pos2, toward: bool, k: f32) -> Vec<[egui::Pos2; 2]> {
    let mut out = Vec::new();
    let (step, len_tick) = (HATCH_STEP * k, HATCH_LEN * k);
    let mut carry = step * 0.5;
    for s in pts.windows(2) {
        let (a, b) = (s[0], s[1]);
        let seg = b - a;
        let len = seg.length();
        if len <= 0.0 {
            continue;
        }
        let t = seg / len;
        let mut n = egui::vec2(-t.y, t.x);
        if (front - a).dot(n) < 0.0 {
            n = -n;
        }
        if !toward {
            n = -n;
        }
        let mut d = carry;
        while d < len {
            let p = a + t * d;
            out.push([
                p,
                p + (n - t) * (len_tick * std::f32::consts::FRAC_1_SQRT_2),
            ]);
            d += step;
        }
        carry = d - len;
    }
    out
}

/// An element's marker on a pane `rect`, `k` times the window's size, where `at` puts plane points (in
/// f64 points): its curve's pieces, then the lines drawn with them: a one-way element's hatching on the
/// side it lets through, and a lens's arrowheads at its ends (out for one that focuses, in for one that
/// spreads; inside its end handles with `handles`). The live window and a tour's rendered frames
/// ([`crate::mass_markers::stamp_element_markers`]) draw the same.
pub(crate) fn marker_lines(
    e: &Element,
    rect: egui::Rect,
    k: f32,
    at: impl Fn(Pt) -> Pt,
    handles: bool,
) -> (Vec<Vec<egui::Pos2>>, Vec<Vec<egui::Pos2>>) {
    let pieces = screen_curve(e, rect, &at);
    let mut lines = Vec::new();
    if e.side != Side::Both {
        // The front's place, pulled in along its way from the curve so it holds in an f32.
        let fp = at(front_point(e));
        for piece in &pieces {
            let o = piece[0];
            let (dx, dy) = (fp.0 - f64::from(o.x), fp.1 - f64::from(o.y));
            let l = dx.hypot(dy).max(1e-300);
            let front = o + egui::vec2((dx / l * 1e3) as f32, (dy / l * 1e3) as f32);
            for [a, b] in hatching(piece, front, e.side == Side::Back, k) {
                lines.push(vec![a, b]);
            }
        }
    }
    let near = rect.expand(SCREEN_MARGIN * k);
    if let Shape::Lens { focal, .. } = e.shape {
        let (pa, pb) = points(e);
        let (fa, fb) = (at(pa), at(pb));
        let (dx, dy) = (fb.0 - fa.0, fb.1 - fa.1);
        let l = dx.hypot(dy).max(1e-300);
        let along = egui::vec2((dx / l) as f32, (dy / l) as f32);
        for (end, out) in [(fa, -along), (fb, along)] {
            let end = egui::pos2(end.0 as f32, end.1 as f32);
            if !near.contains(end) {
                continue;
            }
            let side = egui::vec2(-out.y, out.x) * (HEAD * 0.55 * k);
            let end = end - out * (if handles { HANDLE_R + 2.0 } else { 0.0 } * k);
            let (tip, back) = if focal > 0.0 {
                (end, end - out * HEAD * k)
            } else {
                (end - out * HEAD * k, end)
            };
            lines.push(vec![back + side, tip, back - side]);
        }
    }
    (pieces, lines)
}

/// How much of an element's marker shows by its strength: a weak one fades, as a weak mass's does;
/// one of strength 0 is a faint outline.
pub(crate) fn marker_alpha(e: &Element) -> f32 {
    (0.35 + 0.65 * e.strength.abs().min(1.0)) as f32
}

impl FractadyneApp {
    /// The mirrors and lenses now (none: the default softness).
    pub(crate) fn optics_now(&self) -> Optics {
        self.masses
            .as_ref()
            .map(|m| m.optics().clone())
            .unwrap_or_default()
    }

    /// Put `optics` in place of the mirrors and lenses, the masses kept (elements without masses ride
    /// on masses of an empty list; with neither, none).
    pub(crate) fn set_optics(&mut self, optics: Optics) {
        self.masses = crate::masses_text::with_elements(self.masses.take(), &optics);
    }

    /// The mirrors' and lenses' rows in the Masses section (design/optics.md step 6). A change
    /// replaces them whole (`Optics::new` holds each to what the arithmetic takes; one it would drop,
    /// its points put together, keeps its old place).
    pub(crate) fn optics_rows(&mut self, ui: &mut egui::Ui) {
        let o = self.optics_now();
        let mut list = o.list().to_vec();
        let mut soft = o.softness();
        let was = (list.clone(), soft);
        ui.add_space(6.0);
        ui.label(egui::RichText::new(tr!(optics_heading)).strong())
            .on_hover_text(tr!(optics_heading_hover));
        if list.is_empty() {
            ui.label(egui::RichText::new(tr!(optics_none)).small().weak());
        }
        let mut remove = None;
        // One mass or mirror open at a time (stage B8, `mass_pick`), as the masses' rows above.
        let masses = self.masses.as_ref().map_or(0, |m| m.list().len());
        let sel = mass_pick::in_range(self.masses_selected, masses, list.len());
        let mut pick = sel;
        for (i, e) in list.iter_mut().enumerate() {
            let kind = kind_of(e);
            let open = sel == Some(Pick::Element(i));
            let summary = element_summary(e);
            let head = ui.horizontal_wrapped(|ui| {
                let name = tr!(optics_element, kind = kind_name(kind), letter = letter(i));
                let (clicked, name) = mass_pick::fold_head(ui, open, &name);
                egui::ComboBox::from_id_salt(("optics_side", i))
                    .selected_text(side_name(e.side))
                    .show_ui(ui, |ui| {
                        for s in [Side::Both, Side::Front, Side::Back] {
                            ui.selectable_value(&mut e.side, s, side_name(s));
                        }
                    })
                    .response
                    .on_hover_text(tr!(optics_side_hover));
                if ui
                    .small_button(crate::icons::DELETE)
                    .on_hover_text(tr!(optics_remove_hover))
                    .clicked()
                {
                    remove = Some(i);
                }
                if !open {
                    mass_pick::summary_label(ui, summary);
                }
                (clicked, name)
            });
            let (clicked, name) = head.inner;
            if clicked {
                pick = mass_pick::toggled(pick, Pick::Element(i));
            }
            if let Some(r) = self.perf.layout.element_heads.get_mut(i) {
                *r = ui.clip_rect().contains_rect(name.rect).then_some(name.rect);
            }
            if !open {
                continue;
            }
            self.reveal_mark(ui, crate::i18n::id::optics_element, &name);
            self.perf.layout.masses_rows = Some(Pick::Element(i));
            let id = |k: &str| egui::Id::new(("element_value", i, k.to_string()));
            let fresh = new_element(kind, &[]);
            let ((a0, a1), (b0, b1)) = points(e);
            let ((da0, da1), (db0, db1)) = points(&fresh);
            let (names, hover) = if kind == Kind::Parabola {
                (
                    [
                        tr!(optics_vertex_x),
                        tr!(optics_vertex_y),
                        tr!(optics_focus_x),
                        tr!(optics_focus_y),
                    ],
                    tr!(optics_parabola_hover),
                )
            } else {
                (
                    [
                        tr!(optics_from_x),
                        tr!(optics_from_y),
                        tr!(optics_to_x),
                        tr!(optics_to_y),
                    ],
                    tr!(optics_ends_hover),
                )
            };
            let mut v = [a0, a1, b0, b1];
            for (k, (name, (val, default))) in names
                .iter()
                .zip(v.iter_mut().zip([da0, da1, db0, db1]))
                .enumerate()
            {
                *val = value_row(
                    ui,
                    name,
                    &hover,
                    id(&format!("p{k}")),
                    *val,
                    -2.0..=2.0,
                    default,
                    false,
                );
            }
            *e = with_points(e, (v[0], v[1]), (v[2], v[3]));
            if let (Some(x), Some(default)) = (extra(e), extra(&fresh)) {
                let (name, hover, range, log) = match kind {
                    Kind::Arc => (
                        tr!(optics_bulge),
                        tr!(optics_bulge_hover),
                        -4.0..=4.0,
                        false,
                    ),
                    Kind::Lens => (
                        tr!(optics_focal),
                        tr!(optics_focal_hover),
                        -2.0..=2.0,
                        false,
                    ),
                    _ => (tr!(optics_half), tr!(optics_half_hover), 0.01..=2.0, true),
                };
                let x = value_row(ui, &name, &hover, id("extra"), x, range, default, log);
                *e = with_extra(e, x);
            }
            e.strength = value_row(
                ui,
                &tr!(optics_strength),
                &tr!(optics_strength_hover),
                id("strength"),
                e.strength,
                0.0..=1.0,
                1.0,
                false,
            );
            // A mirror's bounce (the user, 2026-12-15); a lens has none.
            if kind != Kind::Lens {
                e.bounce = value_row(
                    ui,
                    &tr!(optics_bounce),
                    &tr!(optics_bounce_hover),
                    id("bounce"),
                    e.bounce,
                    BOUNCE_MIN..=BOUNCE_MAX,
                    0.0,
                    false,
                );
            }
        }
        if let Some(i) = remove {
            list.remove(i);
            pick = mass_pick::after_remove(pick, Pick::Element(i));
        }
        let full = list.len() >= ELEMENTS_MAX;
        ui.add_enabled_ui(!full, |ui| {
            ui.menu_button(
                format!("{}  {}", crate::icons::ADD, tr!(optics_add)),
                |ui| {
                    for k in KINDS {
                        if ui.button(kind_name(k)).clicked() {
                            list.push(new_element(k, &list));
                            // A new one opens, to be set.
                            pick = Some(Pick::Element(list.len() - 1));
                            ui.close_menu();
                        }
                    }
                },
            )
            .response
            .on_hover_text(tr!(optics_add_hover))
            .on_disabled_hover_text(tr!(optics_add_full));
        });
        self.masses_selected = pick;
        if !list.is_empty() {
            let s = value_row(
                ui,
                &tr!(optics_softness),
                &tr!(optics_softness_hover),
                egui::Id::new("optics_softness"),
                soft,
                0.0..=SOFTNESS_MAX,
                SOFTNESS_DEFAULT,
                false,
            );
            if s.is_finite() {
                soft = s.clamp(0.0, SOFTNESS_MAX);
            }
        }
        // Compared by bits: a value typed equal to the one shown is no change.
        let bits = |l: &[Element], s: f64| {
            let mut b: Vec<u64> = l
                .iter()
                .flat_map(|e| {
                    let ((a0, a1), (b0, b1)) = points(e);
                    [
                        a0,
                        a1,
                        b0,
                        b1,
                        extra(e).unwrap_or(0.0),
                        e.strength,
                        e.bounce,
                    ]
                })
                .map(f64::to_bits)
                .collect();
            b.extend(l.iter().map(|e| u64::from(e.side.index())));
            b.extend(l.iter().map(|e| kind_of(e) as u64));
            b.push(s.to_bits());
            b
        };
        if bits(&list, soft) != bits(&was.0, was.1) {
            // One the arithmetic would drop (its two points together) keeps what it was.
            let held: Vec<Element> = list
                .iter()
                .enumerate()
                .filter_map(|(i, e)| e.held().or_else(|| was.0.get(i).copied()))
                .collect();
            self.set_optics(Optics::new(held, soft));
        }
    }

    /// Whether a pane has element markers to show: a family that takes them, some, the pane shallower
    /// than the masses' markers' depth, and no tour playing (a tour draws its own).
    fn element_markers_fit(&self, julia_pane: bool) -> bool {
        self.fractal.takes_masses()
            && self
                .masses
                .as_ref()
                .is_some_and(|m| !m.optics().list().is_empty())
            && self.marker_viewport(julia_pane).log2_magnification() < MARKER_LOG2_MAG_MAX
    }

    /// Whether a pane's element markers are there to look at, drag and click: not while a tour plays,
    /// which draws its own.
    pub(crate) fn element_markers_shown(&self, julia_pane: bool) -> bool {
        self.element_markers_fit(julia_pane) && !self.tour_playing()
    }

    /// The elements as they show: the one being dragged in a deep view where the drag holds it.
    fn elements_shown(&self) -> Vec<Element> {
        let mut list = self.optics_now().list().to_vec();
        if let Some(ElementDrag {
            index,
            shown: Some(e),
            ..
        }) = self.pointer.element_drag
        {
            if let Some(slot) = list.get_mut(index) {
                *slot = e;
            }
        }
        list
    }

    /// Where plane point `at` falls on a pane, in points, in f64 ([`screen_curve`]).
    fn screen_f64(&self, rect: egui::Rect, ppp: f64, julia_pane: bool, at: Pt) -> Pt {
        let (px, py) = self.marker_viewport(julia_pane).pixel_of_f64(at);
        (
            f64::from(rect.min.x) + px / ppp,
            f64::from(rect.min.y) + py / ppp,
        )
    }

    /// The element part within [`REACH`] of `p`: a handle before a body, the nearest.
    pub(crate) fn element_at(
        &self,
        rect: egui::Rect,
        ppp: f64,
        p: egui::Pos2,
        julia_pane: bool,
    ) -> Option<(usize, Grip)> {
        let scr = |q: Pt| self.marker_screen(rect, ppp, julia_pane, q);
        let list = self.elements_shown();
        let mut best: Option<(usize, Grip, f32)> = None;
        for (i, e) in list.iter().enumerate() {
            let (a, b) = points(e);
            let mut grips = vec![(Grip::A, scr(a)), (Grip::B, scr(b))];
            if let Some(s) = shape_point(e) {
                grips.push((Grip::Shape, scr(s)));
            }
            for (g, q) in grips {
                let d = q.distance(p);
                if d <= REACH && best.is_none_or(|b| d < b.2) {
                    best = Some((i, g, d));
                }
            }
        }
        if let Some((i, g, _)) = best {
            return Some((i, g));
        }
        list.iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let pieces = screen_curve(e, rect, |q| self.screen_f64(rect, ppp, julia_pane, q));
                let d = pieces
                    .iter()
                    .flat_map(|l| l.windows(2))
                    .map(|s| to_segment(p, s[0], s[1]))
                    .fold(f32::INFINITY, f32::min);
                (d <= REACH).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| (i, Grip::Body))
    }

    /// A press on an element or one of its handles drags it, not the pane (design/optics.md step 6), as
    /// a mass's marker does. Returns whether an element is being dragged on this pane this frame. In
    /// direct arithmetic the picture follows; deeper, where a changed element needs a new reference
    /// orbit, the marker moves and the element takes its place on the release.
    pub(crate) fn element_marker_drag(
        &mut self,
        response: &egui::Response,
        rect: egui::Rect,
        ppp: f64,
        ctx: &egui::Context,
        julia_pane: bool,
    ) -> bool {
        let on_this_pane = |d: &ElementDrag| d.julia_pane == julia_pane;
        if !self.element_markers_shown(julia_pane) {
            if self.pointer.element_drag.is_some_and(|d| on_this_pane(&d)) {
                self.pointer.element_drag = None;
            }
            return false;
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            let press = ctx.input(|i| i.pointer.press_origin());
            if let Some((p, (index, grip))) =
                press.and_then(|p| self.element_at(rect, ppp, p, julia_pane).map(|h| (p, h)))
            {
                if let Some(from) = self.optics_now().list().get(index).copied() {
                    self.pointer.element_drag = Some(ElementDrag {
                        index,
                        julia_pane,
                        grip,
                        from,
                        pressed: self.marker_plane(rect, ppp, julia_pane, p),
                        shown: None,
                    });
                }
            }
        }
        let Some(drag) = self.pointer.element_drag.filter(on_this_pane) else {
            if response
                .hover_pos()
                .is_some_and(|p| self.element_at(rect, ppp, p, julia_pane).is_some())
            {
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            }
            return false;
        };
        let vp = self.marker_viewport(julia_pane);
        let julia = julia_pane || (!self.dual && self.julia_mode);
        let deep = !self
            .live_render_mode(self.fractal, julia, vp.magnification())
            .is_direct();
        if response.dragged_by(egui::PointerButton::Primary) {
            if let Some(p) = response.interact_pointer_pos() {
                let at = self.marker_plane(rect, ppp, julia_pane, p);
                if let Some(e) = dragged(&drag, at) {
                    if deep {
                        self.pointer.element_drag = Some(ElementDrag {
                            shown: Some(e),
                            ..drag
                        });
                    } else {
                        self.put_element(drag.index, e);
                    }
                }
            }
        }
        if response.drag_stopped() || !ctx.input(|inp| inp.pointer.primary_down()) {
            if let Some(ElementDrag {
                index,
                shown: Some(e),
                ..
            }) = self.pointer.element_drag
            {
                self.put_element(index, e);
            }
            self.pointer.element_drag = None;
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        true
    }

    /// Whether any of element `i` is inside a pane.
    pub(crate) fn element_marker_in_view(&self, i: usize, julia_pane: bool) -> bool {
        let pane = self.pane_px(julia_pane);
        self.element_markers_shown(julia_pane)
            && self.elements_shown().get(i).is_some_and(|e| {
                screen_curve(e, pane, |q| self.screen_f64(pane, 1.0, julia_pane, q))
                    .iter()
                    .flat_map(|l| l.windows(2))
                    .any(|s| egui::Rect::from_two_pos(s[0], s[1]).intersects(pane))
            })
    }

    /// Take element `i` out, keeping the rest and the softness.
    pub(crate) fn remove_element(&mut self, i: usize) {
        let o = self.optics_now();
        let mut list = o.list().to_vec();
        if i < list.len() {
            list.remove(i);
            self.set_optics(Optics::new(list, o.softness()));
        }
    }

    /// Put element `i` as `e`, keeping the rest and the softness.
    fn put_element(&mut self, i: usize, e: Element) {
        let o = self.optics_now();
        let mut list = o.list().to_vec();
        if let Some(slot) = list.get_mut(i) {
            *slot = e;
            self.set_optics(Optics::new(list, o.softness()));
        }
    }

    /// Draw the elements on `painter` (a pane's `rect`), under the masses' markers: each one's line on a
    /// dark edge, hatched on the side a one-way one lets through, a lens with arrowheads (out for one
    /// that focuses, in for one that spreads), its handles and its letter; the selected one, and the one
    /// under the pointer or being dragged, in the accent color (the selected one with a white edge). While a tour plays, with its markers on, the elements alone,
    /// larger and without handles, as its rendered frames have them.
    pub(crate) fn draw_element_markers(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        ppp: f64,
        hover: Option<egui::Pos2>,
        julia_pane: bool,
    ) {
        if !self.element_markers_fit(julia_pane) {
            return;
        }
        let tour = self.tour_playing();
        if tour && !self.mass_play.tour_markers {
            return;
        }
        let k = if tour {
            crate::mass_markers::tour_scale(rect.height())
        } else {
            1.0
        };
        let hot = if tour {
            None
        } else {
            self.pointer
                .element_drag
                .filter(|d| d.julia_pane == julia_pane)
                .map(|d| d.index)
                .or_else(|| {
                    hover
                        .and_then(|p| self.element_at(rect, ppp, p, julia_pane))
                        .map(|h| h.0)
                })
        };
        let dark = egui::Stroke::new(
            (LINE_W + 2.0) * k,
            egui::Color32::from_black_alpha(EDGE_ALPHA),
        );
        let list = if tour {
            self.optics_now().list().to_vec()
        } else {
            self.elements_shown()
        };
        for (i, e) in list.iter().enumerate() {
            let selected = !tour && self.masses_selected == Some(Pick::Element(i));
            let white = egui::Color32::WHITE.gamma_multiply(marker_alpha(e));
            let col = if hot == Some(i) || selected {
                BRAND_ACCENT
            } else {
                egui::Color32::WHITE
            };
            let col = col.gamma_multiply(marker_alpha(e));
            let stroke = egui::Stroke::new(LINE_W * k, col);
            let (pieces, extra) = marker_lines(
                e,
                rect,
                k,
                |q| self.screen_f64(rect, ppp, julia_pane, q),
                !tour,
            );
            let lines: Vec<Vec<egui::Pos2>> = pieces.iter().cloned().chain(extra).collect();
            let near = rect.expand(SCREEN_MARGIN);
            let shown = |q: Pt| {
                let p = egui::pos2(q.0 as f32, q.1 as f32);
                near.contains(p).then_some(p)
            };
            // The selected one's on a white edge too: the accent color alone is lost on a picture of its
            // own color (Ember's).
            let edge = if selected { 2.0 } else { 0.0 };
            for l in &lines {
                painter.add(egui::Shape::line(l.clone(), egui::Stroke::new(dark.width + edge, dark.color)));
            }
            if selected {
                for l in &lines {
                    painter.add(egui::Shape::line(l.clone(), egui::Stroke::new(LINE_W + edge, white)));
                }
            }
            for l in lines {
                painter.add(egui::Shape::line(l, stroke));
            }
            if tour {
                continue;
            }
            let (a, b) = points(e);
            let at = |q: Pt| shown(self.screen_f64(rect, ppp, julia_pane, q));
            for q in [at(a), at(b)].into_iter().flatten() {
                painter.circle_filled(
                    q,
                    HANDLE_R + 1.0 + edge / 2.0,
                    egui::Color32::from_black_alpha(EDGE_ALPHA),
                );
                if selected {
                    painter.circle_stroke(q, HANDLE_R, egui::Stroke::new(1.0 + edge, white));
                }
                painter.circle_stroke(q, HANDLE_R, egui::Stroke::new(1.0_f32, col));
            }
            if let Some(q) = shape_point(e).and_then(at) {
                if selected {
                    painter.circle_filled(q, HANDLE_R + edge / 2.0, white);
                }
                painter.circle_filled(q, HANDLE_R, col);
            }
            // Beside the middle of the longest piece showing.
            let Some(piece) = pieces.iter().max_by(|p, q| {
                let len =
                    |l: &Vec<egui::Pos2>| l.windows(2).map(|s| s[0].distance(s[1])).sum::<f32>();
                len(p).total_cmp(&len(q))
            }) else {
                continue;
            };
            let label_at = if piece.len() == 2 {
                piece[0] + (piece[1] - piece[0]) * 0.5
            } else {
                piece[piece.len() / 2]
            };
            painter.text(
                label_at + egui::vec2(6.0, -6.0),
                egui::Align2::LEFT_BOTTOM,
                letter(i),
                egui::FontId::proportional(11.0),
                if selected { white } else { col },
            );
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ui/optics_panel/tests.rs"]
mod tests;
