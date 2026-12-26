//! The central fractal canvas: single/dual view, orbit + minimap overlays, and the brand
//! watermark (the 2026 UI split out of main.rs). `impl FractadyneApp` blocks moved
//! verbatim from `main.rs`.
use crate::*;

/// Width of the draggable separator between the dual view's two panels.
const DUAL_HANDLE_W: f32 = 6.0;

/// How long a view is at work before its spinner turns, seconds: a build quick enough to feel
/// instant goes unmarked. And how long without a frame of it ends one stretch of work.
const SPIN_DELAY: f64 = 0.15;
const SPIN_GAP: f64 = 1.5;

/// Whether a view that last changed at `changed` still counts as moving at `now`, drawn rough:
/// up to [`SETTLE_DELAY`] after the change. A frame that says so asks for the one that will not.
/// Nothing else has to: a drag and a glide ask for their own frames, but a view just opened has
/// neither, and it slept on its rough picture until the next input (2026-12-25, in two of six
/// openings left alone).
pub(crate) fn still_moving(ctx: &egui::Context, changed: f64, now: f64) -> bool {
    let moving = now - changed < SETTLE_DELAY;
    if moving {
        let left = (SETTLE_DELAY - (now - changed)).clamp(0.0, SETTLE_DELAY);
        crate::diag::repaint_after(ctx, std::time::Duration::from_secs_f64(left));
    }
    moving
}

/// One wheel notch as egui reports it on the desktop: a line of scroll is 40 points
/// (`Options::line_scroll_speed`). Trackpads and free-spinning wheels report points directly.
pub(crate) const WHEEL_POINTS_PER_NOTCH: f64 = 40.0;
/// Octaves a wheel notch zooms at rest (×1.11). It was 0.087 (`exp(−0.0015 × 40)`, ×1.06): 11.5
/// notches for one doubling, which the maintainer found slow (2026-10-21).
pub(crate) const WHEEL_OCT_PER_NOTCH: f64 = 0.15;
/// The wheel's acceleration: turned faster than `WHEEL_ACCEL_FROM` notches a second, each notch
/// zooms further, up to `WHEEL_ACCEL_MAX`× at `WHEEL_ACCEL_FROM + WHEEL_ACCEL_SPAN`. A single click
/// or a slow turn stays at the resting step, so a small adjustment stays small.
pub(crate) const WHEEL_ACCEL_FROM: f64 = 4.0;
pub(crate) const WHEEL_ACCEL_SPAN: f64 = 8.0;
pub(crate) const WHEEL_ACCEL_MAX: f64 = 3.0;
/// How long the wheel's rate remembers a notch, seconds (the weight decays as `exp(−t/τ)`).
pub(crate) const WHEEL_RATE_TAU: f64 = 0.3;

/// The wheel's rate (notches a second, signed by direction) after `dt` seconds in which it turned
/// `notches` (signed): an exponentially weighted count, so a steady N notches a second reads N.
/// Turning the other way starts the count over — a reversal is a correction, not more speed.
pub(crate) fn wheel_rate_step(rate: f64, dt: f64, notches: f64) -> f64 {
    let reversed = notches != 0.0 && rate != 0.0 && notches.signum() != rate.signum();
    let kept = if reversed { 0.0 } else { rate * (-dt.max(0.0) / WHEEL_RATE_TAU).exp() };
    kept + notches / WHEEL_RATE_TAU
}

/// How much further than the resting step a notch zooms at `rate` notches a second.
pub(crate) fn wheel_gain(rate: f64) -> f64 {
    1.0 + (WHEEL_ACCEL_MAX - 1.0) * ((rate.abs() - WHEEL_ACCEL_FROM) / WHEEL_ACCEL_SPAN).clamp(0.0, 1.0)
}

/// The zoom factor `zoom_at` takes for `points` of (smoothed, gain-scaled) wheel scroll: up (+)
/// zooms in, by [`WHEEL_OCT_PER_NOTCH`] octaves a notch.
pub(crate) fn wheel_zoom_factor(points: f64) -> f64 {
    (-(points / WHEEL_POINTS_PER_NOTCH) * WHEEL_OCT_PER_NOTCH * std::f64::consts::LN_2).exp()
}

/// The dual view's two panel rectangles: the parameter plane on the left, its Julia on the right,
/// with [`DUAL_HANDLE_W`] of separator between them.
///
/// Pure geometry, split out of `draw_dual` because it is what checklist steps 45 and 46 actually
/// describe. The split is clamped here, once, so no caller can produce a divider the viewer
/// cannot drag back.
pub(crate) fn dual_panel_rects(full: egui::Rect, split: f32) -> (egui::Rect, egui::Rect) {
    let mid = full.min.x + full.width() * split.clamp(crate::DUAL_SPLIT_MIN, crate::DUAL_SPLIT_MAX);
    (
        egui::Rect::from_min_max(full.min, egui::pos2(mid - DUAL_HANDLE_W * 0.5, full.max.y)),
        egui::Rect::from_min_max(egui::pos2(mid + DUAL_HANDLE_W * 0.5, full.min.y), full.max),
    )
}

/// Which panel a pointer is over: `Some(false)` = the parameter plane, `Some(true)` = the Julia
/// panel, `None` = the separator or outside.
///
/// This is the whole mechanism behind "the Julia side zooms independently": every gesture in the
/// dual view is routed by this answer, so a pointer that belonged to both panels — or to neither
/// where it should belong to one — would zoom the wrong view or nothing at all.
pub(crate) fn dual_panel_at(full: egui::Rect, split: f32, p: egui::Pos2) -> Option<bool> {
    let (left, right) = dual_panel_rects(full, split);
    if left.contains(p) {
        Some(false)
    } else if right.contains(p) {
        Some(true)
    } else {
        None
    }
}

/// The painter for **decoration drawn onto the fractal** — the brand mark, tour captions, tour
/// callouts. Anything belonging to the picture rather than to the interface.
///
/// ⚠**Never `Order::Middle`.** That is where a `Window` lives, and a `Middle` layer whose shapes
/// are added later in the frame paints over it — so decoration drawn there covers every dialog it
/// happens to sit under. Reported twice: a tour caption over the "Render tour" dialog, and the
/// "Fd" mark over "Go to location" (user, 2026-08-31). The first was patched by lifting that one
/// dialog to `Order::Foreground`, which fixes one pair and leaves the class open. Ordering the
/// decoration below every window closes it.
///
/// It shares `LayerId::background()` with the panels, so "above the fractal" needs no reasoning
/// about layer sequencing at all: shapes within one layer paint in the order they are added, and
/// this runs after the panels have drawn. (A private `Order::Background` layer also works —
/// measured, and `Context::run` registers the background area before any other, so it is drawn
/// first within that order. One layer is simply one fewer thing whose ordering has to hold.)
pub(crate) fn decor_painter(ctx: &egui::Context) -> egui::Painter {
    ctx.layer_painter(decor_layer())
}

/// The layer [`decor_painter`] paints into. Named so the invariant can be asserted — see
/// `decoration_paints_below_dialogs`.
pub(crate) fn decor_layer() -> egui::LayerId {
    egui::LayerId::background()
}

