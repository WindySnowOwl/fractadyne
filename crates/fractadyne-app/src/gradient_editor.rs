//! The gradient editor window and its eyedropper.

use super::*;

impl FractadyneApp {
    /// Advance an in-progress eyedropper pick by one frame, and draw the picking overlay.
    ///
    /// ⭐⭐**The full-screen overlay is not decoration — it is the INPUT GUARD.** While picking,
    /// the click that takes the color is detected from the OS, not from egui; if the pointer
    /// happens to be over our own window, egui would ALSO deliver that click to whatever is
    /// underneath — zooming the fractal, or dragging a stop, at the same moment as the pick. A
    /// foreground `Area` that senses clicks absorbs them, so one gesture cannot mean two things.
    fn poll_eyedropper(&mut self, ctx: &egui::Context) {
        use crate::eyedropper::{self, PickStep};
        // A color picker popup asking to sample into itself (see `color_field`).
        if let Some(Some(target)) =
            ctx.data_mut(|d| d.get_temp::<Option<egui::Id>>(egui::Id::new("eyedrop_request")))
        {
            ctx.data_mut(|d| {
                d.remove_temp::<Option<egui::Id>>(egui::Id::new("eyedrop_request"));
            });
            if self.coloring.eyedrop.is_none() {
                self.coloring.eyedrop = Some(eyedropper::Pick::default());
                self.coloring.eyedrop_into = Some(target);
            }
        }
        let Some(pick) = self.coloring.eyedrop else {
            return;
        };
        // The pointer is elsewhere, so nothing will wake us: drive the polling ourselves.
        ctx.request_repaint();
        let esc = eyedropper::escape_down() || ctx.input(|i| i.key_down(egui::Key::Escape));
        let sample = eyedropper::sample_under_cursor();
        match eyedropper::step(pick, eyedropper::primary_button_down(), esc, sample) {
            PickStep::Take(c) => {
                self.coloring.eyedrop = None;
                // Asked for by a picker popup: hand it back there rather than applying it to the
                // selected stop, so the user can still judge it and Cancel out.
                if let Some(target) = self.coloring.eyedrop_into.take() {
                    ctx.data_mut(|d| d.insert_temp(target.with("picked"), c));
                } else if let Some(mut g) = self.editable_gradient() {
                    let i = self.coloring.sel_stop.min(g.stop_count().saturating_sub(1));
                    g.set_stop_color(i, c);
                    self.store_segments(&g);
                    self.coloring.palette_rev = self.coloring.palette_rev.wrapping_add(1);
                    self.coloring.use_custom_palette = true;
                }
            }
            PickStep::Cancel => {
                self.coloring.eyedrop = None;
                self.coloring.eyedrop_into = None;
            }
            PickStep::Continue(p) => {
                self.coloring.eyedrop = Some(p);
                let screen = ctx.screen_rect();
                // ⭐⭐**A real eyedropper cursor, and only where one is possible.** Inside our own
                // window we hide the system cursor and draw the pipette glyph ourselves, with its
                // tip on the sampled pixel. Outside it, the pointer is over ANOTHER application's
                // window and that application owns the cursor — the only way to change it there is
                // `SetSystemCursor`, which swaps it desktop-wide and leaves the user's cursor
                // broken if we crash before restoring it. Not worth a cursor.
                // ⚠There is no eyedropper in the CSS/winit cursor set either, so `Crosshair` is
                // the honest fallback rather than a second-best pipette.
                let pointer = ctx
                    .input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()))
                    .filter(|p| screen.contains(*p));
                ctx.set_cursor_icon(match pointer {
                    Some(_) => egui::CursorIcon::None,
                    None => egui::CursorIcon::Crosshair,
                });
                egui::Area::new(egui::Id::new("eyedropper_overlay"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(screen.min)
                    .show(ctx, |ui| {
                        ui.allocate_response(screen.size(), egui::Sense::click_and_drag());
                        // A banner rather than a cursor-following swatch: the pointer is over
                        // another application, and drawing next to it would mean an overlay window
                        // tracking the cursor across the desktop — far more machinery, and it
                        // would cover the very pixel being sampled.
                        let pr = ui.painter();
                        let text = match p.preview {
                            Some(c) => tr!(app_eyedropper_banner_color, hex = hex_of(c)),
                            None => tr!(app_eyedropper_banner),
                        };
                        let galley = pr.layout_no_wrap(
                            text,
                            egui::FontId::proportional(14.0),
                            ui.visuals().strong_text_color(),
                        );
                        let pad = egui::vec2(12.0, 8.0);
                        let sw = 22.0_f32;
                        let size = galley.size() + pad * 2.0 + egui::vec2(sw + 8.0, 0.0);
                        let rect = egui::Rect::from_center_size(
                            egui::pos2(screen.center().x, screen.min.y + 46.0),
                            size,
                        );
                        pr.rect_filled(rect, 6.0, ui.visuals().window_fill);
                        pr.rect_stroke(
                            rect,
                            6.0,
                            egui::Stroke::new(1.0_f32, BRAND_ACCENT),
                            egui::StrokeKind::Inside,
                        );
                        if let Some(c) = p.preview {
                            let s = egui::Rect::from_min_size(
                                rect.min + pad,
                                egui::vec2(sw, galley.size().y),
                            );
                            pr.rect_filled(s, 3.0, stop_color32(c));
                            pr.rect_stroke(
                                s,
                                3.0,
                                egui::Stroke::new(1.0_f32, ui.visuals().weak_text_color()),
                                egui::StrokeKind::Inside,
                            );
                        }
                        pr.galley(rect.min + pad + egui::vec2(sw + 8.0, 0.0), galley, egui::Color32::PLACEHOLDER);

                        // The drawn cursor. ⚠Rendered TWICE — a dark copy one pixel down-right,
                        // then the accent on top — because it floats over the user's own gradient
                        // and a single-color glyph disappears against half of it. The glyph's
                        // bottom-left is the pipette's tip, so that corner sits on the pointer and
                        // the sample it names is the pixel under it.
                        if let Some(at) = pointer {
                            for (off, col) in [
                                (egui::vec2(1.0, 1.0), egui::Color32::from_black_alpha(180)),
                                (egui::Vec2::ZERO, BRAND_ACCENT),
                            ] {
                                pr.text(
                                    at + off,
                                    egui::Align2::LEFT_BOTTOM,
                                    crate::icons::PICK,
                                    egui::FontId::proportional(20.0),
                                    col,
                                );
                            }
                        }
                    });
            }
        }
    }

