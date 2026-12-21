//! Gradient editor helpers: random palettes, strip and ring geometry, color fields, curves and segment conversions.

use super::*;

/// Randomized, continuously-morphing palette. Holds two gradient keyframes (`from`,
/// `to`) of fixed 6 stops and blends between them; on reaching `to` it becomes the
/// new `from` and a fresh random `to` is synthesized. Stops are HSV-random with the
/// endpoints equal so the gradient still cycles seamlessly.
pub(crate) struct RandomPalette {
    rng: u32,
    from: [[f32; 4]; fractadyne_color::MAX_STOPS],
    to: [[f32; 4]; fractadyne_color::MAX_STOPS],
    t: f32,
}

const RAND_STOPS: usize = 6;

/// Most stops the gradient editor puts markers on the strip for.
///
/// ⚠A UI limit, **not** a palette limit — the eight-stop ceiling that used to be both went away
/// with the LUT bake. An imported `.map` is 256 entries and rendering 256 markers is not an editor,
/// so above this the editor shows the preview and a summary instead.
/// ⭐32 since P3′ (was 24): the strip is ~490 px wide, so 32 stops sit ~15 px apart — tight but
/// reachable, because `pick_stop` picks the NEAREST marker rather than the first one in range, and
/// the selected stop always has a numeric position field beside it.
pub(crate) const EDITOR_MAX_STOPS: usize = 32;

/// Most colors the paste box keeps from one paste (a `.map` body is 256).
pub(crate) const PASTE_MAX_COLORS: usize = 256;

/// Short UI names for the blend kinds. ⚠The NUMBERS are a file format (GIMP's `.ggr` numbering,
/// also written into sessions); these labels are not, and may be reworded freely.
pub(crate) fn blend_label(k: u8) -> String {
    match k {
        1 => tr!(app_gradient_blend_curved),
        2 => tr!(app_gradient_blend_sine),
        3 => tr!(app_gradient_blend_sphere_increasing),
        4 => tr!(app_gradient_blend_sphere_decreasing),
        5 => tr!(app_gradient_blend_bezier),
        _ => tr!(app_gradient_blend_linear),
    }
}

/// Short UI names for the color spaces — the arrows are the direction round the hue wheel.
pub(crate) fn space_label(k: u8) -> &'static str {
    match k {
        1 => "HSV ↺",
        2 => "HSV ↻",
        _ => "RGB",
    }
}

// ── Gradient-strip geometry (P3′) ──────────────────────────────────────────────────────────────
//
// ⭐⭐**Pure on purpose.** No harness in this repo drives hover, drag or scroll, so a drag-based
// stop strip cannot be tested as a whole. Splitting it here puts the part that can actually be
// wrong under test — which marker is under the pointer, which segment a click names, where the
// selection lands after a delete — and leaves only the pointer plumbing resting on the author's
// eye. `design/gradient-curves.md` §9.5.
//
// ⚠These do **no clamping of their own** beyond the strip's own 0..1: ordering and neighbor
// clamping belong to `Gradient::set_stop_position`, which already owns them and preserves midpoint
// fractions while doing it. A second clamp here would be a second answer to the same question.

/// Where position `pos` (`0..1`) sits on a strip spanning `x0 .. x0 + w`.
pub(crate) fn strip_x(pos: f32, x0: f32, w: f32) -> f32 {
    x0 + pos.clamp(0.0, 1.0) * w.max(0.0)
}

/// The position a pointer at `x` names, clamped into `0..1`. A degenerate strip reports `0` rather
/// than dividing by zero.
pub(crate) fn strip_pos(x: f32, x0: f32, w: f32) -> f32 {
    if w <= 0.0 { 0.0 } else { ((x - x0) / w).clamp(0.0, 1.0) }
}

/// The stop nearest `x`, if one lies within `radius` pixels.
///
/// ⭐**Nearest, not first-in-range.** At the 32-stop cap the markers sit ~15 px apart on a ~490 px
/// strip, so their catch radii overlap; "the first one close enough" would make the left-hand
/// marker of every close pair unreachable. Ties keep the LOWER index, which is stable as stops are
/// added around them.
pub(crate) fn pick_stop(positions: &[f32], x: f32, x0: f32, w: f32, radius: f32) -> Option<usize> {
    positions
        .iter()
        .enumerate()
        .map(|(i, &p)| (i, (strip_x(p, x0, w) - x).abs()))
        .filter(|&(_, d)| d <= radius)
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(i, _)| i)
}

