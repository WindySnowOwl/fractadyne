//! Progressive on-settle supersampling (accumulation): its helpers, the drive loop and its signatures.

use super::*;

/// Anti-alias supersampling for progressive-settle stage `frame`, ramping 1→2→4→… up to `target`.
/// A settled view refines from an instant coarse frame to full AA over a few frames, rather than
/// blocking on one expensive full-AA frame. `frame` is capped so the shift can't overflow.
pub(crate) fn aa_ramp(frame: u32, target: u32) -> u32 {
    (1u32 << frame.min(5)).min(target.max(1))
}

/// Progressive on-settle supersampling (deep-zoom despeckle) tunables.
/// Only accumulate deeper than `ACCUM_MIN_LOG2` (≈1e10×), where the escape field is undersampled
/// and speckles.
pub(crate) const ACCUM_MIN_LOG2: f64 = 33.0;

/// The accumulation's `begin` / `abandoned` log lines print at most once per this many ms per
/// view (`diag::LineLimiter`). Every begin is still counted, in the frame record's `accum_begins`.
pub(crate) const ACCUM_LINE_GAP_MS: u64 = 5000;

/// How many settled frames in a row supersampling waits for an undecided iteration limit or color
/// range (`accum_inputs_pending`) before it begins anyway, with a warning. The reading both decide
/// on lands a few frames after a walk finishes (the tail is re-sent until it does), so reaching
/// this means the reading is not coming, and waiting longer would leave the view unaveraged.
pub(crate) const ACCUM_DECIDE_WAIT_FRAMES: u32 = 120;

/// The longest a run holds its next sample back for thumbnails that are out of date, in ms
/// (`accum_waits_for_thumbnails`). All 190 of the palette browser's take an RTX 3070 about 0.1 s.
pub(crate) const ACCUM_THUMBS_WAIT_MS: u64 = 1000;

/// What a run that is due still waits for (`accum_inputs_pending`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum AccumWait {
    /// The adaptive iteration limit has no verdict at the budget it is planning: it has not read a
    /// complete frame there, or the reading it read moved it.
    IterationLimit,
    /// No complete reading at this view and limit has reached the color range's decision yet.
    ColourRange,
}

/// May supersampling begin on a settled view whose ordinary settle has finished? `None` = yes;
/// otherwise what it still waits for. Pure, so the test pins it.
///
/// ⭐⭐**Every sample enters the average under the coloring and limit of sample 0, and a run whose
/// inputs move restarts.** Begun while the adaptive limit was still climbing, a run restarted at
/// every raise (each re-decides the color range at the new ask), and begun before the range had
/// its complete reading, every jittered sample's partial reading nudged the range and restarted it
/// again. Measured on a user's 2.3e11× view (2026-10-07): the limit climbed ×1.6 → ×68.7 and fell
/// back to ×16.8 over ~90 s, the range locked 14 s after that, and the view showed unaveraged single
/// samples throughout, restarting dozens of times.
///
/// Only a CHUNKED settle waits (`walked`): its finished walk re-sends its tail until the reading
/// lands. A one-pass settle has no cheap re-send and begins as before. An explicit iteration count
/// (`auto_iter` off) or a latched interior plateau has no climb to wait for.
pub(crate) fn accum_inputs_pending(
    walked: bool,
    auto_iter: bool,
    plateau: bool,
    verdict: Option<u32>,
    planned: u32,
    read_sig: u64,
    submit_sig: u64,
) -> Option<AccumWait> {
    if !walked {
        return None;
    }
    if auto_iter && !plateau && verdict != Some(planned) {
        return Some(AccumWait::IterationLimit);
    }
    if read_sig != submit_sig {
        return Some(AccumWait::ColourRange);
    }
    None
}

/// ` — N more held back …` for a rate-limited line that follows held-back repeats; empty otherwise.
pub(crate) fn held_note(held: u32) -> String {
    if held == 0 {
        String::new()
    } else {
        format!(" — and {held} more since the last line like this (rate-limited; the run keeps restarting)")
    }
}

/// How many sub-pixel samples to fold once the view settles. Each is a full deep re-render, so this
/// trades convergence quality against how long the view keeps the GPU busy while idle — a real
/// consideration on hardware prone to sustained-load device loss. Default 24 (a good de-speckle in
/// ~10–15 s at a typical deep view, but ~2 minutes at 4–6 s a sample: the time cap, `accum_time_capped`,
/// ends such a run sooner); `FRACTADYNE_ACCUM_TARGET` overrides (clamped 2..=256), or `FRACTADYNE_NO_ACCUM`
/// disables accumulation entirely.
pub(crate) fn accum_target() -> u32 {
    crate::tunables::env_parse::<u32>("FRACTADYNE_ACCUM_TARGET", 24).clamp(2, 256)
}

/// Does the time cap end a supersampling run that has folded `count` samples in `elapsed_ms`?
/// (`ACCUM_TIME_CAP_MS`; `cap_ms` 0 = never.) Only once it holds `ACCUM_MIN_SAMPLES`, so a costly view
/// still gets some de-speckle. Asked where the next sample would be handed out, so the run ends on
/// a folded sample, never with one half-walked.
pub(crate) fn accum_time_capped(count: u32, elapsed_ms: u64, cap_ms: u64) -> bool {
    cap_ms > 0 && elapsed_ms >= cap_ms && count >= tunables::ACCUM_MIN_SAMPLES
}

/// Van der Corput radical inverse of `i` in `base` (a low-discrepancy value in `[0, 1)`).
fn radical_inverse(mut i: u32, base: u32) -> f32 {
    let mut f = 1.0f32;
    let mut r = 0.0f32;
    while i > 0 {
        f /= base as f32;
        r += f * (i % base) as f32;
        i /= base;
    }
    r
}

