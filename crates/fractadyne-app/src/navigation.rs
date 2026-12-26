//! Navigation: layout geometry, show modes, click zoom, view turns, resets, go-to and random locations.

use super::*;

/// The `[` and `]` keys' turn, degrees (design/view-rotation.md R4), and with Shift.
pub(crate) const VIEW_TURN_STEP: f64 = 15.0;
pub(crate) const VIEW_TURN_FINE: f64 = 1.0;

/// A deep jump only warns from here down (~1e150): above it, a low explicit count is an
/// ordinary artistic choice (fast escapes dominate), not the flat-frame trap.
const DEEP_JUMP_WARN_FROM_OCTAVES: f64 = 500.0;
/// The resolving line in iterations per octave, from the measured anchors ("the solver now
/// reaches depths the renderer does not", 2026-08-30): the e500 hero resolves at 200,000
/// (120/octave) while ~1e2000 is solid BLACK at 200,000 (30/octave) and resolves at
/// 1,000,000 (150/octave). 100/octave sits between the anchors: everything measured black
/// is flagged, everything measured to resolve is not.
const DEEP_JUMP_ITER_PER_OCTAVE: f64 = 100.0;

/// The iteration shortfall a deep feature jump would land with: `Some((have, typical))` when
/// a FIXED (auto-iter OFF) count is below the resolving line for the target depth, `None`
/// when the view will resolve. With auto-iterations ON the budget follows the jump exactly
/// as it follows a hand zoom (`zoom_iter_cap` of the new depth × the adaptive boost), so
/// only an explicit count can be starved — and per the beta.53 rule it is honored
/// verbatim, so the app WARNS rather than silently raising it. `typical` is
/// [`zoom_iter_cap`] at the target — the count auto-iteration would run, a known-good
/// suggestion rather than the bare minimum.
pub(crate) fn deep_jump_iter_shortfall(
    target_l2: f64,
    max_iter: u32,
    auto_iter: bool,
) -> Option<(u32, u32)> {
    if auto_iter || !target_l2.is_finite() || target_l2 < DEEP_JUMP_WARN_FROM_OCTAVES {
        return None;
    }
    ((max_iter as f64) < target_l2 * DEEP_JUMP_ITER_PER_OCTAVE)
        .then(|| (max_iter, zoom_iter_cap(target_l2)))
}

#[cfg(test)]
#[path = "../tests/unit/navigation/deep_jump_warning.rs"]
mod deep_jump_warning;

