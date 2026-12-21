//! Frame measurement and budget plumbing: repaint scheduling, frame records and pass clocks.

use super::*;

impl FractadyneApp {
    /// The live-render work budget (`WORK_BUDGET`) scaled by the user's `work_budget_scale`. Higher
    /// lets deep/large frames render at fuller resolution (crisper) before the color pass falls back
    /// to a box-filtered upscale — at the cost of frame-rate and GPU-watchdog margin. Export is
    /// unaffected (always full resolution).
    pub(crate) fn effective_work_budget(&self) -> u64 {
        ((WORK_BUDGET as f64) * self.render_cfg.work_budget_scale.clamp(0.25, 8.0)).max(1.0e9) as u64
    }

    /// Request the next animation frame. Frame pacing (the cap) is enforced at the end
    /// of `update`; this just keeps the animation loop alive.
    pub(crate) fn schedule_repaint(&self, ctx: &egui::Context) {
        ctx.request_repaint();
    }

    /// `src` tag for a reading that came from a real GPU timestamp query. The wall-clock fallback
    /// uses a different tag, and the difference is load-bearing for `record_mode_rate` — see there.
    pub(crate) const SRC_GPU_ITERATE: &'static str = "gpu_iterate";

    /// Put a judged reading into this frame's record for view `v` — the typed twin of the
    /// `budget_note` line written beside it (which stays one release as the adapter, design
    /// §5.10 M0). Several readings in one frame keep the last and count all of them.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn note_reading(
        &mut self,
        v: usize,
        src: &str,
        ms: f64,
        steps: u64,
        before: u64,
        after: u64,
        verdict: u8,
        ok: bool,
        refused: u8,
    ) {
        use diag::frame_record::read_src;
        let lethal = ms >= crate::tunables::cost().tdr_lethal_ms;
        let r = &mut self.perf.rec[v.min(1)];
        r.read_n = r.read_n.saturating_add(1);
        r.read_src = if src == Self::SRC_GPU_ITERATE { read_src::GPU } else { read_src::WALL };
        r.read_ms = ms;
        r.read_steps = steps;
        r.read_budget_before = before;
        r.read_budget_after = after;
        r.read_verdict = verdict;
        r.read_ok = ok;
        r.read_lethal = lethal;
        r.refusal = refused;
        let w = self.perf.witness_pending[v.min(1)].filter(|_| src == Self::SRC_GPU_ITERATE);
        r.read_window_ms = w.map_or(0.0, |w| w.window_ms);
        r.read_queue_empty = w.is_some_and(|w| w.queue_empty);
    }

    /// THE FRAME RECORD'S EMIT (`diag::frame_record`, design W1): complete each view's record with
    /// the end-of-frame state, hand it to the sinks, and reset it for the next frame.
    ///
    /// One row per frame for view 0 ALWAYS, and for view 1 in dual view — a view not built this
    /// frame still gets its row, with `plan_calls == 0`, so "record count == frame count" is a
    /// check that can be made. The blind-tripwire counters are per view (finding U15).
    pub(crate) fn emit_frame_records(&mut self, ctx: &egui::Context, body_ms: f64) {
        let t0 = Instant::now();
        let (wheel, zoom, drag, primary_down, primary_pressed, pointer, space, keys) =
            ctx.input(|i| {
                let down = i.pointer.primary_down();
                (
                    i.smooth_scroll_delta.y,
                    i.zoom_delta(),
                    if down { i.pointer.delta() } else { egui::Vec2::ZERO },
                    down,
                    i.pointer.primary_pressed(),
                    i.pointer.hover_pos(),
                    i.key_down(egui::Key::Space),
                    i.events
                        .iter()
                        .filter(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
                        .count(),
                )
            });
        // Slow-frame readers qualify `last_dt_ms` by this: an interval the app spent waiting for
        // input (the frame before asked for none, `gap_due`) is not slow.
        let repaint = ctx.has_requested_repaint() && self.perf.gap_due;
        let t_ms = (diag::elapsed_s() * 1000.0) as u64;
        for v in 0..if self.dual { 2 } else { 1 } {
            let p = &self.perf;
            let mut r = p.rec[v];
            r.kind = diag::frame_record::kind::FRAME;
            r.frame = p.frame_idx;
            // W6 (U14): what the GPU did with the PREVIOUS frame (its `prepare` ran after that
            // frame's record was emitted) — the truth to hold the app's dispatch stamp against.
            {
                let ran = p.gpu_ran[v].load(std::sync::atomic::Ordering::SeqCst);
                r.prev_gpu_ran = p.frame_idx > 0 && ran >> 8 == p.frame_idx - 1;
                r.prev_gpu_why = if r.prev_gpu_ran { (ran & 0xff) as u8 } else { 0 };
                // …and what its display gate did with the hold the app asked for (W6, schema 12).
                let hold = p.gpu_hold[v].load(std::sync::atomic::Ordering::SeqCst);
                r.prev_gpu_hold = if p.frame_idx > 0 && hold >> 8 == p.frame_idx - 1 { (hold & 0xff) as u8 } else { 0 };
            }
            r.t_ms = t_ms;
            r.view = v as u8;
            r.dual = self.dual;
            r.max_iter = self.render_cfg.max_iter;
            r.auto_iter = self.render_cfg.auto_iter;
            r.boost = p.iter_boost[v];
            r.capped_frac = p.capped_frac[v].unwrap_or(-1.0);
            r.iter_exhausted = p.iter_exhausted[v];
            r.budget_maxed = p.budget_maxed[v];
            r.building = self.recompute_rx[v].is_some();
            r.fe_budget = p.fe_budget[v];
            r.budget_ok = p.fe_budget_ok[v];
            r.bootstrap = p.bootstrap_steps(v);
            r.mode_rate = p.worst_rate_steps_per_ms(v).unwrap_or(0.0);
            r.motion_rate = p.motion_rate_now(v);
            r.wall_fallback = p.wall_fallback;
            r.wall_cap = p.wall_cap[v];
            r.priced_steps = p.fe_steps_last[v];
            r.queue_busy = p.view_outstanding(v) > 0;
            r.full_inflight = p.full_inflight[v];
            r.pin_inflight = p.pin_inflight[v];
            r.pin_escapes = p.pin_escapes[v];
            r.retreat = p.retreat_pending[v];
            r.probe_ms = if v == 0 { p.probe_ms as f32 } else { -1.0 };
            r.walk_restarted = p.walk_restart_pending[v];
            r.hold_floor = p.hold_floor_pending[v];
            r.present_throttle = p.present_throttle;
            r.visible_res = p.visible_res[v];
            r.motion_res = p.motion_res[v];
            r.vis_pass = p.motion_pass_steps_last[v];
            [r.vis_need, r.vis_target, r.vis_pre_scale] = p.vis_sizing[v];
            r.chunk_cursor = p.chunk_cursor[v];
            r.chunk_governed = p.chunk_governed[v];
            r.tile_pending = p.tile_pending[v];
            r.pin_active = p.pin[v].is_some();
            r.hold_verified = p.content[v].hold_verified;
            r.blank_walks = p.content[v].blank_walks;
            r.accum_count = p.accum_count[v];
            r.last_dt_ms = p.last_dt_ms;
            r.body_ms = body_ms;
            r.cap_sleep_ms = p.cap_sleep_ms;
            r.repaint_requested = repaint;
            r.ts_supported = p.ts_supported;
            r.frames_since_reading = p.frame_idx.saturating_sub(p.ts_reading_frame[v]);
            r.frames_since_dispatch = p.frame_idx.saturating_sub(p.fe_dispatch_frame[v]);
            r.last_iterate_ms = p.last_iterate_ms[v];
            r.blind_slow_frames = p.blind_slow_frames[v];
            r.blind_slow_readings = p.blind_slow_readings[v];
            r.blind_warned = p.blind_warned[v];
            if let Some((lo, hi)) = p.norm_range[v] {
                (r.norm_set, r.norm_lo, r.norm_hi) = (true, lo, hi);
            }
            if let Some((lo, hi)) = p.norm_shown[v] {
                (r.norm_shown_set, r.norm_shown_lo, r.norm_shown_hi) = (true, lo, hi);
            }
            r.norm_locked = p.norm_locked[v];
            r.in_wheel = wheel;
            r.in_zoom = zoom;
            r.in_drag_dx = drag.x;
            r.in_drag_dy = drag.y;
            r.in_primary_down = primary_down;
            r.in_primary_pressed = primary_pressed;
            (r.in_pointer_x, r.in_pointer_y) = pointer.map_or((-1.0, -1.0), |q| (q.x, q.y));
            r.in_space = space;
            r.in_keys = keys.min(u8::MAX as usize) as u8;
            r.autopilot = self.autopilot.active;
            if self.autopilot.active {
                r.ap_eval_s = self.autopilot.eval_interval as f32;
                r.ap_speed = self.autopilot.speed as f32;
                r.ap_cap = if self.autopilot.speed_cap.is_finite() { self.autopilot.speed_cap as f32 } else { -1.0 };
            }
            r.zoom_oct_s = p.zoom_oct_s;
            r.rec_us = p.rec_us;
            diag::frame_record::record(r);
            // Beside the lifted decisions, when they are being recorded: the §6.7 regime facts.
            crate::render::decide::record_regime(&r);
        }
        // U39's session counts (`--motiontest` A5/A6): frames by the held frame's floor, and the
        // frames it was shown at the jump floor's clamped scale while the view was MOVING.
        for v in 0..2 {
            let code = self.perf.hold_floor_pending[v].min(4) as usize;
            self.perf.hold_floor_frames[v][code] = self.perf.hold_floor_frames[v][code].wrapping_add(1);
            if code == render::frame_plan::hold_floor::JUMP_BOUND as usize && self.perf.rec[v].interacting {
                self.perf.hold_bound_moving[v] = self.perf.hold_bound_moving[v].wrapping_add(1);
            }
        }
        self.perf.rec = Default::default();
        // The pending per-frame events are this record's; the next one starts empty.
        self.perf.retreat_pending = [0, 0];
        self.perf.walk_restart_pending = [false, false];
        self.perf.hold_floor_pending = [0, 0];
        self.perf.probe_ms = -1.0;
        self.perf.rec_us = t0.elapsed().as_secs_f32() * 1e6;
    }

    /// Log every pass the diagnostic pass clock timed since last frame (instrument
    /// `FRACTADYNE_PASS_CLOCK`), one `[fd-passclock]` line each, in GPU order. `gap` is this pass's
    /// start minus the previous logged pass's end on the same view: NEGATIVE means it began before
    /// that one had finished. Observation only — nothing here feeds a decision.
    pub(crate) fn drain_pass_clock(&mut self) {
        for v in 0..2 {
            let mut got = match self.perf.pass_clock_sink[v].lock() {
                Ok(mut g) if !g.is_empty() => std::mem::take(&mut *g),
                _ => continue,
            };
            got.sort_by(|a, b| a.t0.total_cmp(&b.t0));
            for r in got {
                let range = match r.chunk {
                    Some([lo, hi]) => format!("chunk [{lo},{hi})"),
                    None if r.tiled => "tile".to_string(),
                    None => "full".to_string(),
                };
                let prev = self.perf.pass_clock_prev_t1[v];
                let gap = if prev > 0.0 { format!("{:+.3}", (r.t0 - prev) / 1e6) } else { "-".into() };
                let resolve = if r.r1 > r.r0 && r.r0 > 0.0 {
                    format!(" resolve {:.3} ms (gap {:+.3})", (r.r1 - r.r0) / 1e6, (r.r0 - r.t1) / 1e6)
                } else {
                    String::new()
                };
                // The calibration markers: empty passes either side, each ~0 on a faithful clock.
                let last = r.t1.max(r.r1);
                let markers = format!(
                    " | pre {:.3} (to iter {:+.3}) post {:.3} (after {:+.3}){}",
                    (r.m1 - r.m0) / 1e6,
                    (r.t0 - r.m1) / 1e6,
                    (r.p1 - r.p0) / 1e6,
                    (r.p0 - last) / 1e6,
                    if r.missed > 0 { format!(" missed {}", r.missed) } else { String::new() },
                );
                diag::log_line(
                    "passclock",
                    &format!(
                        "v{v} f{} {range} steps={:.3e} gpu {:.3} ms gap {gap} ms{resolve}{}{markers} t0={:.3} ms",
                        r.frame,
                        r.steps as f64,
                        (r.t1 - r.t0) / 1e6,
                        if r.priced { " PRICED" } else { "" },
                        r.t0 / 1e6,
                    ),
                );
                self.perf.pass_clock_prev_t1[v] = r.p1.max(last);
            }
        }
    }

    /// Fold one measured iterate cost into a view's frame budget. Shared by BOTH measurement
    /// sources — the GPU timestamp readback and the wall-clock fallback — because the arithmetic
    /// must not differ between them: a fallback that walks the budget by different rules is a
    /// second controller to reason about, and this ledger already records what happens when two
    /// paths that should be identical drift apart (five `is_fe` sites, of which one was missed).
    ///
    /// `ms` is how long the dispatch of `steps` nominal steps took. Returns whether the budget
    /// moved. The caller owns the pairing: `steps` must be the count that `ms` actually priced.
    /// `shape`: what a GPU reading timed, from its provenance (W8 rung 1c, `Meter::frame_rate`);
    /// `ReadShape::default()` where none is known.
    pub(crate) fn apply_iterate_measurement(&mut self, v: usize, ms: f64, steps: u64, src: &str, shape: ReadShape) -> bool {
        // THE TIMING WITNESS GUARD (beta.129; `timing_witness`). A GPU reading LONGER than the
        // CPU-side window its pass ran inside did not happen. On the RX 6800 XT, 2 of 1,505 budget
        // readings were, both a walk's empty tail. It prices nothing: not the budget, not the
        // pool, and not the mode rate below, which latches its minimum for the session.
        let witness = self.perf.witness_pending[v.min(1)].filter(|_| src == Self::SRC_GPU_ITERATE);
        if let Some(w) = witness.filter(|w| w.impossible(ms)) {
            let cur = render::budget_base(self.perf.fe_budget[v], self.perf.bootstrap_steps(v));
            diag::budget_note(format!(
                "v{v} {src}={ms:.1}ms steps={:.3e} budget={cur:.3e} IMPOSSIBLE (longer than its \
                 {:.1} ms window) - not priced",
                steps as f64, w.window_ms
            ));
            self.note_reading(v, src, ms, steps, cur, cur, diag::frame_record::verdict::IMPOSSIBLE, false, 0);
            return false;
        }
        // …and one that leaves far more of an EMPTY queue's window unexplained than either tested
        // card ever did (RX 6800 XT max 58 ms, RTX 3080 48 ms, over ~2,500 readings) may be too
        // SHORT — the direction that grows a budget past what the GPU can do. It may shrink the
        // budget, never grow it, directly or through the pool. None has been observed; insurance.
        let short = witness
            .is_some_and(|w| w.queue_empty && w.window_ms - ms > timing_witness::SHORT_SLACK_MS);
        // Zero means "nothing measured yet in this mode" — that is the one case the opening guess
        // is for. ⚠It used to be `.max(TDR_BOOTSTRAP_STEPS)`, which re-raised the budget to the
        // guess before EVERY step, so a converged-low budget was hoisted back up on each reading
        // and could never settle below `bootstrap × TDR_SHRINK_MAX`. That is the same
        // guess-as-a-floor bug as the clamp in `budget_step`, in a second place; see TDR_MIN_STEPS.
        // Record the rate BEFORE pricing: this reading describes the mode we are in now, and the
        // opening guess for the NEXT crossover is only as good as the worst rate we have kept.
        // Deliberately outside the `budget_step` early-return below — a reading that carries no
        // signal for the budget (an undersized dispatch) is still a true measurement of per-step
        // cost, and the pessimistic ones are exactly the ones worth keeping.
        //
        // ⚠GPU TIMESTAMPS ONLY. The wall-clock fallback prices a dispatch by `max_dt` — the frame
        // interval at which the queue finally stalls — which deliberately includes present/vsync
        // wait so the BUDGET errs toward shrinking. That conservatism is wrong for a RATE: it
        // understates steps-per-ms, and because `record_mode_rate` latches the minimum, one
        // wall-clock reading would cap this view's opening guess low for the rest of the session.
        // A device with no timestamps at all therefore records no rate and falls back to the
        // historical constant — the honest degradation, since we genuinely cannot measure per-step
        // cost there.
        if src == Self::SRC_GPU_ITERATE {
            self.perf.record_gpu_reading(v, ms, steps, shape);
        }
        let cur = render::budget_base(self.perf.fe_budget[v], self.perf.bootstrap_steps(v));
        // The arithmetic lives in `render::budget_step` as a pure function so the properties that
        // matter — a slow reading always shrinks, growth is bounded, the clamps hold — are pinned
        // by tests rather than by re-reading this block.
        // A reading the controller judges SLOW is the one that can shrink the budget. Counting
        // them is how the tripwire below tells "the budget is right" from "the budget is blind".
        if ms > crate::tunables::cost().tdr_budget_ms {
            let vb = v.min(1);
            self.perf.blind_slow_readings[vb] = self.perf.blind_slow_readings[vb].saturating_add(1);
        }
        let explicit = !self.render_cfg.auto_iter;
        let direct = render::budget_step(cur, steps, ms, explicit);
        // `READING_POOL`: a reading the rule discards joins the view's pool, and a pool that has
        // become representative is priced as one reading (see `render::ReadingPool` — while the
        // view moves, every reading is a discarded one). A reading priced directly supersedes it.
        let vb = v.min(1);
        let mut pooled = None;
        if direct.is_some() {
            self.perf.reading_pool[vb] = render::ReadingPool::default();
        } else if crate::tunables::cost().reading_pool == 1 && src == Self::SRC_GPU_ITERATE && !short {
            if let Some((ps, pms, pn)) = render::pool_step(
                &mut self.perf.reading_pool[vb],
                steps,
                ms,
                cur,
                self.perf.frame_idx,
                self.perf.mode_switch_frame[v],
                self.perf.view_gen[vb],
            ) {
                pooled = render::budget_step(cur, ps, pms, explicit);
                diag::budget_note(format!(
                    "v{v} POOLED {pn} discarded readings: steps={:.3e} ms={pms:.1} budget={cur:.3e}{}",
                    ps as f64,
                    if pooled.is_some() { "" } else { " (still not priceable)" }
                ));
                if diag::trace_on("gpu") {
                    diag::trace(
                        "gpu",
                        format!("view={v} pooled {pn} readings: steps={:.3e} ms={pms:.1}", ps as f64),
                    );
                }
            }
        }
        let Some((next, ok)) = direct.or(pooled) else {
            diag::budget_note(format!(
                "v{v} {src}={ms:.1}ms steps={:.3e} budget={cur:.3e} DISCARDED (under 0.7x budget \
                 and not slow)",
                steps as f64
            ));
            self.note_reading(v, src, ms, steps, cur, cur, diag::frame_record::verdict::DISCARDED, false, 0);
            if diag::trace_on("gpu") {
                diag::trace(
                    "gpu",
                    format!(
                        "view={v} {src}={ms:.1}ms IGNORED (steps={:.3e} < 0.7×budget)",
                        steps as f64
                    ),
                );
            }
            return false;
        };
        // ⭐THE CALIBRATED CLIMB (`render::calibrated_climb`): growth from a reading of THIS
        // dispatch far under the target goes up to ×4 where the calibration bounds every dispatch
        // of the mode. Before the gates below, so a rebuild, the dead-man and a short witness still
        // refuse it; a pooled price (discarded readings summed) keeps the ×1.5 walk (measured
        // 2026-11-18 at the maintainer's window size: letting it climb too changed nothing once a
        // reprojecting view's own readings reach the budget).
        let next = if direct.is_some() && self.perf.calibrated_mode(v) {
            render::calibrated_climb(cur, next, ms, explicit)
        } else {
            next
        };
        // Refuse to bank growth measured while this view's reference is being REBUILT — the frame
        // was priced against an orbit that is about to be replaced. See `budget_after_build_gate`.
        let building = self.recompute_rx[v].is_some();
        // What the reading asked for BEFORE the gate — the only way to record a refusal as a
        // refusal rather than as a reading that happened to ask for nothing.
        let asked = next;
        // The wall-clock dead-man is latched: the budget may fall, not climb, until a quick frame.
        let blind = crate::tunables::cost().dead_man == 1 && self.perf.blind_warned[v.min(1)];
        let next = if short || blind { next.min(cur) } else { next };
        let (next, ok) = render::budget_after_build_gate(cur, next, ok, building);
        if building && next == cur {
            diag::trace(
                "gpu",
                format!("view={v} {src}={ms:.1}ms growth REFUSED — reference rebuild in flight"),
            );
        }
        // ⚠ALWAYS logged, not trace-gated: a reading in the watchdog band means this frame came
        // within roughly 2× of losing the device, and both 2026 field losses show only three or
        // four such frames between the first one and the end. If it happens in the field the log
        // must already say so — by the time anyone thinks to enable a trace, the run is over.
        if ms >= crate::tunables::cost().tdr_lethal_ms {
            // Shed this view's earned chunk-band licenses along with the budget. The budget cut
            // already reaches the window (`budget_step.min(chunk_band_license(..))`), but only
            // while `budget_step` is the smaller term — and it floors at 256. The license is the
            // other term, and nothing else here can lower it: the cliff rule that would runs only
            // on a pass the walk judged drained, which a saturated queue stops producing exactly
            // when this fires. Output-neutral (see `chunk_band_retreat`).
            render::chunk_band_retreat(&mut self.perf.chunk_bands[v.min(1)]);
            self.perf.chunk_onset_work[v.min(1)] = 0;
            // …and the costs a span is bounded by (`PIN_SPAN_PRICED`): they priced what came back lethal.
            self.perf.chunk_band_ms[v.min(1)] = [0.0; crate::tunables::CHUNK_BANDS];
            // What the retreat REACHED (W3 gate 2): every live dispatch sizes from the budget, so
            // the next one is below the lethal one only if the new budget is.
            let outcome = render::retreat_outcome(steps, next);
            let vb = v.min(1);
            self.perf.retreat_last[vb] = Some(outcome);
            self.perf.retreat_pending[vb] = self.perf.retreat_pending[vb].max(outcome.code());
            diag::log_line(
                "render",
                &format!(
                    "⚠LETHAL-BAND FRAME: view={v} {src}={ms:.0}ms (band ≥{:.0}ms) steps={:.3e} \
                     budget={:.3e} sa_skip={} res={}x{} — emergency retreat to {:.3e}{}",
                    crate::tunables::cost().tdr_lethal_ms,
                    steps as f64,
                    cur as f64,
                    self.perf.last_sa_skip_v[vb],
                    self.perf.last_res_v[vb][0],
                    self.perf.last_res_v[vb][1],
                    next as f64,
                    match outcome {
                        render::RetreatOutcome::Applied { .. } => String::new(),
                        render::RetreatOutcome::NoActuatorReachable { .. } => format!(
                            " — ⚠RETREAT REACHED NOTHING: the budget is at its floor ({:.3e}), not below \
                             the lethal dispatch ({:.3e}); no actuator the retreat drives can make the \
                             next one smaller",
                            next as f64, steps as f64
                        ),
                    }
                ),
            );
        }
        self.perf.last_iterate_ms[v] = ms;
        self.perf.fe_budget_ok[v] = ok;
        if diag::trace_on("gpu") {
            diag::trace(
                "gpu",
                format!(
                    "view={v} {src}={ms:.1}ms cur={:.3e} -> next={:.3e} ok={ok}",
                    cur as f64, next as f64
                ),
            );
        }
        let moved = next != self.perf.fe_budget[v];
        diag::budget_note(format!(
            "v{v} {src}={ms:.1}ms steps={:.3e} budget={cur:.3e} -> {:.3e}{} ok={ok}",
            steps as f64,
            next as f64,
            if moved { "" } else { " (unchanged)" },
        ));
        {
            use diag::frame_record::{refusal, verdict};
            // The REASON growth was refused, recorded rather than left to be inferred from an
            // "(unchanged)" line — the refusal itself was trace-gated, i.e. absent in the field.
            // Exactly `budget_after_build_gate`'s refusal condition.
            let refused = if short && asked > cur {
                refusal::SHORT
            } else if blind && asked > cur {
                refusal::BLIND
            } else if building && asked > cur {
                refusal::BUILDING
            } else {
                0
            };
            let v8 = if moved { verdict::MOVED } else { verdict::UNCHANGED };
            self.note_reading(v, src, ms, steps, cur, next, v8, ok, refused);
        }
        if render::blind_reset_on(cur, next) {
            // The budget SHRANK — the controller reacted to the slowness — so this view's run of
            // slow frames has an explanation. Start its tripwire count again. ⚠Not on growth: see
            // `render::blind_reset_on` (finding U15).
            let vb = v.min(1);
            self.perf.blind_slow_frames[vb] = 0;
            self.perf.blind_slow_readings[vb] = 0;
            self.perf.blind_warned[vb] = false;
        }
        self.perf.fe_budget[v] = next;
        moved
    }

    /// Live `(rebase, bla_skip)` from the last counter readback, or `(0, 0)` if none has landed.
    /// Both are stored biased by one so a genuine zero is distinguishable from "never published" —
    /// and a genuine zero is the interesting reading here, not a missing one.
    pub(crate) fn live_work_counters(&self, v: usize) -> (u64, u64) {
        let packed = self.perf.work_sink[v].load(std::sync::atomic::Ordering::SeqCst);
        if packed == 0 {
            return (0, 0);
        }
        ((packed >> 32).saturating_sub(1), (packed & 0xFFFF_FFFF).saturating_sub(1))
    }

    /// WALL-CLOCK FALLBACK for the frame budget, used once `wall_fallback` trips (no GPU
    /// timestamps, or a sink that never delivers). Called from the frame-interval capture, which
    /// is the one point where the interval, `prev_real`, and `fe_steps_last` all describe the SAME
    /// frame — the controller runs earlier in `update` and would pair a time with the wrong step
    /// count, and `build_params` runs later and would pair it with the next frame's.
    ///
    /// Precedent: the AIMD motion-resolution controller has always sized the moving frame from the
    /// measured frame interval, needs no device feature, and cannot hang. This is the same signal
    /// applied to the settled budget. It reads HIGH — the interval also contains present, the CPU
    /// side, and the other view — so the budget settles a little low, which is the safe direction.
    /// A dispatch that fits inside a vsync cannot be distinguished from a much cheaper one, but
    /// that only means the climb keeps growing at `TDR_GROW_MAX` until a frame is genuinely slow,
    /// which is exactly the intended search.
    pub(crate) fn wall_clock_budget_tick(&mut self, dt_ms: f64) {
        if !self.perf.wall_fallback || !(dt_ms > 0.01) {
            return;
        }
        // Present-throttled: the interval measures the compositor, and pricing by it walks the
        // budget on a clock the GPU never saw. FREEZE — no growth (the beta.48 lesson stands),
        // no shrink (the 2026-09-04 crush) — until presents behave again.
        if self.perf.present_throttle >= render::PRESENT_THROTTLE_FRAMES {
            return;
        }
        for v in 0..2 {
            // ⭐**A DISPATCH IS NOT PRICED BY THE INTERVAL IT WAS SUBMITTED IN.** Submission is
            // asynchronous: the frame that queues 2 s of GPU work returns from `update` in a
            // vsync-shaped ~17 ms, and the cost only surfaces when the queue backs up and stalls a
            // later acquire. With `desired_maximum_frame_latency: 1` that is the NEXT acquire, so
            // the cost shows up one interval late — which is exactly what `aa_probe` below already
            // does ("costed as the max frame interval over F+1..=F+2"). This function used to pair
            // THIS frame's step count with the interval that ended before its work did, and the
            // error is not small: at the beta.48 device loss it read **18.4 ms for a frame that
            // took 1070 ms**, grew the budget 4.0e8 → 6.0e8 on that, and the next dispatch measured
            // **2136 ms** and took the device out. A 58× underestimate, in the direction of growth.
            //
            // So arm a probe at dispatch and cost it as the MAX interval over the following two
            // frames. Max, not mean: one of those intervals is the stall, the others are whatever
            // the loop did while waiting, and a stall is the signal.
            //
            // Only arm on a frame that REALLY re-iterated. `fe_dispatch_frame` is stamped when the
            // pass is encoded and `frame_idx` has not advanced yet, so equality means "the frame
            // just drawn ran the pass and left its step count in `fe_steps_last`". Pricing a
            // reprojection or a key-unchanged frame the GPU deduped away would authorize the
            // budget off an interval that measured nothing.
            let dispatched = self.perf.fe_dispatch_frame[v] == self.perf.frame_idx;
            let (probe, priced) = render::wall_probe_step(
                self.perf.wall_probe[v],
                dispatched,
                self.perf.fe_steps_last[v],
                self.perf.frame_idx,
                dt_ms,
            );
            self.perf.wall_probe[v] = probe;
            if let Some((ms, steps)) = priced {
                // ⚠It does NOT clear the motion-jam backlog (`full_inflight`) any more (U46). It used
                // to, on the grounds that "the interval at which the queue finally stalls proves the
                // whole queue drained" — but the interval proves no such thing (the frame after a
                // big dispatch is quick while the GPU still runs it: 7.4 ms after an 8.06e9-step
                // tile on the RX 6800 XT), and zeroing the count, the owed registrations and the
                // fired callbacks re-admitted full-size dispatches the GPU had not finished, the
                // crash-1787275348-0 shape. Completion callbacks retire the backlog here as they do
                // everywhere else; they work without timestamps.
                self.apply_iterate_measurement(v, ms, steps, "wall_iterate", ReadShape::default());
                self.perf.fed_frame[v] = self.perf.frame_idx;
            }
        }
    }
}