/// Whether the frame `build_params` just built may be folded into the running average — the rule
/// `accum_confirm` applies, pure so the test pins it: only a REAL frame (no reprojection, no held or
/// pinned display), with no settle grid, chunk progression or reference build in flight, at the
/// supersampling factor sample 0 was taken at. `reproject != 0` on sample 0 is the 2026-09-15
/// ghost: the held reprojection of the previous view, folded as if it were this one.
pub(crate) fn accum_fold_clean(
    reproject: u32,
    display_hold: bool,
    hold_copy: bool,
    tile_pending: bool,
    chunk_pending: bool,
    building: bool,
    count: u32,
    ss: u32,
    ss0: u32,
) -> bool {
    reproject == 0
        && !display_hold
        && !hold_copy
        && !tile_pending
        && !chunk_pending
        && !building
        && (count == 0 || ss == ss0)
}

/// The supersampling factor a view's frame is built at while a supersampling run holds samples:
/// sample 0's (`run_ss`), because `accum_fold_clean` folds only at the run's ss. Without this, a
/// learned budget that grew during a run raised `ss` under it and every later fold was withheld for
/// good: `--shot` of a 1e12× view (2026-11-14) folded sample 0 at ss=1, the budget went 1.49e9 →
/// 2.24e9 after the second sample, every frame after was built at ss=2, and 1,497 folds were
/// withheld in 28 s while the view repainted without end. The jittered samples already supersample,
/// so the ramp's next stage would add cost, not quality. Only the watchdog's bound (`max_ss_tdr`)
/// outranks the run: past it the budget's `ss` stands and `accum_confirm` restarts the run.
pub(crate) fn accum_run_ss(ss: u32, run_ss: Option<u32>, max_ss_tdr: u32) -> u32 {
    match run_ss {
        Some(s0) if s0 >= 1 && s0 <= max_ss_tdr.max(1) => s0,
        _ => ss,
    }
}

#[cfg(test)]
#[path = "../tests/unit/accum/accum_fold_tests.rs"]
mod accum_fold_tests;

/// Sub-pixel jitter for accumulation sample `i` — a 2D Halton (base 2, 3) sequence mapped to
/// `[-0.5, 0.5]`. Sample 0 is the pixel center `(0, 0)`, so the first accumulated frame equals
/// today's settled frame exactly (a seamless hand-off from the ordinary settle into accumulation).
pub(crate) fn accum_jitter_seq(i: u32) -> [f32; 2] {
    if i == 0 {
        return [0.0, 0.0];
    }
    [radical_inverse(i, 2) - 0.5, radical_inverse(i, 3) - 0.5]
}

impl FractadyneApp {

    /// Whether view `v` currently holds a tiled settle grid — the precondition a check about
    /// stale tiles has to assert rather than assume.
    pub(crate) fn tile_state_present(&self, v: usize) -> bool {
        self.perf.tile_state.get(v).is_some_and(|g| g.is_some())
    }

    /// Whether progressive on-settle supersampling may run at all: off under every harness / task
    /// (so `--livetest`, `--uitest`, tours, autopilot, headless renders and the corpus stay
    /// deterministic and unperturbed — the same "off for tasks" stance as the orbit cache), and
    /// off when `FRACTADYNE_NO_ACCUM` is set.
    pub(crate) fn accumulation_allowed(&self) -> bool {
        std::env::var_os("FRACTADYNE_NO_ACCUM").is_none()
            // Off under EVERY task invocation, by the process's own flags rather than by listing
            // harnesses: `--motiontest` / `--autodive` are single-view GUI dives, and once the
            // single view drove accumulation (2026-09-15) their settled depths would have
            // accumulated and moved their baselines. `--shot` is the one exception — it exists to
            // capture the converged, de-speckled result and its gate waits for convergence.
            && (!launched_as_task() || self.harness.shot.is_some() || self.zoomtest_settling() || self.harness.uitest_accum)
            && self.playback.is_none()
            && !self.autopilot.active
            && (!self.uitest_active() || self.harness.uitest_accum)
            && !self.render_cli.run
            && self.render_cli.tour.is_none()
            && !self.selftest.run
            && !self.profile.run
    }