/// The window's regions as laid out on the last frame. `None` = the region did not draw (the
/// control panel when hidden, or anything on a frame that never reached it).
///
/// ⚠FOUR, not the five the checklist names: the menu bar and the toolbar share ONE wrapped
/// `TopBottomPanel`, so on screen they are two rows a person can see and to the layout they are
/// one rect. The human row still says five; the machine can only vouch for four.
#[derive(Default, Clone, Copy)]
pub(crate) struct LayoutRects {
    /// The whole window, in the same point space as the regions — so "inside the window" is a
    /// comparison between two recorded rects rather than a conversion between points and pixels.
    pub(crate) window: Option<egui::Rect>,
    pub(crate) top_bar: Option<egui::Rect>,
    pub(crate) central: Option<egui::Rect>,
    pub(crate) right_panel: Option<egui::Rect>,
    pub(crate) status_bar: Option<egui::Rect>,
    /// The Coloring section's Cycle slider (its track and number), when it drew wholly inside the
    /// panel's visible area: `--uitest`'s `slider-*` steps click and double-click its track.
    pub(crate) cycle_slider: Option<egui::Rect>,
    /// The Quality section's Iterations row, when it drew wholly inside the panel's visible area:
    /// `--uitest`'s right-panel check expects it on screen without scrolling, the reason Quality
    /// sits above Coloring (design/command-palette.md §4.6).
    pub(crate) iterations_row: Option<egui::Rect>,
    /// The track of the first of a custom formula's sliders, likewise: `--uitest`'s
    /// `formula-slider*` steps drag it.
    pub(crate) formula_track: Option<egui::Rect>,
    /// The Controls panel's scroll area, which `--uitest`'s `formula-slider*` steps scroll down
    /// before they show their formula.
    pub(crate) panel_scroll: Option<egui::Id>,
    /// The Effects section's light dial, when it drew wholly inside the panel's visible area:
    /// `--uitest`'s `light-dial-*` steps press, drag and double-click on it.
    pub(crate) light_dial: Option<egui::Rect>,
    /// The Navigate section's rotation dial (design/view-rotation.md R4), likewise: `--uitest`'s
    /// `turned-dial*` steps press and double-click on it.
    pub(crate) view_dial: Option<egui::Rect>,
    /// The line under the Angle phase slider that says it is on (coloring plan D1), likewise, and the
    /// slider's track above it: `--uitest`'s `angle-note-click` step clicks the line, then expects it
    /// gone with the slider still on screen, and its `angle-phase-drag` step drags the track.
    pub(crate) phase_note: Option<egui::Rect>,
    pub(crate) angle_track: Option<egui::Rect>,
    /// The panel's "Normalize deep colors" and "Always fit range", likewise (the `normalize-boxes-*`
    /// steps click both).
    pub(crate) normalize_box: Option<egui::Rect>,
    pub(crate) fit_range_box: Option<egui::Rect>,
    /// The panel's Scale list, likewise, and whether it is open (the `tip-scale-*` and
    /// `scale-click-*` steps).
    pub(crate) scale_box: Option<egui::Rect>,
    pub(crate) scale_open: bool,
    /// The dual view's two panes, the set's then the Julia pane, as the last dual frame laid them
    /// out: `--uitest`'s `julia-linked*` steps read the color at each one's center.
    pub(crate) dual_panes: Option<[egui::Rect; 2]>,
    /// The Settings window as it last drew, and whether its rows all fit without scrolling:
    /// `--uitest`'s `settings-window` step expects it wholly on screen with every row in view.
    pub(crate) settings_window: Option<(egui::Rect, bool)>,
    /// Whether the top bar's last item, the language menu, drew on the bar's first row: `--uitest`'s
    /// `home` step expects one row at 1280 px (the language menu shrinks to its icon to fit).
    pub(crate) top_bar_one_row: Option<bool>,
    /// What the top bar's row held apart from its gaps, as the last frame tallied it: the next frame
    /// chooses its gaps from it (`ui::TopBarFit`).
    pub(crate) top_bar_fit: crate::ui::TopBarFit,
    /// The row as the last frame drew it, beside its tally, when it was one row (the
    /// `top-bar-tally` check).
    pub(crate) top_bar_measure: Option<crate::ui::TopBarMeasure>,
    /// The status bar's Animating item while it shows (stage B10): `--uitest`'s `animating-*` steps
    /// expect it while something is on.
    pub(crate) animating_item: Option<egui::Rect>,
    /// The Masses section's header rows (stage B8): each mass's and each mirror's or lens's name,
    /// where the last drawing of the section put it; and whose rows it showed. Cleared each time
    /// the panel draws the section's header.
    pub(crate) mass_heads: [Option<egui::Rect>; fractadyne_core::masses::MASSES_MAX],
    pub(crate) element_heads: [Option<egui::Rect>; fractadyne_core::optics::ELEMENTS_MAX],
    pub(crate) masses_rows: Option<crate::ui::mass_pick::Pick>,
    /// The menu bar's titles, File to Help, where the last frame drew them; and the menu whose items
    /// it drew (`--uitest`'s `menu-*` steps, stage A3).
    pub(crate) menu_titles: [Option<egui::Rect>; MENU_COUNT],
    pub(crate) menu_open: Option<usize>,
    /// The menu item `--uitest` aims at (`Harness::uitest_menu_target`), where it was last drawn.
    pub(crate) menu_item: Option<egui::Rect>,
}

/// The menu bar's menus: File, Fractal, View, Color, Tools, Navigate, Help.
pub(crate) const MENU_COUNT: usize = 7;

impl LayoutRects {
    /// Where the last frame drew a control of the panel, when wholly on screen.
    pub(crate) fn spot(&self, spot: crate::life_view::PanelSpot) -> Option<egui::Rect> {
        use crate::life_view::PanelSpot;
        use crate::ui::mass_pick::Pick;
        match spot {
            PanelSpot::PhaseNote => self.phase_note,
            PanelSpot::Normalize => self.normalize_box,
            PanelSpot::FitRange => self.fit_range_box,
            PanelSpot::Scale => self.scale_box,
            PanelSpot::Head(Pick::Mass(i)) => self.mass_heads.get(i).copied().flatten(),
            PanelSpot::Head(Pick::Element(i)) => self.element_heads.get(i).copied().flatten(),
            PanelSpot::MenuTitle(i) => self.menu_titles.get(i).copied().flatten(),
            PanelSpot::MenuItem => self.menu_item,
        }
    }
}

impl LayoutRects {
    /// `(name, rect)` for every region that drew this frame.
    pub(crate) fn present(&self) -> Vec<(&'static str, egui::Rect)> {
        [
            ("top bar", self.top_bar),
            ("central", self.central),
            ("control panel", self.right_panel),
            ("status bar", self.status_bar),
        ]
        .into_iter()
        .filter_map(|(n, r)| r.map(|r| (n, r)))
        .collect()
    }
}

/// The two panel WIDTHS, in pixels, for an offline dual render at `width`.
///
/// The right panel is DERIVED from the left rather than rounded independently: an odd frame width
/// rounded twice silently loses or gains a column against the size that was asked for, and the
/// stitched frame then does not match the requested export size.
pub(crate) fn dual_panel_widths(width: u32, split: f32) -> (u32, u32) {
    let split = split.clamp(DUAL_SPLIT_MIN, DUAL_SPLIT_MAX);
    let lw = ((width as f32 * split).round() as u32).clamp(1, width.saturating_sub(1).max(1));
    (lw, width.saturating_sub(lw).max(1))
}

