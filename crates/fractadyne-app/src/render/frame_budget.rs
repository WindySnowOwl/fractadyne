//! The frame's budget and presentation: `bp_frame_budget`, `bp_present_gate`, the held picture's transform and placement, and the live-no notes.

use super::*;

impl FractadyneApp {
    /// The held frame's display transform on view `v` (`frame_plan::hold_transform`):
    /// `[uv_off.x, uv_off.y, uv_scale]` for `gap_oct` octaves of zoom since it was rendered
    /// (`frozen − now`) and the view's center `off` from the held frame's, in spans of the view now
    /// along the plane's axes (turned here into the held frame's screen axes), the held frame
    /// rendered at `held_rot`; with the turn between the two (`[0, 0]`: none).
    /// ⭐The ONE site the hold transforms (the freeze, a worker frame, the two snapshots, a direct
    /// view's) take it from, so the bound they apply cannot differ — and the bound that applied goes
    /// into the frame record (`hold_floor`, U39: whether a jump clamp put the held frame on screen at
    /// a smaller magnification than the view's). `full`: at full size at most, and centered, as
    /// during a stepped Home.
    pub(crate) fn hold_transform_for(
        &mut self,
        v: usize,
        gap_oct: f64,
        off: (f64, f64),
        held_rot: f64,
        full: bool,
    ) -> ([f32; 3], [f32; 2]) {
        // `off` is along the plane's axes: the held frame's screen axes are turned by its own angle,
        // and the view's against them by the difference (`frame_plan::hold_turn`, the color pass's
        // `uv_turn`).
        let vp = if v == 1 { &self.julia_viewport } else { &self.viewport };
        let off = crate::render::frame_plan::plane_spans_on_screen(off, held_rot, vp.height_px / vp.width_px);
        let turn = crate::render::frame_plan::hold_turn(held_rot, vp.rotation);
        // U39: the jump floor only where a jump stands between the held frame and the view
        // (`frame_plan::hold_jump_next`), never inferred from a zoom velocity only Space writes.
        let jumped = self.perf.hold_jump[v.min(1)];
        let stepping = self.perf.hold_home_step[v.min(1)] || full;
        let (t, code) = crate::render::frame_plan::hold_transform(gap_oct, jumped, stepping, off);
        // The held picture keeps the colors it had when the jump came (`Perf::jump_win`), taken on
        // the jump's first held frame — before anything at the new view could feed the window — and
        // kept through a second click or a snap until the new picture replaces it.
        if jumped && self.perf.jump_win[v.min(1)].is_none() {
            let win = self.live_norm_window(v.min(1));
            self.perf.jump_win[v.min(1)] = Some((win, self.norm_user_sig()));
        }
        let p = &mut self.perf.hold_floor_pending[v.min(1)];
        *p = (*p).max(code);
        (t, turn)
    }

    /// View `v`'s picture drawn at `held` (`RefCache::drawn_view`), placed for the view at `center`
    /// and `2^l2` (its span as a mantissa over `2^delta_exp`): [`Self::hold_transform_for`].
    /// Unmoved when nothing has been drawn: the first picture is this view's. `direct`: the view
    /// now is (`frame_plan::direct_hold_full_size`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn place_held(
        &mut self,
        v: usize,
        held: Option<&crate::DrawnView>,
        center: &[fractadyne_core::BigFloat; 2],
        l2: f64,
        delta_exp: i32,
        span: (f64, f64),
        precision: usize,
        direct: bool,
    ) -> ([f32; 3], [f32; 2]) {
        let Some(held) = held else { return ([0.0, 0.0, 1.0], [0.0, 0.0]) };
        let gap = held.l2 - l2;
        let (octaves, part) = crate::render::frame_plan::offset_octaves_past_floor(gap);
        let off = |i: usize, span: f64| {
            let d = fractadyne_core::ref_offset_mantissa(&center[i], &held.center[i], delta_exp + octaves, precision);
            d / span * (-part).exp2()
        };
        let off = (off(0, span.0), off(1, span.1));
        let full = direct && crate::render::frame_plan::direct_hold_full_size(gap);
        self.hold_transform_for(v, gap, off, held.rot, full)
    }

    /// A moving df32 frame of view `lr` did not render live, for `why`: remember it, and under
    /// `FRACTADYNE_TRACE=live` say so once when that reason starts to apply (`detail` is built only
    /// then).
    pub(crate) fn note_live_no(&mut self, lr: usize, why: LiveNo, detail: impl FnOnce() -> String) {
        if self.perf.live_no[lr] == why as u8 {
            return;
        }
        self.perf.live_no[lr] = why as u8;
        if crate::diag::trace_on("live") {
            crate::diag::trace(
                "live",
                format!("live-refresh v={lr} f={} No: {why:?} {}", self.perf.frame_idx, detail()),
            );
        }
    }
}

