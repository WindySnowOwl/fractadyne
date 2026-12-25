//! The performance section of the diagnostics window.

use super::*;

impl FractadyneApp {
    /// One readout row: a fixed-width monospace label column, the value, and a tooltip on
    /// both halves. Returns the row so a caller can chain.
    ///
    /// A fixed column rather than an [`egui::Grid`] because the panel is split into
    /// separator-delimited groups, and a Grid sizes its columns per instance: every group
    /// would align internally and disagree with its neighbors - which is precisely what the
    /// hand-counted padding this replaces already did (`ref recompute` sat three characters
    /// past the column the groups above it used, and values alternated between left- and
    /// right-aligned depending on whether the format string carried a width).
    ///
    /// The width is measured from the monospace font rather than hard-coded, so it follows
    /// the UI scale instead of drifting away from it.
    fn metric_row(
        ui: &mut egui::Ui,
        label: &str,
        value: impl Into<egui::RichText>,
        tip: impl Into<egui::WidgetText>,
    ) -> egui::Response {
        /// Longest label is `ref recompute` / `recompute tot` at 13; one space of gap.
        const LABEL_CHARS: f32 = 15.0;
        let inner = ui
            .horizontal(|ui| {
                let font = egui::TextStyle::Monospace.resolve(ui.style());
                let col = ui.fonts(|f| f.glyph_width(&font, ' ')) * LABEL_CHARS;
                let l = ui.monospace(label);
                if l.rect.width() < col {
                    ui.add_space(col - l.rect.width());
                }
                // ⛔**TRUNCATED, never allowed to widen the panel.** A label in a horizontal row does
                // not wrap, so its full width becomes the panel's minimum and egui grows the side
                // panel to fit — shrinking the fractal canvas beside it. These values are LIVE: the
                // timing row switches to "wall clock (timestamps starved)" the moment a Space zoom
                // starts from a settled view (no GPU timings arrived while idle), the panel grew
                // 150 px, the canvas went 1468 → 1318 px mid-zoom, and a resize during motion
                // clears the view to black until the next real frame lands — the "flash on Space"
                // (2026-09-19, captured: one fully black frame at the glide start, 3/3 runs on the
                // pre-change build too). Truncated, the row keeps the panel's width; hovering an
                // elided value shows all of it.
                let v = ui.add(egui::Label::new(value.into().monospace()).truncate());
                l.union(v)
            })
            .inner;
        // On the union of both cells: hovering the LABEL is the natural thing to do when the
        // label is the part you did not understand.
        inner.on_hover_text(tip)
    }

    /// Is anything on a clock — i.e. driven by the passage of frames rather than by a change the
    /// renderer would report? Palette cycling, the orbit racing dot, and the DE-glow / relief
    /// light sweeps and a trap's phase (each at its own Speed, and independent of the palette mode
    /// itself — reading only `palette_anim` here would have called an animating view idle), plus
    /// scripted playback and the autopilot.
    ///
    /// ⚠Playback and the autopilot are listed even though a moving camera re-dispatches every
    /// frame anyway: a tour HOLD sits on a settled view and still has to advance its clock to
    /// reach the next keyframe, which is precisely a state that looks quiescent from the
    /// renderer's side. Naming them here is what keeps a hold from stalling.
    pub(crate) fn on_a_clock(&self) -> bool {
        // One held by Pause all (stage B10) is not: the point of the pause is that it asks for none.
        let running = |a| self.animation_on(a) && !self.animation_held(a);
        use animating::Animation as A;
        // The palette's kind alone, as before B10: Random morphs at any speed the slider allows.
        (self.anim.palette_anim != PaletteAnim::Off && !self.animation_held(A::Palette))
            || running(A::OrbitDot)
            || running(A::Glow)
            || running(A::Light)
            || self.trap_phase_animating()
            || self.playback.is_some()
            || self.autopilot.active
            || self.tour_render.child.is_some()
            || self.zoom_video.child.is_some()
    }