/// Whether the welcome / quick-start modal opens on this launch.
///
/// Two rules, and the second is load-bearing: it is shown once on a fresh profile and never again
/// (dismissal persists as `welcome_seen`), and it is NEVER shown in front of a harness — a modal
/// there blocks the run, which is how `--livetest` once sat behind this dialog rendering frames
/// and never starting its tour.
pub(crate) fn welcome_should_open(welcome_seen: bool, launched_for_a_task: bool) -> bool {
    !welcome_seen && !launched_for_a_task
}

/// Which picture the selected formula is drawn as — the "Show" axis of the fractal picker.
///
/// A Julia set is not a different fractal; it is one POINT of the parameter plane, drawn as its
/// own picture. A new user has no way to know that, and the app's own best explanation of it —
/// the linked dual view — was buried as a checkbox called "Dual view". Modeling the three states
/// as one choice is what lets the picker say so.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ShowMode {
    /// The parameter plane: the Mandelbrot-type set for this formula.
    Set,
    /// The Julia set for the current `c`, filling the window.
    Julia,
    /// Both, linked: the parameter plane on the left, the Julia of the cursor's point on the right.
    Both,
}

/// Which picture a `(dual, julia_mode)` pair actually puts on screen.
///
/// `dual` wins: the dual path draws both panes regardless of `julia_mode`, so a stale `true`
/// underneath it must still READ as `Both` or the picker would show a state the renderer is not
/// in. (`set_show_mode` normalizes the flag away, but sessions written by older builds carry it.)
pub(crate) fn show_mode_of(dual: bool, julia_mode: bool) -> ShowMode {
    if dual {
        ShowMode::Both
    } else if julia_mode {
        ShowMode::Julia
    } else {
        ShowMode::Set
    }
}

/// The `(dual, julia_mode)` a mode means — the inverse of [`show_mode_of`] over the three legal
/// states. Kept as a pair of functions rather than open-coded at the call sites so the mapping
/// cannot be written one way in the picker and another way in a script or a session load.
pub(crate) fn show_mode_flags(m: ShowMode) -> (bool, bool) {
    match m {
        ShowMode::Set => (false, false),
        ShowMode::Julia => (false, true),
        ShowMode::Both => (true, false),
    }
}

/// Dual-view divider bounds: the fraction of the width the LEFT (Mandelbrot) panel may take.
/// Neither panel may collapse — a zero-width panel still costs a render and shows nothing. The
/// drag handle, the session restore, and the scripted `dual_split` keyframe field all clamp here,
/// so a script cannot reach a state the viewer cannot drag back out of.
pub(crate) const DUAL_SPLIT_MIN: f32 = 0.15;

pub(crate) const DUAL_SPLIT_MAX: f32 = 0.85;

pub(crate) const EASE_TAU: f64 = 0.15; // ease-in/out time constant (seconds)

/// The zoom factors the click-to-zoom tool offers (Settings ▸ Navigation). Named rather than
/// written inline at the one control that draws them, because checklist step 17 asks a tester to
/// try each one by name: the row, the buttons and the test that pins their arithmetic all have to
/// be talking about the same list.
pub(crate) const CLICK_ZOOM_FACTORS: [f32; 6] = [2.0, 4.0, 10.0, 25.0, 50.0, 100.0];

/// The toolbar magnifier buttons' step, as a `zoom_at` factor (< 1 zooms IN). Exact reciprocals,
/// so in-then-out returns to the magnification you started at rather than drifting a little
/// deeper on every pair of clicks.
pub(crate) const TOOLBAR_ZOOM_IN_FACTOR: f64 = 0.5;

pub(crate) const TOOLBAR_ZOOM_OUT_FACTOR: f64 = 2.0;

/// An in-progress **zoom box** (Shift+drag): rubber-band rectangle from `start` to `end`
/// (egui points) that, on release, zooms so the box fills the panel. `is_julia` tags which
/// panel it belongs to (dual view).
pub(crate) struct ZoomBox {
    pub(crate) start: egui::Pos2,
    pub(crate) end: egui::Pos2,
    pub(crate) is_julia: bool,
}