/// The ribbon is a LIST of segments, one equal-width cell each — not a map of the gradient.
///
/// ⭐⭐**Proportional cells make narrow segments unreachable, which is a correctness bug and not a
/// cosmetic one.** A gradient with segments at `0.000→0.001` gives them a tenth of a percent of a
/// ~500 px strip: half a pixel. They drew, and they could not be seen, numbered or clicked — the
/// ribbon appeared to start at segment 3, and the only way to select 1 or 2 was to already have
/// them selected. Equal cells degrade uniformly instead of making *some* segments impossible.
///
/// ⚠**This is the one place the editor's shared x-axis is deliberately broken**, so it is worth
/// saying what pays for it: position is already carried by the bar, by the markers on it, and by
/// the bracket marking the selected span — three times over. The ribbon's job is "pick a segment
/// and see its curve", and proportional width serves neither.
pub(crate) fn ribbon_cell(x: f32, x0: f32, w: f32, n: usize) -> Option<usize> {
    if n == 0 || w <= 0.0 {
        return None;
    }
    let t = ((x - x0) / w).clamp(0.0, 1.0);
    Some(((t * n as f32) as usize).min(n - 1))
}

/// Which segment a position names, given the `N + 1` sorted segment boundaries.
///
/// ⚠A position outside the covered range resolves to the nearest END segment rather than to
/// nothing: a click a pixel past the right edge of the ribbon plainly means the last segment, and
/// returning `None` there would make the last cell's own edge dead.
pub(crate) fn pick_segment(boundaries: &[f32], pos: f32) -> Option<usize> {
    let n = boundaries.len().checked_sub(1)?;
    if n == 0 {
        return None;
    }
    let mut idx = 0usize;
    for (i, &b) in boundaries.iter().enumerate().take(n) {
        if pos >= b {
            idx = i;
        }
    }
    Some(idx.min(n - 1))
}

/// Where the stop selection lands after stop `removed` is deleted, leaving `new_count` stops.
///
/// ⚠Deleting a stop BELOW the selection shifts it down by one, or the selection silently jumps to
/// a different stop; deleting at or above it leaves it alone. Either way it must end up inside the
/// shortened list, which is the clamp that stops a stale index from reading a stop that is gone.
pub(crate) fn sel_after_remove(sel: usize, removed: usize, new_count: usize) -> usize {
    if new_count == 0 {
        return 0;
    }
    let s = if sel > removed { sel - 1 } else { sel };
    s.min(new_count - 1)
}

/// The segment a stop selection lights up: the one to its RIGHT, except for the last stop, which
/// has no segment to its right and takes the one to its left.
pub(crate) fn segment_for_stop(stop: usize, n_segments: usize) -> usize {
    stop.min(n_segments.saturating_sub(1))
}

/// Arrow-key nudge for the selected stop's position; Shift gives the fine step.
///
/// ⭐The coarse step is ~5 px on the strip and the fine one is sub-pixel — the reason the numeric
/// route exists is that a 15 px marker spacing makes the last few thousandths undraggable.
pub(crate) fn nudge_step(fine: bool) -> f32 {
    if fine { 0.001 } else { 0.01 }
}

/// Signed-free distance between two ring positions, taking the short way round the seam.
///
/// ⚠A ring has no ends: `0.99` and `0.01` are two hundredths apart, not ninety-eight. Comparing
/// them linearly is the bug that makes the marker nearest the seam unclickable from one side.
fn wrapped_distance(a: f32, b: f32) -> f32 {
    let d = (a - b).abs().rem_euclid(1.0);
    d.min(1.0 - d)
}

/// The SIGNED step from `prev` to `now` on the wrapped 0..1 axis, taking the short way round.
///
/// ⚠⚠**This is what makes a rotation drag survive the seam.** Gradient position wraps, so a pointer
/// crossing 1.0 reads `0.98 → 0.02`; a plain subtraction calls that −0.96 and spins the gradient
/// almost a full turn backwards at exactly the place the ring view exists to let people work.
///
/// ⭐**Summing these per frame is also what lets a drag go round more than once.** Each step is
/// wrapped, but the running total is not, so three laps of the ring are three turns rather than the
/// half-turn a `now − press_origin` comparison could ever express.
///
/// ⚠A step of exactly half a turn in one frame is genuinely ambiguous — no information distinguishes
/// the two directions — and resolves positive. It needs a pointer to cross half the gradient between
/// two frames, at which point the user is flicking, not aiming.
pub(crate) fn wrapped_step(prev: f32, now: f32) -> f32 {
    let mut step = now - prev;
    if step > 0.5 {
        step -= 1.0;
    } else if step < -0.5 {
        step += 1.0;
    }
    step
}