    /// Progressive on-settle supersampling state machine (deep-zoom despeckle). Called once per view
    /// per frame with this view's motion / `busy` state (`busy` = a settle grid, chunk progression or
    /// reference build is still in flight, so the current sample is not yet a complete frame). It
    /// advances `accum_*` and stores `accum_cmd[view]`, which `build_params` hands the GPU. The fold
    /// and the re-arm are split across two frames so the fold reads the completed frame before a
    /// re-arm re-iterates over it.
    pub(crate) fn drive_accumulation(
        &mut self,
        ctx: &egui::Context,
        view: usize,
        interacting: bool,
        busy: bool,
        log2mag: f64,
    ) {
        // The average is a COLOR image: a run started under one coloring must not present or
        // extend under another (field report 2026-09-15: toggling Distance glow in dual view
        // changed the shallow Julia pane only — the deep Mandelbrot pane sat in the converged
        // state presenting its stale average, never repainting). Any change restarts the run;
        // an ANIMATED coloring (glow phase, palette cycling) changes every frame and so simply
        // keeps accumulation off, which is right — a moving image has no fixed mean.
        self.pump_worker();
        // ...nor is a grid whose reading has yet to decide the view's colors (`render::grid_colors`):
        // begun before it lands, the average starts over in the new ones.
        let busy = busy || self.grid_reading_due(view);
        let sig = self.accum_color_sig(view);
        let stale = self.perf.accum_active[view] && sig != self.perf.accum_sig[view];
        let qualifies =
            self.accumulation_allowed() && !interacting && !self.tour_playing() && !self.trap_phase_animating() && log2mag >= ACCUM_MIN_LOG2;
        let allowed = qualifies && !stale;
        // Due whenever the view qualifies and no run is under way, INCLUDING the frame that restarts
        // a stale run: that frame passes through the `!allowed` arm below with no run active, and a
        // `--shot` gate that read "not due" there captured one unaveraged sample (2026-10-07: three
        // restarts in 75 ms as live normalization settled the map, and the shot taken at the third).
        self.perf.accum_due[view] = qualifies && (stale || !self.perf.accum_active[view]);
        if !allowed {
            self.perf.accum_gate_wait[view] = 0;
            self.perf.accum_gate_since[view] = None;
            if self.perf.accum_active[view] {
                if stale && crate::diag::trace_on("accum") {
                    // What the color signature is made of, at the restart: which part moved.
                    let p = &self.perf;
                    crate::diag::trace(
                        "accum",
                        format!(
                            "view {view}: restart f={} — trap pal {:?} shown {:?}; norm pal {:?} shown {:?} drawn {:?}; \
                             fade {} phase debt {} norm_sig {:x} locked {}",
                            p.frame_idx,
                            p.trap_pal[view],
                            p.trap_shown[view],
                            p.norm_pal[view],
                            p.norm_shown[view],
                            p.norm_drawn[view].map(|d| d.win),
                            p.palette_fade[view].weight(),
                            p.palette_phase[view].debt(),
                            p.norm_sig[view],
                            p.norm_locked[view],
                        ),
                    );
                }
                self.accum_worker_reset(view);
                self.perf.accum_end_why[view] = Some(if stale {
                    if self.accum_norm_sig(view) != self.perf.accum_norm_sig[view] {
                        // The window that colors this frame: the trap's own under the orbit trap.
                        let win = if render::fits_own_values(self.shown_method()) {
                            self.perf.trap_shown[view].or(self.perf.trap_pal[view])
                        } else {
                            self.perf.norm_shown[view].or(self.perf.norm_pal[view])
                        };
                        let inside = self.inside_windows(view)[1].or(self.inside_windows(view)[0]);
                        format!(
                            "the normalization range moved (now {}{})",
                            win.map_or("unset".to_string(), |(lo, hi)| format!("{lo:.2}..{hi:.2}")),
                            inside.map_or(String::new(), |(lo, hi)| format!(", inside {lo:.2}..{hi:.2}"))
                        )
                    } else {
                        "the coloring changed (palette, its animation, effects or settings)".to_string()
                    }
                } else if interacting {
                    "the view moved".to_string()
                } else if self.tour_playing() {
                    "a tour played".to_string()
                } else if self.trap_phase_animating() {
                    "the trap's phase is turning".to_string()
                } else if log2mag < ACCUM_MIN_LOG2 {
                    "the view is too shallow".to_string()
                } else {
                    "supersampling was turned off".to_string()
                });
            }
            self.perf.accum_active[view] = false;
            self.perf.accum_committed[view] = false;
            self.perf.accum_cmd[view] = AccumCmd::default();
            self.perf.accum_sig[view] = sig;
            if stale {
                self.schedule_repaint(ctx); // show the freshly colored classic frame, then restart
            }
            return;
        }
        // `accum_count` = samples FOLDED so far; `accum_committed` = the current sample has been
        // folded and the next frame should advance (re-arm the grid at the next jitter). The fold
        // and the re-arm are on separate frames so the fold reads the completed `tex_view` before a
        // re-arm re-iterates over it.
        let mut cmd = AccumCmd { present: true, ..Default::default() };
        // ⭐⭐**PROVENANCE IS A PER-FRAME QUESTION, NOT AN OPENING ONE.** Checking it only before
        // sample 0 left the ghost's last door open: once a run is under way `cmd.present` is true
        // every frame, so the GPU keeps blitting the running AVERAGE. If the view then changes
        // without `interacting` being set for a single frame that reaches here, the average of the
        // OLD view stays on screen under the NEW view's coordinates, and nothing complains —
        // `accum_confirm`'s viewport tripwire only speaks when a fold is ATTEMPTED, and a fold is
        // withheld while a grid or a reprojection is in flight, which is exactly when this happens.
        // Field report 2026-09-17, second round: the opening gate fired 11 times and the tripwire
        // stayed silent, and the ghosts kept coming. So ask every frame, and when the answer is no,
        // abandon the run rather than keep presenting it.
        let asked = self.perf.content_stamp_asked[view];
        let told = self.perf.content_stamp[view].load(std::sync::atomic::Ordering::Relaxed);
        let content_clean = told != u64::MAX && told == asked;
        if self.perf.accum_active[view] && !content_clean {
            if let Some(held) = self.perf.accum_abandon_line[view].admit(diag::elapsed_ms(), ACCUM_LINE_GAP_MS) {
                crate::diag::log_line(
                    "accum",
                    &format!(
                        "view {view}: abandoned at sample {} — the texture stopped being this view \
                         (reported {told:#x}, asked {asked:#x}){}",
                        self.perf.accum_count[view],
                        held_note(held)
                    ),
                );
            }
            self.accum_worker_reset(view);
            self.perf.accum_end_why[view] = Some("the texture stopped being this view".to_string());
            self.perf.accum_active[view] = false;
            self.perf.accum_due[view] = true; // a fresh run starts once the texture is this view's
            self.perf.accum_committed[view] = false;
            self.perf.accum_cmd[view] = AccumCmd::default(); // present the live frame, not the average
            self.schedule_repaint(ctx);
            return;
        }
        if !self.perf.accum_active[view] {
            // Not yet accumulating. Wait for the ordinary settle to finish — its grids drained AND
            // the AA ramp at its target (between ramp stages both pending flags read false for a
            // frame while the next, sharper stage has not yet dispatched; see the same trap in
            // `--uitest`'s capture gate) — so sample 0 is the complete, unjittered, full-AA frame.
            // Present the classic frame until then.
            let ramp_done =
                aa_ramp(self.pointer.settle_frame[view], self.render_cfg.aa) >= self.render_cfg.aa.max(1);
            // ⭐⭐**AND THE PIXELS MUST BE THIS VIEW'S.** Everything above rules on the FRAME and
            // the tripwire in `accum_confirm` rules on the VIEWPORT; neither can see that the
            // texture the frame drew into still holds an earlier location underneath, which is
            // what a resize carried across a view change used to leave there. The GPU stamps the
            // texture with the view its pixels were drawn at and reports it back here; anything
            // but a clean match waits rather than making it sample 0, because sample 0 enters the
            // average at FULL weight and is then carried through every later sample.
            if busy || !ramp_done || !content_clean {
                if busy {
                    self.perf.accum_gate_wait[view] = 0; // the waiver counts IDLE frames only
                }
                self.perf.accum_cmd[view] = AccumCmd::default();
                if !busy && ramp_done && !content_clean && !self.perf.content_wait_logged[view] {
                    // Always on, like the fold tripwire, but once per episode: if a ghost is still
                    // reaching the screen this is the line that says whether this path caught it.
                    self.perf.content_wait_logged[view] = true;
                    crate::diag::log_line(
                        "accum",
                        &format!(
                            "view {view}: waiting — texture is not wholly this view \
                             (reported {told:#x}, asked {asked:#x})"
                        ),
                    );
                }
                self.schedule_repaint(ctx);
                return;
            }
            // ⭐⭐**AND THE ITERATION LIMIT AND THE COLOR RANGE MUST BE DECIDED** — see
            // `accum_inputs_pending`. Both decide on the finished walk's complete reading, a few
            // frames after the walk ends; until then the classic frame stays on screen.
            if let Some(what) = accum_inputs_pending(
                self.perf.chunk_governed[view],
                self.render_cfg.auto_iter,
                self.perf.iter_plateau[view],
                self.perf.iter_verdict[view],
                self.perf.iter_planned[view],
                self.perf.walk_read_sig[view],
                self.perf.norm_sig_submit[view],
            ) {
                self.perf.accum_gate_since[view].get_or_insert(diag::elapsed_ms());
                if self.perf.accum_gate_wait[view] < ACCUM_DECIDE_WAIT_FRAMES {
                    self.perf.accum_gate_wait[view] += 1;
                    self.perf.accum_cmd[view] = AccumCmd::default();
                    self.schedule_repaint(ctx);
                    return;
                }
                crate::diag::log_line(
                    "accum",
                    &format!(
                        "⚠view {view}: beginning with {what:?} undecided — no complete reading in \
                         {ACCUM_DECIDE_WAIT_FRAMES} settled frames (verdict {:?}, planned {}, read {:#x}, \
                         submitted {:#x})",
                        self.perf.iter_verdict[view],
                        self.perf.iter_planned[view],
                        self.perf.walk_read_sig[view],
                        self.perf.norm_sig_submit[view],
                    ),
                );
            }
            self.perf.accum_gate_wait[view] = 0;
            let waited = self.perf.accum_gate_since[view].take().map_or(String::new(), |t0| {
                format!(
                    ", limit {} after {:.1} s",
                    self.perf.iter_planned[view],
                    diag::elapsed_ms().saturating_sub(t0) as f64 / 1000.0
                )
            });
            self.accum_worker_reset(view);
            self.perf.accum_next[view] = 1; // sample 0 (unjittered) is this device's
            self.perf.accum_active[view] = true;
            self.perf.accum_due[view] = false;
            self.perf.content_wait_logged[view] = false; // arm the next episode's single line
            self.perf.accum_count[view] = 0;
            self.perf.accum_goal[view] = accum_target();
            self.perf.accum_begin_ms[view] = diag::elapsed_ms();
            self.perf.accum_thumbs_since[view] = None;
            self.perf.accum_folds_checked[view] = false;
            self.perf.accum_committed[view] = false;
            self.perf.accum_jitter[view] = [0.0, 0.0];
            self.perf.accum_sample[view] = 0;
            self.perf.accum_sig[view] = sig;
            self.perf.accum_norm_sig[view] = self.accum_norm_sig(view);
            // Every begin counts in the record; the LINE is rate-limited (it was ~65% of a crashing
            // session's log). A run that keeps restarting shows as a count on the next line, and the
            // line says why the run before it ended.
            self.perf.rec[view].accum_begins = self.perf.rec[view].accum_begins.saturating_add(1);
            let after = self.perf.accum_end_why[view].take();
            if let Some(held) = self.perf.accum_begin_line[view].admit(diag::elapsed_ms(), ACCUM_LINE_GAP_MS) {
                crate::diag::log_line(
                    "accum",
                    &format!(
                        "view {view}: begin (2^{log2mag:.1}, target {}{waited}){}{}",
                        accum_target(),
                        after.map_or(String::new(), |w| format!(" after the last run ended: {w}")),
                        held_note(held)
                    ),
                );
            }
        }
        let count = self.perf.accum_count[view];
        cmd.jitter = self.perf.accum_jitter[view];
        cmd.sample = self.perf.accum_sample[view];
        if count >= self.perf.accum_goal(view) {
            // Converged: keep presenting the average, request no repaint → the view quiesces. The
            // last fold ran in the previous frame's prepare, so the GPU's count is final here.
            if !self.perf.accum_folds_checked[view] {
                self.perf.accum_folds_checked[view] = true;
                let gpu = self.perf.accum_gpu_folds[view].load(std::sync::atomic::Ordering::Relaxed);
                if gpu != count {
                    crate::diag::log_line(
                        "accum",
                        &format!("⚠view {view}: converged at {count} samples, but the average holds {gpu}"),
                    );
                } else if self.gpu_worker.is_some() && crate::diag::trace_on("accum") {
                    crate::diag::trace("accum", format!("view {view}: the average holds all {gpu} samples"));
                }
            }
        } else if busy {
            self.schedule_repaint(ctx); // this sample is still rendering
        } else if !self.perf.accum_committed[view] {
            // The current sample's (jittered) frame looks complete → PROPOSE folding it, WITHOUT
            // re-arming this frame (so `tex_view` is not overwritten before the fold reads it).
            // ⚠Provisional: `busy` is read from the PREVIOUS frame's flags, and `build_params`
            // may yet start a tile grid / chunk progression, decide to reproject a held frame, or
            // gate the display behind a pin — none of which is a foldable sample. `accum_confirm`
            // rules on the frame actually built, and only IT advances the count. Folding on the
            // pre-build flags alone is what put a faint SHIFTED copy of the previous view into
            // every later average (field report 2026-09-15, dual view at 3.7e144×): sample 0 was
            // the held reprojection of the pre-pan frame with the new view's first tiles over it.
            cmd.commit = true;
            cmd.reset = count == 0;
        } else if self.accum_waits_for_thumbnails(view) {
            self.schedule_repaint(ctx);
        } else if let Some(index) = self.accum_take_index(view) {
            // Folded — advance to the next sample: re-arm the settle grid at the next jitter.
            // (One GPU: `index == count`, the sequence it always took.)
            self.perf.accum_committed[view] = false;
            self.perf.accum_jitter[view] = accum_jitter_seq(index);
            self.perf.accum_sample[view] = index;
            self.perf.view_gen[view] = self.perf.frame_idx;
            cmd.jitter = self.perf.accum_jitter[view];
            cmd.sample = index;
            self.schedule_repaint(ctx);
        } else {
            // Every sample is handed out and this device's are folded: the rest are the worker's.
            // Stay committed (re-folding this frame would count it twice) and look again.
            self.schedule_repaint(ctx);
        }
        // The worker's samples: fold a finished one on a frame that does not fold its own (the two
        // folds would share the accumulator's weight uniform), and keep the worker busy.
        if self.perf.accum_count[view] < self.perf.accum_goal(view) {
            if !cmd.commit && !self.perf.accum_ext_ready[view].is_empty() {
                let sample = self.perf.accum_ext_ready[view].remove(0);
                self.perf.accum_ext_attach[view] = Some(sample);
                let folded = self.perf.accum_count[view] + 1;
                self.perf.accum_count[view] = folded;
                crate::blinken::events::emit(view, crate::blinken::events::Kind::SsaaSample, folded, 0, 0.0);
                if folded >= self.perf.accum_goal(view) {
                    if let Some(held) = self.perf.accum_converged_line[view].admit(diag::elapsed_ms(), ACCUM_LINE_GAP_MS) {
                        crate::diag::log_line(
                            "accum",
                            &format!("view {view}: converged at {folded} samples (with the worker GPU){}", held_note(held)),
                        );
                    }
                }
                self.schedule_repaint(ctx);
            }
            self.dispatch_worker_sample(view);
        }
        self.perf.accum_cmd[view] = cmd;
    }

