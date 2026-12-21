//! Feature solve (minibrot, Misiurewicz point): the reticle and the background solves.

use super::*;

/// Diameter of the precision reticle, in physical pixels. Kept modest: it is rendered live at the
/// post-click magnification, and it has to be cheap enough to follow a moving cursor.
pub(crate) const RETICLE_PX: u32 = 224;

/// How many frames at the opening of a glide report what was actually presented
/// ([`Perf::glide_probe_left`]) — about a third of a second at 60 fps, which is the window the
/// "goes black when pressing space" report is about.
pub(crate) const GLIDE_PROBE_FRAMES: u32 = 20;

/// How much of the hand's movement the reticle's aim point takes while Shift is held: a quarter, so
/// aiming is 4× finer than the cursor.
///
/// ⛔**The OS pointer speed is not ours to change.** The 2026-09-17 pass asked to "slow mouse
/// acceleration when the reticle is shown", and the literal reading — `SystemParametersInfo` with
/// `SPI_SETMOUSESPEED` — is a machine-wide setting belonging to the user's desktop, which an app
/// must not reach into for its own convenience (and would leave altered if we crashed while it was
/// held). What actually needs to slow down is the AIM, not the cursor, so the aim is mapped from
/// the cursor instead: `aim = anchor + (cursor − anchor) × GAIN`, re-anchored each time Shift goes
/// down. ⭐Absolute rather than accumulated on purpose — an integrating version drifts away from
/// the hand and can never be walked back, while this one is exactly reversible: return the cursor
/// to where Shift was pressed and the aim returns with it.
pub(crate) const RETICLE_AIM_GAIN: f32 = 0.25;

/// What part of the reticle's crosshair a pixel belongs to. `Core` and `Outline` take OPPOSITE
/// inks, so the mark contrasts with its own edge as well as with the fractal under it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ReticleMark {
    None,
    Core,
    Outline,
}

/// Classify one reticle pixel, at `(dx, dy)` from the center in physical pixels, against a reticle
/// of radius `r`. Four arms that stop short of the center, plus a ring marking the exact point.
///
/// ⭐**The arms stop at `GAP` so the pixel under test is never painted over.** The whole purpose of
/// the reticle is to show what is at that point; a crosshair that covers it defeats the feature.
/// The ring is what marks it, which is also why the ring is worth having at all.
pub(crate) fn reticle_mark(dx: f32, dy: f32, r: f32) -> ReticleMark {
    const GAP: f32 = 9.0; // arms start here
    const RING: f32 = 5.0; // radius of the ring around the exact point
    const CORE: f32 = 1.0; // half-thickness of the mark (≈2 px wide)
    const EDGE: f32 = 2.2; // half-thickness including the contrast outline
    let end = (r - 10.0).max(GAP + 4.0); // stop short of the rim stroke
    let (ax, ay) = (dx.abs(), dy.abs());
    let d = (dx * dx + dy * dy).sqrt();
    // An arm runs `along` one axis and is thin `across` the other; `t` widens it in BOTH
    // directions, so the tips and the gap ends get an outline cap too rather than a bare cut.
    let arm = |along: f32, across: f32, t: f32| {
        along >= GAP - t && along <= end + t && across <= t
    };
    let hit = |t: f32| arm(ax, ay, t) || arm(ay, ax, t) || (d - RING).abs() <= t;
    if hit(CORE) {
        ReticleMark::Core
    } else if hit(EDGE) {
        ReticleMark::Outline
    } else {
        ReticleMark::None
    }
}

#[cfg(test)]
#[path = "../tests/unit/feature_solve/reticle_mark_tests.rs"]
mod reticle_mark_tests;

/// What the draw phase saw under the cursor, for the update phase to render a reticle from.
#[derive(Clone)]
pub(crate) struct ReticleAt {
    /// Full-precision complex point under the cursor. An f64 center is useless past ~1e240×, and
    /// the whole point of this feature is aiming at depth.
    pub(crate) cx: fractadyne_core::BigFloat,
    pub(crate) cy: fractadyne_core::BigFloat,
    /// Magnification to render the reticle AT — the view's, times the click factor, so what the
    /// reticle shows is literally what the click is about to give you.
    pub(crate) log2mag: f64,
    pub(crate) precision: usize,
    /// The AIM point in egui points — the damped position the click will take, which the bubble is
    /// placed beside and the connector line runs to.
    pub(crate) screen: egui::Pos2,
    /// Where the hand actually is. Kept separately because [`RETICLE_AIM_GAIN`] holds the two
    /// apart, and a magnifier that does not show the user which of the two it obeys is a trap.
    pub(crate) cursor: egui::Pos2,
}