impl FractadyneApp {
    /// `build_params` stage: present-gating ("prefer detail", stage B) — decide whether
    /// this frame's display serves the held snapshot while compose work runs underneath,
    /// arm the settled-cost probe, and choose the color-pass AA widening; outs in
    /// [`PresentGate`]. W5: the decision is the pure `decide::decide_present` (the notes moved
    /// with it); this gathers its inputs, applies the state it writes and records it for replay.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn bp_present_gate(
        &mut self,
        chunk_mode: RenderMode,
        chunk_over: bool,
        chunk_range: Option<[u32; 2]>,
        probe_fired: bool,
        tile_work: bool,
        res_scale: f64,
        interacting: bool,
        offscreen: bool,
        will_reproject: bool,
        key_changed: bool,
        gpu_iter: u32,
        ss: u32,
        spx: u64,
        vidx: usize,
        vs: usize,
        vsub: usize,
    ) -> PresentGate {
        // W5: every value the gate reads, gathered — the decision is the pure
        // `decide::decide_present` (its notes moved with it), so a recording replays it exactly.
        let inputs = crate::render::decide::PresentInputs {
            direct: chunk_mode.is_direct(),
            chunk_over,
            chunk_range,
            probe_fired,
            tile_work,
            grid_composing: self.perf.tile_state[vidx].as_ref().is_some_and(|g| match g.geo {
                None => true, // armed — the coarse arm frame is about to render
                Some((gres, _, side)) => {
                    let total = gres[0].div_ceil(side).max(1) * gres[1].div_ceil(side).max(1);
                    g.next < total
                }
            }),
            res_scale,
            interacting,
            offscreen,
            will_reproject,
            key_changed,
            gpu_iter,
            ss,
            spx,
            prefer_detail: self.render_cfg.prefer_detail,
            tour_playing: self.tour_playing(),
            aa: self.render_cfg.aa,
            hold_active: self.perf.hold_active[vs],
            pin_active: self.perf.pin[vsub].is_some(),
            chunk_dirty: self.perf.chunk_dirty[vsub],
            live_verified: self.perf.content[vs.min(1)].live_verified(),
            aa_unmeasured: self.perf.aa_measured[vs].is_none() && self.perf.aa_probe[vs].is_none(),
            frame: self.perf.frame_idx,
            // A held jump picture waits for the new view's palette window: only under normalized
            // coloring — the held picture's, or the live view's (a snap wipes the live one until
            // the new view's readings return) — until the view's mapping is adopted, and no longer
            // than `JUMP_MAP_WAIT_S` once the compose is done.
            await_map: {
                let vb = vs.min(1);
                self.perf.jump_win[vb].is_some_and(|(w, _)| w.is_some() || self.live_norm_window(vb).is_some())
                    && !self.perf.norm_locked[vb]
                    && self.perf.jump_map_until[vb].is_none_or(|t| crate::app_micros() < t)
            },
            tiles_live: self.perf.tile_state[vidx].as_ref().is_some_and(|g| {
                g.geo.is_some_and(|(gres, _, side)| {
                    let total = gres[0].div_ceil(side).max(1) * gres[1].div_ceil(side).max(1);
                    let held = self.perf.hold_active[vs].then_some(self.perf.content[vs.min(1)].hold_w);
                    (tile_work || g.next < total) && crate::render::decide::tiles_show_live(held, g.seed_w, gres[0])
                })
            }),
        };
        let d = crate::render::decide::decide_present(&inputs);
        // The state the decision writes.
        let vb = vs.min(1);
        self.perf.jump_map_until[vb] = d.awaiting_map.then(|| {
            self.perf.jump_map_until[vb]
                .unwrap_or_else(|| crate::app_micros() + (crate::tunables::JUMP_MAP_WAIT_S * 1.0e6) as u64)
        });
        if d.awaiting_map && crate::diag::trace_on("tile") {
            crate::diag::trace(
                "tile",
                format!("hold-for-map v={vs} f={}: the held jump picture waits for the new view's palette window", self.perf.frame_idx),
            );
        }
        self.perf.hold_active[vs] = d.hold_active;
        if let Some(v) = d.hold_verified {
            self.perf.content[vs.min(1)].hold_verified = v;
        }
        // ⭐Stage 3 (the user, 2026-12-02): a walk at rest that keeps a value refresh's picture shows its
        // own once that has converged (`value_refresh::walk_converged`), and goes on underneath: the GPU
        // serves the snapshot only while it is verified, and shows the walk live without it. ⛔Only a
        // reading of a pass sent at rest counts: one of a moving pass after the snapshot would reveal a
        // texture the drag left half drawn. So a moving frame moves the mark on (a frame planned as
        // moving at the stop, `Limits::settling`, is one).
        if let Some(since) = self.perf.hold_value_pic[vs] {
            let ct = &mut self.perf.content[vs.min(1)];
            let ready = ct.last.as_ref().is_some_and(|r| {
                crate::render::value_refresh::walk_converged(r.tag, r.cursor, r.escaped, r.px, r.esc_max_bits, since)
            });
            if !d.display_hold {
                self.perf.hold_value_pic[vs] = None;
            } else if interacting {
                self.perf.hold_value_pic[vs] = Some(self.perf.frame_idx);
            } else if ready && ct.hold_verified {
                ct.hold_verified = false;
                self.perf.hold_value_pic[vs] = None;
                if crate::diag::trace_on("tile") {
                    crate::diag::trace(
                        "tile",
                        format!("value-hold-reveal v={vs} f={}: the walk at rest has converged; shown over the value picture", self.perf.frame_idx),
                    );
                }
            }
        }
        if let Some(p) = d.aa_probe {
            self.perf.aa_probe[vs] = Some((p.ss, p.frame, 0.0, p.steps));
        }
        self.record_decision("present", vsub, &inputs, &d);
        PresentGate { hold_copy: d.hold_copy, display_hold: d.display_hold, pin_gate: d.pin_gate, aa_filter: d.aa_filter }
    }
}

