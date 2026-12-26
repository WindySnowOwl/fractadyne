//! Settling the view: resolution and idle tests, the settle tiles and their grid, the view's activity and quiescence, and the reuse tests.

use super::*;

/// One view's activity, as the quiescence test reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ViewActivity {
    /// A tiled settle grid is mid-refinement.
    pub tile_pending: bool,
    /// A chunked iteration walk is mid-progression.
    pub chunk_pending: bool,
    /// A reference-orbit build is in flight for this view.
    pub building: bool,
    /// Frames since this view last ENCODED an iterate pass (`fe_dispatch_frame`).
    pub frames_since_dispatch: u64,
}

/// Quiet frames after the last dispatch before a view counts as settled. The tail exists because
/// a dispatch is not the end of the work: the timestamp that prices it comes back up to two
/// frames later, and a settle ramp re-arms on the frame after that. Eight frames is ~2 s at the
/// overlay's own 4 Hz floor — long enough for the per-second rate counters to flush to zero, so
/// standing down cannot freeze a stale non-zero readout on screen.
pub(crate) const IDLE_DISPATCH_FRAMES: u64 = 8;

/// ⭐Whether a settled view's passes are as large as they will get: its budget has converged, or it
/// was learned past what a pass may carry (`pass_steps`: the dispatch ceiling, or an explicit
/// count's), so more climbing changes no pass. `learned` 0: nothing measured yet.
///
/// Without the second half such a view stayed soft for good (the maintainer's session, 2026-12-25:
/// one mirror, 4583x2060 px at 1,500 iterations). Its df32 ceiling held a pass to 1.449e10 steps
/// while the budget climbed to 6e10; every reading was then of a pass under 0.7 of the budget, which
/// `budget_step` discards, so the budget never read as converged and the view kept the climbing
/// allowance of 16 tiles: 2478x1113 px, and a finished grid sends no pass that could change it.
pub(crate) fn pass_size_final(converged: bool, learned: u64, pass_steps: u64) -> bool {
    converged || learned > pass_steps
}

/// How many passes of `pass_steps` a settled view of `frame_px` (priced) pixels at `iters` iterations
/// may take ([`FractadyneApp::settle_max_tiles`]): the fixed count while its passes may still grow, and
/// once their size is `settled` ([`pass_size_final`]) exactly what native resolution costs, nothing
/// beyond it, up to [`tile_limit`]. Supersampling is not in the estimate: it is capped later against
/// the same budget and its ramp runs after the grid completes, so counting it here would shrink the
/// resolution to buy it, the wrong trade for a view that is still a mosaic.
pub(crate) fn settle_tiles(settled: bool, learned: u64, frame_px: u64, iters: u32, pass_steps: u64) -> u64 {
    let c = crate::tunables::cost();
    if !settled {
        return c.tdr_max_tiles;
    }
    let need = frame_px.saturating_mul(iters.max(1) as u64).div_ceil(pass_steps.max(1));
    need.clamp(c.tdr_max_tiles, tile_limit(learned, pass_steps))
}

/// The most tiles one settle grid may hold: `TDR_TILES_CEIL` of passes that take the whole budget
/// (`learned`), and as many more as a pass is smaller than it, for the same measured time, up to
/// `TILES_CHEAP_MAX` times as many.
///
/// The count is a bound on TIME, and a pass the dispatch ceiling holds under the budget takes that
/// much less of it. Counted as full ones, the passes of a view like the maintainer's (2026-12-25: one
/// mirror, 1455x1102 px at 100,000 iterations, about 3 ms a pass) ran out at 512 of the 620 it needs.
/// A budget at an explicit count's ceiling says only "at least this cheap", so where its passes are
/// under half of it the grid may hold the most: by the ratio the same view at 4583x2060 px got 2,120
/// of its 3,649 and stopped at 76% of the width, its passes at 15 ms where the ratio allows 97.
/// ⚠The limit never makes a pass larger: what one pass may carry is `pass_steps`, whatever it
/// measured, since the next tile may lie in the set, where every pixel runs every iteration.
pub(crate) fn tile_limit(learned: u64, pass_steps: u64) -> u64 {
    let full = crate::tunables::cost().tdr_tiles_ceil;
    let for_the_time = u128::from(full) * u128::from(learned) / u128::from(pass_steps.max(1));
    let most = full.saturating_mul(crate::tunables::TILES_CHEAP_MAX);
    if learned >= crate::tunables::cost().explicit_steps_ceil && pass_steps <= learned / 2 {
        return most;
    }
    u64::try_from(for_the_time).unwrap_or(u64::MAX).clamp(full, most)
}