/// A nucleus solve started by a snapping click-to-zoom. Deliberately NOT [`FeatureSolve`]: that one
/// is owned by the Go-to dialog, is abandoned when the dialog closes, and writes its failures into
/// the dialog's message line. A click has no dialog to report into and must never block, so it gets
/// its own channel and fails silently — the user keeps the view the click gave them, which is a
/// perfectly good answer, just not a snapped one.
pub(crate) struct SnapSolve {
    pub(crate) rx: std::sync::mpsc::Receiver<Option<fractadyne_core::Nucleus>>,
    /// The view the click landed on. If the user has moved since, the answer is stale and is
    /// dropped rather than yanking them somewhere they have already left.
    pub(crate) at_sig: u64,
    pub(crate) started: Instant,
}

/// A feature solve (Go-to ▸ nearest minibrot / Misiurewicz) running OFF the UI thread.
///
/// ⭐These are arbitrary-precision Newton solves whose cost grows with depth, and at depth they
/// are not "slow", they are *seconds to minutes*: a field report at 2.63e58899× (precision 195,724
/// bits) froze the window hard enough for Windows to paint "(Not Responding)" on the title bar. A
/// modal that stops repainting cannot even show progress, so the work has to leave the UI thread.
///
/// The worker runs only the pure `fractadyne-core` calls; everything that needs `&self` — the
/// Newton-Raphson zoom target, the label, the navigation — happens on the main thread when the
/// result arrives.
pub(crate) struct FeatureSolve {
    pub(crate) rx: std::sync::mpsc::Receiver<FeatureOutcome>,
    pub(crate) started: Instant,
    /// The zoom the user asked to land at, carried across so the reply does not have to re-parse.
    pub(crate) zoom_to: Option<f64>,
    /// Set when the requested depth is past what the solver can express, so the reply can say so
    /// instead of navigating to a depth the answer is not accurate for.
    pub(crate) depth_capped: Option<f64>,
    /// The formula the search ran against, so the reply sizes the atom with the same family it was
    /// found in rather than with whatever is selected when it lands.
    pub(crate) formula: u32,
    /// Whether the Go-to dialog is waiting for this answer.
    ///
    /// ⛔**A solve with no dialog must not be judged by the dialog's state.** `poll_feature_solve`
    /// abandons a solve whose dialog has closed — correct for a dialog request, and fatal for the
    /// `M` key, whose request never opens one: the answer was dropped on arrival, every time, with
    /// no jump and no message. It also decides where a FAILURE goes, since there is no message line
    /// to write into when nobody opened the dialog.
    pub(crate) from_dialog: bool,
}

/// What a [`FeatureSolve`] worker computed.
pub(crate) enum FeatureOutcome {
    Nucleus(Option<fractadyne_core::Nucleus>),
    Misiurewicz {
        /// The pair used: detected from the orbit when the user left the boxes blank.
        k: u32,
        p: u32,
        /// Whether that pair was auto-detected (so the UI can fill the boxes in).
        detected: bool,
        outcome: Result<fractadyne_core::Misiurewicz, fractadyne_core::MisiurewiczMiss>,
    },
    /// Auto-detection found no pair at all, so there was nothing to solve for.
    NoPairDetected,
}

impl FractadyneApp {

