//! Installing a finished reference: `install_recompute` and its immediate form, the deferred install, the view and plane it lands on, and the derate trigger.

use super::*;

impl DerateTrigger {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ClampLifted => "clamp lifted",
            Self::LengthJump => "length jump",
            Self::LengthCollapse => "length collapse",
        }
    }
}

/// What a reference install does to the view's frame budget `cur`: `Some(budget)` to derate it to,
/// `None` to leave it. `old_skipped` = the outgoing reference gave its pixels skipped iterations (a
/// series skip, a BLA tree, a renormalized step); `bootstrap_cap` is `TDR_BOOTSTRAP_STEPS`, `floor`
/// the budget floor.
///
/// ⛔⭐**AN UNMEASURED BUDGET (0) IS LEFT UNMEASURED.** Zero is "nothing measured in this mode yet",
/// and the next dispatch is sized by the opening guess (`pricing::bootstrap_steps`, never above
/// `bootstrap_cap`), which is already as far as a collapse caps a measured budget. The guard was
/// `cur == 0 || derated < cur`, and since beta.48 lowered the derate's floor from the bootstrap to
/// `TDR_MIN_STEPS` it turned 0 into `(0 / 8).max(floor)` = the FLOOR, 100× under the opening guess.
/// A mode switch leaves the budget at 0 and the new mode's first reference installs a frame later,
/// so every direct ↔ perturbation crossing whose new orbit differed in length by ×1.5 dropped the
/// view to 32×22 px of a 2941×1988 panel for seconds (user's log 2026-11-18 +51.1 s: "dispatch
/// ceiling released on v0: budget 4.000e6", five seconds to climb back).
///
/// ⭐**A JUMP OR A COLLAPSE PRICES A LOST SKIP, SO ONE FROM A REFERENCE THAT SKIPPED NOTHING DERATES
/// NOTHING.** The two length triggers exist because a budget measured while the reference let pixels
/// skip most of their iterations misprices the next frame when the new reference cannot
/// (crash-1786506241: millions → 90 samples, BLA coverage lost, a 3e11 budget at rebase-grind
/// cost). Where the outgoing reference skipped nothing, every pixel already ran each iteration it
/// counted, a different orbit cannot make a nominal step dearer beyond the cost of a rebase, and the
/// ceiling (`calibration`) still bounds the dispatch. Shallow references are short escaped orbits
/// whose length jitters by more than ×1.5 from one center to the next (134 → 222 → 153), and the
/// dual view's Julia panel re-picks one every frame while the cursor drives c: in the user's log
/// that took its budget from 7.4e10 to 5e7 in half a second (+38.7 s), and the panel to 98×115 px.
/// The clamp lift keeps its derate regardless (the 2.6e72× spar crash).
pub(crate) fn install_derate(
    cur: u64,
    trigger: DerateTrigger,
    old_skipped: bool,
    bootstrap_cap: u64,
    floor: u64,
) -> Option<u64> {
    if cur == 0 || (trigger != DerateTrigger::ClampLifted && !old_skipped) {
        return None;
    }
    let derated = match trigger {
        DerateTrigger::LengthCollapse => (cur / 8).min(bootstrap_cap).max(floor),
        DerateTrigger::ClampLifted | DerateTrigger::LengthJump => (cur / 8).max(floor),
    };
    (derated < cur).then_some(derated)
}

impl FractadyneApp {

    /// Install a finished reference build — unless it would abort a young pinned refresh, in
    /// which case it is parked and lands when the pin ends (`flush_deferred_install`). A build at
    /// the pin's own point only extends it and installs at once (the pin re-keys and continues).
    pub(crate) fn install_recompute(&mut self, vi: usize, res: RecomputeResult) {
        let vb = vi.min(1);
        let limit = self.install_defer_frames();
        let defer = self.perf.pin[vb].as_ref().is_some_and(|pin| {
            pin.ref_pt.as_ref() != Some(&res.rp)
                && self.perf.frame_idx.saturating_sub(pin.started_frame) < limit
        });
        if defer {
            if crate::diag::trace_on("ref") {
                crate::diag::trace(
                    "ref",
                    format!(
                        "install DEFERRED v{vi}: len={} — a pin started at f={} is {} frames old{}",
                        res.orbit_len,
                        self.perf.pin[vb].as_ref().map_or(0, |p| p.started_frame),
                        self.perf.pin[vb]
                            .as_ref()
                            .map_or(0, |p| self.perf.frame_idx.saturating_sub(p.started_frame)),
                        if self.pending_install[vb].is_some() { " (replaces a parked build)" } else { "" },
                    ),
                );
            }
            self.pending_install[vb] = Some(res);
            return;
        }
        self.install_recompute_now(vi, res);
    }