/// How far a turning drag (Ctrl+drag, design/view-rotation.md R4) turns the view, in degrees,
/// positive counterclockwise: the change in the pointer's angle about the view's center `c` over the
/// frame's move `delta`, ending at `now` (screen points, y down). The picture follows the pointer
/// round the center. `None` within a few points of the center, where the angle means nothing.
pub(crate) fn drag_turn_degrees(c: egui::Pos2, now: egui::Pos2, delta: egui::Vec2) -> Option<f64> {
    const NEAR: f32 = 8.0;
    let prev = now - delta;
    let angle = |p: egui::Pos2| -> Option<f64> {
        let (dx, dy) = (f64::from(p.x - c.x), f64::from(c.y - p.y));
        (dx.hypot(dy) >= f64::from(NEAR)).then(|| dy.atan2(dx))
    };
    let d = angle(now)? - angle(prev)?;
    // The short way round: a move across the left of the center is a small turn, not nearly a whole one.
    let d = (d + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
    Some(d.to_degrees())
}

impl FractadyneApp {
    /// The zoom velocity to APPLY this frame: `pointer.zoom_vel` damped by the deep-zoom pipeline
    /// lag (the `PACE_LAG_LO..HI` window shared with the script-playback pacer). When the async
    /// reference rebuild is behind a fast dive, slowing the zoom keeps a fresh reference under the
    /// view instead of outrunning it into a stale-reprojection blur — the image stays sharp, the
    /// dive just takes longer. Zoom-out (vel < 0) is never damped (it relieves the lag), and the
    /// damping bottoms out at 10% so input never feels dead. Shallow views sit at lag 0 → untouched.
    pub(crate) fn paced_zoom_vel(&self) -> f64 {
        let v = self.pointer.zoom_vel;
        if v <= 0.0 {
            return v;
        }
        let lag = self.ref_cache.iter().map(|c| c.last_depth_lag).fold(0.0, f64::max);
        let hold = ((lag - crate::PACE_LAG_LO) / (crate::PACE_LAG_HI - crate::PACE_LAG_LO)).clamp(0.0, 1.0);
        v * (1.0 - 0.9 * hold)
    }

    /// Dual linked view: Mandelbrot (left) ↔ Julia (right). Hovering the Mandelbrot
    /// sets the Julia parameter `c`.
    /// Advance the wheel's rate by this frame's raw notches (`wheel_rate_step`), counting only a
    /// wheel turned over the canvas (`over`): scrolling a panel or a menu is not zooming.
    pub(crate) fn wheel_tick(&mut self, ctx: &egui::Context, over: bool) {
        let (raw, now) = ctx.input(|i| (i.raw_scroll_delta.y as f64, i.time));
        let notches = if over { raw / WHEEL_POINTS_PER_NOTCH } else { 0.0 };
        let dt = (now - self.pointer.wheel_t).clamp(0.0, 1.0);
        self.pointer.wheel_rate = wheel_rate_step(self.pointer.wheel_rate, dt, notches);
        self.pointer.wheel_t = now;
    }

    /// This frame's smoothed wheel scroll, scaled by the wheel's acceleration (`wheel_gain`): what
    /// [`wheel_zoom_factor`] turns into a zoom.
    pub(crate) fn wheel_points(&self, smooth: f64) -> f64 {
        smooth * wheel_gain(self.pointer.wheel_rate)
    }

    pub(crate) fn draw_dual(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let ppp = ctx.pixels_per_point() as f64;
        let full = ui.max_rect();
        // Split position from the persisted fraction; a small gap between the panels holds the
        // draggable separator (handled at the end of this fn, so it draws on top).
        let (left, right) = dual_panel_rects(full, self.dual_split);
        self.perf.layout.dual_panes = Some([left, right]);
        let scroll = self.wheel_points(ctx.input(|i| i.smooth_scroll_delta.y) as f64);

        // Continuous zoom (hold Space / Shift+Space) toward the cursor, on the panel
        // it is over. Applied before drawing so this frame reflects it.
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        // Space is a HOLD hotkey, so it must yield whenever the keyboard belongs to a widget —
        // typing a space into a dialog's text field (e.g. the script-export note) was zooming
        // the view underneath. Same gate the discrete hotkeys use.
        let (space, shift) = ctx.input(|i| (i.key_down(egui::Key::Space), i.modifiers.shift));
        // `--zoomtest` holds a virtual key here too (the single-view path reads it the same
        // way), so a dual-view glide is this exact code path: with no pointer, the virtual key
        // glides the Mandelbrot pane about its center — a user with the mouse parked over it.
        let virtual_key = self.harness_holds_space();
        let space = (space && !ctx.wants_keyboard_input()) || virtual_key;
        let dt = (ctx.input(|i| i.stable_dt) as f64).clamp(0.0, 0.1);
        let panel = pointer
            .and_then(|p| {
                dual_panel_at(full, self.dual_split, p).map(|is_julia| {
                    (p, if is_julia { right } else { left }, is_julia)
                })
            })
            .or_else(|| virtual_key.then(|| (left.center(), left, false)));
        let rate = ZOOM_RATE * self.render_cfg.zoom_rate as f64;
        let target = if space && panel.is_some() {
            if shift {
                -rate
            } else {
                rate
            }
        } else {
            0.0
        };
        let ease = 1.0 - (-dt / EASE_TAU).exp();
        self.pointer.zoom_vel += (target - self.pointer.zoom_vel) * ease;
        if target != 0.0 || self.pointer.zoom_vel.abs() > 1e-3 {
            self.schedule_repaint(ctx);
        }
        if self.pointer.zoom_vel.abs() > 1e-3 {
            if let Some((p, r, is_julia)) = panel {
                let l = p - r.min;
                let factor = (-self.paced_zoom_vel() * dt).exp();
                let vp = if is_julia {
                    &mut self.julia_viewport
                } else {
                    &mut self.viewport
                };
                vp.set_size(r.width() as f64 * ppp, r.height() as f64 * ppp);
                vp.zoom_at(l.x as f64 * ppp, l.y as f64 * ppp, factor);
                // ⭐⭐**THE CODE THAT MOVES THE VIEW IS WHAT MARKS IT MOVING** — the same rule
                // `minimap_pan`/`minimap_zoom` follow, and for the same reason. `nav_and_draw`
                // decided this from its own `hovering` (`resp.hover_pos()`, which respects LAYER
                // OCCLUSION and is per-panel), while the zoom above is applied from RAW pointer
                // geometry: a tooltip or menu over the canvas — or a harness driving the virtual
                // key with no pointer at all — zooms the view while the app believes it is
                // SETTLED. Everything keyed on `interacting` then reads the wrong state, and the
                // loudest of those is live auto-normalization: a settled frame's escape-range
                // reading must match the view's signature exactly, which during a zoom it never
                // does, so EVERY reading is discarded and the palette mapping FREEZES. Measured
                // on an 8-octave dual-view glide: 177 of 177 readings discarded, 0 folded, the
                // map stuck at the range it had before the zoom started. That is the 2026-09-17
                // report in one line — "sometimes doesn't normalize" (the frozen map), "the
                // colors bounce around" (it snaps when a reading finally lands on settle) and
                // "a flat color panel" (a log mapping over an old range collapses the new
                // view's escape values into one palette entry).
                self.pointer.settle_t[is_julia as usize] = ctx.input(|i| i.time);
            }
        }

        // Left: Mandelbrot (sets the Mandelbrot viewport size, renders the parameter
        // plane). Drawn first so the size is current before we read a complex coord.
        let resp_l = self.nav_and_draw(ui, ctx, left, ppp, scroll, false);

        // Click toggles the Julia pin: freeze `c` at the clicked point (and mark it),
        // or release if the click lands on the existing marker → resume live hover.
        //
        // ⭐**While click-to-zoom is armed the plain click belongs to the tool**, and pinning moves
        // to Ctrl+click. Both gestures used to want the same plain click here, which is why the
        // tool was never wired into this path at all; giving the armed tool priority is the half of
        // that trade the user notices, since the tool is the one they just switched on. With the
        // tool off this is exactly the old behavior, plain click and nothing to learn.
        // `nav_and_draw` owns the mirror of this rule and the two must agree — if one changes,
        // change the other, or a click will either do both things or neither.
        // A click on a mass's or a mirror's marker selected it instead (`nav_and_draw`, stage B8).
        let pin_click = if self.click_zoom {
            resp_l.clicked() && ctx.input(|i| i.modifiers.command)
        } else {
            resp_l.clicked()
        } && self.marker_click(&resp_l, left, ppp, false).is_none();
        if pin_click {
            if let Some(pos) = resp_l.interact_pointer_pos() {
                let l = pos - left.min;
                let cc = self
                    .viewport
                    .complex_at_pixel_f64(l.x as f64 * ppp, l.y as f64 * ppp);
                let on_marker = self.julia_pin.is_some_and(|pin| {
                    (pos - self.complex_screen_pos(pin, left, ppp)).length() < 12.0
                });
                if on_marker {
                    self.julia_pin = None; // release → live hover resumes
                } else {
                    self.julia_pin = Some(cc);
                    self.julia_c = cc;
                    self.pointer.settle_t[1] = ctx.input(|i| i.time); // only the Julia view changed
                    self.ref_cache[1].ref_pt = None; // Julia changed
                    // ⚠**The Julia parameter is an `f64`, and past ~1e16× the whole panel rounds to
                    // one.** At c ≈ −0.018 an ulp is ~7e-18, while a 1e60 view spans 3e-60 — forty
                    // orders of magnitude finer — so every pixel maps to the same double and the
                    // pin necessarily lands on the view center. That is arithmetic, not a broken
                    // handler, but it looked like one at the 2026-09-17 pass ("Ctrl+click at a deep
                    // zoom set the Julia point at the center — is that expected?"). A limit the user
                    // can SEE the effect of has to be a limit the app will STATE.
                    if cc == self.viewport.center_f64() {
                        crate::diag::log_line(
                            "view",
                            &format!(
                                "julia pin: f64-quantized to the view center at 2^{:.2} — c=({:.17e},{:.17e})",
                                self.viewport.log2_magnification(),
                                cc.0,
                                cc.1
                            ),
                        );
                        self.set_toast(tr!(canvas_julia_pin_quantized), ctx);
                    }
                }
            }
        }

        // Cursor readout + (when not pinned) live Julia `c` from the hovered panel.
        let mut pc = None;
        if let Some((p, r, is_julia)) = panel {
            let l = p - r.min;
            let coord = if is_julia {
                self.julia_viewport
                    .complex_at_pixel_f64(l.x as f64 * ppp, l.y as f64 * ppp)
            } else {
                self.viewport
                    .complex_at_pixel_f64(l.x as f64 * ppp, l.y as f64 * ppp)
            };
            pc = Some(coord);
            // `panel` is raw pointer GEOMETRY, so on its own it also fires while an open menu
            // hangs over the Mandelbrot panel — moving through the menu was re-rendering the
            // Julia view underneath (reported 2026-08-13). `Response::hovered()` respects layer
            // occlusion (false when a menu/popup/dialog is on top at the pointer), so it is the
            // "the pointer really is on the fractal" signal.
            // Not while an export is being set up or made (`export_holds_julia`): the Julia set on
            // screen is the one being exported, and reaching the dialog must not move it.
            if !is_julia
                && self.julia_pin.is_none()
                && coord != self.julia_c
                && resp_l.hovered()
                && !self.export_holds_julia()
            {
                self.julia_c = coord; // live: cursor over Mandelbrot drives the Julia
                self.pointer.settle_t[1] = ctx.input(|i| i.time); // only the Julia panel is changing
                self.ref_cache[1].ref_pt = None;
                self.schedule_repaint(ctx);
            }
        }

        // Right: Julia for the current c.
        let _ = self.nav_and_draw(ui, ctx, right, ppp, scroll, true);

        // Marker at the pinned point on the Mandelbrot panel.
        if let Some(pin) = self.julia_pin {
            let sp = self.complex_screen_pos(pin, left, ppp);
            if left.contains(sp) {
                let painter = ui.painter_at(left);
                painter.circle_stroke(sp, 6.0, egui::Stroke::new(1.5_f32, egui::Color32::WHITE));
                painter.circle_filled(sp, 1.5, egui::Color32::WHITE);
            }
        }

        // Orbit overlay on the hovered panel — or, during a tour, the SCRIPTED point.
        // ⭐The script outranks the cursor while a tour plays. It used to be the other way round
        // (hover wins, scripted point only as a fallback), which meant the scripted orbit was
        // invisible whenever the viewer's mouse happened to rest over the fractal — i.e. where a
        // mouse normally is — and the overlay followed the pointer through a presentation that had
        // authored a specific point to look at. A tour is a presentation, not an interaction.
        if self.anim.show_orbits {
            let hover_wins = !self.tour_playing();
            if let (Some((p, r, is_julia)), true) = (panel, hover_wins) {
                let l = p - r.min;
                let vp = if is_julia {
                    &self.julia_viewport
                } else {
                    &self.viewport
                };
                let cpx = (l.x as f64 * ppp, l.y as f64 * ppp);
                let painter = ui.painter_at(r);
                self.draw_orbit(&painter, r, vp, cpx, is_julia, ppp);
            } else if self.tour_orbits_drawn(&ui.painter_at(left), left, ppp) {
            } else if let Some((ox, oy)) = self.anim.tour_orbit {
                let pr = self.viewport.precision;
                let cpx = self.viewport.complex_to_pixel(
                    &fractadyne_core::BigFloat::from_f64(ox, pr),
                    &fractadyne_core::BigFloat::from_f64(oy, pr),
                );
                let painter = ui.painter_at(left);
                self.draw_orbit(&painter, left, &self.viewport, cpx, false, ppp);
            }
        }

        // "Working" spinner in whichever panel's reference orbit is building off-thread (each view
        // recomputes independently — e.g. hovering the Mandelbrot rebuilds only the Julia's).
        let now = ctx.input(|i| i.time);
        let lp = ui.painter_at(left);
        self.draw_recompute_spinner(ctx, &lp, left, 0, now);
        let rp = ui.painter_at(right);
        self.draw_recompute_spinner(ctx, &rp, right, 1, now);

        // Draggable panel separator: exactly the gap the two panels leave (drawn on top).
        let handle = egui::Rect::from_min_max(
            egui::pos2(left.max.x, full.min.y),
            egui::pos2(right.min.x, full.max.y),
        );
        let sep = ui.interact(handle, ui.id().with("dual_split"), egui::Sense::drag());
        if sep.dragged() {
            if let Some(p) = sep.interact_pointer_pos() {
                self.dual_split = ((p.x - full.min.x) / full.width().max(1.0))
                    .clamp(crate::DUAL_SPLIT_MIN, crate::DUAL_SPLIT_MAX);
            }
        }
        if sep.hovered() || sep.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        let sep_col = if sep.hovered() || sep.dragged() {
            BRAND_ACCENT
        } else {
            egui::Color32::from_gray(50)
        };
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(handle.center().x - 0.5, full.min.y),
                egui::pos2(handle.center().x + 0.5, full.max.y),
            ),
            egui::CornerRadius::ZERO,
            sep_col,
        );

        self.pointer.pointer_complex = pc;
    }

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
        let interacting = still_moving(ctx, self.pointer.settle_t[view], now);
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
            || self.view_building(view);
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
        let params = self.live_params(
            ctx,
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
        match params {
            Some(params) => {
                if view_id == 0 {
                    self.uitest_note_drawn(&params);
                }
                add_mandelbrot(ui.painter(), rect, params);
            }
            None => render::shader_wait::draw_no_picture(ui.painter(), rect),
        }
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

    /// Draw the iteration orbit of `point` (the cursor's complex coordinate) onto
    /// `rect`, using `vp` for the complex→screen mapping. `is_julia` selects the
    /// start/parameter convention (matches the shader): escape-time families orbit
    /// `z₀ = 0, c = point`; Julia/Newton orbit `z₀ = point` with the fixed `c`.
    ///
    /// `cursor_px` is the cursor position in device pixels within the panel. At
    /// shallow/moderate zoom the orbit is iterated in `f64` from the exact cursor
    /// point. Past ~1e12× — where `f64` can't resolve the location — it iterates in
    /// **bignum from the cursor's high-precision coordinate**, so the orbit is the real
    /// orbit *and* still follows the cursor (recomputed each move). With masses it is the orbit they
    /// bend, the one the picture is drawn from.
    pub(crate) fn draw_orbit(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        vp: &Viewport,
        cursor_px: (f64, f64),
        is_julia: bool,
        ppp: f64,
    ) {
        let formula = self.fractal.formula_id();
        let masses = self.masses_now();
        let mag = vp.magnification();
        let (cx0, cy0) = vp.center_f64();
        let key = OrbitKey {
            px: cursor_px.0,
            py: cursor_px.1,
            cx: cx0,
            cy: cy0,
            upp: vp.units_per_pixel.to_f64(),
            rot: vp.rotation,
            julia: is_julia,
            formula,
            custom: self.custom_key_for(self.fractal),
            jcx: self.julia_c.0,
            jcy: self.julia_c.1,
            masses: masses.as_ref().map_or(0, |m| m.key()),
        };
        // Reuse the cached orbit unless the cursor or view changed (the bignum orbit is
        // costly, and the app may repaint for unrelated reasons e.g. palette animation).
        let cached = self
            .orbit_cache
            .borrow()
            .as_ref()
            .filter(|e| e.key == key)
            .map(|e| (e.pts.clone(), e.corners.clone()));
        let (pts, corners): crate::orbit_marks::Path = if let Some(p) = cached {
            p
        } else {
            let deep = mag > 1.0e12 && self.fractal.supports_perturbation();
            let (mut p, mut corners): crate::orbit_marks::Path = if deep {
                // Deep: iterate in bignum from the cursor's arbitrary-precision coord,
                // running out toward escape so the divergent (cursor-sensitive) tail shows.
                let (cbx, cby) = vp.pixel_to_complex(cursor_px.0, cursor_px.1);
                let prec = fractadyne_core::precision_for_magnification(mag);
                let bf = |v: f64| fractadyne_core::BigFloat::from_f64(v, prec);
                let (z0x, z0y, cx, cy) = if is_julia {
                    (cbx, cby, bf(self.julia_c.0), bf(self.julia_c.1))
                } else {
                    (bf(0.0), bf(0.0), cbx, cby)
                };
                let (orbit, len) = match &masses {
                    Some(m) => {
                        let (o, l, _) = fractadyne_core::reference_orbit_masses_t(
                            &z0x, &z0y, &cx, &cy, formula, m, ORBIT_MAX_DEEP, prec, is_julia,
                        );
                        (o, l)
                    }
                    None => fractadyne_core::reference_orbit(
                        &z0x, &z0y, &cx, &cy, formula, ORBIT_MAX_DEEP, prec,
                    ),
                };
                let n = (len as usize).min(orbit.len());
                (
                    orbit[..n]
                        .iter()
                        .map(|s| (s[0] as f64 + s[2] as f64, s[1] as f64 + s[3] as f64))
                        .collect(),
                    Vec::new(),
                )
            } else {
                let point = vp.complex_at_pixel_f64(cursor_px.0, cursor_px.1);
                self.orbit_path_from(point, is_julia, masses.as_ref(), ORBIT_MAX, 1.0e8)
            };
            // Trim the final escape to infinity so the normalized fit / racing dot reflect
            // the real |z|≲4 trajectory rather than one huge blown-up iterate.
            if let Some(k) = p.iter().position(|q| q.0 * q.0 + q.1 * q.1 > 16.0) {
                p.truncate(k + 1);
                corners.truncate(k);
            }
            *self.orbit_cache.borrow_mut() = Some(OrbitCacheEntry {
                key,
                pts: p.clone(),
                corners: corners.clone(),
            });
            (p, corners)
        };
        if pts.len() < 2 {
            return;
        }
        let screen: Vec<egui::Pos2> = if self.anim.orbit_normalize {
            // Normalized: fit the orbit's bounding box to the whole panel, so it reads
            // well at any zoom (the viewport mapping pushes it off-screen once you're
            // deep, since the orbit spans the whole |z|≲2 region). A faint wash keeps
            // the bright orbit legible while the fractal stays visible behind it.
            let mut min = pts[0];
            let mut max = pts[0];
            for &(x, y) in &pts {
                min.0 = min.0.min(x);
                min.1 = min.1.min(y);
                max.0 = max.0.max(x);
                max.1 = max.1.max(y);
            }
            let bw = (max.0 - min.0).max(1.0e-12);
            let bh = (max.1 - min.1).max(1.0e-12);
            let (bcx, bcy) = ((min.0 + max.0) * 0.5, (min.1 + max.1) * 0.5);
            painter.rect_filled(
                rect,
                egui::CornerRadius::ZERO,
                egui::Color32::from_rgba_unmultiplied(0, 0, 0, 48),
            );
            painter.text(
                rect.min + egui::vec2(8.0, 6.0),
                egui::Align2::LEFT_TOP,
                tr!(canvas_orbit_normalized),
                egui::FontId::monospace(11.0),
                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 140),
            );
            // Fit to the panel with an edge margin, preserving aspect ratio.
            let target = rect.shrink(28.0);
            let scale = (target.width() / bw as f32).min(target.height() / bh as f32);
            let center = rect.center();
            let at = move |(x, y): (f64, f64)| {
                egui::pos2(
                    center.x + ((x - bcx) as f32) * scale,
                    center.y - ((y - bcy) as f32) * scale, // flip y (screen +y down)
                )
            };
            pts.iter()
                .map(|&p| at(p))
                .chain(corners.iter().flatten().map(|&p| at(p)))
                .collect()
        } else {
            let at = |p: (f64, f64)| {
                let (px, py) = vp.pixel_of_f64(p);
                egui::pos2(
                    rect.min.x + (px / ppp) as f32,
                    rect.min.y + (py / ppp) as f32,
                )
            };
            pts.iter()
                .map(|&p| at(p))
                .chain(corners.iter().flatten().map(|&p| at(p)))
                .collect()
        };
        // The orbit's points first, then every corner in order: each step's path runs from its point
        // through its corners (design/optics.md step 7) to the next point.
        let (screen, corner_px) = screen.split_at(pts.len());
        let mut next_corner = 0;
        let paths: Vec<Vec<egui::Pos2>> = (0..pts.len().saturating_sub(1))
            .map(|i| {
                let k = corners.get(i).map_or(0, Vec::len);
                let mut l = vec![screen[i]];
                l.extend_from_slice(&corner_px[next_corner..next_corner + k]);
                next_corner += k;
                l.push(screen[i + 1]);
                l
            })
            .collect();
        let n = screen.len();
        // Per-segment polyline: thick & warm near z₀, tapering thinner and shifting
        // hue toward the tail so the direction of iteration reads at a glance.
        let start = egui::Color32::from_rgba_unmultiplied(0xFF, 0xF0, 0x60, 235); // warm yellow
        let end = egui::Color32::from_rgba_unmultiplied(0xFF, 0x30, 0x88, 120); // magenta, faded
        for (i, l) in paths.iter().enumerate() {
            let t = i as f32 / (n - 1).max(1) as f32;
            let w = 3.4 * (1.0 - t) + 0.6; // 4.0 → 0.6 px
            let stroke = egui::Stroke::new(w, lerp_color(start, end, t));
            for s in l.windows(2) {
                painter.line_segment([s[0], s[1]], stroke);
            }
        }
        painter.circle_filled(screen[0], 3.5, egui::Color32::from_rgb(0x40, 0xE0, 0x60)); // z₀
        painter.circle_filled(screen[n - 1], 3.0, egui::Color32::from_rgb(0xFF, 0x50, 0x40)); // last

        // A dot racing out along the orbit on a loop, color cycling over time.
        if self.anim.orbit_anim && n >= 2 {
            let segs = (n - 1) as f32;
            let phase = self.anim.orbit_phase % segs; // 0..segs, restarts at z₀
            let k = (phase.floor() as usize).min(paths.len() - 1);
            let f = phase - k as f32;
            // `f` of the way along step k's path, through its corners.
            let l = &paths[k];
            let total: f32 = l.windows(2).map(|s| s[0].distance(s[1])).sum();
            let mut left = total * f;
            let mut pos = l[l.len() - 1];
            for s in l.windows(2) {
                let seg = s[0].distance(s[1]);
                if left <= seg {
                    pos = s[0] + (s[1] - s[0]) * if seg > 0.0 { left / seg } else { 0.0 };
                    break;
                }
                left -= seg;
            }
            let col = egui::Color32::from(egui::ecolor::Hsva::new(self.anim.orbit_hue, 0.85, 1.0, 1.0));
            let [r, g, b, _] = col.to_array();
            painter.circle_filled(pos, 8.0, egui::Color32::from_rgba_unmultiplied(r, g, b, 70));
            painter.circle_filled(pos, 4.0, col);
            painter.circle_stroke(pos, 4.0, egui::Stroke::new(1.0_f32, egui::Color32::WHITE));
        }
    }

    /// Complex-space delta for a minimap drag of `d` screen pixels over a map `size` pixels
    /// across. The map spans a fixed region ([`MINIMAP_HX`] / [`MINIMAP_HY`] half-extents),
    /// so the scale is independent of the current zoom - which is the point: the gesture is
    /// an overview move, not a fraction of the current view.
    ///
    /// Screen +y is complex -y. That sign is invisible in a screenshot and wrong in exactly
    /// one direction, hence [`minimap_drag_signs`](tests::minimap_drag_signs).
    fn minimap_drag_to_complex(d: egui::Vec2, size: egui::Vec2) -> (f64, f64) {
        let sx = 2.0 * MINIMAP_HX / size.x as f64;
        let sy = 2.0 * MINIMAP_HY / size.y as f64;
        (d.x as f64 * sx, -(d.y as f64) * sy)
    }

    /// Draw the minimap overlay (thumbnail + "you are here" marker + zoom depth), and
    /// handle drag-to-pan and click-to-jump. Anchored bottom-left, above the status bar.
    ///
    /// The three gestures deliberately differ in what they preserve: a CLICK teleports to
    /// that region at home zoom (you are choosing a place to start), a DRAG moves the view
    /// at its current magnification (you are choosing where to look from here), and the
    /// WHEEL changes depth without moving (you are choosing how close).
    /// Draw the discreet "Fd" brand mark in the lower-right of the fractal area (live view). Uses
    /// the header font — F in the light brand text color, d in the amber accent — over a soft dark
    /// halo so it stays legible on any background. Exports rasterize the same mark (`render.rs`).
    /// The precision reticle: a live magnifier under the cursor while Shift is held with
    /// click-to-zoom armed, rendered at the magnification the click is about to land at, so it
    /// previews the result rather than just enlarging what is already on screen.
    ///
    /// Drawn on the foreground layer so it sits over the fractal and the minimap both. The image
    /// carries its own circular alpha (see `update_reticle`), because egui clips to rectangles and
    /// a round hole cannot come from the painter.
    pub(crate) fn draw_reticle(&self, ctx: &egui::Context) {
        let (Some(tex), Some(at)) = (self.reticle_tex.as_ref(), self.reticle_want.as_ref()) else {
            return;
        };
        let p = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("fract_reticle"),
        ));
        let ppp = ctx.pixels_per_point();
        let d = crate::RETICLE_PX as f32 / ppp;
        let r = d * 0.5;
        // Offset up-left of the cursor so the hand does not cover the thing it is aiming with,
        // and flipped near an edge so it never leaves the window.
        let screen = ctx.screen_rect();
        let mut c = at.screen + egui::vec2(r + 26.0, -(r + 26.0));
        if c.x + r > screen.max.x {
            c.x = at.screen.x - (r + 26.0);
        }
        if c.y - r < screen.min.y {
            c.y = at.screen.y + (r + 26.0);
        }
        let accent = crate::theme::ui_accent(ctx);
        p.circle_filled(c, r + 2.0, egui::Color32::from_black_alpha(160));
        p.image(
            tex.id(),
            egui::Rect::from_center_size(c, egui::vec2(d, d)),
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        p.circle_stroke(c, r, egui::Stroke::new(1.5_f32, accent));
        // ⭐**The crosshair is NOT painted here** — it is stamped into the reticle image by
        // `reticle_mark`, where each of its pixels can pick an ink from the fractal underneath it.
        // Four fixed-color strokes on this layer were invisible whenever the content happened to
        // match them (2026-09-17 pass), and no fixed color or shadow fixes that in general.
        // A line back to the aim point, so which point is being magnified is never in doubt.
        p.line_segment([at.screen, c], egui::Stroke::new(1.0_f32, accent.gamma_multiply(0.5)));
        // ⭐**Mark the aim, and tie it to the hand.** With `RETICLE_AIM_GAIN` damping the aim to a
        // quarter of the cursor's displacement, these are two different places on screen, and the
        // click obeys the aim. A magnifier that showed only the bubble would leave the user
        // believing the cursor was the target — so the aim gets a ring of its own, and a faint
        // leader runs out to wherever the hand actually is.
        if at.cursor != at.screen {
            p.line_segment(
                [at.screen, at.cursor],
                egui::Stroke::new(1.0_f32, egui::Color32::from_black_alpha(90)),
            );
        }
        for (w, col) in [(3.0_f32, egui::Color32::from_black_alpha(170)), (1.25, accent)] {
            p.circle_stroke(at.screen, 4.0, egui::Stroke::new(w, col));
        }
    }

    pub(crate) fn draw_watermark(&self, ctx: &egui::Context, rect: egui::Rect) {
        let px = (rect.height() * 0.026).clamp(18.0, 34.0); // small (~20–30 px), discreet
        let mark = ctx.fonts(|f| {
            f.layout_job(theme::brand_mark_job(px, theme::BRAND_TEXT, theme::BRAND_ACCENT))
        });
        let halo = ctx.fonts(|f| {
            let c = egui::Color32::from_black_alpha(120);
            f.layout_job(theme::brand_mark_job(px, c, c))
        });
        let sz = mark.size();
        let pos = egui::pos2(rect.right() - sz.x - 12.0, rect.bottom() - sz.y - 10.0);
        let painter = decor_painter(ctx);
        // Soft glow: the dark mark stamped at a ring of small offsets, then the colored mark on top.
        for off in [
            egui::vec2(1.2, 0.0), egui::vec2(-1.2, 0.0), egui::vec2(0.0, 1.2), egui::vec2(0.0, -1.2),
            egui::vec2(1.0, 1.0), egui::vec2(-1.0, 1.0), egui::vec2(1.0, -1.0), egui::vec2(-1.0, -1.0),
        ] {
            painter.galley(pos + off, halo.clone(), egui::Color32::PLACEHOLDER);
        }
        painter.galley(pos, mark, egui::Color32::PLACEHOLDER);
    }

    /// Draw a small amber "working" spinner in the top-left of view `vi`'s `rect` while a discrete
    /// jump at deep zoom (goto / bookmark / undo / formula switch / dual-Julia hover) holds a
    /// reprojected placeholder — the v0.1.39 async cold-start window where the off-thread bignum
    /// reference build is in flight and no usable reference sits behind the frame yet — so the wait
    /// reads as "computing" rather than hung. `now` is `ctx.input(|i| i.time)`.
    ///
    /// Kept quiet outside that window (see the gate below) and debounced by [`SPIN_DELAY`] so a build
    /// quick enough to feel instant never flashes it. Top-left is the one free corner (perf overlay
    /// = top-right, minimap = bottom-left, watermark = bottom-right).
    /// Is there work in flight for this view worth marking? Every input is a bool, so this is
    /// extracted and pinned rather than left inline: the spinner has now failed to appear in
    /// three separate field reports, each time because an extra condition was riding along
    /// here (a debounce threshold tuned for the wrong frame cadence, then again for settled
    /// walks, then an `!auto_iter` gate that was standing in for "this will be quick").
    /// Whether it is worth SHOWING is a separate question, answered by [`SPIN_DELAY`] at the
    /// call site - which measures duration directly instead of guessing at it.
    pub(crate) fn spinner_busy(
        reference_building: bool,
        tile_pending: bool,
        chunk_pending: bool,
        tour_playing: bool,
    ) -> bool {
        // Tour playback re-invalidates the reference every keyframe, so it would strobe.
        (reference_building || tile_pending || chunk_pending) && !tour_playing
    }

    /// Whether view `vi` is at work on its picture ([`Self::spinner_busy`]): its reference is being
    /// built, its tiles or its walk go on, or it waits for its shaders (in a tour too, whose clock
    /// stands still for it). `view_work` says which.
    pub(crate) fn view_working(&self, vi: usize) -> bool {
        Self::spinner_busy(
            self.recompute_rx[vi].is_some(),
            self.perf.tile_pending[vi],
            self.perf.chunk_pending[vi],
            self.tour_playing(),
        ) || self.waiting_for_shaders(vi)
    }

    /// Whether view `vi`'s spinner is up: the view has been at work past the delay, up to the last
    /// frame that drew it (a pane closed meanwhile is not).
    pub(crate) fn spinner_up(&self, vi: usize, now: f64) -> bool {
        self.view_working(vi)
            && now - self.pointer.spin_last[vi] <= SPIN_GAP
            && now - self.pointer.spin_since[vi] >= SPIN_DELAY
    }

    pub(crate) fn draw_recompute_spinner(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: egui::Rect,
        vi: usize,
        now: f64,
    ) {
        // Show whenever a reference build (bignum orbit + SA + BLA) is in flight for this view — the
        // "working" cue while the deep view resolves, whether that's a cold start, a discrete jump, or
        // a deep pan/zoom refreshing its reference. SPIN_DELAY keeps quick (shallow) builds
        // unmarked so it never strobes, and consecutive frames of one build re-use the same start. Tour
        // playback re-invalidates the reference every keyframe, so suppress there rather than strobe.
        // Also busy during a long refinement: the settle grid / chunked iteration progression
        // renders for many frames after the reference lands (~240 cap-sized tiles at a 4M ask),
        // and without a cue the view looks stalled mid-composite.
        //
        // ⚠This was gated on `!auto_iter`, on the stated theory that auto-iter settles are
        // "sub-second and would strobe". FALSE AT DEPTH, and the third field report about this
        // spinner failing to appear: a 1e31× view with auto-iter ON, refining at 75.7% with
        // 154 ms frames — many seconds of visible work, no cue (2026-08-29). Auto-iter says
        // nothing about how long a settle takes; DEPTH does, and neither is knowable here.
        // `SPIN_DELAY` measures the thing the gate was standing in for — how long this
        // refinement has actually been running — so let it arbitrate rather than a proxy that
        // is wrong in exactly the case the cue exists for.
        if self.view_working(vi) {
            // A real gap since the last in-flight frame re-arms the delay, so each fresh build must
            // again outlast it (a quick one never shows); consecutive frames of one build do not. The
            // threshold MUST exceed the repaint-while-building interval (main.rs throttles idle
            // recompute repaints to ~50 ms) — otherwise every build frame counts as a gap and the
            // delay never accumulates, so the spinner never appears.
            // ⚠0.2 s was tuned for ~50 ms build repaints and broke the moment settled walks
            // arrived: a serialized walk's frames run 200-400+ ms apart (each pass is a real
            // budget-priced dispatch), so EVERY frame counted as a gap, the delay re-armed
            // forever, and the spinner never appeared — field report: a black screen refining at
            // 19.8% with no cue at all. The threshold must exceed one WALK frame, not one build
            // repaint; a genuine between-builds gap is seconds.
            if now - self.pointer.spin_last[vi] > SPIN_GAP {
                self.pointer.spin_since[vi] = now;
            }
            self.pointer.spin_last[vi] = now;
        } else if self.perf.bar_work == Some(vi) {
            // The status bar, drawn before the views, still names the work that has just ended.
            ctx.request_repaint();
        }
        // Drawn only once a build has held the placeholder past the delay; clears the instant the
        // work ends, so the spinner never lingers over the finished frame.
        if !self.spinner_up(vi, now) {
            return;
        }
        // The event loop already repaints continuously while a recompute is in flight (main.rs), so
        // the arc animates; request one anyway to keep this self-contained.
        ctx.request_repaint();

        // Rotating arc, tail faded so the spin direction reads, over a soft dark disc so it stays
        // legible on any fractal content (bright or dark).
        let c = egui::pos2(rect.left() + 24.0, rect.top() + 24.0);
        let r = 9.0_f32;
        painter.circle_filled(c, r + 5.0, egui::Color32::from_black_alpha(70));
        let n = 18;
        let span = std::f32::consts::TAU * 0.78; // ~280° open arc
        let head = now as f32 * 4.2; // rotation rate (rad/s)
        let at = |a: f32| egui::pos2(c.x + r * a.cos(), c.y + r * a.sin());
        for i in 0..n {
            let t = i as f32 / n as f32;
            let alpha = (40.0 + 205.0 * t) as u8; // faint tail → bright head
            painter.line_segment(
                [at(head + span * t), at(head + span * (i + 1) as f32 / n as f32)],
                egui::Stroke::new(
                    2.4_f32,
                    egui::Color32::from_rgba_unmultiplied(0xE0, 0xA0, 0x30, alpha),
                ),
            );
        }
    }

    /// Pan the main view from the OVERVIEW MAP, by a delta in complex units.
    ///
    /// ⭐⭐**Marking the view interacting is the load-bearing half.** Moving the view from the
    /// minimap used to change nothing the settle key can see: that key is
    /// `(orbit_id, gpu_iter, view_gen, resolution, settings_hash)`, the center and span appear in
    /// NONE of them, and `view_gen` — the one field that stands for them — only bumps while
    /// `interacting`. The canvas drag sets that in `nav_and_draw`; the minimap bypassed it. So a
    /// COMPLETED tile grid stayed "valid" across the pan and kept holding tiles drawn for the old
    /// center — rectangular blocks of stale image in a settled frame (field report 2026-08-30,
    /// reproduced by the `minimap-pan-redraws` check at meanΔ 19.6).
    ///
    /// It is also what the gesture deserves on its own terms: coarse while the drag is live, full
    /// quality when it stops, exactly as dragging the canvas behaves.
    ///
    /// A function rather than three lines inline so the harness drives the SAME path the mouse
    /// does — a check that re-implements the gesture cannot notice the gesture losing a step.
    pub(crate) fn minimap_pan(&mut self, dx: f64, dy: f64, now: f64) {
        self.viewport.pan_complex(dx, dy);
        self.pointer.zoom_vel = 0.0;
        self.pointer.settle_t[0] = now;
    }

    /// Zoom the main view from the overview map. Marks the view interacting for the same reason
    /// [`minimap_pan`](Self::minimap_pan) does.
    pub(crate) fn minimap_zoom(&mut self, factor: f64, now: f64) {
        self.viewport.zoom_by(factor);
        self.pointer.zoom_vel = 0.0;
        self.pointer.settle_t[0] = now;
    }

    pub(crate) fn draw_minimap(&mut self, ctx: &egui::Context) {
        // (A Life universe has no fixed overview to place itself on.)
        if !self.dialogs.minimap || (self.julia_mode && !self.dual) || !self.fractal.is_escape_time() {
            return;
        }
        let Some(tex) = self.minimap_tex.clone() else { return };
        let disp_w = 196.0_f32;
        let disp_h = disp_w * MINIMAP_TH as f32 / MINIMAP_TW as f32;
        let mut jump: Option<(f64, f64)> = None;
        let mut pan: Option<(f64, f64)> = None;
        let mut zoom: Option<f64> = None;
        let mut grabbed = false;
        // ⚠**Clear whatever the bottom panels actually occupy this frame, not a fixed 34 px.**
        // The status bar is a `horizontal_wrapped`, so at a narrow window it wraps to two lines and
        // grows past the constant this used to assume — and the minimap then sat on top of the
        // readouts (user-reported, 2026-09-07). `screen_rect` minus `available_rect` IS the height
        // of the panels already added, whatever they are, so this cannot drift as the bar changes.
        // ⚠Depends on the status bar being added BEFORE the central panel draws this, which is the
        // order `update()` uses; were that ever reversed the gap would read 0 and the overlap would
        // come back.
        let bottom_gap = (ctx.screen_rect().bottom() - ctx.available_rect().bottom()).max(0.0) + 8.0;
        egui::Area::new(egui::Id::new("fractadyne.minimap"))
            .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(10.0, -bottom_gap))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .stroke(egui::Stroke::new(1.0_f32, BRAND_ACCENT))
                    .show(ui, |ui| {
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(disp_w, disp_h),
                            egui::Sense::click_and_drag(),
                        );
                        let p = ui.painter_at(rect);
                        p.image(
                            tex.id(),
                            rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                        // "You are here": project the current center onto the thumbnail.
                        // Clamp to the thumbnail so the marker is ALWAYS visible (at the edge
                        // if the view sits outside the minimap's fixed region), and draw it
                        // with a dark halo so it reads on any background.
                        let (cx, cy) = self.viewport.center_f64();
                        let nx = ((cx - MINIMAP_CX) / (2.0 * MINIMAP_HX) + 0.5).clamp(0.0, 1.0) as f32;
                        let ny = (0.5 - (cy - MINIMAP_CY) / (2.0 * MINIMAP_HY)).clamp(0.0, 1.0) as f32;
                        let mk = rect.min + egui::vec2(nx * rect.width(), ny * rect.height());
                        let (sx, _sy) = self.viewport.complex_span();
                        let rw = (sx / (2.0 * MINIMAP_HX)) as f32 * rect.width();
                        let amber = BRAND_ACCENT;
                        let halo = egui::Color32::from_black_alpha(190);
                        if rw >= 6.0 && self.viewport.rotation != 0.0 {
                            // Shallow and turned: the view's frame is a turned quad on the
                            // north-up map, its corners through the view's own mapping.
                            let vp = &self.viewport;
                            let upp = vp.units_per_pixel.to_f64();
                            let kx = (upp / (2.0 * MINIMAP_HX)) as f32 * rect.width();
                            let ky = (upp / (2.0 * MINIMAP_HY)) as f32 * rect.height();
                            let (hw, hh) = (vp.width_px * 0.5, vp.height_px * 0.5);
                            let quad: Vec<egui::Pos2> = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)]
                                .iter()
                                .map(|&(dx, dy)| {
                                    let (ux, uy) = vp.screen_to_plane(dx, dy);
                                    mk + egui::vec2(ux as f32 * kx, -(uy as f32) * ky)
                                })
                                .collect();
                            p.add(egui::Shape::closed_line(quad.clone(), egui::Stroke::new(3.0_f32, halo)));
                            p.add(egui::Shape::closed_line(quad, egui::Stroke::new(1.5_f32, amber)));
                        } else if rw >= 6.0 {
                            // Shallow: draw the actual view rectangle (auto-clipped to the map).
                            let rh = rw * rect.height() / rect.width();
                            let vr = egui::Rect::from_center_size(mk, egui::vec2(rw, rh));
                            p.rect_stroke(vr, 0.0, egui::Stroke::new(3.0_f32, halo), egui::StrokeKind::Middle);
                            p.rect_stroke(vr, 0.0, egui::Stroke::new(1.5_f32, amber), egui::StrokeKind::Middle);
                        } else {
                            // Deep: a bright crosshair + center dot (the view is sub-pixel here).
                            let c = 8.0;
                            let cross = |w: f32, col: egui::Color32, p: &egui::Painter| {
                                p.line_segment([mk - egui::vec2(c, 0.0), mk + egui::vec2(c, 0.0)], egui::Stroke::new(w, col));
                                p.line_segment([mk - egui::vec2(0.0, c), mk + egui::vec2(0.0, c)], egui::Stroke::new(w, col));
                            };
                            cross(3.5, halo, &p);
                            p.circle_stroke(mk, 5.0, egui::Stroke::new(3.5_f32, halo));
                            cross(1.5, amber, &p);
                            p.circle_stroke(mk, 5.0, egui::Stroke::new(1.5_f32, amber));
                            p.circle_filled(mk, 2.0, amber);
                        }
                        // Zoom-depth label.
                        p.text(
                            rect.left_bottom() + egui::vec2(4.0, -3.0),
                            egui::Align2::LEFT_BOTTOM,
                            format!("{}×", fmt_zoom_log2(self.viewport.log2_magnification())),
                            egui::FontId::monospace(11.0),
                            BRAND_TEXT,
                        );
                        if resp.clicked() {
                            if let Some(pos) = resp.interact_pointer_pos() {
                                let fx = ((pos.x - rect.min.x) / rect.width()) as f64;
                                let fy = ((pos.y - rect.min.y) / rect.height()) as f64;
                                let tx = MINIMAP_CX + (fx - 0.5) * 2.0 * MINIMAP_HX;
                                let ty = MINIMAP_CY - (fy - 0.5) * 2.0 * MINIMAP_HY;
                                jump = Some((tx, ty));
                            }
                        }
                        // Pan by the drag DELTA rather than by centering on the pointer:
                        // the marker then tracks the hand from wherever it was grabbed,
                        // instead of snapping its center under the cursor on the first
                        // pixel of movement.
                        grabbed = resp.drag_started();
                        if resp.dragged() {
                            let d = resp.drag_delta();
                            if d != egui::Vec2::ZERO {
                                pan = Some(Self::minimap_drag_to_complex(d, rect.size()));
                            }
                        }
                        // Wheel = depth, about the view CENTER. Zooming toward the cursor
                        // (as the main view does) would fold a move into the zoom, and at
                        // depth one map pixel is an enormous distance - far too coarse to
                        // aim with. Center-fixed keeps the gesture meaning exactly
                        // "deeper / shallower from here". Same response curve as the main
                        // view so the wheel feels the same in both places.
                        if resp.hovered() {
                            let sy = ui.input(|i| i.smooth_scroll_delta.y) as f64;
                            if sy != 0.0 {
                                zoom = Some(wheel_zoom_factor(self.wheel_points(sy)));
                            }
                        }
                        // HIDE the pointer for the duration of the drag rather than showing a
                        // grabbing hand. The map is ~196 px wide and the view box inside it can
                        // be a few pixels across, so a cursor covers the very thing being
                        // dragged - and an accessibility cursor set to a large size covers it
                        // completely (user report, 2026-08-29). Nothing is lost: the box
                        // tracking the hand IS the feedback a cursor would give, and it
                        // reappears the moment the button is released.
                        //
                        // Set on the CONTEXT, not via `on_hover_cursor`: a drag that wanders
                        // off the small map still owns the gesture, but the widget is no longer
                        // hovered, and the cursor would blink back mid-drag.
                        let resp = if resp.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                            resp
                        } else {
                            resp.on_hover_cursor(egui::CursorIcon::Grab)
                        };
                        resp.on_hover_text(tr!(canvas_minimap_hover));
                    });
            });
        if grabbed {
            // Once per gesture, so a drag is a single undo step rather than one per frame.
            self.record_nav();
        }
        // ⭐⭐**A MINIMAP GESTURE IS AN INTERACTION, AND MUST SAY SO.** Moving the view from here
        // used to change nothing the settle key can see: the key is
        // `(orbit_id, gpu_iter, view_gen, resolution, settings_hash)`, the center and span appear
        // in NONE of them, and `view_gen` — the one field that stands for them — only bumps while
        // `interacting`. The canvas drag sets that in `nav_and_draw`; the minimap bypassed it. So
        // a COMPLETED tile grid stayed "valid" across the pan and kept holding tiles drawn for
        // the old center: rectangular blocks of stale image in a settled frame (field report
        // 2026-08-30, reproduced by `minimap-pan-redraws` at meanΔ 19.6).
        //
        // Marking it interacting is also what the gesture deserves on its own terms — it renders
        // coarse while the drag is live and settles to full quality when it stops, exactly as
        // dragging the canvas does.
        let now = ctx.input(|i| i.time);
        if let Some((dx, dy)) = pan {
            self.minimap_pan(dx, dy, now);
        }
        if let Some(f) = zoom {
            self.minimap_zoom(f, now);
        }
        if let Some((tx, ty)) = jump {
            self.viewport.set_center_mag(
                fractadyne_core::BigFloat::from_f64(tx, 64),
                fractadyne_core::BigFloat::from_f64(ty, 64),
                1.0,
            );
            self.pointer.zoom_vel = 0.0;
            self.invalidate_refs();
            self.record_nav();
        }
    }

    /// The Shift+drag zoom box, one frame of it, for the pane `is_julia` names: follows the pointer,
    /// draws the box above the fractal paint, and when the drag ends clears the box and returns the
    /// zoom it asks for (the box's center in pixels and its width as a factor, < 1 zooming in), or
    /// `None` for a tiny box (an accidental Shift-click). The first value is whether a box is live
    /// for this pane after this frame. The single view and the dual view each wrote this out
    /// (hygiene stage 4b, UI-12).
    pub(crate) fn zoom_box_step(
        &mut self,
        ctx: &egui::Context,
        resp: &egui::Response,
        rect: egui::Rect,
        ppp: f64,
        is_julia: bool,
    ) -> (bool, Option<(f64, f64, f64)>) {
        let Some(zb) = self.pointer.zoom_box.as_mut().filter(|z| z.is_julia == is_julia) else {
            return (false, None);
        };
        if let Some(cur) = resp.interact_pointer_pos() {
            zb.end = cur;
        }
        let boxr = aspect_zoom_box(zb.start, zb.end, rect);
        // Foreground layer so the box draws above the fractal paint callback.
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("fract_zoom_box")));
        painter.rect_filled(boxr, egui::CornerRadius::ZERO, egui::Color32::from_rgba_unmultiplied(0xE0, 0xA0, 0x30, 32));
        painter.rect_stroke(boxr, egui::CornerRadius::ZERO, egui::Stroke::new(1.5_f32, BRAND_ACCENT), egui::StrokeKind::Inside);
        if resp.drag_stopped() {
            // Ignore a tiny box (an accidental Shift-click).
            let zoom = (boxr.width() > 6.0 && boxr.height() > 6.0).then(|| {
                (
                    (boxr.center().x - rect.min.x) as f64 * ppp,
                    (boxr.center().y - rect.min.y) as f64 * ppp,
                    (boxr.width() / rect.width()) as f64,
                )
            });
            self.pointer.zoom_box = None;
            return (false, zoom);
        }
        (true, None)
    }

    /// Central fractal area: the render callback (or dual view), pan / zoom / click input, the
    /// orbit overlay, plus the watermark, guided-tour annotations, minimap, gradient editor,
    /// and help overlay drawn on top of it.
    pub(crate) fn draw_central(&mut self, ctx: &egui::Context) {
        // A custom formula entered without the dialog's off-thread compile (a saved session, a view
        // file, `--formula`) has no pipelines yet: build them here, timed, rather than in the paint
        // callback, so the next frame interval leaves the compile out (`Perf::ui_compile_ms`).
        if self.fractal == crate::FractalKind::Custom {
            if let (Some(rs), Some(c)) = (self.render_state.as_ref(), self.custom.as_ref()) {
                let t = std::time::Instant::now();
                if fractadyne_gpu::prepare_custom_now(rs, &c.shader) {
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    self.perf.ui_compile_ms += ms;
                    crate::diag::log_line(
                        "formula",
                        &format!("custom formula pipelines compiled on the UI thread in {ms:.0} ms (not priced as GPU work)"),
                    );
                }
            }
        }
        let central = egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                // The central area in PHYSICAL pixels — what a bookmark thumbnail crops out of
                // the window screenshot (`process_pending_thumb`). Assigned BEFORE the dual
                // split on purpose: this used to live only on the single-view path below, so a
                // session that had been dual since launch kept the [0,0,0,0] init and every
                // bookmark thumbnail captured as a 1×1 crop of the window's top-left chrome
                // pixel (field report 2026-09-01 — the e38/e4000/e4001 bookmarks, added in
                // dual view, against e27–e157 added in single view). In dual view the thumb is
                // the whole central area, both panes: exactly what the user bookmarked.
                {
                    let rect = ui.max_rect();
                    let ppp = ctx.pixels_per_point() as f64;
                    self.central_rect_px = [
                        (rect.min.x as f64 * ppp) as u32,
                        (rect.min.y as f64 * ppp) as u32,
                        (rect.width() as f64 * ppp) as u32,
                        (rect.height() as f64 * ppp) as u32,
                    ];
                }
                // The wheel's acceleration, once a frame for every view the wheel zooms.
                let over = ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| ui.max_rect().contains(p));
                self.wheel_tick(ctx, over);
                if self.dual {
                    self.draw_dual(ui, ctx);
                    return;
                }
                let rect = ui.max_rect();
                let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
                let ppp = ctx.pixels_per_point() as f64;

                // 1 pixel = constant complex units; resizing reveals more/less plane. A size change
                // (window maximize / restore / edge-drag) marks the view interacting so resize frames
                // render at the coarse moving quality and settle to full AA once the size holds —
                // otherwise every resize step re-renders at full 8× AA and the resize stutters.
                let (nw, nh) = (rect.width() as f64 * ppp, rect.height() as f64 * ppp);
                if (nw - self.viewport.width_px).abs() > 0.5 || (nh - self.viewport.height_px).abs() > 0.5 {
                    self.pointer.settle_t[0] = ctx.input(|i| i.time);
                    // Diagnostic (tile trace): a panel-size change on an untouched window means
                    // some bar/panel reflowed — the phantom-interaction driver of settle-grid churn.
                    if crate::diag::trace_on("tile") {
                        crate::diag::trace(
                            "tile",
                            format!(
                                "panel resize: {:.0}x{:.0} -> {nw:.0}x{nh:.0} (status_bar_h={:.1})",
                                self.viewport.width_px, self.viewport.height_px,
                                self.perf.status_bar_h
                            ),
                        );
                    }
                    // FRACTADYNE_PERF=1: one record per RESIZE frame — the raw interval since the
                    // previous frame is the present cadence the OS resize stream sees. If these sit
                    // at ~vsync, the live-resize "stretch" is the endemic compositor scale of the
                    // one-frame-old present; if they're long, the app is starving presents.
                    if crate::diag::perf_on() {
                        crate::diag::perf_jsonl(&format!(
                            "\"kind\":\"resize\",\"dt_ms\":{:.2},\"w\":{nw:.0},\"h\":{nh:.0}",
                            self.perf.last_dt_ms
                        ));
                    }
                }
                self.viewport.set_size(nw, nh);
                if self.fractal == FractalKind::LSystem {
                    self.lsystem_keep_framed();
                }
                // Life's Draw / Erase tool owns the left button: a drag paints cells, not the view.
                let life_draw = self.life_draws();

                // Zoom box (Shift+drag): rubber-band a rectangle, then zoom so it fills the
                // view. Deep-zoom-correct (recenter + scale via the bignum viewport methods).
                let shift = ctx.input(|i| i.modifiers.shift);
                if response.drag_started() && shift {
                    if let Some(p) = response.interact_pointer_pos() {
                        self.pointer.zoom_box = Some(ZoomBox { start: p, end: p, is_julia: false });
                    }
                }
                let (zoom_boxing, zoom) = self.zoom_box_step(ctx, &response, rect, ppp, false);
                if let Some((bcx, bcy, factor)) = zoom {
                    let (w, h) = (self.viewport.width_px, self.viewport.height_px);
                    self.viewport.pan_pixels(w * 0.5 - bcx, h * 0.5 - bcy);
                    self.viewport.zoom_at(w * 0.5, h * 0.5, factor);
                    self.pointer.settle_t[0] = ctx.input(|i| i.time);
                }

                // Track the complex coordinate under the cursor (for the status bar).
                self.pointer.pointer_complex = response.hover_pos().map(|p| {
                    let l = p - rect.min;
                    self.viewport
                        .complex_at_pixel_f64(l.x as f64 * ppp, l.y as f64 * ppp)
                });

                // A press on a mass's marker drags the mass, not the view (design/masses.md §4 point 2),
                // and one on a mirror or lens drags it (design/optics.md step 6).
                let mass_drag = !zoom_boxing
                    && !life_draw
                    && (self.mass_marker_drag(&response, rect, ppp, ctx, false)
                        || self.element_marker_drag(&response, rect, ppp, ctx, false));
                // A click on one (no drag) selects it, its rows open in the panel (stage B8); the
                // click-to-zoom tool steps aside for it.
                let marker_click = !zoom_boxing
                    && !life_draw
                    && self.pick_marker_click(&response, rect, ppp, ctx, false);

                // Pan with left-drag (unless dragging a zoom box, a mass, or drawing Life cells); with
                // Ctrl, turn the view instead (design/view-rotation.md R4), the picture following the pointer.
                let turning = ctx.input(|i| i.modifiers.command) && self.fractal.is_escape_time();
                if !zoom_boxing
                    && !life_draw
                    && !mass_drag
                    && response.dragged_by(egui::PointerButton::Primary)
                {
                    let d = response.drag_delta();
                    if turning {
                        if let Some(t) = response.interact_pointer_pos().and_then(|p| drag_turn_degrees(rect.center(), p, d)) {
                            self.viewport.rotation = fractadyne_core::wrap_rotation(self.viewport.rotation + t);
                        }
                    } else {
                        self.viewport.pan_pixels(d.x as f64 * ppp, d.y as f64 * ppp);
                    }
                }
                if life_draw && !zoom_boxing && !shift {
                    // The stroke starts on the PRESS (not when egui decides a drag began, a few
                    // pixels later), so the first cell is the one under the press.
                    let primary = egui::PointerButton::Primary;
                    let (held, pressed, released, frame) = ctx.input(|i| {
                        (
                            i.pointer.button_down(primary),
                            i.pointer.button_pressed(primary),
                            i.pointer.button_released(primary),
                            i.time,
                        )
                    });
                    // Pressed ON the view and still held: a stroke, starting on the press frame. A
                    // click (released without dragging) continues the stroke its press began, or
                    // is a stroke of one cell when the press and release share a frame.
                    let click = response.clicked_by(primary);
                    if (held && response.is_pointer_button_down_on()) || click {
                        if let Some(p) = response.interact_pointer_pos() {
                            let l = p - rect.min;
                            self.life_stroke(l.x as f64 * ppp, l.y as f64 * ppp, pressed, click, frame);
                        }
                    }
                    if released {
                        self.life_stroke_end();
                    }
                    if response.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                }

                // Cursor-centered wheel zoom (scroll up = zoom in).
                //
                // Read as ZERO unless the pointer is over this view. The wheel is a GLOBAL
                // input: scrolling the control panel, a dialog or the minimap delivers the
                // same delta here. The zoom below was already gated on hover, but `active`
                // further down was not - so scrolling the control panel reset the settle
                // timer, tore down the refinement grid and dropped the view back to its
                // coarse moving preview, re-rendering a view nobody had touched (user
                // report, 2026-08-29). The dual path has always guarded this with
                // `&& hovering`; this was the single-view outlier. Zeroing the READING
                // rather than adding a second guard keeps the zoom and the activity flag
                // reading one value, so they cannot disagree again.
                let scroll_y = if response.hover_pos().is_some() {
                    ctx.input(|i| i.smooth_scroll_delta.y) as f64
                } else {
                    0.0
                };
                // Snap zoom (`zoom_snap`): look for a feature near the cursor (off the UI thread),
                // so a zoom in below can be pulled toward it. Where the cursor last was when it is
                // off the canvas, as the Space zoom does.
                // A harness's glide is about the center (as its zoom below is), whatever a real
                // pointer resting over its window does.
                let snap_pos = if self.harness_holds_space() { Some(rect.center()) } else { response.hover_pos().or(self.pointer.last_cursor) };
                let snap_cursor = snap_pos.map(|p| {
                    let l = p - rect.min;
                    [l.x as f64 * ppp, l.y as f64 * ppp]
                });
                self.snap_update(snap_cursor);
                if scroll_y != 0.0 {
                    if let Some(pos) = response.hover_pos() {
                        let local = pos - rect.min;
                        let factor = wheel_zoom_factor(self.wheel_points(scroll_y));
                        let [ax, ay] = self.snap_zoom_anchor([local.x as f64 * ppp, local.y as f64 * ppp], factor);
                        self.viewport.zoom_at(ax, ay, factor);
                    }
                }

                // Continuous zoom: hold Space (in) / Shift+Space (out), toward the
                // cursor. Exponential rate, eased in/out, frame-rate independent.
                if let Some(pos) = response.hover_pos() {
                    self.pointer.last_cursor = Some(pos);
                }
                let (space, shift) =
                    ctx.input(|i| (i.key_down(egui::Key::Space), i.modifiers.shift));
                // Yield while a widget owns the keyboard (typing spaces into a dialog's text
                // field must not zoom the view underneath) — same gate as the discrete hotkeys.
                // `--zoomtest` holds a virtual key here, so its glide is this exact code path.
                let space = (space && !ctx.wants_keyboard_input()) || self.harness_holds_space();
                let rate = ZOOM_RATE * self.render_cfg.zoom_rate as f64;
                let target_vel = if space {
                    if shift { -rate } else { rate }
                } else {
                    0.0
                };
                let dt = (ctx.input(|i| i.stable_dt) as f64).clamp(0.0, 0.1);
                let ease = 1.0 - (-dt / EASE_TAU).exp();
                self.pointer.zoom_vel += (target_vel - self.pointer.zoom_vel) * ease;
                if target_vel != 0.0 || self.pointer.zoom_vel.abs() > 1e-3 {
                    self.schedule_repaint(ctx); // animate while held and during glide-out
                }
                if self.pointer.zoom_vel.abs() > 1e-3 {
                    // A harness's virtual Space glides about the CENTER, whatever the real cursor
                    // does: a pointer resting over a `--zoomtest` window steered its glide into
                    // empty space, a solid-color run measured as if it were the scene (2026-10-15).
                    let anchor = if self.harness_holds_space() {
                        rect.center()
                    } else {
                        self.pointer.last_cursor.unwrap_or_else(|| rect.center())
                    };
                    let local = anchor - rect.min;
                    let factor = (-self.paced_zoom_vel() * dt).exp(); // vel>0 → factor<1 → zoom in
                    let [ax, ay] = self.snap_zoom_anchor([local.x as f64 * ppp, local.y as f64 * ppp], factor);
                    self.viewport.zoom_at(ax, ay, factor);
                }

                // Box-zoom with right-drag: record the start, apply on release.
                if response.drag_started_by(egui::PointerButton::Secondary) {
                    self.pointer.box_start = response.interact_pointer_pos();
                }
                if response.drag_stopped_by(egui::PointerButton::Secondary) {
                    let end = response
                        .interact_pointer_pos()
                        .or_else(|| ctx.input(|i| i.pointer.latest_pos()));
                    if let (Some(start), Some(end)) = (self.pointer.box_start, end) {
                        let s = start - rect.min;
                        let e = end - rect.min;
                        if (e.x - s.x).abs() > 6.0 && (e.y - s.y).abs() > 6.0 {
                            self.viewport.zoom_to_rect(
                                s.x as f64 * ppp,
                                s.y as f64 * ppp,
                                e.x as f64 * ppp,
                                e.y as f64 * ppp,
                            );
                        }
                    }
                    self.pointer.box_start = None;
                }

                // Click-to-zoom tool (toggle, single view): a plain left-click dives in by the
                // configured factor recentered on the point; right-click backs out by the same
                // factor. `clicked()` / `secondary_clicked()` only fire when the press-release
                // wasn't a drag, so this coexists with left-drag pan and Shift/right-drag box-zoom
                // (both drags). Shift is reserved for box-zoom, so a Shift+click never dives. The
                // magnifier cursor advertises the armed tool while hovering.
                if self.click_zoom && !shift && !life_draw {
                    if response.hovered() && !response.dragged() {
                        ctx.set_cursor_icon(egui::CursorIcon::ZoomIn);
                    }
                    if (response.clicked() || response.secondary_clicked())
                        && !zoom_boxing
                        && !marker_click
                    {
                        if let Some(p) = response.interact_pointer_pos() {
                            let l = p - rect.min;
                            // The jump and, if asked, the snap to the nearest nucleus.
                            self.click_zoom_and_snap(
                                ctx,
                                l.x as f64 * ppp,
                                l.y as f64 * ppp,
                                response.secondary_clicked(),
                            );
                        }
                    }
                }

                // Render the fractal at the current viewport with the chosen palette.
                self.view_guard(ctx, "navigation (wheel, Space glide, drag, click or box zoom, minimap)", false);
                let span_fe = self.viewport.complex_span_fe();
                // Live pixel-iteration budget: the full depth-appropriate appetite. Freeze safety
                // comes from bounding the REFERENCE length (`LIVE_REF_CAP` via `build_params`), not
                // the pixel count — pixels rebase past the short reference, and `zoom_iter_cap` +
                // the per-frame work budget bound the count/cost. (The old flat 100k cap here left a
                // deep boundary's border unresolved — a smooth blob where the export shows detail.)
                let eff_iter = if self.render_cfg.auto_iter {
                    self.viewport.recommended_max_iter(self.render_cfg.max_iter)
                } else {
                    self.render_cfg.max_iter
                };
                // Quality-on-settle: skip AA while interacting (and for a short
                // settle window after), then render full AA once the view is still.
                let now = ctx.input(|i| i.time);
                // Drawing a zoom box (Shift+left-drag → `zoom_boxing`, or right-drag →
                // `box_start`) drags the pointer but does NOT move the view, so it must not
                // count as "active" — otherwise the render drops to the coarse moving preview
                // while you're framing the box. The zoom is applied on release.
                let active = self.pointer.zoom_vel.abs() > 1e-3
                    || (response.dragged() && !zoom_boxing && self.pointer.box_start.is_none() && !life_draw)
                    || scroll_y != 0.0
                    || space;
                if active {
                    self.pointer.settle_t[0] = now;
                    // Diagnostic (tile trace): WHICH term claims activity — a phantom "interaction"
                    // on an untouched view bumps the view generation and tears down settle grids.
                    if crate::diag::trace_on("tile") {
                        crate::diag::trace(
                            "tile",
                            format!(
                                "active: zoom_vel={:.3e} dragged={} scroll_y={} space={}",
                                self.pointer.zoom_vel,
                                response.dragged() && !zoom_boxing && self.pointer.box_start.is_none(),
                                scroll_y,
                                space
                            ),
                        );
                    }
                }
                let interacting = still_moving(ctx, self.pointer.settle_t[0], now);
                // Progressive settle AA (see `nav_and_draw`): refine 1×→2×→4×→… over settled frames.
                let aa_target = if interacting || self.tour_playing() || self.trap_phase_animating() {
                    // (A turning trap phase likewise: each step waits for its picture to finish,
                    // `trap_phase_step`, and 4x4 samples a pixel made that 16 times as long.)
                    // A scripted tour holds for a few seconds and then moves again, so the settle
                    // ramp — which exists to sharpen a view an idle USER has stopped on — buys
                    // almost nothing here and costs quadratically: ss=8 is 64 samples per pixel.
                    // Settling during a hold is for the ITERATION BUDGET and the reference build,
                    // not for supersampling. Measured: a 12,000-iteration hold that reached ss=8
                    // submitted 1.246e12 nominal steps in one dispatch and lost the device (crash
                    // 2026-08-07 17:13 UTC, manifest `ss=8 iter=12000 steps=1.246e12`).
                    self.pointer.settle_frame[0] = 0;
                    1
                } else {
                    let ss = aa_ramp(self.pointer.settle_frame[0], self.render_cfg.aa);
                    // Hold the ramp while a tiled settle is mid-grid: advancing ss changes the
                    // iterate key, which would restart the grid every few frames and the view
                    // would never finish sharpening. Resumes the frame after the grid completes.
                    if ss < self.render_cfg.aa && !self.perf.tile_pending[0] {
                        self.pointer.settle_frame[0] += 1;
                        self.schedule_repaint(ctx);
                    }
                    ss
                };

                let center_bf = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
                let center = self.viewport.center_f64();
                let mag = self.viewport.magnification();
                let log2mag = self.viewport.log2_magnification();
                let resolution = [
                    (rect.width() as f64 * ppp) as u32,
                    (rect.height() as f64 * ppp) as u32,
                ];
                // Pan reprojection: while dragging, translate the last detailed frame instead
                // of re-rendering coarse (see `nav_and_draw` for the full rationale).
                let panning = !zoom_boxing
                    && self.pointer.box_start.is_none()
                    && !life_draw
                    && !turning
                    && !mass_drag;
                if response.drag_started_by(egui::PointerButton::Primary) && panning {
                    self.pointer.pan_px = egui::Vec2::ZERO;
                    self.pointer.pan_view = Some(0);
                }
                if self.pointer.pan_view == Some(0)
                    && panning
                    && response.dragged_by(egui::PointerButton::Primary)
                {
                    let d = response.drag_delta();
                    self.pointer.pan_px += egui::vec2(d.x * ppp as f32, d.y * ppp as f32);
                }
                let reproject = if self.pointer.pan_view == Some(0) && interacting {
                    self.schedule_repaint(ctx);
                    Some([
                        self.pointer.pan_px.x / resolution[0].max(1) as f32,
                        self.pointer.pan_px.y / resolution[1].max(1) as f32,
                    ])
                } else {
                    if self.pointer.pan_view == Some(0) {
                        self.pointer.pan_view = None;
                    }
                    None
                };
                if self.fractal == crate::FractalKind::Life {
                    // Life draws a frame whenever the universe or the view changes — no settle
                    // grid, accumulation or reprojection: a running universe never converges.
                    // Held by Pause all (stage B10), only a run still owed to the screen asks.
                    let held = self.animation_held(crate::animating::Animation::Life);
                    if self.life.running() && !(held && self.life.target <= self.life.generation()) {
                        self.schedule_repaint(ctx);
                    }
                    let _ = (center_bf, center, span_fe, mag, eff_iter, aa_target, reproject);
                    self.perf.shader_wait[0].forget();
                    let params = self.build_life_params(now, resolution, 1);
                    add_mandelbrot(ui.painter(), rect, params);
                    // Cell borders and the cell under a drawing cursor, over the cells.
                    self.life_overlay(ui.painter(), rect, ppp as f32, response.hover_pos());
                } else if self.fractal == crate::FractalKind::LSystem {
                    // An L-system draws the last walk placed under the view, and repaints until the
                    // walk the view needs has landed.
                    let _ = (center_bf, center, span_fe, mag, eff_iter, aa_target, reproject);
                    self.perf.shader_wait[0].forget();
                    let params = self.build_lsystem_params(resolution, 1);
                    if self.lsystem.busy() {
                        self.schedule_repaint(ctx);
                    }
                    add_mandelbrot(ui.painter(), rect, params);
                } else {
                    // Progressive on-settle supersampling (deep-zoom despeckle) — the single-view
                    // counterpart of the call in `nav_and_draw`. ⚠Until 2026-09-15 only the
                    // dual-view path drove it, so the feature never ran in the ordinary single view
                    // it was built for. `busy` = a settle grid / chunk progression / reference
                    // build in flight.
                    let accum_busy = self.perf.tile_pending[0]
                        || self.perf.chunk_pending[0]
                        || self.view_building(0);
                    self.track_view_jump(0, ctx);
                    self.drive_accumulation(ctx, 0, interacting, accum_busy, log2mag);
                    let params = self.live_params(
                        ctx,
                        center_bf,
                        center,
                        span_fe,
                        mag,
                        log2mag,
                        self.fractal,
                        self.julia_mode,
                        eff_iter,
                        interacting,
                        aa_target,
                        resolution,
                        0,
                        reproject,
                    );
                    // A settle grid (or a chunked iteration progression) in progress needs the
                    // next frame promptly — one tile / one iteration range per frame.
                    if self.perf.tile_pending[0] || self.perf.chunk_pending[0] || self.palette_moving(0) {
                        self.schedule_repaint(ctx);
                    }
                    match params {
                        Some(params) => {
                            // What a `--uitest` value picture's exports are made on.
                            self.uitest_note_drawn(&params);
                            add_mandelbrot(ui.painter(), rect, params);
                        }
                        None => render::shader_wait::draw_no_picture(ui.painter(), rect),
                    }
                }

                // Orbit overlay for the point under the cursor — or, during a tour, a scripted point.
                if self.anim.show_orbits {
                    // ⭐Scripted point first while a tour plays — see the dual-view note above:
                    // a resting mouse used to hijack the overlay for the whole presentation.
                    let hover = if self.tour_playing() { None } else { response.hover_pos() };
                    let cpx = hover
                        .map(|hp| {
                            let l = hp - rect.min;
                            (l.x as f64 * ppp, l.y as f64 * ppp)
                        })
                        .or_else(|| {
                            self.anim.tour_orbit.map(|(ox, oy)| {
                                let p = self.viewport.precision;
                                self.viewport.complex_to_pixel(
                                    &fractadyne_core::BigFloat::from_f64(ox, p),
                                    &fractadyne_core::BigFloat::from_f64(oy, p),
                                )
                            })
                        });
                    let painter = ui.painter_at(rect);
                    if hover.is_none() && self.tour_orbits_drawn(&painter, rect, ppp) {
                        // Drawn as the tour asks.
                    } else if let Some(cpx) = cpx {
                        self.draw_orbit(&painter, rect, &self.viewport, cpx, self.julia_mode, ppp);
                    }
                }

                // The mirrors and lenses, then the masses' markers, over the picture (design/masses.md §4
                // point 2, design/optics.md step 6).
                self.draw_element_markers(
                    &ui.painter_at(rect),
                    rect,
                    ppp,
                    response.hover_pos(),
                    false,
                );
                self.draw_mass_markers(
                    &ui.painter_at(rect),
                    rect,
                    ppp,
                    response.hover_pos(),
                    false,
                );

                // Draw the in-progress box-zoom selection on top of the fractal.
                if let Some(start) = self.pointer.box_start {
                    if response.dragged_by(egui::PointerButton::Secondary) {
                        if let Some(cur) = response.interact_pointer_pos() {
                            let sel = egui::Rect::from_two_pos(start, cur);
                            let painter = ui.painter();
                            painter.rect_filled(
                                sel,
                                egui::CornerRadius::ZERO,
                                egui::Color32::from_rgba_unmultiplied(0xE0, 0xA0, 0x30, 28),
                            );
                            painter.rect_stroke(
                                sel,
                                egui::CornerRadius::ZERO,
                                egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(0xE0, 0xA0, 0x30)),
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                }

                // "Working" spinner while this view's reference orbit builds off-thread (async
                // cold-start / deep refresh) — the frame is a held placeholder until it lands.
                let sp = ui.painter_at(rect);
                self.draw_recompute_spinner(ctx, &sp, rect, 0, now);
            });

        // ---- precision reticle (Shift with click-to-zoom armed) ----
        self.draw_reticle(ctx);

        // The central region's rect, for whatever asks where it was drawn (the layout checks, and the
        // harness's pointer events, which land relative to it): shown watermark or not. It was
        // recorded only with the watermark, so a harness pointer aimed at the view went nowhere.
        self.perf.layout.central = Some(central.response.rect);
        // ---- brand watermark (lower-right of the fractal area) ----
        if self.watermark {
            self.draw_watermark(ctx, central.response.rect);
        }

        // ---- elapsed-time overlay (diagnostic; View ▸ Show timestamp) ----
        if self.render_cfg.show_timestamp {
            crate::ui::timestamp_overlay::draw(
                ctx,
                central.response.rect,
                crate::diag::elapsed_s(),
                self.perf.frame_idx,
            );
        }

        // ---- auto-zoom target (View ▸ Show auto-zoom target): where the dive is heading ----
        if self.render_cfg.show_zoom_target && self.autopilot.active && !self.dual {
            crate::ui::autopilot_overlay::draw(
                ctx,
                central.response.rect,
                self.autopilot.aim,
                self.autopilot.goal,
            );
        }

        // ---- the live-render front panel (View ▸ Live render panel, key B) ----
        self.draw_blinken(ctx, central.response.rect);

        // ---- guided-tour annotations (captions + coordinate-anchored callouts) ----
        if self.playback.is_some() {
            let caption_rects = self.draw_captions(ctx, central.response.rect);
            self.draw_callouts(ctx, central.response.rect, &caption_rects);
        }

        // ---- minimap overview ----
        self.draw_minimap(ctx);

        // ---- gradient editor ----
        self.palette_editor_window(ctx);

        // ---- keyboard / help overlay ----
        self.accelerated_window(ctx);
        self.help_window(ctx);
        self.draw_welcome_dialog(ctx);
        self.draw_settings_window(ctx);
        self.draw_language_window(ctx);
        self.draw_language_prompt(ctx);
        if let Some(n) = self.language.notice.take() {
            self.set_toast(n, ctx);
        }
        self.draw_crash_prompt(ctx);
        self.draw_second_device_prompt(ctx);
        self.draw_iteration_quarantine(ctx);
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ui/central/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../tests/unit/ui/central/decor_layer_tests.rs"]
mod decor_layer_tests;

#[cfg(test)]
#[path = "../../tests/unit/ui/central/wheel_tests.rs"]
mod wheel_tests;

#[cfg(test)]
#[path = "../../tests/unit/ui/central/turn_drag_tests.rs"]
mod turn_drag_tests;

#[cfg(test)]
#[path = "../../tests/unit/ui/central/still_moving_tests.rs"]
mod still_moving_tests;