/// Is the app QUIESCENT — is there nothing left that could change the picture?
///
/// True only when neither view is refining (settle grid or chunk walk), no reference is
/// building, nothing is on a clock (`animating` — animation, scripted playback, the autopilot),
/// and neither view has dispatched an iterate pass for [`IDLE_DISPATCH_FRAMES`]. `rates_clear`
/// additionally says the overlay's per-second counters have already reached zero, so nothing is
/// left mid-decay.
///
/// ⭐**ONE predicate, two readers**, deliberately: the performance panel prints this state as
/// "idle", and it is the same test that stands the overlay's repaint heartbeat down — so the
/// word on screen and the GPU's actual state agree BY CONSTRUCTION rather than by two
/// hand-maintained conditions that drift (the `live_iter_budget` lesson). Before this, the panel
/// said "idle" while the heartbeat kept re-rendering the frame that said it: a fresh default
/// session ticked 3.7 fps and 2.8% CPU forever at the home view, and ~25% GPU duty at a deep
/// view whose color pass costs ~234 ms, redrawing a picture already on screen.
///
/// ⚠**Every mistake here must bias toward BEATING.** A false "busy" costs one cosmetic
/// heartbeat (today's behavior); a false "idle" would stop refreshing the readouts. It can
/// never stall the RENDERER: egui takes the earliest of all requested repaints, so withholding
/// this one cannot suppress another source's, and every real activity source — settle walks,
/// in-flight recomputes, palette/DE/light/orbit animation, tours, autopilot, toasts — already
/// requests its own repaint. `--no-perf` has always run with no heartbeat at all, which is the
/// standing proof that nothing depends on it.
pub(crate) fn render_quiescent(
    views: [ViewActivity; 2],
    animating: bool,
    rates_clear: bool,
) -> bool {
    !animating
        && rates_clear
        && views.iter().all(|v| {
            !v.tile_pending
                && !v.chunk_pending
                && !v.building
                && v.frames_since_dispatch > IDLE_DISPATCH_FRAMES
        })
}

#[cfg(test)]
#[path = "../../tests/unit/render/settle/render_quiescent_tests.rs"]
mod render_quiescent_tests;

#[cfg(test)]
#[path = "../../tests/unit/render/settle/controller_props.rs"]
mod controller_props;

#[cfg(test)]
#[path = "../../tests/unit/render/settle/reuse_tests.rs"]
mod reuse_tests;

impl FractadyneApp {

    /// Has the live view finished resolving — is there anything left for the renderer to do?
    ///
    /// "Resolved" is deliberately NOT "most pixels escaped": a minibrot interior is legitimately
    /// black, and demanding escapes there would wait forever. It is "there is a SETTLED
    /// measurement of this view at its current budget, and either almost nothing is still capped
    /// or the budget cannot be raised any further" — precisely the state in which waiting longer
    /// cannot change the picture. `None` means no settled reading exists yet (the view is moving,
    /// or its first settled frame hasn't landed), which is never "resolved".
    pub(crate) fn view_resolved(&self, view: usize) -> bool {
        let v = view.min(1);
        // (A view whose reference is terminally clamped once short-circuited to `true` here, from a
        // freeze-guard REFUSAL record. Guard v2 (v0.2.40-beta.49/50) installs long partial
        // references at a floor budget instead of refusing them, so nothing is ever refused and
        // that path is gone; a clamped-but-improving view now resolves through the normal settled
        // reading below. See git history / TODO.md for the refusal-loop saga.)
        match self.perf.capped_frac[v] {
            None => false,
            // The last picture's reading: the one waited for has none yet.
            Some(_) if self.waiting_for_shaders(v) => false,
            Some(frac) => {
                frac < 0.02
                    || self.perf.budget_maxed[v]
                    || self.perf.iter_plateau[v]
                    || self.perf.iter_exhausted[v]
            }
        }
    }