    /// Land a parked build once the view's pin has ended or aged past the deferral.
    pub(crate) fn flush_deferred_install(&mut self, vi: usize) {
        let vb = vi.min(1);
        if self.pending_install[vb].is_none() {
            return;
        }
        let limit = self.install_defer_frames();
        let pin_blocks = self.perf.pin[vb].as_ref().is_some_and(|pin| {
            self.perf.frame_idx.saturating_sub(pin.started_frame) < limit
        });
        if pin_blocks {
            return;
        }
        if let Some(res) = self.pending_install[vb].take() {
            if crate::diag::trace_on("ref") {
                crate::diag::trace("ref", format!("deferred install lands v{vi}: len={}", res.orbit_len));
            }
            self.install_recompute_now(vi, res);
        }
    }

    /// Record where a reference about to be used came from — the costliest since the last tour
    /// frame wins (fresh > cache > reused) — for that frame's `ref=` line (design §8).
    pub(crate) fn note_ref_source(&self, res: &RecomputeResult) {
        let rank = if res.from_disk { 2 } else if res.reused { 1 } else { 3 };
        self.ref_source.fetch_max(rank, std::sync::atomic::Ordering::Relaxed);
    }

    /// Install a finished recompute into view `vi`'s reference cache (bumps `orbit_id`, refreshes
    /// SA + BLA), and record the recompute cost. Called on the main thread for both the sync
    /// (cold-start) path and completed async jobs.
    ///
    /// FREEZE GUARD: a `partial` result LONGER than `LIVE_REF_CAP` is REFUSED. The settled
    /// extension (`live_orbit_cap`) builds past the cap hoping the orbit ESCAPES just above it
    /// (the 6.3e63× spar: escape at 256,753 → complete reference → blobs fixed). But when the
    /// orbit is genuinely non-escaping (the e21000 tip), installing the long partial lifts the
    /// pixel clamp with it — and a full-budget frame against a long non-escaping reference wedges
    /// the GPU present. MEASURED here, not hypothetical: at the tip, the 256k reference presents
    /// fine, and installing the extended 500k one (4M-node BLA) hung the window within one frame
    /// (watchdog: "no activity — last activity: reference built: len=500001"). Dropping it keeps
    /// the previous safe reference on screen; `ref_ext_futile` remembers the verdict so the
    /// quality gate doesn't re-request the same doomed build every settle (cleared with the view).
    fn install_recompute_now(&mut self, vi: usize, mut res: RecomputeResult) {
        // ⛔One for other values than the view draws is never its reference: with `VALUE_REFRESH`, a
        // build started ahead (a tour's, a glide's) is for the values SET.
        if self.perf.value_refresh && res.custom != self.view_reference_key(vi.min(1)) {
            self.perf.other_values_refs[vi.min(1)] += 1;
            refwaste_log("install", "OTHER-VALUES", res.ref_ms + res.series_ms + res.bla_ms);
            return;
        }
        if !res.coarse_stage {
            self.note_ref_source(&res);
        }
        // `orbit_len` counts SAMPLES (`iters + 1`): a build capped at exactly `LIVE_REF_CAP`
        // iterations stores `LIVE_REF_CAP + 1` samples and must install normally.
        //
        // The guard is LOAD-BEARING, re-proven 2026-08-07: bypassing it at the e21000 tip
        // (derate + restart nets active) TDR'd on the first frame after the 508k-partial install,
        // and the main thread then blocked inside a wgpu wait on the dead device — the historical
        // wedge. Views whose reference stays partial at the device cap (the 2e95× spar) therefore
        // keep the clamp and render under-resolved live; that is the accepted trade until the
        // install frame itself can be cost-bounded.
        // ⭐LONG-PARTIAL INSTALLS ARE NOW ACCEPTED, AT THE FLOOR BUDGET (2026-08-09,
        // `design/reference-lifecycle.md` L2). This used to be a REFUSAL ("freeze guard"): a
        // partial longer than `LIVE_REF_CAP + 1` was dropped and the pixel clamp kept, because an
        // install that lifts the clamp raises per-frame cost discontinuously and the e21000
        // guard-bypass experiment TDR'd on exactly that first frame. The refusal's own comment
        // said it stood "until the install frame itself can be cost-bounded" — and beta.48's
        // `TDR_MIN_STEPS` is that bound: reset the frame budget to the FLOOR (a ~10 ms dispatch
        // even in the worst regime measured, mode 2 with useless BLA) and let the controller
        // re-climb from there; the resolution shrink sizes the next frames to the floor, and the
        // beta.48 clamp fix means the controller can keep shrinking if even the floor measures
        // slow. The old world's missing valves — the budget floor, the deferred wall probe, the
        // mode-switch unmeasured rule — all exist now.
        //
        // What the refusal actually cost, measured on the grand tour: the settled extension at a
        // deep hold was BUILT (seconds of bignum), refused, and re-requested forever (the A3
        // refusal loop — 258,193 → 408,193 → 508,193 → 2,008,193 at the gauntlet); the pixel
        // clamp then never lifted, which is the direct mechanism of the black e63/e72/e82 holds.
        // And the ONLY reason those holds ever looked healthy historically was a numerically
        // ESCAPED (precision-cliff) orbit laundering itself past this guard — see
        // `escape_length_of_rounded_centre`. A correct camera (exact pinned-center glides) makes
        // truthful long partials the NORM at deep holds, so they must be installable.
        // ⭐STALE-CLOBBER GUARD. A deep build runs for seconds, and four builders (reactive,
        // lookahead, hold prefetch, cold start) feed this one cache — so a result can land against
        // a reference INSTALLED AFTER IT WAS SPAWNED and strictly better than the one it started
        // from. Measured on the grand tour at the 6.5e94× hold: `hold-prefetch install: len=4008193`
        // at +448.012 s, then at +448.109 s — 97 MILLISECONDS later — an in-flight reactive build
        // landed `len=2008236` on top of it, and the hold lost the reference it had been building
        // for 190 seconds. Drop a result that is BOTH older than the current reference (its
        // `spawn_orbit_id` predates the installed `orbit_id`) AND shorter than it: older-but-longer
        // still installs (a deep extension that overtakes a small refresh is exactly what we want),
        // and every zoom-out re-anchor is younger than what it replaces, so shrinking on the way
        // out is untouched.
        if res.spawn_orbit_id < self.ref_cache[vi].orbit_id
            && res.orbit_len < self.ref_cache[vi].orbit_len
        {
            if crate::diag::trace_on("ref") {
                crate::diag::trace(
                    "ref",
                    format!(
                        "stale install DROPPED v{vi}: len={} (spawned at orbit_id {}) vs installed \
                         len={} (orbit_id {})",
                        res.orbit_len,
                        res.spawn_orbit_id,
                        self.ref_cache[vi].orbit_len,
                        self.ref_cache[vi].orbit_id,
                    ),
                );
            }
            refwaste_log("install", "SUPERSEDED", res.ref_ms + res.series_ms + res.bla_ms);
            if res.blinken.0 != bl::NO_PANEL_ROLE {
                bl::emit(vi, bl::Kind::RefDropped, res.blinken.0, res.blinken.1, 0.0);
            }
            return;
        }
        // ⭐A coarse preview stage is PARKED for a usefulness probe, not installed sight-unseen.
        // Installing is what flips `will_reproject` off and replaces the reprojected old frame
        // with whatever the preview renders — measured at 2.37e4000× (and reproduced at the e500
        // hero): 100% of pixels capped, a solid black frame, held for the minutes the full build
        // takes. The probe (`probe_pending_coarse`, next update, where the GPU handles live)
        // renders 56×56 with this reference at its own cap and installs only if something escapes;
        // a probed-and-kept result comes back through here with the flag cleared.
        if res.coarse_stage {
            if crate::diag::trace_on("ref") {
                crate::diag::trace(
                    "ref",
                    format!("coarse stage parked for probe v{vi}: len={}", res.orbit_len),
                );
            }
            self.pending_coarse[vi.min(1)] = Some(res);
            return;
        }
        // Any real install supersedes a parked preview — most importantly the FULL stage of the
        // same cold start, which must never lose to its own throwaway forerunner.
        self.pending_coarse[vi.min(1)] = None;
        // ⭐DIAGNOSTIC INSTRUMENT `FRACTADYNE_REF_ESCAPE_AT=N` (off by default; design §6.7, W9).
        // Every device loss on the RX 6800 XT ran on a SHORT ESCAPED reference against a much larger
        // iteration ask — 2026-09-21: `orbit_len=655 partial=false` at `iter=4627`, BLA off, 25–33 M
        // rebases a frame — and a live view that picks its own reference does not land there on
        // demand (the chunk sweep at that exact view settled on a 37,936-sample orbit). This makes
        // every installed reference that shape: truncated to N samples, COMPLETE, no BLA.
        // Done here — after the stale / coarse checks, BEFORE the no-op check — so a later build of
        // the same point truncates to the same orbit and is skipped as a no-op instead of
        // re-installing it on every landing.
        // ⚠`instrument_truncated` exempts THIS install from the derates below. The collapse derate
        // exists for a PICKER collapse and would see exactly this shape (short and complete), cap the
        // budget at the bootstrap and force chunking — the safe regime, the opposite of the field's
        // frozen 1.515e11 budget with `chunk_over` false. The rung would run, look busy and test
        // nothing (the design names this as the whole difficulty of the instrument).
        let mut instrument_truncated = false;
        let escape_at = crate::Perf::ref_escape_at();
        if let Some(keep_sa) = escape_instrument_plan(res.orbit_len, res.sa.skip, escape_at) {
            let from = res.orbit_len;
            let keep = (escape_at as usize).min(res.orbit.len());
            res.orbit = std::sync::Arc::new(res.orbit[..keep].to_vec());
            res.orbit_len = keep as u32;
            res.partial = false;
            res.orbit_tail = None;
            res.bla = std::sync::Arc::new(Vec::new());
            res.rn = None; // no longer the periodic orbit
            res.rn_bla = std::sync::Arc::new(Vec::new());
            if !keep_sa {
                res.sa = fractadyne_core::SeriesSkip::NONE;
                res.sa_log2_dc = f64::NEG_INFINITY;
            }
            instrument_truncated = true;
            crate::diag::log_line(
                "instrument",
                &format!(
                    "REF_ESCAPE_AT={escape_at}: v{vi} reference {from} → {escape_at} samples, complete, BLA off, \
                     sa_skip {}; install derate SKIPPED (budget stays {:.3e})",
                    res.sa.skip,
                    self.perf.fe_budget[vi.min(1)] as f64
                ),
            );
        }
        // ⭐A NO-OP INSTALL IS DROPPED (design/live-zoom-smoothing.md P-B.1). During a glide the
        // lookahead (and the reactive path alike) keeps landing the orbit that is ALREADY
        // installed — same point, same length, same tables (`reuse-extend … ⚠DID NOT GROW`,
        // `install v0: len=11412 (was len=11412)`, one every 0.12–0.19 s at 4.0×) — and every one
        // of them bumped `orbit_id`, which is what abandons a pinned refresh (`PinStop::Orbit`)
        // and re-uploads the orbit. Measured at the 1e4 hand-over: six such installs in 1.1 s,
        // no refresh completed, the hand-over frame shown at 10×. Identity is the reference POINT
        // plus everything the shader reads off the build; a result that is not at least as
        // precise as what is installed is a downgrade and also dropped.
        // The lanes compared are a BLA tree's, which only floatexp builds: its statistics (B3).
        if same_reference(&self.ref_cache[vi], &res, self.coloring.orbit_stats(RenderMode::Floatexp)) {
            // ...except its SERIES, when it was validated for a wider view than the installed one
            // (`series_fits`): a zoom-out's rebuild of the same orbit brings the series for the
            // radius the view asks now, and dropping it with the orbit left the view a series
            // walked for a deeper one. Taken in place; the orbit and its id stay.
            let wider_series = res.sa_log2_dc > self.ref_cache[vi].sa_log2_dc;
            if wider_series {
                let vc = &mut self.ref_cache[vi];
                vc.sa = res.sa;
                vc.sa_log2_dc = res.sa_log2_dc;
                vc.sa_shape_ok = res.sa_shape_ok;
            }
            if crate::diag::trace_on("ref") {
                crate::diag::trace(
                    "ref",
                    format!(
                        "no-op install SKIPPED v{vi}: len={} prec={} — identical to the installed reference (orbit_id {} kept){}",
                        res.orbit_len,
                        res.prec,
                        self.ref_cache[vi].orbit_id,
                        if wider_series {
                            format!("; its series taken (skip {}, validated to 2^{:.2})", res.sa.skip, res.sa_log2_dc)
                        } else {
                            String::new()
                        },
                    ),
                );
            }
            refwaste_log("install", "NOOP", res.ref_ms + res.series_ms + res.bla_ms);
            return;
        }
        let long_partial = res.partial && res.orbit_len > crate::LIVE_REF_CAP.saturating_add(1);
        if long_partial && crate::diag::trace_on("ref") {
            crate::diag::trace(
                "ref",
                format!(
                    "long-partial install: len={} (clamp was {}) — accepted",
                    res.orbit_len, self.ref_cache[vi].orbit_len
                ),
            );
        }
        // Every install, traced: the e82/e94 livetest drift shows a reference that was BUILT
        // ~100 s before the checkpoint yet absent at capture — whether it was never installed,
        // installed late, or installed and then overwritten by a shorter rebuild is exactly what
        // this line disambiguates.
        if crate::diag::trace_on("ref") {
            crate::diag::trace(
                "ref",
                format!(
                    "install v{vi}: len={} partial={} prec={} (was len={} partial={})",
                    res.orbit_len,
                    res.partial,
                    res.prec,
                    self.ref_cache[vi].orbit_len,
                    self.ref_cache[vi].partial,
                ),
            );
        }
        // A reference install that changes the pixel COST MODEL discontinuously invalidates the
        // measured frame budget. The budget controller sizes dispatches in NOMINAL steps against
        // measured GPU time; BLA/SA skip-effectiveness and the partial-clamp make real cost per
        // nominal step data-dependent, and the controller's measurement lands ~2 frames late with
        // growth clamped — it handles drift, not steps. When a big reference lifts the clamp
        // (pixels jump from `orbit_len` to the full budget) the first full-res frame renders at a
        // stale calibration: measured 2026-08-06 as a REAL CRASH — a 499,493-sample complete
        // reference installed at the 2.6e72× spar, the next 3840×3042 ss2 frame at 500k iters blew
        // the Windows GPU watchdog, the device was lost, and the app panicked. Derate to a safe
        // size and let the controller re-climb (its climb path is overshoot-safe by design); the
        // cost is one or two coarser frames right after such an install. Gradual dive installs
        // (lookahead's 0.5-octave spacing) don't trip either trigger, so dive quality is untouched.
        {
            let vb = vi.min(1);
            let old = &self.ref_cache[vi];
            let clamp_lifted = old.partial && !res.partial && res.orbit_len > old.orbit_len;
            // ×1.5, not ×2: the e21000 experiment's killer install was a 1.985× length jump
            // (256,001 → 508,193 — pixel clamp and therefore per-frame cost nearly DOUBLED) and
            // sailed under a ×2 trigger. Dive installs advance ~0.5 octave ≈ ×1.1–1.2 in orbit
            // length, so ×1.5 still never fires on the smooth path.
            let big_jump = old.orbit_len > 0
                && res.orbit_len as u64 * 2 > old.orbit_len as u64 * 3;
            // ⚠PURE PARTIAL GROWTH DOES NOT DERATE (2026-08-09, field report "past 3:35 it
            // pixellates badly" — two prior shapes tried and reverted the same day: a floor reset
            // on long-partial installs, then ÷8 via `big_jump`). The budget is denominated in
            // NOMINAL STEPS, which already include the iteration count: when an install raises
            // the pixel clamp, the resolution shrink automatically sizes the next frame smaller
            // for the same step budget, so a partial orbit growing longer changes per-step cost
            // almost not at all — there is nothing discontinuous to re-measure. And with TRUTHFUL
            // references (the beta.49 sampler fix) partial growth is the NORM: deep-glide
            // lookahead installs land every ~300 ms with ×2.3 length jumps (measured), so any
            // derate wired to them pins the budget at its floor and the whole deep chapter
            // renders pixelated. The derate is for PER-STEP cost discontinuities: a clamp LIFT
            // (partial → complete, BLA character changes end-to-end) and length jumps between
            // ESCAPED orbits (a different orbit shape under the same BLA machinery).
            let growth_only = old.partial && res.partial;
            // The mirror-image discontinuity, found by crash-1786506241 (beta.65, mid-zoom):
            // a long reference COLLAPSING to a short ESCAPED one (millions → 90 samples) while the
            // pixel ask stays huge (explicit 4M). Per-step cost EXPLODES — pixels rebase every
            // ≤90 steps with zero BLA coverage — so a budget measured at deep skip-effectiveness
            // (it was at the 3e11 ceiling) misprices the next frame by an order of magnitude or
            // more: one 2.99e11-nominal dispatch at rebase-grind cost → device lost. The growth
            // trigger above can never see this (new < old), and partial→partial shrink is exempt
            // for the same reason growth is: a shorter PARTIAL lowers the pixel clamp, so cost
            // scales DOWN with it — the danger is specifically short-and-COMPLETE (rebase machinery
            // live, pixels run the full budget). ×1.5 margin mirrors `big_jump`: smooth zoom-out
            // re-picks shrink ~×0.85 per install and never trip it. (Pinned as the pure predicate
            // `install_collapse` — a scripted glide can't reproduce the interactive wheel-jump
            // that trips it, so the unit checks are its regression net.)
            let big_collapse = install_collapse(old.orbit_len, res.orbit_len, res.partial);
            // (The two length triggers are mutually exclusive, and a clamp lift is growth.)
            let trigger = if big_collapse {
                Some(DerateTrigger::LengthCollapse)
            } else if clamp_lifted {
                Some(DerateTrigger::ClampLifted)
            } else if big_jump && !growth_only {
                Some(DerateTrigger::LengthJump)
            } else {
                None
            };
            // Did the outgoing reference let pixels skip iterations? (See `install_derate`.)
            let old_skipped = old.sa.skip > 0 || !old.bla.is_empty() || old.rn.is_some();
            // An instrument truncation derates nothing (see `instrument_truncated` above).
            if let Some(trigger) = trigger.filter(|_| !instrument_truncated) {
                let cur = self.perf.fe_budget[vb];
                // A collapse invalidates the measured cost model WHOLESALE (the beta.47 precedent:
                // "mode switch ⇒ budget unmeasured"), so it caps at the bootstrap opening guess,
                // not merely ÷8 — the mispricing scales with the collapse ratio (3,333× here),
                // and the budget re-climbs within a few measured frames if the frame is cheap.
                let derated = install_derate(
                    cur,
                    trigger,
                    old_skipped,
                    crate::tunables::cost().tdr_bootstrap_steps,
                    pricing::tdr_min_steps(),
                );
                if let Some(derated) = derated {
                    self.perf.fe_budget[vb] = derated;
                    self.perf.fe_budget_ok[vb] = false; // tiling re-arms once re-converged
                }
                crate::diag::trace(
                    "gpu",
                    format!(
                        "install derate: orbit {}→{} ({}, skipped={old_skipped}) — budget {:.2e}→{}",
                        old.orbit_len,
                        res.orbit_len,
                        trigger.label(),
                        cur as f64,
                        derated.map_or_else(|| "unchanged".to_string(), |d| format!("{:.2e}, re-converging", d as f64)),
                    ),
                );
            }
        }
        // A different reference POINT is a different orbit with its own cost structure along
        // the iteration axis: the chunk band ledger (kept across the pins of a glide) restarts
        // at the floor. So does a different LENGTH of the same point: the rebase storm of an
        // escaped reference sits at cur ≈ orbit_len, so a new length moves the storm into a band
        // the ledger had priced cheap — measured as one 150 ms pass per move in the 1e12–1e40
        // bands of a 1.0× dive (54 frames over 100 ms where the unpaced build had none).
        // ⭐…at HALF its licenses, not at zero (2026-09-20). Zeroing sent every pin after every
        // lookahead install (a different point, every ~0.3 s at 4×) back to the floor in every
        // band, and the floor is sized from the worst rate ever measured in the mode — on a
        // user's 2^584 dive that was 12-iteration passes through the bands below the view's
        // first escape at ~4,400 (`pin-price band=1 size=12`), a second of walking before any
        // pixel could appear, longer than the 2-octave drift window at 4×. A neighboring orbit
        // has the same cost structure along its iteration axis to within a band; half the
        // license is a priced prior for it, the band clip still stops a pass at the next band's
        // edge, and the cliff rule still quarters a surprise.
        if self.ref_cache[vi].ref_pt.as_ref() != Some(&res.rp)
            || self.ref_cache[vi].orbit_len != res.orbit_len
        {
            let vb = vi.min(1);
            for b in self.perf.chunk_bands[vb].iter_mut() {
                *b /= 2;
            }
            // …and a span's costs predicted at twice what they were (`PIN_SPAN_PRICED`): the same
            // caution, in the other unit.
            for m in self.perf.chunk_band_ms[vb].iter_mut() {
                *m *= 2.0;
            }
            self.perf.chunk_pass_dt[vb] = 0.0;
        }
        let vc = &mut self.ref_cache[vi];
        vc.ref_pt = Some(res.rp);
        vc.ref_values = res.custom;
        vc.orbit = res.orbit;
        vc.orbit_len = res.orbit_len;
        vc.crit = res.crit;
        vc.masses_v = res.masses_v;
        vc.orbit_prec = res.prec;
        vc.orbit_iter = res.iter;
        vc.partial = res.partial; // always written, so the full stage clears a prior coarse's flag
        vc.orbit_tail = res.orbit_tail; // extendable tail for the next deeper rebuild (None if escaped)
        vc.orbit_id = vc.orbit_id.wrapping_add(1);
        vc.last_recompute = Some(Instant::now());
        vc.sa = res.sa;
        vc.sa_log2_dc = res.sa_log2_dc;
        vc.sa_shape_ok = res.sa_shape_ok;
        vc.sa_key = (vc.orbit_id, res.iter);
        vc.rn = res.rn;
        vc.bla = res.bla;
        vc.bla_id = vc.orbit_id;
        vc.bla_dc_max_log2 = res.bla_dc_max_log2;
        vc.bla_stripe_freq = res.bla_stripe_freq;
        vc.bla_stripe_tail = res.bla_stripe_tail;
        vc.bla_trap = Some(res.bla_trap);
        self.perf.recompute_ms = res.ref_ms;
        self.perf.recompute_total += 1;
        self.perf.rate_count += 1;
        // res.orbit etc. are moved above; ref_ms/series_ms/bla_ms are Copy and still readable.
        refwaste_log("install", "USED", res.ref_ms + res.series_ms + res.bla_ms);
        if res.blinken.0 != bl::NO_PANEL_ROLE {
            bl::emit(vi, bl::Kind::RefInstalled, res.blinken.0, res.blinken.1, 0.0);
        }
    }

    /// The viewport view `v` renders and whether it is a Julia plane, as the live frame draws it:
    /// a dual view's Julia panel (1), or the main viewport (0) — the Mandelbrot plane in a dual
    /// view (its left panel, `nav_and_draw`), else whatever the single view shows.
    pub(crate) fn view_and_plane(&self, v: usize) -> (&Viewport, bool) {
        if v == 1 {
            (&self.julia_viewport, true)
        } else {
            (&self.viewport, self.julia_mode && !self.dual)
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/render/install/install_derate_tests.rs"]
mod install_derate_tests;
