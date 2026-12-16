//! The shape of a mass's marker and of the distortion grid, and drawing both into a tour's frames
//! (design/masses.md §19 items 4 and 5; the user, 2026-12-13: "can you add a marker that identifies the
//! locations of the masses", "can you also add the mesh overlay for rendering"). The window's
//! markers ([`crate::ui::masses_panel`]) and a tour's share the shape: a ring at the mass, a plus in it
//! for a pull or a minus for a push, round it an arc that turns the way a swirl does, and four arrows
//! along the force, longer for a stronger mass (§20 item 6; the user, 2026-12-14: "can we have a visual
//! indicator of the strength of the push and pull"). A tour shows
//! them from a keyframe's `mass_markers = true` on, live and rendered, without the window's handles
//! (the velocity arrows, the numbers and the trails are for working with the masses), and the grid at
//! a keyframe's `mass_grid` strength.

use crate::mass_motion::{grid_point, TrailLook, TrailPalette};
use eframe::egui;
use fractadyne_core::masses::{Mass, Masses, PULL_MAX};
use fractadyne_core::Viewport;

/// The window's marker: the ring's radius, in points.
pub(crate) const MARKER_R: f32 = 8.0;
/// The lines' width, in points.
pub(crate) const MARKER_LINE: f32 = 1.5;
/// How much the dark disc behind a marker takes of the picture, and the dark edge along its arrows.
const DISC_DIM: f32 = 0.45;
/// The same for the window's painter: black at this alpha.
pub(crate) const DISC_ALPHA: u8 = 110;
/// The force's arrows, in points: how far from the mass they start (clear of a swirl's arc and its
/// head), how long one is at the slider's end ([`PULL_MAX`]), the longest there is, its head's length
/// and half width, and the dark edge on either side of its line.
const ARROW_FROM: f32 = 17.0;
const ARROW_LEN: f32 = 60.0;
const ARROW_HEAD: f32 = 5.0;
const ARROW_HALF: f32 = 3.5;
pub(crate) const ARROW_EDGE: f32 = 1.5;
/// A tour's markers against the window's, on a frame 1080 lines tall: a film is watched from further
/// off than a window is worked in.
const TOUR_SCALE: f32 = 2.0;
/// The strength (pull and swirl together) from which a tour's marker shows in full; a weaker mass's
/// is fainter, and one that does nothing has none, so a mass whose pull glides up from 0 fades in. As
/// weak as 0.002, which leaves the set alone but winds a Siegel disk's rings up: the arrows say how
/// strong a mass is, and one that does something has them to see.
const TOUR_FULL_AT: f64 = 0.002;
/// How fast it fades in: this power of the strength's share.
const TOUR_FADE: f64 = 0.4;

/// The window's distortion grid: its cell at most, in points (a power of two in plane units at most
/// this), and how far apart its lines' points are.
pub(crate) const GRID_CELL: f64 = 48.0;
pub(crate) const GRID_STEP: f64 = 6.0;
/// How white the window's grid lines are, of 255.
pub(crate) const GRID_ALPHA: u8 = 90;
/// A tour's grid, before its scale ([`tour_scale`]): the cell at most, the lines' points and width.
const TOUR_GRID_CELL: f64 = 64.0;
const TOUR_GRID_STEP: f64 = 3.0;
pub(crate) const TOUR_GRID_LINE: f32 = 0.75;
/// How much of a tour's grid line is white: in a rendered frame, and the painter's alpha (of 255) that
/// looks the same in live playback (measured). Softer than the window's, whose grid is worked with: a
/// film's picture stays in front of it.
const TOUR_GRID_WHITE: f32 = 0.3;
pub(crate) const TOUR_GRID_ALPHA: u8 = 34;

/// A marker's scale in a tour `lines` tall (in the caller's unit, pixels or points).
pub(crate) fn tour_scale(lines: f32) -> f32 {
    TOUR_SCALE * lines / 1080.0
}