    /// Is view `view` completely idle — settled, nothing in flight, and no new counter reading to
    /// act on? A settled view that needs no re-iterate produces no counter at all, so "no reading"
    /// on its own is ambiguous: it means either *finished* or *hasn't started yet*. The caller
    /// disambiguates with time (see the settle grace period in `advance_playback_core`); this is
    /// only the "nothing is happening" half.
    pub(crate) fn view_idle(&self, view: usize) -> bool {
        let v = view.min(1);
        self.perf.capped_frac[v].is_none()
            && !self.view_building(v)
            && !self.perf.tile_pending[v]
    }
}

// ================================================================================================
// impl FractadyneApp - the tiled settle
// ================================================================================================

impl FractadyneApp {

    /// Advance a view's tiled settle by one tile and return its rect (base px). Grid geometry is
    /// frozen at grid start; the cursor walks the tiles CENTER-OUT, so the part of the image the
    /// user is looking at sharpens first. Returns a zero-area "hold" rect when another view already
    /// spent this frame's tile (two budget-sized dispatches in one submission could pair up past the
    /// watchdog), and repeats the final rect once the grid is complete (the GPU dedupes it, so a
    /// finished view costs nothing per frame).
    /// How many budget-sized dispatches this view's settle may spend, taken from what the FRAME
    /// needs rather than from how large its budget happens to be.
    ///
    /// The fixed 16 was the binder on settled resolution, and it is why an explicit iteration count
    /// could not be honored. At the 8.8e94× three-spar the field HUD reads `iterate 1.3 ms (GPU)`
    /// against `budget 3.00e11` — the budget is pinned at `TDR_STEPS_CEIL`, so a "budget-sized"
    /// tile actually costs 1.3 ms, not the ~900 ms the count of 16 was chosen against. Sixteen of
    /// those is ~21 ms of GPU work, and the frame STILL renders shrunk because 16 × 3e11 cannot
    /// cover it. None of that is a cost the hardware refused to pay; it is an allowance nobody
    /// measured.
    ///
    /// ⚠**The allowance IS the settled resolution ceiling**: the shrink below fits
    /// `frame_px · iter ≤ tdr_steps × max_tiles`, so a view can never render more than
    /// `max_tiles × budget` pixels' worth however long it sits there. That is why the replaced
    /// form — `TDR_TILES_CEIL` once `budget_base(fe_budget) >= EXPLICIT_DISPATCH_CAP`, else
    /// `TDR_MAX_TILES` — was wrong in a way no amount of waiting could recover from. A CONVERGED
    /// budget is by construction "whatever measured `TDR_EXPLICIT_BUDGET_MS`", so thresholding on
    /// its magnitude is a per-step RATE test in disguise: a view slower than ~2e10 nominal steps
    /// per 400 ms (≈50 Gsteps/s) earned sixteen dispatches and stayed a mosaic, while a view one
    /// percent faster got 512 and went native in the same frame. Measured 2026-08-15 on the
    /// reporter's own view and gesture (`validation/pixellation-repro.ps1`, 3 runs):
    ///
    /// ```text
    /// 14.869s  bud=1.538e10  maxt=16   res=81x46      ← 4% of a 1920x1102 panel
    /// 14.923s  bud=2.307e10  maxt=512  res=100x57     ← the budget crossed 2e10
    /// 14.942s  bud=2.307e10  maxt=512  res=1920x1102  ← native, one frame later
    /// 22.163s  install v0: len=256001 partial → 3554457 complete   (clamp lifted ⇒ budget ÷8)
    /// 22.316s  bud=6.487e9   maxt=16   res=53x30      ← native to 3% linear, for 2.2 s
    /// ```
    ///
    /// The reported "pixelated until I nudge the window" is that same step function seen from the
    /// losing side: a nudge moves the view a fraction of a percent onto a reference on the other
    /// side of the threshold. Nothing about the picture, the reference, or the hardware changes.
    ///
    /// ⚠**This raises the NUMBER of safe dispatches, never the size of one** — the tiles are still
    /// individually sized by `tdr_steps`, so per-dispatch watchdog exposure is unchanged. That
    /// distinction is the whole reason the fix goes here and NOT into `TDR_STEPS_CEIL`: cost is
    /// data-dependent, not hardware-dependent (the same nominal count measured 114 ms at one
    /// location and 1147 ms at another on the SAME GPU), so a budget allowed to outgrow the ceiling
    /// on a BLA-effective view would submit a multi-second dispatch the instant the view panned
    /// into an interior where BLA cannot skip. A tile COUNT carries no such hazard: a costly tile
    /// measures slow, and the next grid is smaller.
    pub(crate) fn settle_max_tiles(&self, vidx: usize, frame_px: u64, gpu_iter: u32, tdr_steps: u64) -> u64 {
        // While the budget is still CLIMBING, keep the allowance at the old fixed count. Not for
        // safety — each tile is budget-sized either way — but for feedback: a short grid completes
        // quickly, and completing is what lets the geometry pin step aside and re-form sharper at
        // the larger budget. Handing a still-climbing budget what the frame needs would be far
        // worse than merely wasteful at a high explicit count: at the 4.0e8 bootstrap and 4,000,000
        // iterations the need is ~21,000 tiles, so it would clamp to 512 tiles of TEN pixels a
        // side — each one latency-bound at a few hundred ms regardless of how few pixels it
        // covers — and the geometry pin would hold that 296×170 grid for every one of those frames
        // before it could re-form. Sixteen tiles gets the same information in sixteen frames.
        // (`fe_budget == 0` — never measured — is the same case: the first reading moves it off
        // zero, and the wall-clock fallback guarantees readings even without TIMESTAMP_QUERY.)
        let learned = self.perf.fe_budget[vidx];
        let settled = pass_size_final(self.perf.fe_budget_ok[vidx], learned, tdr_steps);
        settle_tiles(settled, learned, frame_px, gpu_iter, tdr_steps)
    }