impl FractadyneApp {

    /// `build_params` stage: bound this frame's GPU work (watchdog budget), run the
    /// adaptive live-iteration probe + the escape-range/gradient drains, and derive the
    /// frame's iteration ask. Body moved verbatim from `build_params`; the stage's whole
    /// interface is scalars in, [`BudgetPlan`] out (every `self` effect is on `perf`, except
    /// the appetite re-pick, which clears the view's reference). W5: the climb is the pure
    /// `decide::decide_iter` over a recorded inputs struct; this gathers its inputs, applies the
    /// state it writes, runs the drains between its traces and records it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn bp_frame_budget(
        &mut self,
        center: (f64, f64),
        magnification: f64,
        log2mag: f64,
        fractal: FractalKind,
        julia: bool,
        eff_iter: u32,
        interacting: bool,
        resolution: [u32; 2],
        view_id: u32,
    ) -> BudgetPlan {
        // Bound per-frame GPU work so a single render can't trip the OS GPU watchdog
        // (TDR ≈ 2 s → device-lost crash). Work ≈ texels × iterations = px·ss²·iter.
        //
        // The key balance: a huge iteration count at deep zoom on a large window resolves
        // the boundary's sub-pixel "dust" into per-pixel noise once it starves the budget
        // of resolution/anti-aliasing. So cap the live iteration count at what's affordable
        // at *native* resolution — but never below a zoom-appropriate floor, so deep
        // interiors stay resolved (clamping iterations with no floor was the old
        // uniform-screen bug). Only when even that floor can't fit (extreme depth on a very
        // large window) do we fall back to reducing the iteration-texture resolution.
        let px = (resolution[0].max(1) as u64) * (resolution[1].max(1) as u64);
        // Work budget is *interaction-aware*, the iteration count is NOT. While moving we spend a
        // tight budget (settle spends ~6×); the smaller budget shrinks the iteration-texture
        // resolution (blurrier motion, sharp on settle) via `res_scale` below. Crucially the
        // iteration COUNT stays the zoom-appropriate one in both states: a hard motion cap (was
        // 50k) starves deep views of the iterations needed to escape — past ~1e420× everything
        // reads as interior and the moving frame goes solid black. `zoom_iter_cap` already bounds
        // the count so it never over-resolves sub-pixel "dust"; let resolution, not iterations,
        // absorb the motion budget. (Full-iter deep frames are cheap — reduced res keeps them fast.)
        // floatexp (mode 2, >= PERT_FE_THRESHOLD) costs several× more per iteration than df32, and
        // right at the df32→floatexp crossover the BLA table is still being built off-thread, so the
        // first floatexp frames run the *full* iteration count. At native resolution that single frame
        // can exceed the GPU watchdog (TDR) and freeze the whole app mid-dive — exactly the hang seen
        // when a fast live dive crosses ~1e28×. Shrink the interacting budget for mode 2 so resolution
        // (not the watchdog) absorbs the cost. Settle frames keep the full budget: by then the
        // reference + BLA have landed and the frame is cheap even in floatexp.
        // Deep df32 *perturbation* (1e4× … 1e28×) is as GPU-heavy per moving frame as floatexp, so it
        // needs the same relief: without it a continuous zoom (esp. zoom-OUT, which gets neither
        // pan-reprojection nor the floatexp motion-freeze) renders full-budget ~150 ms frames that
        // pile into the vsync swapchain faster than the GPU drains — the event loop blocks on
        // present and the app hangs ("Not Responding"). Shrink the *moving* budget so resolution
        // absorbs the cost; settle frames keep the full `wb*6`, so the final image is unchanged.
        // `is_fe` is deliberately not bound here: it now matters only inside `frame_cost`, and the
        // two places downstream that mention it do so to explain why they are NOT gated on it.
        let FrameCost { is_pert, budget, iter_cap, .. } = frame_cost(
            self.effective_work_budget(),
            self.live_render_mode(fractal, julia, magnification),
            interacting,
        );
        // ADAPTIVE LIVE ITERATION BUDGET (settled frames only): the climb is the pure
        // `decide::decide_iter` (its notes moved with it), so a recording replays it exactly. Gathered
        // here: the MAXITER reading drained this frame, the reference's evidence for the boost seed,
        // whether a reference build is in flight, and the view's climb state.
        let vb = (view_id as usize).min(1);
        // A stepped Home's stop wants only what its depth wants (`home_stop_iter`): the climb's
        // APPETITE, so its budget is the ask the pass runs at and its readings are judged.
        let eff_iter = crate::render::frame_plan::home_stop_iter(eff_iter, log2mag, interacting, self.perf.hold_home_step[vb]);
        let climb_in = {
            use std::sync::atomic::Ordering::SeqCst;
            let rc = &self.ref_cache[vb];
            let p = &self.perf;
            decide::IterInputs {
                interacting,
                auto_iter: self.render_cfg.auto_iter,
                eff_iter,
                log2mag,
                iter_cap,
                reading: Some(p.maxiter_sink[vb].swap(u64::MAX, SeqCst)).filter(|&r| r != u64::MAX),
                ref_len: rc.orbit_len,
                ref_escaped: seed_evidence(
                    is_pert,
                    rc.ref_pt.is_some(),
                    rc.partial,
                    rc.orbit_tail.as_ref().is_some_and(|t| t.escaped),
                ),
                recompute_in_flight: self.recompute_rx[vb].is_some(),
                state: decide::IterState {
                    boost: p.iter_boost[vb],
                    probe: p.iter_probe[vb],
                    plateau: p.iter_plateau[vb],
                    stall: p.iter_stall[vb],
                    stall_base: p.iter_stall_base[vb],
                    exhausted: p.iter_exhausted[vb],
                    repicked: p.iter_repicked[vb],
                    verdict: p.iter_verdict[vb],
                    capped_frac: p.capped_frac[vb],
                    budget_measured: p.budget_measured[vb],
                    budget_maxed: p.budget_maxed[vb],
                },
            }
        };
        let climb = decide::decide_iter(&climb_in);
        // W6 (U54): the climb's verdict on this frame's MAXITER reading, into the record — a reading
        // judged at another budget used to be dropped without a trace. Why it was not judged comes
        // from the reading's provenance (the counter readback that published it, still on the
        // content sink this frame): the shader ran to a count other than the ask (a missing or
        // partial reference caps it, the SA-skip rescue raises it), or the ask has moved since.
        {
            use crate::diag::frame_record::climb_read;
            let prov = self.perf.content_sink[vb].lock().ok().and_then(|g| g.as_ref().map(|r| r.prov));
            let capped = prov.is_some_and(|p| p.shader_iter != p.ask);
            let code = if !climb.reached_ask {
                climb_read::NONE
            } else if !climb.stale {
                climb_read::JUDGED
            } else if capped {
                climb_read::SHADER_CAP
            } else {
                climb_read::OTHER_ASK
            };
            self.perf.rec[vb].climb_read = code;
            // The provenance gate's two climb terms (`ProvTally`).
            let t = &mut self.perf.prov[vb];
            if code == climb_read::JUDGED && capped {
                t.judged_capped += 1;
                crate::diag::log_line(
                    "render",
                    &format!("⚠PROVENANCE: view {vb}: the climb JUDGED a MAXITER reading the shader ran to a cap, not the ask"),
                );
            }
            if climb_in.interacting || code == climb_read::JUDGED {
                t.settled_discards = 0;
            } else if code == climb_read::OTHER_ASK || code == climb_read::SHADER_CAP {
                t.settled_discards += 1;
                if t.settled_discards == CLIMB_STARVE_READS {
                    t.climb_starved += 1;
                    crate::diag::log_line(
                        "render",
                        &format!(
                            "⚠CLIMB STARVED: view {vb}: {CLIMB_STARVE_READS} settled MAXITER readings discarded in a row, none judged (the last: {})",
                            if code == climb_read::SHADER_CAP { "the shader ran to a cap" } else { "measured at another ask" }
                        ),
                    );
                }
            }
        }
        {
            let (p, s) = (&mut self.perf, &climb.state);
            p.iter_boost[vb] = s.boost;
            p.iter_probe[vb] = s.probe;
            p.iter_plateau[vb] = s.plateau;
            p.iter_stall[vb] = s.stall;
            p.iter_stall_base[vb] = s.stall_base;
            p.iter_exhausted[vb] = s.exhausted;
            p.iter_repicked[vb] = s.repicked;
            p.iter_verdict[vb] = s.verdict;
            p.capped_frac[vb] = s.capped_frac;
            p.budget_measured[vb] = s.budget_measured;
            p.budget_maxed[vb] = s.budget_maxed;
            p.iter_planned[vb] = climb.planned;
        }
        if climb.repick {
            self.ref_cache[vb].ref_pt = None; // force a fresh pick (no reuse-extend)
            self.recompute_rx[vb] = None; // drop any in-flight extend of the poor incumbent
        }
        for e in climb.events.iter().filter(|e| e.before_drains()) {
            e.trace();
        }
        {
            use std::sync::atomic::Ordering::SeqCst;
            let (budget_now, reached_ask) = (climb.budget_now, climb.reached_ask);
            // Drain the escape-range reading (live auto-normalization input) and EMA it — the
            // range moves smoothly with the view, and the EMA keeps the derived palette mapping
            // from flickering frame to frame.
            // Local-gradient drain: `(Σ×16) << 32 | (n + 1)`; 0 = never published this frame.
            // Decide-once-and-hold for the live normalization mapping (`norm_feed_decision`):
            // the signature is the view + the count its pixels run to (`view_norm_sig`). Computed
            // here, applied to BOTH drains below, and the lock is taken when the RANGE adopts (the
            // gradient may arrive on its own; it must not lock a mapping whose range is still the
            // old view's).
            let nsig = self.view_norm_sig(vb, center, log2mag, budget_now, is_pert);
            // This frame's signature travels WITH the render it is about to submit and comes back
            // attached to that render's reading — see `MandelbrotParams::norm_sig`. Stashed here
            // because `bp_finish_params` (which builds the params) runs later in this same frame.
            self.perf.norm_sig_submit[vb] = nsig;
            // ⭐The signature that came BACK with the reading now on the sink. A mismatch means it
            // was measured at a different view — see `norm_reading_is_current`.
            let read_sig = self.perf.norm_sig_sink[vb].load(SeqCst);
            // …and whether that reading covered its frame's whole ask (see `norm_reading_bound`).
            let read_complete = self.perf.norm_complete_sink[vb].load(SeqCst);
            let reading_current = norm_reading_is_current(read_sig, nsig, interacting);
            // Whether the reading is a finished grid's, which decides the windows (`grid_colors`).
            let rank = self.grid_reading_rank(vb, reading_current, interacting);
            let nfeed = match rank {
                ReadingRank::Decides => NormFeed::Adopt,
                _ => norm_feed_decision(nsig, self.perf.norm_sig[vb], self.perf.norm_locked[vb], interacting),
            };
            // Is the window already fed describing THIS view (or, while moving, its neighbor)?
            let same_view = interacting || self.perf.norm_sig[vb] == nsig;
            if self.perf.norm_sig[vb] != nsig {
                // Leaving a view that had rested: the verdict it rested with (`alias_limit`), at the
                // palette rate it has now, the slider moved since or not.
                if self.perf.norm_locked[vb] {
                    self.perf.norm_rested[vb] = self.norm_aliases(vb);
                }
                self.perf.norm_sig[vb] = nsig;
                self.perf.norm_locked[vb] = false;
            }
            if !reading_current {
                // W6 (U54's family): a discard is counted in the record, not only traced.
                self.perf.rec[vb].norm_discard = true;
                // Drop it rather than feed it: it describes a view that is no longer on screen.
                // Clearing (not peeking) so the next frame sees a genuinely fresh one.
                // …but this view's own short preview keeps its step between neighbors: not every still
                // view measures its own (`norm_preview_sig`).
                let own_preview = read_sig == norm_preview_sig(nsig);
                if !own_preview {
                    self.perf.grad_sink[vb].store(0, SeqCst);
                    if let Ok(mut h) = self.perf.hist_sink[vb].lock() {
                        *h = None; // same reading, same verdict: it was measured somewhere else
                    }
                }
                self.perf.norm_sink[vb].store(u64::MAX, SeqCst);
                self.perf.trap_sink[vb].store(u64::MAX, SeqCst);
                self.perf.inside_sink[vb].store(u64::MAX, SeqCst);
                if let Ok(mut h) = self.perf.stat_sink[vb].lock() {
                    *h = None;
                }
                if let Ok(mut h) = self.perf.norm_hist_sink[vb].lock() {
                    *h = None;
                }
                crate::diag::trace(
                    "req",
                    if own_preview {
                        format!("norm reading discarded: view={vb} a short preview of this view (its step between neighbors kept)")
                    } else {
                        format!("norm reading discarded: view={vb} measured at a different view (sig {read_sig:016x} != {nsig:016x})")
                    },
                );
            }
            let gr = self.perf.grad_sink[vb].swap(0, SeqCst);
            if gr != 0 && nfeed != NormFeed::Hold {
                let (sum, n) = ((gr >> 32) as u32, (gr as u32).saturating_sub(1));
                if n > 0 {
                    let mean = (sum as f32) / 16.0 / (n as f32);
                    self.perf.norm_grad[vb] = Some(match (nfeed, self.perf.norm_grad[vb]) {
                        // Adoption takes the settled reading outright — decided once.
                        (NormFeed::Adopt, _) | (_, None) => mean,
                        // Motion: same 0.3 EMA as the range, so nothing flickers frame to frame.
                        (NormFeed::Chase, Some(g)) => g + 0.3 * (mean - g),
                        (NormFeed::Hold, Some(g)) => g, // unreachable (gated above)
                    });
                }
            }
            // The step histogram: fed under exactly the rules the mean just followed — adopted
            // outright on a settled decision, EMA'd per bucket while moving, left alone on Hold —
            // so the statistic the guard decides on can never run ahead of, or behind, the range
            // it decides about.
            let hist = self.perf.hist_sink[vb].lock().ok().and_then(|mut h| h.take());
            if let Some(h) = hist.filter(|_| nfeed != NormFeed::Hold) {
                let total: u64 = h.iter().map(|&c| c as u64).sum();
                if total > 0 {
                    let frac: [f32; fractadyne_gpu::GRAD_HIST_BUCKETS] =
                        std::array::from_fn(|i| h[i] as f32 / total as f32);
                    self.perf.norm_hist[vb] = Some(match (nfeed, self.perf.norm_hist[vb]) {
                        (NormFeed::Adopt, _) | (_, None) => frac,
                        (NormFeed::Chase, Some(old)) => {
                            std::array::from_fn(|i| old[i] + 0.3 * (frac[i] - old[i]))
                        }
                        (NormFeed::Hold, Some(old)) => old, // unreachable (filtered above)
                    });
                }
            }
            // Does the SHOWN window jump to the fed one this frame, or glide to it? A settled
            // view deciding its mapping (`Adopt`) and the hold-break recovery are discontinuities
            // the eye expects; a moving view tracking its own drift (`Chase`) is what must be
            // smooth. Set by the feed below, consumed by the glide after it.
            let mut norm_snap = false;
            // The frame's CONTENT reading (escaped pixels, tagged with its render): fed to the
            // view's `ContentTrack`, which the present gate and the pin verdict consult. Its
            // trace is what says whether the frame that reached the screen had a picture.
            if let Some(r) = self.perf.content_sink[vb].lock().ok().and_then(|mut g| g.take()) {
                // A counted pass's running texels bound the rest of ITS walk (`walk_charged_px`).
                self.perf.chunk_running[vb] = walk_running_feed(
                    self.perf.chunk_running[vb],
                    self.perf.chunk_walk_epoch[vb],
                    r.walk,
                    r.cursor,
                    r.running,
                );
                // Into the frame record, ONLY here where a reading arrives, and stamped with the
                // render it describes (`r.tag`). The work counters come from the same readback of
                // the same armed frame (one `CounterRead::pump`, which runs in `prepare`, i.e.
                // never while `update` is running), so they are that render's too.
                // The view's ESCAPE ONSET (`WALK_ONSET`): the lowest escape any reading of it has seen.
                // A walk's passes each report the escapes in their own window, so their minimum is
                // where the picture begins to escape; `bp_chunk_tiling` forgets it with the view.
                // ⚠Only a reading of a dispatch made since then: readings land two or three frames
                // after their pass, and the last moving frames' are of shallower views, whose
                // pixels escape sooner — an onset too low puts cheap territory in the region, and
                // its license is earned there and carried into the dear part again.
                if r.escaped > 0 && r.esc_min_bits != u32::MAX && r.prov.frame >= self.perf.walk_onset_from[vb] {
                    let lo = f32::from_bits(r.esc_min_bits);
                    if lo.is_finite() && lo >= 1.0 {
                        let lo = lo as u32;
                        let o = &mut self.perf.walk_onset[vb];
                        *o = if *o == 0 { lo } else { (*o).min(lo) };
                    }
                }
                {
                    let (rebase, bla_skip) = self.live_work_counters(vb);
                    let rec = &mut self.perf.rec[vb];
                    rec.ctr_new = true;
                    rec.ctr_tag = r.tag;
                    rec.ctr_cursor = r.cursor;
                    rec.ctr_escaped = r.escaped;
                    rec.ctr_px = r.px;
                    rec.ctr_rebase = rebase;
                    rec.ctr_bla_skip = bla_skip;
                    // W6: the dispatch it measured, and the ask against the count the shader ran to.
                    rec.ctr_prov_frame = r.prov.frame;
                    rec.ctr_prov_ask = r.prov.ask;
                    rec.ctr_prov_shader = r.prov.shader_iter;
                }
                // The escape distribution of a COMPLETE walk only (see `Perf::esc_hist`): the
                // cursor reached the ask the view was last planned at, and the histogram is not
                // the all-zero of a single-pass frame (which never runs `fs_resolve`).
                // ⚠`planned_ask`, not the frame record's `gpu_iter`: the record is written later in
                // the frame and reset at its end, so at this drain it read 0 on every first plan of a
                // frame and this histogram was never stored — from beta.123, when it was added, to
                // W4 (no `esc-hist` line in six 2^800 dives with 60-107 completed pins each).
                if r.esc_hist.iter().any(|&c| c > 0)
                    && self.perf.planned_ask[vb] > 0
                    && r.cursor >= self.perf.planned_ask[vb]
                {
                    // How far below the range's top most of the picture escapes: the quantity
                    // `MOTION_NEED_QUANTILE` trades on. Traced when the stored walk changes.
                    if crate::diag::trace_on("gpu") && self.perf.esc_hist[vb] != Some(r.esc_hist) {
                        let q = |p: f64| escape_quantile(&r.esc_hist, p).unwrap_or(0.0);
                        let top = if r.esc_max_bits == u32::MAX { 0.0 } else { f32::from_bits(r.esc_max_bits) as f64 };
                        crate::diag::trace(
                            "gpu",
                            format!(
                                "esc-hist v{vb}: p50 {:.0} p90 {:.0} p99 {:.0} top {top:.0} (cursor {}, {} samples)",
                                q(0.5),
                                q(0.9),
                                q(0.99),
                                r.cursor,
                                r.esc_hist.iter().map(|&c| c as u64).sum::<u64>()
                            ),
                        );
                    }
                    self.perf.esc_hist[vb] = Some(r.esc_hist);
                    self.perf.esc_top[vb] =
                        (r.esc_max_bits != u32::MAX).then(|| f32::from_bits(r.esc_max_bits)).filter(|t| t.is_finite());
                }
                let ct = &mut self.perf.content[vb];
                ct.feed(r);
                if crate::diag::trace_on("gpu") {
                    let detail = content_has_detail(r.escaped, r.px);
                    let range = if r.esc_min_bits == u32::MAX {
                        "none".to_string()
                    } else {
                        format!(
                            "[{:.0},{:.0}]",
                            f32::from_bits(r.esc_min_bits),
                            f32::from_bits(r.esc_max_bits)
                        )
                    };
                    crate::diag::trace(
                        "gpu",
                        format!(
                            "content: view={vb} tag={} cursor={} escaped={}/{} ({:.2}%) range={range} \
                             verdict={} live_tag={} live_ok={} hold_ok={} converged={}",
                            r.tag,
                            r.cursor,
                            r.escaped,
                            r.px,
                            100.0 * r.escaped as f64 / r.px.max(1) as f64,
                            if detail { "detail" } else { "BLANK" },
                            ct.live_tag,
                            ct.live_verified(),
                            ct.hold_verified,
                            ct.converged_for(r.tag),
                        ),
                    );
                }
            }
            let nr = self.perf.norm_sink[vb].swap(u64::MAX, SeqCst);
            // The fine escape histogram measured with that range (published just before it by the
            // same readback, which never runs while this does), taken with it either way.
            let nhist = self.perf.norm_hist_sink[vb].lock().ok().and_then(|mut g| g.take());
            // A reading of the WHOLE WALK at the view on screen, escapes or none: the one the range
            // locks on and the climb decides on. Supersampling waits for it, and a finished walk
            // re-sends its tail until it lands (`walk_read_sig`).
            // ⚠`read_complete` alone does not say so: a moving frame's one-pass preview is
            // "complete" (it IS what is displayed), and at startup the settle's first drain read the
            // [0, 253) preview of the same view — no escapes yet — as this view's reading, so the
            // tail stopped re-sending and the walk's real reading never came (2.3e11×, 2026-10-07).
            // Such a preview has its own signature now (`norm_preview_sig`), so it is not `reading_current`.
            if nr != u64::MAX && reached_ask && read_complete && reading_current && !interacting {
                self.perf.walk_read_sig[vb] = nsig;
            }
            // ⚠**The two ways to get no normalization are indistinguishable without this.** A drain
            // that publishes an EMPTY range (the seed `u32::MAX` floor untouched: no escaped pixel
            // was committed) fails the validity test below and falls out silently, which reads in a
            // log exactly like never having been armed. The 2026-09-18 soak at 1e51 counted zero
            // `norm range` AND zero discards, and only this line can say which of the two it was.
            if nr == u64::MAX {
                crate::diag::trace("gpu", format!("norm drain: view={vb} nothing published"));
            }
            if nr != u64::MAX {
                let (min_b, max_b) = ((nr >> 32) as u32, nr as u32);
                if min_b == u32::MAX || max_b < min_b {
                    crate::diag::trace(
                        "gpu",
                        format!(
                            "norm reading EMPTY: view={vb} min_bits={min_b:#010x} max_bits={max_b:#010x} \
                             — a pass ran and committed no escaped pixel"
                        ),
                    );
                }
                if min_b != u32::MAX && max_b >= min_b {
                    let (mn, mx) = (f32::from_bits(min_b), f32::from_bits(max_b));
                    if mn.is_finite() && mx.is_finite() && mx >= mn {
                        // The count base the view asks for next (coloring plan D2): from the
                        // lowest count a reading of the view on screen saw.
                        if reading_current {
                            let next = fractadyne_gpu::live_count_base(self.perf.count_base[vb], Some(f64::from(mn)));
                            if next != self.perf.count_base[vb] {
                                crate::diag::log_line(
                                    "render",
                                    &format!("count base v{vb}: {} -> {next} (the lowest count read {mn})", self.perf.count_base[vb]),
                                );
                                self.perf.count_base[vb] = next;
                            }
                        }
                        // A chunked frame's reading spans ONE PASS's iteration band, not the
                        // frame — see `norm_window_feed` (the noise-vs-flat field report).
                        // ⚠Classified by REGIME (`chunk_governed`), never by the cursor:
                        // readings lag their dispatches by 2-3 frames, so a completed walk's
                        // last band arrives with the cursor already at the ask — by-cursor
                        // classification fed that lone band to the EMA as a whole-frame range
                        // and dragged the palette window onto it ("flashed correct coloring
                        // briefly, then flat"). Under chunk governance readings ONLY accumulate;
                        // the feed fires at the completion EVENT in the chunk block, and
                        // stragglers fold into the next walk's accumulator, where same-view
                        // bands are harmless.
                        // ⭐⭐EVERY READING IS NOW A WHOLE-FRAME RANGE, chunked or not, so it feeds
                        // the EMA directly. `fs_resolve` commits the escape range over the whole
                        // frame each chunked frame (see the note there); the old code had to
                        // ACCUMULATE mid-walk and feed only at a walk-completion event, because a
                        // chunked reading was bounded by that pass's ITERATION WINDOW rather than
                        // by the frame.
                        // ⛔That bookkeeping is what broke this feature in the field: on a user's
                        // 9.83e27 view the completion event never fired, `norm_range` stayed None
                        // for the whole session, "Normalize deep colors" silently did nothing and
                        // the exterior aliased into speckle. Measured before the fix: consecutive
                        // frames read [46422,54614] then [54614,63736] — adjacent windows, never a
                        // frame range. After: [45075,63736] on the first reading.
                        // ⭐TWO WINDOWS, ONE FEED. The escape RANGE keeps the frame's true top: it
                        // sizes a moving frame's walk, says when a refresh has reached its picture
                        // and feeds the autopilot. The PALETTE's window takes its top where most of
                        // the picture has escaped (`norm_palette_top`), so a few pixels escaping
                        // just under the ask beside a minibrot do not set every color on screen.
                        // Both are fed under the same decision, so they lock, hold and re-adopt
                        // together.
                        let top = norm_palette_top(mn, mx, nhist.as_ref(), crate::tunables::cost().norm_top_quantile);
                        // Held — unless the reading proves the hold wrong (see `norm_hold_break`):
                        // then re-adopt instead of freezing a mapping for a picture that is not on
                        // screen.
                        let hold_broken = nfeed == NormFeed::Hold
                            && rank != ReadingRank::Decided
                            && self.perf.norm_range[vb].is_some_and(|held| norm_hold_break(held, (mn, mx)));
                        if hold_broken {
                            let held = self.perf.norm_range[vb].unwrap_or_default();
                            crate::diag::trace(
                                "gpu",
                                format!(
                                    "norm hold BROKEN: held [{:.0},{:.0}] vs frame [{mn:.0},{mx:.0}] — re-adopting",
                                    held.0, held.1
                                ),
                            );
                            norm_snap = true; // recovery: show the right mapping now
                        }
                        if nfeed == NormFeed::Adopt && read_complete {
                            self.perf.norm_locked[vb] = true;
                            norm_snap = true; // a settled view decides its mapping outright
                        }
                        let fed_before = self.perf.norm_pal[vb];
                        self.perf.norm_range[vb] = norm_feed_window(
                            self.perf.norm_range[vb],
                            (mn, mx),
                            nfeed,
                            read_complete,
                            same_view,
                            hold_broken,
                        );
                        self.perf.norm_pal[vb] = norm_feed_window(
                            self.perf.norm_pal[vb],
                            (mn, top),
                            nfeed,
                            read_complete,
                            same_view,
                            hold_broken,
                        );
                        // Equalize colors (C6): the distribution, under the same decision as the
                        // window. A reading of part of a walk is taken only while nothing is held:
                        // its escapes so far are the lowest, not the picture's.
                        if read_complete || self.perf.eq_fed[vb].is_none() {
                            if let Some(q) = nhist.as_ref().and_then(|h| h.quantiles(mn, mx)) {
                                self.perf.eq_fed[vb] = eq_feed(self.perf.eq_fed[vb].take(), q, nfeed, hold_broken);
                            }
                        }
                        // The next frame's fine histogram is measured from this reading's floor.
                        self.perf.norm_base[vb] = mn.max(0.0);
                        if let Some((lo, hi)) = self.perf.norm_pal[vb].filter(|_| self.perf.norm_pal[vb] != fed_before) {
                            bl::emit(vb, bl::Kind::PaletteFeed, lo.max(0.0) as u32, hi.max(0.0) as u32, 0.0);
                        }
                        crate::diag::trace(
                            "gpu",
                            format!(
                                "norm range: view={vb} frame [{mn:.0},{mx:.0}] top {top:.0} {} complete={read_complete} {nfeed:?} governed={} ema {:?} pal {:?} grad {:?} phase/px {:.3} alias={} engaged={}",
                                norm_hist_summary(nhist.as_ref()),
                                self.perf.chunk_governed[vb],
                                self.perf.norm_range[vb],
                                self.perf.norm_pal[vb],
                                self.perf.norm_grad[vb],
                                // The MEAN phase per pixel, kept for comparison with older logs —
                                // it no longer decides anything. (Printing it with `coloring.cycle`
                                // once showed `phase/px 0.000` on every reading and sent a whole
                                // investigation after a missing reading that was arriving fine.)
                                self.perf.norm_grad[vb].unwrap_or(0.0) * self.color_cycle(),
                                // ⭐What the guard ACTUALLY tests, from the same function it calls,
                                // so the trace can never again print a lookalike statistic.
                                self.norm_alias_fraction(vb)
                                    .map_or("none".to_string(), |f| format!("{f:.3}")),
                                self.live_norm_cycle_offset(vb).is_some()
                            ),
                        );
                    }
                }
            }
            // Advance the SHOWN window toward the fed one, once per frame per view: a reading that
            // lands every few frames then reaches the screen as a drift rather than a snap
            // (`norm_glide_step`). This runs every frame, not only on reading frames, so the step
            // is one frame's worth however sparsely the readings arrive.
            // …and the distribution Equalize colors shows, gliding to the fed one as the window does.
            self.perf.eq_shown[vb] =
                eq_glide(self.perf.eq_shown[vb].take(), self.perf.eq_fed[vb].as_deref(), norm_snap, (self.perf.last_dt_ms / 1000.0) as f32);
            self.perf.norm_shown[vb] = self
                .perf
                .norm_pal[vb]
                .map(|target| norm_glide_step(self.perf.norm_shown[vb], target, norm_snap, self.norm_pace(vb)));
            // The orbit trap's window, every frame likewise: its own feed and glide.
            let of = ValueReading { at_rest: !interacting, whole: read_complete, rank };
            self.trap_window_drain(vb, of);
            // ...and the inside's (C4).
            self.inside_window_drain(vb, of);
            // ...and the statistics' fit for the layer, the bump and the gloss (`layer_fit`).
            self.stat_fit_drain(vb, !interacting, rank);
        }
        for e in climb.events.iter().filter(|e| !e.before_drains()) {
            e.trace();
        }
        self.record_decision("iter", vb, &climb_in, &climb);
        BudgetPlan { px, is_pert, budget, iter_cap, gpu_iter: climb.gpu_iter, sig_ask: climb.budget_now }
    }
}