/// How much a tour shows of a mass's marker, 0 to 1, `inside` from the nearest edge of the picture (in
/// the unit `scale` is for; negative: off it). It fades out over its last ring's radius before it
/// touches the edge: a mass that rests there would leave a piece of a ring on the picture.
pub(crate) fn tour_alpha(m: &Mass, inside: f32, scale: f32) -> f32 {
    let edge = (inside / (MARKER_R * scale) - 1.0).clamp(0.0, 1.0);
    (m.pull.hypot(m.swirl) / TOUR_FULL_AT).min(1.0).powf(TOUR_FADE) as f32 * edge
}

/// How long a mass's arrows are, in points: by the square root of its strength (pull and swirl
/// together), so a pull four times as strong has arrows twice as long. In step with the strength, the
/// weakest pull that changes a picture (0.002) would have none to see beside a usual one (0.05).
pub(crate) fn arrow_len(m: &Mass) -> f32 {
    ARROW_LEN * (m.pull.hypot(m.swirl) / PULL_MAX).min(1.0).sqrt() as f32
}

/// How far from the mass any part of its marker reaches, in points, the dark edges with it.
pub(crate) fn marker_reach(m: &Mass) -> f32 {
    ARROW_FROM + arrow_len(m) + ARROW_HALF + MARKER_LINE + ARROW_EDGE
}

/// The arrows of a mass's force at four places round it, each a shaft and a head as runs of points about
/// the mass's place (y down), at `scale` times the window's size: toward the mass for a pull, away from
/// it for a push, round it for a swirl, and between those for a mass with both. The force at d from the
/// mass points along −(pull + i·swirl)·d (`Masses::force`).
pub(crate) fn force_arrows(m: &Mass, scale: f32) -> Vec<Vec<egui::Vec2>> {
    let len = arrow_len(m) * scale;
    if len <= 0.0 {
        return Vec::new();
    }
    let g = egui::vec2(m.pull as f32, m.swirl as f32) / m.pull.hypot(m.swirl) as f32;
    let head = (ARROW_HEAD * scale).min(0.8 * len);
    let half = head * (ARROW_HALF / ARROW_HEAD);
    let mut lines = Vec::new();
    for d in [egui::Vec2::X, egui::Vec2::Y, -egui::Vec2::X, -egui::Vec2::Y] {
        // The multiply by g with y down, where a positive turn goes the other way.
        let along = -egui::vec2(g.x * d.x + g.y * d.y, g.x * d.y - g.y * d.x);
        let middle = d * (ARROW_FROM * scale + len * 0.5);
        let (tail, tip) = (middle - along * (len * 0.5), middle + along * (len * 0.5));
        let (neck, side) = (tip - along * head, along.rot90() * half);
        lines.push(vec![tail, tip]);
        lines.push(vec![neck + side, tip, neck - side]);
    }
    lines
}

/// The lines in and round a mass's ring, each a run of points about the mass's place (y down), at
/// `scale` times the window's size: a bar for a pull or a push, a second one across it for a pull, and
/// for a swirl a three-quarter arc outside the ring ending in an arrowhead that shows which way it
/// turns the orbits: clockwise for a positive one.
pub(crate) fn marker_lines(m: &Mass, scale: f32) -> Vec<Vec<egui::Vec2>> {
    let mut lines = Vec::new();
    let h = MARKER_R * 0.55 * scale;
    if m.pull != 0.0 {
        lines.push(vec![egui::vec2(-h, 0.0), egui::vec2(h, 0.0)]);
    }
    if m.pull > 0.0 {
        lines.push(vec![egui::vec2(0.0, -h), egui::vec2(0.0, h)]);
    }
    if m.swirl != 0.0 {
        let r = (MARKER_R + 4.0) * scale;
        let dir = if m.swirl > 0.0 { 1.0 } else { -1.0 };
        let at = |k: i32| {
            let a = dir * (k as f32 / 12.0) * 1.5 * std::f32::consts::PI;
            egui::vec2(a.cos(), a.sin()) * r
        };
        let end = at(12);
        let back = (at(11) - end).normalized() * 4.0 * scale;
        let side = egui::vec2(-back.y, back.x) * 0.6;
        lines.push(vec![end, end + back + side]);
        lines.push(vec![end, end + back - side]);
        lines.push((0..=12).map(at).collect());
    }
    lines
}