/// Constrain a free drag (`start`→`end`) to the panel's aspect ratio, anchored at `start` and
/// clamped inside `rect`, so the resulting box zooms to fill without distortion.
pub(crate) fn aspect_zoom_box(start: egui::Pos2, end: egui::Pos2, rect: egui::Rect) -> egui::Rect {
    let aspect = (rect.width() / rect.height().max(1.0)).max(1e-3);
    let (dx, dy) = ((end.x - start.x).abs(), (end.y - start.y).abs());
    let sx = if end.x >= start.x { 1.0 } else { -1.0 };
    let sy = if end.y >= start.y { 1.0 } else { -1.0 };
    // Enclose the drag, then clamp to what fits inside `rect` from `start` (keeping aspect).
    let maxw = if sx > 0.0 { rect.max.x - start.x } else { start.x - rect.min.x };
    let maxh = if sy > 0.0 { rect.max.y - start.y } else { start.y - rect.min.y };
    let w = dx.max(dy * aspect).min(maxw.max(0.0)).min(maxh.max(0.0) * aspect);
    let corner = egui::pos2(start.x + sx * w, start.y + sy * (w / aspect));
    egui::Rect::from_two_pos(start, corner)
}

/// State of the "Go to location" dialog (transient — not persisted). One of the field groups
/// (from the completed refactor) that break up the flat `FractadyneApp` struct.
#[derive(Default)]
pub(crate) struct GotoDialog {
    pub(crate) open: bool,
    pub(crate) x: String,
    pub(crate) y: String,
    pub(crate) zoom: String,
    pub(crate) msg: Option<String>,
    /// Polar entry mode: the center is composed from `x0, y0 + r∠θ` instead of typed as x/y. The
    /// `x`/`y` fields above still receive the resolved expression on Go, so Copy / apply are unchanged.
    pub(crate) polar: bool,
    pub(crate) polar_x0: String,
    pub(crate) polar_y0: String,
    pub(crate) polar_r: String,
    pub(crate) polar_theta: String,
    pub(crate) polar_unit: AngleUnit,
    /// Feature-finder inputs (parameterized "go to feature").
    pub(crate) feat_kind: FeatureKind,
    pub(crate) feat_k: String,
    pub(crate) feat_p: String,
}

impl FractadyneApp {

    /// Switch fractal type, resetting to that fractal's default view.
    pub(crate) fn set_fractal(&mut self, kind: FractalKind) {
        if self.fractal == kind {
            return;
        }
        if kind == FractalKind::Custom && self.custom.is_none() {
            // Nothing to render: Custom is entered through `apply_custom_formula`, which sets the
            // formula first. Refused rather than drawing some other formula under its name.
            diag::log_line("formula", "switch to Custom refused: no custom formula has been applied");
            return;
        }
        self.fractal = kind;
        if !kind.supports_julia() {
            self.julia_mode = false;
            self.dual = false; // no Julia counterpart → dual view is meaningless
        }
        let (cx, cy) = kind.default_center();
        self.viewport.reset();
        self.viewport.center_x = fractadyne_core::BigFloat::from_f64(cx, 64);
        self.viewport.center_y = fractadyne_core::BigFloat::from_f64(cy, 64);
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs(); // dynamics changed → drop the cached reference orbits
        if kind == FractalKind::Life {
            self.life_home(); // a universe's home frames its pattern, not the Mandelbrot 1×
        }
        if kind == FractalKind::LSystem {
            self.lsystem_home(); // and a drawing's frames the drawing
        }
    }

    /// Drop the references built for other values of the custom formula's parameters, as a slider
    /// changes one. Unlike [`Self::invalidate_refs`], a build in flight is left to finish: its thread
    /// runs on either way, so dropping it on every frame of a drag would pile up bignum builds. Its
    /// result is for other values, and is thrown away when it is in (`RecomputeResult::custom`); the
    /// next build starts then. Nor is what the view has learned (its iterations, its color range)
    /// reset: the picture changes little from one frame of a drag to the next.
    /// With `VALUE_REFRESH`, a view keeps the reference of the values it draws, and drops it as it
    /// takes up others (`drop_refs_of_other_values`). Only those built ahead go here.
    pub(crate) fn drop_other_values_refs(&mut self) {
        if !self.perf.value_refresh {
            for cache in &mut self.ref_cache {
                cache.ref_pt = None;
            }
            self.pending_coarse = [None, None];
            self.pending_install = [None, None];
        }
        self.ref_prefetch.clear();
        self.hold_prefetch.clear();
    }

