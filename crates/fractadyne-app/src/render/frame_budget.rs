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