    pub(crate) fn next_settle_tile(
        &mut self,
        vidx: usize,
        resolution: Resolution,
        ss: u32,
        gpu_iter: u32,
        tdr_steps: u64,
    ) -> ([u32; 4], bool) {
        // ⭐A grid about to FREEZE its geometry waits while the learned budget is unconfident (B4;
        // `GRID_CONFIDENCE_WAIT_FRAMES`). The side is sized from `tdr_steps` here, which is the
        // admission, and an unconfident admission is the opening guess; a view is often unconfident
        // for the first frames of a settle, and a grid sized then keeps tiles of the guess for its
        // whole life (5.4e7 steps against 1.45e10 on the RTX 3080 trap). The coarse arm frame's own
        // reading usually lands a few frames later; past the wait the grid starts at the admission.
        let freezes = !matches!(
            self.perf.tile_state[vidx].as_ref().and_then(|g| g.geo),
            Some(g) if g.0 == resolution && g.1 == ss
        );
        if freezes && !self.perf.admission[vidx].2 && crate::tunables::cost().admission == 1 {
            let since = *self.perf.grid_wait_from[vidx].get_or_insert(self.perf.frame_idx);
            if self.perf.frame_idx.saturating_sub(since) < crate::tunables::GRID_CONFIDENCE_WAIT_FRAMES {
                self.perf.tile_pending[vidx] = true;
                return ([0, 0, 0, 0], false);
            }
        } else {
            self.perf.grid_wait_from[vidx] = None;
        }
        // Read before `state` borrows the grid (the hold below uses them).
        let outstanding = self.perf.view_outstanding(vidx);
        let last_done = self.perf.view_last_done(vidx);
        let reg_age = crate::app_micros().saturating_sub(self.perf.view_reg_at[vidx]);
        let live_w = self.perf.content[vidx].live_w;
        let Some(state) = self.perf.tile_state[vidx].as_mut() else {
            return ([0, 0, 0, 0], false); // unreachable: `tiling` guarantees an armed state
        };
        // Freeze geometry on the first tile: the side is what one dispatch budget affords at this
        // ss/iteration count, so every tile lands near TDR_BUDGET_MS. A mid-grid budget update
        // reshapes nothing; it applies to the NEXT grid (or the next ss stage).
        let (res, geo_ss, side) = match state.geo {
            Some(g) if g.0 == resolution && g.1 == ss => g,
            _ => {
                let per_px = (gpu_iter.max(1) as u64).saturating_mul((ss as u64) * (ss as u64));
                let side = ((tdr_steps / per_px.max(1)) as f64).sqrt() as u32;
                let side = side.clamp(16, resolution[0].max(resolution[1]).max(16));
                state.geo = Some((resolution, ss, side));
                state.seed_w = live_w;
                self.perf.grid_seq += 1;
                (state.id, state.sent) = (self.perf.grid_seq, 0);
                state.next = 0;
                state.row = 0;
                bl::emit(vidx, bl::Kind::GridStart, bl::pack_res(resolution[0], resolution[1]), side, 0.0);
                (resolution, ss, side)
            }
        };
        let _ = geo_ss;
        let cols = res[0].div_ceil(side).max(1);
        let rows = res[1].div_ceil(side).max(1);
        let n = cols * rows;
        // Center-out visit order: tile indices by their center's distance from the grid center, ties
        // by index. Only the next one is wanted, so it is selected: this runs every frame, and a grid
        // may hold thousands of tiles (`tile_limit`).
        let mut order: Vec<u32> = (0..n).collect();
        let (cx, cy) = ((cols as f64 - 1.0) / 2.0, (rows as f64 - 1.0) / 2.0);
        let dist = |i: u32| {
            let (x, y) = ((i % cols) as f64 - cx, (i / cols) as f64 - cy);
            x * x + y * y
        };
        let done = state.next >= n;
        let nth = state.next.min(n - 1) as usize;
        let idx = *order.select_nth_unstable_by(nth, |&a, &b| dist(a).total_cmp(&dist(b)).then(a.cmp(&b))).1;
        let rect = |i: u32| {
            let x = (i % cols) * side;
            let y = (i / cols) * side;
            [x, y, side.min(res[0] - x), side.min(res[1] - y)]
        };
        if done {
            self.perf.tile_pending[vidx] = false;
            // Repeat the final rect: (key, tile) unchanged → GPU skips. `false` because no pass
            // runs — pricing this as a dispatch feeds the cost controller a frame interval with
            // no work behind it, and the corner rect it repeats is far under budget size, so
            // every such "reading" is discarded and the budget never moves off the bootstrap.
            // The rect LAST SENT, which after strips is the final strip, not the whole tile.
            let last = if state.last[2] > 0 && state.last[3] > 0 { state.last } else { rect(idx) };
            return (last, false);
        }
        // The piece of this tile that fits the admission (B4): the whole tile unless the admission
        // has dropped below the grid's frozen tile size since the grid started.
        let piece = if crate::tunables::cost().admission == 1 {
            let per_row = (rect(idx)[2] as u64)
                .saturating_mul((ss as u64) * (ss as u64))
                .saturating_mul(gpu_iter.max(1) as u64);
            settle_strip(rect(idx), state.row, per_row, tdr_steps)
        } else {
            rect(idx)
        };
        // Hold while the OTHER view is busy: its tile (turn token), its own budget-sized
        // re-iterate (two ~TDR_BUDGET_MS dispatches in one egui submission pair up toward the
        // watchdog), or the user interacting in it (a ~1 s tile per frame would pin the
        // interactive panel at ~1 fps for the grid's whole duration). Draw order means the
        // guard sees the other view's markers one frame late in one direction — a residual,
        // rare single overlap, still inside the watchdog with TDR_BUDGET_MS' ~2.2x margin.
        // …and behind THIS view's own work still in the GPU queue (`settle_tile_waits`). Tiles used
        // to go out one per frame, and on the RX 6800 XT four of them queued behind one another. The
        // present gate keeps serving the snapshot meanwhile, and `tile_pending` keeps the repaints
        // coming that notice the completion.
        if settle_tile_waits(outstanding, last_done, tile_steps(piece, ss, gpu_iter), reg_age) {
            self.perf.tile_pending[vidx] = true;
            return ([0, 0, 0, 0], false);
        }
        let overdue = outstanding > 0
            && reg_age > crate::tunables::SETTLE_COMPLETION_TIMEOUT_US
            && crate::tunables::cost().settle_serialize == 1;
        if overdue && self.perf.view_overdue_logged[vidx] != self.perf.view_reg_seq[vidx] {
            self.perf.view_overdue_logged[vidx] = self.perf.view_reg_seq[vidx];
            crate::diag::log_line(
                "render",
                &format!(
                    "settle tile: view {vidx}'s queued work has no completion after {} ms — tile released anyway",
                    crate::tunables::SETTLE_COMPLETION_TIMEOUT_US / 1000
                ),
            );
        }
        let other = 1 - vidx;
        let f = self.perf.frame_idx;
        if self.perf.tile_turn == f
            || f.saturating_sub(self.perf.fe_iter_frame[other]) <= 1
            || f.saturating_sub(self.perf.interact_frame[other]) <= 1
        {
            self.perf.tile_pending[vidx] = true;
            return ([0, 0, 0, 0], false);
        }
        self.perf.tile_turn = self.perf.frame_idx;
        let full = rect(idx);
        // For the live-render panel: the tile's rows sent once this piece is, of its rows, and this
        // piece's rows (a strip of a tile too dear for the admission is part of it).
        let sent = (piece[1] - full[1]) + piece[3];
        bl::emit(vidx, bl::Kind::TileSent, idx, (sent.min(0xffff) << 16) | full[3].min(0xffff), piece[3] as f32);
        state.row = (piece[1] - full[1]) + piece[3];
        if state.row >= full[3] {
            state.next += 1;
            state.row = 0;
            if state.next == n {
                bl::emit(vidx, bl::Kind::GridDone, 0, 0, 0.0);
                // What the trap phase animation steps on (`trap_phase_step`): a picture finished at
                // the panel's resolution, for this key.
                self.perf.grid_done[vidx] = Some(state.key);
            }
        }
        state.last = piece;
        let last = state.next == n;
        self.perf.tile_pending[vidx] = !last;
        // The piece's place in the reading that decides the view's colors (`grid_colors`). Not of a
        // supersampling sample: the colors are the picture's, and every sample goes into the average in
        // the colors of the first.
        if self.perf.accum_cmd[vidx].jitter == [0.0, 0.0] {
            let (grid, at, key) = (state.id, state.sent, state.key);
            state.sent += 1;
            self.perf.grid_piece[vidx] = Some(fractadyne_gpu::GridTally { grid, piece: at, last });
            if last {
                let picture = GridPicture { key: self.grid_picture_key(vidx, &key), px: res.px(), full: res.get() == key.3 };
                self.perf.grid_due[vidx] = Some(GridDue { grid, picture, since: self.perf.frame_idx });
            }
        }
        (piece, true)
    }
}