/// One line of the distortion grid, in the viewport's pixels, and how much of it shows, 0 to 1.
pub(crate) struct GridLine {
    pub(crate) points: Vec<(f64, f64)>,
    pub(crate) alpha: f32,
}

/// The distortion grid over a viewport (design/masses.md §18 item 8): lines at multiples of a power of
/// two in the plane, at most `cell_px` pixels apart before they are bent (so the grid moves with the
/// picture), each point where [`grid_point`] puts it at `strength`, the points `step_px` apart. With
/// `finer`, the lines halfway between fade in as the view closes in, in full where the cell halves: a
/// camera that moves in sees no jump.
pub(crate) fn grid_lines(
    vp: &Viewport,
    masses: &Masses,
    strength: f64,
    cell_px: f64,
    step_px: f64,
    finer: bool,
) -> Vec<GridLine> {
    let (w, h, upp) = (vp.width_px, vp.height_px, vp.units_per_pixel.to_f64());
    if !(upp.is_finite() && upp > 0.0) {
        return Vec::new();
    }
    let most = cell_px * upp;
    // A power of two at most `most`, from its bits.
    let cell = f64::from_bits(most.to_bits() & 0xFFF0_0000_0000_0000);
    let fine = if finer {
        (2.0 * (cell / most).log2() + 1.0).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    // The view's bounds in the plane (it may be turned), and the furthest the masses move a point on its
    // edge: a pull brings lines in from outside, so the grid starts that much further out.
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    let mut moved = 0.0f64;
    for i in 0..=32 {
        let f = f64::from(i) / 32.0;
        for (x, y) in [(f * w, 0.0), (f * w, h), (0.0, f * h), (w, f * h)] {
            let q = vp.complex_at_pixel_f64(x, y);
            let d = grid_point(masses, q, strength);
            moved = moved.max((d.0 - q.0).hypot(d.1 - q.1));
            lo = (lo.0.min(q.0), lo.1.min(q.1));
            hi = (hi.0.max(q.0), hi.1.max(q.1));
        }
    }
    let space = if fine > 0.0 { cell * 0.5 } else { cell };
    let out = cell + 1.5 * moved;
    let range = |a: f64, b: f64| (((a - out) / space).floor(), ((b + out) / space).ceil());
    let ((x0, x1), (y0, y1)) = (range(lo.0, hi.0), range(lo.1, hi.1));
    if !(x1 - x0 <= 400.0 && y1 - y0 <= 400.0) {
        return Vec::new();
    }
    let line = |a: (f64, f64), b: (f64, f64)| -> Vec<(f64, f64)> {
        let span = (b.0 - a.0).abs().max((b.1 - a.1).abs());
        let n = (span / (upp * step_px)).ceil().clamp(1.0, 4000.0) as usize;
        (0..=n)
            .map(|i| {
                let f = i as f64 / n as f64;
                let q = (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
                vp.pixel_of_f64(grid_point(masses, q, strength))
            })
            .collect()
    };
    let shown = |k: f64| {
        if fine > 0.0 && k.rem_euclid(2.0) == 1.0 {
            fine
        } else {
            1.0
        }
    };
    let mut lines = Vec::new();
    let mut k = x0;
    while k <= x1 {
        lines.push(GridLine {
            points: line((k * space, y0 * space), (k * space, y1 * space)),
            alpha: shown(k),
        });
        k += 1.0;
    }
    let mut k = y0;
    while k <= y1 {
        lines.push(GridLine {
            points: line((x0 * space, k * space), (x1 * space, k * space)),
            alpha: shown(k),
        });
        k += 1.0;
    }
    lines
}

/// How much a tour's grid shows at a strength: from strength 1 on in full, below it fading away, so one
/// that glides up from 0 fades in flat and then bends.
pub(crate) fn tour_grid_alpha(strength: f64) -> f32 {
    strength.clamp(0.0, 1.0) as f32
}

/// A tour's grid over `vp`, at `scale` pixels to one of the window's points ([`tour_scale`]).
pub(crate) fn tour_grid_lines(
    vp: &Viewport,
    masses: &Masses,
    strength: f64,
    scale: f64,
) -> Vec<GridLine> {
    if strength <= 0.0 || masses.list().is_empty() {
        return Vec::new();
    }
    grid_lines(
        vp,
        masses,
        strength,
        TOUR_GRID_CELL * scale,
        TOUR_GRID_STEP * scale,
        true,
    )
}

/// Draw a tour's distortion grid at `strength` into a rendered pane, as [`stamp_mass_markers`] draws
/// the markers. Where lines cross or a line's pieces meet, the whiter counts, not both.
pub(crate) fn stamp_mass_grid(
    px: &mut [f32],
    w: u32,
    h: u32,
    vp: &Viewport,
    masses: &Masses,
    strength: f64,
) {
    let k = tour_scale(h as f32);
    let lines = tour_grid_lines(vp, masses, strength, f64::from(k));
    if lines.is_empty() {
        return;
    }
    let half = TOUR_GRID_LINE * k * 0.5;
    let reach = f64::from(half) + 1.0;
    let span = |a: f64, b: f64, n: u32| {
        let lo = (a.min(b) - reach).floor().max(0.0) as u32;
        let hi = (a.max(b) + reach).ceil().max(0.0) as u32;
        lo..hi.min(n)
    };
    let mut cover = vec![0.0f32; w as usize * h as usize];
    for line in &lines {
        for s in line.points.windows(2) {
            let (a, b) = (s[0], s[1]);
            let ab = egui::vec2((b.0 - a.0) as f32, (b.1 - a.1) as f32);
            for y in span(a.1, b.1, h) {
                for x in span(a.0, b.0, w) {
                    let p = egui::vec2(
                        (f64::from(x) + 0.5 - a.0) as f32,
                        (f64::from(y) + 0.5 - a.1) as f32,
                    );
                    let on = (half - to_line(p, egui::Vec2::ZERO, ab) + 0.5).clamp(0.0, 1.0);
                    let c = &mut cover[y as usize * w as usize + x as usize];
                    *c = c.max(on * line.alpha);
                }
            }
        }
    }
    let white = TOUR_GRID_WHITE * tour_grid_alpha(strength);
    for (p, &c) in px.chunks_exact_mut(4).zip(&cover) {
        if c > 0.0 {
            for v in &mut p[..3] {
                *v += (1.0 - *v) * white * c;
            }
        }
    }
}

/// How far point `p` is from the line from `a` to `b`.
fn to_line(p: egui::Vec2, a: egui::Vec2, b: egui::Vec2) -> f32 {
    let (ap, ab) = (p - a, b - a);
    let t = (ap.dot(ab) / ab.length_sq().max(1.0e-12)).clamp(0.0, 1.0);
    (ap - ab * t).length()
}

/// A trail's color at `u` along it (0 at the tail, 1 at the mass), as displayed, and how much of it
/// covers the picture (design/masses.md §21): white, or the palette's color there.
pub(crate) fn trail_color(look: &TrailLook, pal: Option<&TrailPalette>, u: f64) -> ([f32; 3], f32) {
    (pal.map_or([1.0; 3], |p| p.at(u)), look.alpha_at(u))
}

/// Draw the masses' trails into a rendered pane as [`stamp_mass_markers`] draws the markers: each of the
/// first `count` masses' places along `trail` (oldest first, in the plane), drawn `look`'s way, its
/// width in the window's points at the pane's tour scale ([`tour_scale`]). Smooth-edged; a trail
/// thinner than a pixel is a pixel wide and fainter, so a comet's tail thins away rather than breaking
/// up. Where trails or a trail's pieces overlap, the one that covers more counts, not both: a trail
/// that crosses itself is no brighter there.
#[allow(clippy::too_many_arguments)]
pub(crate) fn stamp_mass_trails(
    px: &mut [f32],
    w: u32,
    h: u32,
    vp: &Viewport,
    trail: &[[(f64, f64); fractadyne_core::masses::MASSES_MAX]],
    count: usize,
    look: &TrailLook,
    pal: Option<&TrailPalette>,
) {
    let n = trail.len();
    if n < 2 || count == 0 {
        return;
    }
    let k = f64::from(tour_scale(h as f32));
    let reach = 0.5 * look.width * k + 1.5;
    let (mut cover, mut color) = (
        vec![0.0f32; w as usize * h as usize],
        vec![[0.0f32; 3]; w as usize * h as usize],
    );
    let (mut lo, mut hi) = ((u32::MAX, u32::MAX), (0u32, 0u32));
    let span = |a: f64, b: f64, n: u32| {
        let lo = (a.min(b) - reach).floor().max(0.0) as u32;
        let hi = (a.max(b) + reach).ceil().max(0.0) as u32;
        lo..hi.min(n)
    };
    for j in 0..count.min(fractadyne_core::masses::MASSES_MAX) {
        let pts: Vec<(f64, f64)> = trail.iter().map(|p| vp.pixel_of_f64(p[j])).collect();
        for (s, seg) in pts.windows(2).enumerate() {
            let (a, b) = (seg[0], seg[1]);
            if !(a.0.is_finite() && a.1.is_finite() && b.0.is_finite() && b.1.is_finite()) {
                continue;
            }
            let (u0, u1) = (s as f64 / (n - 1) as f64, (s + 1) as f64 / (n - 1) as f64);
            let (abx, aby) = (b.0 - a.0, b.1 - a.1);
            let len2 = (abx * abx + aby * aby).max(1.0e-12);
            for y in span(a.1, b.1, h) {
                for x in span(a.0, b.0, w) {
                    let (apx, apy) = (f64::from(x) + 0.5 - a.0, f64::from(y) + 0.5 - a.1);
                    let t = ((apx * abx + apy * aby) / len2).clamp(0.0, 1.0);
                    let d = (apx - abx * t).hypot(apy - aby * t);
                    let u = u0 + (u1 - u0) * t;
                    let half = 0.5 * look.width_at(u) * k;
                    let (r, thin) = if half < 0.5 {
                        (0.5, 2.0 * half)
                    } else {
                        (half, 1.0)
                    };
                    let (rgb, alpha) = trail_color(look, pal, u);
                    let on = ((r - d + 0.5).clamp(0.0, 1.0) * thin) as f32 * alpha;
                    let i = y as usize * w as usize + x as usize;
                    if on > cover[i] {
                        cover[i] = on;
                        color[i] = rgb;
                        (lo, hi) = ((lo.0.min(x), lo.1.min(y)), (hi.0.max(x), hi.1.max(y)));
                    }
                }
            }
        }
    }
    if lo.0 > hi.0 {
        return;
    }
    for y in lo.1..=hi.1 {
        for x in lo.0..=hi.0 {
            let i = y as usize * w as usize + x as usize;
            let c = cover[i];
            if c > 0.0 {
                for (v, &t) in px[i * 4..i * 4 + 3].iter_mut().zip(&color[i]) {
                    *v += (t - *v) * c;
                }
            }
        }
    }
}

/// Draw the markers of `masses` (where they are now, `Masses::moved`) into a rendered pane: RGBA as it
/// is displayed (sRGB), `w` by `h`, showing `vp`. Smooth-edged at any size. The pixel at column x covers x to x + 1 of
/// the viewport's pixel coordinates.
pub(crate) fn stamp_mass_markers(px: &mut [f32], w: u32, h: u32, vp: &Viewport, masses: &Masses) {
    let k = tour_scale(h as f32);
    let half = MARKER_LINE * k * 0.5;
    let disc = (MARKER_R + 2.0) * k;
    // Where the ring's own lines end (the arc's arrowhead, its line and the soft edge) and the arrows
    // begin: each is looked for only there.
    let ring_out = (MARKER_R + 4.0 + 5.0) * k + half + 1.0;
    let arrows_in = (ARROW_FROM - ARROW_HALF - ARROW_EDGE) * k - half - 1.0;
    for m in masses.list() {
        let reach = marker_reach(m) * k + 1.0;
        let (cx, cy) = vp.pixel_of_f64((m.x, m.y));
        let inside = cx.min(f64::from(w) - cx).min(cy).min(f64::from(h) - cy);
        let alpha = tour_alpha(m, inside as f32, k);
        if alpha <= 0.0 {
            continue;
        }
        let (lines, arrows) = (marker_lines(m, k), force_arrows(m, k));
        let nearest = |lines: &[Vec<egui::Vec2>], p: egui::Vec2| {
            lines
                .iter()
                .flat_map(|l| l.windows(2))
                .map(|s| to_line(p, s[0], s[1]))
                .fold(f32::INFINITY, f32::min)
        };
        let span = |c: f64, n: u32| {
            let lo = (c - f64::from(reach)).floor().max(0.0) as u32;
            let hi = (c + f64::from(reach)).ceil().max(0.0) as u32;
            lo..hi.min(n)
        };
        for y in span(cy, h) {
            for x in span(cx, w) {
                let p = egui::vec2(
                    (f64::from(x) + 0.5 - cx) as f32,
                    (f64::from(y) + 0.5 - cy) as f32,
                );
                let r = p.length();
                let (mut near, mut arrow) = ((r - MARKER_R * k).abs(), f32::INFINITY);
                if r < ring_out {
                    near = near.min(nearest(&lines, p));
                }
                if r > arrows_in && r < reach {
                    arrow = nearest(&arrows, p);
                }
                let line = (half - near.min(arrow) + 0.5).clamp(0.0, 1.0) * alpha;
                let behind = (disc - r).max(half + ARROW_EDGE * k - arrow);
                let dark = (behind + 0.5).clamp(0.0, 1.0) * DISC_DIM * alpha;
                if line <= 0.0 && dark <= 0.0 {
                    continue;
                }
                let i = (y as usize * w as usize + x as usize) * 4;
                for c in &mut px[i..i + 3] {
                    *c = *c * (1.0 - dark) * (1.0 - line) + line;
                }
            }
        }
    }
}

/// The mirrors and lenses (design/optics.md step 6) drawn into a rendered pane as the live window draws a
/// playing tour's ([`crate::ui::optics_panel::marker_lines`]): each line on a dark edge, a one-way
/// element's hatching and a lens's arrowheads, sized by the pane, fading with a weak element's strength.
pub(crate) fn stamp_element_markers(
    px: &mut [f32],
    w: u32,
    h: u32,
    vp: &Viewport,
    optics: &fractadyne_core::optics::Optics,
) {
    use crate::ui::optics_panel::{marker_alpha, marker_lines};
    let k = tour_scale(h as f32);
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32));
    let (half, edge) = (MARKER_LINE * k * 0.5, (MARKER_LINE + 2.0) * k * 0.5);
    let reach = f64::from(edge) + 1.0;
    let span = |a: f32, b: f32, n: u32| {
        let lo = (f64::from(a.min(b)) - reach).floor().max(0.0) as u32;
        let hi = (f64::from(a.max(b)) + reach).ceil().max(0.0) as u32;
        lo..hi.min(n)
    };
    let (mut white, mut dark) = (
        vec![0.0f32; w as usize * h as usize],
        vec![0.0f32; w as usize * h as usize],
    );
    for e in optics.list() {
        let alpha = marker_alpha(e);
        let (pieces, extra) = marker_lines(e, rect, k, |p| vp.pixel_of_f64(p), false);
        for line in pieces.iter().chain(&extra) {
            for s in line.windows(2) {
                let (a, b) = (s[0], s[1]);
                for y in span(a.y, b.y, h) {
                    for x in span(a.x, b.x, w) {
                        let p = egui::vec2(x as f32 + 0.5, y as f32 + 0.5);
                        let d = to_line(p, a.to_vec2(), b.to_vec2());
                        let i = y as usize * w as usize + x as usize;
                        white[i] = white[i].max((half - d + 0.5).clamp(0.0, 1.0) * alpha);
                        dark[i] = dark[i].max((edge - d + 0.5).clamp(0.0, 1.0) * DISC_DIM * alpha);
                    }
                }
            }
        }
    }
    for ((p, &l), &d) in px.chunks_exact_mut(4).zip(&white).zip(&dark) {
        if l > 0.0 || d > 0.0 {
            for c in &mut p[..3] {
                *c = *c * (1.0 - d) * (1.0 - l) + l;
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/mass_markers/tests.rs"]
mod tests;