    /// Drop both per-view reference caches (call when the formula/mode/center changes
    /// such that the cached references no longer apply).
    pub(crate) fn invalidate_refs(&mut self) {
        self.ref_cache[0].ref_pt = None;
        self.ref_cache[1].ref_pt = None;
        // A new view's reference may escape where the old one didn't — retry extensions there.
        // Drop any in-flight recompute — its result is for the old fractal/mode and must not
        // install (would render the wrong formula until the next recompute).
        self.recompute_rx = [None, None];
        // ...and a parked coarse preview is a result from that same dropped pipeline.
        self.pending_coarse = [None, None];
        self.pending_install = [None, None];
        // Same for the playback lookahead: a prefetched reference for the old fractal/params
        // must never install after a change.
        self.ref_prefetch.clear();
        self.hold_prefetch.clear();
        // A new view's iteration needs are unrelated — restart the adaptive budget probe.
        self.perf.iter_boost = [1.0, 1.0];
        self.perf.iter_probe = [None, None];
        self.perf.iter_plateau = [false, false];
        self.perf.iter_stall = [0, 0];
        self.perf.iter_stall_base = [1.0, 1.0];
        self.perf.iter_repicked = [false, false];
        self.perf.iter_verdict = [None, None];
        self.perf.capped_frac = [None, None];
        self.perf.iter_exhausted = [false, false];
        self.perf.norm_range = [None, None];
        self.perf.norm_pal = [None, None];
        self.perf.count_base = [0, 0];
        self.perf.eq_fed = [None, None];
        self.perf.trap_pal = [None, None];
        self.perf.trap_shown = [None, None];
        self.perf.trap_sig = [0, 0];
        self.perf.trap_eq_fed = [None, None];
        self.perf.inside_pal = [None, None];
        self.perf.inside_shown = [None, None];
        self.perf.inside_sig = [0, 0];
        self.perf.esc_hist = [None, None];
        self.perf.esc_top = [None, None];
        self.perf.reading_pool = [render::ReadingPool::default(); 2];
        self.perf.norm_sig = [0, 0];
        self.perf.norm_locked = [false, false];
        self.perf.norm_rested = [false, false];
        self.forget_grid_colors(0);
        self.forget_grid_colors(1);
    }

    /// Zoom the main viewport about its center (factor < 1 zooms in).
    pub(crate) fn zoom_center(&mut self, factor: f64) {
        let (cx, cy) = (self.viewport.width_px * 0.5, self.viewport.height_px * 0.5);
        self.viewport.zoom_at(cx, cy, factor);
    }

    /// Click-to-zoom action (single view): recenter on a canvas point (`px`/`py` in device pixels)
    /// and dive in by `render_cfg.click_zoom_factor`, or back out by it when `out`. Reuses the
    /// box-zoom recenter idiom (pan the point to center, then scale via the bignum viewport, so it
    /// stays deep-zoom-correct). Records a nav step so each click is Backspace-undoable, and marks
    /// the view interacting so it settles to full quality afterward. `now` = `ctx.input(|i| i.time)`.
    pub(crate) fn click_zoom_at(&mut self, px: f64, py: f64, out: bool, now: f64) {
        self.click_zoom_at_view(px, py, out, now, false);
    }

    /// The single view's click, as the user makes it: the jump (`click_zoom_at`), then — with
    /// "Snap to nearest center" on — the nucleus solve that settles the center onto the nearest
    /// minibrot (`start_snap_solve`; it declines a Julia view or a family without the solvers).
    ///
    /// ⛔The single view jumped and never snapped. The snap was added to the dual-view panels' click
    /// (`nav_and_draw`) alone, and `draw_central` called `click_zoom_at`, so the setting did nothing
    /// in single view from the day it shipped (c1b1fea4) — the 2026-10-31 user report: "fix the
    /// snap to center so it works if enabled". ⭐One method for the click AND its snap, which the
    /// click harness (`--zoomtest-click`) calls too, so it cannot drift from the UI's click again.
    pub(crate) fn click_zoom_and_snap(&mut self, ctx: &egui::Context, px: f64, py: f64, out: bool) {
        let aim = self.viewport.pixel_to_complex(px, py);
        self.click_zoom_at(px, py, out, ctx.input(|i| i.time));
        // The line the dual-view panels write for every click (`nav_and_draw`): how far the clicked
        // point landed from the center, which separates a mis-landing from aim error × factor.
        let vp = &self.viewport;
        let dx = fractadyne_core::sub_f64(&vp.center_x, &aim.0, vp.precision);
        let dy = fractadyne_core::sub_f64(&vp.center_y, &aim.1, vp.precision);
        let dist = (dx * dx + dy * dy).sqrt();
        let err_px = if dist > 0.0 { (dist.log2() - vp.units_per_pixel.log2()).exp2() } else { 0.0 };
        let f = self.render_cfg.click_zoom_factor.max(1.01);
        crate::diag::log_line(
            "view",
            &format!(
                "click-zoom view 0: clicked ({px:.1},{py:.1}) of {:.0}x{:.0} px, factor {}{f:.0}× — the \
                 clicked point landed {err_px:.2} px from center (anything near 0 means the click was \
                 exact and what moved is your aim, magnified {f:.0}×)",
                vp.width_px,
                vp.height_px,
                if out { "1/" } else { "" },
            ),
        );
        if self.click_zoom_snap {
            self.start_snap_solve(ctx);
        }
    }

