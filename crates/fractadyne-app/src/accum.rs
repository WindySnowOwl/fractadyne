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
            && (!launched_as_task() || self.harness.shot.is_some() || self.zoomtest_settling())
            && self.playback.is_none()
            && !self.autopilot.active
            && !self.uitest_active()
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
