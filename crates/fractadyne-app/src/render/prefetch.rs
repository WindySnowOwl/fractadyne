//! Reference prefetching: playback's lookahead collect, install and refill, the interactive prefetch, and the playback hold prefetch.

use super::*;

impl FractadyneApp {
    /// Script-playback reference LOOKAHEAD: a tour knows its whole future camera path, so build the
    /// references the dive is ABOUT to need on otherwise-idle cores while the current one serves the
    /// view. A small QUEUE of slots covers the next `PREFETCH_SLOTS × PREFETCH_OCT` octaves
    /// concurrently, so even the fastest dive phase always has the next reference finished before it
    /// arrives. Each pump: (1) collect finished builds, (2) install the one whose depth-validity
    /// window the dive has reached (the same `0.85..1.1` BLA-lag window `build_params` steers by, so
    /// it reads as freshly built), (3) top the queue back up, each new slot `PREFETCH_OCT` octaves
    /// past the deepest queued target, built exactly as `build_params` would build it there.
    ///
    /// Purely ADDITIVE to the reactive rebuild path: a build that misses its window (or a tour that
    /// pans/changes fractal) is simply dropped and the reactive path covers it as before. Cleared on
    /// tour start/end and `invalidate_refs` so a stale prefetch can never install.
    pub(crate) fn playback_ref_prefetch(&mut self, pb: &crate::scripting::Playback, e: f64) {
        // ⭐DIAGNOSTIC: `FRACTADYNE_NO_PREFETCH=1` turns both tour prefetchers off, leaving the
        // REACTIVE rebuild path alone to serve every frame — which is exactly the situation of a
        // user parked at a deep view in the GUI, where no script says where the camera is going.
        // The e72 defect (TODO.md) hides behind the prefetch: a hold whose reference lands short
        // is rescued by the prefetch install, so the livetest verdict is a race and flips on any
        // recompile. With this set, the tour measures the reactive path and nothing else.
        if no_prefetch() {
            return;
        }
        let traj = Trajectory::Playback { pb, e };
        let cur_l2 = traj.l2_at(0.0);
        self.lookahead_collect_install(cur_l2);
        // The upcoming HOLD's full-ask reference (the queue above deliberately builds with the
        // short motion cap — see `playback_hold_prefetch` for why holds need their own build).
        self.playback_hold_prefetch(pb, e);
        self.lookahead_refill(&traj, cur_l2, PREFETCH_SLOTS);
    }

    /// Lookahead steps (1)+(2): collect finished builds and install the one the dive has arrived
    /// at. Shared by the tour and interactive pumps — the queue does not care who filled it.
    fn lookahead_collect_install(&mut self, cur_l2: f64) {
        // 1) Collect finished builds into their slots.
        for slot in &mut self.ref_prefetch {
            if let Some(rx) = slot.rx.take() {
                match rx.try_recv() {
                    Ok(res) => slot.ready = Some(res),
                    Err(std::sync::mpsc::TryRecvError::Empty) => slot.rx = Some(rx),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {} // worker died → culled
                }
            }
        }
        // 2) Install the deepest READY slot the dive has already ARRIVED AT; HOLD every slot it
        //    hasn't reached yet; drop the ones the install supersedes, and dead workers.
        //
        // The clock is the slot's own `target_l2` against the script's current depth. Through
        // beta.37 it was the slot's BLA `dc_max` against the view's — an indirect measure of the
        // same thing, read with the SIGN BACKWARDS. That lag GROWS as the dive descends (a tree
        // built for a target Δ octaves ahead starts at `1 − Δ` and rises one per octave), so
        // `lag < 0.86` meant "not there yet"; the code took it for "window missed" and CULLED. Any
        // time a build finished faster than the dive covered `PREFETCH_OCT`, every result was
        // discarded the moment it landed and the queue instantly rebuilt the same six targets.
        // Field-measured at a short-escaping reference where builds cost <1 ms: **~400 reference
        // builds a second, six threads per frame, ~92 000 in a single 230 s playback.** Comparing
        // depths directly removes the trap and also covers slots with no BLA at all, which the lag
        // form could not time (`NEG_INFINITY`) and therefore also spun on.
        self.ref_prefetch.retain(|slot| slot.rx.is_some() || slot.ready.is_some());
        let queued: Vec<(f64, bool)> =
            self.ref_prefetch.iter().map(|s| (s.target_l2, s.ready.is_some())).collect();
        let mut install: Option<RecomputeResult> = None;
        if let Some(i) = prefetch_reached(cur_l2, &queued) {
            let target = self.ref_prefetch[i].target_l2;
            install = self.ref_prefetch[i].ready.take();
            // Everything at or above this depth is superseded — including still-building slots,
            // whose result would land for a depth the dive has left.
            for slot in self.ref_prefetch.iter().filter(|s| s.target_l2 <= target) {
                if let Some(r) = &slot.ready {
                    bl::emit(0, bl::Kind::RefDropped, r.blinken.0, r.blinken.1, 0.0);
                }
            }
            self.ref_prefetch.retain(|s| s.target_l2 > target);
        }
        if let Some(res) = install {
            if res.prec >= self.viewport.precision {
                if crate::diag::trace_on("ref") {
                    crate::diag::trace(
                        "ref",
                        format!("lookahead install: len={} prec={}", res.orbit_len, res.prec),
                    );
                }
                self.perf.lookahead_installs += 1;
                self.install_recompute(0, res); // seamless swap — no reactive stall
            }
        }
    }