    /// Click-to-zoom on a named panel. `px`/`py` are physical pixels within THAT panel's rect, not
    /// the window — in dual view the two panels have different origins and different viewports, and
    /// feeding one panel's pixels to the other's viewport lands somewhere else entirely.
    fn click_zoom_at_view(&mut self, px: f64, py: f64, out: bool, now: f64, is_julia: bool) {
        let f = self.render_cfg.click_zoom_factor.max(1.01) as f64;
        let factor = if out { f } else { 1.0 / f }; // zoom_at: factor < 1 ⇒ zoom in
        let vp = if is_julia { &mut self.julia_viewport } else { &mut self.viewport };
        vp.recenter_and_zoom(px, py, factor);
        self.pointer.zoom_vel = 0.0; // cancel any continuous-zoom glide so the jump lands clean
        // ⭐The code that moves a view marks it moving — the same rule `draw_dual`'s glide and the
        // minimap follow. Without it everything keyed on `interacting` reads the wrong state.
        self.pointer.settle_t[is_julia as usize] = now;
        self.record_nav();
    }
}

impl FractadyneApp {
    /// Keep an expression-defined center exact as the view zooms deeper.
    ///
    /// A center entered as an expression ([`CenterExpr`]) is resolved to a `BigFloat` at the depth it
    /// was entered. A pure zoom-in never refreshes that value (it only pads it with zeros), so past
    /// the entered precision the center would silently drift. While the live center still sits
    /// EXACTLY on the expression's point — i.e. only zoom, no pan, has happened since — re-derive the
    /// expression at the precision the current magnification needs, so an exact landmark stays exact
    /// all the way down. Once the center is panned off the point, this is a two-comparison no-op and
    /// the plain center carries the exploration (the offset is materialized only when saving).
    pub(crate) fn refresh_center_expr(&mut self) {
        let Some(ce) = self.center_expr.as_ref() else { return };
        // On-point iff the live center equals what the expression last produced (an exact-value
        // check via subtraction: a center-preserving zoom re-sizes the value but does not change it).
        let p = self.viewport.precision;
        let on_point = fractadyne_core::bf_sub(&self.viewport.center_x, &ce.res_re, p).is_zero()
            && fractadyne_core::bf_sub(&self.viewport.center_y, &ce.res_im, p).is_zero();
        if !on_point {
            return;
        }
        let needed =
            fractadyne_core::precision_for_octaves(self.viewport.log2_magnification().max(0.0).ceil() as u64);
        if needed <= ce.prec {
            return; // the current derivation already carries enough precision for this depth
        }
        // Re-derive with headroom so a slow zoom doesn't re-parse (and rebuild the reference) every
        // frame — only when the depth crosses past the precision we last derived at.
        let target = needed + 64;
        let (Some(re), Some(im)) = (
            fractadyne_core::parse_bf_prec(&ce.re, target),
            fractadyne_core::parse_bf_prec(&ce.im, target),
        ) else {
            return;
        };
        self.viewport.center_x = re.clone();
        self.viewport.center_y = im.clone();
        let ce = self.center_expr.as_mut().unwrap();
        ce.res_re = re;
        ce.res_im = im;
        ce.prec = target;
        self.invalidate_refs();
    }
}

impl FractadyneApp {
    /// Turn the main view by `deg` degrees, positive counterclockwise (design/view-rotation.md R4: the
    /// keys and the Navigate dial), as a gesture: the view is in motion until it settles.
    pub(crate) fn turn_view(&mut self, ctx: &egui::Context, deg: f64) {
        self.viewport.rotation = fractadyne_core::wrap_rotation(self.viewport.rotation + deg);
        self.view_turned(ctx);
    }

    /// The main view's rotation was just changed (the dial, the keys): stamp the motion clock as a
    /// pan does, so the change renders as one and the view settles after it.
    pub(crate) fn view_turned(&mut self, ctx: &egui::Context) {
        self.pointer.settle_t[0] = ctx.input(|i| i.time);
        self.schedule_repaint(ctx);
    }

    /// Reset the current view to the fractal's default (both panels in dual view).
    pub(crate) fn reset_view(&mut self) {
        let (cx, cy) = self.fractal.default_center();
        self.viewport.reset_to(cx, cy);
        if self.fractal == FractalKind::Life {
            self.life_home();
        }
        if self.fractal == FractalKind::LSystem {
            self.lsystem_home();
        }
        if self.dual {
            self.julia_viewport.reset_to(0.0, 0.0);
        }
        self.center_expr = None; // home is a fixed default, not an expression anchor
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
        self.record_nav();
    }
}

impl FractadyneApp {
    /// Toggle the dual linked view, framing the Julia panel when turning it on.
    fn toggle_dual(&mut self) {
        if !self.fractal.supports_julia() {
            self.dual = false; // no Julia → no dual (guards any non-UI caller)
            return;
        }
        self.dual = !self.dual;
        if self.dual {
            self.julia_viewport.reset_to(0.0, 0.0);
        }
        self.invalidate_refs();
    }