    /// Whether view `view`'s next sample waits for the thumbnails that are out of date: they are drawn
    /// from this one, whole now, and the next sample's first pass draws over it. At most
    /// [`ACCUM_THUMBS_WAIT_MS`], so a card slow to draw them doesn't hold the run up.
    fn accum_waits_for_thumbnails(&mut self, view: usize) -> bool {
        if !self.thumbnails_due(view) {
            self.perf.accum_thumbs_since[view] = None;
            return false;
        }
        let now = diag::elapsed_ms();
        let since = *self.perf.accum_thumbs_since[view].get_or_insert(now);
        now.saturating_sub(since) < ACCUM_THUMBS_WAIT_MS
    }

    /// The next supersampling sample index for view `view` (a given-back one first), or `None` when
    /// the run's goal is handed out — all `accum_target()`, or as many as are folded once the time cap
    /// (`accum_time_capped`) ends the run here, between samples.
    pub(crate) fn accum_take_index(&mut self, view: usize) -> Option<u32> {
        let count = self.perf.accum_count[view];
        if self.perf.accum_goal(view) > count {
            let elapsed = diag::elapsed_ms().saturating_sub(self.perf.accum_begin_ms[view]);
            if accum_time_capped(count, elapsed, tunables::cost().accum_time_cap_ms) {
                let job = self.perf.accum_cap(view, count);
                self.cancel_worker_job(job);
                if let Some(held) = self.perf.accum_converged_line[view].admit(diag::elapsed_ms(), ACCUM_LINE_GAP_MS) {
                    crate::diag::log_line(
                        "accum",
                        &format!(
                            "view {view}: converged at {count} samples (time cap: {:.1} s, {} ms allowed){}",
                            elapsed as f64 / 1000.0,
                            tunables::cost().accum_time_cap_ms,
                            held_note(held)
                        ),
                    );
                }
                return None;
            }
        }
        if let Some(i) = self.perf.accum_free[view].pop() {
            return Some(i);
        }
        let i = self.perf.accum_next[view];
        (i < self.perf.accum_goal(view)).then(|| {
            self.perf.accum_next[view] = i + 1;
            i
        })
    }
}

