//! Pointer input on the central view, and drawing it (`nav_and_draw`).

use super::*;

impl FractadyneApp {
    /// Render one fractal panel: navigation (drag-pan, wheel-zoom) + draw. Returns
    /// the panel's response (so the caller can read hover for the dual-view link).
    pub(crate) fn nav_and_draw(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        rect: egui::Rect,
        ppp: f64,
        scroll: f64,
        is_julia: bool,
    ) -> egui::Response {
        let resp = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        let shift = ctx.input(|i| i.modifiers.shift);

        // Zoom box (Shift+drag, or a right-drag): rubber-band a rectangle; on release, zoom so it
        // fills the panel. Handled before borrowing `vp` (uses the separate `self.pointer.zoom_box`
        // field). The right-drag was the single view's alone until hygiene stage 8 (UI-14): in the
        // dual view it did nothing while the README and the click-zoom notes promised it. Here it
        // is the same box as Shift's (`zoom_box_step`, any button's release applies it); the pane
        // pans only on a primary drag, and its click zoom wants a click, so neither takes it.
        if (resp.drag_started() && shift) || resp.drag_started_by(egui::PointerButton::Secondary) {
            if let Some(p) = resp.interact_pointer_pos() {
                self.pointer.zoom_box = Some(ZoomBox { start: p, end: p, is_julia });
            }
        }
        // Click-to-zoom, on whichever panel the click landed in. ⛔This used to exist ONLY in
        // `draw_central`, the single-view path, so in dual view the armed tool did nothing at all —
        // no zoom, not even the magnifier cursor — while its toolbar button and its factor selector
        // sat there looking live (field report 2026-09-17). A control that is offered and does
        // nothing is worse than one that is absent.
        //
        // ⭐The plain click belongs to the armed tool. On the Mandelbrot panel a plain click
        // otherwise pins the Julia parameter, so while this tool is on, pinning moves to
        // Ctrl+click; `draw_dual` owns that half of the rule and the two must agree.
        // ⛔**DEFERRED, because `recenter_and_zoom` reads the viewport's OWN width and height** to
        // work out where the center is, and this runs before `vp.set_size` below. Applying the
        // click here recenters against whatever size the viewport was left at last frame, and the
        // clicked point lands off-center by half the difference — which is most of a panel when
        // the canvas has just changed shape (a dual-split drag, a side panel expanding, coming
        // back from single view). That is the 2026-09-17 report, "clicking at the center of spiral
        // points and the center shifts more than I would expect from my imprecision". The box-zoom
        // below is deferred past `set_size` for exactly this reason; so is this now.
        let mut pending_click_zoom: Option<(f64, f64, bool)> = None;
        if self.click_zoom {
            if resp.hovered() && !resp.dragged() {
                ctx.set_cursor_icon(egui::CursorIcon::ZoomIn);
            }
            // ⭐Shift now ARMS THE RETICLE rather than standing aside. It still reserves the DRAG
            // for box-zoom, and `clicked()` never fires on a drag, so the two do not collide: hold
            // Shift to see where you are pointing, click without moving to take it, or drag to box
            // a region instead.
            let armed = shift && resp.hovered() && !resp.dragged() && self.pointer.zoom_box.is_none();
            // Only THIS panel's anchor is this panel's business: `draw_dual` runs this body once per
            // panel, so an unconditional reset here would have the un-hovered panel clear the
            // anchor the hovered one had just set.
            if !armed && self.reticle_anchor.is_some_and(|(j, _)| j == is_julia) {
                self.reticle_anchor = None;
            }
            // The damped aim point, kept for the click below so that Shift+click takes what the
            // reticle is SHOWING rather than where the cursor happens to be.
            let mut aim_at: Option<egui::Pos2> = None;
            if armed {
                if let Some(p) = resp.hover_pos() {
                    let anchor = match self.reticle_anchor {
                        Some((j, a)) if j == is_julia => a,
                        _ => {
                            self.reticle_anchor = Some((is_julia, p));
                            p
                        }
                    };
                    // Fine aiming: a quarter of the hand's displacement from the anchor, held
                    // inside the panel so the aim can never be somewhere unrenderable.
                    let aim = rect.clamp(anchor + (p - anchor) * RETICLE_AIM_GAIN);
                    aim_at = Some(aim);
                    let l = aim - rect.min;
                    let vp = if is_julia { &self.julia_viewport } else { &self.viewport };
                    let (cx, cy) = vp.pixel_to_complex(l.x as f64 * ppp, l.y as f64 * ppp);
                    let f = self.render_cfg.click_zoom_factor.max(1.01) as f64;
                    self.reticle_want = Some(ReticleAt {
                        cx,
                        cy,
                        log2mag: vp.log2_magnification() + f.log2(),
                        precision: vp.precision,
                        screen: aim,
                        cursor: p,
                    });
                    ctx.request_repaint();
                }
            }
            // A click on a mass's or a mirror's marker selects it instead (stage B8, below).
            if (resp.clicked() || resp.secondary_clicked())
                && self.pointer.zoom_box.is_none()
                && !ctx.input(|i| i.modifiers.command)
                && self.marker_click(&resp, rect, ppp, is_julia).is_none()
            {
                // ⚠The AIM wins when the reticle is up. Taking `interact_pointer_pos` there would
                // zoom to a point a few hundred pixels from the one the magnifier just showed —
                // the aim and the cursor are deliberately no longer the same place.
                if let Some(p) = aim_at.or_else(|| resp.interact_pointer_pos()) {
                    let l = p - rect.min;
                    pending_click_zoom =
                        Some((l.x as f64 * ppp, l.y as f64 * ppp, resp.secondary_clicked()));
                }
            }
        }
        let mut apply_zoom: Option<(f64, f64, f64)> = None; // (box_cx_px, box_cy_px, factor)
        let (zoom_boxing, zoom) = self.zoom_box_step(ctx, &resp, rect, ppp, is_julia);
        if zoom.is_some() {
            apply_zoom = zoom;
        }

        // Ctrl+drag turns the pane instead of panning it (design/view-rotation.md R4).
        let turning = ctx.input(|i| i.modifiers.command) && self.fractal.is_escape_time();
        // A press on a mass's marker drags the mass, not the pane (design/masses.md §4 point 2): asked
        // before `vp` borrows the pane's viewport.
        let mass_drag = !zoom_boxing
            && (self.mass_marker_drag(&resp, rect, ppp, ctx, is_julia)
                || self.element_marker_drag(&resp, rect, ppp, ctx, is_julia));
        // A click on one (no drag) selects it, its rows open in the panel (stage B8).
        if !zoom_boxing {
            self.pick_marker_click(&resp, rect, ppp, ctx, is_julia);
        }
        let vp = if is_julia {
            &mut self.julia_viewport
        } else {
            &mut self.viewport
        };
        let (nw, nh) = (rect.width() as f64 * ppp, rect.height() as f64 * ppp);
        // A canvas size change (window maximize / restore / edge-drag, or a dual-split drag) counts
        // as interacting, so the resize renders coarse and settles to full AA once the size holds —
        // otherwise every resize step re-renders at full 8× AA and the resize stutters.
        let resized = (nw - vp.width_px).abs() > 0.5 || (nh - vp.height_px).abs() > 0.5;
        vp.set_size(nw, nh);
        // Now that the viewport agrees with the panel it is drawn in, the clicked pixel means what
        // the user pointed at. Applied inline rather than through `click_zoom_at_view` because
        // `vp` holds a mutable borrow of a `self` field until well below here, so a `&mut self`
        // method cannot be called yet; `self.pointer` is a disjoint field and is fine. Only
        // `record_nav` has to wait, and it does.
        let mut click_zoom_navigated = false;
        if let Some((px, py, out)) = pending_click_zoom.take() {
            let f = self.render_cfg.click_zoom_factor.max(1.01) as f64;
            // What the user pointed at, read BEFORE the view moves. The line below compares it to
            // where the center ended up, which is the only way to tell a mis-landing from the
            // thing it is far more often: aim error multiplied by the zoom factor. Recentering puts
            // the clicked pixel exactly at the center, so a miss of d pixels becomes d × factor
            // pixels once the scale shrinks — at 50× a 8-pixel miss lands the target 400 px off,
            // a third of a panel, from an aim error the eye cannot even see beforehand. Always on:
            // a click is a rare event, so there is nothing to rate-limit.
            let aim = vp.pixel_to_complex(px, py);
            vp.recenter_and_zoom(px, py, if out { f } else { 1.0 / f });
            let prec = vp.precision;
            let upp_l2 = vp.units_per_pixel.log2();
            let dx = fractadyne_core::sub_f64(&vp.center_x, &aim.0, prec);
            let dy = fractadyne_core::sub_f64(&vp.center_y, &aim.1, prec);
            let dist = (dx * dx + dy * dy).sqrt();
            let err_px = if dist > 0.0 { (dist.log2() - upp_l2).exp2() } else { 0.0 };
            let (w, h) = (vp.width_px, vp.height_px);
            crate::diag::log_line(
                "view",
                &format!(
                    "click-zoom view {}: clicked ({px:.1},{py:.1}) of {w:.0}x{h:.0} px, \
                     factor {}{f:.0}× — the clicked point landed {err_px:.2} px from center \
                     (anything near 0 means the click was exact and what moved is your aim, \
                     magnified {f:.0}×)",
                    is_julia as usize,
                    if out { "1/" } else { "" },
                ),
            );
            self.pointer.zoom_vel = 0.0; // cancel any glide so the jump lands clean
            self.pointer.settle_t[is_julia as usize] = ctx.input(|i| i.time);
            click_zoom_navigated = true;
        }
        if let Some((bcx, bcy, factor)) = apply_zoom {
            let (w, h) = (vp.width_px, vp.height_px);
            vp.pan_pixels(w * 0.5 - bcx, h * 0.5 - bcy); // box center → screen center
            vp.zoom_at(w * 0.5, h * 0.5, factor); // then zoom the box to fill
        }
        // Plain drag pans (unless we're dragging a zoom box); Ctrl+drag turns.
        if !zoom_boxing && !mass_drag && resp.dragged_by(egui::PointerButton::Primary) {
            let d = resp.drag_delta();
            if turning {
                if let Some(t) = resp.interact_pointer_pos().and_then(|p| crate::ui::central::drag_turn_degrees(rect.center(), p, d)) {
                    vp.rotation = fractadyne_core::wrap_rotation(vp.rotation + t);
                }
            } else {
                vp.pan_pixels(d.x as f64 * ppp, d.y as f64 * ppp);
            }
        }
        let hovering = resp.hover_pos().is_some();
        if scroll != 0.0 {
            if let Some(p) = resp.hover_pos() {
                let l = p - rect.min;
                // `scroll` arrives gain-scaled (`draw_dual` → `wheel_points`).
                let f = crate::ui::central::wheel_zoom_factor(scroll);
                vp.zoom_at(l.x as f64 * ppp, l.y as f64 * ppp, f);
            }
        }
        let now = ctx.input(|i| i.time);
        // Dismiss a still-open menu the moment the user starts navigating the view. egui closes
        // menus on a click elsewhere, but wheel-zoom never clicks, and a drag's press can land on
        // the canvas without registering as one — either way the dropdown would hang over the
        // fractal while it pans/zooms underneath. Deliberately excludes `resized` (a window resize
        // isn't the user leaving the menu) but includes a zoom-box drag (pointer engagement).
        // (Inline rather than a `&self` helper: `vp` mutably borrows a self field here, so only
        // disjoint field reads — `menu_bar_id` is one — are allowed, not whole-`self` calls.)
        if resp.dragged()
            || apply_zoom.is_some()
            || (scroll != 0.0 && hovering)
            || (self.pointer.zoom_vel.abs() > 1e-3 && hovering)
        {
            if let Some(id) = self.menu_bar_id {
                // egui keeps the bar's open-menu state in a `BarState` keyed by the bar row's
                // `Ui::id` (recorded in `draw_menu_bar`); storing a default clears it through
                // public API. Guarded so egui memory isn't dirtied when no menu is open.
                if egui::menu::BarState::load(ctx, id).is_some() {
                    egui::menu::BarState::default().store(ctx, id);
                }
            }
        }
        // Drawing a zoom box drags the pointer but does NOT move the view, so it must not
        // count as "active" (that would drop the render back to the coarse moving preview).
        // Only the actual zoom application (apply_zoom) counts.
        let active = resized
            || (resp.dragged() && !zoom_boxing)
            || apply_zoom.is_some()
            || (scroll != 0.0 && hovering)
            || (self.pointer.zoom_vel.abs() > 1e-3 && hovering);
        let view = is_julia as usize;
        if active {
            self.pointer.settle_t[view] = now;
            // Diagnostic (tile trace): WHICH term claims activity in a dual-view pane, as the single
            // view's says (`nav_and_draw`): a phantom one keeps the pane "interacting" for good.
            if crate::diag::trace_on("tile") {
                crate::diag::trace(
                    "tile",
                    format!(
                        "dual active v={view}: resized={resized} ({nw:.2}x{nh:.2}) dragged={} apply_zoom={} \
                         scroll={scroll} hovering={hovering} zoom_vel={:.3e}",
                        resp.dragged() && !zoom_boxing,
                        apply_zoom.is_some(),
                        self.pointer.zoom_vel,
                    ),
                );
            }
        }
        let interacting = now - self.pointer.settle_t[view] < SETTLE_DELAY;
        self.view_guard(ctx, "navigation (wheel, Space glide, drag, click or box zoom)", false);
        let vp = if is_julia { &self.julia_viewport } else { &self.viewport };

        let eff_iter = if self.render_cfg.auto_iter {
            // Full depth-appropriate pixel appetite; freeze safety comes from the reference-length
            // cap (LIVE_REF_CAP via build_params), not the pixel count (see draw_central).
            vp.recommended_max_iter(self.render_cfg.max_iter)
        } else {
            self.render_cfg.max_iter
        };
        let center_bf = [vp.center_x.clone(), vp.center_y.clone()];
        let center = vp.center_f64();
        let span = vp.complex_span_fe();
        let mag = vp.magnification();
        let log2mag = vp.log2_magnification();
        // Progressive settle AA (after the `vp` borrow ends): coarse (1×) while moving, then refine
        // 1×→2×→4×→… up to the chosen level over consecutive frames, so a heavy view never blocks on
        // one full-AA frame.
        let aa_target = if interacting || self.tour_playing() || self.trap_phase_animating() {
            // Scripted playback: no settle AA ramp — see the note in `ui/central.rs`. Its cost is
            // quadratic and, outside the floatexp path, nothing bounds it. A turning trap phase
            // neither: each step waits for its picture to finish (`trap_phase_step`), and at 4x4
            // samples a pixel that took 16 times as long (2026-11-25).
            self.pointer.settle_frame[view] = 0;
            1
        } else {
            let ss = aa_ramp(self.pointer.settle_frame[view], self.render_cfg.aa);
            // Hold the ramp while a tiled settle is mid-grid: advancing ss changes the iterate key,
            // which would restart the grid every few frames and the view would never finish
            // sharpening. The ramp resumes the frame after the grid completes.
            if ss < self.render_cfg.aa && !self.perf.tile_pending[view] {
                self.pointer.settle_frame[view] += 1;
                self.schedule_repaint(ctx); // render the next, sharper AA stage
            }
            ss
        };
        // Progressive on-settle supersampling (deep-zoom despeckle): once the ordinary settle
        // finishes, fold sub-pixel-jittered samples into a running average until it converges (see
        // `drive_accumulation`). `busy` = a settle grid / chunk progression / reference build is
        // still in flight, so the current sample is not yet a complete frame.
        let accum_busy = self.perf.tile_pending[view]
            || self.perf.chunk_pending[view]
            || self.recompute_rx[view].is_some();
        if click_zoom_navigated {
            self.record_nav(); // deferred past the viewport borrow; see the click-zoom block above
            // Snap to the nearest nucleus, if asked. Only the Mandelbrot panel: a Julia view has
            // no minibrot nuclei to solve for, and the solver would be answering a question that
            // does not apply to it.
            if self.click_zoom_snap && !is_julia {
                self.start_snap_solve(ctx);
            }
        }
        self.track_view_jump(view, ctx);
        self.drive_accumulation(ctx, view, interacting, accum_busy, log2mag);
        let res = [
            (rect.width() as f64 * ppp) as u32,
            (rect.height() as f64 * ppp) as u32,
        ];
        let view_id = if is_julia { 1 } else { 0 };
        // Pan reprojection: while dragging, keep the last detailed frame and just translate it
        // with the cursor; re-render (at settled quality) only once the drag stops and the view
        // settles. Without this the coarse moving preview shows no detail at deep zoom, so you
        // can't see what you're panning toward. `pan_px` accumulates the same device-pixel
        // deltas fed to `pan_pixels`, so the slide matches the eventual settled render exactly.
        if resp.drag_started_by(egui::PointerButton::Primary)
            && !zoom_boxing
            && !turning
            && !mass_drag
        {
            self.pointer.pan_px = egui::Vec2::ZERO;
            self.pointer.pan_view = Some(view_id);
        }
        if self.pointer.pan_view == Some(view_id)
            && !zoom_boxing
            && !turning
            && !mass_drag
            && resp.dragged_by(egui::PointerButton::Primary)
        {
            let d = resp.drag_delta();
            self.pointer.pan_px += egui::vec2(d.x * ppp as f32, d.y * ppp as f32);
        }
        // ⭐YIELD THE GPU WHILE A TOUR RENDER OWNS IT (user-reported, 2026-08-16).
        //
        // The "Render tour…" dialog runs the render as a CHILD PROCESS, and nothing used to stop
        // the live view re-iterating behind it — in fact the dialog calls `request_repaint()` every
        // frame to animate its progress readout, so the parent was being woken deliberately to
        // compete with the single heaviest GPU work this app does. Two costs, and the second is the
        // one that matters:
        //
        //  - the render is simply slower, sharing the device with a full-quality live frame;
        //  - the CHILD'S COST MEASUREMENTS ARE POLLUTED. Its frame-cost controller sizes dispatches
        //    from measured GPU time while an uncontrolled second consumer is on the same card, so
        //    it prices frames it never rendered alone. That is the same error as running a gate
        //    beside a compile (design/torture-suite.md §P8), and here it feeds a controller whose
        //    mispricing has already cost two devices.
        //
        // Reuses the existing reproject path rather than inventing a suspend: `Some([0.0, 0.0])`
        // is exactly what a resize does — hold the last completed frame and re-sample it, no
        // iterate dispatch. Checked FIRST so it also wins over pan/zoom interaction.
        // The same holds for farm frames rendered on this machine: a render client mid-frame, or a
        // farm controller measuring its anchors or rendering through its own local client.
        let render_child_busy = self.tour_render.child.is_some()
            || self.zoom_video.child.is_some()
            || self.farm_client.rendering()
            || self.farm_controller.rendering_here();
        let reproject = if render_child_busy {
            Some([0.0, 0.0])
        } else if self.pointer.pan_view == Some(view_id) && interacting {
            self.schedule_repaint(ctx); // keep rendering until the view settles
            Some([
                self.pointer.pan_px.x / res[0].max(1) as f32,
                self.pointer.pan_px.y / res[1].max(1) as f32,
            ])
        } else if resized {
            // Window/panel resize: hold the last frame rather than stretching it to the new aspect
            // ratio. The color pass fit-centers the frozen frame at native scale (center stays
            // centered) and fills any newly revealed border with the average color, until the size
            // settles and it re-iterates. `pan_px` stays at whatever it was (uv offset 0 here).
            self.schedule_repaint(ctx);
            Some([0.0, 0.0])
        } else {
            if self.pointer.pan_view == Some(view_id) {
                self.pointer.pan_view = None; // settled → next frame does a full re-iterate
            }
            None
        };
        // Only the live view may start a tiled settle (the profiling/benchmark callers of
        // `build_params` time single dispatches).
        self.allow_tiled_settle = true;
        let mut params = self.build_params(
            center_bf,
            center,
            span,
            mag,
            log2mag,
            self.fractal,
            is_julia,
            eff_iter,
            interacting,
            aa_target,
            res,
            view_id,
            reproject,
        );
        self.allow_tiled_settle = false;
        // Progressive supersampling: rule on the proposed fold against the frame just built.
        self.accum_confirm(ctx, view, &mut params);
        // A settle grid (or a chunked iteration progression) in progress needs the next frame
        // promptly — each frame renders one tile / one iteration range.
        if self.perf.tile_pending[view_id as usize]
            || self.perf.chunk_pending[view_id as usize]
            || self.palette_moving(view_id as usize)
        {
            self.schedule_repaint(ctx);
        }
        // What a `--uitest` value picture's exports are made on, for the set's pane as the single view
        // notes it (ui/central.rs): without it every value picture of the dual view was lost.
        if view_id == 0 {
            self.uitest_note_drawn(&params);
        }
        add_mandelbrot(ui.painter(), rect, params);
        // The mirrors and lenses, then the masses' markers, over the pane's picture (design/masses.md
        // §4 point 2, design/optics.md step 6).
        self.draw_element_markers(&ui.painter_at(rect), rect, ppp, resp.hover_pos(), is_julia);
        self.draw_mass_markers(&ui.painter_at(rect), rect, ppp, resp.hover_pos(), is_julia);
        resp
    }

    /// Screen position (points) of a complex coordinate in the Mandelbrot viewport,
    /// within the given panel rect. Inverse of `complex_at_pixel_f64`.
    pub(crate) fn complex_screen_pos(&self, c: (f64, f64), rect: egui::Rect, ppp: f64) -> egui::Pos2 {
        let (px, py) = self.viewport.pixel_of_f64(c);
        egui::pos2(
            rect.min.x + (px / ppp) as f32,
            rect.min.y + (py / ppp) as f32,
        )
    }
}