    /// Lookahead step (3): top the queue back up along `traj`, each new slot `PREFETCH_OCT`
    /// octaves past the deepest queued target, up to `slots` slots — priced exactly as
    /// `build_params` will price the frame when the dive gets there.
    fn lookahead_refill(&mut self, traj: &Trajectory, cur_l2: f64, slots: usize) {
        // 3) Top the queue back up (single main view only; a future fractal/julia/dual switch
        //    means a prefetched reference wouldn't match — stop at those segments).
        if self.dual || self.julia_mode {
            return;
        }
        // Only while the tour is actually DIVING. On a hold, a pan, or a back-out there is nothing
        // to prepare — and the queue's housekeeping below is keyed off the CURRENT depth, so as
        // `cur_l2` falls, `max_ahead` sweeps down through the queued targets and culls them, the
        // refill rebuilds the same set for the next chapter's dive, and the pair spins. Measured on
        // the grand tour's back-out chapters: **214 lookahead builds in one second, none installed.**
        // The tour still reaches those depths later; the lookahead re-queues them when it resumes
        // descending, and the reactive path covers everything in between as it always has.
        if traj.l2_at(DIVE_PROBE_S) <= cur_l2 {
            return;
        }
        // Hard backstop on the spawn rate, independent of any reasoning about the queue. Three
        // separate spins have now been traced to this loop; a bound that does not depend on getting
        // the logic right is worth the one line. Legitimate lookahead is one build per install
        // (~2 installs/octave, ~10 octaves/s at the fastest dive phase).
        if self.perf.prefetch_count >= crate::PREFETCH_BUILDS_PER_S {
            return;
        }
        // Cull overshot slots: a slot targeting far past the queue's span can only exist if the
        // tour was re-timed or a target overshot — it would sit "held" for minutes, wasting its
        // queue position while the reactive path fills the gap (exactly the beta.9 field failure:
        // coarse probe steps on an easing tour built slots +46…+293 octaves ahead).
        let max_ahead = cur_l2 + PREFETCH_OCT * (slots as f64 + 1.0) + 1.0;
        self.ref_prefetch.retain(|s| s.target_l2 <= max_ahead);
        while self.ref_prefetch.len() < slots
            && self.ref_prefetch.iter().filter(|s| s.rx.is_some()).count() < PREFETCH_MAX_INFLIGHT
        {
            // Next target: PREFETCH_OCT octaves past the deepest queued target (or the current
            // depth). Find the first script time that reaches it — a coarse scan for a bracket,
            // then BISECTION to the crossing (samples are cheap keyframe interpolation), so the
            // built target sits AT next_l2 rather than wherever a coarse probe step lands (on an
            // easing tour those overshoot by orders of magnitude → far-future dead slots). No
            // bracket ⇒ the tour is slow/at rest/zooming out — nothing to prefetch.
            let deepest = self
                .ref_prefetch
                .iter()
                .map(|s| s.target_l2)
                .fold(cur_l2, f64::max);
            let next_l2 = deepest + PREFETCH_OCT;
            let reaches = |tau: f64| traj.l2_at(tau) >= next_l2;
            let (mut lo, mut hi) = (0.0_f64, f64::NAN);
            for tau in [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0] {
                if reaches(tau) {
                    hi = tau;
                    break;
                }
                lo = tau;
            }
            if !hi.is_finite() {
                break;
            }
            for _ in 0..24 {
                let mid = 0.5 * (lo + hi);
                if reaches(mid) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            let s = traj.at(hi);
            if s.fractal != self.fractal || s.julia || s.dual || s.l2 > traj.horizon_l2() {
                break;
            }
            // Build the FUTURE frame's recompute inputs exactly as `build_params` will when the
            // dive gets there (same precision/iter/caps/BLA dc_max), so the installed result is
            // indistinguishable from a reactive rebuild at that depth.
            let target_l2 = s.l2;
            let mut vp =
                fractadyne_core::Viewport::new(self.viewport.width_px, self.viewport.height_px);
            vp.set_center_log2mag(s.cx, s.cy, target_l2);
            let mag = vp.magnification();
            let mode = self.live_render_mode(self.fractal, false, mag);
            if mode.is_direct() {
                break; // shallow frames rebuild in microseconds — nothing to prefetch
            }
            let l2 = vp.log2_magnification();
            let precision = fractadyne_core::precision_for_octaves(l2.max(0.0).ceil() as u64);
            let eff_iter = if self.render_cfg.auto_iter {
                vp.recommended_max_iter(self.render_cfg.max_iter)
            } else {
                self.render_cfg.max_iter
            };
            let gpu_iter = eff_iter.min(crate::MAX_ITER_LIMIT).min(crate::zoom_iter_cap(l2).max(256));
            let ref_build_iter = gpu_iter.saturating_add(32 * 256).min(crate::MAX_ITER_LIMIT);
            let span = vp.complex_span_fe();
            let scale = vp.gpu_scale();
            let (span_mantissa, delta_exp) = (scale.span_mantissa, scale.delta_exp);
            let bla_will_build = self.bla_eligible(mode, false);
            let do_sa = self.fractal.caps().series_approximation
                && !self.coloring.orbit_stats(mode).blocks_iter_skip()
                && self.render_cfg.series_approx
                && !bla_will_build;
            // Hand the worker the cached orbit for extend/as-is reuse — `try_reuse_reference`
            // re-validates drift/precision against the FUTURE frame and falls back to a fresh pick.
            let vc = &self.ref_cache[0];
            let reuse = match (vc.ref_pt.clone(), vc.orbit_tail.clone()) {
                (Some(point), Some(tail)) if !vc.orbit.is_empty() => Some(ReuseRef {
                    point,
                    prefix: vc.orbit.clone(),
                    tail,
                    prec: vc.orbit_prec,
                }),
                _ => None,
            };
            let bid = bl::next_build_id();
            let inputs = RecomputeInputs {
                origin: "lookahead",
                blinken: (bl::RefRole::Ahead as u32, bid),
                center_bf: [vp.center_x.clone(), vp.center_y.clone()],
                span,
                span_mantissa,
                delta_exp,
                gpu_iter: ref_build_iter,
                // Playback prefetch is by definition mid-motion: keep the short cap so lookahead
                // builds stay cheap and the queue keeps pace with the dive (`live_orbit_cap`'s
                // settled extension happens on the main build once the dive pauses) — but never
                // BELOW the orbit this build would replace on install, or a lookahead whose reuse
                // is refused truncates the live reference (see `live_orbit_cap`).
                orbit_len_cap: live_orbit_cap(true, ref_build_iter, self.ref_cache[0].orbit_len),
                precision,
                julia: false,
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
                spawn_orbit_id: self.ref_cache[0].orbit_id,
                nucleus: nucleus_pick_live_enabled(),
            };
            let (tx, rx) = std::sync::mpsc::channel();
            spawn_named("fd-ref-lookahead", move || {
                fractadyne_core::worker_priority::enter_background();
                let _busy = crate::blinken::registry::busy(crate::blinken::registry::Role::Reference);
                let origin = inputs.origin;
                let tag = inputs.blinken;
                let res = recompute_worker(inputs);
                let cost = res.ref_ms + res.series_ms + res.bla_ms;
                if tx.send(res).is_err() {
                    refwaste_log(origin, "DROPPED-prefetch", cost);
                    bl::emit(0, bl::Kind::RefDropped, tag.0, tag.1, 0.0);
                }
            });
            bl::emit(0, bl::Kind::RefLaunch, bl::RefRole::Ahead as u32, bid, target_l2 as f32);
            self.perf.build_count += 1;
            self.perf.prefetch_count += 1;
            self.ref_prefetch.push(RefPrefetchSlot { rx: Some(rx), ready: None, target_l2 });
        }
    }

    /// The INTERACTIVE counterpart of `playback_ref_prefetch`: a hold-Space glide or the autopilot
    /// has no script, but its camera path is closed-form ([`Glide`]), so the same lookahead queue
    /// can build the references the dive is about to need — sized by the zoom-rate slider
    /// (`prefetch_slots_for`). Called once per frame from `update()` BEFORE the draw, so an arrived
    /// slot installs before `build_params` decides whether to rebuild; and by `--divetest`'s glide
    /// mode. `oracle` is `None` whenever nothing predictable is happening, which also CANCELS: the
    /// queue is dropped (in-flight workers finish and are discarded) the first frame the guard
    /// fails — a glide-out coming to rest, a Shift reversal, the autopilot stopping. A running tour
    /// owns the queue; the interactive pump stands aside while one plays.
    pub(crate) fn interactive_ref_prefetch_with(&mut self, oracle: Option<Glide>) {
        let tour_playing = self.playback.is_some();
        let oracle = if tour_playing || self.dual || self.julia_mode || no_prefetch() {
            None
        } else {
            oracle
        };
        let Some(g) = oracle else {
            if self.ref_prefetch_interactive {
                self.ref_prefetch_interactive = false;
                // A tour that started mid-glide owns the queue now (it cleared and refilled it
                // in `advance_playback_core`, before this pump ran) — drop only OUR queue.
                if !tour_playing {
                    self.ref_prefetch.clear();
                }
            }
            return;
        };
        self.ref_prefetch_interactive = true;
        let cur_l2 = self.viewport.log2_magnification();
        self.lookahead_collect_install(cur_l2);
        let slots = prefetch_slots_for(g.oct_per_s());
        self.lookahead_refill(&Trajectory::Glide(g), cur_l2, slots);
    }

    /// The glide the GUI is performing, if any: the hold-Space zoom about the cursor (`target_v` =
    /// the velocity the key is easing toward this frame, 0 once released) or the autopilot's
    /// smooth phase about its goal. `ppp` = egui pixels-per-point (the cursor is in points,
    /// the viewport in device pixels). `None` = nothing to predict (idle, zooming out, autopilot
    /// stepping past `AUTOPILOT_SMOOTH_LOG2`).
    pub(crate) fn interactive_glide_oracle(&self, target_v: f64, ppp: f64) -> Option<Glide> {
        let rate = crate::ZOOM_RATE * self.render_cfg.zoom_rate as f64;
        let (w, h) = (self.viewport.width_px, self.viewport.height_px);
        let (px, py, v0, target_v, horizon_l2) = if self.autopilot.active {
            if self.autopilot.stepping {
                return None;
            }
            // Anchor on the GOAL — the fractal point the dive converges on (the aim eases onto it
            // and the centering pan brings it to the middle), easing from the current speed to the
            // full rate. The real dive eases more slowly and slows through a turn, so it reaches
            // each predicted depth LATER: a prefetch that is early is the safe side (see `Glide`).
            let (tx, ty) = self.autopilot.goal.unwrap_or(self.autopilot.aim);
            (tx * w, ty * h, self.autopilot.speed, rate, self.autopilot.dive_log2)
        } else {
            let v0 = self.pointer.zoom_vel;
            // Zooming IN: the key is held inward, or the glide-out after a release still moves.
            let diving = target_v > 0.0 || (target_v == 0.0 && v0 > 1e-3);
            if !diving {
                return None;
            }
            // Same anchor `draw_central` zooms about: the cursor, in panel-local device pixels.
            let (px, py) = match self.pointer.last_cursor {
                Some(c) if self.central_rect_px[2] > 0 => (
                    c.x as f64 * ppp - self.central_rect_px[0] as f64,
                    c.y as f64 * ppp - self.central_rect_px[1] as f64,
                ),
                _ => (w * 0.5, h * 0.5),
            };
            (px, py, v0, target_v, f64::INFINITY)
        };
        let anchor = self.viewport.pixel_to_complex(px.clamp(0.0, w), py.clamp(0.0, h));
        Some(Glide {
            l2: self.viewport.log2_magnification(),
            center: (self.viewport.center_x.clone(), self.viewport.center_y.clone()),
            anchor,
            v0,
            target_v,
            horizon_l2,
            precision: self.viewport.precision,
            fractal: self.fractal,
        })
    }

    /// Build the NEXT HOLD keyframe's reference at the hold's OWN explicit ask, during the glide.
    ///
    /// The ordinary lookahead queue keeps the short motion cap (`live_orbit_cap(true, ..)` =
    /// `LIVE_REF_CAP`) so its stream of 0.5-octave builds stays cheap — correct for the dive, and
    /// exactly wrong for a deep HOLD with a large per-keyframe `max_iter`: the reference
    /// extension a hold needs (2M → 4M ≈ 25–90 s of bignum at deep precision) could not even
    /// START until the camera arrived and `interacting` dropped, so the hold spent its window
    /// clamped at the previous ask. Measured on the grand-tour gauntlet (livetest, 2026-08-13):
    /// hold-e82 showed a 20.6 s-stale reprojection; hold-e94 rendered 100% capped-black at the
    /// stale 2M orbit while its 3.63M reference was still building — and at capture the trace
    /// showed extensions during the approach returning UNCHANGED in ~5 ms (`n >= max_iter`
    /// against the 256k motion cap; the 2M orbit was grandfathered, never growable mid-glide).
    ///
    /// Up to TWO entries, independent of the queue and its in-flight bound — one READY result
    /// waiting for its window while the NEXT hold's build already runs. With a single slot held
    /// until install, each hold's build could not start until the previous hold was served, so
    /// mid-gauntlet holds (every ~20 tour-seconds, asks growing 500k → 1.2M → 2M) got only the
    /// inter-hold gap of lead where the build needs 8–20 s of wall clock — hold-e72 lost that
    /// race on a livetest re-run (captured at the PREVIOUS ask's 508k clamp, 27.6% black). One
    /// build in flight at a time (a bignum build fans out across cores); install inside the hold
    /// window (the destination center may differ from the current view mid-glide, so installing
    /// early would hand the live path an out-of-view reference); a build that misses its window
    /// is orphaned exactly like a missed queue slot.
    fn playback_hold_prefetch(&mut self, pb: &crate::scripting::Playback, e: f64) {
        const LN_2: f64 = std::f64::consts::LN_2;
        // Poll every entry, install the one whose window the clock is inside, drop expired ones.
        let mut entries = std::mem::take(&mut self.hold_prefetch);
        let mut install: Option<RecomputeResult> = None;
        entries.retain_mut(|hp| {
            if let Some(rx) = hp.slot.rx.take() {
                match rx.try_recv() {
                    Ok(res) => hp.slot.ready = Some(res),
                    Err(std::sync::mpsc::TryRecvError::Empty) => hp.slot.rx = Some(rx),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {} // worker died → culled
                }
            }
            if e > hp.until {
                // Window passed unserved — the reactive path at the (already past) hold covered
                // what it could.
                return false;
            }
            if hp.slot.ready.is_some() && e >= hp.at && install.is_none() {
                let res = hp.slot.ready.take().unwrap();
                if crate::diag::trace_on("ref") {
                    crate::diag::trace(
                        "ref",
                        format!(
                            "hold-prefetch install: len={} prec={} (window {:.1}..{:.1}s)",
                            res.orbit_len, res.prec, hp.at, hp.until
                        ),
                    );
                }
                install = Some(res);
                return false;
            }
            hp.slot.ready.is_some() || hp.slot.rx.is_some()
        });
        self.hold_prefetch = entries;
        if let Some(res) = install {
            if res.prec >= self.viewport.precision {
                self.install_recompute(0, res);
            }
        }
        // Spawn the next build: at most 3 entries (up to two READY results waiting for their
        // windows + one building), only one BUILDING at a time, never a duplicate of a hold
        // already covered. Two was one window too tight: the next build could not start until
        // the previous hold INSTALLED, so a deep mid-gauntlet build (e72: ~52 s wall) raced the
        // checkpoint against the oracle renders' all-core reference scoring and lost by seconds
        // — deterministically, twice, at 27.6% black on the full livetest.
        if self.dual
            || self.julia_mode
            || self.hold_prefetch.len() >= 3
            || self.hold_prefetch.iter().any(|h| h.slot.rx.is_some())
        {
            return;
        }
        // The next hold NOT already covered: search past the latest covered window.
        let from = self
            .hold_prefetch
            .iter()
            .map(|h| h.until)
            .fold(e, f64::max);
        let Some((at, until)) = pb.next_hold_after(from) else { return };
        if at - e > HOLD_PREFETCH_LEAD_S {
            return;
        }
        let s = pb.sample((at + 1e-3).min(pb.total));
        if s.fractal != self.fractal || s.julia || s.dual {
            return;
        }
        // Only holds with an EXPLICIT per-keyframe ask past the motion cap need this: auto-iter
        // holds climb via the boost (extensions amortized), and asks under the cap are what the
        // ordinary lookahead already builds.
        let Some(ask) = s.max_iter else { return };
        let ref_build_iter = ask.saturating_add(32 * 256).min(crate::MAX_ITER_LIMIT);
        if ref_build_iter <= crate::LIVE_REF_CAP {
            return;
        }
        // Nothing to gain when the cache already serves the ask (or escaped below it — complete
        // references are final; pixels past the escape rebase). A READY-but-uninstalled entry
        // counts as prospective cache.
        let best_ready = self
            .hold_prefetch
            .iter()
            .filter_map(|h| h.slot.ready.as_ref())
            .max_by_key(|r| r.orbit_len);
        let have_len = best_ready.map(|r| r.orbit_len).unwrap_or(0).max(self.ref_cache[0].orbit_len);
        let vc = &self.ref_cache[0];
        let needed = vc.ref_pt.is_none()
            || (vc.partial && ref_build_iter.min(orbit_len_cap()) > have_len);
        if !needed {
            return;
        }
        let target_l2 = s.logmag / LN_2;
        let mut vp = fractadyne_core::Viewport::new(self.viewport.width_px, self.viewport.height_px);
        vp.set_center_log2mag(s.cx, s.cy, target_l2);
        let mag = vp.magnification();
        let mode = self.live_render_mode(self.fractal, false, mag);
        if mode.is_direct() {
            return;
        }
        let l2 = vp.log2_magnification();
        let precision = fractadyne_core::precision_for_octaves(l2.max(0.0).ceil() as u64);
        let span = vp.complex_span_fe();
        let scale = vp.gpu_scale();
        let (span_mantissa, delta_exp) = (scale.span_mantissa, scale.delta_exp);
        let bla_will_build = self.bla_eligible(mode, false);
        let do_sa = self.fractal.caps().series_approximation
            && !self.coloring.orbit_stats(mode).blocks_iter_skip()
            && self.render_cfg.series_approx
            && !bla_will_build;
        // Seed the extension from the LONGEST orbit available — a ready-but-uninstalled entry
        // beats the cache (e.g. e82's 2M build seeding from e72's ready 1.2M instead of redoing
        // the 508k→1.2M stretch from the installed cache).
        let seed_ready = self
            .hold_prefetch
            .iter()
            .filter_map(|h| h.slot.ready.as_ref())
            .filter(|r| r.orbit_len > vc.orbit_len)
            .max_by_key(|r| r.orbit_len);
        let reuse = if let Some(r) = seed_ready {
            r.orbit_tail.clone().map(|tail| ReuseRef {
                point: r.rp.clone(),
                prefix: r.orbit.clone(),
                tail,
                prec: r.prec,
            })
        } else {
            match (vc.ref_pt.clone(), vc.orbit_tail.clone()) {
                (Some(point), Some(tail)) if !vc.orbit.is_empty() => Some(ReuseRef {
                    point,
                    prefix: vc.orbit.clone(),
                    tail,
                    prec: vc.orbit_prec,
                }),
                _ => None,
            }
        };
        let bid = bl::next_build_id();
        let inputs = RecomputeInputs {
            origin: "hold",
            blinken: (bl::RefRole::Hold as u32, bid),
            center_bf: [vp.center_x.clone(), vp.center_y.clone()],
            span,
            span_mantissa,
            delta_exp,
            gpu_iter: ref_build_iter,
            // SETTLED semantics — the whole point: the hold's ask, not the motion cap.
            orbit_len_cap: live_orbit_cap(false, ref_build_iter, self.ref_cache[0].orbit_len),
            precision,
            julia: false,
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
            spawn_orbit_id: self.ref_cache[0].orbit_id,
            nucleus: nucleus_pick_live_enabled(),
        };
        if crate::diag::trace_on("ref") {
            crate::diag::trace(
                "ref",
                format!(
                    "hold-prefetch spawn: ask={ask} (build {ref_build_iter}) for hold at {at:.1}s \
                     (e={e:.1}, target 2^{target_l2:.0})"
                ),
            );
        }
        let (tx, rx) = std::sync::mpsc::channel();
        spawn_named("fd-ref-hold", move || {
            fractadyne_core::worker_priority::enter_background();
            let _busy = crate::blinken::registry::busy(crate::blinken::registry::Role::Reference);
            let origin = inputs.origin;
            let tag = inputs.blinken;
            let res = recompute_worker(inputs);
            let cost = res.ref_ms + res.series_ms + res.bla_ms;
            if tx.send(res).is_err() {
                refwaste_log(origin, "DROPPED-prefetch", cost);
                if tag.0 != bl::NO_PANEL_ROLE {
                    bl::emit(0, bl::Kind::RefDropped, tag.0, tag.1, 0.0);
                }
            }
        });
        bl::emit(0, bl::Kind::RefLaunch, bl::RefRole::Hold as u32, bid, target_l2 as f32);
        self.perf.build_count += 1;
        self.hold_prefetch.push(HoldPrefetch {
            at,
            until,
            slot: RefPrefetchSlot { rx: Some(rx), ready: None, target_l2 },
        });
    }

    /// Is a hold-prefetch reference still IN FLIGHT for the hold containing tour-time `t`? The
    /// pacer holds the clock at such a hold: an in-flight entry is a live progress signal (its
    /// worker dying culls it on the next poll), so waiting is bounded and the alternative —
    /// walking through the hold and capturing/showing the PREVIOUS ask's clamped render — is the
    /// intermittent hold-e72 livetest failure (27.6% black whenever the ~52 s extension lost its
    /// race against the oracle renders' CPU).
    pub(crate) fn hold_prefetch_pending_for(&self, t: f64) -> bool {
        self.hold_prefetch.iter().any(|h| t >= h.at && t <= h.until)
    }
}