/// Pointer → position on the ring: `0` at twelve o'clock, increasing CLOCKWISE.
///
/// ⭐Clockwise from the top because that is how a color wheel and a clock both read, and because
/// it puts the palette's seam — the `1.0 → 0.0` join that a cycled palette crosses on every
/// sweep — at the top where it can be seen. Showing that seam is the entire point of the ring
/// view. The center itself has no angle and reports `0`.
pub(crate) fn ring_pos(cx: f32, cy: f32, x: f32, y: f32) -> f32 {
    let (dx, dy) = (x - cx, y - cy);
    if dx == 0.0 && dy == 0.0 {
        return 0.0;
    }
    // atan2(dx, -dy) is 0 straight up and grows clockwise, which is what we want; the usual
    // atan2(dy, dx) is 0 to the right and grows anticlockwise in screen space.
    (dx.atan2(-dy) / std::f32::consts::TAU).rem_euclid(1.0)
}

/// Position → the point on a ring of radius `r`. Inverse of [`ring_pos`].
pub(crate) fn ring_point(cx: f32, cy: f32, r: f32, pos: f32) -> (f32, f32) {
    let a = pos.rem_euclid(1.0) * std::f32::consts::TAU;
    (cx + r * a.sin(), cy - r * a.cos())
}

/// Is the pointer ON a guide circle of radius `r` — within `tol` pixels of the line itself?
///
/// ⭐**The ring's answer to the bar's add LINE**, and it has to be an annulus test rather than a
/// disc test: a disc would swallow every click inside it, which on this layout is the whole
/// gradient wheel and both hole buttons. The track is a line you click ON, not an area you click
/// IN.
pub(crate) fn on_ring_track(cx: f32, cy: f32, r: f32, x: f32, y: f32, tol: f32) -> bool {
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    (d - r).abs() <= tol
}

/// The stop nearest the pointer on the ring, if one is within `radius` pixels of arc.
///
/// ⚠Measured as ARC LENGTH at the marker radius, not as an angle, so the catch zone is the same
/// physical size as the bar's and does not shrink when the ring does. Nearest-wins and
/// lower-index-on-tie, for the same reasons as [`pick_stop`].
pub(crate) fn pick_stop_ring(
    positions: &[f32],
    cx: f32,
    cy: f32,
    r: f32,
    x: f32,
    y: f32,
    radius: f32,
) -> Option<usize> {
    let at = ring_pos(cx, cy, x, y);
    let arc = r * std::f32::consts::TAU;
    positions
        .iter()
        .enumerate()
        .map(|(i, &p)| (i, wrapped_distance(at, p) * arc))
        .filter(|&(_, d)| d <= radius)
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(i, _)| i)
}

#[cfg(test)]
#[path = "../tests/unit/gradient_tools/gradient_library.rs"]
mod gradient_library;
#[cfg(test)]
#[path = "../tests/unit/gradient_tools/gradient_strip.rs"]
mod gradient_strip;

/// Paint a baked gradient across `rect`, one column per pixel.
///
/// ⭐Shared so the strip, the selected-segment detail and the `.ugr` picker cannot drift from the
/// bake the GPU actually fetches from — the same reason `Segment::factor` is public.
pub(crate) fn paint_gradient(
    painter: &egui::Painter,
    rect: egui::Rect,
    lut: &fractadyne_color::segment::Lut,
) {
    let steps = rect.width().ceil().max(1.0) as usize;
    for s in 0..steps {
        let t = s as f32 / steps as f32;
        let x = rect.min.x + t * rect.width();
        painter.line_segment(
            [egui::pos2(x, rect.min.y), egui::pos2(x, rect.max.y)],
            egui::Stroke::new(1.5_f32, gradient_preview_color(lut, t)),
        );
    }
}

/// Persisted segments → the color crate's gradient.
///
/// ⚠The `blend`/`space` numbers are a FILE FORMAT (GIMP's `.ggr` numbering, also written into our
/// sessions and now into the gradient library), so this conversion goes through `Blend::from_u8` /
/// `Space::from_u8` rather than casting — those two are where the mapping is pinned by a test.
pub(crate) fn segments_to_gradient(
    name: &str,
    segments: &[fractadyne_state::PaletteSegment],
) -> fractadyne_color::segment::Gradient {
    fractadyne_color::segment::Gradient {
        name: name.into(),
        segments: segments
            .iter()
            .map(|s| fractadyne_color::segment::Segment {
                left: s.left,
                mid: s.mid,
                right: s.right,
                left_color: s.left_color,
                right_color: s.right_color,
                blend: fractadyne_color::segment::Blend::from_u8_params(s.blend, s.blend_params),
                space: fractadyne_color::segment::Space::from_u8(s.space),
            })
            .collect(),
    }
}