impl FractadyneApp {
    /// Rule on the fold `drive_accumulation` proposed, now that `build_params` has built THIS
    /// frame: fold only a real (non-reprojected, non-held, un-pinned) frame with no grid, chunk
    /// progression or reference build in flight, at the same `ss` as sample 0. Anything else
    /// withdraws the fold from `params` (the presented average is untouched) and retries next
    /// frame. Advances the sample count on a confirmed fold.
    pub(crate) fn accum_confirm(
        &mut self,
        ctx: &egui::Context,
        view: usize,
        params: &mut fractadyne_gpu::MandelbrotParams,
    ) {
        if !params.accum_commit {
            return;
        }
        let count = self.perf.accum_count[view];
        let clean = accum_fold_clean(
            params.reproject,
            params.display_hold,
            params.hold_copy,
            self.perf.tile_pending[view],
            self.perf.chunk_pending[view],
            self.recompute_rx[view].is_some(),
            count,
            params.ss,
            self.perf.accum_ss[view],
        );
        // A frame that is complete but at another ss than sample 0's can never fold, and waiting for
        // one that can would leave the run short of its goal for good (2026-11-14). `build_params`
        // holds the run's ss (`accum_run_ss`) unless the watchdog's bound moved below it; then the
        // run starts over at the ss the frame can afford.
        let ss0 = self.perf.accum_ss[view];
        let complete = accum_fold_clean(
            params.reproject,
            params.display_hold,
            params.hold_copy,
            self.perf.tile_pending[view],
            self.perf.chunk_pending[view],
            self.recompute_rx[view].is_some(),
            0,
            params.ss,
            params.ss,
        );
        if !clean && complete && count > 0 && params.ss != ss0 {
            if let Some(held) = self.perf.accum_abandon_line[view].admit(diag::elapsed_ms(), ACCUM_LINE_GAP_MS) {
                crate::diag::log_line(
                    "accum",
                    &format!(
                        "view {view}: restarting at sample {count} — the frame is built at ss {} and the \
                         run's samples at ss {ss0}{}",
                        params.ss,
                        held_note(held)
                    ),
                );
            }
            self.accum_worker_reset(view);
            self.perf.accum_end_why[view] = Some(format!("the supersampling factor moved (ss {ss0} → {})", params.ss));
            self.perf.accum_active[view] = false;
            self.perf.accum_due[view] = true;
            self.perf.accum_committed[view] = false;
            self.perf.accum_cmd[view] = AccumCmd::default();
            params.accum_commit = false;
            params.accum_reset = false;
            params.accum_present = false; // this frame shows the live frame, not the old run's average
            self.schedule_repaint(ctx);
            return;
        }
        if !clean {
            params.accum_commit = false;
            params.accum_reset = false;
            self.perf.accum_cmd[view].commit = false;
            self.perf.accum_cmd[view].reset = false;
            if crate::diag::trace_on("tile") {
                crate::diag::trace(
                    "tile",
                    format!(
                        "accum v={view}: fold withheld (reproject={} hold={}/{} tile={} chunk={} \
                         build={} ss={} vs {})",
                        params.reproject,
                        params.display_hold,
                        params.hold_copy,
                        self.perf.tile_pending[view],
                        self.perf.chunk_pending[view],
                        self.recompute_rx[view].is_some(),
                        params.ss,
                        self.perf.accum_ss[view]
                    ),
                );
            }
            self.schedule_repaint(ctx); // the sample is not complete yet — look again next frame
            return;
        }
        // The tripwire: every fold must be at sample 0's view. Always on — a fold at another
        // view puts a translucent copy of that view into every later average, and the report of
        // one (2026-09-16) reached the log with no trace flag set.
        let vp = if view == 1 { &self.julia_viewport } else { &self.viewport };
        let (vl2, vc, vr) = (vp.log2_magnification(), vp.center_f64(), vp.rotation);
        if count == 0 {
            self.perf.accum_ss[view] = params.ss;
            self.perf.accum_view0[view] = (vl2, vc.0, vc.1, vr);
        } else {
            let (l0, x0, y0, r0) = self.perf.accum_view0[view];
            if vl2 != l0 || vc.0 != x0 || vc.1 != y0 || vr != r0 {
                crate::diag::log_line(
                    "accum",
                    &format!(
                        "⚠FOLD AT ANOTHER VIEW: view {view} sample {} at 2^{vl2:.4} c=({:.12e},{:.12e}) — \
                         sample 0 was at 2^{l0:.4} c=({x0:.12e},{y0:.12e}); turned {vr} (sample 0: {r0}); reproject={} hold={}/{} \
                         tile={} chunk={} build={} frozen_l2={:.4}",
                        count + 1,
                        vc.0,
                        vc.1,
                        params.reproject,
                        params.display_hold,
                        params.hold_copy,
                        self.perf.tile_pending[view],
                        self.perf.chunk_pending[view],
                        self.recompute_rx[view].is_some(),
                        self.ref_cache[view].frozen_l2,
                    ),
                );
            }
        }
        let key = format!(
            "mode {} max_iter {} orbit_len {} sa_skip {} bla {} ({} rows) rn_bla {} rows delta_exp {} {}x{} ss {}",
            params.mode,
            params.max_iter,
            params.orbit_len,
            params.sa_skip,
            params.bla_on,
            params.bla.len(),
            params.rn_bla.len(),
            params.delta_exp,
            params.resolution[0],
            params.resolution[1],
            params.ss
        );
        if count == 0 {
            if self.gpu_worker.is_some() && crate::diag::trace_on("accum") {
                crate::diag::trace("accum", format!("view {view}: sample 0, the worker's template: {key}"));
            }
            self.perf.accum_key[view] = key;
            self.perf.accum_key_warned[view] = false;
        } else if key != self.perf.accum_key[view] && !self.perf.accum_key_warned[view] {
            self.perf.accum_key_warned[view] = true;
            crate::diag::log_line(
                "accum",
                &format!(
                    "⚠view {view}: fold #{} read other iterate inputs than sample 0: {key} (sample 0: {})",
                    count + 1,
                    self.perf.accum_key[view]
                ),
            );
        }
        let folded = count + 1;
        self.perf.accum_count[view] = folded;
        crate::blinken::events::emit(view, crate::blinken::events::Kind::SsaaSample, folded, 0, 0.0);
        self.perf.accum_committed[view] = true;
        if count == 0 && self.gpu_worker.is_some() {
            // Sample 0's frame is the settled view: the worker renders its samples from it.
            let mut t = params.clone();
            t.jitter = [0.0, 0.0];
            t.accum_present = false;
            t.accum_commit = false;
            t.accum_reset = false;
            t.accum_external = None;
            self.perf.accum_template[view] = Some(t);
        }
        // The fold's IDENTITY, on the tile trace: which view the folded texture was rendered
        // at and when. A sample folded at a different view than sample 0 is a ghost in every
        // later average (field report 2026-09-16: "a transparent overlay of another
        // location/zoom level" after a zoom) — this line is what proves or clears it.
        if crate::diag::trace_on("tile") {
            let vp = if view == 1 { &self.julia_viewport } else { &self.viewport };
            let c = vp.center_f64();
            crate::diag::trace(
                "tile",
                format!(
                    "accum v={view}: FOLD #{folded} f={} l2={:.4} c=({:.9e},{:.9e}) res={}x{} ss={} \
                     jitter=({:.3},{:.3}) dispatch_f={} steps_last={:.2e} prev_real={} \
                     uv=({:.3},{:.3},{:.3}) frozen_l2={:.4}",
                    self.perf.frame_idx,
                    vp.log2_magnification(),
                    c.0,
                    c.1,
                    params.resolution[0],
                    params.resolution[1],
                    params.ss,
                    params.jitter[0],
                    params.jitter[1],
                    self.perf.fe_dispatch_frame[view.min(1)],
                    self.perf.fe_steps_last[view.min(1)] as f64,
                    self.perf.prev_real[view.min(1)],
                    params.uv_offset[0],
                    params.uv_offset[1],
                    params.uv_scale,
                    self.ref_cache[view].frozen_l2,
                ),
            );
        }
        if folded >= self.perf.accum_goal(view) {
            if let Some(held) = self.perf.accum_converged_line[view].admit(diag::elapsed_ms(), ACCUM_LINE_GAP_MS) {
                crate::diag::log_line("accum", &format!("view {view}: converged at {folded} samples{}", held_note(held)));
            }
        }
        self.schedule_repaint(ctx); // advance (or reach the terminal state) next frame
    }