    /// `M` / Navigate ▸ nearest minibrot: solve for the nucleus near the view center, then jump to
    /// it at its own scale. Shares [`poll_feature_solve`]'s apply half with the Go-to dialog.
    ///
    /// ⭐**Off the UI thread, and it always says something.** Both halves of that sentence are
    /// fixes for the 2026-09-17 verification pass, which reported "M causes it to spin, but no
    /// apparent effect and no error message":
    ///
    /// - It used to run [`fractadyne_core::find_nucleus`] **synchronously, right here**, which at
    ///   depth is the multi-second-to-minutes freeze that [`FeatureSolve`] exists to avoid. That
    ///   was the "spin".
    /// - The key was gated on `!self.dual`, so in the DUAL view the press was swallowed whole: no
    ///   jump, no toast, no log line — nothing to distinguish "declined" from "dead". ⛔**A feature
    ///   that can decline must say that it declined**, and it must leave a trace in the log, or the
    ///   next report about it has no evidence to work from (this one arrived with none).
    pub(crate) fn find_minibrot(&mut self, ctx: &egui::Context) {
        let formula = self.fractal.formula_id();
        if !self.caps_now().nucleus_finder {
            // With masses the family has a finder, but the plain set's minibrots are not these.
            let why = if self.fractal.caps().nucleus_finder {
                tr!(masses_no_solver)
            } else {
                tr!(app_feature_needs_holomorphic)
            };
            self.set_toast(why, ctx);
            return;
        }
        if self.julia_mode {
            self.set_toast(tr!(app_feature_not_in_julia), ctx);
            return;
        }
        if self.feature_solve.is_some() {
            self.set_toast(tr!(app_feature_busy), ctx);
            return;
        }
        let mag_l2 = self.viewport.log2_magnification();
        let center = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let max_period =
            self.viewport.recommended_max_iter(self.render_cfg.max_iter).clamp(1_000, 100_000);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(FeatureOutcome::Nucleus(fractadyne_core::find_nucleus(
                &center, mag_l2, formula, max_period,
            )));
        });
        self.feature_solve = Some(FeatureSolve {
            rx,
            started: Instant::now(),
            // No depth was asked for: the destination is the minibrot's OWN scale, which only the
            // reply knows (`newton_raphson_target` sizes the atom once its center is in hand).
            zoom_to: None,
            depth_capped: None,
            formula,
            from_dialog: false,
        });
        crate::diag::log_line(
            "view",
            &format!("minibrot: searching from 2^{mag_l2:.4}, max period {max_period}"),
        );
        self.set_toast(tr!(app_feature_searching), ctx);
        self.schedule_repaint(ctx);
    }

    /// Size up a located minibrot and refine its center to the precision that depth demands.
    ///
    /// Two passes, because the two quantities define each other: the size estimate needs an
    /// accurate center, and how accurate the center must be is set by the depth the size implies.
    /// The first pass sizes the atom from the (shallow) center Newton just produced, which is
    /// plenty to pick the destination depth; the second re-solves the center at that depth's
    /// precision and re-sizes from it. Returns the refined center and the framing depth (`None`
    /// when the family has no size estimate).
    pub(crate) fn newton_raphson_target(
        &self,
        cx0: fractadyne_core::BigFloat,
        cy0: fractadyne_core::BigFloat,
        period: u32,
        formula: u32,
    ) -> (fractadyne_core::BigFloat, fractadyne_core::BigFloat, Option<f64>) {
        // Ceiling on `period × precision-bits` for the synchronous deep refine. The refine runs a
        // few Newton steps of `period` bignum iterations each ON THE UI THREAD; past this budget
        // (roughly a second of blocking on a fast core) the jump is declined in favor of a plain
        // center snap, rather than freezing the window for a period-100k atom at thousands of
        // bits. (The right long-term fix is an off-thread refine with a spinner — TODO'd.)
        const NR_REFINE_MAX_BIT_ITERS: u64 = 400_000_000;
        let mut cx = cx0;
        let mut cy = cy0;
        let mut prec = self.viewport.precision;
        let mut target = None;
        for _ in 0..2 {
            let Some(atom) = fractadyne_core::nucleus_size(&cx, &cy, period, formula, prec) else {
                break;
            };
            let t = Self::atom_frame_log2mag(atom.log2_size);
            if !t.is_finite() || t <= 0.0 {
                break;
            }
            // Guard bits above the destination depth so the center is exact *within* the frame.
            let need = fractadyne_core::precision_for_octaves(t as u64) + 64;
            if need <= prec {
                target = Some(t); // already precise enough for this depth — jump is safe
                break;
            }
            if (period as u64).saturating_mul(need as u64) > NR_REFINE_MAX_BIT_ITERS {
                break; // refine too costly for a synchronous call — recenter only, keep the depth
            }
            prec = need;
            let Some((rx, ry)) = fractadyne_core::refine_nucleus(&cx, &cy, period, formula, prec)
            else {
                break; // no refined center → no jump: an unrefined center at the atom's own
                       // scale would land the view on empty space
            };
            cx = rx;
            cy = ry;
            target = Some(t); // center now refined for this depth — jump is safe
        }
        (cx, cy, target)
    }

    /// Newton-solve a parameterized feature near the current view center and snap onto its exact
    /// center (arbitrary precision): a Misiurewicz `(k,p)` branch/spiral center, or the nearest
    /// minibrot nucleus. Seeded from where you're looking, so it finds the feature you're near.
    /// Mandelbrot only. Driven by the Go-to dialog's feature finder.
    /// Start a feature solve, OFF THE UI THREAD, and show a spinner until it lands.
    ///
    /// ⭐These solves are arbitrary-precision Newton iterations whose cost grows with depth. At
    /// 2.63e58899× (195,724 bits) the in-line version froze the window long enough for Windows to
    /// paint "(Not Responding)" on the title bar — and a frozen window cannot even show that it is
    /// working. The worker runs the pure core calls; everything needing `&self` waits for
    /// [`poll_feature_solve`](Self::poll_feature_solve).
    pub(crate) fn goto_feature(&mut self, ctx: &egui::Context) {
        if !self.caps_now().feature_solvers {
            // With masses: the plain set's features are not this picture's (`caps_now`).
            let why = if self.fractal.caps().feature_solvers {
                tr!(masses_no_solver)
            } else {
                tr!(app_feature_mandelbrot_only)
            };
            self.goto.msg = Some(why);
            return;
        }
        if self.feature_solve.is_some() {
            return; // one at a time; the button is disabled while it runs
        }
        let cur_l2 = self.viewport.log2_magnification();
        let center = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let target_l2 = parse_zoom_to_log2(&self.goto.zoom).filter(|t| t.is_finite() && *t > cur_l2);

        let (tx, rx) = std::sync::mpsc::channel();
        let mut depth_capped = None;
        let mut zoom_to = target_l2;

        match self.goto.feat_kind {
            FeatureKind::Minibrot => {
                let max_period = self
                    .viewport
                    .recommended_max_iter(self.render_cfg.max_iter)
                    .clamp(1_000, 100_000);
                std::thread::spawn(move || {
                    let _ = tx.send(FeatureOutcome::Nucleus(fractadyne_core::find_nucleus(
                        &center, cur_l2, 0, max_period,
                    )));
                });
            }
            FeatureKind::Misiurewicz => {
                let k = self.goto.feat_k.trim().parse::<u32>().ok().filter(|&v| v > 0);
                let p = self.goto.feat_p.trim().parse::<u32>().ok().filter(|&v| v > 0);
                let pair = match (k, p) {
                    (Some(k), Some(p)) => Some((k, p)),
                    _ => None, // blank fields mean DETECT them, on the worker
                };
                // The detector's own `DETECT_STEP_BUDGET` bounds the critical-orbit walk (and the
                // orbit's escape usually stops it sooner), so this no longer needs the old flat
                // 20k ceiling — which capped the walk ~22× short of the preperiod (~438,732) that
                // organizes a 1e4001 view, the reported "no point found" failure. Pass the full
                // zoom-appropriate ask and let the cost budget bound it.
                let iters = self
                    .viewport
                    .recommended_max_iter(self.render_cfg.max_iter)
                    .clamp(256, 2_000_000);
                let precision = self.viewport.precision;
                // Detect at the VIEW'S scale — see `detect_misiurewicz_at_scale`. A log, because
                // the linear span underflows f64 to zero past ~1e308×.
                let span_log2 =
                    self.viewport.units_per_pixel.log2() + self.viewport.width_px.log2();
                // ⭐The solve now works in LOG magnification, so the depth asked for is the depth
                // solved at — the old `f64` magnification stopped at 2^1020 ≈ 1e307 and returned a
                // center good to ~307 digits for a view needing tens of thousands, which rendered
                // as a single flat color. What remains is a sanity bound, not an arithmetic one:
                // precision grows with the ask, and an accidental 1e1000000× would spend hours in
                // bignum for a view nothing can render.
                let solve_l2 = match target_l2 {
                    Some(t) => {
                        if t > MAX_SOLVE_OCTAVES {
                            depth_capped = Some(t);
                            zoom_to = Some(MAX_SOLVE_OCTAVES);
                        }
                        t.min(MAX_SOLVE_OCTAVES)
                    }
                    None => cur_l2,
                };
                std::thread::spawn(move || {
                    let found = match pair {
                        Some(kp) => Some(kp),
                        None => fractadyne_core::detect_misiurewicz_at_scale(
                            &center[0],
                            &center[1],
                            0,
                            iters,
                            1_024,
                            precision,
                            Some(span_log2),
                        ),
                    };
                    let msg = match found {
                        Some((k, p)) => FeatureOutcome::Misiurewicz {
                            k,
                            p,
                            detected: pair.is_none(),
                            outcome: fractadyne_core::find_misiurewicz(
                                &center,
                                k,
                                p,
                                // Solve for the depth ASKED FOR, but judge "is this the feature
                                // on screen?" against the view the seed came from. They are the
                                // same number only when you are not asking to go deeper.
                                fractadyne_core::SolveScale {
                                    log2_seed: cur_l2,
                                    log2_target: solve_l2,
                                },
                                0,
                            ),
                        },
                        None => FeatureOutcome::NoPairDetected,
                    };
                    let _ = tx.send(msg);
                });
            }
        }
        self.feature_solve = Some(FeatureSolve {
            rx,
            started: Instant::now(),
            zoom_to,
            depth_capped,
            formula: 0, // the dialog is Mandelbrot-only (checked above)
            from_dialog: true,
        });
        self.goto.msg = None;
        self.schedule_repaint(ctx);
    }

    /// Render the precision reticle if the draw phase asked for one, reusing the last image while
    /// the cursor and the view hold still.
    ///
    /// ⭐Borrows the LIVE reference orbit rather than building a fresh one. The reticle sits a few
    /// octaves below a point already on screen, so the resident reference covers it — the same
    /// reasoning the autopilot's steering probe runs on, and the reason this can follow a cursor
    /// at 1e29× at all. Building a reference here instead would be seconds per cursor move.
    pub(crate) fn update_reticle(
        &mut self,
        ctx: &egui::Context,
        gpu: &Option<(eframe::wgpu::Device, eframe::wgpu::Queue)>,
    ) {
        let Some(at) = self.reticle_want.take() else {
            self.reticle_tex = None;
            self.reticle_key = None;
            return;
        };
        let Some((dev, q)) = gpu else { return };
        // Key on the aim point plus the view and the factor, so a resting cursor re-renders nothing.
        //
        // ⭐⭐**The quantum has to be a quantum of the MAGNIFIED image, not of the screen.** Rounding
        // the aim to a whole screen point looks harmless and is not: the reticle renders at the
        // view's magnification TIMES the click factor, so at 100× one point of aim is a hundred
        // points of content, and the preview only refreshed once per 100-point lurch. With the aim
        // now damped to a quarter of the hand's motion (`RETICLE_AIM_GAIN`) that was one refresh per
        // ~6 px of hand movement, reported as "a bit jumpy, hard to get on the exact location" —
        // the aim was smooth all along and its PICTURE was not. Dividing the quantum by the factor
        // makes one step of the key one pixel of what the user is actually looking at.
        // (`quantum`, not `q` — `q` is the GPU queue in this scope.)
        let f = self.render_cfg.click_zoom_factor.max(1.01);
        let quantum = (ctx.pixels_per_point() * f) as f64;
        let key = (
            (at.screen.x as f64 * quantum).round() as i64,
            (at.screen.y as f64 * quantum).round() as i64,
            self.snap_view_sig(),
            self.render_cfg.click_zoom_factor.to_bits(),
        );
        if self.reticle_key == Some(key) && self.reticle_tex.is_some() {
            return;
        }
        let mut vp = Viewport::new(RETICLE_PX as f64, RETICLE_PX as f64);
        vp.precision = at.precision;
        vp.center_x = at.cx.clone();
        vp.center_y = at.cy.clone();
        vp.set_center_log2mag(at.cx, at.cy, at.log2mag);
        // The preview shows what the click will: the view's own turn.
        vp.rotation = self.viewport.rotation;
        let mut req = self.autopilot_probe_request(&vp, false);
        req.width = RETICLE_PX;
        req.height = RETICLE_PX;
        req.ss = 1;
        let progress = std::sync::atomic::AtomicU32::new(0);
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let Ok(res) = fractadyne_gpu::render_export(dev, q, &req, &progress, &cancel) else {
            return;
        };
        // Linear RGBA f32 → sRGB u8, and ALPHA ZERO OUTSIDE THE CIRCLE. Doing the mask here rather
        // than at paint time is what makes the reticle actually round: egui clips to rectangles,
        // so a circular hole has to come from the image itself.
        let (w, h) = (res.width as usize, res.height as usize);
        let (cx, cy) = (w as f32 * 0.5 - 0.5, h as f32 * 0.5 - 0.5);
        let r = (w.min(h) as f32) * 0.5 - 1.0;
        let mut px = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let mark = reticle_mark(x as f32 - cx, y as f32 - cy, r);
                let mut rgb = [0u8; 3];
                for (k, out) in rgb.iter_mut().enumerate() {
                    let c = res.pixels[i * 4 + k].clamp(0.0, 1.0);
                    *out = (c.powf(1.0 / 2.2) * 255.0 + 0.5) as u8;
                }
                // ⭐**The crosshair is stamped INTO the image, keyed to the pixel it covers.** It
                // used to be four thin accent strokes painted over the top, which is invisible
                // whenever the fractal happens to be the same color as the accent — reported at
                // the 2026-09-17 pass as "add cross hairs" on a reticle that already had them.
                // A mark that must read on ARBITRARY content cannot carry a fixed color, and a
                // drop shadow only moves the problem to dark content. So each mark pixel picks
                // black or white from what is UNDER it, and the mark's outline takes the other —
                // maximum contrast everywhere, including the mid-gray where a true photographic
                // negative washes out (128 inverts to 127).
                if mark != ReticleMark::None {
                    let luma = 0.2126 * rgb[0] as f32 + 0.7152 * rgb[1] as f32 + 0.0722 * rgb[2] as f32;
                    let dark_on_light = luma > 140.0;
                    let ink = if (mark == ReticleMark::Core) == dark_on_light { 16u8 } else { 239u8 };
                    rgb = [ink; 3];
                }
                px.extend_from_slice(&rgb);
                // One pixel of feather so the rim is not a staircase.
                let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                px.push((((r - d).clamp(0.0, 1.0)) * 255.0 + 0.5) as u8);
            }
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
        self.reticle_tex = Some(ctx.load_texture("fractadyne.reticle", img, egui::TextureOptions::LINEAR));
        self.reticle_key = Some(key);
    }

    /// A stable identity for the Mandelbrot view, cheap enough to take on every click: magnification
    /// plus the f64 center. Only used to notice that the user has moved since a snap solve started,
    /// where an f64 center is plenty — a move small enough for f64 to miss is a move the snap would
    /// have made anyway.
    fn snap_view_sig(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.viewport.log2_magnification().to_bits().hash(&mut h);
        let (cx, cy) = self.viewport.center_f64();
        cx.to_bits().hash(&mut h);
        cy.to_bits().hash(&mut h);
        let rot = fractadyne_core::rotation_bits(self.viewport.rotation);
        if rot != 0 {
            rot.hash(&mut h);
        }
        h.finish()
    }

    /// Start the nucleus solve behind "snap to nearest center", seeded at the view the click just
    /// landed on. Never blocks; a solve already running wins (one at a time).
    pub(crate) fn start_snap_solve(&mut self, ctx: &egui::Context) {
        if self.snap_solve.is_some() || !self.caps_now().feature_solvers || self.julia_mode {
            return; // Mandelbrot-only, like every other nucleus solve in the app, and not with masses
        }
        let center = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
        let l2 = self.viewport.log2_magnification();
        let max_period =
            self.viewport.recommended_max_iter(self.render_cfg.max_iter).clamp(1_000, 100_000);
        let at_sig = self.snap_view_sig();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(fractadyne_core::find_nucleus(&center, l2, 0, max_period));
        });
        self.snap_solve = Some(SnapSolve { rx, at_sig, started: Instant::now() });
        self.schedule_repaint(ctx);
    }

    /// Collect a finished snap solve and settle the view onto the nucleus. Called once per frame.
    ///
    /// ⭐The zoom is NOT changed — the click already chose the depth, and the snap only decides
    /// where the center sits. Re-aiming and re-zooming at once would make a click unpredictable in
    /// two ways instead of one.
    pub(crate) fn poll_snap_solve(&mut self, ctx: &egui::Context) {
        let Some(solve) = &self.snap_solve else { return };
        self.schedule_repaint(ctx); // keep frames coming while it runs
        let Ok(outcome) = solve.rx.try_recv() else { return };
        let solve = self.snap_solve.take().expect("checked above");
        let ms = solve.started.elapsed().as_secs_f64() * 1000.0;
        if self.snap_view_sig() != solve.at_sig {
            crate::diag::log_line("view", &format!("snap: dropped after {ms:.0} ms — the view moved"));
            return;
        }
        let Some(n) = outcome else {
            crate::diag::log_line("view", &format!("snap: no nucleus found ({ms:.0} ms)"));
            return;
        };
        let moved_px = {
            let p = self.viewport.precision;
            let dx = fractadyne_core::sub_f64(&n.cx, &self.viewport.center_x, p);
            let dy = fractadyne_core::sub_f64(&n.cy, &self.viewport.center_y, p);
            let d = (dx * dx + dy * dy).sqrt();
            if d > 0.0 { (d.log2() - self.viewport.units_per_pixel.log2()).exp2() } else { 0.0 }
        };
        self.viewport.center_x = n.cx;
        self.viewport.center_y = n.cy;
        self.pointer.settle_t[0] = ctx.input(|i| i.time);
        // ⛔**A snap is a NAVIGATION JUMP and has to finish like one.** This path used to assign the
        // center and call `record_nav` alone — the only view-moving code in the app that skipped
        // `finish_nav_jump`, and so the only one that left the RESIDENT REFERENCE ORBIT describing
        // the point the view just left. That is not a cosmetic omission: the snap moves the center
        // by the aim error TIMES the click factor (measured: 331–1470 px at 100×, i.e. up to a full
        // panel), which is far past the `drift > 1.5` staleness trigger, so the renderer stopped
        // painting the new location and instead froze and PANNED the last good frame — the old view
        // sliding under the new coordinates. Reported at the 2026-09-17 pass as "snap works, but the
        // center is still offset in the zoomed view", and `too_stale`'s own comment names the other
        // face of it ("rendering with it is dark/glitchy — the screen goes black while zooming").
        self.finish_nav_jump();
        crate::diag::log_line(
            "view",
            &format!(
                "snap: period-{} nucleus, center moved {moved_px:.0} px ({ms:.0} ms)",
                n.period
            ),
        );
    }

    /// Collect a finished feature solve and act on it. Called once per frame from `update`.
    pub(crate) fn poll_feature_solve(&mut self, ctx: &egui::Context) {
        let Some(solve) = &self.feature_solve else { return };
        // Closing the dialog ABANDONS the search. Without this, a solve started and then dismissed
        // would land minutes later and jump the view out from under whatever the user had moved on
        // to — the dialog only closes itself AFTER a result is applied, so an open dialog is the
        // signal that someone is still waiting for one.
        //
        // ⛔**Only for a solve the dialog started.** `M` starts one with no dialog at all, so this
        // test was true on the very first poll and threw the answer away before anything could look
        // at it — the 2026-09-17 "M does nothing, no message" report. A guard that reads someone
        // else's state must first ask whether that state is about it.
        if solve.from_dialog && !self.goto.open {
            self.feature_solve = None;
            return;
        }
        // Keep repainting while it runs, or the spinner would freeze on an idle window — the very
        // impression this change exists to remove.
        self.schedule_repaint(ctx);
        let Ok(outcome) = solve.rx.try_recv() else { return };
        let solve = self.feature_solve.take().expect("checked above");
        let cur_l2 = self.viewport.log2_magnification();
        let mut zoom_to = solve.zoom_to;
        let mut misi_miss = None;
        // Set for the minibrot (nucleus) outcome only, and surfaced ambiently after the jump. The
        // Misiurewicz outcome also carries a "period", but that is the cycle period behind its
        // multiplier, a different quantity from a minibrot's — so the status-bar readout stays
        // minibrot-only rather than showing two unlike numbers under one label.
        let mut minibrot_period: Option<u32> = None;

        // Which KIND of answer came back, taken from the outcome itself rather than from
        // `self.goto.feat_kind`: a keyless `M` solve can finish while the dialog's radio sits on
        // Misiurewicz, and reading the dialog there would report the wrong failure.
        let mut outcome_kind = FeatureKind::Minibrot;

        // `label` names the feature in the log (English); `shown` names it to the user.
        let (found, label, shown) = match outcome {
            FeatureOutcome::Nucleus(Some(n)) => {
                let period = n.period;
                minibrot_period = Some(period);
                // ⚠The formula the search RAN with, not whatever is selected now. `M` accepts the
                // Multibrot families, and the old hardcoded 0 would have sized a Multibrot atom
                // with the quadratic estimate if the two ever disagreed.
                let (cx, cy, t) = self.newton_raphson_target(n.cx, n.cy, period, solve.formula);
                zoom_to = t.filter(|t| *t > cur_l2);
                (
                    Some((cx, cy)),
                    format!("period-{period} minibrot"),
                    tr!(app_feature_minibrot, period = period.to_string()),
                )
            }
            FeatureOutcome::Nucleus(None) => (None, String::new(), String::new()),
            FeatureOutcome::NoPairDetected => {
                // Deliberately hedged: the detector searches the critical orbit within a cost
                // budget, so `None` means EITHER the center is not near pre-periodic structure OR
                // the organizing point is deeper than the walk reached here — not necessarily
                // that the view is mis-centered (the old text wrongly blamed centering, which
                // misled a user already sitting exactly on a deep spiral).
                self.goto.msg = Some(tr!(app_feature_no_pair));
                return;
            }
            FeatureOutcome::Misiurewicz { k, p, detected, outcome } => {
                outcome_kind = FeatureKind::Misiurewicz;
                if detected {
                    // Show what was found: a silent auto-detect leaves no way to tell a good fit
                    // from a guess. (The "Auto" button beside the boxes clears them again.)
                    self.goto.feat_k = k.to_string();
                    self.goto.feat_p = p.to_string();
                }
                match outcome {
                    Ok(m) => {
                        // The multiplier λ of the cycle the point lands on: |λ| is the ZOOM
                        // PERIOD (the view repeats every log₂|λ| octaves) and arg λ the twist
                        // per repeat. The numbers that say what diving here will look like.
                        let lam = fractadyne_core::misiurewicz_multiplier(
                            &m.cx,
                            &m.cy,
                            m.preperiod,
                            m.period,
                            0,
                            self.viewport.precision,
                        );
                        let (label, shown) = match lam {
                            Some(l) => (
                                format!(
                                    "Misiurewicz ({},{}) — repeats every {:.2} octaves, twist {:.1}°",
                                    m.preperiod,
                                    m.period,
                                    l.log2_abs,
                                    l.arg.to_degrees()
                                ),
                                tr!(
                                    app_feature_misiurewicz_lambda,
                                    preperiod = m.preperiod.to_string(),
                                    period = m.period.to_string(),
                                    octaves = crate::i18n::decimal(l.log2_abs, 2),
                                    twist = crate::i18n::decimal(l.arg.to_degrees(), 1)
                                ),
                            ),
                            None => (
                                format!("Misiurewicz ({},{})", m.preperiod, m.period),
                                tr!(
                                    app_feature_misiurewicz,
                                    preperiod = m.preperiod.to_string(),
                                    period = m.period.to_string()
                                ),
                            ),
                        };
                        (Some((m.cx, m.cy)), label, shown)
                    }
                    Err(why) => {
                        misi_miss = Some(why);
                        (
                            None,
                            format!("Misiurewicz ({k},{p})"),
                            tr!(app_feature_misiurewicz, preperiod = k.to_string(), period = p.to_string()),
                        )
                    }
                }
            }
        };
        match found {
            Some((cx, cy)) => {
                let l2 = zoom_to.unwrap_or(cur_l2);
                self.viewport.set_center_log2mag(cx, cy, l2);
                self.finish_nav_jump();
                if let Some(p) = minibrot_period {
                    self.feature_period = Some((p, self.view_key()));
                }
                if solve.from_dialog {
                    self.goto.open = false; // a keyless solve must not close a dialog it never used
                }
                let took = solve.started.elapsed().as_secs_f64();
                crate::diag::log_line(
                    "view",
                    &format!("feature: landed on {label} at 2^{l2:.4} ({took:.2} s)"),
                );
                // The flat-frame trap, said out loud at the moment it is entered: a fixed
                // iteration count far below the destination depth's resolving line renders
                // every pixel unescaped — a long wait for a solid-color frame, with the
                // coordinate perfectly correct underneath.
                let iter_note = zoom_to
                    .and_then(|t| {
                        deep_jump_iter_shortfall(
                            t,
                            self.render_cfg.max_iter,
                            self.render_cfg.auto_iter,
                        )
                    })
                    .map(|(have, typical)| {
                        format!(" {}", tr!(app_feature_iter_note, have = have, typical = typical))
                    })
                    .unwrap_or_default();
                self.set_toast(
                    match (solve.depth_capped, zoom_to) {
                        // Landing short of what was asked, and saying so: the alternative is a
                        // center that is wrong by tens of thousands of digits and a flat frame.
                        (Some(asked), _) => format!(
                            "{}{iter_note}",
                            tr!(
                                app_feature_zoomed_capped,
                                feature = shown.as_str(),
                                zoom = fmt_zoom_field(l2),
                                octaves = MAX_SOLVE_OCTAVES as u64,
                                asked = fmt_zoom_field(asked)
                            )
                        ),
                        (None, Some(t)) => format!(
                            "{}{iter_note}",
                            tr!(
                                app_feature_zoomed,
                                feature = shown.as_str(),
                                zoom = fmt_zoom_field(t),
                                seconds = crate::i18n::decimal(took, 1)
                            )
                        ),
                        (None, None) => tr!(
                            app_feature_snapped,
                            feature = shown.as_str(),
                            seconds = crate::i18n::decimal(took, 1)
                        ),
                    },
                    ctx,
                );
            }
            None => {
                // ⚠Worded for the user, so the log line below carries it in the language in use.
                let why = match outcome_kind {
                    FeatureKind::Minibrot => tr!(app_feature_no_minibrot),
                    FeatureKind::Misiurewicz => match misi_miss {
                        // The one worth spelling out: a REAL point was found, just not here. The
                        // distance is the actionable part — it says how far out to zoom.
                        Some(fractadyne_core::MisiurewiczMiss::TooFar { log2_view_widths }) => {
                            // ⚠**The distance decides which story is true**, and saying the wrong
                            // one is worse than saying nothing. A point 2^187 view-widths out is a
                            // different, far coarser feature and the answer is to zoom out. A
                            // point 23 view-widths out is the SAME neighborhood, just off-screen,
                            // and telling that user their feature is "far COARSER" sent them
                            // hunting in the wrong direction (user, 2026-08-31).
                            let widths = fmt_log2_count(log2_view_widths);
                            let octaves = log2_view_widths.max(0.0).ceil();
                            if log2_view_widths < 12.0 {
                                tr!(
                                    app_feature_just_outside,
                                    feature = shown.as_str(),
                                    widths = widths,
                                    octaves = octaves
                                )
                            } else {
                                tr!(
                                    app_feature_far,
                                    feature = shown.as_str(),
                                    widths = widths,
                                    octaves = octaves
                                )
                            }
                        }
                        Some(fractadyne_core::MisiurewiczMiss::NotPreperiodic { residual }) => tr!(
                            app_feature_not_preperiodic,
                            feature = shown.as_str(),
                            residual = format!("{residual:.1e}")
                        ),
                        Some(fractadyne_core::MisiurewiczMiss::NotConverged)
                        | Some(fractadyne_core::MisiurewiczMiss::Cancelled)
                        | None => {
                            tr!(app_feature_not_converged, feature = shown.as_str())
                        }
                        Some(fractadyne_core::MisiurewiczMiss::BadRequest) => {
                            tr!(app_feature_bad_request)
                        }
                    },
                };
                crate::diag::log_line("view", &format!("feature: no result — {why}"));
                // ⛔**A failure has to reach whoever asked.** The dialog has a message line; a key
                // press has only the toast, and writing into `goto.msg` for a dialog nobody opened
                // is how "M does nothing, no error message" happened.
                if solve.from_dialog {
                    self.goto.msg = Some(why);
                } else {
                    self.set_toast(why, ctx);
                }
            }
        }
    }
}