/// Which entry of the saved-gradient library `live` currently IS, if any — the check mark rule for
/// the Color ▸ Palette menu.
///
/// ⚠⚠**Compares the SEGMENTS, not the name.** `gradient_name` survives editing: load "Ember rework",
/// drag a stop, and the name is still "Ember rework" while the picture is not. A name-only test
/// would leave the tick on that entry, telling the user a saved gradient is on screen when what is
/// on screen is their unsaved edit of it — and, worse, implying that reopening it would change
/// nothing.
///
/// ⚠A preset is never a match, whatever it holds: `use_custom` gates the whole thing, because the
/// tick has to say which row the palette came FROM, and a preset came from the preset row.
///
/// ⚠Two entries saved with identical segments under different names report the first. There is
/// nothing to tell them apart by — they render the same, and the tick is a claim about the picture.
pub(crate) fn live_saved_index(
    saved: &[SavedGradient],
    use_custom: bool,
    live: &[fractadyne_state::PaletteSegment],
) -> Option<usize> {
    if !use_custom {
        return None;
    }
    saved.iter().position(|sg| sg.segment == live)
}

/// A stop color's 0–255 bytes — the numbers a user recognizes, and the ones the renderer writes.
///
/// ⚠**Rounded, not truncated.** `(v * 255.0) as u8` turns 0.5 into 127 and makes the hex a user
/// types differ from the hex the editor shows back, which reads as the field losing their input.
pub(crate) fn rgb_bytes(rgb: [f32; 3]) -> [u8; 3] {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    [b(rgb[0]), b(rgb[1]), b(rgb[2])]
}

