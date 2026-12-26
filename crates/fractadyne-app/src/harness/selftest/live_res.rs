//! The self-test group `live-res` (`--selftest-filter live-res`), lifted out of `run_selftest` in hygiene stage 7e.

use super::*;

impl crate::FractadyneApp {
    // ---- view-state format: versioning + untrusted-input hardening ----
    // ---- adaptive iteration budget: reach at a known-starved location ----
    // The 3.3e61× Misiurewicz three-spar renders ENTIRELY interior at the depth-scaled cap —
    // a black screen — and needs several times that budget before any pixel escapes. This
    // pins the two facts the live probe depends on: the base cap really is starved here (so
    // the check can't silently pass on an easy view), and the budget the probe can reach in
    // `ITER_STALL_LIMIT` raises really does resolve it. Lower the limit or the step and this
    // fails, which is the point: the controller reverted too early and the view went black.

    // ---- live settled RESOLUTION invariant ----
    // ⭐The one assertion that would have caught the whole beta.40/41/47 family in one line.
    // Each of those bugs ended the same way — a settled view pinned at a fraction of its panel
    // and upscaled — and none of them could be seen by a golden, because a golden renders
    // OFFLINE at a requested size and so has no panel to be a fraction of:
    //   · beta.40  the df32 path had no cost bound at all, then got one that over-shrank
    //   · beta.41  the budget could never bootstrap on a static view → 205×162 upscaled
    //   · beta.47  no `TIMESTAMP_QUERY` → budget stuck at the bootstrap → 504×396, forever
    //
    // The invariant, both halves: an UNMEASURED budget MAY bound the first dispatch, and must
    // NOT bind the settled resolution. So assert both directions — a suite that only checked
    // the second would pass if the bound were simply deleted.
    pub(super) fn group_live_res(&mut self, _device: &eframe::wgpu::Device, _queue: &eframe::wgpu::Queue, suite: &mut Suite) {
        // The reported A2 geometry: a maximized panel at an explicit, ordinary iteration
        // count. 1445·1134·2000 ≈ 3.3e9 nominal steps against the 4.0e8 bootstrap, so a
        // single dispatch cannot hold it and the tiled settle has to.
        const PANEL: [u32; 2] = [1445, 1134];
        const ITER: u32 = 2000;
        let (saved_iter, saved_auto, saved_aa) = (
            self.render_cfg.max_iter,
            self.render_cfg.auto_iter,
            self.render_cfg.aa,
        );
        self.render_cfg.max_iter = ITER;
        self.render_cfg.auto_iter = false;
        self.render_cfg.aa = 1;
        self.viewport.set_size(PANEL[0] as f64, PANEL[1] as f64);
        self.viewport.set_center_log2mag(
            fractadyne_core::parse_bf(SX).unwrap(),
            fractadyne_core::parse_bf(SY).unwrap(),
            (1.0e9f64).log2(),
        );
        // A never-measured budget, which is the state a device without TIMESTAMP_QUERY is
        // stuck in permanently and every view is in for its first frames.
        self.perf.fe_budget = [0, 0];
        self.perf.fe_budget_ok = [false, false];
        self.perf.tile_state = [None, None];
        self.perf.view_gen = [0, 0];
        self.allow_tiled_settle = true;

        // The real loop advances `frame_idx` every frame, and the tiled settle depends on it:
        // `next_settle_tile`'s turn token (`tile_turn == frame_idx`) and its "is the other
        // view busy" guards all compare against it, so a harness that leaves it pinned gets
        // exactly ONE tile and then holds forever — which looks identical to the bug under
        // test. Start clear of the `frame_idx - interact_frame[other] <= 1` window too.
        self.perf.frame_idx = 100;
        let build = |app: &mut Self| -> (u32, u32, u32, u32) {
            app.perf.frame_idx += 1;
            let center_bf = [app.viewport.center_x.clone(), app.viewport.center_y.clone()];
            let center = app.viewport.center_f64();
            let span = app.viewport.complex_span_fe();
            let mag = app.viewport.magnification();
            let l2 = app.viewport.log2_magnification();
            let pr = app.build_params(
                center_bf, center, span, mag, l2, app.fractal, false, ITER, false, 1, PANEL,
                0, None,
            );
            // A chunked frame's dispatch runs only its iteration RANGE — that is the count
            // the budget bound applies to (the full ask is honored across frames). ⭐The SA
            // seed covers [0, sa_skip) in ONE O(1)/pixel polynomial evaluation (the shader's
            // `start_iter==0` branch), so a first window [0, sa_skip+step) LOOPS only `step`
            // real iterations — the GPU cost is `e - max(s, sa_skip)`, not the nominal `e - s`.
            // Measuring the raw range would price the free skip prefix as work (beta.99).
            // A STEP-BOUNDED pass (`WALK_STEPS`) runs the whole rest of its walk and stops each
            // pixel after `step_cap` steps: its cap is what it can cost.
            let disp_iter = pr
                .chunk_range
                .map(|[s, e]| if pr.step_cap > 0 { pr.step_cap } else { e.saturating_sub(s.max(pr.sa_skip)).max(1) })
                .unwrap_or(ITER);
            (pr.resolution[0], pr.resolution[1], pr.ss, disp_iter)
        };

        // WARM UP until the reference orbit exists. `build_params` starts the bignum build
        // off-thread and installs it on a later call, and until it lands `will_reproject` is
        // true (no `ref_pt`), which forces `can_tile` off — a harness that skipped this would
        // measure the reproject path and report the very collapse it is meant to detect.
        let mut warm = 0;
        while self.ref_cache[0].ref_pt.is_none() && warm < 400 {
            let _ = build(self);
            std::thread::sleep(std::time::Duration::from_millis(10));
            warm += 1;
        }
        let have_ref = self.ref_cache[0].ref_pt.is_some();
        // Re-arm from a clean grid so the measurement below starts at the ARM frame.
        self.perf.tile_state = [None, None];
        self.perf.tile_pending = [false, false];

        // Frame 1 ARMS the grid: it is the coarse single-dispatch full frame, so it MUST be
        // bounded — this is the half that keeps an unknown GPU safe.
        let (arm_w, arm_h, arm_ss, arm_iter) = build(self);
        let arm_steps =
            (arm_w as u64) * (arm_h as u64) * (arm_ss as u64).pow(2) * arm_iter as u64;
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Live budget",
            name: "unmeasured budget bounds the FIRST dispatch".into(),
            params: format!("{}×{} panel, {ITER} iter, fe_budget=0", PANEL[0], PANEL[1]),
            result: format!("arm frame {arm_w}×{arm_h} ss{arm_ss} = {:.3e} steps", arm_steps as f64),
            threshold: "≤ crate::tunables::cost().tdr_bootstrap_steps",
            pass: arm_steps <= crate::tunables::cost().tdr_bootstrap_steps,
        });

        // Subsequent settled frames run the grid and must reach (near-)native resolution.
        // A handful of frames is plenty: the grid geometry is fixed on its first tile.
        // The grid needs one frame per tile; this geometry is ~15 tiles, so give it room.
        let mut best_w = arm_w;
        for _ in 0..40 {
            let (w, _, _, _) = build(self);
            best_w = best_w.max(w);
        }
        let frac = best_w as f64 / PANEL[0] as f64;
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Live budget",
            name: "unmeasured budget does NOT bind settled resolution".into(),
            params: format!("{}×{} panel, {ITER} iter, fe_budget=0", PANEL[0], PANEL[1]),
            result: format!("settled width {best_w}/{} ({:.0}% of panel)", PANEL[0], frac * 100.0),
            threshold: "≥90% of panel width",
            pass: have_ref && frac >= 0.90,
        });
        if !have_ref {
            eprintln!(
                "[selftest] live-res: reference orbit never installed — the check above is                      reporting the reproject path, not the tiled settle."
            );
        }

        // ---- the suite must be measuring the SHIPPED numbers ----
        // `--set` can move any of the frame-cost tunables for a run, which is exactly what a
        // field diagnosis wants and exactly what a verdict must not be quoted from: every
        // threshold in this suite, every golden and every blessed baseline assumes the
        // defaults. A run with an override is measuring a build nobody ships, so say so here
        // rather than letting the summary read as a clean bill of health.
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Live budget",
            name: "tunables are stock (no --set overrides)".into(),
            params: "the suite's thresholds, goldens and baselines all assume the defaults"
                .into(),
            result: crate::tunables::status_line(),
            threshold: "stock",
            pass: crate::tunables::is_stock(),
        });

        // ---- and the suite must say WHICH arithmetic backend produced these numbers ----
        // ⭐Every golden, every corpus render and every blessed baseline is the output of one
        // bignum backend. A pass quoted without naming it becomes unattributable the moment a
        // second backend exists. Sourced from `observed_backends`, which a *finished orbit*
        // sets — not a flag, an env var or a config field, any of which can disagree with what
        // actually ran. `MIXED` fails: one suite must not be half-credited to two backends.
        let backends = fractadyne_core::observed_backends();
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Live budget",
            name: "one bignum backend produced this run".into(),
            params: "goldens and baselines are the output of a single arithmetic backend"
                .into(),
            result: fractadyne_core::backend_status_line(),
            threshold: "exactly one",
            pass: backends.len() == 1,
        });

        // ---- the tile ALLOWANCE must not bind the settled resolution either ----
        // ⭐The same invariant as above, at the count where it actually broke. The settled
        // resolution is `tdr_steps × settle_max_tiles ÷ iterations`, so the ALLOWANCE is a
        // resolution ceiling; while it was a two-valued switch on `budget >=
        // EXPLICIT_DISPATCH_CAP` it was also a per-step RATE test, and a deep view whose
        // converged budget landed just under 2e10 got sixteen dispatches forever — 85×49 out
        // of a 1920×1102 panel, the 2026-08-14 field report. The count above (2000) cannot see
        // it: sixteen tiles cover that panel at 2000 iterations with room to spare.
        //
        // The budget here is INJECTED rather than measured, and re-injected every frame,
        // because the property under test is exactly "a converged budget of this size must not
        // bind resolution" — a real measurement would make the test depend on the day's GPU
        // rate, which is the very thing that must not decide whether the view is sharp. 1.666e10
        // is the value the field frame reported (85×49 × 4,000,000 = one dispatch's worth).
        {
            const DEEP: [u32; 2] = [1920, 1102];
            const DEEP_ITER: u32 = 4_000_000;
            const FIELD_BUDGET: u64 = 16_660_000_000;
            self.render_cfg.max_iter = 2000; // cheap warm-up reference; raised below
            self.render_cfg.auto_iter = false;
            self.viewport.set_size(DEEP[0] as f64, DEEP[1] as f64);
            self.viewport.set_center_log2mag(
                fractadyne_core::parse_bf(SX).unwrap(),
                fractadyne_core::parse_bf(SY).unwrap(),
                100.0, // 1.3e30× — floatexp (mode 2); chunk-eligible since the slice-3 flip
            );
            self.ref_cache[0].ref_pt = None;
            self.perf.tile_state = [None, None];
            self.perf.fe_budget = [0, 0];
            self.perf.fe_budget_ok = [false, false];
            let deep_build = |app: &mut Self, iter: u32| -> ([u32; 2], bool) {
                app.perf.frame_idx += 1;
                // Every frame here stands for one whose reading fed the budget: the checks inject
                // a converged budget, and no GPU reading ever arrives in this harness, so without
                // this B4's admission would call that budget unconfident after CONFIDENT_FRAMES
                // and size the grid from the opening guess (a 540-tile grid then outlives 900
                // frames).
                app.perf.fed_frame = [app.perf.frame_idx; 2];
                let center_bf = [app.viewport.center_x.clone(), app.viewport.center_y.clone()];
                let center = app.viewport.center_f64();
                let span = app.viewport.complex_span_fe();
                let mag = app.viewport.magnification();
                let l2 = app.viewport.log2_magnification();
                let pr = app.build_params(
                    center_bf, center, span, mag, l2, app.fractal, false, iter, false, 1, DEEP,
                    0, None,
                );
                (pr.resolution, pr.display_hold)
            };
            // Warm up until the orbit exists — `will_reproject` forces `can_tile` off without
            // one, and a harness that skipped this would measure the reproject path.
            let mut warm = 0;
            while self.ref_cache[0].ref_pt.is_none() && warm < 400 {
                let _ = deep_build(self, 2000);
                std::thread::sleep(std::time::Duration::from_millis(10));
                warm += 1;
            }
            let deep_ref = self.ref_cache[0].ref_pt.is_some();
            self.render_cfg.max_iter = DEEP_ITER;
            self.perf.tile_state = [None, None];
            self.perf.tile_pending = [false, false];
            let mut deep_best = 0u32;
            for _ in 0..60 {
                // Re-injected per frame: a reference install landing mid-loop derates the
                // budget and clears `ok`, which is a different (real) behavior and not what
                // this check is about.
                self.perf.fe_budget = [FIELD_BUDGET, FIELD_BUDGET];
                self.perf.fe_budget_ok = [true, true];
                deep_best = deep_best.max(deep_build(self, DEEP_ITER).0[0]);
            }
            let deep_frac = deep_best as f64 / DEEP[0] as f64;
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Live budget",
                name: "tile allowance does NOT bind settled resolution".into(),
                params: format!(
                    "{}×{} panel, {DEEP_ITER} iter @1.3e30×, converged budget {:.3e}",
                    DEEP[0], DEEP[1], FIELD_BUDGET as f64
                ),
                result: format!(
                    "settled width {deep_best}/{} ({:.0}% of panel)",
                    DEEP[0],
                    deep_frac * 100.0
                ),
                threshold: "≥90% of panel width",
                pass: deep_ref && deep_frac >= 0.90,
            });
            if !deep_ref {
                eprintln!(
                    "[selftest] live-res deep: reference orbit never installed — the check \
                         above is reporting the reproject path, not the tiled settle."
                );
            }

            // ---- …and the finished composite must REVEAL ----
            // ⭐"It does the computation but doesn't update the image; it shows up as soon as I
            // resize slightly" (field report, 2026-08-15). Present-gating ("prefer detail")
            // serves a SNAPSHOT of the last complete frame while a grid composes underneath,
            // and drops the gate when nothing is composing — but `composing` counted
            // `tile.is_some()`, and `next_settle_tile` REPEATS the final rect forever once the
            // grid is done (deliberately: the GPU dedupes it, so a finished view costs
            // nothing). So the gate never dropped, the display kept serving the coarse ARM
            // frame, and the sharp composite sat in the texture unseen. A window nudge
            // "fixed" it because interaction breaks the gate and shows the texture directly.
            // The chunked path's own term (`e > s`) already excludes its completed tail; this
            // is the same care, missing on the tile path.
            //
            // The grid here is 540 tiles at one per frame, so give it room and then assert the
            // gate is DOWN — and that it was UP first, or a gate that never engages at all
            // would pass this vacuously.
            let saved_detail = self.render_cfg.prefer_detail;
            self.render_cfg.prefer_detail = true;
            self.perf.tile_state = [None, None];
            self.perf.tile_pending = [false, false];
            self.perf.hold_active = [false, false];
            let mut held_any = false;
            let mut held_last = true;
            let mut frames = 0;
            for i in 0..900 {
                self.perf.fe_budget = [FIELD_BUDGET, FIELD_BUDGET];
                self.perf.fe_budget_ok = [true, true];
                let (_, hold) = deep_build(self, DEEP_ITER);
                held_any |= hold;
                held_last = hold;
                frames = i + 1;
                // Stop as soon as the grid has completed AND the gate has dropped; if it never
                // drops, the loop runs out and the check fails with `held_last` still true.
                if held_any && !hold && !self.perf.tile_pending[0] {
                    break;
                }
            }
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Live budget",
                name: "a completed tiled settle REVEALS (present gate drops)".into(),
                params: format!(
                    "{}×{} panel, {DEEP_ITER} iter @1.3e30×, prefer detail on",
                    DEEP[0], DEEP[1]
                ),
                result: format!(
                    "gate engaged={held_any}, still holding after {frames} frames={held_last}"
                ),
                threshold: "engages, then drops once the grid completes",
                pass: deep_ref && held_any && !held_last,
            });
            self.render_cfg.prefer_detail = saved_detail;

            // ---- LIVE CHUNK SIZING ACROSS A GROWING BAND LEDGER ----
            // Companion to the "allowance up, budget CLIMBING" check below, covering the axis
            // that one does not: a CONVERGED settled walk long enough for `chunk_band_license`
            // to ratchet. That ledger is what sized the 2026-08-22 field device loss
            // (crash-1787401025-0) — 1024 iterations from `bands[0]`, against a budget
            // authorizing 24,457 — and its growth is a ×2 fast lane, so the invariant has to
            // hold not on one frame but along the whole ladder.
            //
            // ⚠The mode-2 walk (`ChunkCap::mode2`) is FORCED, not probed. It is false on a device that granted only
            // 48 color-attachment bytes, and this view is mode 2 — so on such a machine the
            // mode-2 sizing arithmetic would never be reached and the check would pass without
            // testing it. `build_params` computes a dispatch rather than issuing one, so
            // forcing the capability gates the arithmetic without needing the hardware.
            //
            // THE INVARIANT: a settled chunked pass stays inside ONE dispatch budget
            // (`tdr_steps`), never the multi-tile allowance. Sizing a pass from the allowance
            // dispatched single passes worth sixteen budgets and lost a device
            // (crash-1787158916-0, 9.600e11-step passes against a 6.000e10 budget).
            //
            // ⚠ANTI-VACUITY: the run must actually have been chunk-governed, and the ladder
            // must actually have MOVED — a walk pinned at the 256 floor would satisfy the
            // budget bound trivially while testing none of the growth this exists to cover.
            let saved_chunk = self.perf.actuators;
            let saved_method = self.coloring.color_method;
            self.perf.actuators = Some(crate::render::Actuators::new(true, true, self.perf.ts_supported, 0));
            // Aux colorings are out of chunk scope by design; pin a non-aux method so the case
            // exercises the path regardless of what the loaded session left selected.
            self.coloring.color_method = crate::ColorMethod::Smooth;
            self.perf.chunk_sig = [crate::render::WalkSig::NONE; 2];
            self.perf.chunk_cursor = [0, 0];
            self.perf.chunk_bands = [[0; crate::tunables::CHUNK_BANDS], [0; crate::tunables::CHUNK_BANDS]];
            self.perf.chunk_inflight = [None, None];
            self.perf.chunk_pass_dt = [0.0, 0.0];
            self.perf.tile_state = [None, None];
            self.perf.tile_pending = [false, false];
            let mut governed_frames = 0u32;
            let mut worst_pass_steps = 0u64;
            let mut biggest_step = 0u32;
            for _ in 0..24 {
                self.perf.fe_budget = [FIELD_BUDGET, FIELD_BUDGET];
                self.perf.fe_budget_ok = [true, true];
                let before = self.perf.chunk_cursor[0];
                let _ = deep_build(self, DEEP_ITER);
                if self.perf.chunk_governed[0] {
                    governed_frames += 1;
                    worst_pass_steps = worst_pass_steps.max(self.perf.fe_steps_last[0]);
                    // A step-bounded walk (`WALK_STEPS`) grows its step cap where a window walk
                    // grows its windows; its pass's work is `fe_steps_last` either way.
                    let grew = match self.perf.chunk_step_cap_now[0] {
                        0 => self.perf.chunk_cursor[0].saturating_sub(before),
                        cap => cap,
                    };
                    biggest_step = biggest_step.max(grew);
                }
            }
            let within_one_budget = worst_pass_steps <= FIELD_BUDGET;
            push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                category: "Live budget",
                name: "a growing chunk band license never outgrows one dispatch budget".into(),
                params: format!(
                    "{}×{} panel, {DEEP_ITER} iter @1.3e30×, converged budget {:.3e},                          24 settled frames, the mode-2 walk forced",
                    DEEP[0], DEEP[1], FIELD_BUDGET as f64
                ),
                result: format!(
                    "{governed_frames}/24 frames chunk-governed, license grew to {biggest_step}                          iters, worst pass {:.3e} steps ({:.2}× budget)",
                    worst_pass_steps as f64,
                    worst_pass_steps as f64 / FIELD_BUDGET as f64
                ),
                threshold: "governed, ladder (window or step cap) moved past the 256 floor, every pass ≤ one budget",
                pass: deep_ref && governed_frames > 0 && biggest_step > 256 && within_one_budget,
            });
            if governed_frames == 0 || biggest_step <= 256 {
                eprintln!(
                    "[selftest] live chunk sizing: governed={governed_frames}/24, largest                          window={biggest_step} — the check above tested less than it claims.                          Either `chunk_over` is unreachable here or the band ledger never left its                          floor; fix the setup rather than the threshold."
                );
            }
            self.coloring.color_method = saved_method;
            self.perf.actuators = saved_chunk;

            // ---- one chunked pass = ONE dispatch budget, even with the tile allowance up ----
            // ⭐Field device loss 2026-08-19 17:01 UTC (crash-1787158916-0, RTX 3080,
            // beta.106, 165.7 s uptime: a minibrot interior at an explicit 4,000,000). On a
            // SETTLED frame `tiling` is true, so `tdr_allowed = tdr_steps × max_tiles` — and
            // the chunk step was sized from that ALLOWANCE, submitting single passes worth
            // exactly SIXTEEN dispatch budgets (the log's ratios: 9.600e11 vs 6.000e10,
            // 5.070e11 vs 3.169e10, 2.224e11 vs 1.390e10 — 16.0× each; measured 1136 ms and
            // 912 ms lethal-band frames, and the emergency retreat could not help because the
            // NEXT pass was again 16× the retreated budget). The allowance exists for TILES —
            // many bounded dispatches per frame-equivalent; a chunk pass is ONE submission and
            // must be sized from ONE budget. `bla_skip` collapsing to 0 at the minibrot
            // interior made nominal cost real cost at exactly the wrong moment — the regime
            // iteration chunking exists for, met with a 16× dispatch.
            {
                self.perf.chunk_sig[0] = crate::render::WalkSig::NONE;
                self.perf.chunk_cursor = [0, 0];
                self.perf.chunk_idx = [0, 0];
                self.perf.tile_state = [None, None];
                self.perf.tile_pending = [false, false];
                // The bound under test: what ONE dispatch may cost on this frame — the
                // injected converged budget through the same clamps `build_params` applies
                // (explicit ask ⇒ the explicit ceiling).
                let budget_now =
                    crate::render::budget_base(FIELD_BUDGET, self.perf.bootstrap_steps(0))
                        .min(crate::tunables::cost().explicit_steps_ceil);
                // Several frames, worst pass: `tiling` (and with it the ×16 allowance) only
                // engages once the settle grid has ARMED under a stable key, which takes a
                // frame or two — the field session had been settled for minutes. A one-frame
                // harness measures the pre-arm state and passes vacuously.
                let mut disp: Option<u64> = None;
                for _ in 0..8 {
                    self.perf.fe_budget = [FIELD_BUDGET, FIELD_BUDGET];
                    // ok=FALSE, deliberately: the field session's budget was CLIMBING (a
                    // reference-install derate plus a timestamp outage kept it unconverged),
                    // which pins the allowance at exactly TDR_MAX_TILES — the log's 16.0×
                    // ratios are this state's fingerprint. A CONVERGED allowance covers the
                    // whole need and un-chunks the frame (tiles bound it instead), so the
                    // climbing state is the only one where the chunk step can meet the
                    // allowance at all.
                    self.perf.fe_budget_ok = [false, false];
                    self.perf.frame_idx += 1;
                    let center_bf =
                        [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
                    let center = self.viewport.center_f64();
                    let span = self.viewport.complex_span_fe();
                    let mag = self.viewport.magnification();
                    let l2 = self.viewport.log2_magnification();
                    let pr = self.build_params(
                        center_bf, center, span, mag, l2, self.fractal, false, DEEP_ITER,
                        false, 1, DEEP, 0, None,
                    );
                    // Real work past the SA seed (see the FIRST-dispatch check): [0, sa_skip)
                    // is a free O(1)/pixel seed, so the pass costs `e - max(s, sa_skip)` loops.
                    // A step-bounded pass costs at most its cap a pixel (the FIRST-dispatch check).
                    let d = pr.chunk_range.map(|[s, e]| {
                        (pr.resolution[0] as u64)
                            * (pr.resolution[1] as u64)
                            * (pr.ss as u64).pow(2)
                            * u64::from(if pr.step_cap > 0 { pr.step_cap } else { e.saturating_sub(s.max(pr.sa_skip)).max(1) })
                    });
                    disp = disp.max(d);
                }
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Live budget",
                    name: "a settled chunked pass stays inside ONE dispatch budget".into(),
                    params: format!(
                        "{}×{} panel, {DEEP_ITER} iter @1.3e30×, allowance up, budget {:.3e} CLIMBING",
                        DEEP[0], DEEP[1], budget_now as f64
                    ),
                    result: match disp {
                        Some(d) => format!(
                            "chunk pass = {:.3e} nominal ({:.2}× budget)",
                            d as f64,
                            d as f64 / budget_now as f64
                        ),
                        None => "frame did not chunk".into(),
                    },
                    threshold: "chunked, and ≤ 1× the single-dispatch budget",
                    pass: deep_ref && disp.is_some_and(|d| d <= budget_now),
                });
            }

            // ---- a STALE budget chunks inside the admission, and recovers (W2 gate 2) ----
            // ⭐design/live-render-robustness.md §7.2, gate 2: the case the two checks above do
            // not touch — a budget LEARNED large that has gone stale (measurement arrived, then
            // stopped: the 2026-09-21 shape). Drive `build_params` with the converged budget,
            // then with no reading reaching it while passes keep going out, then with readings
            // again. RED: a dispatch goes out over the admission while the budget is
            // unconfident (B4 says chunk at the opening guess, whatever the budget says), or
            // the admission is still bound below the learned size once readings resume (a
            // latch), or the passes never grow back past the stale admission.
            // ⚠ANTI-VACUITY: the stale leg must actually reach `budget_confident == false`
            // with dispatches going out, and the confident leg must actually chunk, or the
            // check says nothing about the reaction it exists for.
            {
                let saved_chunk = self.perf.actuators;
                let saved_method = self.coloring.color_method;
                self.perf.actuators = Some(crate::render::Actuators::new(true, true, self.perf.ts_supported, 0));
                self.coloring.color_method = crate::ColorMethod::Smooth;
                self.perf.chunk_sig = [crate::render::WalkSig::NONE; 2];
                self.perf.chunk_cursor = [0, 0];
                self.perf.chunk_idx = [0, 0];
                self.perf.chunk_inflight = [None, None];
                self.perf.chunk_pass_dt = [0.0, 0.0];
                self.perf.chunk_bands =
                    [[0; crate::tunables::CHUNK_BANDS], [0; crate::tunables::CHUNK_BANDS]];
                self.perf.tile_state = [None, None];
                self.perf.tile_pending = [false, false];
                // One frame: the converged budget re-injected; `fed` = a reading reached it.
                // Returns (dispatched, confident, admitted, bound, chunked, steps out, one
                // iteration of the frame).
                let step = |app: &mut Self, fed: bool| {
                    app.perf.fe_budget = [FIELD_BUDGET, FIELD_BUDGET];
                    app.perf.fe_budget_ok = [true, true];
                    app.perf.frame_idx += 1;
                    if fed {
                        app.perf.fed_frame = [app.perf.frame_idx; 2];
                    }
                    let center_bf = [app.viewport.center_x.clone(), app.viewport.center_y.clone()];
                    let center = app.viewport.center_f64();
                    let span = app.viewport.complex_span_fe();
                    let mag = app.viewport.magnification();
                    let l2 = app.viewport.log2_magnification();
                    let pr = app.build_params(
                        center_bf, center, span, mag, l2, app.fractal, false, DEEP_ITER, false, 1,
                        DEEP, 0, None,
                    );
                    let per_iter = (pr.resolution[0] as u64)
                        * (pr.resolution[1] as u64)
                        * (pr.ss as u64).pow(2);
                    // Real work past the SA seed, as in the check above.
                    let out = match (pr.chunk_range, pr.tile) {
                        (Some(_), _) if pr.step_cap > 0 => per_iter * u64::from(pr.step_cap),
                        (Some([s, e]), _) => per_iter * (e.saturating_sub(s.max(pr.sa_skip)).max(1) as u64),
                        (None, Some(r)) => crate::render::tile_steps(r, pr.ss, DEEP_ITER),
                        (None, None) => per_iter * DEEP_ITER as u64,
                    };
                    let (admitted, bound, confident) = app.perf.admission[0];
                    let dispatched = app.perf.fe_dispatch_frame[0] == app.perf.frame_idx;
                    (dispatched, confident, admitted, bound, pr.chunk_range.is_some(), out, per_iter)
                };
                let mut chunked_while_fed = 0u32;
                let mut fed_max = 0u64;
                for _ in 0..24 {
                    let (d, _, _, _, chunked, out, _) = step(self, true);
                    if d && chunked {
                        chunked_while_fed += 1;
                        fed_max = fed_max.max(out);
                    }
                }
                let (mut stale_dispatches, mut stale_over, mut stale_adm, mut worst) = (0u32, 0u32, 0u64, 0.0f64);
                for _ in 0..40 {
                    let (d, confident, admitted, _, _, out, per_iter) = step(self, false);
                    if d && !confident {
                        stale_dispatches += 1;
                        stale_adm = admitted;
                        // A pass cannot be smaller than one iteration of the frame.
                        let bound = admitted.max(per_iter);
                        worst = worst.max(out as f64 / bound as f64);
                        if out > bound {
                            stale_over += 1;
                        }
                    }
                }
                let (mut back_learned, mut grown) = (false, 0u64);
                for _ in 0..24 {
                    let (d, confident, _, bound, _, out, _) = step(self, true);
                    back_learned = confident && bound != crate::render::AdmitBound::Unconfident;
                    if d {
                        grown = grown.max(out);
                    }
                }
                let recovered = back_learned && grown > stale_adm.saturating_mul(4);
                push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
                    category: "Live budget",
                    name: "a STALE budget chunks inside the admission, and recovers".into(),
                    params: format!(
                        "{}×{} panel, {DEEP_ITER} iter @1.3e30×, converged budget {:.3e}: 24 frames fed, \
                             40 with no reading, 24 fed again",
                        DEEP[0], DEEP[1], FIELD_BUDGET as f64
                    ),
                    result: format!(
                        "fed: {chunked_while_fed} chunked passes (largest {:.3e}); stale: \
                             {stale_dispatches} unconfident dispatches, admission {:.3e}, {stale_over} \
                             over it (worst {worst:.2}×); fed again: admission back={back_learned}, \
                             largest pass {:.3e}",
                        fed_max as f64, stale_adm as f64, grown as f64
                    ),
                    threshold: "the fed leg chunks; the stale leg reaches unconfident with passes going \
                                    out, none over the admission; fed again, the admission is the learned \
                                    size and passes grow past 4× the stale one",
                    pass: deep_ref
                        && chunked_while_fed > 0
                        && stale_dispatches > 0
                        && stale_over == 0
                        && recovered,
                });
                self.coloring.color_method = saved_method;
                self.perf.actuators = saved_chunk;
            }
            self.viewport.set_size(PANEL[0] as f64, PANEL[1] as f64);
            self.perf.fe_budget = [0, 0];
            self.perf.fe_budget_ok = [false, false];
            self.perf.tile_state = [None, None];
        }

        // ✅A1's user-visible half, end to end: an EXPLICIT count must reach the shader
        // params verbatim. Direct mode at a shallow view so no reference/pixel-clamp can
        // confound the reading — the only thing between the Iterations box and the GPU here
        // is the budget formula this pins. (Before beta.53: 10,000,000 in, ~2,800 out.)
        self.render_cfg.max_iter = 10_000_000;
        self.viewport.set_center_log2mag(
            fractadyne_core::parse_bf("-0.5").unwrap(),
            fractadyne_core::parse_bf("0.0").unwrap(),
            (10.0f64).log2(),
        );
        let pr = {
            let center_bf = [self.viewport.center_x.clone(), self.viewport.center_y.clone()];
            let center = self.viewport.center_f64();
            let span = self.viewport.complex_span_fe();
            let mag = self.viewport.magnification();
            let l2 = self.viewport.log2_magnification();
            self.build_params(
                center_bf, center, span, mag, l2, self.fractal, false, 10_000_000, false, 1,
                PANEL, 0, None,
            )
        };
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Live budget",
            name: "explicit iteration count honoured verbatim".into(),
            params: "auto off, 10,000,000 iterations, direct mode @10×".into(),
            result: format!("params.max_iter = {}", pr.max_iter),
            threshold: "== 10,000,000",
            pass: pr.max_iter == 10_000_000,
        });

        self.live_res_ceiling_check(suite, 55);
        self.live_res_ceiling_check(suite, 700);
        self.live_res_mosaic_check(suite);
        self.render_cfg.max_iter = saved_iter;
        self.render_cfg.auto_iter = saved_auto;
        self.render_cfg.aa = saved_aa;
        self.allow_tiled_settle = false;
        self.perf.tile_state = [None, None];
    }

    /// ⭐…nor may an allowance that waits for a budget no reading can finish (the maintainer's session,
    /// 2026-12-25: a settled view drawn at 54% of its panel for good). The dispatch ceiling held its
    /// passes to a quarter of the budget it had learned; a pass that small prices nothing against that
    /// budget, so the budget never read as converged, and the view kept the 16 tiles of one still
    /// climbing. (`render::pass_size_final`.)
    ///
    /// `need`: how many tiles the panel's own size takes. Past 512 it also asks that passes this much
    /// smaller than the budget may be more than full-size ones (`render::settle::tile_limit`).
    ///
    /// The budget is injected each frame, as in the check above, NOT converged. The coloring accumulates a
    /// statistic, so tiles are the view's only way to its full size, and builds no shaders of its own.
    fn live_res_ceiling_check(&mut self, suite: &mut Suite, need: u64) {
        const PANEL: [u32; 2] = [4583, 2060];
        let method = std::mem::replace(&mut self.coloring.color_method, crate::ColorMethod::Stripe);
        self.viewport.set_size(PANEL[0] as f64, PANEL[1] as f64);
        self.viewport.set_center_log2mag(
            fractadyne_core::parse_bf(SX).unwrap(),
            fractadyne_core::parse_bf(SY).unwrap(),
            (1.0e9f64).log2(),
        );
        let px = u64::from(PANEL[0]) * u64::from(PANEL[1]);
        let mode = self.live_render_mode(self.fractal, false, self.viewport.magnification());
        // The most one pass may carry here: the card's ceiling, or an explicit count's.
        let pass = crate::calibration::capped(
            crate::tunables::cost().explicit_steps_ceil,
            crate::calibration::ceiling_for(mode, self.fractal, px),
        );
        let iter = (need * pass / px) as u32;
        let learned = 4 * pass;
        self.render_cfg.max_iter = iter;
        self.ref_cache[0].ref_pt = None;
        self.perf.tile_state = [None, None];
        self.perf.tile_pending = [false, false];
        let mut best = 0;
        let mut tiles = 0;
        let mut settled = 0;
        while settled < 40 {
            self.perf.frame_idx += 1;
            self.perf.fed_frame = [self.perf.frame_idx; 2];
            self.perf.fe_budget = [learned; 2];
            self.perf.fe_budget_ok = [false; 2];
            let vp = &self.viewport;
            let (center_bf, center) = ([vp.center_x.clone(), vp.center_y.clone()], vp.center_f64());
            let (span, mag, l2) = (vp.complex_span_fe(), vp.magnification(), vp.log2_magnification());
            let p = self.build_params(
                center_bf, center, span, mag, l2, self.fractal, false, iter, false, 1, PANEL, 0, None,
            );
            if self.ref_cache[0].ref_pt.is_none() {
                std::thread::sleep(std::time::Duration::from_millis(10));
                settled += usize::from(self.perf.frame_idx.is_multiple_of(10)); // 4 s, then it is judged as it is
                continue;
            }
            settled += 1;
            best = best.max(p.resolution[0]);
            tiles += u32::from(p.tile.is_some());
        }
        let frac = f64::from(best) / f64::from(PANEL[0]);
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Live budget",
            name: format!("a budget learned past the dispatch ceiling does NOT bind settled resolution ({need} tiles)"),
            params: format!(
                "{}×{} panel, {iter} iter @1e9×, stripes; learned {:.3e}, unconverged, a pass {:.3e}",
                PANEL[0], PANEL[1], learned as f64, pass as f64
            ),
            result: format!("settled width {best}/{} ({:.0}% of panel), {tiles} tiled frames", PANEL[0], frac * 100.0),
            threshold: "≥90% of panel width, in tiles",
            pass: frac >= 0.90 && tiles > 0,
        });
        self.coloring.color_method = method;
        self.perf.tile_state = [None, None];
        self.perf.tile_pending = [false, false];
    }

    /// ⭐…and with "Prefer detail" on, the many tiles of such a view show as they land when the picture
    /// they would be hidden behind is a mosaic, and stay hidden behind a sharp one
    /// (`render::decide::tiles_show_live`). At start-up a picture 36 px across was held for 15.5 s
    /// (2026-12-25). Runs on the view the check above left, reference and all.
    fn live_res_mosaic_check(&mut self, suite: &mut Suite) {
        const PANEL: [u32; 2] = [4583, 2060];
        let method = std::mem::replace(&mut self.coloring.color_method, crate::ColorMethod::Stripe);
        let detail = std::mem::replace(&mut self.render_cfg.prefer_detail, true);
        let iter = self.render_cfg.max_iter;
        let px = u64::from(PANEL[0]) * u64::from(PANEL[1]);
        let mode = self.live_render_mode(self.fractal, false, self.viewport.magnification());
        let pass = crate::calibration::capped(
            crate::tunables::cost().explicit_steps_ceil,
            crate::calibration::ceiling_for(mode, self.fractal, px),
        );
        // Frames of the full-size grid that showed the held picture, and that showed the tiles; the
        // width of the frame it draws over, and of what the texture counts as part-way through it.
        let run = |app: &mut Self, live_w: u32| {
            app.perf.tile_state = [None, None];
            app.perf.tile_pending = [false, false];
            app.perf.hold_active = [false, false];
            app.perf.content[0].live_w = live_w;
            app.perf.content[0].live_complete = true;
            let (mut held, mut shown, mut arm) = (0, 0, 0);
            for _ in 0..40 {
                app.perf.frame_idx += 1;
                app.perf.fed_frame = [app.perf.frame_idx; 2];
                app.perf.fe_budget = [4 * pass; 2];
                app.perf.fe_budget_ok = [false; 2];
                let vp = &app.viewport;
                let (center_bf, center) = ([vp.center_x.clone(), vp.center_y.clone()], vp.center_f64());
                let (span, mag, l2) = (vp.complex_span_fe(), vp.magnification(), vp.log2_magnification());
                let p = app.build_params(
                    center_bf, center, span, mag, l2, app.fractal, false, iter, false, 1, PANEL, 0, None,
                );
                if p.tile.is_none() {
                    arm = p.resolution[0];
                }
                if p.tile.is_some_and(|t| t[2] > 0) && p.resolution[0] == PANEL[0] {
                    held += u32::from(p.display_hold);
                    shown += u32::from(!p.display_hold);
                }
            }
            (held, shown, arm, app.perf.content[0].live_w)
        };
        let mosaic = run(self, 36);
        // A resize's picture: a point sharper than the frame at rest it is held over.
        let resized = run(self, mosaic.2 + 1);
        let sharp = run(self, PANEL[0]);
        push_check(&mut suite.checks, &mut suite.last_check_t, SelfCheck {
            category: "Live budget",
            name: "a full-size grid's tiles show over a mosaic and stay behind a sharp picture".into(),
            params: format!("{}×{} panel, {iter} iter @1e9×, stripes, prefer detail on", PANEL[0], PANEL[1]),
            result: format!(
                "36 px held: {} frames held, {} shown; {} px over {}: {} held, {} shown; {} px: {} held, {} shown; the unfinished picture counts as {} px",
                mosaic.0, mosaic.1, mosaic.2 + 1, resized.2, resized.0, resized.1, PANEL[0], sharp.0, sharp.1, mosaic.3
            ),
            threshold: "0 held and ≥20 shown, twice; ≥20 held and 0 shown; the width of the frame it draws over",
            pass: mosaic.0 == 0
                && mosaic.1 >= 20
                && resized.0 == 0
                && resized.1 >= 20
                && resized.2 == mosaic.2
                && sharp.0 >= 20
                && sharp.1 == 0
                && mosaic.3 == mosaic.2,
        });
        self.render_cfg.prefer_detail = detail;
        self.coloring.color_method = method;
        self.perf.tile_state = [None, None];
        self.perf.tile_pending = [false, false];
        self.perf.hold_active = [false, false];
    }
}