    /// The custom-gradient editor window.
    ///
    /// ⭐⭐**P3′ — the editor is organized around a SELECTION** (`design/gradient-curves.md` §9).
    /// Before this it drew one row per stop and one row per segment, so every parameter of every
    /// segment was resident at once and nothing could be drawn large enough to read — the curve
    /// preview that exists to compensate for undecodable blend names was **30×16 px**, and the two
    /// lists could only be aligned by counting. Now the surfaces share **one axis**: the baked
    /// gradient, the markers that sit on it, and a ribbon of per-segment curves; clicking either a
    /// marker or a cell selects, and the selection alone gets full-size controls.
    ///
    /// ⭐**P3″ adds the four things the author asked for after using it**: a RING view (a palette
    /// is cycled, so it is topologically a circle and the seam only exists in that view), an ADD
    /// lane above the bar whose line is itself the click target, a REMOVE control under the
    /// selection, and Save / Cancel over a named gradient library.
    ///
    /// ⚠**No model change lives here.** Every edit goes through the same `Gradient` operations P1
    /// introduced, so the editor must not move a pixel of any existing gradient.
    pub(crate) fn palette_editor_window(&mut self, ctx: &egui::Context) {
        self.poll_eyedropper(ctx);
        if !self.coloring.palette_editor_open {
            // A pick cannot outlive the window it feeds — otherwise the overlay would keep the
            // whole app captured with no visible way back.
            self.coloring.eyedrop = None;
            return;
        }
        // ⭐**Cancel needs a baseline, and it has to be taken HERE, before anything changes.** The
        // editor is opened from two places (Color ▸ Edit gradient… and the panel's button), and
        // both only OPEN it: none of them can forget the baseline, or change the palette ahead of
        // it, and it is always "as it was when you opened it" rather than as of some earlier edit.
        if self.coloring.editor_baseline.is_none() {
            self.coloring.editor_baseline = Some(GradientBaseline {
                segments: self.coloring.custom_segments.clone(),
                palette: self.coloring.custom_palette.clone(),
                flat: self.coloring.custom_palette_flat,
                use_custom: self.coloring.use_custom_palette,
                use_duotone: self.coloring.use_duotone,
                use_binary: self.coloring.use_binary,
                name: self.coloring.gradient_name.clone(),
            });
            // ⭐⭐**The editor starts from the gradient ON SCREEN.** It used to start from the
            // custom gradient whenever one existed, however long ago it was last shown: choose
            // Ember after editing another gradient, click "Edit gradient…", and the editor opened
            // on the old one and put it back on screen in place of Ember (user, 2026-11-02). So a
            // preset, the duotone ramp or Binary's flat color is copied in as the custom gradient;
            // a custom or saved gradient on screen is edited as it stands.
            // (Before 2026-09-16 a preset gave the editor nothing at all to select — no markers, an
            // empty ring, color controls waiting on an "Add stop" — which is why a preset has to be
            // copied in rather than shown.)
            let showing_custom =
                self.coloring.use_custom_palette && !self.coloring.use_duotone && !self.coloring.use_binary;
            if showing_custom && self.coloring.custom_segments.is_empty() {
                // A stop list with no segments (a render-only CLI path): the same gradient, editable.
                self.rebuild_segments_from_palette();
            }
            if !showing_custom || self.coloring.custom_segments.is_empty() {
                let g = self.chosen_gradient();
                self.coloring.custom_palette_flat = false;
                // Replaces the segments AND the stop list: a stop-setting path, per the rule on
                // `custom_segments`.
                self.store_segments(&g);
                // ⚠⚠**The name goes with the gradient it named.** Kept, it would make Save read
                // "Update" and overwrite that saved gradient with this one's edits.
                self.coloring.gradient_name.clear();
                self.coloring.use_custom_palette = true;
                self.coloring.use_duotone = false;
                self.coloring.use_binary = false;
                self.coloring.sel_stop = 0;
                self.coloring.sel_segment = 0;
            }
            // ⭐**Bézier by default, applied where it is observable.** Every plain segment becomes
            // an unbent Bézier the moment the editor opens, so selecting any of them shows
            // draggable handles rather than a named curve you must convert first. It renders
            // identically — the identity ease is answered exactly — and it happens HERE, not in
            // `Segment::linear`, because doing it in the constructor put it on the goldens' path and
            // drifted the corpus to 8/38 on a midpoint rounding difference. See
            // `segment::DEFAULT_BLEND`. ⚠After the baseline, so Cancel undoes it too.
            if let Some(mut g) = self.editable_gradient() {
                g.promote_linear_to_bezier();
                self.store_segments(&g);
            }
            self.coloring.palette_rev = self.coloring.palette_rev.wrapping_add(1);
        }
        let mut open = self.coloring.palette_editor_open;
        let mut changed = false;
        let mut cancelled = false;
        let mut close_after = false;
        egui::Window::new(tr!(app_gradient_title))
            .id(egui::Id::new("fractadyne.gradient_editor"))
            .open(&mut open)
            .resizable(false)
            .default_width(520.0)
            .show(ctx, |ui| {
                // ⚠**The width is CAPPED here, not left to `default_width`.** A non-resizable egui
                // window sizes to its widest child, so the editor's width was being set by
                // whichever label happened to be longest — the paste hint, then the rich-gradient
                // notice — and every copy edit silently resized it. Capping makes long labels WRAP
                // instead, and makes the strip a KNOWN width, which is what the ~15 px marker
                // spacing at the 32-stop cap is calculated against.
                // ⭐⭐**The content scrolls; the action row does NOT.** On a short display the
                // editor is taller than the screen, and egui simply clips a window that does not
                // fit — so OK and Cancel, which live at the bottom, were the first things to go.
                // A dialog whose commit you cannot reach is worse than one that is cramped.
                // ⚠The scroll area is capped against the SCREEN, not given a constant, so it uses
                // whatever height there is and only scrolls when there genuinely is not enough.
                let max_scroll = (ui.ctx().screen_rect().height() - 150.0).max(240.0);
                egui::ScrollArea::vertical()
                    .max_height(max_scroll)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                ui.set_max_width(496.0);

                // Add lane, gradient bar, marker lane, remove lane, segment ribbon, curve canvas,
                // and the ring that replaces the first four.
                const ADD_H: f32 = 15.0;
                const BAR_H: f32 = 30.0;
                const LANE_H: f32 = 17.0;
                const REM_H: f32 = 15.0;
                const RIBBON_H: f32 = 34.0;
                // ⚠240, not the original 168: the row of TWO color fields under it has
                // to fit, and 168 clipped the second one mid-hex. 200 still truncated
                // `#e64d05` to `#e64c` — a monospace `#rrggbb` needs ~74 px, and there
                // are two of them plus their swatches.
                const CANVAS: f32 = 240.0;
                const RING_H: f32 = 230.0;
                // The ring's furniture, all measured out from the annulus's outer edge: markers
                // sit in `outer+1 .. outer+11` pointing inward, and the ADD TRACK is the circle
                // beyond them. ⚠They must not overlap, or grabbing a marker would add a stop.
                const RING_TRACK_GAP: f32 = 19.0;
                const RING_TRACK_TOL: f32 = 8.0;
                // ⊕ and ⊖ live in the HOLE, which is otherwise dead space — and it is the one
                // place on a ring that is not a position, so a button there cannot be mistaken for
                // one. `RING_BTN_DX` is their offset either side of center.
                const RING_BTN_DX: f32 = 17.0;
                const RING_BTN_HIT: f32 = 12.0;
                // How near a marker the pointer must be to grab it. ⚠At the 32-stop cap the
                // markers are ~15 px apart, so these ranges OVERLAP — which is exactly why
                // `pick_stop` takes the nearest rather than the first in range.
                const CATCH_PX: f32 = 9.0;

                let accent = crate::theme::ui_accent(ui.ctx());
                let weak = ui.visuals().weak_text_color();
                let sunken = ui.visuals().extreme_bg_color;
                let full_w = ui.available_width();

                let mut grad = self.editable_gradient();
                let count = grad.as_ref().map_or(0, |g| g.stop_count());
                let editable = count > 0 && count <= EDITOR_MAX_STOPS;
                let stop_positions = |g: &fractadyne_color::segment::Gradient| -> Vec<f32> {
                    (0..g.stop_count()).filter_map(|i| g.stop(i).map(|(p, _)| p)).collect()
                };

                // ⚠An import can shorten the gradient under a stale selection, so clamp before
                // anything indexes with it.
                self.coloring.sel_stop = self.coloring.sel_stop.min(count.saturating_sub(1));
                if let Some(g) = grad.as_ref() {
                    self.coloring.sel_segment =
                        self.coloring.sel_segment.min(g.segments.len().saturating_sub(1));
                }

                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr!(app_gradient_view)).weak().small());
                    ui.selectable_value(
                        &mut self.coloring.ring_view,
                        false,
                        format!("{} {}", crate::icons::VIEW_BAR, tr!(app_gradient_view_bar)),
                    )
                        .on_hover_text(tr!(app_gradient_view_bar_hover));
                    ui.selectable_value(
                        &mut self.coloring.ring_view,
                        true,
                        format!("{} {}", crate::icons::VIEW_RING, tr!(app_gradient_view_ring)),
                    )
                        .on_hover_text(tr!(app_gradient_view_ring_hover));
                });
                ui.add_space(3.0);

                // ⭐⭐**The press origin, not the pointer position.** `drag_started` does not fire
                // until the pointer has already moved past egui's threshold — and the drift is
                // unbounded, being however far a flick traveled in one frame. Hit-testing where
                // the pointer IS grabs the neighboring stop, or (on a gradient with few, widely
                // spaced stops) nothing at all, which cancels the drag silently and leaves the
                // stop sitting still. That was the reported "drag points hang up". See
                // `gradient_strip.rs`, which pins the size of that gap.
                let press = ui.input(|i| i.pointer.press_origin());

                let ring = self.coloring.ring_view;
                // ── Allocate ────────────────────────────────────────────────────────────────
                //
                // Allocated first, interacted with second, painted third. A drag therefore edits
                // and REDRAWS in the same frame; painting as we allocate would leave every marker
                // trailing the pointer by one.
                let add_lane = (editable && !ring).then(|| {
                    ui.allocate_exact_size(egui::vec2(full_w, ADD_H), egui::Sense::click())
                });
                let bar = (!ring).then(|| {
                    ui.allocate_exact_size(egui::vec2(full_w, BAR_H), egui::Sense::hover()).0
                });
                let lane = (editable && !ring).then(|| {
                    ui.allocate_exact_size(
                        egui::vec2(full_w, LANE_H),
                        egui::Sense::click_and_drag(),
                    )
                });
                let rem_lane = (editable && !ring).then(|| {
                    ui.allocate_exact_size(egui::vec2(full_w, REM_H), egui::Sense::click())
                });
                let ring_area = ring.then(|| {
                    ui.allocate_exact_size(
                        egui::vec2(full_w, RING_H),
                        egui::Sense::click_and_drag(),
                    )
                });
                let ribbon = editable.then(|| {
                    ui.add_space(3.0);
                    ui.allocate_exact_size(egui::vec2(full_w, RIBBON_H), egui::Sense::click())
                });

                // ⚠The strip's x-axis is shared by the bar, both lanes and the RIBBON — and in
                // ring mode the first three do not exist, so the ribbon has to be able to define
                // it. Everything here is allocated at `full_w`, so any of them gives the same
                // answer; taking it from a real rect rather than from `full_w` alone keeps the
                // ribbon aligned with the markers when a future layout indents one of them.
                let (x0, w) = match bar
                    .or(add_lane.as_ref().map(|(r, _)| *r))
                    .or(ribbon.as_ref().map(|(r, _)| *r))
                {
                    Some(r) => (r.min.x, r.width()),
                    None => (ui.min_rect().min.x, full_w),
                };
                // The ring's geometry, shared by its interaction and its painting.
                // ⚠The margin has to clear the ADD TRACK, not just the annulus — the track sits
                // `RING_TRACK_GAP` beyond `outer` and its click band another `RING_TRACK_TOL`
                // past that, so a margin sized for the annulus alone would put half the track
                // outside the widget and make it unclickable from above and below.
                let ring_geo = ring_area.as_ref().map(|(r, _)| {
                    let c = r.center();
                    let outer =
                        (r.height() * 0.5 - RING_TRACK_GAP - RING_TRACK_TOL - 3.0).max(20.0);
                    (c.x, c.y, outer)
                });

                // ── Interaction: add lane (the line above the bar IS the button) ─────────────
                if let (Some((rect, resp)), Some(g0)) = (add_lane.as_ref(), grad.clone()) {
                    // ⭐The `+` glyph sits at the right end as the affordance; the LINE is the
                    // target, because "click where you want it" is the whole point — a button
                    // would have to guess the position, which is what `Add stop` already does.
                    let plus_hit = resp
                        .interact_pointer_pos()
                        .is_some_and(|p| p.x > rect.max.x - 18.0);
                    if let (true, Some(p)) = (resp.clicked(), press.or(resp.interact_pointer_pos()))
                    {
                        if count < EDITOR_MAX_STOPS {
                            let mut g = g0.clone();
                            let at = if plus_hit {
                                // The `+` itself has no position, so it splits the widest gap —
                                // the same rule as the `Add stop` button.
                                g.segments
                                    .iter()
                                    .max_by(|a, b| {
                                        (a.right - a.left).total_cmp(&(b.right - b.left))
                                    })
                                    .map(|s| 0.5 * (s.left + s.right))
                                    .unwrap_or(0.5)
                            } else {
                                strip_pos(p.x, x0, w)
                            };
                            if let Some(i) = g.insert_stop(at) {
                                self.store_segments(&g);
                                self.coloring.sel_stop = i;
                                self.coloring.sel_segment =
                                    segment_for_stop(i, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                    }
                    resp.clone().on_hover_text(tr!(app_gradient_add_lane_hover));
                }

                // ── Interaction: the marker lane ────────────────────────────────────────────
                if let (Some((_, resp)), Some(g0)) = (lane.as_ref(), grad.clone()) {
                    let positions = stop_positions(&g0);
                    let n_seg = g0.segments.len();
                    // ⚠`press` for HIT-TESTING (what did the user grab), the live pointer for
                    // POSITION (where are they putting it). Conflating the two is the bug.
                    let hit = press
                        .or_else(|| resp.interact_pointer_pos())
                        .and_then(|p| pick_stop(&positions, p.x, x0, w, CATCH_PX));
                    if resp.drag_started() {
                        self.coloring.drag_stop = hit;
                        // ⭐**A drag that grabbed no marker rotates the whole gradient.** On the bar
                        // it reads as sliding the strip under its own scale; what leaves one end
                        // comes back at the other, because a palette is cycled and the strip is a
                        // ring cut open at the seam.
                        if hit.is_none() {
                            if let Some(p) = press.or_else(|| resp.interact_pointer_pos()) {
                                self.rotate_drag_start(strip_pos(p.x, x0, w));
                            }
                        }
                    }
                    if let (true, Some(i)) = (resp.clicked() || resp.drag_started(), hit) {
                        self.coloring.sel_stop = i;
                        self.coloring.sel_segment = segment_for_stop(i, n_seg);
                    }
                    if let Some(p) = resp.interact_pointer_pos() {
                        // ⭐**Double-click on bare strip inserts a stop there**, kept alongside the
                        // add lane: the lane is the discoverable route, this is the fast one.
                        if resp.double_clicked() && hit.is_none() && count < EDITOR_MAX_STOPS {
                            let mut g = g0.clone();
                            if let Some(i) = g.insert_stop(strip_pos(p.x, x0, w)) {
                                self.store_segments(&g);
                                self.coloring.sel_stop = i;
                                self.coloring.sel_segment =
                                    segment_for_stop(i, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                        if let (true, Some(i)) = (resp.secondary_clicked(), hit) {
                            let mut g = g0.clone();
                            g.remove_stop(i); // a no-op on an end stop, by contract
                            if g.stop_count() < count {
                                self.store_segments(&g);
                                self.coloring.sel_stop =
                                    sel_after_remove(self.coloring.sel_stop, i, g.stop_count());
                                self.coloring.sel_segment =
                                    segment_for_stop(self.coloring.sel_stop, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                        if let (true, Some(i)) = (resp.dragged(), self.coloring.drag_stop) {
                            let mut g = grad.clone().unwrap_or_else(|| g0.clone());
                            g.set_stop_position(i, strip_pos(p.x, x0, w));
                            self.store_segments(&g);
                            grad = self.editable_gradient();
                            changed = true;
                        } else if resp.dragged() && self.coloring.rot_drag.is_some()
                            && self.rotate_drag_to(strip_pos(p.x, x0, w)) {
                                grad = self.editable_gradient();
                                changed = true;
                            }
                    }
                    if resp.drag_stopped() {
                        self.coloring.drag_stop = None;
                        self.coloring.rot_drag = None;
                    }
                    // Arrow-key nudge, only while the strip itself holds focus — the same keys
                    // pan the fractal, and stealing them whenever the window is open would be a
                    // worse bug than the one this fixes.
                    if resp.has_focus() {
                        let (l, r, fine) = ui.input(|i| {
                            (
                                i.key_pressed(egui::Key::ArrowLeft),
                                i.key_pressed(egui::Key::ArrowRight),
                                i.modifiers.shift,
                            )
                        });
                        if l != r {
                            let step = if l { -nudge_step(fine) } else { nudge_step(fine) };
                            let i = self.coloring.sel_stop;
                            if let Some(mut g) = grad.clone() {
                                if let Some((p, _)) = g.stop(i) {
                                    g.set_stop_position(i, p + step);
                                    self.store_segments(&g);
                                    grad = self.editable_gradient();
                                    changed = true;
                                }
                            }
                        }
                    }
                    // The same grab cursor as the ring, for the same reason.
                    if self.coloring.rot_drag.is_some() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    } else if let (true, Some(p)) = (resp.hovered(), ui.ctx().pointer_hover_pos()) {
                        if pick_stop(&positions, p.x, x0, w, CATCH_PX).is_none() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        }
                    }
                    resp.clone().on_hover_text(tr!(app_gradient_strip_hover));
                }

                // ── Interaction: the remove lane (a ⊖ under the selection) ──────────────────
                if let (Some((rect, resp)), Some(g0)) = (rem_lane.as_ref(), grad.clone()) {
                    let i = self.coloring.sel_stop;
                    let removable = i > 0 && i + 1 < count;
                    let at = g0.stop(i).map(|(p, _)| strip_x(p, x0, w));
                    if let (true, true, Some(px), Some(p)) =
                        (resp.clicked(), removable, at, press.or(resp.interact_pointer_pos()))
                    {
                        // ⚠A generous target: the glyph is 7 px across and it tracks a marker the
                        // user may have just dragged, so the click zone is the width of the
                        // marker's own catch radius rather than the drawn circle.
                        if (p.x - px).abs() <= CATCH_PX && rect.contains(p) {
                            let mut g = g0.clone();
                            g.remove_stop(i);
                            if g.stop_count() < count {
                                self.store_segments(&g);
                                self.coloring.sel_stop = sel_after_remove(i, i, g.stop_count());
                                self.coloring.sel_segment =
                                    segment_for_stop(self.coloring.sel_stop, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                    }
                    if removable {
                        resp.clone().on_hover_text(tr!(app_gradient_remove_selected_hover));
                    }
                }

                // ── Interaction: the ring ───────────────────────────────────────────────────
                if let (Some((_, resp)), Some((cx, cy, r)), Some(g0)) =
                    (ring_area.as_ref(), ring_geo, grad.clone())
                {
                    let positions = stop_positions(&g0);
                    let n_seg = g0.segments.len();
                    let hit = press.or_else(|| resp.interact_pointer_pos()).and_then(|p| {
                        pick_stop_ring(&positions, cx, cy, r, p.x, p.y, CATCH_PX + 3.0)
                    });
                    if resp.drag_started() {
                        self.coloring.drag_stop = hit;
                        // ⭐**Grab the ring anywhere but a marker and it spins.** ⚠Tested against
                        // the PRESS ORIGIN, and against the track and the two hole buttons as well
                        // as the markers: those are click targets, and a press that slips a few
                        // pixels off one must do nothing rather than rotate the gradient the user
                        // was trying to add a stop to.
                        if hit.is_none() {
                            if let Some(p) = press.or_else(|| resp.interact_pointer_pos()) {
                                let on_ctl = p.distance(egui::pos2(cx - RING_BTN_DX, cy))
                                    <= RING_BTN_HIT
                                    || p.distance(egui::pos2(cx + RING_BTN_DX, cy)) <= RING_BTN_HIT
                                    || on_ring_track(
                                        cx,
                                        cy,
                                        r + RING_TRACK_GAP,
                                        p.x,
                                        p.y,
                                        RING_TRACK_TOL,
                                    );
                                if !on_ctl {
                                    self.rotate_drag_start(ring_pos(cx, cy, p.x, p.y));
                                }
                            }
                        }
                    }
                    if let (true, Some(i)) = (resp.clicked() || resp.drag_started(), hit) {
                        self.coloring.sel_stop = i;
                        self.coloring.sel_segment = segment_for_stop(i, n_seg);
                    }
                    if let Some(p) = resp.interact_pointer_pos() {
                        let at = ring_pos(cx, cy, p.x, p.y);
                        // ⭐**The ring's add/remove controls.** Before these the only way to add or
                        // remove a stop here was a double-click or a right-click — gestures with
                        // nothing on screen to suggest them, so the ring was a view you could
                        // only rearrange, never build. These mirror the bar exactly: a TRACK you
                        // click at the position you want, and a ⊕/⊖ pair for "somewhere sensible"
                        // and "this one".
                        //
                        // ⚠**Order matters.** The buttons sit inside the hole and the track
                        // outside the markers, so they cannot overlap — but a marker grab must
                        // still be tested before the track, or a marker drawn near it would insert
                        // instead of moving.
                        let btn_plus = egui::pos2(cx - RING_BTN_DX, cy);
                        let btn_minus = egui::pos2(cx + RING_BTN_DX, cy);
                        let on_plus = p.distance(btn_plus) <= RING_BTN_HIT;
                        let on_minus = p.distance(btn_minus) <= RING_BTN_HIT;
                        let on_track = on_ring_track(
                            cx,
                            cy,
                            r + RING_TRACK_GAP,
                            p.x,
                            p.y,
                            RING_TRACK_TOL,
                        );
                        if resp.clicked() && (on_plus || on_track) && count < EDITOR_MAX_STOPS {
                            let mut g = g0.clone();
                            // ⚠The ⊕ has no position of its own — it is a button, not a place —
                            // so it splits the widest segment, the same rule `Add stop` uses.
                            let where_ = if on_plus {
                                g.segments
                                    .iter()
                                    .max_by(|a, b| {
                                        (a.right - a.left).total_cmp(&(b.right - b.left))
                                    })
                                    .map(|s| 0.5 * (s.left + s.right))
                                    .unwrap_or(0.5)
                            } else {
                                at
                            };
                            if let Some(i) = g.insert_stop(where_) {
                                self.store_segments(&g);
                                self.coloring.sel_stop = i;
                                self.coloring.sel_segment =
                                    segment_for_stop(i, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                        if resp.clicked() && on_minus {
                            let i = self.coloring.sel_stop;
                            let mut g = g0.clone();
                            g.remove_stop(i); // a no-op on an end stop, by contract
                            if g.stop_count() < count {
                                self.store_segments(&g);
                                self.coloring.sel_stop = sel_after_remove(i, i, g.stop_count());
                                self.coloring.sel_segment =
                                    segment_for_stop(self.coloring.sel_stop, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                        if resp.clicked() && hit.is_none() && !on_plus && !on_minus && !on_track {
                            if let Some(i) = pick_segment(&positions, at) {
                                self.coloring.sel_segment = i;
                            // ⚠**The stop selection has to follow.** Selecting a segment used to
                            // leave `sel_stop` wherever it was, so the panel could read
                            // "Segment 3 of 10 · 0.001→0.150" over a stop row for stop 1 — a
                            // color belonging to neither end of the segment on screen. Segment
                            // `i`'s left endpoint IS stop `i`.
                            self.coloring.sel_stop = i;
                            }
                        }
                        // ⚠Guarded against the track and the buttons too: a double-click on
                        // the track already inserted once via `clicked()`, and firing again
                        // here would silently add TWO stops for one gesture.
                        if resp.double_clicked()
                            && hit.is_none()
                            && !on_plus
                            && !on_minus
                            && !on_track
                            && count < EDITOR_MAX_STOPS
                        {
                            let mut g = g0.clone();
                            if let Some(i) = g.insert_stop(at) {
                                self.store_segments(&g);
                                self.coloring.sel_stop = i;
                                self.coloring.sel_segment =
                                    segment_for_stop(i, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                        if let (true, Some(i)) = (resp.secondary_clicked(), hit) {
                            let mut g = g0.clone();
                            g.remove_stop(i);
                            if g.stop_count() < count {
                                self.store_segments(&g);
                                self.coloring.sel_stop =
                                    sel_after_remove(self.coloring.sel_stop, i, g.stop_count());
                                self.coloring.sel_segment =
                                    segment_for_stop(self.coloring.sel_stop, g.segments.len());
                                grad = self.editable_gradient();
                                changed = true;
                            }
                        }
                        if let (true, Some(i)) = (resp.dragged(), self.coloring.drag_stop) {
                            let mut g = grad.clone().unwrap_or_else(|| g0.clone());
                            g.set_stop_position(i, at);
                            self.store_segments(&g);
                            grad = self.editable_gradient();
                            changed = true;
                        } else if resp.dragged() && self.coloring.rot_drag.is_some()
                            && self.rotate_drag_to(at) {
                                grad = self.editable_gradient();
                                changed = true;
                            }
                    }
                    if resp.drag_stopped() {
                        self.coloring.drag_stop = None;
                        self.coloring.rot_drag = None;
                    }
                    // ⭐The cursor is the affordance that says WHERE: an open hand over the band
                    // that rotates, a closed one while it is turning. The curved arrows in the hole
                    // say what the gesture does; without the cursor they would not say where to put
                    // the pointer.
                    if self.coloring.rot_drag.is_some() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    } else if let (true, Some(p)) =
                        (resp.hovered(), ui.ctx().pointer_hover_pos())
                    {
                        let d = p.distance(egui::pos2(cx, cy));
                        let on_band = d <= r + 12.0 && d >= r * 0.55;
                        let on_marker =
                            pick_stop_ring(&stop_positions(&g0), cx, cy, r, p.x, p.y, CATCH_PX + 3.0)
                                .is_some();
                        let on_track =
                            on_ring_track(cx, cy, r + RING_TRACK_GAP, p.x, p.y, RING_TRACK_TOL);
                        if on_band && !on_marker && !on_track {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        }
                    }
                    resp.clone().on_hover_text(tr!(app_gradient_ring_hover));
                }

                // ── Interaction: the ribbon ─────────────────────────────────────────────────
                if let (Some((_, resp)), Some(g0)) = (ribbon.as_ref(), grad.clone()) {
                    if let (true, Some(p)) = (resp.clicked(), resp.interact_pointer_pos()) {
                        // ⚠By CELL, not by position: the cells are equal width, so mapping the
                        // click through `strip_pos` would select whichever segment happens to
                        // cover that fraction of the gradient — not the one under the pointer.
                        if let Some(i) = ribbon_cell(p.x, x0, w, g0.segments.len()) {
                            self.coloring.sel_segment = i;
                            // ⚠**The stop selection has to follow.** Selecting a segment used to
                            // leave `sel_stop` wherever it was, so the panel could read
                            // "Segment 3 of 10 · 0.001→0.150" over a stop row for stop 1 — a
                            // color belonging to neither end of the segment on screen. Segment
                            // `i`'s left endpoint IS stop `i`.
                            self.coloring.sel_stop = i;
                        }
                    }
                }

                // ── Paint ────────────────────────────────────────────────────────────────────
                //
                // ⚠Baked AFTER the interactions above, so an edit this frame shows this frame.
                let lut = self.custom_gradient().bake(fractadyne_color::segment::LUT_SIZE);
                let pr = ui.painter().clone();
                if let Some(rect) = bar {
                    paint_gradient(&pr, rect, &lut);
                    pr.rect_stroke(
                        rect,
                        2.0,
                        egui::Stroke::new(1.0_f32, BRAND_ACCENT),
                        egui::StrokeKind::Inside,
                    );
                    // ⭐⭐**Which span am I editing?** The ribbon highlights the selected cell, but
                    // the ribbon is a row of abstract curves — nothing tied the segment controls to
                    // a PLACE on the gradient, so "Segment 2 of 5 · 0.150→0.400" was a pair of
                    // numbers you had to convert yourself. This is a bracket under that span on the
                    // gradient itself.
                    // ⚠**A bracket, not a wash.** A translucent overlay across the span would
                    // tint the very colors the user is judging. This costs the bottom 3 px of a
                    // 30 px bar — the ring's version sits in clear space and costs nothing — which
                    // is a fair price for the span being readable off the gradient itself.
                    if let Some(seg) = grad
                        .as_ref()
                        .and_then(|g| g.segments.get(self.coloring.sel_segment))
                    {
                        let (a, b) = (strip_x(seg.left, x0, w), strip_x(seg.right, x0, w));
                        let y = rect.max.y - 2.0;
                        let st = egui::Stroke::new(3.0_f32, accent);
                        pr.line_segment([egui::pos2(a, y), egui::pos2(b, y)], st);
                        // End ticks, so a segment narrower than the stroke is still two marks
                        // rather than one dot.
                        for x in [a, b] {
                            pr.line_segment([egui::pos2(x, y), egui::pos2(x, y - 6.0)], st);
                        }
                    }
                }
                if let (Some((rect, _)), Some(g)) = (add_lane.as_ref(), grad.as_ref()) {
                    // The line, a tick under every existing stop (so the lane reads as belonging
                    // to the strip below it), and the ⊕ at the right end.
                    let y = rect.center().y;
                    let right = rect.max.x - 20.0;
                    pr.line_segment(
                        [egui::pos2(rect.min.x, y), egui::pos2(right, y)],
                        egui::Stroke::new(1.0_f32, weak),
                    );
                    for i in 0..g.stop_count() {
                        if let Some((p, _)) = g.stop(i) {
                            let x = strip_x(p, x0, w);
                            pr.line_segment(
                                [egui::pos2(x, y - 3.0), egui::pos2(x, y + 3.0)],
                                egui::Stroke::new(1.0_f32, weak.linear_multiply(0.7)),
                            );
                        }
                    }
                    let c = egui::pos2(rect.max.x - 8.0, y);
                    pr.circle_stroke(c, 6.0, egui::Stroke::new(1.4_f32, accent));
                    pr.line_segment(
                        [egui::pos2(c.x - 3.0, c.y), egui::pos2(c.x + 3.0, c.y)],
                        egui::Stroke::new(1.4_f32, accent),
                    );
                    pr.line_segment(
                        [egui::pos2(c.x, c.y - 3.0), egui::pos2(c.x, c.y + 3.0)],
                        egui::Stroke::new(1.4_f32, accent),
                    );
                }
                if let (Some((rect, _)), Some(g)) = (lane.as_ref(), grad.as_ref()) {
                    let sel = self.coloring.sel_stop;
                    for i in 0..g.stop_count() {
                        let Some((p, rgb)) = g.stop(i) else { continue };
                        let x = strip_x(p, x0, w);
                        let (top, bot) = (rect.min.y, rect.max.y - 2.0);
                        let half = if i == sel { 6.5 } else { 4.5 };
                        // The marker carries the stop's own color, so the strip reads as the
                        // gradient's handles rather than as a row of identical pins.
                        pr.add(egui::Shape::convex_polygon(
                            vec![
                                egui::pos2(x, top),
                                egui::pos2(x - half, bot),
                                egui::pos2(x + half, bot),
                            ],
                            stop_color32(rgb),
                            if i == sel {
                                egui::Stroke::new(2.0_f32, accent)
                            } else {
                                egui::Stroke::new(1.0_f32, weak)
                            },
                        ));
                        // ⭐The stop number the panel names, on the marker itself. ⚠Only for the
                        // SELECTED one: at the 32-stop cap the markers are ~15 px apart and a
                        // number under every one is a row of unreadable digits — the panel says
                        // which stop it means, so the picture only has to answer "where is that
                        // one?".
                        if i == sel {
                            // ⚠BESIDE the marker, not under it: the remove lane's ⊖ tracks the
                            // same x, so a number centered below the triangle lands on top of it.
                            pr.text(
                                egui::pos2(x + half + 2.0, top),
                                egui::Align2::LEFT_TOP,
                                format!("{}", i + 1),
                                egui::FontId::proportional(9.0),
                                accent,
                            );
                        }
                    }
                }
                if let (Some((rect, _)), Some(g)) = (rem_lane.as_ref(), grad.as_ref()) {
                    let i = self.coloring.sel_stop;
                    // ⚠Only for an interior stop. The two ends are pinned by contract, so a ⊖
                    // there would be an offer the editor cannot honor.
                    if i > 0 && i + 1 < count {
                        if let Some((p, _)) = g.stop(i) {
                            let c = egui::pos2(strip_x(p, x0, w), rect.center().y);
                            pr.circle_stroke(c, 6.0, egui::Stroke::new(1.4_f32, accent));
                            pr.line_segment(
                                [egui::pos2(c.x - 3.0, c.y), egui::pos2(c.x + 3.0, c.y)],
                                egui::Stroke::new(1.4_f32, accent),
                            );
                        }
                    }
                }
                if let (Some((rect, _)), Some((cx, cy, outer)), Some(g)) =
                    (ring_area.as_ref(), ring_geo, grad.as_ref())
                {
                    let _ = rect;
                    let inner = outer * 0.60;
                    // ⭐The annulus is drawn as wedges through the SAME `Lut` the GPU fetches
                    // from, exactly like the bar — one sampling path, so the two views cannot
                    // disagree about what the gradient looks like.
                    const WEDGES: usize = 240;
                    for k in 0..WEDGES {
                        let (t0, t1) = (k as f32 / WEDGES as f32, (k + 1) as f32 / WEDGES as f32);
                        let (ax, ay) = ring_point(cx, cy, outer, t0);
                        let (bx, by) = ring_point(cx, cy, outer, t1);
                        let (cx2, cy2) = ring_point(cx, cy, inner, t1);
                        let (dx, dy) = ring_point(cx, cy, inner, t0);
                        pr.add(egui::Shape::convex_polygon(
                            vec![
                                egui::pos2(ax, ay),
                                egui::pos2(bx, by),
                                egui::pos2(cx2, cy2),
                                egui::pos2(dx, dy),
                            ],
                            gradient_preview_color(&lut, 0.5 * (t0 + t1)),
                            egui::Stroke::NONE,
                        ));
                    }
                    pr.circle_stroke(
                        egui::pos2(cx, cy),
                        outer,
                        egui::Stroke::new(1.0_f32, BRAND_ACCENT),
                    );
                    pr.circle_stroke(
                        egui::pos2(cx, cy),
                        inner,
                        egui::Stroke::new(1.0_f32, BRAND_ACCENT),
                    );
                    // ⭐⭐**The seam, marked from OUTSIDE the color.** This is the join a cycled
                    // palette crosses on every sweep and the one thing the bar cannot show: on a
                    // bar the two ends are as far apart as they can be, while in the render they
                    // are adjacent.
                    // ⚠⚠**It used to be drawn straight THROUGH the annulus, covering the very
                    // transition it exists to point at** — the one place on the ring where you
                    // need to see the color is the one place a 1.5 px line was sitting. Now it is
                    // two ticks that stop at the ring's edges, so the join itself is unobstructed
                    // and the eye still knows where to look.
                    for (r0, r1) in [
                        (outer + 2.0, outer + RING_TRACK_GAP - 3.0),
                        (inner - 7.0, inner - 1.5),
                    ] {
                        pr.line_segment(
                            [egui::pos2(cx, cy - r0), egui::pos2(cx, cy - r1)],
                            egui::Stroke::new(1.5_f32, ui.visuals().warn_fg_color),
                        );
                    }
                    // ⭐**The add track** — the ring's answer to the bar's add line. Drawn as a
                    // dotted circle so it reads as a rail rather than as part of the gradient,
                    // with a tick under every existing stop for the same reason the bar's lane
                    // has them: it has to look like it belongs to the ring below it.
                    let track = outer + RING_TRACK_GAP;
                    const TICKS: usize = 96;
                    for k in 0..TICKS {
                        let t = k as f32 / TICKS as f32;
                        let (ax, ay) = ring_point(cx, cy, track, t);
                        let (bx, by) = ring_point(cx, cy, track, t + 0.5 / TICKS as f32);
                        pr.line_segment(
                            [egui::pos2(ax, ay), egui::pos2(bx, by)],
                            egui::Stroke::new(1.0_f32, weak),
                        );
                    }
                    for i in 0..g.stop_count() {
                        if let Some((p, _)) = g.stop(i) {
                            let (ax, ay) = ring_point(cx, cy, track - 3.0, p);
                            let (bx, by) = ring_point(cx, cy, track + 3.0, p);
                            pr.line_segment(
                                [egui::pos2(ax, ay), egui::pos2(bx, by)],
                                egui::Stroke::new(1.0_f32, weak.linear_multiply(0.7)),
                            );
                        }
                    }
                    // ⊕ and ⊖ in the hole. ⚠The hole is the ONE part of a ring that is not a
                    // position, so a button there cannot be mistaken for one — which is why they
                    // are not out on the rim beside the markers.
                    let removable = {
                        let i = self.coloring.sel_stop;
                        i > 0 && i + 1 < count
                    };
                    for (dx, minus, on) in [
                        (-RING_BTN_DX, false, count < EDITOR_MAX_STOPS),
                        (RING_BTN_DX, true, removable),
                    ] {
                        let c = egui::pos2(cx + dx, cy);
                        let col = if on { accent } else { weak.linear_multiply(0.5) };
                        pr.circle_stroke(c, 9.0, egui::Stroke::new(1.4_f32, col));
                        pr.line_segment(
                            [egui::pos2(c.x - 4.5, c.y), egui::pos2(c.x + 4.5, c.y)],
                            egui::Stroke::new(1.4_f32, col),
                        );
                        if !minus {
                            pr.line_segment(
                                [egui::pos2(c.x, c.y - 4.5), egui::pos2(c.x, c.y + 4.5)],
                                egui::Stroke::new(1.4_f32, col),
                            );
                        }
                    }
                    // ⭐⭐**The rotate affordance.** Dragging the ring body spins the gradient, and
                    // a drag on a plain surface advertises nothing — the gesture was invisible
                    // (user, 2026-09-06). Two curved arrows chasing each other round the hole say
                    // "this turns"; the grab cursor on the band says where. ⚠Purely a HINT: it is
                    // not a button, because the thing you drag is the ring itself, and a control
                    // that looked clickable here would compete with the ⊕/⊖ above it.
                    {
                        let hint = weak.linear_multiply(if self.coloring.rot_drag.is_some() {
                            1.0
                        } else {
                            0.6
                        });
                        // ⚠**Below the ⊕/⊖ row, not around it.** The first attempt drew two arcs
                        // circling the middle of the hole and they ran straight through both
                        // buttons — three controls' worth of line art in a 50 px circle. One glyph,
                        // clear of everything, says the same thing.
                        let (gx, gy) = (cx, cy + inner * 0.52);
                        let hr = 8.0_f32;
                        let st = egui::Stroke::new(1.3_f32, hint);
                        let pts: Vec<egui::Pos2> = (0..=26)
                            .map(|k| {
                                let t = 0.10 + 0.80 * (k as f32 / 26.0);
                                let (x, y) = ring_point(gx, gy, hr, t);
                                egui::pos2(x, y)
                            })
                            .collect();
                        let tip = *pts.last().unwrap();
                        let prev = pts[pts.len() - 2];
                        pr.add(egui::Shape::line(pts, st));
                        // Arrowhead: two short barbs off the tangent at the leading end.
                        let (vx, vy) = (tip.x - prev.x, tip.y - prev.y);
                        let n = (vx * vx + vy * vy).sqrt().max(1.0e-3);
                        let (ux, uy) = (vx / n, vy / n);
                        for s in [-1.0_f32, 1.0] {
                            pr.line_segment(
                                [
                                    tip,
                                    egui::pos2(
                                        tip.x - 4.0 * ux + s * 2.8 * uy,
                                        tip.y - 4.0 * uy - s * 2.8 * ux,
                                    ),
                                ],
                                st,
                            );
                        }
                    }
                    // ⭐**The SECTOR being edited**, as an arc just inside the hole's edge —
                    // clean empty space, so the indicator never sits on the color it points at.
                    // Radial ticks close both ends, which is what makes a narrow sector read as a
                    // span rather than as a dash.
                    if let Some(seg) = g.segments.get(self.coloring.sel_segment) {
                        let ar = inner - 4.0;
                        let steps = ((seg.right - seg.left) * 240.0).ceil().max(2.0) as usize;
                        let pts: Vec<egui::Pos2> = (0..=steps)
                            .map(|k| {
                                let t = seg.left
                                    + (seg.right - seg.left) * (k as f32 / steps as f32);
                                let (x, y) = ring_point(cx, cy, ar, t);
                                egui::pos2(x, y)
                            })
                            .collect();
                        let st = egui::Stroke::new(3.0_f32, accent);
                        pr.add(egui::Shape::line(pts, st));
                        for t in [seg.left, seg.right] {
                            let (x0a, y0a) = ring_point(cx, cy, ar - 4.0, t);
                            let (x1a, y1a) = ring_point(cx, cy, ar + 4.0, t);
                            pr.line_segment(
                                [egui::pos2(x0a, y0a), egui::pos2(x1a, y1a)],
                                st,
                            );
                        }
                    }
                    let sel = self.coloring.sel_stop;
                    // ⚠⚠**The last stop is at 1.0 and the first is at 0.0, which on a RING are the
                    // SAME ANGLE.** Drawing both put two triangles exactly on top of each other at
                    // twelve o'clock — and since the seam boundary is structural (the segment list
                    // must cover 0..1, so rotating cuts a new boundary in at the seam), that pile
                    // was a marker that could never move. It read as "the first stop doesn't
                    // rotate" (user, 2026-09-06), when in fact every stop the user placed DOES
                    // rotate and this was the cut arriving underneath them.
                    //
                    // ⭐So the ring draws the seam ONCE, and draws it as what it is: a stop marker
                    // when the seam carries a real color edge — content the user must be able to
                    // see and grab — and the dimmed seam mark when it does not, because then there
                    // is nothing there but the place the list happens to start.
                    // ⚠**Drawing only.** Both indices stay hit-testable, so nothing that was
                    // grabbable stops being grabbable; and the segment panel's Ends row reaches
                    // either color regardless.
                    let seam_is_an_edge = !g.is_seamless();
                    let last = g.stop_count().saturating_sub(1);
                    for i in 0..g.stop_count() {
                        let Some((p, rgb)) = g.stop(i) else { continue };
                        // ⚠**The far end of the seam pair is never drawn** — it is at the same
                        // angle as stop 0, so a second triangle there can only hide behind the
                        // first. When the seam carries a color edge, stop 0's marker is drawn
                        // SPLIT below instead, showing both sides of the join in one shape.
                        if i == last {
                            continue;
                        }
                        let is_seam = i == 0;
                        // Markers point INWARD from just outside the ring, so they never cover the
                        // color they stand for.
                        let (tipx, tipy) = ring_point(cx, cy, outer + 1.0, p);
                        let (b1x, b1y) = ring_point(cx, cy, outer + 10.0, p - 0.012);
                        let (b2x, b2y) = ring_point(cx, cy, outer + 10.0, p + 0.012);
                        let (tip, b1, b2) = (
                            egui::pos2(tipx, tipy),
                            egui::pos2(b1x, b1y),
                            egui::pos2(b2x, b2y),
                        );
                        let stroke = if i == sel {
                            egui::Stroke::new(2.0_f32, accent)
                        } else if is_seam && !seam_is_an_edge {
                            egui::Stroke::new(1.0_f32, weak.linear_multiply(0.55))
                        } else {
                            egui::Stroke::new(1.0_f32, weak)
                        };
                        if is_seam && seam_is_an_edge {
                            // ⭐**A hard edge at the seam, shown as one SPLIT marker.** `b1` is a
                            // hair anticlockwise of the seam — the color ARRIVING at 1.0 — and
                            // `b2` a hair clockwise, the color LEAVING 0.0. Painting the halves
                            // separately is the only way one marker can state a discontinuity, and
                            // a hard edge at the seam is the defect the ring view exists to reveal.
                            let mid = egui::pos2(0.5 * (b1.x + b2.x), 0.5 * (b1.y + b2.y));
                            let arriving = g.stop(last).map(|(_, c)| c).unwrap_or(rgb);
                            pr.add(egui::Shape::convex_polygon(
                                vec![tip, b1, mid],
                                stop_color32(arriving),
                                egui::Stroke::NONE,
                            ));
                            pr.add(egui::Shape::convex_polygon(
                                vec![tip, mid, b2],
                                stop_color32(rgb),
                                egui::Stroke::NONE,
                            ));
                            pr.add(egui::Shape::convex_polygon(
                                vec![tip, b1, b2],
                                egui::Color32::TRANSPARENT,
                                stroke,
                            ));
                        } else {
                            pr.add(egui::Shape::convex_polygon(
                                vec![tip, b1, b2],
                                if is_seam {
                                    // Hollow: the seam is a place, not a color.
                                    egui::Color32::TRANSPARENT
                                } else {
                                    stop_color32(rgb)
                                },
                                stroke,
                            ));
                        }
                    }
                }
                if let (Some((rect, _)), Some(g)) = (ribbon.as_ref(), grad.as_ref()) {
                    let rect = *rect;
                    pr.rect_filled(rect, 2.0, sunken);
                    let cells = g.segments.len().max(1) as f32;
                    for (i, seg) in g.segments.iter().enumerate() {
                        // ⭐Equal width — see `ribbon_cell` for why this deliberately does not
                        // track the gradient's own spacing.
                        let a = x0 + w * (i as f32) / cells;
                        let b = x0 + w * (i as f32 + 1.0) / cells;
                        let cell = egui::Rect::from_min_max(
                            egui::pos2(a, rect.min.y),
                            egui::pos2(b, rect.max.y),
                        );
                        let selected = i == self.coloring.sel_segment;
                        if selected {
                            pr.rect_filled(cell, 0.0, accent.linear_multiply(0.22));
                        }
                        if i > 0 {
                            pr.line_segment(
                                [egui::pos2(a, rect.min.y), egui::pos2(a, rect.max.y)],
                                egui::Stroke::new(1.0_f32, weak.linear_multiply(0.6)),
                            );
                        }
                        // ⚠Below ~5 px a curve is noise; the cell still fills and still selects.
                        // ⭐**The number the panel says.** "Segment 2 of 5" was a label with
                        // nothing on the picture carrying the same 2, so correlating the two meant
                        // counting cells. ⚠Only where it fits: below ~18 px the digits would
                        // overlap the curve they are meant to annotate.
                        if cell.width() >= 18.0 {
                            pr.text(
                                egui::pos2(cell.center().x, cell.min.y + 1.0),
                                egui::Align2::CENTER_TOP,
                                format!("{}", i + 1),
                                egui::FontId::proportional(9.0),
                                if selected { accent } else { weak },
                            );
                        }
                        if cell.width() >= 5.0 {
                            paint_factor_curve(
                                &pr,
                                cell.shrink(2.0),
                                seg,
                                if selected { accent } else { weak },
                                if selected { 1.6 } else { 1.0 },
                                // ⚠A 15 px cell has no room for overshoot headroom, so the
                                // ribbon clamps to 0..1 and the big canvas is where an
                                // overshooting Bézier is actually legible.
                                (0.0, 1.0),
                            );
                        }
                    }
                    pr.rect_stroke(
                        rect,
                        2.0,
                        egui::Stroke::new(1.0_f32, weak),
                        egui::StrokeKind::Inside,
                    );
                }

                if count == 0 {
                    // ⚠A fresh session has no custom gradient, so there is nothing to select.
                    // Saying so beats an empty window — the editor otherwise shows a preview of
                    // the PRESET and no controls, which reads as broken rather than as "you have
                    // not started one yet".
                    ui.label(egui::RichText::new(tr!(app_gradient_empty)).weak().small());
                }
                if count > EDITOR_MAX_STOPS {
                    ui.label(
                        egui::RichText::new(tr!(app_gradient_too_many, count = count))
                            .weak()
                            .small(),
                    );
                }

                // ── The selection: one segment and one stop, at a readable size ──────────────
                if let (true, Some(g)) = (editable, grad.clone()) {
                    let si = self.coloring.sel_segment.min(g.segments.len().saturating_sub(1));
                    let seg = g.segments[si];
                    let mut edit: Option<fractadyne_color::segment::Gradient> = None;
                    ui.add_space(6.0);
                    // Hoisted out of the canvas closure: the controls column beside it
                    // needs the same span.
                    let span = (seg.right - seg.left).max(1.0e-6);
                    // ⭐**Controls above, canvas below and FULL WIDTH.** They were side by
                    // side, which made the canvas a narrow square and pushed the two end
                    // colors under it into a column too tight for their hex values. The
                    // curve is the thing being shaped, so it gets the width.
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(tr!(
                                    app_gradient_segment_heading,
                                    index = si + 1,
                                    total = g.segments.len(),
                                    left = crate::i18n::decimal(seg.left, 3),
                                    right = crate::i18n::decimal(seg.right, 3)
                                ))
                                .strong(),
                            );
                            ui.add_space(3.0);
                            ui.horizontal(|ui| {
                                // ⚠The hover earns its place: GIMP's "Curved" is `pos^(ln 0.5 /
                                // ln mid)`, so at a CENTERED midpoint it is exactly linear and the
                                // canvas draws it lying on the identity line. Without the note
                                // that reads as the picker being broken.
                                ui.label(tr!(app_gradient_curve))
                                    .on_hover_text(tr!(app_gradient_curve_hover));
                                let mut blend = seg.blend.as_u8();
                                // The segment's curve as a function of `0..1`, which is the shape
                                // `fit_to` samples.
                                let shape = |t: f32| seg.factor(seg.left + t * span);
                                egui::ComboBox::from_id_salt("seg_blend")
                                    .width(96.0)
                                    .selected_text(blend_label(blend))
                                    .show_ui(ui, |ui| {
                                        // ⭐**Bézier first, then Linear, then GIMP's other
                                        // four.** The list order is presentation only — the
                                        // NUMBERS are a file format (GIMP's `.ggr` blend types,
                                        // also written into every saved session and the gradient
                                        // library), so they stay 0–5 whatever order they are
                                        // shown in. Bézier leads because it is the one you can
                                        // actually shape; the named curves are presets by
                                        // comparison.
                                        for k in [5u8, 0, 1, 2, 3, 4] {
                                            let r =
                                                ui.selectable_value(&mut blend, k, blend_label(k));
                                            // ⭐⭐**Say HOW approximate before they commit.** The
                                            // fit error runs from 0 (Linear, Curved — they are
                                            // cubics) to ~0.14 (either sphere, whose vertical
                                            // tangent no cubic has). One flat "this is
                                            // approximate" would put those in the same sentence.
                                            if k == 5 && seg.blend.as_u8() != 5 {
                                                let (_, err) =
                                                    fractadyne_color::segment::Blend::fit_with_error(shape);
                                                let err_text = format!("{err:.2}");
                                                r.on_hover_text(if err < 0.005 {
                                                    tr!(app_gradient_bezier_exact_hover)
                                                } else if err > 0.05 {
                                                    tr!(app_gradient_bezier_visible_hover, error = err_text)
                                                } else {
                                                    tr!(app_gradient_bezier_barely_hover, error = err_text)
                                                });
                                            }
                                        }
                                    });
                                if blend != seg.blend.as_u8() {
                                    let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                                    // ⭐Switching TO Bézier FITS the curve that is there rather
                                    // than resetting to a straight line: "make this editable" must
                                    // not also mean "and throw it away".
                                    // ⚠Switching AWAY and back re-fits, so hand-dragged handles do
                                    // not survive a detour through another kind — the parameters
                                    // ride in the `Blend` variant, which a kind 0–4 segment does
                                    // not have. Deterministic, and stated in the doc.
                                    g2.segments[si].blend = if blend == 5 {
                                        fractadyne_color::segment::Blend::Bezier(
                                            fractadyne_color::segment::Blend::fit_to(shape),
                                        )
                                    } else {
                                        fractadyne_color::segment::Blend::from_u8(blend)
                                    };
                                    edit = Some(g2);
                                }
                                // ⚠No row break: Curve, Space and the third control share
                                // ONE line. Three half-empty rows above a full-width canvas
                                // wasted the height the canvas wanted.
                                ui.add_space(6.0);
                                ui.label(tr!(app_gradient_space));
                                let mut space = seg.space.as_u8();
                                egui::ComboBox::from_id_salt("seg_space")
                                    .width(96.0)
                                    .selected_text(space_label(space))
                                    .show_ui(ui, |ui| {
                                        for k in 0..3u8 {
                                            ui.selectable_value(&mut space, k, space_label(k));
                                        }
                                    });
                                if space != seg.space.as_u8() {
                                    let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                                    g2.segments[si].space =
                                        fractadyne_color::segment::Space::from_u8(space);
                                    edit = Some(g2);
                                }
                                ui.add_space(6.0);
                            // ⭐⭐**Kind 5 has no midpoint row, because kind 5 IGNORES `mid`**
                            // (§9.4 decision 1) — the handles already say where the curve reaches
                            // halfway. Leaving a live-looking control that changed nothing would
                            // be the "UI responds, picture does not" failure this codebase has
                            // already been bitten by twice. The stored value is untouched, so
                            // switching back to kinds 0–4 restores it.
                            if let fractadyne_color::segment::Blend::Bezier(p) = seg.blend {
                                    ui.label(tr!(app_gradient_ease))
                                        .on_hover_text(tr!(app_gradient_ease_hover));
                                    for (name, np) in [
                                        (tr!(app_gradient_ease_linear), fractadyne_color::segment::BEZIER_IDENTITY),
                                        (tr!(app_gradient_ease_in), [0.42, 0.0, 1.0, 1.0]),
                                        (tr!(app_gradient_ease_out), [0.0, 0.0, 0.58, 1.0]),
                                        (tr!(app_gradient_ease_in_out), [0.42, 0.0, 0.58, 1.0]),
                                    ] {
                                        if ui.selectable_label(p == np, name).clicked() {
                                            let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                                            g2.segments[si].blend =
                                                fractadyne_color::segment::Blend::Bezier(np);
                                            edit = Some(g2);
                                        }
                                    }
                            } else {
                                ui.label(tr!(app_gradient_midpoint));
                                // ⚠A FRACTION of the segment (GIMP semantics), not an absolute
                                // position — the same number the ring on the canvas moves.
                                let mut frac = ((seg.mid - seg.left) / span).clamp(0.0, 1.0);
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut frac)
                                            .speed(0.005)
                                            .range(0.02..=0.98)
                                            .fixed_decimals(2),
                                    )
                                    .on_hover_text(tr!(app_gradient_midpoint_hover))
                                    .changed()
                                {
                                    let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                                    g2.segments[si].mid =
                                        seg.left + frac.clamp(0.02, 0.98) * span;
                                    edit = Some(g2);
                                }
                                if ui
                                    .button(tr!(app_gradient_centre))
                                    .on_hover_text(tr!(app_gradient_centre_hover))
                                    .clicked()
                                {
                                    let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                                    g2.segments[si].mid = seg.left + 0.5 * span;
                                    edit = Some(g2);
                                }
                            }
                            });
                            // ⭐⭐The trap a user cannot see coming: an HSV segment with an
                            // unsaturated endpoint sweeps the WHOLE wheel, because a gray has no
                            // hue to start from. Measured: black → red goes through green.
                            if seg.hue_undefined_endpoint() {
                                ui.label(
                                    egui::RichText::new(tr!(app_gradient_no_hue))
                                        .color(ui.visuals().warn_fg_color)
                                        .small(),
                                )
                                .on_hover_text(tr!(app_gradient_no_hue_hover));
                            }
                        });
                    ui.add_space(4.0);
                      ui.vertical(|ui| {
                        // ⭐Full width of the editor, fixed height. The curve is the thing
                        // being shaped, so it gets the room; the ends row below inherits the
                        // same width, which puts the two colors genuinely at the two ends.
                        let cw = ui.available_width();
                        let (crect, cresp) = ui.allocate_exact_size(
                            egui::vec2(cw, CANVAS),
                            egui::Sense::click_and_drag(),
                        );
                        let inner = crect.shrink(7.0);
                        let curve = egui::Rect::from_min_max(
                            inner.min,
                            egui::pos2(inner.max.x, inner.max.y - 14.0),
                        );
                        let pr = ui.painter().clone();
                        pr.rect_filled(crect, 3.0, sunken);
                        pr.rect_stroke(
                            crect,
                            3.0,
                            egui::Stroke::new(1.0_f32, weak),
                            egui::StrokeKind::Inside,
                        );
                        let yr = curve_y_range(seg.blend);
                        let bez = match seg.blend {
                            fractadyne_color::segment::Blend::Bezier(p) => Some(p),
                            _ => None,
                        };
                        // The identity line: without it "Curved" and "Sine" are two arcs with
                        // nothing to be curved AGAINST.
                        pr.line_segment(
                            [
                                egui::pos2(curve.min.x, curve_y(curve, yr, 0.0)),
                                egui::pos2(curve.max.x, curve_y(curve, yr, 1.0)),
                            ],
                            egui::Stroke::new(1.0_f32, weak.linear_multiply(0.45)),
                        );
                        // ⚠With headroom on, 0 and 1 are no longer the box edges — so they need
                        // drawing, or an overshooting curve has nothing to be over.
                        if bez.is_some() {
                            for v in [0.0_f32, 1.0] {
                                let y = curve_y(curve, yr, v);
                                pr.line_segment(
                                    [egui::pos2(curve.min.x, y), egui::pos2(curve.max.x, y)],
                                    egui::Stroke::new(1.0_f32, weak.linear_multiply(0.35)),
                                );
                            }
                        }
                        paint_factor_curve(&pr, curve, &seg, accent, 2.0, yr);
                        // ⭐**The consequence, not only the shape**: this segment's own colors
                        // under its own curve. It is where the HSV-from-a-gray sweep stops being
                        // a warning and becomes something the user can see — a black → red
                        // segment reads visibly green in the middle.
                        let bar = egui::Rect::from_min_max(
                            egui::pos2(curve.min.x, inner.max.y - 10.0),
                            egui::pos2(curve.max.x, inner.max.y),
                        );
                        let steps = bar.width().ceil().max(1.0) as usize;
                        for s in 0..steps {
                            let u = s as f32 / steps as f32;
                            let c = g.eval(seg.left + u * span);
                            let x = bar.min.x + u * bar.width();
                            pr.line_segment(
                                [egui::pos2(x, bar.min.y), egui::pos2(x, bar.max.y)],
                                egui::Stroke::new(1.5_f32, stop_color32([c[0], c[1], c[2]])),
                            );
                        }
                        // ⭐⭐**P4′: for kind 5 the canvas carries two control points that move in
                        // X AND Y.** That is the whole difference from a midpoint, which is a
                        // one-dimensional quantity by construction — it says *when* the blend
                        // reaches halfway, and no amount of dragging it up or down can mean
                        // anything. A handle with two degrees of freedom changes the SHAPE.
                        let handle_pos = |p: [f32; 4], k: usize| {
                            egui::pos2(
                                curve.min.x + p[k * 2].clamp(0.0, 1.0) * curve.width(),
                                curve_y(curve, yr, p[k * 2 + 1]),
                            )
                        };
                        if let Some(p) = bez {
                            // Each handle tethered to the endpoint it belongs to, the way every
                            // curve editor draws them — without the tether the two dots are
                            // unattributed and the curve looks like it has four control points.
                            for (k, anchor) in [(0usize, 0.0_f32), (1, 1.0)] {
                                let a = egui::pos2(
                                    curve.min.x + anchor * curve.width(),
                                    curve_y(curve, yr, anchor),
                                );
                                let h = handle_pos(p, k);
                                pr.line_segment([a, h], egui::Stroke::new(1.0_f32, weak));
                                pr.circle(h, 5.0, sunken, egui::Stroke::new(2.0_f32, accent));
                            }
                        } else {
                            // The midpoint, as a ring ON the curve. ⚠It rides at `factor(mid)`,
                            // not at 0.5 — a sphere-increasing segment reads 0.866 there, and
                            // putting the ring at the halfway height would draw it off its own
                            // curve.
                            let frac = ((seg.mid - seg.left) / span).clamp(0.0, 1.0);
                            pr.circle(
                                egui::pos2(
                                    curve.min.x + frac * curve.width(),
                                    curve_y(curve, yr, seg.factor(seg.mid)),
                                ),
                                5.0,
                                sunken,
                                egui::Stroke::new(2.0_f32, accent),
                            );
                        }
                        // ⚠**Latched on the PRESS ORIGIN**, for the same reason the stop markers
                        // are: `drag_started` fires only after the pointer has already moved, so
                        // hit-testing where it currently is grabs the other handle — or neither,
                        // which is what "the drag point gets stuck" looked like.
                        if cresp.drag_started() {
                            self.coloring.drag_handle = bez.and_then(|p| {
                                let at = press.or_else(|| cresp.interact_pointer_pos())?;
                                let (d0, d1) =
                                    (at.distance(handle_pos(p, 0)), at.distance(handle_pos(p, 1)));
                                let k = usize::from(d1 < d0);
                                (d0.min(d1) <= 14.0).then_some(k as u8)
                            });
                        }
                        if cresp.drag_stopped() {
                            self.coloring.drag_handle = None;
                        }
                        if let (true, Some(at)) = (cresp.dragged(), cresp.interact_pointer_pos()) {
                            let mut g2 = g.clone();
                            match (bez, self.coloring.drag_handle) {
                                (Some(mut p), Some(k)) => {
                                    let k = usize::from(k);
                                    // ⚠x is clamped to 0..1 because x(u) must stay monotone for
                                    // the ease to be a function at all; y is deliberately free
                                    // within the box, and the COLOR is what gets clamped.
                                    p[k * 2] = ((at.x - curve.min.x) / curve.width().max(1.0))
                                        .clamp(0.0, 1.0);
                                    p[k * 2 + 1] = curve_value(curve, yr, at.y);
                                    g2.segments[si].blend =
                                        fractadyne_color::segment::Blend::Bezier(p);
                                    edit = Some(g2);
                                }
                                (None, _) => {
                                    let f = ((at.x - curve.min.x) / curve.width().max(1.0))
                                        .clamp(0.02, 0.98);
                                    g2.segments[si].mid = seg.left + f * span;
                                    edit = Some(g2);
                                }
                                _ => {}
                            }
                        }
                        // ⭐⭐**The two end colors sit AT the two ends**, under the canvas whose
                        // x-axis IS this segment: start under the left edge, end under the right,
                        // flanking the strip of the segment's own colors. They were previously a
                        // row in the controls column to the RIGHT of the canvas, so "start" and
                        // "end" were both to the right of the thing they were the ends OF — the
                        // labels carried the whole meaning and the layout argued against them.
                        // ⭐⭐**Both ends carry all three notations**, the same 0–255 / 0–1 / hex
                        // the color picker shows — a value should not change form depending on
                        // which surface you read it from.
                        // ⚠A COLUMN each rather than one long row: 0–255 and 0–1 and hex side by
                        // side is ~420 px per color, and two of those do not fit a 480 px editor.
                        // Stacked, each end is ~200 px and both fit with room between them.
                        ui.horizontal_top(|ui| {
                            for (k, tip, right) in [
                                (si, tr!(app_gradient_segment_start_hover), false),
                                (si + 1, tr!(app_gradient_segment_end_hover), true),
                            ] {
                                // The second column is pushed to the far edge, so the gap between
                                // them is the segment, not a spacing constant.
                                if right {
                                    ui.add_space((ui.available_width() - 206.0).max(0.0));
                                }
                                let Some((_, rgb)) = g.stop(k) else { continue };
                                let mut out: Option<[f32; 3]> = None;
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.horizontal(|ui| {
                                        let id = egui::Id::new(if right {
                                            "seg_end_hi"
                                        } else {
                                            "seg_end_lo"
                                        });
                                        out = color_field(ui, id, rgb, &tip, 74.0);
                                    });
                                    let b = rgb_bytes(rgb);
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{:>3} {:>3} {:>3}",
                                            b[0], b[1], b[2]
                                        ))
                                        .monospace()
                                        .weak()
                                        .small(),
                                    )
                                    .on_hover_text(tr!(app_gradient_bytes_hover));
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{:.3} {:.3} {:.3}",
                                            rgb[0], rgb[1], rgb[2]
                                        ))
                                        .monospace()
                                        .weak()
                                        .small(),
                                    )
                                    .on_hover_text(tr!(app_gradient_floats_hover));
                                });
                                if let Some(c) = out {
                                    let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                                    g2.set_stop_color(k, c);
                                    edit = Some(g2);
                                }
                            }
                        });
                        cresp.on_hover_text(if bez.is_some() {
                            tr!(app_gradient_canvas_bezier_hover)
                        } else {
                            tr!(app_gradient_canvas_hover)
                        });
                      });

                    // The selected STOP — one row, where there used to be one row per stop.
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let i = self.coloring.sel_stop.min(count - 1);
                        ui.label(
                            egui::RichText::new(tr!(app_gradient_stop_heading, index = i + 1, total = count))
                                .strong(),
                        );
                        let Some((pos0, rgb0)) = g.stop(i) else { return };
                        // ⭐Through the same helper the segment's two ends use, so all three
                        // color editors in this window share one picker and one hex field.
                        // ⚠A STABLE id, not `ui.id()`-derived: the popup's state has to survive
                        // layout changes, and a fixed one is also what lets `--uitest` open it.
                        if let Some(c) = color_field(
                            ui,
                            egui::Id::new("stop_color"),
                            rgb0,
                            &tr!(app_gradient_stop_color_hover),
                            72.0,
                        ) {
                            let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                            g2.set_stop_color(i, c);
                            edit = Some(g2);
                        }
                        // ⚠The hex field that used to sit here is gone: `color_field` above
                        // now draws the swatch AND the hex together, and leaving this one
                        // behind put the same value on screen twice.
                        let [r8, g8, b8] = rgb_bytes(rgb0);
                        ui.label(
                            egui::RichText::new(format!("{r8:>3} {g8:>3} {b8:>3}")).monospace(),
                        )
                        .on_hover_text(tr!(app_gradient_stop_bytes_hover));
                        // ⭐**The eyedropper reaches the WHOLE SCREEN, not just this window.** The
                        // colors people want in a fractal palette come from a photograph, another
                        // fractal program, a palette on a web page — restricting it to our own
                        // window would make it a novelty.
                        let can_pick = crate::eyedropper::supported();
                        let pick_btn = ui.add_enabled(
                            can_pick,
                            egui::Button::new(format!("{} {}", crate::icons::PICK, tr!(app_gradient_pick))),
                        );
                        if let Some(why) = crate::eyedropper::unsupported_reason() {
                            pick_btn.clone().on_disabled_hover_text(why);
                        }
                        if pick_btn
                            .on_hover_text(tr!(app_gradient_pick_hover))
                            .clicked()
                        {
                            self.coloring.eyedrop = Some(crate::eyedropper::Pick::default());
                        }
                        // ⚠The end stops are pinned: a gradient covers 0..1 by contract, and one
                        // that stopped short would render a flat clamp instead of the color the
                        // user put there. Shown disabled rather than hidden so the row still reads.
                        let movable = i > 0 && i + 1 < count;
                        let mut pos = pos0;
                        if ui
                            .add_enabled(
                                movable,
                                egui::DragValue::new(&mut pos)
                                    .speed(0.002)
                                    .range(0.0..=1.0)
                                    .fixed_decimals(3)
                                    .prefix(format!("{} ", tr!(app_gradient_stop_pos))),
                            )
                            .changed()
                        {
                            let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                            g2.set_stop_position(i, pos);
                            edit = Some(g2);
                        }
                        // ⭐The numeric route is not a convenience. At 32 stops the markers sit
                        // ~15 px apart, so the last few thousandths of a position are simply not
                        // addressable by dragging one.
                        let fine = ui.input(|inp| inp.modifiers.shift);
                        for (label, dir) in [("◂", -1.0_f32), ("▸", 1.0_f32)] {
                            if ui
                                .add_enabled(movable, egui::Button::new(label))
                                .on_hover_text(tr!(app_gradient_nudge_hover))
                                .clicked()
                            {
                                let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                                g2.set_stop_position(i, pos0 + dir * nudge_step(fine));
                                edit = Some(g2);
                            }
                        }
                        if ui
                            .add_enabled(
                                movable,
                                egui::Button::new(format!("{} {}", crate::icons::CLOSE, tr!(app_gradient_remove))),
                            )
                            .on_hover_text(tr!(app_gradient_remove_hover))
                            .clicked()
                        {
                            let mut g2 = edit.clone().unwrap_or_else(|| g.clone());
                            g2.remove_stop(i);
                            self.coloring.sel_stop = sel_after_remove(i, i, g2.stop_count());
                            self.coloring.sel_segment =
                                segment_for_stop(self.coloring.sel_stop, g2.segments.len());
                            edit = Some(g2);
                        }
                    });

                    if let Some(g2) = edit {
                        self.store_segments(&g2);
                        changed = true;
                    }
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if editable
                        && count < EDITOR_MAX_STOPS
                        && ui
                            .button(format!("{} {}", crate::icons::ADD, tr!(app_gradient_add_stop)))
                            .on_hover_text(tr!(app_gradient_add_stop_hover))
                            .clicked()
                    {
                        // ⭐Through the SEGMENT op: splitting preserves the blend and color space
                        // of the segment it lands in, and on a linear one leaves the picture
                        // untouched — adding a handle, nothing else.
                        // ⚠Split the WIDEST segment rather than a fixed 0.5: a fixed position lands
                        // on an existing boundary once one is there and the button then silently
                        // does nothing, and the widest gap is where another stop is most useful.
                        if let Some(mut g) = self.editable_gradient() {
                            let at = g
                                .segments
                                .iter()
                                .max_by(|a, b| (a.right - a.left).total_cmp(&(b.right - b.left)))
                                .map(|s| 0.5 * (s.left + s.right));
                            if let Some(i) = at.and_then(|at| g.insert_stop(at)) {
                                self.store_segments(&g);
                                // Select what was just made — otherwise the button appears to do
                                // nothing but move a marker somewhere the controls do not point.
                                self.coloring.sel_stop = i;
                                self.coloring.sel_segment =
                                    segment_for_stop(i, g.segments.len());
                                changed = true;
                            }
                        }
                    }
                    if !editable && count == 0 {
                        // No custom gradient yet — seed one exactly as the old editor did, so
                        // "Add stop" on a fresh session still starts a palette.
                        if ui.button(format!("{} {}", crate::icons::ADD, tr!(app_gradient_add_stop))).clicked() {
                            self.coloring.custom_palette.push([0.5, 1.0, 1.0, 1.0]);
                            self.coloring.custom_palette_flat = false;
                            self.rebuild_segments_from_palette();
                            changed = true;
                        }
                    }
                    ui.menu_button(format!("{} {}", crate::icons::COPY, tr!(app_gradient_copy_preset)), |ui| {
                        for (i, p) in fractadyne_color::PRESETS.iter().enumerate() {
                            if ui.button(p.name).clicked() {
                                self.coloring.custom_palette = self.preset_as_stops(i);
                                self.coloring.custom_palette_flat = false;
                                self.rebuild_segments_from_palette();
                                self.coloring.sel_stop = 0;
                                self.coloring.sel_segment = 0;
                                changed = true;
                                ui.close_menu();
                            }
                        }
                    });
                    ui.toggle_value(
                        &mut self.coloring.paste_open,
                        format!("{} {}", crate::icons::PASTE, tr!(app_gradient_paste)),
                    )
                    .on_hover_text(tr!(app_gradient_paste_hover));
                    // ⭐Four import buttons in a row used to set the window's width all by
                    // themselves. They are file tasks, not editing tasks, so they collapse behind
                    // one menu the way "Copy preset…" already does.
                    // ⭐**Save to a FILE, beside the library.** The library keeps a gradient for
                    // this machine; a `.ggr` is the copy you can send someone, back up, or open in
                    // GIMP. Both are "save", so they sit together.
                    if ui
                        .button(format!("{} {}", crate::icons::SAVE, tr!(app_gradient_save_ggr)))
                        .on_hover_text(tr!(app_gradient_save_ggr_hover))
                        .clicked()
                    {
                        changed |= self.export_ggr_palette();
                    }
                    ui.menu_button(format!("{} {} ▾", crate::icons::IMPORT, tr!(app_gradient_import)), |ui| {
                        if ui
                            .button(format!("{} .map…", crate::icons::IMPORT))
                            .on_hover_text(tr!(app_gradient_import_map_hover))
                            .clicked()
                        {
                            changed |= self.import_map_palette();
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{} .ugr…", crate::icons::IMPORT))
                            .on_hover_text(tr!(app_gradient_import_ugr_hover))
                            .clicked()
                        {
                            changed |= self.import_ugr_palette();
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{} .ggr…", crate::icons::IMPORT))
                            .on_hover_text(tr!(app_gradient_import_ggr_hover))
                            .clicked()
                        {
                            changed |= self.import_ggr_palette();
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{} .ase…", crate::icons::IMPORT))
                            .on_hover_text(tr!(app_gradient_import_ase_hover))
                            .clicked()
                        {
                            changed |= self.import_ase_palette();
                            ui.close_menu();
                        }
                    });
                });

                // ── The gradient library: name, Save, the saved list, and Cancel ─────────────
                //
                // ⭐**Saved as SEGMENTS** (`SavedGradient`), never as stops — a stop list cannot
                // hold a midpoint, a blend curve or a hue sweep, so saving one would flatten
                // exactly the gradients worth keeping.
                ui.add_space(4.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(tr!(app_gradient_name));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.coloring.gradient_name)
                            .desired_width(150.0)
                            .hint_text(tr!(app_gradient_name_hint)),
                    );
                    let name = self.coloring.gradient_name.trim().to_string();
                    let can_save = !name.is_empty() && !self.coloring.custom_segments.is_empty();
                    let overwrites = self.saved_gradients.iter().any(|g| g.name == name);
                    let save = ui
                        .add_enabled(
                            can_save,
                            egui::Button::new(if overwrites {
                                tr!(app_gradient_update)
                            } else {
                                tr!(app_gradient_save)
                            }),
                        )
                        .on_hover_text(tr!(app_gradient_save_hover));
                    // ⛔egui shows `on_hover_text` only on an ENABLED widget: the reason a grayed-out
                    // Save gives is its own (it was chosen inside `on_hover_text` and never showed).
                    let save = if name.is_empty() {
                        save.on_disabled_hover_text(tr!(app_gradient_save_needs_name_hover))
                    } else {
                        save
                    };
                    if save.clicked() {
                        self.save_gradient_as(&name);
                    }
                    let saved_label = tr!(app_gradient_saved_menu, count = self.saved_gradients.len());
                    ui.menu_button(format!("{saved_label} ▾"), |ui| {
                        if self.saved_gradients.is_empty() {
                            ui.label(egui::RichText::new(tr!(app_gradient_nothing_saved)).weak().small());
                        }
                        let mut load: Option<usize> = None;
                        let mut drop: Option<usize> = None;
                        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                            for (i, sg) in self.saved_gradients.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    // Each row previews itself — a name says nothing about what a
                                    // gradient looks like, the lesson the `.ugr` picker already
                                    // learned.
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(84.0, 14.0),
                                        egui::Sense::click(),
                                    );
                                    let g = segments_to_gradient(&sg.name, &sg.segment);
                                    paint_gradient(
                                        &ui.painter_at(rect),
                                        rect,
                                        &g.bake(fractadyne_color::segment::LUT_SIZE),
                                    );
                                    if resp.clicked() || ui.selectable_label(false, &sg.name).clicked() {
                                        load = Some(i);
                                    }
                                    if ui
                                        .small_button(crate::icons::CLOSE)
                                        .on_hover_text(tr!(app_gradient_delete_saved_hover))
                                        .clicked()
                                    {
                                        drop = Some(i);
                                    }
                                });
                            }
                        });
                        if let Some(i) = load {
                            self.apply_saved_gradient(i);
                            changed = true;
                            ui.close_menu();
                        }
                        if let Some(i) = drop {
                            self.saved_gradients.remove(i);
                            self.save_gradient_library();
                        }
                    });
                });

                // ⚠**Gated on the CONTENT, not on "has segments".** Before P3′ this fired whenever
                // `custom_segments` was non-empty — which meant "came from a `.ggr`" only until P1
                // made the editor segment-native. After P1 every custom gradient has segments, so
                // a gradient the user had just copied from a preset advertised midpoints and blend
                // curves it did not have, and offered to convert it into what it already was. The
                // screenshot in the P3′ uitest bundle is what made it visible.
                let rich = grad.as_ref().is_some_and(|g| !g.is_stop_expressible());
                if rich {
                    ui.add_space(4.0);
                    // ⚠Deliberately NOT inside a `ui.horizontal`. A horizontal layout sets egui's
                    // wrap mode to Extend, so a label in one never wraps — it just makes the window
                    // wider, which is how a single sentence of copy came to set the editor's width
                    // despite the cap above.
                    ui.label(
                        egui::RichText::new(tr!(
                            app_gradient_rich,
                            count = self.coloring.custom_segments.len()
                        ))
                        .weak()
                        .small(),
                    );
                    if ui
                        .button(tr!(app_gradient_convert))
                        .on_hover_text(tr!(app_gradient_convert_hover))
                        .clicked()
                    {
                        // ⚠Flatten to a plain stop list and rebuild: after P1 the segments ARE the
                        // gradient, so clearing them alone would leave nothing to render. This is
                        // the LEGACY path now, and it still states what it discards.
                        self.coloring.custom_palette_flat = false;
                        self.rebuild_segments_from_palette();
                        changed = true;
                    }
                }

                // ⭐The `.ugr` picker. A .ugr holds MANY named gradients, so import shows a list
                // rather than choosing for the user. Each row previews itself, because a name like
                // "blatte10" says nothing about what the gradient looks like.
                if !self.coloring.ugr_choices.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(tr!(
                                app_gradient_ugr_list,
                                count = self.coloring.ugr_choices.len(),
                                file = self.coloring.ugr_file.as_str()
                            ))
                            .weak()
                            .small(),
                        );
                        if crate::theme::cancel_button(ui, &tr!(app_gradient_close_list)).clicked() {
                            self.coloring.ugr_choices.clear();
                        }
                    });
                    let mut pick: Option<usize> = None;
                    egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        for (i, g) in self.coloring.ugr_choices.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(90.0, 14.0),
                                    egui::Sense::click(),
                                );
                                let lut = g.to_gradient().bake(fractadyne_color::segment::LUT_SIZE);
                                paint_gradient(&ui.painter_at(rect), rect, &lut);
                                if resp.clicked() {
                                    pick = Some(i);
                                }
                                let label = g.title.as_deref().unwrap_or(&g.name);
                                if ui.selectable_label(false, label).clicked() {
                                    pick = Some(i);
                                }
                            });
                        }
                    });
                    if let Some(i) = pick {
                        let g = self.coloring.ugr_choices[i].clone();
                        self.apply_ugr_gradient(&g);
                        self.coloring.paste_msg = Some(tr!(
                            app_gradient_ugr_imported,
                            name = g.title.as_deref().unwrap_or(&g.name),
                            file = self.coloring.ugr_file.as_str()
                        ));
                        self.coloring.ugr_choices.clear();
                        changed = true;
                    }
                }
                // ⭐**Seamless: hold the end equal to the start**, so a cycled palette has no
                // hard edge where it wraps. A MODE and not a one-shot button: applying it once and
                // walking away would let the very next edit to the first stop re-open the seam
                // without saying so, which is the failure the ring view exists to make visible.
                if let Some(g) = self.editable_gradient() {
                    let was = self.coloring.seamless;
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.coloring.seamless, tr!(app_gradient_seamless))
                            .on_hover_text(tr!(app_gradient_seamless_hover));
                        // ⚠Only when it is OFF and there is a seam: with the box ticked there is
                        // nothing to report, and reporting it anyway would train the eye to ignore
                        // the line.
                        if !self.coloring.seamless && !g.is_seamless() {
                            ui.label(
                                egui::RichText::new(tr!(app_gradient_ends_differ))
                                    .color(ui.visuals().warn_fg_color)
                                    .small(),
                            )
                            .on_hover_text(tr!(app_gradient_ends_differ_hover));
                        }
                    });
                    // Applied on the frame it is switched on AND on every frame after, since an
                    // edit to the first stop moves the target the last one has to match.
                    if self.coloring.seamless && (!was || !g.is_seamless()) {
                        let mut g2 = g.clone();
                        g2.make_seamless();
                        self.store_segments(&g2);
                        changed = true;
                    }
                }
                // ⭐⭐The one control that decides whether an imported `.map` looks like Fractint.
                // The format is a lookup table indexed by iteration count with NO blending between
                // entries, and the hard steps that produces are the classic look - so import sets
                // this, and clearing it is a deliberate choice to smooth the same colors instead.
                if ui
                    .checkbox(&mut self.coloring.custom_palette_flat, tr!(app_gradient_hard_bands))
                    .on_hover_text(tr!(app_gradient_hard_bands_hover))
                    .changed()
                {
                    // ⚠**Must REBUILD.** Since P1 the segments are what renders, so flipping the
                    // flag alone would move the checkbox and nothing else — the exact "UI responds,
                    // picture does not" failure the source-of-truth change was meant to end.
                    self.rebuild_segments_from_palette();
                    changed = true;
                }

                // Paste-a-palette. The cheapest possible bridge to the existing palette cultures:
                // no file format to agree on, no dialog, and it covers "I found a palette on the
                // web" as well as pasting the body of a Fractint/KF `.map`.
                if self.coloring.paste_open {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(tr!(app_gradient_paste_intro)).weak().small());
                    ui.add(
                        egui::TextEdit::multiline(&mut self.coloring.paste_text)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            // i18n: keep (colors in hex, an example of what to paste)
                            .hint_text("#000000, #8b1a1a, #ff8800, #ffe6b3"),
                    );
                    ui.horizontal(|ui| {
                        if crate::theme::confirm_button(ui, &tr!(app_gradient_apply)).clicked() {
                            match fractadyne_color::parse_palette_text(&self.coloring.paste_text) {
                                Ok(colors) => {
                                    let got = colors.len();
                                    // ⭐**Barely any resampling any more.** This used to throw
                                    // away everything past the EIGHTH color, because that is what
                                    // the GPU uniform carried; the LUT bake lifted that ceiling, so
                                    // a pasted 256-entry `.map` body now arrives whole.
                                    let used =
                                        fractadyne_color::resample_colors(&colors, PASTE_MAX_COLORS);
                                    // Spread the imported colors evenly; a single color becomes
                                    // one stop at 0 rather than dividing by zero.
                                    let n = used.len();
                                    self.coloring.custom_palette = used
                                        .iter()
                                        .enumerate()
                                        .map(|(i, c)| {
                                            let pos = if n > 1 {
                                                i as f32 / (n - 1) as f32
                                            } else {
                                                0.0
                                            };
                                            [pos, c[0], c[1], c[2]]
                                        })
                                        .collect();
                                    self.coloring.custom_palette_flat = false;
                                    self.rebuild_segments_from_palette();
                                    self.coloring.paste_msg = Some(if got > n {
                                        tr!(
                                            app_gradient_paste_imported_some,
                                            used = n,
                                            total = got,
                                            limit = PASTE_MAX_COLORS
                                        )
                                    } else {
                                        tr!(app_gradient_paste_imported, count = n)
                                    });
                                    changed = true;
                                }
                                Err(e) => {
                                    self.coloring.paste_msg =
                                        Some(tr!(app_gradient_paste_unreadable, error = e.to_string()))
                                }
                            }
                        }
                        if ui.button(tr!(app_gradient_clear)).clicked() {
                            self.coloring.paste_text.clear();
                            self.coloring.paste_msg = None;
                        }
                    });
                    if let Some(m) = &self.coloring.paste_msg {
                        ui.label(egui::RichText::new(m).weak().small());
                    }
                }
                let n = self.coloring.custom_palette.len();
                ui.label(
                    egui::RichText::new(if self.coloring.custom_palette_flat {
                        tr!(app_gradient_bands_hint, count = n)
                    } else {
                        // ⚠The old copy here said positions "may overlap; they're sorted
                        // automatically", which described the flat stop list the editor used to
                        // own. Since P1 the stops ARE segment boundaries — already ordered, and a
                        // duplicate position is a deliberate hard edge, not a mess to tidy. The
                        // space is better spent on the interactions that have no other label —
                        // and those differ between the two views, so the hint has to as well
                        // rather than telling a ring user to click a strip that is not there.
                        if self.coloring.ring_view {
                            tr!(app_gradient_ring_hint, count = n)
                        } else {
                            tr!(app_gradient_bar_hint, count = n)
                        }
                    })
                    .weak()
                    .small(),
                );

                });

                // ⭐⭐**The action row is the LAST thing in the window, and it was not.**
                // OK and Cancel sat in the middle of the editor with the rich-gradient
                // notice, the bands checkbox, the paste box and the stop hint all BELOW
                // them — so the way out of the dialog was buried among its contents. A
                // dialog's commit and abandon belong at the bottom, together, in that
                // order; `UI-DESIGN.md` §8.2 states it for every dialog.
                ui.add_space(6.0);
                ui.separator();
                // ⭐**Right-aligned**, and the order is written BACKWARDS on purpose: a
                // right-to-left layout places the first widget rightmost, so Cancel is added
                // first to end up on the right and OK reads first. `UI-DESIGN.md` §8.2.
                crate::theme::action_row(ui, |ui| {
                    // ⚠**Cancel reverts, the window's ✕ does not.** Closing a window is
                    // not a statement about the work in it, and every edit here is
                    // already live in the view — so silently undoing on ✕ would throw
                    // away work the user watched themselves make.
                    if crate::theme::cancel_button(ui, &tr!(app_gradient_cancel))
                        .on_hover_text(tr!(app_gradient_cancel_hover))
                        .clicked()
                    {
                        cancelled = true;
                        close_after = true;
                    }
                    // ⭐⭐**The affirmative was MISSING, and its absence was not
                    // neutral.** The editor is modeless — every edit is already live in
                    // the view — so it did not strictly NEED an accept. But the only
                    // labeled way out was Cancel, which reverts; keeping your work
                    // meant clicking the window's ✕, which reads as dismissal rather
                    // than commitment. A dialog whose only named exit undoes your work
                    // is asking you to trust an unlabeled one.
                    // ⚠It does exactly what ✕ does — close, keep, drop the Cancel
                    // baseline — and that is the point: the safe exit should be the
                    // obvious one.
                    if crate::theme::confirm_button(ui, &tr!(app_gradient_ok))
                        .on_hover_text(tr!(app_gradient_ok_hover))
                        .clicked()
                    {
                        close_after = true;
                    }
                });
            });
        if changed {
            self.coloring.palette_rev = self.coloring.palette_rev.wrapping_add(1);
            self.coloring.use_custom_palette = true;
            // ⭐⭐**Every edit in this window lands AFTER the gradient was painted this
            // frame**, so the result is only visible on the NEXT one. A drag repaints
            // continuously and hides that; a single click has no reason to schedule another
            // frame, so the model changed and the picture did not — the checkbox, the ease
            // presets, Center and the curve/space pickers all appeared to do nothing until
            // something else happened to cause a repaint. This is the frame they need.
            ctx.request_repaint();
        }
        // ⚠AFTER the `changed` block above, which switches the palette over to custom.
        if cancelled {
            self.cancel_gradient_edit();
            // The restore lands after this frame's paint, like every edit here (see above).
            ctx.request_repaint();
            return;
        }
        if close_after {
            open = false;
        }
        if open {
            self.coloring.palette_editor_open = true;
        } else {
            self.close_gradient_editor();
        }
    }

    /// The gradient editor's **Cancel**: put the palette back as it was when the editor opened,
    /// then close it. One function, so `--uitest` presses the same Cancel the button does.
    ///
    /// ⭐**It restores the baseline wholesale**, the palette MODE included: opening the editor on a
    /// preset, the duotone ramp or Binary copies it in as a custom gradient, so putting back only
    /// the gradient would strand the view on a custom palette the user canceled out of.
    pub(crate) fn cancel_gradient_edit(&mut self) {
        if let Some(b) = self.coloring.editor_baseline.clone() {
            self.coloring.custom_segments = b.segments;
            self.coloring.custom_palette = b.palette;
            self.coloring.custom_palette_flat = b.flat;
            self.coloring.use_custom_palette = b.use_custom;
            self.coloring.use_duotone = b.use_duotone;
            self.coloring.use_binary = b.use_binary;
            self.coloring.gradient_name = b.name;
            self.coloring.sel_stop = 0;
            self.coloring.sel_segment = 0;
            self.coloring.palette_rev = self.coloring.palette_rev.wrapping_add(1);
        }
        self.close_gradient_editor();
    }

    /// Close the gradient editor and drop everything that lives only while it is open.
    ///
    /// ⚠The baseline is dropped whenever the window closes — by ✕, by Cancel, by OK — so the next
    /// open captures the state as it is THEN. A baseline that outlived one session of the window
    /// would make Cancel undo edits the user had already accepted by closing it.
    pub(crate) fn close_gradient_editor(&mut self) {
        self.coloring.palette_editor_open = false;
        self.coloring.editor_baseline = None;
        self.coloring.drag_stop = None;
        self.coloring.drag_handle = None;
        // ⚠Its `base` is a whole gradient held across frames; a stale one would rotate the NEXT
        // gradient from the previous one's segments the moment a drag resumed.
        self.coloring.rot_drag = None;
    }
}