    /// Which of the three pictures the current formula is being shown as.
    ///
    /// `julia_mode` and `dual` are two booleans, but only THREE of their four combinations are
    /// legal, and the UI already spent effort suppressing the fourth (the Julia checkbox was
    /// disabled while dual was on). Naming the three states directly is what lets the picker
    /// present them as one choice — and one choice is what can be worded to explain that a Julia
    /// set is a point of the parameter plane rather than a separate fractal.
    pub(crate) fn show_mode(&self) -> ShowMode {
        show_mode_of(self.dual, self.julia_mode)
    }

    /// Move to one of the three states, whatever the current one is.
    ///
    /// Goes through `toggle_dual` rather than assigning `dual`, because that is where the Julia
    /// panel's framing and the reference invalidation live — two copies of "what entering dual
    /// means" is exactly how the old toolbar/menu pair drifted apart. `julia_mode` is also
    /// NORMALIZED here (cleared when entering dual), so the flag a session saves always matches
    /// the picture on screen; it used to keep a stale `true` underneath a dual view.
    pub(crate) fn set_show_mode(&mut self, m: ShowMode) {
        if self.show_mode() == m {
            return;
        }
        if m != ShowMode::Set && !self.fractal.supports_julia() {
            return; // no free parameter → no Julia, and no dual either
        }
        let (want_dual, want_julia) = show_mode_flags(m);
        if want_dual != self.dual {
            self.toggle_dual();
        }
        if want_julia != self.julia_mode {
            self.julia_mode = want_julia;
            self.invalidate_refs();
        }
    }

    /// Newton-Raphson zoom framing: the minibrot's own width occupies this fraction of the view
    /// height after the jump.
    ///
    /// Chosen by measurement, not taste. The visible copy — cardioid, bulbs, and the embedded
    /// Julia decoration that reads as part of it — runs about 1.6× the bare size estimate at high
    /// period, so 0.25 puts roughly 40% of the frame on the minibrot and leaves the rest as
    /// context. It also makes the degenerate case exact: period 1 (the whole set, size 1) frames
    /// at magnification 1 — precisely the home view.
    const ATOM_FILL: f64 = 0.25;

    /// Depth that frames a minibrot of the given `log₂` size — the destination of a
    /// Newton-Raphson zoom.
    pub(crate) fn atom_frame_log2mag(log2_size: f64) -> f64 {
        Viewport::REFERENCE_HEIGHT.log2() + Self::ATOM_FILL.log2() - log2_size
    }

    /// Jump to a Mandelbrot location (full-precision center strings + magnification),
    /// e.g. a famous-locations entry. Switches to Mandelbrot, single view.
    pub(crate) fn goto_location(&mut self, cx: &str, cy: &str, mag: f64, name: &str, ctx: &egui::Context) {
        let (Some(x), Some(y)) =
            (fractadyne_core::parse_bf(cx), fractadyne_core::parse_bf(cy))
        else {
            return;
        };
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.viewport.set_center_mag(x, y, mag.max(1.0));
        self.viewport.precision = fractadyne_core::precision_for_magnification(mag);
        self.center_expr = None; // a discrete jump to a fixed coordinate — no anchor to re-derive
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
        self.record_nav();
        self.set_toast(format!("{name} · {}×", fmt_zoom(mag)), ctx);
    }

    /// Jump to a Mandelbrot point given as coordinate EXPRESSIONS, PRESERVING the expression as the
    /// center's anchor so a deeper zoom re-derives it exactly ([`CenterExpr`]) — the opposite of
    /// [`goto_location`], whose entries are fixed decimals. Used by the [`EXPRESSION_POI`] menu: the
    /// cardioid bulb roots are transcendental, so a decimal would drift off the point at depth.
    pub(crate) fn goto_expression(&mut self, re: &str, im: &str, mag: f64, name: &str, ctx: &egui::Context) {
        let prec = fractadyne_core::precision_for_magnification(mag);
        let (Some(x), Some(y)) =
            (fractadyne_core::parse_bf_prec(re, prec), fractadyne_core::parse_bf_prec(im, prec))
        else {
            self.set_toast(tr!(app_toast_coordinates_failed, name = name), ctx);
            return;
        };
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.viewport.set_center_mag(x, y, mag.max(1.0));
        self.viewport.precision = prec;
        // Capture against the live center (post-set) so it reads as on-point immediately, and the
        // next zoom re-derives the expression at the deeper precision.
        self.center_expr = CenterExpr::capture(
            re,
            im,
            self.viewport.center_x.clone(),
            self.viewport.center_y.clone(),
            self.viewport.precision,
        );
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
        self.record_nav();
        self.set_toast(format!("{name} · {}×", fmt_zoom(mag)), ctx);
    }

