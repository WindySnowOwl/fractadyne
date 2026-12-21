//! Building a frame's parameters: the small per-frame `*_for` helpers, `bp_finish_params`, `build_params` and `build_params_drawing`.

use super::*;

impl FractadyneApp {
    /// [`Self::build_params_drawing`], which see, of the custom formula the view draws. With
    /// `VALUE_REFRESH` on, that can be other than the one set (`value_refresh`): it is `self.custom`
    /// while the frame is built, and at no other time.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build_params(
        &mut self,
        center_bf: [fractadyne_core::BigFloat; 2],
        center: (f64, f64),
        span: (fractadyne_core::FloatExp, fractadyne_core::FloatExp),
        magnification: f64,
        log2mag: f64,
        fractal: FractalKind,
        julia: bool,
        eff_iter: u32,
        interacting: bool,
        aa_target: u32,
        resolution: [u32; 2],
        view_id: u32,
        reproject: Option<[f32; 2]>,
    ) -> MandelbrotParams {
        let v = (view_id as usize).min(1);
        // Stage 3's limits (`value_refresh::Limits`): what has come of this view's value passes. A still
        // view ends the cut-out, one that settles too (below): a value pass there may take long.
        self.value_times(v, interacting);
        if !self.perf.value_refresh {
            return self.build_params_drawing(
                center_bf, center, span, magnification, log2mag, fractal, julia, eff_iter, interacting, aa_target,
                resolution, view_id, reproject,
            );
        }
        self.perf.values_set[v] = self.custom_key_for(fractal);
        let drawing = self.choose_drawn(fractal, julia, magnification, interacting, v);
        let refresh = self.perf.pin[v].as_ref().map(|p| (p.started_frame, p.values));
        let set = std::mem::replace(&mut self.custom, drawing);
        self.drop_refs_of_other_values(v);
        // ⭐Stage 3 at the stop (`Limits::settling`): until a picture of the values the view stopped at
        // is up, its frames are planned as a moving view's (one sample a pixel), so a value refresh
        // draws them small first, and the walk at rest then holds that picture, not the drag's first.
        let settling = self.value_settling(v, fractal, julia, magnification, interacting);
        let (moving, aa) = if settling { (true, 1) } else { (interacting, aa_target) };
        let params = self.build_params_drawing(
            center_bf, center, span, magnification, log2mag, fractal, julia, eff_iter, moving, aa, resolution, view_id,
            reproject,
        );
        let drawn = self.custom_key_for(fractal);
        self.custom = set;
        // A refresh of the values drawn that ended, and not on the screen (`Progress::ended_unshown`).
        // ⛔One of other values, which `must_stop` ended, is not one of these.
        if let Some((started, own)) = refresh.filter(|&(_, own)| own == drawn) {
            let running = self.perf.pin[v].as_ref().is_some_and(|p| p.started_frame == started);
            if !running && self.ref_cache[v].shown_values != Some(own) {
                self.drawn[v].ended_unshown = true;
            }
        }
        params
    }

    /// Build the GPU params for one fractal view, computing the perturbation
    /// reference (deep Mandelbrot) or selecting the direct df32 path. Shared by the
    /// single view and both panels of the dual view. Of `self.custom`, as [`Self::build_params`] has
    /// it, where it is a custom formula's.
    #[allow(clippy::too_many_arguments)]
    fn build_params_drawing(
        &mut self,
        center_bf: [fractadyne_core::BigFloat; 2],
        center: (f64, f64),
        span: (fractadyne_core::FloatExp, fractadyne_core::FloatExp),
        magnification: f64,
        log2mag: f64,
        fractal: FractalKind,
        julia: bool,
        eff_iter: u32,
        interacting: bool,
        // Anti-alias supersampling target for this frame (1 while moving; ramps up on settle via the
        // caller's progressive-settle stages). Clamped to the GPU texture limit below.
        aa_target: u32,
        resolution: [u32; 2],
        view_id: u32,
        // Some(uv_offset) → pan reprojection: reuse the cached orbit + frozen iteration texture
        // and translate it in the color pass (no bignum recompute, no re-iterate). Only honored
        // at deep zoom (mode ≠ 1) once a reference exists for this view.
        reproject: Option<[f32; 2]>,
    ) -> MandelbrotParams {
        // ---- pinned refresh, pre-step (option C, design/mode2-chunking.md §10-§11) ----
        // While a chunked refresh is PINNED, this frame renders the pinned view — the view
        // parameters are shadowed below, so every derivation downstream (offsets, SA/BLA gating,
        // step math) is exactly what it would be if the user sat at the pinned view — while the
        // display keeps serving the hold snapshot under a transform that tracks the LIVE view.
        // The pin's verdict runs FIRST, on the live inputs: `Adopt` must land before `reuse_hold`
        // reads `frozen_l2`, and only `Continue` licenses the shadowing.
        let vsub = (view_id as usize).min(1);
        // The custom formula's values this frame draws, whatever a pin began with (`value_refresh`).
        let values_now = self.custom_key_for(fractal);
        // The pane's rotation (a pin frame's is the pin's: see the shadowing below).
        let view_rot = if view_id == 1 { self.julia_viewport.rotation } else { self.viewport.rotation };
        // The panel-size PARAM, saved before `resolution` is rebound downstream: the pin captures
        // it, and any change abandons (a resize re-scales everything derived from it).
        let panel_res = resolution;
        // ⭐THE ONE PLACE a frame's resolution is made (`frame_plan::Resolution`, B7): from here on it
        // is changed only by `Resolution::scaled`, or replaced by the one a pin or a grid was formed
        // at — and the walk's identity takes nothing else.
        let resolution = Resolution::panel(resolution);
        // Live-view values the display transform needs on pin frames (after the shadowing, the
        // locals describe the pinned view). The delta_exp/mantissa/precision trio is derived from
        // the LIVE span so the hold transform's offsets stay O(1) at any depth.
        let live_l2 = log2mag;
        let (live_de, live_smx, live_smy, live_prec) = {
            let de = if span.0.m == 0.0 { 0 } else { span.0.log2().floor() as i32 };
            let s = -(de as f64);
            (
                de,
                span.0.mul_pow2(s).to_f64(),
                span.1.mul_pow2(s).to_f64(),
                fractadyne_core::precision_for_octaves(log2mag.max(0.0).ceil() as u64),
            )
        };
        // U39: did the view just JUMP in — a sudden step from rest, not a glide at any speed
        // (`frame_plan::is_jump_in`)? Then the held frame stands across a jump until a new one is
        // latched, and only then may its magnification be clamped (`frame_plan::hold_jump_next`).
        // On the LIVE view, before a pin shadows it; once per frame (a tiled settle can build twice,
        // and a repeat call's zero step would make the next glide step look sudden).
        if self.perf.hold_seen_frame[vsub] != self.perf.frame_idx {
            self.perf.hold_seen_frame[vsub] = self.perf.frame_idx;
            let d_l2 = log2mag - self.perf.hold_l2_last[vsub];
            let jumped_in = crate::render::frame_plan::is_jump_in(d_l2, self.perf.hold_step_last[vsub]);
            self.perf.hold_l2_last[vsub] = log2mag;
            self.perf.hold_step_last[vsub] = d_l2.abs();
            self.perf.hold_jump[vsub] =
                crate::render::frame_plan::hold_jump_next(self.perf.hold_jump[vsub], jumped_in, false);
        }
        let mut pin_frame = false;
        if self.perf.pin[vsub].is_some() {
            // A worker frame on screen shows the live view at least as well as this pin's frame
            // could (`motion_worker::frame_quality`; their ranking holds for the rest of a dive):
            // the pin's work can never reach the screen.
            // ⛔Not in the autopilot's STEPPED dive while the worker frame is too far back for it.
            // Between its jumps the view stands still, so the worker renders nothing new (it runs
            // only while the view moves), and the frame the stepped dive waits for — one within an
            // octave of its depth (`autopilot::step_frame_ready`) — can then only come from the pin.
            // A full-resolution worker frame two octaves back still out-ranks a 145-px pin at the
            // new depth, so every pin was stopped and the dive waited forever (2026-11-01, the
            // user's dive at 2^1034 and the replay at 2^1032; worker off, the same replay reached
            // its 1e319x limit). A worker frame the dive can step on still stops the pin.
            let stepping_dive = vsub == 0
                && self.autopilot.active
                && self.autopilot.stepping
                && !crate::autopilot::step_frame_ready(log2mag, self.ref_cache[vsub].frozen_l2);
            let superseded = !stepping_dive && self.perf.pin[vsub].as_ref().is_some_and(|p| {
                let rc = &self.ref_cache[vsub];
                let pin_res = ((p.resolution[0] * p.ss.max(1)) as f64 / p.panel[0].max(1) as f64).log2();
                rc.frozen_by_worker
                    && crate::motion_worker::frame_quality(rc.frozen_res, rc.frozen_l2, log2mag)
                        >= crate::motion_worker::frame_quality(pin_res, p.log2mag, log2mag)
            });
            // ⛔Before everything that could go on with it, show it or run its next set: a pass on other
            // values than its own would mix two pictures (`value_refresh`).
            let other_values = self.perf.pin[vsub]
                .as_ref()
                .is_some_and(|p| value_refresh::must_stop(self.perf.value_refresh, p.values, values_now));
            // ⭐A VALUE REFRESH (stage 3) stops when its pass in flight runs past the pin gate's wait,
            // where the gate would let the next out behind it, and once value refreshes are cut out
            // (`value_refresh` limits 1 and 3). The old picture stays.
            let limited = self.perf.pin[vsub].as_ref().is_some_and(|p| p.value) && {
                let age = crate::app_micros().saturating_sub(self.perf.pin_dispatch_at[vsub]);
                let wait = pin_gate_timeout_us(
                    self.perf.pin_reg_pending[vsub] == 0,
                    self.perf.last_dt_ms,
                    crate::tunables::cost().pin_timeout_scaled == 1,
                );
                let late = value_refresh::is_late(self.perf.pin_inflight[vsub], age, wait);
                let lim = &mut self.perf.value_limits[vsub];
                if late && !lim.late {
                    (lim.late, lim.cut_out) = (true, true);
                    crate::diag::log_line(
                        "render",
                        &format!(
                            "value refresh v{vsub}: its pass is still running after {:.0} ms (the pin gate waits {:.0} ms): \
                             stopped, and none starts until it has finished and the view has been still",
                            age as f64 / 1000.0,
                            wait as f64 / 1000.0,
                        ),
                    );
                }
                lim.late || lim.cut_out
            };
            // Stage 3: a worker frame on screen ends only a pin of the values it shows (`supersedes_values`).
            let shown = self.ref_cache[vsub].shown_values;
            let superseded = superseded
                && self.perf.pin[vsub].as_ref().is_some_and(|p| {
                    crate::motion_worker::supersedes_values(self.perf.value_motion, shown, p.values)
                });
            let verdict = if limited {
                PinVerdict::Stop(PinStop::Limit)
            } else if other_values {
                PinVerdict::Stop(PinStop::Values)
            } else if superseded {
                self.perf.live_stats[vsub].superseded += 1;
                PinVerdict::Stop(PinStop::Superseded)
            } else {
                let pin = self.perf.pin[vsub].as_ref().unwrap();
                // Pan drift in LIVE view-spans. The shared exponent cancels in the ratio, and the
                // live values keep both mantissas O(1), so this is depth-safe.
                let pan_spans = if interacting {
                    let dx = fractadyne_core::ref_offset_mantissa(
                        &center_bf[0], &pin.center_bf[0], live_de, live_prec,
                    ) / live_smx;
                    let dy = fractadyne_core::ref_offset_mantissa(
                        &center_bf[1], &pin.center_bf[1], live_de, live_prec,
                    ) / live_smy;
                    dx.abs().max(dy.abs())
                } else {
                    0.0 // the verdict stops on `interacting` before this can matter
                };
                let rc = &self.ref_cache[vsub];
                // The pin's render is tagged with the frame it started on (every pass carries
                // that tag to the GPU), so the content readings that come back can be matched to
                // it — see `ContentTrack`.
                let ct = &self.perf.content[vsub];
                let tag = pin.started_frame;
                // The autopilot holds its last valid frame rather than adopt a mostly-interior one
                // its cut-off reference made (`clamped_blackout`): such a pin finishes as blank.
                let blackout = vsub == 0
                    && self.autopilot.active
                    && ct.reading_for(tag).is_some_and(|r| clamped_blackout(pin.clamped, r.escaped, r.px));
                let past_range_top = self.perf.norm_range[vsub].is_some_and(|(_, hi)| {
                    hi > 0.0
                        && self.perf.chunk_cursor[vsub] as f64
                            >= hi as f64 * crate::tunables::RANGE_TOP_MARGIN
                });
                pin_verdict(
                    pin,
                    &PinInputs {
                        interacting,
                        caller_reproject: reproject.is_some(),
                        drift_oct: (log2mag - pin.log2mag).abs(),
                        pan_spans,
                        orbit_id: rc.orbit_id,
                        orbit_len: rc.orbit_len,
                        same_point: rc.ref_pt == pin.ref_pt,
                        panel: panel_res,
                        frame_idx: self.perf.frame_idx,
                        cursor: self.perf.chunk_cursor[vsub],
                        // A value refresh at the stop ends once its picture has converged.
                        policy: value_refresh::pin_policy(
                            pin.value,
                            self.perf.value_limits[vsub].settle_from != 0,
                            self.refresh_policy(),
                        ),
                        detail: ct.detail_for(tag).map(|d| d && !blackout),
                        reading_final: ct.reading_final_for(tag, pin.gpu_iter),
                        converged: ct.converged_for(tag),
                        past_range_top,
                        turn_deg: fractadyne_core::wrap_rotation(view_rot - pin.rotation).abs(),
                    },
                )
            };
            let (rc_orbit_id, rc_orbit_len) =
                (self.ref_cache[vsub].orbit_id, self.ref_cache[vsub].orbit_len);
            match verdict {
                PinVerdict::Adopt | PinVerdict::AdoptConverged => {
                    let pin = self.perf.pin[vsub].take().unwrap();
                    let converged = verdict == PinVerdict::AdoptConverged;
                    if converged {
                        self.perf.adopt_converged[vsub] =
                            self.perf.adopt_converged[vsub].wrapping_add(1);
                    }
                    self.perf.content[vsub].note_adopt(crate::app_micros());
                    // Feed the refresh-resolution feedback: how long this pin took at its
                    // resolution is the measurement the next refresh is sized from.
                    self.perf.pin_frames_last[vsub] =
                        self.perf.frame_idx.saturating_sub(pin.started_frame).max(1);
                    self.perf.pin_res_last[vsub] =
                        (pin.resolution[0] as f64 / pin.panel[0].max(1) as f64).clamp(0.05, 1.0);
                    // ADOPT-ON-COMPLETION: the last pass landed, so the live G-buffer holds a
                    // COMPLETE render of the pinned view. Latch it as the frozen frame — the
                    // write every pin frame deferred — and let this frame proceed live: small
                    // drift → `reuse_hold` reprojects the new texture (the reveal, through the
                    // ordinary freeze path — a proven drop, not a new gate); large drift → the
                    // next pin starts this same frame, snapshotting the fresh texture.
                    self.ref_cache[vsub].shown_values = Some(pin.values);
                    self.perf.texture_value_pic[vsub] = pin.value;
                    self.ref_cache[vsub].frozen_center = Some(pin.center_bf.clone());
                    self.ref_cache[vsub].frozen_l2 = pin.log2mag;
                    self.ref_cache[vsub].frozen_rot = pin.rotation;
                    self.ref_cache[vsub].direct_view = None;
                    self.ref_cache[vsub].frozen_upp_l2 = pin.upp_l2;
                    self.ref_cache[vsub].frozen_at = Some(Instant::now());
                    self.ref_cache[vsub].frozen_frame = pin.started_frame;
                    self.ref_cache[vsub].frozen_res =
                        ((pin.resolution[0] * pin.ss.max(1)) as f64 / pin.panel[0].max(1) as f64).log2();
                    self.ref_cache[vsub].frozen_by_worker = false;
                    self.ref_cache[vsub].local_l2 = pin.log2mag;
                    self.ref_cache[vsub].local_at = Some(Instant::now());
                    self.perf.chunk_dirty[vsub] = false;
                    // The pin's walk was USED — a converged adoption stops short of its end on
                    // purpose — so the walk the next frame starts does not count it as lost (A4).
                    self.perf.chunk_walk_end[vsub] = 0;
                    // A new held frame: no jump stands between it and the view it was rendered at.
                    self.perf.hold_jump[vsub] = false;
                    self.perf.adopt_complete[vsub] =
                        self.perf.adopt_complete[vsub].wrapping_add(1);
                    bl::emit(vsub, bl::Kind::PinAdopt, 0, 0, (live_l2 - pin.log2mag).abs() as f32);
                    // A SPLIT's texture is complete by construction — every pixel ran the whole
                    // ask in its set's pass — so it is verified as a single live pass is, and the
                    // next split may snapshot it this same frame.
                    if pin.split > 1 {
                        let ct = &mut self.perf.content[vsub];
                        ct.live_tag = pin.started_frame;
                        ct.live_complete = true;
                        if crate::diag::trace_on("live") {
                            crate::diag::trace(
                                "live",
                                format!(
                                    "split v={vsub} f={} adopt {} passes from f{} lag_oct={:.2}",
                                    self.perf.frame_idx,
                                    pin.split,
                                    pin.started_frame,
                                    (live_l2 - pin.log2mag).abs(),
                                ),
                            );
                        }
                    }
                    if crate::diag::trace_on("tile") {
                        let ct = &self.perf.content[vsub];
                        crate::diag::trace(
                            "tile",
                            format!(
                                "pin-adopt v={vsub} f={} ask={} cur={} lag_oct={:.2} mode={} \
                                 escaped={} period={:.2}s",
                                self.perf.frame_idx,
                                pin.gpu_iter,
                                self.perf.chunk_cursor[vsub],
                                (live_l2 - pin.log2mag).abs(),
                                if converged { "converged" } else { "full" },
                                ct.last.map_or("-".to_string(), |r| format!(
                                    "{}/{}",
                                    r.escaped, r.px
                                )),
                                ct.refresh_period_s,
                            ),
                        );
                    }
                }
                PinVerdict::Stop(reason) => {
                    if reason == PinStop::Superseded {
                        self.perf.pin_superseded_pending[vsub] = true;
                    }
                    if reason == PinStop::Blank {
                        self.perf.content[vsub].blank_walks =
                            self.perf.content[vsub].blank_walks.saturating_add(1);
                        self.perf.blank_walks_total[vsub] =
                            self.perf.blank_walks_total[vsub].wrapping_add(1);
                        // Stage 3 at the stop: a value refresh's blank is its values' picture, and the
                        // walk at rest draws it (`value_refresh::Limits::ended_blank`).
                        let blank_values = self.perf.pin[vsub].as_ref().filter(|p| p.value).map(|p| p.values);
                        if let Some(values) = blank_values {
                            self.perf.value_limits[vsub].ended_blank(values);
                        }
                    }
                    // A pin the view outran (drift / age) is the strongest "too slow at this
                    // resolution" reading there is; other abandons say nothing about cost.
                    if matches!(reason, PinStop::Drift | PinStop::Age) {
                        if let Some(p) = self.perf.pin[vsub].as_ref() {
                            self.perf.pin_frames_last[vsub] =
                                self.perf.frame_idx.saturating_sub(p.started_frame).max(1);
                            self.perf.pin_res_last[vsub] =
                                (p.resolution[0] as f64 / p.panel[0].max(1) as f64).clamp(0.05, 1.0);
                        }
                    }
                    let why = match reason {
                        PinStop::Drift | PinStop::Pan | PinStop::Turn => bl::Abandon::Drift,
                        PinStop::Age => bl::Abandon::Age,
                        PinStop::Superseded => bl::Abandon::Superseded,
                        PinStop::Orbit | PinStop::Panel | PinStop::Values => bl::Abandon::Rekeyed,
                        _ => bl::Abandon::Other,
                    };
                    bl::emit(vsub, bl::Kind::PinAbandon, why as u32, 0, 0.0);
                    self.perf.pin[vsub] = None;
                    // The dirty residue survives most abandons (the texture still diverges from
                    // the frozen bookkeeping, and the display must keep serving the snapshot
                    // until something complete lands) — except at the settle edge, where the
                    // settled path recomposes and its progressive partials are the accepted
                    // settled UX.
                    if reason == PinStop::Settled {
                        self.perf.chunk_dirty[vsub] = false;
                    }
                    if crate::diag::trace_on("tile") {
                        crate::diag::trace(
                            "tile",
                            format!(
                                "pin-abandon v={vsub} f={} reason={reason:?} cur={} ask={}",
                                self.perf.frame_idx,
                                self.perf.chunk_cursor[vsub],
                                self.perf.chunk_sig[vsub].ask()
                            ),
                        );
                    }
                }
                PinVerdict::Continue => {
                    pin_frame = true;
                    // A walk past its ask waits only for its last pass's reading.
                    if let Some(p) = self.perf.pin[vsub].as_ref() {
                        if p.split <= 1 && self.perf.chunk_cursor[vsub] >= p.gpu_iter {
                            bl::emit(vsub, bl::Kind::PinVerify, 0, 0, 0.0);
                        }
                    }
                    // A same-point extension was admitted (see `pin_verdict`): re-key the pin to
                    // the reference now installed, so the next frame compares against it rather
                    // than re-deriving the exemption, and so a LATER change is judged against the
                    // orbit the passes are actually running on.
                    if let Some(p) = self.perf.pin[vsub].as_mut() {
                        if p.orbit_id != rc_orbit_id || p.orbit_len != rc_orbit_len {
                            if crate::diag::trace_on("tile") {
                                crate::diag::trace(
                                    "tile",
                                    format!(
                                        "pin-rekey v={vsub} f={} orbit {}→{} len {}→{} (same point, resumed)",
                                        self.perf.frame_idx, p.orbit_id, rc_orbit_id, p.orbit_len, rc_orbit_len
                                    ),
                                );
                            }
                            p.orbit_id = rc_orbit_id;
                            p.orbit_len = rc_orbit_len;
                        }
                    }
                }
            }
        }
        // A reference build parked behind the pin that just ended lands now, before this frame's
        // freeze verdict and any new pin, so both see the fresh reference.
        self.flush_deferred_install(vsub);
        // The live center survives only on pin frames (the hold transform needs it); everything
        // else the transform needs was derived above.
        let live_center_bf = if pin_frame { Some(center_bf.clone()) } else { None };
        let (center_bf, center, span, magnification, log2mag, eff_iter, aa_target, pin_geom) =
            if pin_frame {
                let p = self.perf.pin[vsub].as_ref().unwrap();
                (
                    p.center_bf.clone(),
                    p.center,
                    p.span,
                    p.magnification,
                    p.log2mag,
                    p.eff_iter,
                    1,
                    Some((p.resolution, p.ss, p.gpu_iter)),
                )
            } else {
                (center_bf, center, span, magnification, log2mag, eff_iter, aa_target, None)
            };
        // …and its angle (design/view-rotation.md R4b): a pin's passes resume at the angle it
        // started at while the view turns on, and the display turns the held frame to the view
        // (`uv_turn`). Before every identity below (`pos_sig`, `settings_hash`), so a turn leaves
        // the walk's signature alone.
        let view_rot = match self.perf.pin[vsub].as_ref() {
            Some(p) if pin_frame => p.rotation,
            _ => view_rot,
        };
        let rot_bits = fractadyne_core::rotation_bits(view_rot);
        // The SCREEN's palette: a palette picker's hover preview shows here, never in an export.
        let (lut, lut_smooth) = self.view_lut();
        let (cx, cy) = center;
        // Extended-range scale → shared base-2 exponent + O(1) span mantissas, so nothing
        // underflows/overflows past ~1e308× (the per-pixel δ stays O(1); the GPU re-applies
        // the exponent). `span.0`/`span.1` are FloatExp, valid at any depth.
        let delta_exp = if span.0.m == 0.0 { 0 } else { span.0.log2().floor() as i32 };
        let sm = -(delta_exp as f64);
        let span_mantissa =
            fractadyne_core::SpanMantissa::new(span.0.mul_pow2(sm).to_f64(), span.1.mul_pow2(sm).to_f64());

        // ⭐What one of this frame's steps costs in plain steps (the live half of the trap windows,
        // 2026-12-08): 1 unless it measures an orbit trap. Every pixel count the budget prices below
        // is this many times the pixels (`priced_px`); the iteration ask and the geometry are not.
        let pw = held_price(
            self.perf.price_w[(view_id as usize).min(1)],
            self.trap_price(
                self.live_render_mode(fractal, julia, magnification),
                center,
                span,
                julia,
                eff_iter,
            ),
        );
        let BudgetPlan { px, is_pert, budget, iter_cap, gpu_iter } = self.bp_frame_budget(
            center,
            magnification,
            log2mag,
            fractal,
            julia,
            eff_iter,
            interacting,
            resolution.get(),
            view_id,
        );
        // A pinned refresh renders the ASK captured at pin time: every pass of one progression
        // must target the same count (the resume contract). The inputs above are all pinned or
        // interaction-stable, so this usually re-derives the same number — forcing it turns that
        // argument into a guarantee.
        let gpu_iter = match pin_geom {
            Some((_, _, iter)) => iter,
            None => gpu_iter,
        };
        // Build the reference orbit a bit longer than the pixels need (`zoom_iter_cap` grows 256
        // iters/octave). The spare length lets one reference serve ~32 more octaves of zoom before
        // its orbit is too short — so a continuous dive doesn't rebuild the (slow, bignum) orbit
        // every single octave. Pixels still only iterate to `gpu_iter`; the tail is pure headroom.
        //
        // SETTLED builds target the full appetite (`eff_iter`), not the boost-paced `gpu_iter`.
        // At a partial-CLAMPED view the two deadlock otherwise: pixels are clamped to the short
        // orbit, so the armed counter never matches the boosted budget, every reading is discarded
        // as stale, the boost freezes, and the reference ask (boost-driven) can never grow past
        // the clamp — the 2.6e72× spar sat at a 167k clamp under a 1M appetite forever. The orbit
        // build stops at escape anyway, so the bigger target only lengthens genuinely
        // long-escaping references (bounded by the device cap and the install freeze guard).
        let ref_build_iter = if interacting { gpu_iter } else { gpu_iter.max(eff_iter) }
            .saturating_add(32 * 256)
            .min(iter_cap);
        // The MOVING frame's scale (W4, design/live-render-robustness.md §5.3): the work budget's
        // bound, the rate-aware refresh cap, the measured AIMD and the visible-frame ladder, in
        // `frame_plan`, which owns every writer of a frame's resolution and scale. `motion_scale` is
        // the scale before the ladder (a live refresh's), `res_scale` after it.
        let crate::render::frame_plan::MovingScale {
            motion_scale,
            res_scale,
        } = self.bp_moving_scale(
            priced_px(px, pw),
            gpu_iter,
            budget,
            interacting,
            pin_frame,
            view_id,
            fractal,
            julia,
            magnification,
            is_pert,
            resolution,
            pw,
        );
        // REUSE-FIRST ZOOM hold decision (used by BOTH the native-res gate here and the freeze
        // trigger below — they must agree). While interacting, hold + reproject the last good frame
        // (scaled to follow the zoom) instead of re-iterating. Once the held frame has been magnified
        // past REFRESH_OCTAVES, take ONE real (res-scaled) frame to refresh detail at the new depth —
        // otherwise a continuous zoom keeps upsampling the frozen texture into ever-larger blocks
        // until it settles. `frozen_l2 − log2mag` = octaves zoomed since the held frame was rendered;
        // a real frame resets it (updates `frozen_l2` below).
        //
        // This now applies to floatexp (mode 2, >~1e28×) as well as df32 (mode 0). It used to hold
        // floatexp THROUGHOUT — a fast dive past ~1e28× went increasingly blocky until you stopped to
        // let it settle — because a floatexp refresh could trigger a multi-second bignum reference
        // rebuild. It no longer can: the reference/BLA build is off-thread (v0.1.57 orbit REUSE cut it
        // ~20×), and the refresh frame itself is only a cheap res-scaled + TDR-bounded GPU iterate. If
        // the reference is still too short for the new depth, the `depth_lag` gate below holds/
        // reprojects instead — so a refresh never renders on a too-short reference (the old ~5 s-spin
        // hazard). Net: floatexp streams real detail every REFRESH_OCTAVES of a continuous dive.
        // Time floor on the hold: the octave gate alone starves a SLOW deep dive of real frames —
        // an ease-out tour decelerating through ~2 oct/s drops below ~4 real updates/s (0.5 oct
        // apart in ZOOM is seconds apart in TIME), which reads as visible stepping ("jerkiness
        // from ~e590", onset tracking the RATE, not the depth). Refresh whenever the held frame is
        // older than this, even if it hasn't drifted an octave yet; a fast dive still refreshes on
        // the octave gate first. Real refresh frames are res-scaled + TDR-bounded, so ~7/s is
        // affordable at any depth the live view reaches.
        // …but the time floor only applies once the view has actually ZOOMED since the held frame.
        // Zoom is measured on units-per-pixel (`zoom_drift`), NOT on `log2mag` — magnification
        // follows the window height, so a WINDOW RESIZE drifts `frozen_drift` without any zoom.
        // Before this gate the floor forced a full deep re-iterate on every resize tick (a resize
        // interacts, and a settled frame is always "old"); those slow presents let the OS
        // compositor stretch the stale frame — the "briefly squashed" resize. With zero zoom the
        // hold's reproject path serves the frame aspect-fit and cheap (the pre-floor behavior);
        // the `frozen_drift < REFRESH_OCTAVES` gate still forces a real frame on a BIG resize.
        // ⭐On THIS DEVICE's refresh clock (`local_l2`, `local_at`): a worker frame on screen
        // (`motion_worker`) does not postpone the window's own next refresh, so the two interleave.
        let upp_l2 = span.0.log2() - (resolution[0].max(1) as f64).log2();
        let vc = &self.ref_cache[view_id as usize];
        let frozen_drift = (vc.local_l2 - log2mag).abs();
        let zoom_drift = (vc.frozen_upp_l2 - upp_l2).abs();
        let frozen_fresh = vc
            .local_at
            .is_none_or(|t| t.elapsed().as_secs_f64() < REFRESH_MAX_SECS);
        // How well a frame from the second GPU on screen shows this view
        // (`motion_worker::frame_quality`); `None` when the frame on screen is this device's, or old.
        let worker_q = (vc.frozen_by_worker && vc.frozen_at.is_some_and(|t| t.elapsed().as_secs_f64() < REFRESH_MAX_SECS))
            .then(|| crate::motion_worker::frame_quality(vc.frozen_res, vc.frozen_l2, log2mag));
        // ⭐⭐LIVE REFRESH (see `live_refresh_verdict`): a moving df32 frame whose whole refresh this
        // view has MEASURED as cheap renders in one pass and is shown live — no reuse hold below,
        // and no forced chunking at `chunk_over` — exactly as a direct-mode frame is. Sized at this
        // frame's own nominal steps (moving frames run at ss 1), at the resolution the motion scale
        // will give it, fitted under the calibrated dispatch ceiling. df32 only: the shallow
        // perturbation mode, and one with a ceiling to keep (floatexp has none — `calibration`).
        let live_mode = self.live_render_mode(fractal, julia, magnification);
        // Not a frame with a trap (`pw` above 1): its moving refreshes walk in passes, sized at the
        // trap's price, rather than going out as one pass the calibration's ceiling prices plain.
        let (live_verdict, live_cap, live_probe_cap) = if interacting
            && live_mode == RenderMode::Df32Pert
            && !pin_frame
            && crate::tunables::cost().live_refresh == 1
            && pw <= 1.0
        {
            let lr = (view_id as usize).min(1);
            let [w, h] = if motion_scale < 1.0 {
                resolution.scaled(motion_scale).get()
            } else {
                resolution.get()
            };
            let px = (w as u64) * (h as u64);
            let nominal = px * gpu_iter.max(1) as u64;
            // The one bound nothing learned may raise, and the explicit-count backstop beside it,
            // exactly as `tdr_steps` applies them below. No ceiling (switched off) = no live frame.
            let cap = crate::calibration::ceiling_for(live_mode, fractal, px).map(|c| {
                if self.render_cfg.auto_iter {
                    c
                } else {
                    c.min(crate::tunables::cost().explicit_steps_ceil)
                }
            });
            match cap.filter(|&c| live_fit(nominal, c, crate::tunables::LIVE_MIN_SCALE).is_some()) {
                None => {
                    self.note_live_no(lr, LiveNo::OverCeiling, || {
                        format!("{nominal} nominal steps against the ceiling {cap:?}")
                    });
                    (LiveRefresh::No, 0, 0)
                }
                Some(cap) => {
                    let frame = self.perf.frame_idx;
                    // An unpriced probe fits a `TDR_BOOTSTRAP_MS` share of the ceiling at the
                    // probe's own size, which the calibration bounds at that many ms even
                    // all-interior — NOT the learned budget, which a mode switch resets to the opening
                    // guess (once the 4e6 floor: a 29×22 probe; `calibration::opening` now sizes that
                    // guess by this same share). Only a CONVERGED budget of this mode can lower it,
                    // on a card slower than its calibration: its share of the same target.
                    let share = crate::tunables::cost().tdr_bootstrap_ms / crate::calibration::TARGET_MS;
                    let boot_px = (cap as f64 * share / gpu_iter.max(1) as f64) as u64;
                    let boot = crate::calibration::ceiling_for(live_mode, fractal, boot_px.max(1))
                        .map_or(0, |c| (c as f64 * share) as u64);
                    let learned = if self.perf.budget_mode[lr] == live_mode.to_u32() && self.perf.fe_budget_ok[lr] { (self.perf.fe_budget[lr] as f64 * share) as u64 } else { u64::MAX };
                    // ⭐…or, larger, the bound this view's own passes already dispatch at (the last
                    // dispatch's `tdr_steps` in this mode): a probe that size risks nothing the walk
                    // does not. The share alone stopped fitting on the RX 6800 XT past ~3.3k
                    // iterations at 1280×735 — below its 524k-px knee a dispatch costs its
                    // iterations over the knee's pixels, so shrinking a probe stops helping — and
                    // df32 starts at ~5k: not one live frame in a whole glide (PLUTO, 0.3.0-beta.3),
                    // and the trace printed nothing.
                    let walk = if self.perf.budget_mode[lr] == live_mode.to_u32() {
                        probe_walk_bound(self.perf.frozen_budget[lr], gpu_iter, crate::calibration::knee_px())
                    } else {
                        0
                    };
                    let probe_cap = boot.min(learned).max(walk).min(cap);
                    // No probe without GPU timestamps to price it (it could never pay off), and
                    // each one that has not priced the view doubles the wait for the next.
                    let probe_after = if self.perf.ts_supported && !self.perf.wall_fallback {
                        self.perf.live_probe_after[lr]
                    } else {
                        u64::MAX
                    };
                    let fitted = nominal.min(cap);
                    let area = fitted as f64 / nominal.max(1) as f64;
                    let ask = LiveAsk {
                        now: crate::PriceView {
                            mode: live_mode as u32,
                            nav: self.perf.nav_epoch,
                            l2: log2mag,
                            // At the size it renders: fitted under the ceiling with the steps.
                            px: (px as f64 * area) as u64,
                        },
                        steps: fitted,
                        frame,
                        probe_after,
                        probe_cap,
                        fit: area.sqrt(),
                        prefer_detail: self.prefer_detail_effective(),
                        can_split: self.ref_cache[view_id as usize].frozen_center.is_some(),
                        knee_px: crate::calibration::knee_px(),
                    };
                    let (verdict, pred, scale) = live_refresh_verdict(self.perf.refresh_price[lr], &ask);
                    // What the shrink below fits a priced frame (or a split) to: the ceiling, or
                    // under it the smoothness scale's share.
                    let cap = (fitted as f64 * scale * scale) as u64;
                    match verdict {
                        LiveRefresh::Probe | LiveRefresh::Reprobe(_) => {
                            // One refresh — its own timer (`MandelbrotParams::live_timing`) is idle
                            // after a stretch with no live frame, so it comes back priced — then
                            // a wait that doubles with each probe since the last priced frame.
                            let misses = self.perf.live_probe_misses[lr].min(5);
                            self.perf.live_probe_misses[lr] += 1;
                            self.perf.live_probe_after[lr] =
                                frame + (crate::tunables::LIVE_PROBE_WAIT_FRAMES << misses);
                        }
                        LiveRefresh::Priced | LiveRefresh::Split(_) => {
                            self.perf.live_probe_misses[lr] = 0;
                        }
                        LiveRefresh::No => {
                            let why = live_no_reason(self.perf.refresh_price[lr], &ask);
                            self.note_live_no(lr, why, || {
                                format!(
                                    "steps={} of {nominal} pred_ms={pred:.2} probe_cap={probe_cap} \
                                     probe_after={}",
                                    ask.steps,
                                    if ask.probe_after == u64::MAX { -1 } else { ask.probe_after as i64 },
                                )
                            });
                        }
                    }
                    if verdict != LiveRefresh::No {
                        self.perf.live_no[lr] = 0;
                    }
                    if crate::diag::trace_on("live") && verdict != LiveRefresh::No {
                        crate::diag::trace(
                            "live",
                            format!(
                                "live-refresh v={lr} f={frame} {verdict:?} steps={} of {nominal} \
                                 pred_ms={pred:.2} scale={scale:.3} price_mode={:?} \
                                 probe_cap={probe_cap}",
                                ask.steps,
                                self.perf.refresh_price[lr].map(|p| p.at.mode),
                            ),
                        );
                    }
                    (verdict, cap, probe_cap)
                }
            }
        } else {
            // Not asked. A pin frame keeps the reason (a walk between two frames that stayed off
            // live is not news); anything else re-arms it for the next glide.
            if !pin_frame {
                self.perf.live_no[(view_id as usize).min(1)] = 0;
            }
            (LiveRefresh::No, 0, 0)
        };
        // A SPLIT refresh's pass this frame, `[passes, this pass]`: the next set of a split pin in
        // progress (its view shadows this frame's, as any pin's does), or the first set of one this
        // verdict starts (the pin itself is created at the commit point below, like a walk's).
        let split_pin = self.perf.pin[vsub].as_ref().filter(|p| p.split > 1);
        let split_pass: Option<[u32; 2]> = match (pin_frame, split_pin) {
            (true, Some(p)) => Some([p.split, p.split_next]),
            _ => Some(live_verdict.passes()).filter(|&k| k > 1).map(|k| [k, 0]),
        };
        let split_frame = pin_frame && split_pass.is_some();
        // Live: one pass, no reuse hold, no chunking. A PRICED frame (and a SPLIT pass, of either
        // kind) is fitted under the dispatch ceiling (`live_cap`, the resolution shrink below) — a
        // measurement says what it costs there, never that it may exceed the bound; a PROBE under
        // `live_probe_cap`, a bound the calibration vouches for with no price at all — and its
        // reading prices the rest.
        let live_refresh = live_verdict.passes() > 0 || split_frame;
        // …and its pass asks for the live-refresh timer (`MandelbrotParams::live_timing`).
        self.perf.live_pass[vsub] = live_refresh;
        let res_scale = crate::render::frame_plan::refresh_scale(live_refresh && !split_frame, motion_scale, res_scale);
        // ⭐STAGE 3 (`VALUE_REFRESH` 2, `value_refresh`): a moving deep view keeps the picture on screen
        // only if it is of the values it draws. Otherwise this frame starts a new one, as a zoom's
        // refresh does, unless a limit keeps the old one (`Limits::may_start`). Not on a pin's frame,
        // nor where a live refresh draws the frame anyway.
        let value_new = value_refresh::wants_picture(
            self.perf.value_motion,
            fractal == FractalKind::Custom && is_pert && !self.render_cli.run,
            interacting && !pin_frame && !live_refresh,
            self.ref_cache[vsub].shown_values,
            values_now,
        );
        let value_go = value_new && self.perf.value_limits[vsub].may_start(self.perf.pin_inflight[vsub]);
        if value_new && !value_go {
            self.perf.value_limits[vsub].held_frame = self.perf.frame_idx;
        }
        // …and a value refresh's own frames are no reuse hold's either. A zoom's refresh is left alone
        // because its own view has drifted from the picture on screen; a value refresh's has not, and
        // the hold took its second frame and dropped it after one pass ("Froze", as `value-false-stop`
        // shows of a refresh that starts while the view moves). The self-test `value-motion` found it.
        let value_pin = pin_frame && self.perf.pin[vsub].as_ref().is_some_and(|p| p.value);
        // …at no more than the size tests give it (`VALUE_REFRESH_SIDE`).
        let res_scale = crate::render::frame_plan::value_side_scale(value_go, res_scale, panel_res, crate::tunables::cost().value_side);
        // …or a frame from the second GPU is on screen that a refresh of this device, at the
        // resolution it would render, could not show better (`motion_worker`): a walk started now
        // would only be abandoned for it.
        let worker_hold = worker_q
            .is_some_and(|q| crate::tunables::cost().worker_yield == 1 || q >= res_scale.min(1.0).log2() - 1.0e-9);
        // ⭐…and never a DIRECT frame's picture: the drift and the age above are the last deep
        // frame's, so a view coming back to one it had left kept Home's picture as its own. Its
        // first frame is a real one, as on a first visit.
        let reuse_wanted = is_pert
            && interacting
            && self.ref_cache[view_id as usize].direct_view.is_none()
            && !live_refresh
            && !value_go
            && !value_pin
            && !self.autopilot.stepping
            && ((frozen_drift < REFRESH_OCTAVES && (frozen_fresh || zoom_drift < REFRESH_MIN_DRIFT)) || worker_hold);
        // ⭐W6 (U20): the reuse-hold reprojects the LIVE texture itself — outside every content check
        // until now — so it holds only a texture that is a verified picture of the view the app
        // believes it is; otherwise the frame is a real one (fail closed). Not while a hold is up or
        // a pin renders: the display serves the snapshot then, not these pixels.
        let reuse_src_ok = self.perf.hold_active[view_id as usize]
            || pin_frame
            || reuse_source_ok(&self.perf.content[vsub], self.perf.pixels_stamp[vsub].load(std::sync::atomic::Ordering::SeqCst));
        let reuse_hold = reuse_wanted && reuse_src_ok;
        self.perf.reuse_refused[vsub] = reuse_wanted && !reuse_src_ok;
        // A reprojection/freeze frame runs NO iterate (it re-samples the frozen texture), so the
        // motion res_scale saves nothing on it — and worse, it shrinks the frame's base below the
        // frozen texture's settle-time resolution, so the color-pass aspect-fit `fit = out_res /
        // frozen_screen_dim` goes < 1 and MAGNIFIES the held frame (a spurious zoom-in) while also
        // amplifying the pan translation by 1/fit (the "drag is exaggerated / double acceleration"
        // at deep zoom). Keep native resolution on a held frame so fit ≈ 1; a mode-0 REFRESH frame
        // (reuse_hold false) re-iterates and is res-scaled like the old behavior, so it stays cheap.
        // ⚠A missing reference forces reprojection ONLY in modes that NEED one. Direct mode
        // renders referenceless, so `ref_pt.is_none()` is its PERMANENT state — with the old
        // unconditional term, a direct view that never crossed a perturbation depth (the
        // dual-view Julia panel is the standing case: Julia builds no reference) was
        // `will_reproject` forever: the view generation bumped every frame, the settle never
        // armed, and after the first settle captured a frozen texture the panel latched onto
        // reprojecting IT — zooming magnified that one stale texture into giant blocks with a
        // bilinear-smeared bullseye at the anchor, and it never re-iterated again (2026-08-13
        // dual-Julia report; reproduced deterministically by `--juliadive`: 375/375 frames
        // `reproj=true`, `iterates=false` from frame 3).
        // ⚠The caller's reprojection counts only where the frame will honor it (`bp` below builds
        // the transform under the same rule): a direct view iterates its pan frames, so it sizes
        // them as frames that iterate (`frame_plan::will_reproject`).
        let will_reproject = crate::render::frame_plan::will_reproject(
            reproject.is_some(),
            reuse_hold,
            is_pert,
            self.ref_cache[view_id as usize].ref_pt.is_some(),
        );
        let resolution = if res_scale < 1.0 && !will_reproject {
            resolution.scaled(res_scale)
        } else {
            resolution
        };
        // Hard GPU-watchdog (TDR) budget, independent of the BLA-trusting work budget. `max_ss`/`budget`
        // size the frame assuming BLA delivers its usual ~200× iteration skip — but on a boundary/
        // filament-heavy deep view (exactly where the user lingers) BLA can barely skip, so the frame's
        // true cost approaches the *no-skip* estimate `spx·ss²·gpu_iter`. At floatexp depth that frame is
        // multiple seconds without BLA and freezes the app (Windows resets the GPU after ~2s).
        //
        // This budget used to be the constant 3e11 "steps ≈ 0.85 s". That was calibrated on a view
        // where BLA skipped ~200×, so the NOMINAL count `spx·ss²·gpu_iter` overstated real work by the
        // same factor. On a deep INTERIOR minibrot BLA cannot skip — every pixel runs the full
        // iteration count — so nominal == actual and the constant was ~15× too generous: a 1e106×
        // minibrot submitted a ~5.5e10-step frame (≈2.2 s at the measured ~2.5e7 steps/ms) as ONE
        // dispatch, Windows reset the GPU, and the app died on LOAD before any measurement existed.
        //
        // So size the frame from MEASUREMENT rather than from an assumed skip factor. `Perf::fe_budget`
        // is a closed loop on wall-clock cost: each resolved probe retargets it to whatever step count
        // would have taken `TDR_BUDGET_MS`. Nothing here is calibrated to one GPU — before any
        // measurement exists the frame uses TDR_BOOTSTRAP_STEPS, tiny on any hardware, and the loop
        // climbs from there. A slower GPU just measures a longer frame and settles at a smaller budget
        // for the same wall-clock target; a faster one climbs to the ceiling and renders native res.
        //
        // The budget bounds the frame's FULL cost `spx·ss²·gpu_iter`, not just the ss=1 part: the
        // resolution shrink below fits `spx·gpu_iter` under it and `max_ss_tdr` then keeps ss² inside
        // the same envelope. Nothing may override that cap — a previous revision let a measured-AA
        // extension push ss past it, which quadrupled the frame to ~3.2 s and, while that stopped short
        // of the watchdog, it blocked the UI thread and hung the window ("Not Responding").
        let vidx = view_id as usize;
        // One-shot offscreen renders (`--render`, `--render-tour`, exports) never resolve a probe —
        // they draw a single frame — so an adaptive budget would strand them on the pessimistic seed
        // and silently shrink their internal resolution. They are not the watchdog case that motivated
        // this (they have always run at the ceiling and never tripped it), so leave them exactly as
        // they were: deep exports and the validation corpus must stay bit-for-bit reproducible.
        //
        // LIVE PLAYBACK IS NOT ONE OF THOSE. It paints the window every frame, so it resolves probes
        // like any other on-screen view and must obey the measured budget — `TDR_STEPS_CEIL` is the
        // pre-measurement constant this very comment block records as ~15× too generous. Including
        // it here also disabled tiled settle (`can_tile` requires `!offscreen`), which is precisely
        // the mechanism that renders a settled deep frame at native resolution WITHOUT one huge
        // dispatch. It survived only because scripted playback never settled: every frame took the
        // shrunk motion path. Once holds began settling (beta.35) the first full-resolution settled
        // frame went straight over the ceiling and LOST THE DEVICE — crash report 2026-08-07
        // 17:01 UTC, `wgpu device lost (Unknown)` inside `queue.submit` at 51.8 s of a live tour.
        let offscreen = self.render_cli.run;
        // A MODE SWITCH is a cost discontinuity, so the budget measured in the old mode must not
        // size a frame in the new one: a nominal step costs several times more in floatexp than in
        // df32, and the dive crosses that boundary at speed. Now that every mode measures, this is
        // reachable in both directions — the dangerous one being floatexp→df32 carrying a budget
        // earned where BLA skips most of the nominal work. Derate exactly as `install_recompute`
        // does for a reference discontinuity and let the controller re-climb; its climb is
        // overshoot-safe by design, so the cost is one or two coarser frames after the crossover.
        if !offscreen {
            // `mode` itself is selected further down; it is a pure function of these two.
            let sel = self.live_render_mode(fractal, julia, magnification);
            let m = sel.to_u32();
            // ⭐THE CALIBRATED OPENING for this frame's mode, size and iteration ask
            // (`calibration::opening_for`; 2026-11-18), stamped BEFORE the switch below so the
            // opening its log line reports is the one its first frame is sized by. `resolution`
            // is a lower bound on the dispatch's pixels, as for the ceiling below, so the knee term
            // errs low.
            self.perf.julia_plane[vidx] = julia;
            self.perf.calibrated_open[vidx] = (
                m,
                crate::calibration::opening_for(
                    sel,
                    fractal,
                    (resolution[0] as u64) * (resolution[1] as u64),
                    gpu_iter,
                )
                .unwrap_or(0),
            );
            if self.perf.budget_mode[vidx] != m {
                let prev = self.perf.budget_mode[vidx];
                self.perf.budget_mode[vidx] = m;
                self.perf.mode_switch_frame[vidx] = self.perf.frame_idx;
                // ⭐THE CROSS-MODE OPENING (`calibration::cross_opening_for`, 2026-11-18): the rate
                // this view measured in the mode it is leaving — on these pixels, at this ask, a frame
                // ago — at the calibrated ratio between the two modes. Its motion rate (the recent
                // one, slow readings adopted at once), else its pessimistic running minimum. Read by
                // `bootstrap_steps` until the new mode's budget measures anything.
                let cross = if prev == u32::MAX {
                    0
                } else {
                    let now = self.perf.meter.motion_rate_now(vidx, prev);
                    let rate = if now > 0.0 {
                        now
                    } else {
                        self.perf.meter.worst_rate_steps_per_ms(vidx, prev).unwrap_or(0.0)
                    };
                    crate::calibration::cross_opening_for(
                        crate::RenderMode::from_u32(prev),
                        sel,
                        fractal,
                        (resolution[0] as u64) * (resolution[1] as u64),
                        rate,
                    )
                    .unwrap_or(0)
                };
                self.perf.cross_open[vidx] = (m, cross);
                // The pacer's growth memory belongs to the mode being left; the new mode
                // re-opens at `MOTION_STEP_OPEN`.
                self.perf.motion_step_last[vidx.min(1)] = 0;
                self.perf.motion_work_last[vidx.min(1)] = 0;
                // So does the refresh-size measurement: a nominal step costs several times more
                // in floatexp than in df32, so the frame that priced the old mode says nothing
                // about this one. The rate model's opening guess sizes the next refresh until a
                // real frame is priced here, and the pin feedback likewise re-measures.
                // …and so do the moving scale's measured state and the visible-frame ladder's
                // rung with the pass budget it was sized against (U51), in `frame_plan`.
                self.reset_moving_scale(vidx.min(1));
                self.perf.pin_frames_last[vidx.min(1)] = 0;
                // ENTERING DIRECT MODE ends any pin and its dirty residue. Only a perturbation
                // mode's latch or a pin's own adoption can clear `chunk_dirty`, and neither exists
                // in direct mode — so a pin a jump abandoned on the way OUT of perturbation left the
                // flag set for the rest of the session, and the present gate served the stale
                // snapshot for every moving frame there, magnified until the screen was solid
                // color (2026-09-27 report, 179× direct; reproduced by `--zoomtest-then-log2`: 100%
                // of a glide held). Between the perturbation modes the latch still runs, so those
                // crossovers keep their pins and their holds unchanged.
                if sel.is_direct() {
                    if self.perf.pin[vsub].take().is_some() {
                        bl::emit(vsub, bl::Kind::PinAbandon, bl::Abandon::Other as u32, 0, 0.0);
                    }
                    self.perf.chunk_dirty[vsub] = false;
                }
                // Arm the BLA-suppression instrument (off unless FRACTADYNE_BLA_DROP_FRAMES is
                // set). See `Perf::bla_suppress`: this is the only way found to reach the
                // `bla_skip=0` post-crossover regime on demand.
                let drop_n = crate::Perf::bla_drop_frames();
                if drop_n > 0 {
                    self.perf.bla_suppress_until[vidx] = self.perf.frame_idx + drop_n as u64;
                    crate::diag::log_line(
                        "render",
                        &format!(
                            "INSTRUMENT: suppressing BLA for {drop_n} frame(s) after the \
                             {prev} → {m} switch (FRACTADYNE_BLA_DROP_FRAMES)"
                        ),
                    );
                }
                if prev != u32::MAX {
                    // RenderMode's numbering (0 df32, 1 direct, 2 floatexp) to the panel's.
                    let arith = |m: u32| match m {
                        1 => bl::Arith::Direct,
                        2 => bl::Arith::Floatexp,
                        _ => bl::Arith::Df32,
                    } as u32;
                    bl::emit(vidx, bl::Kind::ModeSwitch, arith(prev), arith(m), 0.0);
                }
                // Always logged, not trace-gated: this crossover is the suspect in the
                // `orbit_len=626` device-loss class, the class is intermittent, and a trace run
                // has already been observed to suppress it. A one-line breadcrumb per switch
                // costs nothing and is in the log when the next one happens.
                crate::diag::log_line(
                    "render",
                    &format!(
                        "arithmetic mode {} → {m} at frame {} (mag 2^{log2mag:.1})",
                        if prev == u32::MAX { "none".to_string() } else { prev.to_string() },
                        self.perf.frame_idx
                    ),
                );
                // ⭐The budget is now treated as UNMEASURED in the new mode, not as the old mode's
                // measurement scaled down. The ÷8 derate was still TRUSTING a number earned under
                // different arithmetic, and the field evidence says that trust is misplaced:
                //
                //   mode switch 0→2 at +221.551s (frame 11838, mag 2^93 = the 1e28 threshold)
                //   DEVICE LOST  at +226.164s — 4.6 s later, `since_mode_switch=10 frames`
                //
                // Ten frames in 4.6 seconds is **~460 ms per frame**: the instant it crosses into
                // floatexp the app is submitting half-second dispatches, because the derate left
                // the budget at 4.98e9 and the resolution shrink duly sized the frame to fill it.
                // Against a ~2 s driver watchdog that is barely 4× of margin, in the one regime
                // where cost is least predictable — `orbit_len=626`, so BLA skips nothing and the
                // real cost tracks the nominal count instead of being a small fraction of it. Six
                // device losses, each matched 1:1 by an `nvlddmkm` Event 153 at the same instant,
                // and none during a dozen clean runs.
                //
                // Marking it unmeasured is the same invariant the no-`TIMESTAMP_QUERY` fix rests
                // on: a budget that has measured nothing IN THIS MODE may bound the first dispatch
                // and must not do more than that. The first floatexp frames then cost ~40 ms
                // instead of ~460 ms and the controller re-climbs at ×1.5 per reading — a few
                // coarse frames during a dive, where the motion resolution is already reduced.
                //
                // ⭐In direct and df32 on a calibrated card (2026-11-18) the first dispatch is the
                // CALIBRATED OPENING (`Perf::bootstrap_steps`) — 40 ms at the card's worst measured
                // per-step cost, not the 4e8 cap — and the climb goes up to ×4 a reading while
                // readings sit far under the target (`calibrated_climb`). Both are bounded by the
                // per-adapter ceiling; floatexp has none and keeps exactly the rule above. The cap
                // had cost the maintainer's session 6.5 s at 2% of the panel after a df32 entry,
                // where a moving view refreshes (and so prices) only every 0.3–3 s.
                let cur = self.perf.fe_budget[vidx];
                if cur != 0 {
                    self.perf.fe_budget[vidx] = 0;
                    self.perf.fe_budget_ok[vidx] = false; // tiling re-arms once re-converged
                    // ⚠Log the guess ACTUALLY DERIVED for the mode being entered, not the ceiling
                    // constant. This line used to print `tdr_bootstrap_steps` unconditionally,
                    // which was merely redundant when the guess WAS that constant and became a
                    // falsehood the moment it started coming from a measured rate: the RX 6800 XT
                    // run reported "bootstrap 4.00e8" on both arms of an A/B whose whole point was
                    // that the two arms compute different guesses. A diagnostic that cannot
                    // distinguish the thing under test is worse than no diagnostic.
                    let boot = self.perf.bootstrap_steps(vidx);
                    crate::diag::log_line(
                        "render",
                        &format!(
                            "mode switch to {m}: budget {:.2e} → unmeasured (bootstrap {:.2e}, \
                             ceiling {:.2e}), re-converging",
                            cur as f64,
                            boot as f64,
                            crate::tunables::cost().tdr_bootstrap_steps as f64
                        ),
                    );
                }
                // ⭐DIAGNOSTIC INSTRUMENT `FRACTADYNE_SEED_BUDGET=N` (MILLIONS of steps; off by
                // default; W9). The 2026-09-21 budget was LEARNED high (1.515e11) somewhere cheap
                // and carried to the crash view, where every whole-frame render is under 0.7× of it
                // and under the slow mark — so, the hypothesis goes, every reading was discarded and
                // the budget could not come down through 20 slow frames. `TDR_BOOTSTRAP_STEPS` cannot
                // recreate that: it seeds only the UNMEASURED guess, which the first reading replaces
                // (measured, 2026-09-27: 1.52e11 → 4.66e9 at the first priced reading). This
                // installs a budget AS IF LEARNED, once, on the session's first frame.
                let seed = crate::Perf::seed_budget();
                if prev == u32::MAX && seed > 0 {
                    self.perf.fe_budget[vidx] = seed as u64 * 1_000_000;
                    self.perf.fe_budget_ok[vidx] = true;
                    crate::diag::log_line(
                        "instrument",
                        &format!(
                            "SEED_BUDGET={seed}: v{vidx} budget 0 → {:.3e} steps in mode {m}, as if \
                             LEARNED (converged)",
                            self.perf.fe_budget[vidx] as f64
                        ),
                    );
                }
            }
            // ⭐…and so is a change in what a STEP costs within the mode (the live half of the trap
            // windows, 2026-12-08): an orbit trap makes each step several plain steps, an outline's
            // up to a hundred and more (`trap_price_weight`). The weight prices the frame's pixels
            // (`priced_px`) and the budget stays in plain steps, but the weight is an estimate: so, as
            // at a mode switch, the budget is marked unmeasured when it jumps (`price_w_jumped`), and
            // the first frames at the new weight are the opening's size until their own readings
            // price them.
            let pw_was = std::mem::replace(&mut self.perf.price_w[vidx], pw);
            if price_w_jumped(pw_was, pw) {
                self.perf.meter.forget_smoothness(vidx, m);
                self.perf.motion_step_last[vidx.min(1)] = 0;
                self.perf.motion_work_last[vidx.min(1)] = 0;
                self.reset_moving_scale(vidx.min(1));
                self.perf.pin_frames_last[vidx.min(1)] = 0;
                let cur = self.perf.fe_budget[vidx];
                if cur != 0 {
                    self.perf.fe_budget[vidx] = 0;
                    self.perf.fe_budget_ok[vidx] = false;
                }
                crate::diag::log_line(
                    "render",
                    &format!(
                        "v{vidx}: a step now costs {pw:.2} plain steps (was {pw_was:.2}): budget {:.2e} → \
                         unmeasured (bootstrap {:.2e}), re-converging",
                        cur as f64,
                        self.perf.bootstrap_steps(vidx) as f64
                    ),
                );
            }
        }
        // ⭐What this frame is SIZED by, kept for the reprojection decision below
        // (`frame_plan::hold_unreferenced`): a frame planned as a reprojection only because its
        // perturbation view has no reference yet is sized from the FROZEN budget, and its reference
        // can install later in this same frame (the off-thread build lands at the install below).
        let (planned_frozen, planned_had_ref) =
            (self.perf.frozen_budget[vidx], self.ref_cache[vidx].ref_pt.is_some());
        // …and the reference the walk is planned against (`frame_plan::hold_stale_walk`).
        let planned_orbit = self.ref_cache[vidx].orbit_id;
        // A reproject frame re-samples the frozen texture, so it must land on the SAME resolution as
        // the frame that produced it; recomputing from a moving budget would drift `fit` off 1.
        let tdr_steps = if offscreen {
            crate::tunables::cost().tdr_steps_ceil
        } else if will_reproject && self.perf.frozen_budget[vidx] != 0 {
            self.perf.frozen_budget[vidx]
        } else {
            // Zero until the first probe resolves; the loop in `update` maintains it thereafter.
            let learned = budget_base(self.perf.fe_budget[vidx], self.perf.bootstrap_steps(vidx));
            // ⭐THE FIXED CEILING (`calibration`, design/live-render-robustness.md §5.1): the one
            // term here nothing learned can raise. Every other bound in this chain is derived from
            // readings, and a reading can be stale (a budget learned at 1.515e11 carried to a view
            // where it cost 1–2 s a frame hung the RX 6800 XT, 2026-09-27) or wrong (that card's
            // readings match the PREVIOUS dispatch better than their own). The ceiling is sized
            // from the adapter's worst MEASURED per-step cost for this mode and formula, so a
            // ceiling-sized dispatch takes ~400 ms there. `resolution` is a LOWER bound on the
            // dispatch's pixels (ss ≥ 1), so its knee term errs on the safe side.
            let ceiling = crate::calibration::ceiling_for(
                self.live_render_mode(fractal, julia, magnification),
                fractal,
                (resolution[0] as u64) * (resolution[1] as u64),
            );
            let capped = crate::calibration::capped(learned, ceiling);
            let bound = capped < learned;
            if bound != self.perf.ceiling_bound[vidx] {
                self.perf.ceiling_bound[vidx] = bound;
                crate::diag::log_line(
                    "render",
                    &if bound {
                        format!(
                            "dispatch ceiling BINDS on v{vidx}: learned {:.3e} → {:.3e} nominal steps \
                             ({}, {}x{} px)",
                            learned as f64,
                            capped as f64,
                            fractal.name(),
                            resolution[0],
                            resolution[1]
                        )
                    } else {
                        format!("dispatch ceiling released on v{vidx}: budget {:.3e}", learned as f64)
                    },
                );
            }
            capped
        };
        // EXPLICIT-count dispatch bound. Three device losses this release cycle share one shape:
        // with auto-iter OFF and a huge explicit count, the ratio controller converges dispatches
        // toward its 900 ms target, and ~0.9–1.3 s of unpreemptible fragment work per submission
        // intermittently loses the device on this hardware class (`nvlddmkm` Event 153) — as a
        // shrunk single frame (crash-1786499093, Direct), as a rebase-grind frame
        // (crash-1786506241, mode 0), and as budget-sized settle TILES at a deep floatexp view
        // (crash-1786538140, mode 2, ~1.5e11-nominal ≈ 900 ms per tile, one per frame). The
        // explicit regime therefore converges on TDR_EXPLICIT_BUDGET_MS (400 ms real, >2× under
        // the lethal band) inside `budget_step` — every step of growth above the bootstrap is
        // paced by a real measurement at ×1.5 — and this bound is only its worst-case backstop:
        // EXPLICIT_STEPS_CEIL nominal is ~180–600 ms real even with ZERO skip, so a stale budget
        // carried across the auto→explicit toggle (measured toward 900 ms, up to 3e11) can never
        // size a lethal dispatch here. Applied to tiles and chunks alike; it is what sizes the
        // chunked paths' per-frame iteration ranges too. Auto-iter views (sane counts, the normal
        // case) are untouched, so nothing here changes ordinary perf.
        //
        // ⚠This was a flat min(EXPLICIT_DISPATCH_CAP): safe, but priced every dispatch at its
        // zero-skip worst case — a scripted deep dive (2026-08-12 field report) ran 54 ms
        // dispatches it could have quadrupled, rendering 26-px blocks at a 5111×2158 window while
        // the budget froze above the cap discarding every undersized reading ("(settling)"
        // forever). Measured real cost is the currency; nominal is only the worst-case backstop.
        let tdr_steps = if !offscreen && !self.render_cfg.auto_iter {
            tdr_steps.min(crate::tunables::cost().explicit_steps_ceil)
        } else {
            tdr_steps
        };
        // *PRICE-SERIALIZED MOTION — the live path's port of the settled walk's discipline
        // (design/mode2-chunking.md sections 12-13). Readings lag their dispatches by 2-3 frames,
        // so a motion sweep can stack full-budget dispatches faster than their prices return; and
        // the budget is NOMINAL, so one converged in a skip-rich or escape-fast regime prices
        // fantasy in the next even when every reading is honest — the nominal-to-real ratio moves
        // ~5x across a home sweep (the fourth recorded instance of the nominal-vs-real fallacy).
        // Radeon autodive, 2026-08-20 (crash-1787263152-0): the home turn stacked FIVE unpriced
        // 6e10 dispatches, the cliff made each 1.0-1.25 s real, and the emergency retreat's first
        // reading landed behind three more of them. While MOTION_UNPRICED_MAX full-size dispatches
        // are unpriced, a motion frame dispatches at the rate-derived bootstrap instead: the queue
        // drains, prices land, the retreat can act, and no single packet approaches the watchdog.
        // Settled paths need none of this: the chunked walk serializes itself, and tiles arm only
        // on a converged budget.
        let motion_jammed = motion_jammed(
            self.perf.full_inflight[vidx],
            crate::tunables::cost().motion_unpriced_max,
            interacting,
            offscreen,
            will_reproject,
        );
        let tdr_steps = if motion_jammed {
            let clamped = tdr_steps.min(self.perf.bootstrap_steps(vidx));
            crate::diag::trace(
                "gpu",
                format!(
                    "motion jam: {} unpriced full-size dispatches — frame clamped {tdr_steps:.3e} -> {clamped:.3e}",
                    self.perf.full_inflight[vidx]
                ),
            );
            clamped
        } else {
            tdr_steps
        };
        // ⭐B4's ADMISSION (design/live-render-robustness.md §5.1; `ADMISSION`): the most one dispatch
        // of this frame may carry — the size just arrived at, bounded by the wall-clock cap (set
        // only after a slow frame) and, while no reading has fed the learned budget for
        // `CONFIDENT_FRAMES`, by the opening guess. `tdr_steps` stays the PLAN (ss, the tile
        // allowance); `adm` bounds what goes out: the chunk decision and every chunk pass, the
        // settle tiles, the un-tiled frame's shrink and the live refreshes. Recorded every frame and
        // logged when its binding term changes; with `ADMISSION=0` it is only recorded.
        let adm = if !offscreen && !will_reproject {
            let confident = budget_confident(
                self.perf.first_unfed_dispatch[vidx],
                self.perf.fe_dispatch_frame[vidx],
                self.perf.fed_frame[vidx],
                self.perf.frame_idx,
            );
            let (admitted, bound) =
                admit(tdr_steps, self.perf.wall_cap[vidx], self.perf.bootstrap_steps(vidx), confident);
            let prev = self.perf.admission[vidx].1;
            self.perf.admission[vidx] = (admitted, bound, confident);
            let on = crate::tunables::cost().admission == 1;
            if bound != prev {
                if let Some(held) = self.perf.admission_line[vidx].admit(crate::diag::elapsed_ms(), 2_000) {
                    crate::diag::log_line(
                        "render",
                        &format!(
                            "admission{} v{vidx}: bound by {} — size {:.3e}, admitted {:.3e}, \
                             wall cap {:.3e}{}",
                            if on { "" } else { " (recorded only)" },
                            bound.name(),
                            tdr_steps as f64,
                            admitted as f64,
                            self.perf.wall_cap[vidx] as f64,
                            if held > 0 { format!(" (+{held} changes held back)") } else { String::new() },
                        ),
                    );
                }
            }
            let adm = if on { admitted } else { tdr_steps };
            // A reproject frame re-samples this frame's texture and must land on its resolution,
            // which the admission sized (the shrink below); a tiled frame overrides it with MAX.
            self.perf.frozen_budget[vidx] = adm;
            adm
        } else {
            tdr_steps
        };
        // TILED SETTLE. A single dispatch caps a settled deep frame at whatever resolution fits the
        // watchdog budget — at a worst-case interior view that is a fraction of the panel, displayed
        // upscaled and permanently blocky. So once the view is SETTLED, spend up to TDR_MAX_TILES
        // budget-sized dispatches instead: keep (near-)native resolution and render it as a grid of
        // scissored tiles, one per frame, composing into exactly the frame one big dispatch would
        // have produced. Motion is untouched — it keeps the cheap shrunk single-dispatch frames.
        //
        // Any motion invalidates the grid via a view GENERATION (the f64 center cannot key a view at
        // depth — see `TileGrid::key`), and a grid only STARTS after one coarse full frame has
        // rendered under the same key (the ARMED step): that frame is what guarantees the texture the
        // tiles compose over shows this view's content everywhere, and it is also what the seeded
        // resize upscales. Requires a CONVERGED budget (`fe_budget_ok`): grids sized off a
        // still-climbing budget restart at every measurement, and bootstrap-sized tiles would mean
        // hundreds of dispatches.
        if interacting || will_reproject || self.autopilot.active {
            self.perf.view_gen[vidx] = self.perf.frame_idx;
        }
        if interacting {
            self.perf.interact_frame[vidx] = self.perf.frame_idx;
        }
        // NOT gated on `is_fe`. The GPU watchdog does not care which arithmetic mode a dispatch
        // uses, and a df32 frame is just as capable of exceeding it — 2026-08-07 22:17 UTC, a
        // MODE-0 view at 4631×2060 ss=1 × 12,000 iterations submitted 1.145e11 nominal steps in one
        // dispatch against a 4.000e8 budget (286× over) and lost the device. Tiling, the resolution
        // shrink below, and the cost measurement that feeds both were all floatexp-only, so on the
        // df32 path there was nothing between the frame and the watchdog. (Precedent: `max_ss_tdr`
        // was floatexp-only for the same reason and was generalized in beta.36 after the same class
        // of crash; only the ss half got fixed then.)
        //
        // ⭐INVARIANT: an UNMEASURED budget may bound the first dispatch, but it must never bind
        // resolution or quality downward. `&& self.perf.fe_budget[vidx] != 0` violated it — a view
        // that never measures (no `TIMESTAMP_QUERY`, or any of the several bugs that have starved
        // this sink) was denied the one mechanism that reaches native resolution without a big
        // dispatch, so the bootstrap constant became a permanent resolution cap instead of a safe
        // opening move. Tiling is exactly the right answer to "we cannot afford one big dispatch":
        // every tile is independently budget-sized, so allowing it on the bootstrap budget is safe
        // by construction — it just means more, smaller dispatches.
        //
        // ⭐ITERATION BUDGET BEFORE RESOLUTION. Tiled settle and the adaptive iteration boost
        // compete for the same settled frames, and until now nothing arbitrated: the boost adapts
        // on the capped-pixel fraction, which the GPU reports only for a FULL-FRAME iterate, so a
        // tiling view feeds it one coarse arm frame per grid instead of a reading per frame. The
        // competition was masked by a bug — timings mispaired with the wrong tile's step count were
        // discarded, the budget never converged, and `fe_budget_ok` gated tiling off — so fixing
        // the pairing is what surfaced it: on `--livetest` the boost fell to ×1.60 from ×6.40/×16/
        // ×64 and the 1e61 hold went from 42.1% black to 100%.
        //
        // Order them explicitly, because the two are not equally important: too few iterations is a
        // BLACK frame, too few pixels is a SOFT one. So hold the grid off while the boost is still
        // climbing and let it have every settled frame; once it has plateaued, exhausted itself, or
        // reached its ceiling, tiling takes over and sharpens. Bounded either way — the probe is
        // ×1.6 per step up to `ITER_BOOST_MAX`, so "still climbing" resolves within a few dozen
        // frames — and it does not apply when the count is the user's, since then there is no
        // probe running to starve.
        let can_tile = self.allow_tiled_settle && !offscreen && !interacting && !will_reproject;
        // Whether this frame could be spread over a chunked walk at all (the same three tests as
        // `chunk_over` below). A frame that cannot — orbit statistics accumulated as the orbit runs
        // (stripe, triangle inequality, orbit trap; not decomposition's final angle, which the
        // resolve writes), a formula without resumable passes, a device without the state targets —
        // reaches native resolution ONLY through tiles; see the arm below.
        let band = self.live_render_mode(fractal, julia, magnification);
        let walk_possible = actuators::can_chunk(self.perf.actuators.as_ref(), band)
            && self.resumable(fractal)
            && self.walk_carries_stats(fractal, julia, band)
            && !self.coloring.period_iterates_whole(band);
        // Everything the ITERATE's output depends on that isn't covered by orbit_id / gen /
        // resolution, folded to one hash. The GPU re-renders whenever ITS IterKey changes
        // (color method, stripe frequency, trap type, SA/BLA toggles, Julia c, …) — but under a
        // pinned grid that re-render is SCISSORED to the current tile, so any such change the
        // app-side key misses would update one tile rect and leave the rest of the texture holding
        // data computed for the OLD settings, cached indefinitely (e.g. switching Smooth→Stripe
        // would show stripe coloring reading stale zero aux everywhere but one corner). Any field
        // added to the GPU IterKey that changes the iterate's OUTPUT must be reflected here.
        let settings_hash = {
            use std::hash::{Hash, Hasher};
            let mut h = std::hash::DefaultHasher::new();
            // ⚠FORMULA AND JULIA WERE MISSING, and both are `IterKey` fields that change the
            // iterate's output — exactly what the paragraph above says must be reflected here. A
            // formula switch is not an "interaction", so it does not bump `view_gen` either, and
            // on a shallow view there is no reference so `orbit_id` does not move: nothing in the
            // key changed, and a completed grid could keep holding a texture computed for the
            // PREVIOUS formula. (Found while investigating a field report of exactly that shape;
            // it did NOT reproduce in the harness, so this is the rule being restored, not a
            // confirmed fix for that report.)
            fractal.formula_id().hash(&mut h);
            // Every custom formula is id 1000: its picture key, its values included, tells them apart.
            self.custom_key_for(fractal).hash(&mut h);
            julia.hash(&mut h);
            // What the iteration accumulates, and only the parameters of what it accumulates: the
            // GPU `IterKey`'s rule (B2), so Smooth to Distance keeps a completed grid as it keeps
            // the GPU's texture.
            iter_coloring_hash(
                self.coloring.orbit_stats(band),
                self.bla_lane_freq() as f32,
                self.coloring.lane_tail(self.coloring.color_method).0,
                self.coloring.lane_tail(self.coloring.color_method).1,
                self.coloring.trap(),
                &mut h,
            );
            self.render_cfg.series_approx.hash(&mut h);
            self.render_cfg.use_bla.hash(&mut h);
            eff_iter.hash(&mut h);
            if julia {
                self.julia_c.0.to_bits().hash(&mut h);
                self.julia_c.1.to_bits().hash(&mut h);
            }
            // The rotation, an `IterKey` field (design/view-rotation.md); unturned, nothing.
            if rot_bits != 0 {
                rot_bits.hash(&mut h);
            }
            // The basins' cycle (coloring plan D4), an `IterKey` field too, or the parameter plane's
            // (D4 point 4, whose rows differ from "no cycle"); none, nothing.
            if let Some(b) = self.basin_for(julia) {
                (
                    b.point[0].to_bits(),
                    b.point[1].to_bits(),
                    b.period,
                    b.log2_multiplier.to_bits(),
                    b.plane,
                )
                    .hash(&mut h);
            }
            // The period's walk after a repeat (coloring plan D3), an `IterKey` field too.
            if self
                .interior_shading_for(self.coloring.color_method)
                .walks()
            {
                "period-walk".hash(&mut h);
            }
            // The masses (design/masses.md), an `IterKey` field too; none, nothing.
            if let Some(m) = self.masses_now() {
                m.key().hash(&mut h);
            }
            h.finish()
        };
        // `resolution` here is still the raw panel size: the motion res_scale doesn't apply to
        // settled frames, and the budget shrink / geometry pin happen below.
        let view_key = (
            self.ref_cache[vidx].orbit_id,
            gpu_iter,
            self.perf.view_gen[vidx],
            resolution.get(),
            settings_hash,
        );
        let tiling = can_tile
            && match &self.perf.tile_state[vidx] {
                Some(g) if g.key == view_key => true,
                // Arm regardless of whether the budget has CONVERGED. Waiting for convergence
                // deadlocks the climb: a frame too costly for one dispatch is shrunk, at a high
                // explicit iteration count all the way to the shrink's own 16×16 floor, and once
                // there the resolution stops changing — so the iterate key stops changing, no pass
                // is dispatched, no timing comes back, and the budget that needed those timings to
                // grow is frozen at the value that caused the collapse. Measured at an explicit
                // 10,000,000 iterations: two readings, then silence, 16×16 forever.
                //
                // The original concern — "a grid sized off a still-climbing budget restarts at
                // every measurement" — is handled where it belongs, by the geometry PIN below: a
                // running grid never reshapes, and only a COMPLETED one steps aside for a
                // materially better ss or resolution. So a climbing budget now produces a sequence
                // of progressively sharper completed grids, which is what progressive settle is
                // supposed to look like, and every tile it draws is another measurement.
                //
                // ⚠The relaxation is confined to the two cases that need it. Arming
                // unconditionally regressed the AUTO path badly: tiled settle and the adaptive
                // iteration boost compete for the same settled frames, because the boost adapts on
                // a capped-pixel fraction the GPU reports only for a FULL-FRAME iterate. Tile
                // every settled frame and the boost sees one coarse arm frame per grid instead of
                // a reading per frame. Measured on `--livetest` over the grand tour: the boost fell
                // to ×1.60 everywhere (from ×6.40/×16/×64) and the 1e61 hold went from 42.1% black
                // to 100%. So an auto-budgeted view keeps waiting for convergence exactly as it
                // shipped; only a never-measurable budget and a user-typed iteration count take
                // the new path.
                // An EXPLICIT count arms whenever the view is settled, converged or not. The
                // explicit regime now CONVERGES (`budget_step` targets 400 ms real, and a
                // ceiling-pinned budget reads as `ok`), so the plain `fe_budget_ok` arm above
                // fires on its own once the climb finishes — but the gap before it does is not
                // free, because a frame with NO grid armed also has nothing composing, so the
                // present gate drops and the budget-shrunk frame is what the user SEES. Measured
                // on the field repro: a reference install derates the budget ÷8, the grid's key
                // goes stale, the re-arm was refused, and a native 1920×1102 view displayed a
                // 53×30 frame upscaled for 2.2 seconds until the budget re-climbed. Arming instead
                // costs the same coarse frame — it is the ARM frame either way — but keeps the
                // last complete image on screen while the grid re-forms underneath it. The
                // allowance stays at `TDR_MAX_TILES` throughout the climb, so a still-cheap budget
                // buys a short grid, not hundreds of frames. (Auto-iter views keep waiting for
                // convergence: there the settle competes with the adaptive iteration boost, which
                // reads a capped-pixel fraction the GPU reports only for a FULL-FRAME iterate —
                // arming unconditionally dropped the boost to ×1.60 and took the 1e61 hold from
                // 42.1% black to 100%. An explicit count runs no probe, so there is nothing to
                // starve.)
                // ⛔⭐⭐…and a frame that CANNOT WALK arms whenever settled, auto or not. For it the
                // tiles are the only way to native resolution, so waiting for convergence is the
                // deadlock above again: a user's Multibrot 7 orbit-trap view (2026-11-06, auto
                // iterations, 51,045) had its budget cut to the bootstrap by the wall-clock
                // dead-man while it was still climbing (the window's frames took ~1 s at the wall),
                // shrank to 16×16, counted itself complete there, and sat at 16×16 with nothing
                // dispatched — not converged, never armed — until the user gave up. Reproduced with
                // a GPU hog and `FRACTADYNE_DEAD_MAN_AT=2`: the panel settled at a budget-shrunk
                // resolution (10,460 colors against 318,995 resolved). Arming feeds the climb as the
                // explicit case does — every tile is a measurement. The adaptive boost's starvation
                // (the reason above for auto views to wait) is what such a view already lives with
                // once its budget converges; it is no reason to leave it pixelated meanwhile.
                _ if settle_grid_arms(
                    self.perf.fe_budget_ok[vidx],
                    self.perf.fe_budget[vidx],
                    self.render_cfg.auto_iter,
                    walk_possible,
                ) =>
                {
                    // ARM: this frame renders the coarse single-dispatch full frame; the grid may
                    // start next frame, seeded from it. Once armed/running, an `ok` flap must NOT
                    // tear the grid down — that threw away completed near-native frames whenever a
                    // stray measurement nudged the budget.
                    self.perf.tile_state[vidx] =
                        Some(TileGrid { key: view_key, geo: None, next: 0, row: 0, last: [0; 4] });
                    false
                }
                _ => false,
            };
        if !can_tile && !will_reproject {
            // Leaving settle: drop the grid so the next settle re-arms from a fresh coarse frame.
            // (Held/reproject frames keep it — they don't change what the texture shows.)
            self.perf.tile_state[vidx] = None;
            self.perf.tile_pending[vidx] = false;
        }
        // A tiled frame may spend several dispatch budgets in total; everything else gets one.
        // `resolution` here is the frame the settle has to cover: the raw panel for a settled GUI
        // view (`res_scale` is 1.0 there), the motion-scaled size during a tour. Either way it is
        // what the shrink below is about to be measured against, and NOT yet shrunk itself.
        let max_tiles = self.settle_max_tiles(
            vidx,
            priced_px((resolution[0] as u64) * (resolution[1] as u64), pw),
            gpu_iter,
            tdr_steps,
        );
        let tdr_allowed = if tiling {
            tdr_steps.saturating_mul(max_tiles)
        } else {
            tdr_steps
        };
        // ⭐The PRICED pixel count (`priced_px`; the pixels themselves for a frame without a trap):
        // from here on every use of `spx` prices a dispatch. What sizes memory reads the resolution.
        let spx = priced_px((resolution[0] as u64) * (resolution[1] as u64), pw);
        // Iteration-range tiling eligibility: a frame whose cost exceeds the budget even at ss=1
        // and whose mode cannot skip — DIRECT (no reference at all) or DF32-PERTURBATION (no BLA
        // in mode 0; every pixel walks the orbit step by step) — cannot be bounded by any spatial
        // split: its cost axis is per-pixel iteration DEPTH, and both the resolution shrink below
        // (floors 16×16) and the settle tiles (side floors 16) leave `16·16·iter` unbounded. That
        // was the zoom-out-from-deep crash (Direct, crash-1786499093) and the 197k× spar's capped
        // pixelation (mode 0, 99-sample reference at an explicit 4M). Such frames render through
        // the resumable CHUNKED path instead (the block after the tile decision): full resolution,
        // one bounded pass over an iteration RANGE per frame — so skip the shrink (it would defeat
        // the full-res payoff) and the settle tiling (wrong axis). Gated to the chunk shaders'
        // scope: the holomorphic formulas (`resumable_passes`), aux coloring off (a chunk pass carries no orbit
        // statistics), and the perturbation modes additionally glitch-free (live never runs glitch
        // detection).
        //
        // ⭐**MODE 2 (floatexp) IS INCLUDED SINCE beta.106, and it is why this gate now reads the
        // way it does.** The 2026-08-18 field device loss (RTX 3080, crash-1787014795-0) was a
        // home-from-deep sweep at mode 2: a 250,000-iteration ask against a 119,563-long reference
        // went out as ONE dispatch whose cost is dependent-CHAIN dominated, and this controller's
        // only actuator is RESOLUTION. The emergency retreat cut steps 2.5× (417×571 → 264×361) and
        // the frame time went 1004 → 1003 ms. Removing pixels cannot bound a chain, so the
        // iteration axis had to become splittable. Mode 2 needs FOUR state targets rather than
        // three (`ChunkCap::mode2`), because floatexp state is 13 floats against 12 — see
        // `fs_iterate_chunk_fe` and design/mode2-chunking.md.
        //
        // ⚠With mode 2 the iteration axis and the COST axis come apart: a BLA skip advances `iter`
        // by 2^l for one iteration's work, so the `step` below (derived from `tdr_allowed / px`) is
        // conservative rather than exact. The error is in the safe direction — a pixel that skips
        // past the requested `end` idles in later passes until the cursor catches up, costing some
        // wasted passes, never an over-budget dispatch.
        let chunk_mode = self.live_render_mode(fractal, julia, magnification);
        let chunk_over = actuators::can_chunk(self.perf.actuators.as_ref(), chunk_mode)
            && self.resumable(fractal)
            && self.walk_carries_stats(fractal, julia, chunk_mode)
            && !self.coloring.period_iterates_whole(chunk_mode)
            && !offscreen
            // ⚠ONE budget — `tdr_steps`, NOT the multi-tile allowance. This gate used the
            // allowance, which handed the settled compose to TILES whenever the converged
            // allowance covered the whole need — and a TILE prices itself nominally while its
            // real cost is its FULL iteration chain: at a wrap-storm ask every 122×122 tile ran
            // all 4,000,000 iterations through the storm, ~1 s each, one per frame, back to back
            // (crash-1787183518/-587 and the serialized repro's session-1 death: the fatal
            // manifests all say tile=true, and the ok=true flip to max_tiles=121 is in the
            // trace). The eligibility comment above has said it from the start: this cost axis
            // is per-pixel iteration DEPTH, and no spatial split bounds it. So the ITERATION
            // axis wins wherever the chunk path can serve; tiles remain for what it cannot
            // (aux coloring, formulas > 3, missing device capability).
            //
            // ⭐A MOVING frame is chunked whenever it exceeds ONE SMOOTHNESS PASS, not only when it
            // exceeds the TDR budget (design/live-zoom-smoothing.md P-A). The budget is the
            // 400 ms safety bound; a refresh that fits under it (measured 350–395 ms at the
            // floatexp entry after a jump, 1e28.4, both rates) went out as ONE dispatch and never
            // met the pacer, which only sizes chunk passes. Settled frames keep the TDR criterion
            // (their compose has tiles and the serialized walk).
            // A pin OWNS its progression: its eligibility was decided when it started, and a
            // rate estimate that later says "this would fit in one pass" (a fast-escape sliver
            // read as ~0.2 ms) must not hand a 90 %-complete pin off as un-chunked. (A SPLIT pin's
            // passes are single passes by construction — `split_frame` — and never chunk.)
            && ((pin_frame && !split_frame)
                // …and EVERY moving refresh past the opening step is chunked, whatever the
                // nominal rate says: an over-estimated rate (a deduped 0.2 ms reading, or a
                // pass memory earned in a cheap band) turned refreshes into single 350 ms
                // dispatches that bypassed the band license entirely. A pinned walk pays the
                // license's floor in each band; a single dispatch of ≤ 512 iterations is the
                // only refresh cheap enough to skip it.
                // …unless the WHOLE refresh has been measured cheap, or is the single pass that
                // measures it (`live_refresh`): that price is the full frame's own timestamp, not
                // a nominal rate. Neither is chunked for the budget: both meet their bound through
                // the resolution shrink below — a priced frame the dispatch ceiling (`live_cap`), a
                // probe `live_probe_cap`.
                || (interacting && !live_refresh && gpu_iter > crate::tunables::MOTION_STEP_OPEN)
                // …and so is a still view whose walk had to start again (`Perf::walk_again`).
                || (!interacting && self.perf.walk_again[vidx] == Some(view_key))
                || (!live_refresh
                    && spx.saturating_mul(gpu_iter.max(1) as u64)
                        > if interacting && !live_refresh {
                            adm.min(motion_pass_steps(
                                self.perf.motion_rate_now(vidx),
                                crate::tunables::MOTION_PASS_MS,
                                adm,
                                crate::tunables::cost().tdr_bootstrap_steps,
                            ))
                        } else {
                            adm
                        }));
        // A pin outliving `chunk_over` (the budget grew past the ask mid-progression) hands off:
        // this frame still renders the PINNED view — un-chunked and COMPLETE, affordable by the
        // gate's own arithmetic — and the ordinary latch below re-synchronizes the frozen
        // bookkeeping with the texture, clearing the dirty residue. Next frame is live again.
        if pin_frame && !chunk_over && !split_frame {
            // The pinned view renders complete in this one pass: the walk's picture lands now.
            if self.perf.pin[vsub].take().is_some() {
                bl::emit(vsub, bl::Kind::PinAdopt, 0, 0, 0.0);
            }
            if crate::diag::trace_on("tile") {
                crate::diag::trace(
                    "tile",
                    format!(
                        "pin-abandon v={vsub} f={} reason=Unchunked cur={}",
                        self.perf.frame_idx, self.perf.chunk_cursor[vsub]
                    ),
                );
            }
        }
        // First line of defense is lowering ss (`max_ss_tdr` below), but that floors at 1. If even ss=1
        // would blow the budget — `spx·gpu_iter` alone > the budget, i.e. a large floatexp panel at
        // a high fixed iteration count — the ss cap can't help, so shrink the render RESOLUTION too.
        // Applied to reproject frames AS WELL: the frozen texture they re-sample was rendered by a
        // settled frame that took this same shrink, so a reproject frame must take it too for the color
        // pass aspect-fit `fit = out_res / frozen_screen_dim` to stay 1. This used to hold because the
        // shrink was deterministic (same panel, same iter count, constant budget); now that the budget
        // adapts, the reproject frame reuses the producing frame's stored `frozen_budget` to land on the
        // identical resolution. Skipping the shrink here (as v0.1.46 briefly did) leaves the reproject
        // frame at native res over a shrunk frozen texture → fit > 1 → the held image displays SHRUNK
        // (average-color borders) and the pan translation runs slow by the same factor — the inverse of
        // the v0.1.44 magnify. (The MOTION res_scale above stays gated on `!will_reproject`: unlike this
        // shrink it differs between moving and settled frames, which is what caused the v0.1.44 bug.)
        let (resolution, spx) = {
            let iter_cost = spx.saturating_mul(gpu_iter.max(1) as u64);
            // Every mode, not just floatexp — see `can_tile`. `tdr_allowed` is now measured on all
            // of them, so this is the same bound applied to the same kind of frame.
            // A priced live frame fits the dispatch CEILING instead of the learned budget: its own
            // measurement prices it past what the budget has learned so far, but never past the
            // bound nothing learned may raise (`live_fit` already declined any deep shrink). A
            // probe fits its own bound (`live_probe_cap`, never above the ceiling).
            // The admission bounds each of them; a tiled frame's allowance is spent as tiles, each
            // of which is admitted on its own.
            let cap = match live_verdict {
                LiveRefresh::Priced | LiveRefresh::Split(_) | LiveRefresh::Reprobe(_) => live_cap.min(adm),
                LiveRefresh::Probe => live_probe_cap.min(adm),
                LiveRefresh::No if tiling => tdr_allowed,
                LiveRefresh::No => tdr_allowed.min(adm),
            };
            if iter_cost > cap && !chunk_over {
                let f = (cap as f64 / iter_cost as f64).sqrt();
                let r = resolution.scaled(f);
                (r, priced_px(r.px(), pw))
            } else {
                (resolution, spx)
            }
        };
        let max_ss = ((budget / spx.saturating_mul(gpu_iter.max(1) as u64).max(1)) as f64)
            .sqrt()
            .max(1.0) as u32;
        // The GPU watchdog does not care which arithmetic mode a dispatch uses. This cap was
        // generalized to every mode in beta.36 (a settle ramp reaching ss=8 at a shallow view is
        // over a trillion nominal steps), but the non-floatexp branch had to fall back on the
        // absolute `TDR_STEPS_CEIL` because no budget was MEASURED there. It is now, so every mode
        // uses its own measured envelope — which matters because the ceiling is ~15× too generous
        // and, being an ss cap, this floors at ss=1 and could never bound the ss=1 frame that lost
        // the device anyway. The resolution shrink above is what bounds that case.
        let max_ss_tdr = ((tdr_allowed / spx.saturating_mul(gpu_iter.max(1) as u64).max(1)) as f64)
            .sqrt()
            .max(1.0) as u32;
        // `max_ss_tdr` used to be extendable past its own value by a measured-AA allowance, on the
        // grounds that it assumed BLA skips NOTHING and so over-throttled views where BLA is effective.
        // That reasoning is now folded into `tdr_steps` itself, which is DERIVED from measurement — a
        // BLA-effective view simply measures a high rate and gets a big budget. Letting AA override the
        // cap on top of that double-counts, and it is exactly what hung the app: ss=2 quadrupled a
        // budget-sized frame to ~3.2 s, which stopped short of the watchdog but blocked the UI thread.
        // The cap is therefore hard — the frame's full `spx·ss²·gpu_iter` stays inside the budget.
        let vs = view_id as usize;
        if interacting {
            self.perf.aa_measured[vs] = None;
            self.perf.aa_probe[vs] = None;
        }
        // …and what the card's memory holds (`live_ss_cap`): the G-buffer is `spx·ss²` texels of
        // 32 bytes, which nothing else bounds short of the largest texture side.
        let max_ss_mem = live_ss_cap(
            self.sysinfo.vram_mb,
            resolution.px(),
            if self.dual { 2 } else { 1 },
        );
        if aa_target > max_ss_mem && self.perf.mem_ss_cap[vs] != max_ss_mem {
            self.perf.mem_ss_cap[vs] = max_ss_mem;
            crate::diag::log_line(
                "render",
                &format!(
                    "view {vs}: supersampling held to {max_ss_mem}x (asked {aa_target}x) so the live view's \
                     G-buffer ({}x{} px) stays in its share of the card's memory ({})",
                    resolution[0],
                    resolution[1],
                    if self.sysinfo.vram_mb > 0 { format!("{} MB", self.sysinfo.vram_mb) } else { "unknown, taken as 4 GB".into() },
                ),
            );
        }
        // `aa_target` is 1 while moving and ramps up over settled frames (progressive settle); clamp
        // to what the per-frame budget affords (`max_ss`) and what the watchdog / UI thread allow.
        let ss = aa_target.min(max_ss).min(max_ss_tdr).min(max_ss_mem).max(1);
        // A supersampling run that holds samples keeps sample 0's ss, or no later sample could fold
        // (`accum_run_ss`), within the same bounds.
        let run_ss = (self.perf.accum_active[vs] && self.perf.accum_count[vs] > 0).then_some(self.perf.accum_ss[vs]);
        let ss = crate::accum_run_ss(ss, run_ss, max_ss_tdr.min(max_ss_mem));
        // PIN the frame geometry to an existing grid's. Resolution and ss above are derived from the
        // LIVE budget, which jitters a few percent per measurement — recomputing them each frame
        // restarts the grid every few tiles (observed: every ~4) and it never finishes; worse, after
        // completion the same jitter would resize the texture and throw the sharp frame away. So
        // while the grid's key holds, its stored geometry wins. The one deliberate exception: a
        // COMPLETED grid steps aside when the freshly computed ss came out strictly higher — that is
        // the AA ramp's next stage becoming genuinely affordable (a new grid, seeded from the
        // completed one). A merely jittered resolution can't unpin anything.
        let fresh_res = resolution; // pre-pin: what the budget affords NOW, for the trace
        let (resolution, ss) = if tiling {
            match &self.perf.tile_state[vidx] {
                Some(st) if st.geo.is_some() => {
                    let (gres, gss, side) = st.geo.unwrap();
                    let cols = gres[0].div_ceil(side).max(1);
                    let rows = gres[1].div_ceil(side).max(1);
                    // …and the same for RESOLUTION, which the ss-only test left stranded. A grid
                    // formed while the budget was still climbing pins whatever resolution that
                    // budget afforded, and since a settled view never changes its key, nothing
                    // ever re-evaluated it: at an explicit 10,000,000 iterations the first grid
                    // armed on the 4.0e8 bootstrap and locked the frame at 161×126 for good, even
                    // though the budget went on to climb an order of magnitude. Re-forming on a
                    // materially larger affordable resolution turns that into what the tiled
                    // settle is supposed to be — progressively sharper passes, each seeded from
                    // the last. The 5/4 margin is what keeps the documented few-percent budget
                    // jitter from restarting a grid; only a real gain gets through.
                    //
                    // ⚠The margin has to sit BELOW one budget step's worth of gain, or the ratchet
                    // stalls one notch short of every threshold. `TDR_GROW_MAX` is 1.5× and cost
                    // goes as resolution², so a successful measurement buys exactly √1.5 = 1.2247×
                    // — a 5/4 margin (1.25) is fractionally above that and the climb froze at
                    // 78×61 with the budget still two orders of magnitude below what the view
                    // could afford. 9/8 clears the documented few-percent jitter and admits a
                    // genuine step.
                    let sharper = resolution[0] > gres[0].saturating_mul(9) / 8;
                    let upgrade = st.next >= cols * rows && (ss > gss || sharper);
                    if upgrade { (resolution, ss) } else { (gres, gss) }
                }
                _ => (resolution, ss),
            }
        } else {
            (resolution, ss)
        };
        // Pinned refresh: every pass renders the exact geometry captured at pin time — the state
        // ping-pong resumes only against identical texture dimensions, and the progression sig
        // below must stay constant for the pin's whole life. (`chunk_over` above was computed
        // from the pre-force resolution; the pin's is never larger, so that gate only errs toward
        // chunking — the safe direction.)
        let (resolution, ss) = match pin_geom {
            Some((res, pss, _)) => (res, pss),
            None => (resolution, ss),
        };
        // Priced, as above: every use below prices a dispatch.
        let spx = priced_px((resolution[0] as u64) * (resolution[1] as u64), pw);
        // Arm a probe only on a frame that actually RE-ITERATES (a cached frame's interval is
        // ~vsync and would wildly over-authorize): the iterate re-runs when its key inputs change
        // (ss stage, resolution, reference), and on the first settled frame after an interaction
        // (the view moved, so that frame re-iterates even with an unchanged key — this bootstraps
        // the ladder on views whose static cap is 1, which otherwise never see an ss change).
        let key = (ss, resolution.get(), self.ref_cache[vs].orbit_id);
        let key_changed = key != self.perf.aa_last_key[vs];
        self.perf.aa_last_key[vs] = key;
        // Emit this frame's settle tile, if the (now-final) resolution and ss still exceed one
        // dispatch. `tile` travels into `MandelbrotParams` below; a real (non-hold) rect also
        // reprices the timing sink, since the timestamped dispatch is the tile, not a full frame.
        let mut tile: Option<[u32; 4]> = None;
        // Did THIS frame dispatch a real tile? Not the same as `tile.is_some()`: a completed grid
        // keeps emitting its final rect (the GPU dedupes it, so a finished view costs nothing), and
        // a view waiting for the other panel's turn emits a zero-area hold. Present-gating needs
        // the distinction — see the `composing` block below.
        let mut tile_work = false;
        if tiling && !chunk_over {
            let total = spx
                .saturating_mul((ss as u64).saturating_mul(ss as u64))
                .saturating_mul(gpu_iter.max(1) as u64);
            if total > adm {
                // A tile is sized by its rect's own steps, so against the admission's worth of them.
                let (rect, advanced) =
                    self.next_settle_tile(vidx, resolution, ss, gpu_iter, unpriced_steps(adm, pw));
                if advanced && rect[2] > 0 && rect[3] > 0 {
                    self.perf.fe_steps_last[vs] = priced_steps(tile_steps(rect, ss, gpu_iter), pw);
                    // This frame plans a real pass, even though the iterate KEY is unchanged (the
                    // one `fe_dispatch_frame` stamp is in `bp_finish_params`).
                    tile_work = true;
                }
                tile = Some(rect);
                // The texture a later reproject frame re-samples is (near-)native here, NOT shrunk
                // to one dispatch — a reproject frame must reproduce that, or fit drifts off 1.
                self.perf.frozen_budget[vidx] = u64::MAX;
            } else {
                // The budget grew enough that the whole frame fits one dispatch after all.
                self.perf.tile_state[vidx] = None;
                self.perf.tile_pending[vidx] = false;
            }
        }
        // ⭐THE SERIES RADIUS (`drop_series_past_radius`), before the walk below is planned on the
        // series' skip: a first pass priced from the skip on and then run unseeded would iterate
        // every pixel through the skipped range on a price that never counted it.
        self.drop_series_past_radius(
            vidx,
            &center_bf,
            delta_exp,
            fractadyne_core::precision_for_octaves(log2mag.max(0.0).ceil() as u64),
            span_mantissa,
        );
        // The view's EXACT position for the chunk walk's signature: its offset from the reference
        // point as the render sees it (a 2^-delta_exp mantissa, exact to f64 at any depth), the
        // span's exponent and mantissa. The f64 center alone cannot tell nearby views apart once
        // the zoom is deep — at 2^49 its ulp is 1/190 of the view width, at 2^800 the whole
        // neighborhood shares one value — and a walk that resumes its per-pixel state against a
        // moved view continues the OLD view's escapes under the new one: a translucent copy of
        // another location. Direct mode (no reference) renders from the f64 center, so that IS
        // its exact position.
        let pos_sig = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            match self.ref_cache[vidx].ref_pt.as_ref() {
                Some(r) if is_pert => {
                    let prec = fractadyne_core::precision_for_octaves(log2mag.max(0.0).ceil() as u64);
                    let dx = fractadyne_core::ref_offset_mantissa(&center_bf[0], &r[0], delta_exp, prec);
                    let dy = fractadyne_core::ref_offset_mantissa(&center_bf[1], &r[1], delta_exp, prec);
                    dx.to_bits().hash(&mut h);
                    dy.to_bits().hash(&mut h);
                }
                _ => {
                    center.0.to_bits().hash(&mut h);
                    center.1.to_bits().hash(&mut h);
                }
            }
            delta_exp.hash(&mut h);
            span_mantissa.x.to_bits().hash(&mut h);
            span_mantissa.y.to_bits().hash(&mut h);
            // A turned view is another position (design/view-rotation.md); unturned, the hash it was.
            if rot_bits != 0 {
                rot_bits.hash(&mut h);
            }
            h.finish()
        };
        // Stage 3's caps (`value_refresh` limits 2 and 4): a value refresh's pass no larger than its cap,
        // nor than the start-up budget where the mode has no calibration, and the frame that opens one no
        // larger than the start-up budget.
        let value_cap = if value_pin {
            value_refresh::pass_cap(
                self.perf.value_limits[vsub].cap,
                self.perf.calibrated_mode(vsub),
                self.perf.bootstrap_steps(vsub),
            )
        } else if value_go {
            self.perf.bootstrap_steps(vsub)
        } else {
            0
        };
        let ChunkPlan { chunk_range, chunk_idx, probe_fired, pass: chunk_pass } = self.bp_chunk_tiling(
            center,
            magnification,
            pos_sig,
            interacting,
            resolution,
            gpu_iter,
            ss,
            spx,
            adm, // every pass is admitted (`tdr_steps` is the plan)
            tdr_allowed,
            max_tiles,
            chunk_over,
            chunk_mode == RenderMode::Floatexp,
            pin_frame,
            key_changed,
            tile,
            will_reproject,
            can_tile,
            tiling,
            fresh_res,
            view_key,
            offscreen,
            vidx,
            vs,
            value_pin,
            value_cap,
            pw,
        );
        // A whole frame at the panel's own resolution in one dispatch, no grid and no walk: a finished
        // picture, as a completed grid is. What the trap phase animation steps on
        // (`Perf::grid_done`): at one sample a pixel a cheap view never needs a grid, and waiting
        // for one stalled the animation to its timeout (2026-11-25).
        if !interacting && !will_reproject && !offscreen && tile.is_none() && chunk_range.is_none() && resolution.get() == view_key.3 {
            self.perf.grid_done[vidx] = Some(view_key);
        }
        let PresentGate { mut hold_copy, mut display_hold, mut pin_gate, aa_filter } =
            self.bp_present_gate(
                chunk_mode,
                chunk_over,
                chunk_range,
                probe_fired,
                tile_work,
                res_scale,
                interacting,
                offscreen,
                will_reproject,
                key_changed,
                gpu_iter,
                ss,
                spx,
                vidx,
                vs,
                vsub,
            );

        // Render path: 1 = direct df32 (shallow / unsupported formulas), 0 = df32
        // perturbation (fast, common deep range), 2 = floatexp perturbation (past df32's
        // ~1e30× exponent limit → extreme depth, ~1.7× costlier so only when needed).
        let mode = self.live_render_mode(fractal, julia, magnification);
        let precision = fractadyne_core::precision_for_octaves(log2mag.max(0.0).ceil() as u64);
        let vi = view_id as usize;

        // Honor a pan reprojection only at deep zoom (the shallow direct path is cheap + already
        // detailed) and only once a reference orbit exists to have produced the frozen texture.
        // Mutable: also set below to freeze the last good frame while an off-thread recompute is in
        // flight and the cached reference has drifted fully out of view (extreme depth), so the
        // view holds instead of flashing blank.
        // The same rule `will_reproject` sized this frame by (`frame_plan::honors_caller_reprojection`).
        let mut reproject = reproject.filter(|_| {
            crate::render::frame_plan::honors_caller_reprojection(!mode.is_direct(), self.ref_cache[vi].ref_pt.is_some())
        });
        // A pan drag's frame computes no reference offset: its params describe no real frame.
        let caller_pan = reproject.is_some();
        // Reprojection scale about the view center: 1.0 for a pan (drag) reprojection; set <1.0 by
        // the freeze below to zoom the held frame as the view keeps diving (zoom-reprojection).
        let mut reproject_scale = 1.0_f32;
        // …and the turn between the held frame and the view (`frame_plan::hold_turn`; none for a pan).
        let mut reproject_turn = [0.0_f32; 2];
        // A worker frame adopted on this frame (`motion_worker`), and whether into the hold.
        let mut worker_adopt: Option<(std::sync::Arc<fractadyne_gpu::AdoptFrame>, bool, u64)> = None;

        let mut ref_offset = RefOffset::ZERO;
        let mut sa = fractadyne_core::SeriesSkip::NONE;
        let mut bla = std::sync::Arc::new(Vec::new());
        let mut bla_on = 0u32;
        if mode.is_direct() {
            self.ref_cache[vi].growth_deferred = false; // no reference to clamp anything
        }
        if !mode.is_direct() && reproject.is_none() {
            // Install a finished off-thread recompute (if any) before deciding whether another is
            // needed, so the staleness/quality checks below see the fresh reference.
            // Install every stage the worker sends — a progressive cold start delivers a coarse
            // reference first, then the full one — draining all that arrived this frame and keeping
            // the channel open (Empty) until the worker finishes and drops the sender (Disconnected).
            // `take()` moves the receiver to a local so the `install_recompute(&mut self)` calls in
            // the loop don't conflict with a borrow of `self.recompute_rx`.
            if let Some(rx) = self.recompute_rx[vi].take() {
                loop {
                    match rx.try_recv() {
                        // Built for parameter values that have changed since (a formula slider): the
                        // orbit of another picture. Not dropped when they changed, so that a drag
                        // never runs more than one build for a view at a time: the next one, for the
                        // values as they are then, starts once this one is in.
                        Ok(res) if res.custom != self.custom_reference_key() => {
                            self.perf.other_values_refs[vi.min(1)] += 1;
                            refwaste_log("install", "OTHER-VALUES", res.ref_ms + res.series_ms + res.bla_ms);
                            bl::emit(vi, bl::Kind::RefDropped, res.blinken.0, res.blinken.1, 0.0);
                        }
                        Ok(res) => {
                            // Overtaken while it ran (`reactive_build_overtaken`): the installed
                            // reference fits this view better, so installing it would undo that.
                            let vc = &self.ref_cache[vi];
                            let view_dc = Self::bla_dc_max(span_mantissa, delta_exp).log2();
                            let (installed_lag, arriving_lag) =
                                (vc.bla_dc_max_log2 - view_dc, res.bla_dc_max_log2 - view_dc);
                            let overtaken = crate::tunables::cost().ref_overtaken_drop == 1
                                && reactive_build_overtaken(
                                    res.spawn_orbit_id < vc.orbit_id,
                                    vc.ref_pt.as_ref() == Some(&res.rp)
                                        && same_aux_lanes(
                                            self.coloring.orbit_stats(mode),
                                            (vc.bla_stripe_freq, vc.bla_stripe_tail),
                                            vc.bla_trap,
                                            (res.bla_stripe_freq, res.bla_stripe_tail),
                                            res.bla_trap,
                                        ),
                                    res.orbit_len > vc.orbit_len
                                        || res.prec > vc.orbit_prec
                                        || (vc.partial && !res.partial),
                                    installed_lag,
                                    arriving_lag,
                                );
                            if overtaken {
                                if crate::diag::trace_on("ref") {
                                    crate::diag::trace(
                                        "ref",
                                        format!(
                                            "overtaken install DROPPED v{vi}: len={} lag {arriving_lag:.2} (spawned at \
                                             orbit_id {}) vs installed lag {installed_lag:.2} (orbit_id {})",
                                            res.orbit_len, res.spawn_orbit_id, vc.orbit_id,
                                        ),
                                    );
                                }
                                self.perf.overtaken_installs[vi.min(1)] += 1;
                                refwaste_log("install", "OVERTAKEN", res.ref_ms + res.series_ms + res.bla_ms);
                                bl::emit(vi, bl::Kind::RefDropped, res.blinken.0, res.blinken.1, 0.0);
                            } else {
                                self.install_recompute(vi, res);
                            }
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                            self.recompute_rx[vi] = Some(rx); // still running → keep polling
                            break;
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => break, // done → leaves None
                    }
                }
            }
            // Drift = |center − reference| / span, both as 2^-delta_exp mantissas so the
            // ratio is exact at any depth (raw f64 differences underflow past ~1e308×).
            let drift = self.ref_cache[vi].ref_pt.as_ref().map(|r| {
                let dx = fractadyne_core::ref_offset_mantissa(&center_bf[0], &r[0], delta_exp, precision)
                    / span_mantissa.x;
                let dy = fractadyne_core::ref_offset_mantissa(&center_bf[1], &r[1], delta_exp, precision)
                    / span_mantissa.y;
                (dx.abs(), dy.abs())
            });
            // Recomputing the reference orbit is a slow bignum job. `best_reference`
            // legitimately sits up to ~0.4 span off-center, so we must NOT treat that
            // as stale (doing so caused a per-frame recompute loop). When settled we
            // recompute whenever the reference left the view or precision/iters grew.
            //
            // During motion we used to defer entirely (until "gone"), which left a
            // stale/out-of-view/low-precision reference → soft "impressionist" frames
            // while zooming. Now we ALSO refresh during motion when the reference is
            // out of view or under-precise, but **throttled** (≤ ~1 recompute / 90 ms)
            // so the bignum cost doesn't stall every frame — keeping deep zoom sharp
            // without tanking the frame-rate. (Affordable since the release build made
            // bignum ~8× faster.)
            // Refresh when the reference drifts past ~0.7 span off-center. best_reference sits at
            // ≤ ~0.4, and the perturbation stays clean out to ~1 span, so 0.7 leaves margin while
            // recomputing far less often than the old 0.5 — a tiny margin there meant a refresh
            // after almost any motion, which at shallow depth (recompute ≈ instant) churned the
            // reference every few frames and made crisp palettes (Binary) visibly stutter.
            let out_of_view = drift.is_none_or(|(dx, dy)| dx > 0.7 || dy > 0.7);
            // Once the reference is well outside the view (≫ the ~0.9 span best_reference normally
            // sits at), the perturbation δc is large enough to render wrong/glitchy. On a fast/deep
            // dive the async recompute can lag this far — freeze the last clean frame rather than
            // paint the bad one (see the reprojection freeze below). Kept conservative so normal
            // deep motion (reference merely drifting, still usable) isn't needlessly held.
            let mut too_stale = drift.is_some_and(|(dx, dy)| dx > 1.5 || dy > 1.5);
            // Octaves the view has zoomed *in* since the cached reference/BLA were built (BLA dc_max
            // scales with the view span, so its log2 drop = octaves of zoom-in). In floatexp (mode 2)
            // the iterate shader spins ~5 s/frame on a reference this depth-stale — measured spin
            // onset ≈ 3 octaves of lag (18 ms at lag 3.1, then 5167 ms the next frame). Since a
            // *centered* dive keeps `drift ≈ 0`, the positional `too_stale` above never fires, so this
            // is the signal that catches a fast zoom-in.
            let bla_active = mode.is_floatexp()
                && !self.ref_cache[vi].bla.is_empty()
                && self.ref_cache[vi].bla_dc_max_log2.is_finite();
            let depth_lag = if bla_active {
                self.ref_cache[vi].bla_dc_max_log2
                    - Self::bla_dc_max(span_mantissa, delta_exp).log2()
            } else {
                0.0
            };
            // Published for the playback pacer: script playback dilates the tour clock when this
            // lag says the async reference pipeline is falling behind the dive (see
            // `advance_playback`), so the screen keeps a fresh reference instead of a stale blur.
            self.ref_cache[vi].last_depth_lag = depth_lag;
            // While moving, tolerate the reference lagging in precision (it has 64 guard bits, good
            // for ~40 more octaves) so we don't rebuild the slow bignum orbit every octave — that
            // was the "zoom, pause, zoom" stepping on a deep dive. On settle we rebuild at the first
            // bit of lag so the still frame is at full precision. The orbit's iteration headroom
            // (`ref_build_iter`) covers the matching depth range, so iters rarely force a rebuild.
            let prec_headroom = if interacting { 32 } else { 0 };
            // Grow a TRUNCATED reference so it serves deeper pixels. A COMPLETE (escaped)
            // reference is already final — pixels past its escape rebase — so a rebuild would just
            // re-pick the same-length escaped orbit; gating on `partial` stops it firing EVERY
            // frame (which, at a location whose reference always escapes, re-picked a fresh
            // reference each frame → the deep-zoom "jumping").
            //
            // The comparison is against the stored LENGTH (what the orbit can actually serve), not
            // `orbit_iter` (the budget the build was FOR): a build truncated by the motion-time
            // `live_orbit_cap` records the full budget in `orbit_iter`, which made the truncation
            // invisible here — the cold-start reference at the e21000 tip built at 256k during the
            // brief boot "interacting" window and then never extended, clamping settled pixels
            // forever. Bounding by the CURRENT cap keeps it loop-free: while interacting at such a
            // view, `min(gpu_iter, cap) == orbit_len` and the gate stays quiet; on settle the cap
            // lifts, the gate fires once, and the extended build re-quiets it.
            let cap_now = live_orbit_cap(
                interacting && !holding_for_reference(vi, self.autopilot.active, self.autopilot.ref_wait.is_some()),
                ref_build_iter,
                self.ref_cache[vi].orbit_len,
            );
            // The device cap bounds what any build can store: without it in the comparison, a
            // budget above the hardware limit (e.g. 2M at extreme depth vs the ~928k binding cap)
            // re-fires forever against an orbit that can never get longer. The extension ask uses
            // `ref_build_iter` (the settled build target, appetite-based), not `gpu_iter`: at a
            // clamped view the budget is pinned by the clamp itself, and an ask that waits for the
            // budget can never grow (see `ref_build_iter`).
            let needs_quality = precision > self.ref_cache[vi].orbit_prec + prec_headroom
                || (self.ref_cache[vi].partial
                    && ref_build_iter.min(cap_now).min(orbit_len_cap())
                        > self.ref_cache[vi].orbit_len);
            // Published for the autopilot: the same growth test WITHOUT the motion cap. True while
            // this view's pixels are clamped short of what it asks for, by a truncated reference
            // whose growth waits for the view to settle - which a dive never does on its own.
            self.ref_cache[vi].growth_deferred = self.ref_cache[vi].partial
                && ref_build_iter.min(orbit_len_cap()) > self.ref_cache[vi].orbit_len;
            // Refresh whenever the reference has left the view or the depth/iters outgrew it. The
            // old motion throttle is gone: the recompute is now off-thread and gated to one job per
            // view (`recompute_rx`), so spawns are naturally paced by the compute itself — no need
            // to space them artificially (which only made deep references refresh more slowly).
            // In mode 2, refresh the reference/BLA as soon as it lags (off-thread, cheap) so fresh
            // references keep coming; freeze (below) just above that while each refresh lands. A
            // fresh install sits at depth_lag ≈ 1 (the BLA is built with 1 octave of dc_max headroom),
            // valid across a narrow window around it:
            //   depth_lag > 1.1  → zoomed IN past the headroom (the mode-2 shader starts to spin).
            //   depth_lag < 0.85 → zoomed OUT so the view span now EXCEEDS the BLA's dc_max at the
            //     edges: the perturbation applies BLA nodes outside their validity and renders block/
            //     "tile" artifacts. This was the e260 zoom-out tiling — a settled view sat at
            //     depth_lag 0.69 with an escaped reference and never rebuilt, because only the zoom-IN
            //     edge had a trigger. Rebuild whenever the BLA leaves the window in EITHER direction;
            //     the off-thread orbit-reuse rebuild is cheap and resets depth_lag to ≈ 1. (Lower
            //     bound 0.85: below the ≈1.0 fresh-install point with margin so it can't thrash, well
            //     above the measured 0.69 tiling onset so it rebuilds before artifacts show. Zoom-IN
            //     never drops below 1.0, so this leaves the dive path untouched.)
            let bla_out_of_range = bla_active && !(0.85..=1.1).contains(&depth_lag);
            // ⚠beta.97 SUPPRESSED this trigger whenever the orbit "could not grow" (partial +
            // ask ≤ cap), calling the rebuild futile. REVERTED here, measured: a rebuild that
            // cannot lengthen the orbit is NOT a no-op — it rebuilds the BLA at the CURRENT span,
            // which is the only thing that resets `depth_lag`, and (when the reuse is refused on
            // precision) it re-anchors the orbit at the depth's precision, renewing the
            // `REF_PREC_HEADROOM` band mid-glide. Suppressing it left the whole deep glide running
            // on a 30+-octave-stale BLA (`depth_lag 34`, every frame frozen and reprojected), and
            // pushed the expensive precision re-anchor into the HOLD, where it does not fit.
            // A/B on `validation/e72-handoff.toml` with `FRACTADYNE_NO_PREFETCH=1` (2026-08-14),
            // everything else equal — suppression ON: hold-e82 warn, orbit 1,208,193 against a
            // 2,000,000 ask, 42.7 s stale, 247 s of wall clock. Suppression OFF: hold-e82 ok,
            // orbit 2,008,193, 0 ms stale, 197 s — 50 SECONDS FASTER, because the ~900 ms BLA
            // rebuilds it "saves" are cheaper than the from-scratch build they defer.
            // The 91-cycle burn that motivated the suppression was the TRUNCATION loop above
            // (a motion rebuild capped below the installed orbit), fixed in `live_orbit_cap`.
            let recompute = out_of_view || needs_quality || bla_out_of_range;
            // Whether the series approximation applies to this view (bundled into the recompute).
            // BLA subsumes SA (see `export_reference_inputs`): when this view builds a BLA tree,
            // skip the SA coefficient pass — it's the dominant deep build cost (~9.4 s at 1e1105×)
            // for a skip BLA already provides (gpu-it 22→27 ms). SA stays on where BLA can't go
            // (mode 0, Multibrot, BLA off/aux-gated), where it remains the only iteration skip.
            let bla_will_build = self.bla_eligible(mode, julia);
            let do_sa = (!mode.is_direct())
                && !julia
                && fractal.caps().series_approximation
                && !self.coloring.orbit_stats(mode).blocks_iter_skip()
                && self.render_cfg.series_approx
                && !bla_will_build;
            if recompute {
                // The recompute (reference orbit + SA + BLA, all bignum) is the deep-zoom stall.
                // Run it OFF the render thread: keep drawing with the cached reference and install
                // the result when it lands (polled above). Only the very first reference (nothing
                // cached to draw with) is computed synchronously. Build to `ref_build_iter` (a bit
                // past what the pixels need) so the orbit serves a range of depths without rebuild.
                // Deep-dive reuse: on a deeper-zoom refresh at a still-in-view reference (NOT an
                // out-of-view re-anchor), hand the worker the cached orbit so it can EXTEND it rather
                // than recompute every bignum step. The worker re-validates drift/precision and falls
                // back to a fresh build otherwise. A truncated orbit is EXTENDED; a complete (escaped)
                // orbit is reused AS-IS (keeps the same reference, avoiding a re-pick jump) — both
                // qualify. Only a cold reference (no orbit/tail) has none.
                let reuse = if out_of_view {
                    None
                } else {
                    let vc = &self.ref_cache[vi];
                    match (vc.ref_pt.clone(), vc.orbit_tail.clone()) {
                        (Some(point), Some(tail)) if !vc.orbit.is_empty() => {
                            Some(ReuseRef { point, prefix: vc.orbit.clone(), tail, prec: vc.orbit_prec })
                        }
                        _ => None,
                    }
                };
                let bid = bl::next_build_id();
                let inputs = RecomputeInputs {
                    origin: "live",
                    blinken: (bl::RefRole::Live as u32, bid),
                    center_bf: center_bf.clone(),
                    span,
                    span_mantissa,
                    delta_exp,
                    gpu_iter: ref_build_iter,
                    // Motion: the short `LIVE_REF_CAP` reference (cheap refresh builds keep the
                    // dive responsive). Settled: follow the budget, so a non-escaping reference
                    // can serve the boosted iteration count instead of clamping pixels to a short
                    // orbit (the spar "blobs") — see `live_orbit_cap` and the gate above.
                    orbit_len_cap: cap_now,
                    precision,
                    julia,
                    formula: self.fractal.formula_id(),
                    custom: self.custom_reference_formula_for(self.fractal),
                    // The live view's references carry the masses at any depth (design/masses.md §14).
                    masses: self.masses_now(),
                    julia_c: self.julia_c,
                    do_sa,
                    bla_dc_max: bla_will_build
                        .then(|| Self::bla_dc_max(span_mantissa, delta_exp).mul_pow2(1.0)),
                    stripe_freq: self.bla_lane_freq(),
                    stripe_tail_alpha: self.bla_tail_alpha(),
                    trap: self.coloring.trap(),
                outline: self.coloring.outline_for(self.coloring.trap()),
                    reuse,
                    stop_at: None,
                    spawn_orbit_id: self.ref_cache[vi].orbit_id,
                    nucleus: nucleus_pick_live_enabled(),
                };
                // Anti-churn backstop: never respawn more than ~60×/s (spaced ≥ 16 ms). The wider
                // `out_of_view` above already keeps refreshes infrequent; this just guards against a
                // pathological every-frame respawn storm (which backs up GPU orbit uploads and can
                // freeze the UI) without throttling legitimate refreshes enough to be visible.
                let spawn_ok = self.ref_cache[vi]
                    .last_recompute
                    .is_none_or(|t| t.elapsed().as_millis() >= 16);
                // A cold start (no reference yet) bypasses the anti-churn throttle so it spawns at
                // once — otherwise a jump landing within 16 ms of the last recompute could leave the
                // view with no reference AND no in-flight job, and if nothing requests a repaint it
                // would sit stuck. (The `recompute_rx.is_none()` guard still prevents a spawn storm.)
                let cold = self.ref_cache[vi].ref_pt.is_none();
                // A build parked behind a pin is as good as in flight: the trigger that asked
                // for it is still true and would otherwise respawn it every 16 ms.
                if self.recompute_rx[vi].is_none()
                    && self.pending_install[vi.min(1)].is_none()
                    && (spawn_ok || cold)
                {
                    // Off-thread even for the COLD START (ref_pt is None). It used to run INLINE here,
                    // which froze the UI ("Not Responding") for the full bignum build on every discrete
                    // jump — goto, bookmark load, undo/redo, formula switch, and every deep dual-Julia
                    // hover frame. Now the frame below freezes the last good frame (or blanks a truly
                    // fresh view) via reprojection until the job lands, and the event loop keeps
                    // repainting while `recompute_rx[vi]` is in flight — so the window stays responsive.
                    let (tx, rx) = std::sync::mpsc::channel();
                    // Fire-and-forget worker. `let _ = tx.send` deliberately discards the send:
                    // if the receiver was dropped (view/formula change → `drop_ref_caches`) the
                    // worker is orphaned and its result is stale. This is NOT a leak — the thread
                    // runs the bignum orbit to completion then exits; the only cost is bounded,
                    // self-terminating CPU on a superseded reference (a cooperative-cancel
                    // AtomicBool is deferred until profiling shows it matters). Spawn is guarded by
                    // `recompute_rx[vi].is_none()`, so receivers never accumulate.
                    // Progressive (coarse-then-full) only for a genuine cold start, and NOT for the
                    // live unpinned dual-Julia hover (view 1) which re-invalidates on every cursor
                    // move — staging there would keep burning full builds on an already-stale c — nor
                    // during tours (which re-invalidate per keyframe). Shallow views auto-skip inside
                    // the worker (COARSE_ITER exceeds their gpu_iter).
                    let progressive = cold
                        && !(self.dual && vi == 1 && self.julia_pin.is_none())
                        && !self.tour_playing();
                    // ⭐WHY this reactive build was spawned, and under which cap. The e72 deadlock
                    // (TODO.md) turns on one bit: a settled deep hold that still reports
                    // `interacting` runs the MOTION cap, so the extension targets BELOW the orbit
                    // it already has. The result lines downstream show the cap but not the state
                    // that chose it, nor which of the three triggers fired.
                    if crate::diag::trace_on("ref") {
                        crate::diag::trace(
                            "ref",
                            format!(
                                "spawn [live] v{vi}: interacting={interacting} cap_now={cap_now} \
                                 ref_build_iter={ref_build_iter} orbit_len={} partial={} \
                                 | out_of_view={out_of_view} needs_quality={needs_quality} \
                                 bla_out_of_range={bla_out_of_range} (depth_lag {depth_lag:.2})",
                                self.ref_cache[vi].orbit_len,
                                self.ref_cache[vi].partial,
                            ),
                        );
                    }
                    bl::emit(vi, bl::Kind::RefLaunch, bl::RefRole::Live as u32, bid, log2mag as f32);
                    spawn_named("fd-ref-live", move || {
                        fractadyne_core::worker_priority::enter_background();
                        let _busy = crate::blinken::registry::busy(crate::blinken::registry::Role::Reference);
                        recompute_worker_staged(inputs, tx, progressive);
                    });
                    self.perf.build_count += 1;
                    self.recompute_rx[vi] = Some(rx);
                }
                // else: a recompute is already in flight (or throttled) — use the cached reference.
            }
            // Freeze (reproject, which skips the expensive floatexp iterate) rather than paint with a
            // depth-stale reference. Three triggers combine into `too_stale`:
            //  • `drift > 1.5` (above): the reference drifted out of view → δc too large → glitchy.
            //  • `reuse_hold` (decided above): the REUSE-FIRST hold — scale/pan the last good frame to
            //    follow the zoom rather than re-iterate, until it has drifted REFRESH_OCTAVES, then take
            //    one real frame. Applies to both df32 and (since v0.1.58) floatexp. `!stepping` there
            //    lets the autopilot's stepped dive render real frames between jumps.
            //  • `depth_lag > DEEP_LAG_HOLD`: octaves the view has zoomed past the cached BLA's build
            //    depth (its dc_max shrinks with the span). The reference stays USABLE far past a fresh
            //    install (~1 octave of headroom): the mode-2 shader only starts spinning near ~3 octaves
            //    of lag, and even that is now TDR-bounded to ~0.85 s (not the old ~5 s "Not Responding"
            //    hang). This used to hold at 1.2 — barely past the 1.1 the recompute SPAWNS at — so on a
            //    fast dive past ~1e58× the ~15–30 ms rebuild couldn't land in that 0.1-octave window and
            //    the view held (blocky) until you paused for it to catch up. Holding at 1.8 keeps the
            //    frame rendering real (if progressively-less-skipped) detail while the off-thread rebuild
            //    catches up, so a continuous dive stays sharp far deeper; beyond it, a depth-matched
            //    reference lands and the view snaps to full sharpness. (`is_direct`, mode 1 <1e4×,
            //    re-renders every frame — cheap, sharp, no frozen texture to reproject.)
            too_stale = too_stale || reuse_hold || depth_lag > DEEP_LAG_HOLD;
            // ⭐SERIES COLLAPSE (`series_collapse`, crash-1792627197): the series this frame applies
            // leaves its pixels far more of the reference to iterate than the last real frame's did
            // — a cost the NOMINAL budget cannot see. Treated as an arithmetic-mode switch is: the
            // budget is unmeasured again (the next frame opens at the bootstrap and re-climbs on
            // readings of THIS regime), and this frame, whose dispatch was sized above on the old
            // regime's budget, holds the last good frame instead of iterating. Decided here, after
            // this frame's reference install, so a reference that brings no series is caught too —
            // and one that brings a series walked for a view this one has outgrown (`drop_series_past_radius`:
            // a reference built during a fast zoom-out lands with the series of the view it was
            // spawned at).
            self.drop_series_past_radius(vi, &center_bf, delta_exp, precision, span_mantissa);
            let series = self.live_series(vi, mode, julia, do_sa);
            if !offscreen && self.ref_cache[vi].ref_pt.is_some() {
                let rc = &self.ref_cache[vi];
                let (_, shader_iter, skip) = shader_series(false, true, rc.partial, gpu_iter, rc.orbit_len, series.skip);
                let share = series_share(shader_iter, rc.orbit_len, skip);
                if series_collapse(self.perf.series_share[vi.min(1)], share) {
                    self.series_collapse_reset(vi, share, skip);
                    too_stale = true;
                }
            }
            // ⭐A FRAME SIZED AS A REPROJECTION HOLDS (2026-11-18; `frame_plan::hold_unreferenced`).
            // Planned as a reprojection because the view had no reference, this frame's size is the
            // frozen budget — the OLD mode's, at a mode switch. If the reference installed above,
            // nothing here was stale and the frame used to ITERATE at that size, past the new mode's
            // ceiling: the maintainer's session (b6907, 2941×1988 panel) entered df32 at 2^13.5 and
            // dispatched 5.15e10 steps sized by direct's 7.48e10 (df32's ceiling: 1.449e10) — a 400.6 ms
            // pass, a 416 ms freeze, and the reading, priced against the 9.19e8 opening, marked the
            // budget CONVERGED at it, so it sat at 1.7% of the panel for 6 s. The same in b6890
            // (5.07e10). Hold it as the series collapse does; the next frame is sized by this mode.
            if !offscreen
                && crate::render::frame_plan::hold_unreferenced(
                    will_reproject,
                    planned_frozen,
                    is_pert,
                    planned_had_ref,
                    self.ref_cache[vi].ref_pt.is_some(),
                )
            {
                too_stale = true;
            }
            // ⭐…and so does one whose walk RESUMES against a reference that installed after it was
            // planned (2026-12-09; `frame_plan::hold_stale_walk`): the 2.37e4000x `--shot`'s
            // `⚠WALK STATE GONE` and its black frame. The next frame plans a walk for this reference.
            if !offscreen
                && crate::render::frame_plan::hold_stale_walk(
                    will_reproject,
                    chunk_range,
                    planned_orbit,
                    self.ref_cache[vi].orbit_id,
                )
            {
                too_stale = true;
            }
            // ⚠"Prefer detail" does NOT add a freeze here. Its first cut did — every interacting
            // frame froze — which disabled the reuse-hold's REFRESH_OCTAVES cadence entirely, so a
            // continuous dive just magnified the frozen frame into ever-larger blocks (field
            // report: giant pixels at 3.5e12× despite the toggle). The existing reuse-hold already
            // holds + reprojects between refreshes; prefer-detail instead pins the REFRESH frames
            // to native resolution (see `res_scale`), so the streamed detail is full-res and the
            // hold never magnifies more than REFRESH_OCTAVES (×1.4) past a sharp frame.
            // At extreme depth the recompute can take long enough that a fast/continuous dive
            // drifts the cached reference too far off-center before a fresh one lands — rendering
            // with it is dark/glitchy (the "screen goes black" while zooming). Instead freeze the
            // last clean frame (via the reprojection path: prepare skips the re-iterate and holds
            // the frozen texture) until a fresh reference installs and the view snaps to it. NOT
            // gated on a job being in flight — the recompute throttle can leave gaps where nothing
            // is pending yet the reference is already too stale to paint. Only when a prior
            // reference exists (the cold start renders synchronously instead).
            //
            // Zoom-reprojection: rather than holding the frozen frame static, scale + pan it to
            // follow the zoom/motion since it was rendered, so the held detail keeps zooming
            // smoothly until the fresh reference lands and the view snaps to it. The transform maps
            // the current view back into the frozen texture (see the color shader):
            //   uv_scale = span_now/span_frozen = 2^(l2_frozen − l2_now)   (≤ 1 as we dive in)
            //   uv_off   = −pan_current · uv_scale,  pan_current = (center_now − center_frozen)/span
            // (y flips: complex-y is up, screen-uv-y is down.)
            // Freeze (reproject the last good frame) when the cached reference is too stale to paint,
            // OR when there is NO reference yet (cold start now runs off-thread — hold instead of
            // iterating with no orbit). A fresh view with nothing rendered falls to the static hold /
            // blank below.
            if too_stale || self.ref_cache[vi].ref_pt.is_none() {
                // Placed by the view that drew the texture, a DIRECT frame's included (the first deep
                // frames after Home): by the last deep frame's, Home's picture went wherever that
                // view's would have, for a place elsewhere off the screen, a flat field.
                let (held, span) = (self.ref_cache[vi].drawn_view(), (span_mantissa.x, span_mantissa.y));
                match held.map(|h| self.place_held(vi, Some(&h), &center_bf, log2mag, delta_exp, span, precision, false)) {
                    Some(([ox, oy, scale], turn)) => {
                        // uv_scale = span_now/span_frozen = 2^(l2_frozen − l2_now); ≤ 1 as we dive in.
                        // The lower bound must stay tiny: `uv_off` below is `px · scale`, so if `scale`
                        // is clamped ABOVE its true value (while the view keeps diving) the held frame
                        // translates by too much and visibly SLIDES/jitters. The old 1e-4 floor (≈13
                        // octaves of frozen-drift) was hit whenever the off-thread rebuild fell behind on
                        // a fast dive past ~1e100×, producing exactly that. f32 represents down to ~2^-126,
                        // so floor at 2^-40 (~40 octaves — unreachable in a real dive) → the reprojection
                        // stays correctly positioned; a very stale frozen frame just magnifies (blocky)
                        // in place instead of sliding.
                        // scale = 2^(l2_frozen − l2_now): ≤ 1 zooming IN (frozen frame magnifies),
                        // > 1 zooming OUT (frozen frame shrinks toward center, the average fills the
                        // revealed border). The old upper clamp of 1.0 pinned zoom-out reprojection at
                        // 1:1 — the held frame stayed full-size instead of shrinking, so a zoom-out
                        // held its stale (too-magnified) detail until the refresh snapped it smaller.
                        // Allow > 1; the shader maps out-of-[0,1] samples to the frame average, so a
                        // very stale zoom-out just shows a shrinking patch on the average field. Bounds
                        // stay finite for f32 (2^±40, ~40 octaves — unreachable in a real drift).
                        // ⭐**The floor depends on HOW the view got here.** A 100× click-to-zoom
                        // moves 6.64 octaves in one frame, and magnifying the held frame by that
                        // leaves an 11-pixel patch covering the panel — flat, and black if the
                        // patch was dark (the 2026-09-17 "sometimes goes black" report, caught in
                        // the act at 2^174 on 2026-09-18). A dive, by contrast, must keep its true
                        // scale or the held frame slides. `hold_scale_floor` owns that split, and
                        // `frame_plan::hold_transform` keeps the offset at the true scale either way.
                        reproject_scale = scale;
                        reproject_turn = turn;
                        reproject = Some([ox, oy]);
                    }
                    None => reproject = Some([0.0, 0.0]), // nothing rendered yet → static hold
                }
            }
            // ---- what did this frame actually PRESENT? (2026-09-17: "goes black on space") ----
            //
            // ⛔**There is more than one way for this view to go black, and they need different
            // fixes**, so the report has to name which one happened rather than be argued about:
            //   • `held=static` — a hold with NO frozen content behind it. That IS a black frame:
            //     the display serves a texture nothing has written.
            //   • `held=reproject` with a large `gap` — the last good frame stretched so far it
            //     reads as mush rather than black.
            //   • `real` frames while `drift` is large — painted with an out-of-view reference,
            //     which `too_stale`'s own comment describes as "dark/glitchy".
            // The triggers are printed alongside so the cause arrives with the symptom.
            if interacting && self.perf.glide_probe_left[vi] > 0 {
                self.perf.glide_probe_left[vi] -= 1;
                let held = match (reproject.is_some(), self.ref_cache[vi].has_drawn()) {
                    (false, _) => "real",
                    (true, true) => "reproject",
                    (true, false) => "static(BLACK)",
                };
                crate::diag::log_line(
                    "glide",
                    &format!(
                        "v{vi} f{} present={held} at 2^{log2mag:.4} — too_stale={too_stale} \
                         drift={} reuse_hold={reuse_hold} depth_lag={depth_lag:.2} mode={} \
                         gap={:.2} oct shown_mag={:.1}x ref={}",
                        self.perf.frame_idx,
                        drift.map_or("none".to_string(), |(x, y)| format!("{:.2},{:.2}", x, y)),
                        mode as u32,
                        self.ref_cache[vi].drawn_view().map_or(0.0, |d| log2mag - d.l2),
                        // What the held frame is ACTUALLY magnified by after `hold_scale_floor`.
                        // `gap` is the raw discrepancy; this is the transform that reached the
                        // screen, so the two together say whether the clamp bound this frame.
                        if reproject.is_some() { 1.0 / reproject_scale.max(1.0e-30) } else { 1.0 },
                        if self.ref_cache[vi].ref_pt.is_some() { "yes" } else { "NONE" },
                    ),
                );
            } else if !interacting {
                self.perf.glide_probe_left[vi] = crate::GLIDE_PROBE_FRAMES;
            }
            // ---- pinned refresh, commit point (option C, design/mode2-chunking.md §11) ----
            // Runs AFTER the freeze verdict, because a pin may only START on a frame that really
            // renders: `reuse_hold` is decided early, the chunk step late, and the freeze later
            // still — starting (or advancing) a pin on a frame that then reprojects would move
            // the cursor with no pass behind it.
            if pin_frame && reproject.is_some() {
                // Belt: the pre-step abandons on every input that could freeze a pin frame, so
                // this is unreachable by analysis — but if it ever fires, the cursor advanced
                // with no dispatch and the resume state is untrustworthy. Discard it.
                if self.perf.pin[vsub].take().is_some() {
                    bl::emit(vsub, bl::Kind::PinAbandon, bl::Abandon::Other as u32, 0, 0.0);
                }
                self.perf.chunk_cursor[vs] = 0;
                self.perf.chunk_walk_epoch[vs] = self.perf.chunk_walk_epoch[vs].wrapping_add(1).max(1);
                self.perf.chunk_running[vs] = None;
                self.perf.chunk_idx[vs] = 0;
                self.perf.chunk_pending[vs] = false;
                pin_frame = false;
                if crate::diag::trace_on("tile") {
                    crate::diag::trace(
                        "tile",
                        format!("pin-abandon v={vsub} f={} reason=Froze", self.perf.frame_idx),
                    );
                }
            }
            let pin_started = self.perf.pin[vsub].is_none()
                && !pin_frame
                && interacting
                && chunk_over
                && is_pert
                && reproject.is_none()
                && self.ref_cache[vi].frozen_center.is_some()
                && chunk_range.is_some_and(|[s, e]| s == 0 && e < gpu_iter);
            // Both pins, the whole frame's and the split's, capture this frame's view the same way;
            // only the split counters and the value flag differ (hygiene stage 4a, APP-14).
            let pin = |split, split_next, value| PinnedRefresh {
                center_bf: center_bf.clone(),
                center,
                span,
                magnification,
                log2mag,
                rotation: view_rot,
                values: values_now,
                upp_l2,
                eff_iter,
                gpu_iter,
                resolution,
                panel: panel_res,
                ss,
                orbit_id: self.ref_cache[vi].orbit_id,
                orbit_len: self.ref_cache[vi].orbit_len,
                ref_pt: self.ref_cache[vi].ref_pt.clone(),
                clamped: ref_clamps(self.ref_cache[vi].partial, self.ref_cache[vi].orbit_len, gpu_iter),
                started_frame: self.perf.frame_idx,
                split,
                split_next,
                value,
            };
            if pin_started {
                // PIN-START: this frame is a real chunked refresh that cannot complete in one
                // pass (`e < gpu_iter`; a single-pass refresh stays exactly as it always was).
                // Capture the view — this frame's locals ARE the pinned view — commit the first
                // pass's cursor bookkeeping (the interacting chunk block deliberately skipped
                // it), and gate the display on the snapshot `hold_copy` takes this same frame,
                // which still holds the last COMPLETE frame because held frames do not iterate.
                // The frozen latch below is deferred until adoption.
                //
                // Its escape-range reading is therefore NOT the picture on screen: the chunk block
                // counted this frame as a displayed motion preview, which it stops being here.
                self.perf.norm_complete_submit[vs] = false;
                let end = chunk_range.unwrap()[1];
                self.perf.pin[vsub] = Some(pin(0, 0, value_go));
                bl::emit(vsub, bl::Kind::PinStart, gpu_iter, bl::pack_res(resolution[0], resolution[1]), 0.0);
                bl::emit(vsub, bl::Kind::PinPass, 0, end, 0.0);
                self.perf.chunk_cursor[vs] = end;
                self.perf.chunk_walk_epoch[vs] = self.perf.chunk_walk_epoch[vs].wrapping_add(1).max(1);
                self.perf.chunk_running[vs] = None;
                self.perf.chunk_idx[vs] = 1;
                self.perf.chunk_pending[vs] = true;
                self.perf.chunk_dirty[vsub] = true;
                // The opening pass is in the queue like any pin pass: price it by completion
                // and hold the second pass until it lands (see `Perf::pin_inflight`).
                self.perf.chunk_inflight[vs] = Some((end, chunk_band_of(0) as u8, 0.0, false));
                self.perf.pin_inflight[vs] = self.perf.pin_inflight[vs].saturating_add(1);
                self.perf.pin_reg_pending[vs] = self.perf.pin_reg_pending[vs].saturating_add(1);
                self.perf.pin_dispatch_at[vs] = crate::app_micros();
                self.perf.pin_pass_steps[vs] = self.perf.fe_steps_last[vs];
                self.perf.pin_pass_frame[vs] = self.perf.frame_idx;
                self.perf.pin_pass_gpu_ms[vs] = -1.0;
                // A value refresh's cap starts at its first pass (`value_refresh::Limits::begin`).
                if value_go {
                    let (frame, steps, at) = (self.perf.frame_idx, self.perf.pin_pass_steps[vs], self.perf.pin_dispatch_at[vs]);
                    let px = spx.saturating_mul(u64::from(ss).pow(2));
                    self.perf.value_limits[vsub].begin(frame, steps, px, at);
                }
                // The display gate engages NOW — the early decision could not see a start.
                // `hold_active` was cleared there this frame, so the snapshot is fresh by
                // construction (it must be: this pass is about to compose over the texture).
                // ⭐…and only of a texture KNOWN to hold a picture. The texture here is the last
                // adopted frame (verified by its own reading) or a complete unchunked one; an
                // abandoned walk's residue keeps `hold_active` up and the older snapshot with it.
                // With nothing verified and no snapshot, the display shows this walk live — the
                // cold-start fallback, and the one case a blank can still reach the screen.
                let live_ok = self.perf.content[vs.min(1)].live_verified();
                hold_copy = !self.perf.hold_active[vs] && live_ok;
                if hold_copy {
                    self.perf.content[vs.min(1)].hold_verified = true;
                }
                self.perf.hold_active[vs] = true;
                display_hold = true;
                pin_gate = true;
                if crate::diag::trace_on("tile") {
                    crate::diag::trace(
                        "tile",
                        format!(
                            "pin-start v={vsub} f={} ask={gpu_iter} step0={end} res={}x{} ss={ss} \
                             snapshot={} live_ok={live_ok} hold_ok={}",
                            self.perf.frame_idx,
                            resolution[0],
                            resolution[1],
                            if hold_copy { "fresh" } else { "kept" },
                            self.perf.content[vs.min(1)].hold_verified,
                        ),
                    );
                }
            }
            // ---- SPLIT refresh, commit point (`PinnedRefresh::split`) ----
            // A split pass that really renders (the freeze verdict kept it) advances its pin, or
            // starts one: the first set renders this frame at the live view, which becomes the
            // pin's; the display serves the hold snapshot — taken this same frame, before the pass
            // lands — until every set has run, and the frozen latch below waits for adoption.
            let mut split_started = false;
            if let Some([k, j]) = split_pass.filter(|_| reproject.is_none()) {
                if split_frame {
                    if let Some(p) = self.perf.pin[vsub].as_mut() {
                        p.split_next = j + 1;
                    }
                } else if self.perf.pin[vsub].is_none() {
                    split_started = true;
                    self.perf.norm_complete_submit[vs] = false;
                    self.perf.pin[vsub] = Some(pin(k, 1, false));
                    self.perf.chunk_dirty[vsub] = true;
                    // The display gate, exactly as a walk's pin-start takes it: a snapshot only of
                    // a texture known to hold a picture (the last live frame, or an adopted split).
                    let live_ok = self.perf.content[vsub].live_verified();
                    hold_copy = !self.perf.hold_active[vs] && live_ok;
                    if hold_copy {
                        self.perf.content[vsub].hold_verified = true;
                    }
                    self.perf.hold_active[vs] = true;
                    display_hold = true;
                    pin_gate = true;
                    bl::emit(vsub, bl::Kind::PinStart, gpu_iter, bl::pack_res(resolution[0], resolution[1]), 0.0);
                }
                bl::emit(vsub, bl::Kind::SplitPass, j, k, 0.0);
                if crate::diag::trace_on("live") {
                    crate::diag::trace(
                        "live",
                        format!(
                            "split v={vsub} f={} pass {j}/{k}{} res={}x{}",
                            self.perf.frame_idx,
                            if split_started { " start" } else { "" },
                            resolution[0],
                            resolution[1],
                        ),
                    );
                }
            }
            // ---- a motion refresh from the second GPU (`motion_worker`, design/multi-gpu-live.md L3) ----
            // Decided here, where this frame's kind is known, and before the snapshot transforms
            // below, which read the frozen bookkeeping it moves. Into the live texture, the frame
            // it shows (or snapshots, at a pin start) becomes the worker's; into the hold, the pin
            // composing underneath carries on. Either way the display reprojects it from its own
            // view, and this device's refresh clock (`local_l2`) does not move.
            let real_frame = reproject.is_none() && !pin_frame && !pin_started && !split_started;
            // On a pin frame the locals describe the pinned view; the live one was saved.
            let l2_now = if pin_frame { live_l2 } else { log2mag };
            if let Some((d, into_hold)) = self.live_take(
                vi,
                interacting,
                l2_now,
                real_frame,
                display_hold,
                hold_copy,
                values_now,
            ) {
                let t = &d.ticket;
                // With stage 3 on it is a picture of the values this frame draws (`takes_values`); off,
                // its values are not followed, as before.
                self.ref_cache[vi].shown_values = self.perf.value_motion.then_some(t.values);
                self.perf.texture_value_pic[vi] = false;
                self.ref_cache[vi].frozen_center = Some(t.center_bf.clone());
                self.ref_cache[vi].frozen_l2 = t.log2mag;
                self.ref_cache[vi].frozen_rot = t.rotation;
                self.ref_cache[vi].direct_view = None;
                self.ref_cache[vi].frozen_at = Some(Instant::now());
                self.ref_cache[vi].frozen_frame = t.frame;
                self.ref_cache[vi].frozen_res = t.res_log2;
                self.ref_cache[vi].frozen_by_worker = true;
                self.perf.hold_jump[vi.min(1)] = false;
                self.perf.content[vsub].note_adopt(crate::app_micros());
                bl::emit(vi, bl::Kind::WorkerFrame, into_hold as u32, 0, 0.0);
                self.uitest_note_worker_frame(vi, t.res);
                if into_hold {
                    self.perf.content[vsub].hold_verified = true;
                    self.perf.hold_view[vs] = self.ref_cache[vi].drawn_view();
                    self.perf.hold_values[vs] = self.perf.value_motion.then_some(t.values);
                    self.perf.hold_value_pic[vs] = None;
                } else {
                    // Complete by construction, and checked to hold a picture on the worker.
                    let ct = &mut self.perf.content[vsub];
                    ct.live_tag = crate::motion_worker::LIVE_TAG_BIT | t.gen;
                    ct.live_complete = true;
                    // Its pixels are wholly the worker's view, which no `pos_sig` of this device
                    // names: name them with the render's own tag (`MandelbrotParams::adopt_stamp`).
                    ct.live_stamp = ct.live_tag;
                    // The GPU ends any walk of its own as it takes the frame in.
                    self.perf.walk_state_gone[vs] = true;
                    if !display_hold {
                        // Nothing gates the display: the texture it reprojects is now whole, and
                        // this frame's transform is taken from the worker frame's view.
                        self.perf.chunk_dirty[vsub] = false;
                        let px = fractadyne_core::ref_offset_mantissa(&center_bf[0], &t.center_bf[0], delta_exp, precision)
                            / span_mantissa.x;
                        let py = fractadyne_core::ref_offset_mantissa(&center_bf[1], &t.center_bf[1], delta_exp, precision)
                            / span_mantissa.y;
                        let ([ox, oy, scale], turn) =
                            self.hold_transform_for(vi, t.log2mag - log2mag, (px, py), t.rotation, false);
                        reproject_scale = scale;
                        reproject_turn = turn;
                        reproject = Some([ox, oy]);
                    }
                }
                if crate::diag::trace_on("live") {
                    crate::diag::trace(
                        "live",
                        format!(
                            "worker v={vi} f={} adopt frame of f{} into the {} ({:.0} ms old, lag {:.2} oct, {}x{})",
                            self.perf.frame_idx,
                            t.frame,
                            if into_hold { "hold" } else { "live texture" },
                            t.at.elapsed().as_secs_f64() * 1000.0,
                            log2mag - t.log2mag,
                            t.res[0],
                            t.res[1],
                        ),
                    );
                }
                // ⭐ITS PALETTE RANGE. The window's normalization learns the escape range from its OWN
                // passes; while the worker supplies the frames on screen the window's refreshes are
                // superseded before they complete, and the range stayed where the zoom began — on a
                // user's dive it read 63..552 for 87 s while the picture's escapes rose past 1778
                // (2026-10-18), every pixel above the window's top: flat, low contrast. So the
                // frame's own range is a reading — complete, and of the view (`norm_sig_submit`) — and
                // a frame going into the hold is seen under its own map: the hold's map stays frozen
                // against the walk composing underneath (U43), but this IS the picture shown.
                if let Some((mn, mx)) = d.esc_range {
                    use std::sync::atomic::Ordering::SeqCst;
                    let vb = vi.min(1);
                    // ⭐…WITH ITS HISTOGRAM, so the palette's top is taken from where this frame's
                    // picture escapes, as for the window's own frames (`norm_palette_top`). Without
                    // it every worker reading fell back to the frame's maximum, which the worker's
                    // full walks put at the ask beside a minibrot: 106 of 253 readings on the
                    // 2026-10-25 path, every one past 2^93.
                    if let Ok(mut h) = self.perf.norm_hist_sink[vb].lock() {
                        *h = d.esc_hist.clone();
                    }
                    self.perf.norm_sink[vb].store((u64::from(mn.to_bits()) << 32) | u64::from(mx.to_bits()), SeqCst);
                    self.perf.norm_complete_sink[vb].store(true, SeqCst);
                    self.perf.norm_sig_sink[vb].store(self.perf.norm_sig_submit[vb], SeqCst);
                    let top = norm_palette_top(mn, mx, d.esc_hist.as_ref(), crate::tunables::cost().norm_top_quantile);
                    if into_hold && top > mn && self.live_norm_window(vi).is_some() {
                        self.perf.hold_norm[vb] = Some((Some((mn, top)), self.norm_user_sig()));
                    }
                    if into_hold {
                        self.perf.hold_aa[vb] = Some(1);
                    }
                }
                let stamp = if into_hold { 0 } else { self.perf.content[vsub].live_stamp };
                worker_adopt = Some((d.frame, into_hold, stamp));
            }
            // Present-gate snapshot transform: captured ONCE from the same math as the freeze —
            // the snapshot holds the frame `drawn_view` still describes at this instant, and
            // the very next block overwrites that bookkeeping with the current view. The view is
            // static while gated (interaction breaks the gate), so the stored transform stays
            // valid for the whole composition.
            if hold_copy {
                let (held, span) = (self.ref_cache[vi].drawn_view(), (span_mantissa.x, span_mantissa.y));
                (self.perf.hold_uv[vs], self.perf.hold_turn[vs]) =
                    self.place_held(vi, held.as_ref(), &center_bf, log2mag, delta_exp, span, precision, false);
                self.perf.hold_view[vs] = held;
                // …and whose values it is, before the latch below names the texture's new ones.
                self.perf.hold_values[vs] = self.ref_cache[vi].shown_values;
                self.perf.hold_value_pic[vs] = self.perf.texture_value_pic[vi].then_some(self.perf.frame_idx);
            }
            // While a PIN (or its dirty residue) gates the display, the snapshot transform is
            // recomputed EVERY frame against the LIVE view — the frozen bookkeeping still
            // describes the snapshot's content precisely because the pin defers the latch below.
            // (The settled gate must capture once for the opposite reason: its compose iterate
            // overwrites `frozen_center` on its very first frame.) On pin frames the frame locals
            // describe the PINNED view, so the live values saved in the pre-step are used.
            if pin_gate && !hold_copy {
                let l2 = if pin_frame { live_l2 } else { log2mag };
                let cbf = live_center_bf.as_ref().unwrap_or(&center_bf);
                let (de, span, prec) = if pin_frame {
                    (live_de, (live_smx, live_smy), live_prec)
                } else {
                    (delta_exp, (span_mantissa.x, span_mantissa.y), precision)
                };
                let held = self.ref_cache[vi].drawn_view();
                (self.perf.hold_uv[vs], self.perf.hold_turn[vs]) =
                    self.place_held(vi, held.as_ref(), cbf, l2, de, span, prec, false);
            }
            // When this frame will actually re-iterate (not a freeze/pan reprojection), remember the
            // view it renders — the next freeze reprojects the resulting texture relative to it —
            // and WHEN, so the reuse-hold's time floor can age it (see `REFRESH_MAX_SECS`).
            // ⚠NOT on pin frames: the pin's passes compose a texture that is not yet complete —
            // the latch is DEFERRED to adoption (the §10 requirement: a partial refresh can never
            // become the held frame).
            if reproject.is_none() && !pin_frame && !pin_started && !split_started {
                // Gate observability (design/mode2-chunking.md §11, asserted by `--motiontest`):
                // DURING INTERACTION at a chunked view, count whether the texture this latch
                // adopts is COMPLETE. A chunked motion frame that latches with its range short of
                // the ask is the §9/§10 regression in one number — the partial frame becomes the
                // frozen texture and is reprojected as if it were real detail ("the interior
                // regions look mostly like noise"). Scoped to frames that had frozen content to
                // replace: a cold view latching its first (partial) frame is showing the best it
                // has, not discarding better. Settled progressions latch per pass by design (the
                // §11 recorded residual), so settled frames are deliberately not counted.
                if interacting && chunk_over && self.ref_cache[vi].frozen_center.is_some() {
                    let partial = chunk_range.is_some_and(|[_, e]| e < gpu_iter);
                    let ctr = if partial {
                        &mut self.perf.adopt_partial[vi]
                    } else {
                        &mut self.perf.adopt_complete[vi]
                    };
                    *ctr = ctr.wrapping_add(1);
                    if crate::diag::trace_on("tile") {
                        crate::diag::trace(
                            "tile",
                            format!(
                                "adopt v={vi} f={} partial={partial} range={chunk_range:?} \
                                 ask={gpu_iter}",
                                self.perf.frame_idx
                            ),
                        );
                    }
                }
                self.ref_cache[vi].shown_values = Some(values_now);
                self.perf.texture_value_pic[vi] = false;
                self.ref_cache[vi].frozen_center = Some(center_bf.clone());
                self.ref_cache[vi].frozen_l2 = log2mag;
                self.ref_cache[vi].frozen_rot = view_rot;
                self.ref_cache[vi].direct_view = None;
                self.ref_cache[vi].frozen_upp_l2 = upp_l2;
                self.ref_cache[vi].frozen_at = Some(Instant::now());
                self.ref_cache[vi].frozen_frame = self.perf.frame_idx;
                self.ref_cache[vi].frozen_res =
                    ((resolution[0] * ss.max(1)) as f64 / panel_res[0].max(1) as f64).log2();
                self.ref_cache[vi].frozen_by_worker = false;
                self.ref_cache[vi].local_l2 = log2mag;
                self.ref_cache[vi].local_at = Some(Instant::now());
                self.perf.hold_jump[vi.min(1)] = false;
                // A real latch re-synchronizes the frozen bookkeeping with the texture this frame
                // renders — any pin residue is settled (e.g. the un-chunked handoff's complete
                // render, or a cold view's honest first frame).
                self.perf.chunk_dirty[vsub] = false;
            }
            // δ = center − reference, carried as a mantissa scaled by 2^-delta_exp (O(1) in df32 at
            // any depth; the GPU re-applies the exponent). Skipped during a cold-start hold — no
            // reference yet, so this frame is a reprojection freeze and ref_offset stays ZERO/unused.
            if let Some(rp) = self.ref_cache[vi].ref_pt.as_ref() {
                let dx = fractadyne_core::ref_offset_mantissa(&center_bf[0], &rp[0], delta_exp, precision);
                let dy = fractadyne_core::ref_offset_mantissa(&center_bf[1], &rp[1], delta_exp, precision);
                ref_offset = RefOffset::from_df32(dx, dy);
            }
            // Series approximation travels with the reference (computed off-thread); read it back —
            // the one decided above for the series-collapse check (`live_series`).
            sa = series;
            // BLA tree, cached per reference: reused across frames (and pans — the conservative
            // `dc_max` is offset-independent) and rebuilt only when the orbit changes or the view
            // zooms out enough to need a larger `dc_max`. Removes the ~20 ms/frame rebuild while
            // never reusing a tree whose validity radii are too optimistic for the current view.
            if self.bla_eligible(mode, julia) {
                let oid = self.ref_cache[vi].orbit_id;
                let dc_max = Self::bla_dc_max(span_mantissa, delta_exp);
                let need_log2 = dc_max.log2();
                // Stripe and orbit-trap bake a live coloring param into their
                // aggregate lane — the stripe frequency, and the trap type — so a change to that
                // slider stales the tree (unlike TIA, whose aggregate is reference-intrinsic). Rebuild
                // when an accumulated statistic's param drifts; cheap (~20 ms, off the deep-zoom hot
                // path).
                let aux_stale = aux_lanes_stale(
                    self.coloring.orbit_stats(mode),
                    self.bla_lane_freq() as f32,
                    self.bla_tail_alpha(),
                    self.coloring.trap(),
                    &self.ref_cache[vi],
                );
                let vc = &self.ref_cache[vi];
                // Rebuild the GEOMETRY if the orbit changed or the current view needs a bigger dc_max
                // than the cached tree was built for (tiny epsilon guards float noise). A pure aux
                // change (only a coloring param moved) is handled by the cheap patch below instead.
                let geometry_stale = vc.bla_id != oid || need_log2 > vc.bla_dc_max_log2 + 1.0e-6;
                if geometry_stale {
                    let orbit = self.ref_cache[vi].orbit.clone();
                    // Build with 2× headroom (dc_max·2 ⇒ +1 in log2) so continuous zoom-out doesn't
                    // rebuild every frame; still valid (a larger dc_max only shrinks skip radii).
                    let build_dc = dc_max.mul_pow2(1.0);
                    let built = self.build_bla(&orbit, build_dc);
                    let (tail, lane) = (self.bla_tail_alpha(), self.bla_lane_freq());
                    let vc = &mut self.ref_cache[vi];
                    vc.bla = built.unwrap_or_else(|| std::sync::Arc::new(Vec::new()));
                    vc.bla_id = oid;
                    vc.bla_dc_max_log2 = build_dc.log2();
                    vc.bla_stripe_freq = lane;
                    vc.bla_stripe_tail = tail;
                    vc.bla_trap = Some(self.coloring.trap());
                } else if aux_stale && !self.ref_cache[vi].bla.is_empty() {
                    // ⭐Only a coloring param (stripe frequency / trap type) moved and the cached
                    // geometry is still valid: patch just the aggregate lanes in place rather than
                    // rebuilding the whole tree. The aggregates fold independently of the geometry
                    // and `dc_max` (see `bla_merge`), so this is BYTE-IDENTICAL to a full rebuild
                    // with the new params — while skipping every per-node FloatExp geometry op, the
                    // part that dominates a deep build (bla ms 163 → a handful at 1e148).
                    let orbit = self.ref_cache[vi].orbit.clone();
                    let aux = aux_agg_from_orbit(
                        &orbit,
                        self.bla_lane_freq(),
                        self.bla_tail_alpha(),
                        self.coloring.trap(),
                        self.coloring.outline_for(self.coloring.trap()),
                        fractadyne_core::formula::power(self.fractal.formula_id()),
                    );
                    let vc = &mut self.ref_cache[vi];
                    let mut buf = (*vc.bla).clone();
                    fractadyne_core::apply_bla_aux(&mut buf, &orbit, aux.clone());
                    vc.bla = std::sync::Arc::new(buf);
                    vc.bla_stripe_freq = aux.stripe_freq;
                    vc.bla_stripe_tail = aux.stripe_tail_alpha;
                    vc.bla_trap = Some(self.coloring.trap());
                }
                let vc = &self.ref_cache[vi];
                // INSTRUMENT: withhold the tree for the armed number of frames after a mode
                // switch, so the dispatch runs at full nominal cost exactly as it does when a
                // reference is replaced across the crossover. The tree itself is left intact and
                // cached — this suppresses its USE, so nothing has to be rebuilt afterwards and the
                // frames either side are otherwise unchanged.
                let suppressed = self.perf.frame_idx < self.perf.bla_suppress_until[vidx];
                if !vc.bla.is_empty() && !suppressed {
                    bla = vc.bla.clone();
                    bla_on = 1;
                }
            }
        }
        // ---- a DIRECT view's half of the same records ----
        // A direct view holds its last picture while it walks (`decide::decide_present`), and none of
        // the section above runs for it: its snapshot was displayed by the last DEEP hold's
        // transform, so after a jump between two deep views Home was drawn 8 times too large
        // until each of its walks ended (2026-11-29; PLUTO's RTX 3070, and any card whose Home takes
        // several passes). In the section's own order: the snapshot's place first, from the view
        // that drew it, then this frame's view, since its pass draws over that.
        // ⭐A snapshot KEPT while the view moved is placed again, from its own view, and stands across
        // a jump: a still view moves by nothing else, and the frames drawn under the hold since the
        // last jump had ended that one. Undone to Home part-way through another view, Home's own
        // picture stayed where it had been for that view.
        if mode.is_direct() {
            let drawn = self.ref_cache[vi].drawn_view();
            let here = Some(crate::DrawnView { center: center_bf.clone(), l2: log2mag, rot: view_rot });
            let moved = display_hold && !hold_copy && drawn != here;
            if hold_copy {
                self.perf.hold_view[vs] = drawn;
                self.perf.hold_values[vs] = self.ref_cache[vi].shown_values;
                self.perf.hold_value_pic[vs] = self.perf.texture_value_pic[vi].then_some(self.perf.frame_idx);
            } else if moved {
                self.perf.hold_jump[vi.min(1)] = true;
            }
            if hold_copy || moved {
                let (held, span) = (self.perf.hold_view[vs].clone(), (span_mantissa.x, span_mantissa.y));
                (self.perf.hold_uv[vs], self.perf.hold_turn[vs]) =
                    self.place_held(vi, held.as_ref(), &center_bf, log2mag, delta_exp, span, precision, true);
            }
            // (A settle grid's zero-area hold draws nothing.)
            if tile.is_none_or(|r| r[2] > 0 && r[3] > 0) {
                self.ref_cache[vi].direct_view = here;
                self.ref_cache[vi].shown_values = Some(values_now);
                self.perf.texture_value_pic[vi] = false;
                self.perf.hold_jump[vi.min(1)] = false;
            }
        }

        let cxh = cx as f32;
        let cyh = cy as f32;
        let center_df = [cxh, cyh, (cx - cxh as f64) as f32, (cy - cyh as f64) as f32];
        let (jcx, jcy) = self.julia_c;
        let jcxh = jcx as f32;
        let jcyh = jcy as f32;
        let julia_c = [jcxh, jcyh, (jcx - jcxh as f64) as f32, (jcy - jcyh as f64) as f32];

        if view_id == 0 {
            self.perf.last_mode = mode.to_u32();
            self.perf.last_eff_iter = gpu_iter; // iterations actually rendered this frame
            self.perf.last_precision = precision;
            self.perf.last_orbit_len = self.ref_cache[vi].orbit_len;
            self.perf.last_sa_skip = sa.skip;
        }

        // A COMPLETE single-pass refresh that really dispatches (a changed key; an unchanged one is
        // deduped and times nothing): its reading, matched on this frame and this step count —
        // the same count `bp_finish_params` sends with the pass — prices the live-refresh gate
        // (`Perf::note_refresh_reading`). Settled frames count too: the view a glide starts from
        // has usually just rendered one. So does a chunk walk that completes in its FIRST pass,
        // whose pass carries the same count. ⚠`key_changed` is (ss, resolution, reference) only: a
        // glide at a fixed size re-iterates a new VIEW every frame with it false, so a live frame —
        // a moving view by construction — counts on its own (priced frames went unpriced for want
        // of it, and the price expired under them).
        // A SPLIT pass counts too: one set's share of the steps, at the whole frame's density (its
        // tiles are spread over the frame), so it prices the frame per step exactly as a single
        // pass does.
        let one_pass = chunk_range.is_none_or(|[s, e]| s == 0 && e >= gpu_iter);
        if one_pass && tile.is_none() && !will_reproject && (key_changed || live_refresh) {
            let steps = match chunk_range {
                Some([s, e]) => full_pass_steps(spx, ss, e.saturating_sub(s), 1),
                None => full_pass_steps(spx, ss, gpu_iter, split_pass.map_or(1, |[k, _]| k)),
            };
            let at = crate::PriceView {
                mode: mode as u32,
                nav: self.perf.nav_epoch,
                l2: log2mag,
                px: spx.saturating_mul((ss as u64).saturating_mul(ss as u64)),
            };
            self.perf.record_full_pass(vs.min(1), self.perf.frame_idx, steps, at);
        }

        let mut params = self.bp_finish_params(
            center_df,
            julia_c,
            span_mantissa,
            delta_exp,
            lut,
            lut_smooth,
            sa,
            bla,
            bla_on,
            ref_offset,
            reproject,
            reproject_scale,
            reproject_turn,
            view_rot,
            mode,
            fractal,
            julia,
            eff_iter,
            gpu_iter,
            interacting,
            will_reproject,
            key_changed,
            resolution.get(),
            ss,
            spx,
            tdr_steps,
            tile,
            chunk_range,
            chunk_idx,
            aa_filter,
            hold_copy,
            display_hold,
            view_id,
            pos_sig,
            vi,
            vs,
            vidx,
            vsub,
            pin_frame,
            split_pass.filter(|_| chunk_range.is_none() && tile.is_none()).unwrap_or([0, 0]),
            chunk_pass || tile_work,
            pw,
        );
        // The panel the color pass fills, not this frame's (possibly motion-shrunk) iteration
        // size: the stored distance estimate is per texel, and the color pass reads it per PANEL
        // pixel from this, so Distance colors and the glow do not move with the motion
        // resolution or the anti-aliasing level.
        params.display_res = panel_res;
        // The worker's frame for this frame, and its next motion refresh (`motion_worker`).
        if let Some((g, hold, stamp)) = worker_adopt {
            params.adopt = Some(g);
            params.adopt_hold = hold;
            params.adopt_stamp = stamp;
            // Taken into the live texture, it is drawn as a worker frame in the hold is, point-sampled:
            // the box this frame's decision sized was for the window's own pass, not this picture.
            if !hold {
                params.aa_filter = 1;
                self.perf.shown_aa[vs] = Some(1);
            }
        }
        if vi == 0 {
            let real = !caller_pan
                && !mode.is_direct()
                && self.ref_cache[vi].ref_pt.is_some()
                && !self.ref_cache[vi].partial;
            // A pin frame renders the pinned view: the worker is aimed at the live one.
            let aim = live_center_bf.as_ref().filter(|_| pin_frame).map(|c| crate::motion_worker::LiveAim {
                center_bf: c.clone(),
                log2mag: live_l2,
                delta_exp: live_de,
                span: fractadyne_core::SpanMantissa::new(live_smx, live_smy),
                precision: live_prec,
            });
            self.live_offer(
                &params,
                interacting,
                real,
                &center_bf,
                log2mag,
                aim,
                panel_res,
                values_now,
            );
        }
        // A frame that draws a trap shape above the base needs the iterate pipelines of its tier: have
        // them ready here, timed, rather than built in the paint callback, whose stall guards read a
        // cold compile's seconds as a GPU pass (a shot on the RTX 3080, 2026-11-24: 8.4 s, the dead-man
        // and the budget-blind tripwire). A custom formula's own pair is built with it there.
        let tier = params.trap_tier();
        // A view with an outline (F4 part 4) has its tier's pipelines built on a worker before a frame
        // draws it; after the first call this reads a flag.
        if self.coloring.trap_outline.is_some() {
            if let Some(rs) = self.render_state.as_ref() {
                fractadyne_gpu::warm_trap_outline(rs);
            }
        }
        // ...and so does one whose inside is colored by the period, those with its walk (D3).
        // ...and so does one colored by the orbit's shape, those with it (F3), and one with masses,
        // those with their term.
        let walk = params.period_walk();
        let shape = params.shape_pipelines();
        let masses = params.mass_term();
        if (tier != fractadyne_gpu::TrapTier::Base || walk || shape || masses.on())
            && fractal != FractalKind::Custom
        {
            if let Some(rs) = self.render_state.as_ref() {
                let t = std::time::Instant::now();
                if fractadyne_gpu::prepare_trap_shapes_now(rs, tier, walk, shape, masses) {
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    self.perf.ui_compile_ms += ms;
                    crate::diag::log_line(
                        "trap",
                        &format!("the trap shapes' or the period's pipelines ready on the UI thread after {ms:.0} ms (not priced as GPU work)"),
                    );
                }
                // A shallow frame with mirrors or lenses builds with their hop alone; their deep step's
                // pipelines, long to build, are built meanwhile on a worker (design/optics.md §15).
                if masses.hop() {
                    fractadyne_gpu::warm_optics(rs, tier, walk, shape);
                }
            }
        }
        // ...and so does a trap frame's walk, its passes' own pipelines (the live half of the trap
        // windows, 2026-12-08), built by the start-up's worker unless this frame is sooner.
        if params.chunk_range.is_some() && params.trap_walks() {
            if let Some(rs) = self.render_state.as_ref() {
                let t = std::time::Instant::now();
                if fractadyne_gpu::prepare_trap_walk_now(rs, tier, params.mode == 2, masses) {
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    self.perf.ui_compile_ms += ms;
                    crate::diag::log_line(
                        "trap",
                        &format!("the trap walk's pipelines ready on the UI thread after {ms:.0} ms (not priced as GPU work)"),
                    );
                }
            }
        } else if params.chunk_range.is_some() && masses.on() {
            // ...and a walk with masses but no trap, their term's own chunk pass (design/masses.md
            // §14), built the first time one walks.
            if let Some(rs) = self.render_state.as_ref() {
                let t = std::time::Instant::now();
                if fractadyne_gpu::prepare_masses_chunk_now(rs, params.mode == 2, masses) {
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    self.perf.ui_compile_ms += ms;
                    crate::diag::log_line(
                        "trap",
                        &format!("the masses' chunk pipeline ready on the UI thread after {ms:.0} ms (not priced as GPU work)"),
                    );
                }
            }
        }
        params
    }
}