    /// Everything that decides how a frame is COLORED, hashed: the palette (index, revision,
    /// custom/duotone/binary state), cycle/offset, method + its parameters, live normalization
    /// (the setting AND the decided map, which `norm_feed_decision` may change on its own),
    /// the effects, and the AA level — and a palette picker's hover preview, which the screen shows
    /// in place of the chosen palette (`view_lut`; left out until 2026-11-19, the same stale
    /// average as the inside's). See `Perf::accum_sig`.
    pub(crate) fn accum_color_sig(&self, view: usize) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.chosen_color_sig(view).hash(&mut h);
        self.previewed_row().hash(&mut h);
        // ...and the inside's palette a picker previews (the palette browser choosing the inside).
        self.coloring.interior_preview.shown().hash(&mut h);
        h.finish()
    }

    /// [`accum_color_sig`](Self::accum_color_sig) without the hover previews: the coloring as
    /// chosen. The palette browser keys its thumbnails on it, since each sets its own palette and
    /// a preview would only redraw them all to the same pictures.
    pub(crate) fn chosen_color_sig(&self, view: usize) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let c = &self.coloring;
        c.palette_idx.hash(&mut h);
        c.palette_rev.hash(&mut h);
        c.use_custom_palette.hash(&mut h);
        c.custom_palette_flat.hash(&mut h);
        c.custom_palette.len().hash(&mut h);
        c.custom_segments.len().hash(&mut h);
        c.use_duotone.hash(&mut h);
        c.use_binary.hash(&mut h);
        for v in c.duotone_lo.iter().chain(c.duotone_hi.iter()) {
            v.to_bits().hash(&mut h);
        }
        c.cycle.to_bits().hash(&mut h);
        c.iter_div.hash(&mut h);
        c.offset.to_bits().hash(&mut h);
        // The palette's brightness, contrast and saturation: they change every colored sample.
        self.palette_adjust_sig().hash(&mut h);
        // The inside as the screen shows it under the method on screen. ⛔Left out until
        // 2026-11-19: past 2^33 a settled view went on showing its average in the old inside
        // palette (`--shot-then interior_palette=ice`: the minibrot stayed orange). A palette
        // picker's hover preview joins in `accum_color_sig`.
        self.inside_coloring_sig(self.shown_method(), self.coloring.interior_palette).hash(&mut h);
        // The palette's anti-aliasing (C8): it changes every colored sample.
        self.palette_aa().gpu_word().hash(&mut h);
        // The Julia pane on the set's map (C11).
        (view == 1 && self.julia_linked()).hash(&mut h);
        // The method the view is colored with: a method sheet preview restarts the average too.
        self.shown_method().gpu_id().hash(&mut h);
        // What the frame accumulates (B2): a sample taken with other statistics is another frame.
        // It follows from the method and the band (B3); a change of band is a new view, which
        // starts the average over anyway, so the method's own statistics stand for it.
        c.color_method.orbit_stats().hash(&mut h);
        c.stripe_freq.to_bits().hash(&mut h);
        c.stripe_tail.hash(&mut h);
        c.stripe_tail_len.hash(&mut h);
        // The orbit's shape on the stripe's lane (F3): its kind and tail.
        (c.orbit_shape, c.shape_tail, c.shape_tail_len).hash(&mut h);
        c.trap().key_bits().hash(&mut h);
        c.normalize_live.hash(&mut h);
        c.normalize_fit.hash(&mut h); // or ticking the box would change no pixel until something else did
        c.transfer.hash(&mut h);
        c.wrap.hash(&mut h);
        c.band_texture.hash(&mut h);
        c.band_texture_amount.to_bits().hash(&mut h);
        c.band_texture_near.to_bits().hash(&mut h);
        c.stat_layer.hash(&mut h);
        c.stat_layer_blend.hash(&mut h);
        c.stat_layer_contrast.to_bits().hash(&mut h);
        c.stat_layer_opacity.to_bits().hash(&mut h);
        c.stat_bump.hash(&mut h);
        c.stat_bump_height.to_bits().hash(&mut h);
        c.stat_gloss.hash(&mut h);
        c.stat_gloss_amount.to_bits().hash(&mut h);
        let angle = c.angle_coloring();
        angle.phase.to_bits().hash(&mut h);
        angle.binary.to_bits().hash(&mut h);
        c.steps.hash(&mut h);
        let e = &self.effects;
        e.light.hash(&mut h);
        e.light_angle.to_bits().hash(&mut h);
        e.light_height.to_bits().hash(&mut h);
        let relief = e.relief_light();
        relief.steep_px.to_bits().hash(&mut h);
        relief.highlight.to_bits().hash(&mut h);
        relief.shininess.to_bits().hash(&mut h);
        relief.color.map(f32::to_bits).hash(&mut h);
        e.de.hash(&mut h);
        e.de_strength.to_bits().hash(&mut h);
        e.de_width.to_bits().hash(&mut h);
        e.de_phase.to_bits().hash(&mut h);
        e.edge_shade().mode.hash(&mut h);
        e.edge_curve.hash(&mut h);
        e.edge_width.to_bits().hash(&mut h);
        e.edge_strength.to_bits().hash(&mut h);
        e.edge_color.map(f32::to_bits).hash(&mut h);
        let lines = e.grid_lines(c.rays);
        (lines.draws(), lines.on, lines.rays).hash(&mut h);
        e.grid_spacing.to_bits().hash(&mut h);
        e.grid_width.to_bits().hash(&mut h);
        e.grid_strength.to_bits().hash(&mut h);
        e.grid_color.map(f32::to_bits).hash(&mut h);
        self.render_cfg.aa.hash(&mut h);
        // The fed window and, ⭐W6 (U58), the window actually MAPPED — the shown one, which glides
        // toward the fed one over many frames. Without it an average begun mid-glide went on
        // folding frames colored under a moving window and was presented under a signature that
        // said nothing had changed. The glide lands exactly (`render::norm_glide_step`), so this
        // settles. Only the windows that COLOR the frame (`accum_windows`).
        for r in self.accum_windows(view) {
            r.map(|(lo, hi)| (lo.to_bits(), hi.to_bits())).hash(&mut h);
        }
        // ...and the inside's (C4), while its fit colors the frame.
        for r in self.inside_windows(view) {
            r.map(|(lo, hi)| (lo.to_bits(), hi.to_bits())).hash(&mut h);
        }
        // ...and the statistics' fit, while the layer, the bump or the gloss draws one
        // (`layer_fit`): it is held at rest and its glide lands, so this settles too.
        for r in self.stat_windows(view) {
            r.map(|(lo, hi)| (lo.to_bits(), hi.to_bits())).hash(&mut h);
        }
        // …and the window DRAWN, which glides to the shown one after a change of picture
        // (`render::drawn_norm_step`), and a dissolve from another kind of map still under way
        // (`render::palette_fade_step`): both land exactly, so this settles too.
        self.perf.norm_drawn[view].map(|d| (d.win.0.to_bits(), d.win.1.to_bits())).hash(&mut h);
        self.perf.palette_fade[view].weight().to_bits().hash(&mut h);
        self.perf.palette_phase[view].debt().to_bits().hash(&mut h);
        self.perf.norm_sig[view].hash(&mut h);
        self.perf.norm_locked[view].hash(&mut h);
        h.finish()
    }

    /// The distributions Equalize colors maps view `view` by, fed and shown (coloring plan C6,
    /// C6c): the escape count's, or under the orbit trap its own values' while "Always fit range"
    /// fits them, as [`accum_windows`](Self::accum_windows) picks the windows; none when nothing is
    /// equalized. (The escape count's distribution goes on being measured under the trap: counted,
    /// it would restart the average of a picture it does not color.)
    pub(crate) fn eq_dists(&self, view: usize) -> [Option<&fractadyne_core::coloring::Quantiles>; 2] {
        let p = &self.perf;
        if !(self.coloring.equalize > 0.0) {
            return [None, None];
        }
        if render::fits_own_values(self.shown_method()) {
            if !self.own_fit_on(self.shown_method()) {
                return [None, None];
            }
            return [p.trap_eq_fed[view].as_deref(), p.trap_eq_shown[view].as_deref()];
        }
        [p.eq_fed[view].as_deref(), p.eq_shown[view].as_deref()]
    }

    /// The palette windows, fed and shown, that color view `view`'s frame — the ones an average
    /// must restart for ([`accum_color_sig`](Self::accum_color_sig)); the rule is
    /// [`render::coloring_windows`].
    pub(crate) fn accum_windows(&self, view: usize) -> [Option<(f32, f32)>; 2] {
        let p = &self.perf;
        render::coloring_windows(
            render::fits_own_values(self.shown_method()),
            self.own_fit_on(self.shown_method()),
            [p.norm_pal[view], p.norm_shown[view]],
            [p.trap_pal[view], p.trap_shown[view]],
        )
    }

    /// Everything that colors the inside of a frame colored by `method` with the inside palette
    /// `palette`, hashed: how it is shaded (B5), the palette, whether its fit is on (C4), and its
    /// color as the screen shows it (C1; `view_interior_color`). The inside's fitted windows are
    /// hashed by the caller that needs them (`inside_windows`).
    pub(crate) fn inside_coloring_sig(&self, method: ColorMethod, palette: Option<usize>) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.interior_shading_with(method, palette).gpu_id().hash(&mut h);
        palette.hash(&mut h);
        self.coloring.interior_fit.hash(&mut h);
        for v in self.view_interior_color() {
            v.to_bits().hash(&mut h);
        }
        h.finish()
    }

    /// The inside's windows, fed and shown, while its fit colors view `view`'s frame (C4); none
    /// otherwise, so a window that colors nothing restarts no average.
    pub(crate) fn inside_windows(&self, view: usize) -> [Option<(f32, f32)>; 2] {
        if self.inside_fit_active() {
            [self.perf.inside_pal[view], self.perf.inside_shown[view]]
        } else {
            [None, None]
        }
    }

    /// The live-normalization part of [`accum_color_sig`](Self::accum_color_sig): the fed and the
    /// shown range and the lock. When the whole signature changed and this did not, the coloring
    /// itself did (palette, its animation, effects or settings), which `accum_end_why` says.
    fn accum_norm_sig(&self, view: usize) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        // …and the window drawn: a palette still gliding to the view's own is not its colors yet.
        let [fed, shown] = self.accum_windows(view);
        let [in_fed, in_shown] = self.inside_windows(view);
        for r in [fed, shown, self.perf.norm_drawn[view].map(|d| d.win), in_fed, in_shown] {
            r.map(|(lo, hi)| (lo.to_bits(), hi.to_bits())).hash(&mut h);
        }
        // The statistics' fit (`layer_fit`), as the inside's windows.
        for r in self.stat_windows(view) {
            r.map(|(lo, hi)| (lo.to_bits(), hi.to_bits())).hash(&mut h);
        }
        // Equalize colors (C6, C6c): the distribution the remap is built from, fed and shown.
        for q in self.eq_dists(view) {
            q.map(|q| q.iter().map(|k| k.to_bits()).collect::<Vec<u32>>()).hash(&mut h);
        }
        self.perf.palette_fade[view].weight().to_bits().hash(&mut h);
        self.perf.palette_phase[view].debt().to_bits().hash(&mut h);
        self.perf.norm_sig[view].hash(&mut h);
        self.perf.norm_locked[view].hash(&mut h);
        // A linked Julia pane is drawn under the set's map (C11): the set's window moving is its too.
        if view == 1 && self.julia_linked() {
            self.accum_norm_sig(0).hash(&mut h);
        }
        h.finish()
    }
}