/// `#rrggbb`, upper-case-free and always six digits.
pub(crate) fn hex_of(rgb: [f32; 3]) -> String {
    let [r, g, b] = rgb_bytes(rgb);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Parse `#rrggbb`, `rrggbb`, `#rgb` or `rgb` into a display-referred triple.
///
/// ⭐**Three-digit shorthand expands by DUPLICATION (`f80` → `ff8800`), not by padding**, which is
/// the CSS rule and the only one that keeps `#fff` white. Padding with zeros would give `f0 80 00`
/// — a different color that still looks plausible, which is the worst kind of wrong.
pub(crate) fn parse_hex_rgb(s: &str) -> Option<[f32; 3]> {
    let h = s.trim().trim_start_matches('#');
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = |a: u8, b: u8| f32::from(a * 16 + b) / 255.0;
    let d = |c: char| c.to_digit(16).map(|x| x as u8);
    let c: Vec<u8> = h.chars().filter_map(d).collect();
    match c.len() {
        3 => Some([v(c[0], c[0]), v(c[1], c[1]), v(c[2], c[2])]),
        6 => Some([v(c[0], c[1]), v(c[2], c[3]), v(c[4], c[5])]),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../tests/unit/gradient_tools/color_values.rs"]
mod color_values;

/// A swatch + editable hex field for one color. Returns the new color when it changed.
///
/// ⭐**Shared by the segment's two endpoints and by the selected stop**, so the three cannot drift
/// into three different ideas of how a color is edited.
/// ⚠The hex field keeps its half-typed text in `Ui` memory while focused, or the next frame would
/// re-render the current color's full hex over what the user is in the middle of typing.
pub(crate) fn color_field(
    ui: &mut egui::Ui,
    id: egui::Id,
    rgb: [f32; 3],
    tip: &str,
    hex_width: f32,
) -> Option<[f32; 3]> {
    let mut out = color_swatch(ui, id, rgb, tip);
    let mut hex = ui.data_mut(|d| d.get_temp::<String>(id).unwrap_or_else(|| hex_of(rgb)));
    let r = ui.add(
        egui::TextEdit::singleline(&mut hex)
            .desired_width(hex_width)
            .font(egui::TextStyle::Monospace)
            .hint_text("#rrggbb"),
    );
    if r.has_focus() || r.changed() {
        ui.data_mut(|d| d.insert_temp(id, hex.clone()));
    } else {
        ui.data_mut(|d| d.remove_temp::<String>(id));
    }
    if r.changed() {
        if let Some(p) = parse_hex_rgb(&hex) {
            out = Some(p);
        }
    }
    out
}

/// A swatch of a DISPLAY-space color that opens the app's picker (`color_picker.rs`): what
/// [`color_field`] shows beside its hex field, and the Duotone, Binary and inside colors' button.
/// Returns the new color when it changed.
///
/// ⚠**Not egui's `color_edit_button_rgb`**, which reads its floats as LINEAR light: the panel's
/// Duotone colors and the inside color showed lighter on their swatch than on screen (0.2 drawn as
/// 124 instead of 51, 2026-11-13), since every color here is the byte the monitor shows.
pub(crate) fn color_swatch(ui: &mut egui::Ui, id: egui::Id, rgb: [f32; 3], tip: &str) -> Option<[f32; 3]> {
    let mut out = None;
    // ⭐**Our picker, not egui's swatch button.** egui's popup labels its numeric modes `U8` and
    // `F`, offers no hex, and has no way to back out — see `color_picker.rs`.
    let sw = ui.allocate_response(egui::vec2(34.0, 18.0), egui::Sense::click());
    ui.painter().rect_filled(sw.rect, 2.0, stop_color32(rgb));
    ui.painter().rect_stroke(
        sw.rect,
        2.0,
        egui::Stroke::new(1.0_f32, ui.visuals().weak_text_color()),
        egui::StrokeKind::Inside,
    );
    let popup = id.with("popup");
    if sw.clone().on_hover_text(tip).clicked() {
        // ⚠The color as it stands NOW is what Cancel restores — captured on opening, so a
        // canceled experiment puts back what was there before it started, not some later state.
        ui.data_mut(|d| d.insert_temp(popup.with("was"), rgb));
        ui.memory_mut(|m| m.toggle_popup(popup));
    }
    if ui.memory(|m| m.is_popup_open(popup)) {
        let mut edited = rgb;
        let area = egui::Area::new(popup)
            .order(egui::Order::Foreground)
            .fixed_pos(sw.rect.left_bottom() + egui::vec2(0.0, 4.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style())
                    .show(ui, |ui| crate::color_picker::picker_body(ui, popup, &mut edited))
            });
        let outcome = area.inner.inner;
        if edited != rgb {
            out = Some(edited);
        }
        match outcome {
            crate::color_picker::PickerOutcome::Accept => {
                ui.memory_mut(|m| m.close_popup());
            }
            crate::color_picker::PickerOutcome::Cancel => {
                if let Some(was) = ui.data_mut(|d| d.get_temp::<[f32; 3]>(popup.with("was"))) {
                    out = Some(was);
                }
                ui.memory_mut(|m| m.close_popup());
            }
            // ⚠`color_field` is a free function with no access to the app, so it cannot start
            // the pick itself. It leaves a REQUEST naming this popup, and `poll_eyedropper` —
            // which does have `self` — picks it up. The popup stays open throughout.
            crate::color_picker::PickerOutcome::Pick => {
                // ⚠Wrapped in `Option`: egui's `remove_temp` needs `Default`, and `Id` has none.
                ui.data_mut(|d| {
                    d.insert_temp(egui::Id::new("eyedrop_request"), Some(popup))
                });
            }
            crate::color_picker::PickerOutcome::Open => {}
        }
        // What the eyedropper took, if it was this field that asked for it.
        if let Some(c) = ui.data_mut(|d| d.get_temp::<[f32; 3]>(popup.with("picked"))) {
            ui.data_mut(|d| d.remove_temp::<[f32; 3]>(popup.with("picked")));
            out = Some(c);
        }
    }
    out
}

/// A DISPLAY-referred stop color as an egui color.
///
/// ⚠**No gamma transform**, for the reason [`gradient_preview_color`] spells out: the renderer
/// writes these values straight into a non-sRGB framebuffer, so the channel value already IS the
/// byte the monitor shows.
pub(crate) fn stop_color32(rgb: [f32; 3]) -> egui::Color32 {
    let g = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    egui::Color32::from_rgb(g(rgb[0]), g(rgb[1]), g(rgb[2]))
}

/// Draw one segment's blend function into `rect` — `0` at the bottom-left, `1` at the top-right.
///
/// ⚠**The REAL function, via `Segment::factor`, never an idealized S.** Two of GIMP's five are
/// deliberately not midpoint-symmetric (sphere-increasing reads 0.866 at halfway, pinned by a
/// test), so a prettified curve would misrepresent them. Sharing the evaluator with the renderer is
/// also why a preview/render drift here has no code path to occur in.
pub(crate) fn paint_factor_curve(
    painter: &egui::Painter,
    rect: egui::Rect,
    seg: &fractadyne_color::segment::Segment,
    color: egui::Color32,
    width: f32,
    y_range: (f32, f32),
) {
    let n = (rect.width().ceil() as usize).clamp(8, 128);
    let span = seg.right - seg.left;
    let pts: Vec<egui::Pos2> = (0..=n)
        .map(|k| {
            let u = k as f32 / n as f32;
            let f = seg.factor(seg.left + u * span);
            egui::pos2(rect.min.x + u * rect.width(), curve_y(rect, y_range, f))
        })
        .collect();
    painter.add(egui::Shape::line(pts, egui::Stroke::new(width, color)));
}

/// Where a blend factor sits vertically in a curve box showing `y_range`.
///
/// ⚠**Clamped to the BOX, not to `0..1`.** A Bézier is allowed to overshoot, and the canvas widens
/// its range to show that; clamping the value instead would draw a curve flatter than the one the
/// handles describe — the preview lying about the model, which is the failure `Segment::factor`
/// being public exists to prevent.
pub(crate) fn curve_y(rect: egui::Rect, (lo, hi): (f32, f32), v: f32) -> f32 {
    let t = ((v - lo) / (hi - lo).max(1.0e-6)).clamp(0.0, 1.0);
    rect.max.y - t * rect.height()
}

/// The inverse of [`curve_y`] — what value a pointer at `y` names.
pub(crate) fn curve_value(rect: egui::Rect, (lo, hi): (f32, f32), y: f32) -> f32 {
    let t = ((rect.max.y - y) / rect.height().max(1.0)).clamp(0.0, 1.0);
    lo + t * (hi - lo)
}

/// The vertical span the curve canvas shows for a given blend.
///
/// ⭐A Bézier gets headroom above and below so an overshooting handle is VISIBLE; kinds 0–4 cannot
/// leave `0..1`, so giving them the same headroom would only shrink the curve for no reason.
pub(crate) fn curve_y_range(blend: fractadyne_color::segment::Blend) -> (f32, f32) {
    match blend {
        fractadyne_color::segment::Blend::Bezier(_) => (-0.3, 1.3),
        _ => (0.0, 1.0),
    }
}

impl RandomPalette {
    pub(crate) fn new(seed: u32) -> Self {
        let mut s = RandomPalette {
            rng: seed | 1,
            from: [[0.0; 4]; fractadyne_color::MAX_STOPS],
            to: [[0.0; 4]; fractadyne_color::MAX_STOPS],
            t: 0.0,
        };
        s.from = s.gen_stops();
        s.to = s.gen_stops();
        s
    }
    fn next_u32(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }
    fn next_f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }
    /// Generate a *harmonious* gradient: a single base hue with a gentle analogous
    /// excursion (so colors flow through neighboring hues, not a clashing rainbow), a
    /// smooth dark→bright→dark brightness arc for contrast, and matching dark endpoints
    /// for seamless cycling. The hue/brightness follow a `sin(πt)` arc so the first and
    /// last stops coincide (no seam) while the middle carries the color and light.
    fn gen_stops(&mut self) -> [[f32; 4]; fractadyne_color::MAX_STOPS] {
        let h0 = self.next_f32(); // base hue
        let hue_span = 0.05 + 0.16 * self.next_f32(); // gentle analogous shift (~18°–75°)
        let dir = if self.next_f32() < 0.5 { -1.0 } else { 1.0 };
        let sat = 0.55 + 0.30 * self.next_f32(); // moderate, constant saturation
        let v_lo = 0.16 + 0.12 * self.next_f32(); // dim (not black) endpoints
        let v_hi = 0.85 + 0.15 * self.next_f32(); // bright middle
        let mut out = [[0.0f32; 4]; fractadyne_color::MAX_STOPS];
        for (i, slot) in out.iter_mut().enumerate().take(RAND_STOPS) {
            let t = i as f32 / (RAND_STOPS - 1) as f32; // 0..1
            let arc = (std::f32::consts::PI * t).sin(); // 0 at ends → 1 at middle
            let h = h0 + dir * hue_span * arc;
            let v = v_lo + (v_hi - v_lo) * arc;
            let c = hsv_to_rgb(h, sat, v);
            *slot = [c[0], c[1], c[2], t];
        }
        for i in RAND_STOPS..fractadyne_color::MAX_STOPS {
            out[i] = out[RAND_STOPS - 1];
        }
        out
    }
    /// Advance the blend; `speed` is gradient-changes per second.
    pub(crate) fn advance(&mut self, dt: f32, speed: f32) {
        self.t += dt * speed;
        while self.t >= 1.0 {
            self.t -= 1.0;
            self.from = self.to;
            self.to = self.gen_stops();
        }
    }
    /// Snap to a brand-new pair of gradients.
    pub(crate) fn reshuffle(&mut self) {
        self.from = self.gen_stops();
        self.to = self.gen_stops();
        self.t = 0.0;
    }
    /// Current blended stops for GPU upload.
    pub(crate) fn current(&self) -> ([[f32; 4]; fractadyne_color::MAX_STOPS], u32) {
        let mut out = self.from;
        // Per-channel lerp of two parallel stop arrays (from/to) into out; explicit indices read
        // clearer here than a double `enumerate`, so the range-loop lint is allowed locally.
        #[allow(clippy::needless_range_loop)]
        for i in 0..RAND_STOPS {
            for k in 0..3 {
                out[i][k] = self.from[i][k] + (self.to[i][k] - self.from[i][k]) * self.t;
            }
        }
        for i in RAND_STOPS..fractadyne_color::MAX_STOPS {
            out[i] = out[RAND_STOPS - 1];
        }
        (out, RAND_STOPS as u32)
    }
}

/// HSV (all 0..1) → RGB (0..1). For synthesizing vivid random palette stops.
fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h6 = (h.fract() * 6.0).clamp(0.0, 6.0);
    let i = h6.floor() as i32;
    let f = h6 - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match i % 6 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

/// Plain-f64 Mandelbrot escape test: `Some(iter)` if it escapes within `max`, else
/// `None` (treated as interior). Used by the random-location boundary search.
pub(crate) fn mandel_escapes(cx: f64, cy: f64, max: u32) -> Option<u32> {
    let (mut zx, mut zy) = (0.0_f64, 0.0_f64);
    for i in 0..max {
        let (x2, y2) = (zx * zx, zy * zy);
        if x2 + y2 > 4.0 {
            return Some(i);
        }
        zy = 2.0 * zx * zy + cy;
        zx = x2 - y2 + cx;
    }
    None
}

/// The editor's gradient preview color at `t∈0..1`.
///
/// ⭐⭐**This is a SWATCH of what will render, so it must not transform the color.** It used to
/// gamma-encode (`c^(1/2.2)`), a leftover from the belief that stops were linear — which made
/// every swatch markedly lighter than the pixel it stood for (the display-referred 0.502 previewed
/// at 186, rendered at 128). The renderer writes stop values straight into a non-sRGB framebuffer,
/// so the preview is the value × 255 and nothing else. Sampling goes through the same `Lut` the
/// GPU fetches from, so a preview cannot drift from a render by construction.
pub(crate) fn gradient_preview_color(lut: &fractadyne_color::segment::Lut, t: f32) -> egui::Color32 {
    let c = lut.sample(t);
    let g = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    egui::Color32::from_rgb(g(c[0]), g(c[1]), g(c[2]))
}

impl FractadyneApp {
    /// Rebuild `custom_segments` from the stop list / band list beside it.
    ///
    /// ⭐⭐**P1: `custom_segments` is the source of truth for a custom gradient.** `custom_palette`
    /// (+ `custom_palette_flat`) is now an INPUT — what a legacy session, a `.map` band import or
    /// the paste box provides — and every path that writes one calls this so the segment list is
    /// what actually renders and what the editor edits.
    ///
    /// ⚠**Lossless by construction, which is the whole reason this migration is safe**:
    /// `from_stops` produces `Linear`/`Rgb` segments with centered midpoints, and that is exactly
    /// what the old stop-walking path rendered. `a_legacy_stop_session_migrates_without_moving`
    /// asserts it rather than trusting the argument.
    pub(crate) fn rebuild_segments_from_palette(&mut self) {
        if self.coloring.custom_palette.is_empty() {
            self.coloring.custom_segments.clear();
            return;
        }
        let g = self.palette_as_gradient();
        self.store_segments(&g);
    }

    /// The stop/band list as a gradient — the conversion the migration and the bands toggle share.
    fn palette_as_gradient(&self) -> fractadyne_color::segment::Gradient {
        use fractadyne_color::segment::Gradient;
        if self.coloring.custom_palette_flat {
            // A `.map` is a LOOKUP TABLE: entries in file order, positions not consulted.
            let colors: Vec<[f32; 3]> =
                self.coloring.custom_palette.iter().map(|s| [s[1], s[2], s[3]]).collect();
            Gradient::from_bands("Imported", &colors)
        } else {
            let stops: Vec<(f32, [f32; 3])> = self
                .coloring
                .custom_palette
                .iter()
                .map(|s| (s[0], [s[1], s[2], s[3]]))
                .collect();
            Gradient::from_stops("Custom", &stops)
        }
    }

    /// The custom gradient the editor mutates. `None` when there is none (a preset is showing).
    pub(crate) fn editable_gradient(&self) -> Option<fractadyne_color::segment::Gradient> {
        (!self.coloring.custom_segments.is_empty()).then(|| self.custom_gradient())
    }

    /// Write an edited gradient back, keeping the derived stop list in step.
    ///
    /// ⚠The stop list is kept in sync so a session stays readable by a build that predates P1, and
    /// so "Convert to editable stops" and `.ggr` export have something to read. It is DERIVED —
    /// nothing reads it back while segments exist.
    pub(crate) fn store_segments(&mut self, g: &fractadyne_color::segment::Gradient) {
        self.coloring.custom_segments = g
            .segments
            .iter()
            .map(|s| fractadyne_state::PaletteSegment {
                left: s.left,
                mid: s.mid,
                right: s.right,
                left_color: s.left_color,
                right_color: s.right_color,
                blend: s.blend.as_u8(),
                space: s.space.as_u8(),
                blend_params: s.blend.params(),
            })
            .collect();
        self.coloring.custom_palette =
            g.to_stops().into_iter().map(|(pos, c)| [pos, c[0], c[1], c[2]]).collect();
    }

    /// Store a gradient as segments (the lossless path), and keep a stop-list approximation beside
    /// it so "Convert to editable stops" has something to hand the editor.
    pub(crate) fn set_custom_segments(&mut self, g: &fractadyne_color::segment::Gradient) {
        self.coloring.custom_segments = g
            .segments
            .iter()
            .map(|s| fractadyne_state::PaletteSegment {
                left: s.left,
                mid: s.mid,
                right: s.right,
                left_color: s.left_color,
                right_color: s.right_color,
                blend: s.blend.as_u8(),
                space: s.space.as_u8(),
                blend_params: s.blend.params(),
            })
            .collect();
        self.coloring.custom_palette =
            g.to_stops().into_iter().map(|(pos, c)| [pos, c[0], c[1], c[2]]).collect();
        self.coloring.custom_palette_flat = false;
        self.coloring.use_custom_palette = true;
        self.coloring.palette_rev = self.coloring.palette_rev.wrapping_add(1);
    }

    pub(crate) fn custom_gradient(&self) -> fractadyne_color::segment::Gradient {
        use fractadyne_color::segment::Gradient;
        // ⭐**Since P1 the SEGMENTS are the custom gradient.** Every path that can reach the editor
        // — session load, the GUI imports, paste, preset copy — calls
        // `rebuild_segments_from_palette` (or `store_segments`) so this branch is the one taken.
        //
        // ⚠**The stop/band branches below stay as a SAFETY NET, deliberately.** A render-only path
        // that sets `custom_palette` without rebuilding (the `--palette-*` CLI flags, which exit
        // before any editor exists) still renders correctly, and so would a future path that forgot.
        // They produce exactly what building segments from the same list produces — that is what
        // makes the migration lossless — so the net can never disagree with the branch above.
        if !self.coloring.custom_segments.is_empty() {
            return segments_to_gradient("Imported", &self.coloring.custom_segments);
        }
        if self.coloring.custom_palette.is_empty() {
            let p = &fractadyne_color::PRESETS[self.coloring.palette_idx];
            return Gradient::from_stops(p.name, p.stops);
        }
        if self.coloring.custom_palette_flat {
            // ⭐A `.map` import: the entries are a LOOKUP TABLE, so they become one flat band each
            // in file order and the stored positions are not consulted. Blending them would smear
            // exactly the hard steps the format is defined by.
            let colors: Vec<[f32; 3]> =
                self.coloring.custom_palette.iter().map(|s| [s[1], s[2], s[3]]).collect();
            return Gradient::from_bands("Imported", &colors);
        }
        let stops: Vec<(f32, [f32; 3])> = self
            .coloring
            .custom_palette
            .iter()
            .map(|s| (s[0], [s[1], s[2], s[3]]))
            .collect();
        Gradient::from_stops("Custom", &stops)
    }

    /// The given preset's stops as editable `[pos, r, g, b]` rows (to seed the editor).
    pub(crate) fn preset_as_stops(&self, idx: usize) -> Vec<[f32; 4]> {
        fractadyne_color::PRESETS[idx.min(fractadyne_color::PRESETS.len() - 1)]
            .stops
            .iter()
            .map(|(pos, c)| [*pos, c[0], c[1], c[2]])
            .collect()
    }
}