    /// The palette of view `v` is still moving toward its colors: the shown window gliding to the
    /// fed one (`render::norm_glide_step`), the drawn window gliding to a new picture's
    /// (`render::drawn_norm_step`), or a dissolve from another kind of map (`render::palette_fade_step`).
    /// Each advances only when a frame is built, so it asks for the next one: on a view gone still,
    /// a dissolve stalled part-way and the settled picture kept a blend of two palettes (the uitest's
    /// minimap pan read 11.3 and 13.8 against its 9.5 gate, 2026-10-21).
    pub(crate) fn palette_moving(&self, v: usize) -> bool {
        let p = &self.perf;
        p.palette_fade[v].weight() > 0.0
            || p.palette_phase[v].debt() != 0.0
            || p.norm_drawn[v].is_some_and(|d| !d.arrived())
            || (p.norm_shown[v].is_some() && p.norm_shown[v] != p.norm_pal[v])
            // Equalize colors' distribution gliding to the fed one (C6; the trap's own, C6c).
            || { let [fed, shown] = self.eq_dists(v); fed != shown }
            // The statistics' fit gliding to the fed one (`layer_fit`).
            || { let [f0, s0, f1, s1] = self.stat_windows(v); f0 != s0 || f1 != s1 }
            // A linked Julia pane moves with the set's map (C11).
            || (v == 1 && self.julia_linked() && self.palette_moving(0))
    }

    /// Nothing rendering, refining, building or animating in EITHER view — see
    /// [`render::render_quiescent`] for why this is one predicate with two readers.
    pub(crate) fn render_quiescent(&self) -> bool {
        let p = &self.perf;
        let views = [0usize, 1].map(|v| render::ViewActivity {
            tile_pending: p.tile_pending[v],
            chunk_pending: p.chunk_pending[v],
            building: self.view_building(v),
            frames_since_dispatch: p.frame_idx.saturating_sub(p.fe_dispatch_frame[v]),
        });
        // The panel's per-second readouts have finished decaying to zero, so freezing the frame
        // cannot leave a stale rate on screen.
        let rates_clear = p.rate_count == 0
            && p.build_count == 0
            && p.recompute_per_s == 0.0
            && p.builds_per_s == 0.0;
        render::render_quiescent(views, self.on_a_clock(), rates_clear)
    }