    /// Jump to a random interesting location: find a point on the set boundary by
    /// bisecting between an interior anchor and a random exterior direction, then zoom in
    /// a random amount. Boundary points are always detail-rich.
    pub(crate) fn random_location(&mut self, ctx: &egui::Context) {
        let seed = ctx.input(|i| i.time).to_bits();
        let (cx, cy, mag) = random_boundary_location(seed);
        self.fractal = FractalKind::Mandelbrot;
        self.julia_mode = false;
        self.viewport.set_center_mag(
            fractadyne_core::BigFloat::from_f64(cx, 64),
            fractadyne_core::BigFloat::from_f64(cy, 64),
            mag,
        );
        self.viewport.precision = fractadyne_core::precision_for_magnification(mag);
        self.viewport.rotation = 0.0; // a new place, unturned (design/view-rotation.md, jump sites)
        self.center_expr = None; // a discrete jump to a fixed coordinate — no anchor to re-derive
        self.pointer.zoom_vel = 0.0;
        self.invalidate_refs();
        self.record_nav();
        self.set_toast(tr!(app_toast_random_location, zoom = fmt_zoom(mag)), ctx);
    }

    /// Open the go-to-location dialog, pre-filled with the current view. When the center is still
    /// sitting on a coordinate expression (entered as one and not yet panned off), show the
    /// EXPRESSION rather than its resolved decimal — so the user sees the exact `1/3` or
    /// `-0.5 + 0.25*cos(pi/4)` they typed, and Go re-preserves it. Falls back to the decimal once
    /// the center has been moved off the point (the expression alone would then be the wrong place).
    pub(crate) fn open_goto(&mut self) {
        let on_expr = self.center_expr.as_ref().filter(|ce| {
            let p = self.viewport.precision;
            fractadyne_core::bf_sub(&self.viewport.center_x, &ce.res_re, p).is_zero()
                && fractadyne_core::bf_sub(&self.viewport.center_y, &ce.res_im, p).is_zero()
        });
        match on_expr {
            Some(ce) => {
                self.goto.x = ce.re.clone();
                self.goto.y = ce.im.clone();
                self.goto.polar = false; // show the composed expression in the x/y fields
            }
            None => {
                self.goto.x = fractadyne_core::to_decimal_string(&self.viewport.center_x);
                self.goto.y = fractadyne_core::to_decimal_string(&self.viewport.center_y);
            }
        }
        self.goto.zoom = fmt_zoom_field(self.viewport.log2_magnification());
        self.goto.msg = None;
        self.goto.open = true;
    }

    /// Apply the go-to-location dialog: parse + validate, then jump (recording history).
    pub(crate) fn apply_goto(&mut self) {
        // Zoom first: it sets the precision the coordinates are parsed at, so an inexact
        // rational like 37/100 carries enough digits to be viewed at the requested depth.
        // Clamp to a sane octave bound so a pasted absurd zoom can't request runaway precision.
        let log2mag = parse_zoom_to_log2(&self.goto.zoom)
            .filter(|l| l.is_finite())
            .map(|l| l.clamp(0.0, 1.0e6));
        let prec = fractadyne_core::precision_for_octaves(log2mag.unwrap_or(0.0) as u64);
        // The real field also accepts a whole complex expression — `(37+16i)/100` fills both
        // coordinates at once. Both fields are rewritten to the resolved decimals so what was
        // applied is visible rather than implied.
        // A whole-complex value (`(37+16i)/100`) fills both coordinates and is rewritten to
        // decimals; the separate-fields branch is the one that can carry a re-derivable expression.
        // The fields are passed UNTRIMMED: the evaluator trims, and its error positions count
        // characters of the text as typed, which is what the user sees in the box.
        let (cx, cy, separate) = match fractadyne_core::parse_complex_expr(&self.goto.x, prec) {
            Ok((re, im)) if !im.is_zero() => {
                self.goto.x = fractadyne_core::to_decimal_string(&re);
                self.goto.y = fractadyne_core::to_decimal_string(&im);
                (Ok(re), Ok(im), false)
            }
            _ => (
                fractadyne_core::parse_real_expr(&self.goto.x, prec),
                fractadyne_core::parse_real_expr(&self.goto.y, prec),
                true,
            ),
        };
        match (cx, cy, log2mag) {
            (Ok(cx), Ok(cy), Some(l)) => {
                self.viewport.set_center_log2mag(cx, cy, l);
                // Preserve a re-derivable coordinate expression so a deeper zoom can recompute the
                // center at the precision it then needs — a fixed decimal is capped at its digits.
                // Captured against the LIVE center (post-set), so it reads as on-point immediately.
                self.center_expr = if separate {
                    CenterExpr::capture(
                        &self.goto.x,
                        &self.goto.y,
                        self.viewport.center_x.clone(),
                        self.viewport.center_y.clone(),
                        self.viewport.precision,
                    )
                } else {
                    None
                };
                self.pointer.zoom_vel = 0.0;
                self.invalidate_refs();
                self.record_nav();
                self.goto.msg = None;
                self.goto.open = false;
            }
            (cx, cy, l) => {
                let zoom = l.is_none().then_some(self.goto.zoom.as_str());
                self.goto.msg = Some(goto_error_message(cx.err().as_ref(), cy.err().as_ref(), zoom));
            }
        }
    }
}