    /// Performance diagnostics, rendered into a docked panel section (FPS, CPU/GPU
    /// split, reference-recompute cost, and current render state).
    pub(crate) fn perf_section(&self, ui: &mut egui::Ui) {
        let p = &self.perf;
        let fps = if p.frame_ms > 0.0 { 1000.0 / p.frame_ms } else { 0.0 };
        let gpu_idle = (p.frame_ms - p.cpu_ms).max(0.0);
        let mode = match p.last_mode {
            1 => "direct df32",
            2 => "perturb floatexp",
            _ => "perturb df32",
        };
        // State-aware activity line. The raw repaint cadence (1000/frame_ms) is what a user
        // reads as "FPS", but it only MEANS frames-per-second while frames genuinely render:
        // an idle settled view repaints on the ~1 Hz heartbeat (showing "1.0" while computing
        // nothing), and a long capped refinement shows tile cadence (each frame is 1/Nth of a
        // composite, not a completed frame). So say what the renderer is actually doing:
        //   refining k/N (~m:ss) — a settle grid / chunked progression is composing the frame
        //   building reference   — the bignum orbit is still building (spinner shows too)
        //   idle                 — settled and quiet; no number pretending otherwise
        //   NN.N                 — real frames per second (interaction, animation, motion)
        let mmss = |secs: f64| -> String {
            let s = secs.max(0.0) as u64;
            format!("{}:{:02}", s / 60, s % 60)
        };
        let grid = p.tile_state[0].as_ref().filter(|_| p.tile_pending[0]);
        let line = if self.waiting_for_shaders(0) {
            tr!(startup_shaders_title)
        } else if let Some(g) = grid {
            match g.geo {
                Some((gres, _, side)) => {
                    let total = gres[0].div_ceil(side).max(1) * gres[1].div_ceil(side).max(1);
                    let done = g.next.min(total);
                    let eta = (total.saturating_sub(done)) as f64 * p.frame_ms / 1000.0;
                    tr!(app_perf_refining_tiles, done = done, total = total, eta = mmss(eta))
                }
                None => tr!(app_perf_refining_arming),
            }
        } else if p.chunk_pending[0] {
            let ask = p.chunk_sig[0].ask().max(1);
            let pct = 100.0 * p.chunk_cursor[0].min(ask) as f64 / ask as f64;
            tr!(app_perf_refining_percent, percent = crate::i18n::decimal(pct, 1))
        } else if self.recompute_rx[0].is_some() {
            tr!(app_perf_building_reference)
        } else if self.render_quiescent() {
            // Nothing left that could change the picture — and this is the SAME test that stands
            // the heartbeat down below, so "idle" now means the GPU is idle too, not that the
            // overlay is busy redrawing the word. Note it reads BOTH views: with the second panel
            // still walking its chunks, this falls through to a real framerate.
            tr!(app_perf_idle)
        } else {
            format!("{fps:.1}")
        };
        // Annunciated row: default color and no marker when healthy; amber " !" at a warning
        // and red " !!" in a danger band. The marker is trailing ASCII so a level change never
        // moves the label column, and the glyph+color pair stays legible without color vision.
        // ⚠Thresholds are read from the live tunables / device limits at draw time — never
        // mirrored constants (the profile.rs SETTLE_DELAY 0.35-vs-0.18 drift is the recorded
        // warning about restating a number the code already owns).
        let level_value = |level: u8, text: String| -> egui::RichText {
            match level {
                2 => egui::RichText::new(format!("{text} !!"))
                    .color(egui::Color32::from_rgb(235, 90, 70)),
                1 => egui::RichText::new(format!("{text} !"))
                    .color(egui::Color32::from_rgb(235, 170, 50)),
                _ => egui::RichText::new(text),
            }
        };
        Self::metric_row(ui, &tr!(app_perf_fps), line, tr!(app_perf_fps_hover));
        // ⭐Every number in this section is comma-grouped (`commas` touches only the integer part),
        // and the Julia parameter below is grouped in fives like the status bar's center. Values
        // here swing across orders of magnitude — an idle frame reads tens of thousands of ms, an
        // orbit millions of samples — and ungrouped digits are where a factor of ten gets misread.
        Self::metric_row(
            ui,
            &tr!(app_perf_frame),
            format!("{} ms", commas(&format!("{:.2}", p.frame_ms))),
            tr!(app_perf_frame_hover),
        );
        Self::metric_row(
            ui,
            &tr!(app_perf_cpu),
            format!("{} ms", commas(&format!("{:.2}", p.cpu_ms))),
            tr!(app_perf_cpu_hover),
        );
        Self::metric_row(
            ui,
            &tr!(app_perf_gpu_idle),
            format!("{} ms", commas(&format!("{gpu_idle:.2}"))),
            tr!(app_perf_gpu_idle_hover),
        );
        // The cost controller's measurement source. Wall-clock FALLBACK is the danger state:
        // the budget is pricing frames without GPU timings, which is exactly how both fatal
        // 2026-08-19 sessions ran ~1 s frames with the budget still growing.
        let (timing_lvl, timing_txt) = if p.wall_fallback {
            (2u8, tr!(app_perf_timing_starved))
        } else if p.ts_supported {
            (0, tr!(app_perf_timing_gpu))
        } else {
            (1, tr!(app_perf_timing_no_query))
        };
        Self::metric_row(
            ui,
            &tr!(app_perf_timing),
            level_value(timing_lvl, timing_txt),
            tr!(app_perf_timing_hover),
        );
        ui.separator();
        Self::metric_row(ui, &tr!(app_perf_mode), mode, tr!(app_perf_mode_hover));
        Self::metric_row(
            ui,
            &tr!(app_perf_eff_iter),
            commas(&p.last_eff_iter.to_string()),
            tr!(app_perf_eff_iter_hover),
        );
        Self::metric_row(
            ui,
            &tr!(app_perf_precision),
            format!("{} bit", commas(&p.last_precision.to_string())),
            tr!(app_perf_precision_hover),
        );
        {
            // The device's orbit ceiling (storage-binding limit): past it the live view cannot
            // resolve deeper — the documented ~1e95 depth wall. Announce the approach.
            let cap = crate::render::orbit_len_cap();
            let lvl = if cap != u32::MAX && p.last_orbit_len as u64 * 10 > cap as u64 * 9 {
                2
            } else if cap != u32::MAX && p.last_orbit_len as u64 * 10 > cap as u64 * 7 {
                1
            } else {
                0
            };
            let cap_text =
                if cap == u32::MAX { tr!(app_perf_uncapped) } else { commas(&cap.to_string()) };
            Self::metric_row(
                ui,
                &tr!(app_perf_orbit_len),
                level_value(lvl, commas(&p.last_orbit_len.to_string())),
                tr!(app_perf_orbit_len_hover, cap = cap_text),
            );
        }
        if p.last_sa_skip > 0 {
            Self::metric_row(
                ui,
                &tr!(app_perf_sa_skip),
                commas(&p.last_sa_skip.to_string()),
                tr!(app_perf_sa_skip_hover),
            );
        }
        Self::metric_row(
            ui,
            &tr!(app_perf_aa),
            format!("{}x", self.render_cfg.aa),
            tr!(app_perf_aa_hover),
        );
        Self::metric_row(ui, &tr!(app_perf_dual), format!("{}", self.dual), tr!(app_perf_dual_hover));
        Self::metric_row(
            ui,
            &tr!(app_perf_zoom),
            format!("{}×", fmt_zoom_log2(self.viewport.log2_magnification())),
            tr!(app_perf_zoom_hover),
        );
        // Deep-zoom budget telemetry (D3.5): the measured live iterate + the adaptive step
        // budget it feeds. Only meaningful in floatexp mode (mode 2), where the budget runs.
        if p.last_mode == 2 && p.last_iterate_ms[0] > 0.0 {
            let gsps = p.fe_steps_last[0] as f64 / (p.last_iterate_ms[0] / 1000.0) / 1.0e9;
            ui.separator();
            // The one number every device loss this release cycle shared: measured iterate
            // time creeping toward the ~900 ms lethal band. Amber past the controller's own
            // target, red inside the band.
            let c = crate::tunables::cost();
            let target = if self.render_cfg.auto_iter {
                c.tdr_budget_ms
            } else {
                c.tdr_explicit_budget_ms
            };
            let it_lvl = if p.last_iterate_ms[0] >= c.tdr_lethal_ms {
                2
            } else if p.last_iterate_ms[0] >= target {
                1
            } else {
                0
            };
            Self::metric_row(
                ui,
                &tr!(app_perf_iterate),
                level_value(it_lvl, format!("{} ms (GPU)", commas(&format!("{:.1}", p.last_iterate_ms[0])))),
                tr!(
                    app_perf_iterate_hover,
                    target = crate::i18n::decimal(target, 0),
                    lethal = crate::i18n::decimal(c.tdr_lethal_ms, 0)
                ),
            );
            Self::metric_row(
                ui,
                &tr!(app_perf_steps),
                format!("{gsps:.2} G"),
                tr!(app_perf_steps_hover),
            );
            // Amber while the budget is still CLIMBING: an unconverged budget is priced from
            // sparse readings, and every mis-sized settled dispatch this cycle happened in
            // exactly this state.
            Self::metric_row(
                ui,
                &tr!(app_perf_budget),
                level_value(
                    if p.fe_budget_ok[0] { 0 } else { 1 },
                    format!(
                        "{:.2e} {}",
                        p.fe_budget[0] as f64,
                        if p.fe_budget_ok[0] { "✔".to_string() } else { tr!(app_perf_budget_settling) }
                    ),
                ),
                tr!(app_perf_budget_hover),
            );
        }

        ui.separator();
        // Process memory (polled ~1 Hz) — deep reference builds have peaked at 2.3 GB in the
        // field with nothing on screen saying so. Amber past 3/4 of system RAM.
        let rss_lvl = match self.perf.mem_total {
            Some(total) if total > 0 && self.perf.mem_rss.saturating_mul(4) > total.saturating_mul(3) => 1u8,
            _ => 0,
        };
        Self::metric_row(
            ui,
            &tr!(app_perf_rss),
            level_value(
                rss_lvl,
                tr!(
                    app_perf_rss_value,
                    mb = commas(&(p.mem_rss >> 20).to_string()),
                    peak = commas(&(p.mem_peak >> 20).to_string())
                ),
            ),
            tr!(app_perf_rss_hover),
        );
        // Estimated GPU-resident bytes, assembled from the allocation sizes the app knows:
        // reference orbits + BLA trees (both views), the iteration G-buffer pair, the
        // chunk-state ping-pong while a walk holds one, and the present-gate hold snapshot.
        // An estimate — wgpu cannot portably report the driver's true figure — so it is
        // labeled as one and carries no annunciator.
        let gpu_est: u64 = {
            let mut b = 0u64;
            for vi in 0..2 {
                b += self.ref_cache[vi].orbit_len as u64 * 16;
                b += self.ref_cache[vi].bla.len() as u64 * 16;
                let (ss, res, _) = p.aa_last_key[vi];
                let tex =
                    (res[0] as u64 * ss.max(1) as u64) * (res[1] as u64 * ss.max(1) as u64) * 16;
                b += tex * 2; // iteration G-buffer pair (tex + aux)
                if p.chunk_pending[vi] || p.chunk_last_range[vi].is_some() {
                    let targets = if p.last_mode == 2 { 4 } else { 3 };
                    b += tex * 2 * targets; // state ping-pong, two sets
                }
                if p.hold_active[vi] {
                    b += tex * 2; // hold snapshot pair
                }
            }
            b
        };
        Self::metric_row(
            ui,
            &tr!(app_perf_gpu_est),
            format!("{} MB", commas(&(gpu_est >> 20).to_string())),
            tr!(app_perf_gpu_est_hover),
        );

        // Julia parameter the Julia / dual view renders, plus how much c-space the
        // whole Mandelbrot panel covers. When "c/panel" drops far below one Julia
        // pixel (≈ Julia span ÷ panel width), hovering still updates c but the Julia
        // looks static — expected at deep Mandelbrot zoom, not a freeze.
        if self.dual || self.julia_mode {
            ui.separator();
            let (jr, ji) = self.julia_c;
            // Grouped in fives exactly as the status bar's center and cursor are (`fmt_coord`:
            // `+0.16318 15194 00248`), so the same number reads the same in both places.
            Self::metric_row(ui, &tr!(app_perf_julia_re), fmt_coord(jr), tr!(app_perf_julia_re_hover));
            Self::metric_row(ui, &tr!(app_perf_julia_im), fmt_coord(ji), tr!(app_perf_julia_im_hover));
            if self.julia_pin.is_some() {
                Self::metric_row(
                    ui,
                    &tr!(app_perf_julia_c),
                    tr!(app_perf_pinned),
                    tr!(app_perf_pinned_hover),
                );
            }
            let c_per_panel = self.viewport.width_px * self.viewport.units_per_pixel.to_f64();
            Self::metric_row(
                ui,
                &tr!(app_perf_c_panel),
                format!("{c_per_panel:.3e}"),
                tr!(app_perf_c_panel_hover),
            );
        }

        ui.separator();
        Self::metric_row(
            ui,
            &tr!(app_perf_ref_recompute),
            format!("{} ms", commas(&format!("{:.2}", p.recompute_ms))),
            tr!(app_perf_ref_recompute_hover),
        );
        Self::metric_row(
            ui,
            &tr!(app_perf_recompute_rate),
            commas(&format!("{:.0}", p.recompute_per_s)),
            tr!(app_perf_recompute_rate_hover),
        );
        Self::metric_row(
            ui,
            &tr!(app_perf_builds_rate),
            commas(&format!("{:.0}", p.builds_per_s)),
            tr!(app_perf_builds_rate_hover),
        );
        Self::metric_row(
            ui,
            &tr!(app_perf_recompute_total),
            commas(&p.recompute_total.to_string()),
            tr!(app_perf_recompute_total_hover),
        );
    }
}
