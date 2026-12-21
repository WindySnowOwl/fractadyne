//! Export requests: the BLA aux words, the export reference inputs, whether the live reference can serve, the view thumbnail, the export reference workers, and `current_export_request*`.

use super::*;

impl FractadyneApp {
    /// Build an export request for a given viewport + Julia flag at the export
    /// resolution. Recomputes a fresh reference orbit (deep) without touching the live
    /// cache. Height is derived from the viewport's aspect (square pixels).
    pub(crate) fn current_export_request_for(
        &self,
        vp: &Viewport,
        julia: bool,
    ) -> fractadyne_gpu::ExportRequest {
        self.build_export_request(vp, julia, RefSource::Fresh)
    }

    /// ⭐The autopilot's steering-probe request: identical to [`current_export_request_for`] except
    /// that it BORROWS the live view's resident reference instead of building a fresh one.
    ///
    /// The probe renders a 56x56 field of the CURRENT view to decide where to zoom next, and it ran
    /// through the export builder — which sets `orbit_len_cap: u32::MAX` ("full appetite") and then
    /// runs `recompute_worker` SYNCHRONOUSLY inside `update()`. Measured: 882 `building reference
    /// [export]` builds on the main thread during one dive, frames CPU-bound at body 200-639 ms
    /// against 1-2 ms of GPU wait, ~5 s per decade of dive — and the frame-cost controller STARVED
    /// rather than stressed (peak measured iterate 42.9 ms against a 900 ms band), because the GPU
    /// never gets a large dispatch while the main thread is doing bignum.
    ///
    /// Borrowing is not an approximation: `autopilot_step` runs before the central panel draws, so
    /// `ref_cache[0]` holds the reference the last displayed frame used, paired with the current
    /// viewport — exactly the pairing a "where is the detail on screen" heuristic wants. It also
    /// inherits the live path's truncation clamp, so the probe scores the picture the user is
    /// actually looking at.
    pub(crate) fn autopilot_probe_request(
        &self,
        vp: &Viewport,
        julia: bool,
    ) -> fractadyne_gpu::ExportRequest {
        self.build_export_request(vp, julia, RefSource::Live)
    }

    /// Whether [`Self::autopilot_probe_request`] for `vp` is served without building a reference:
    /// the view needs none, or the live view's resident one serves it. The builder's own two
    /// questions (`render_mode`, `live_ref_fields`), so the answer cannot drift from what it does.
    /// Asked first where its fallback would be wrong: a full-depth bignum build, synchronous, on
    /// the calling thread (the method sheet's cells, `ui::sheet_render`).
    pub(crate) fn live_reference_serves(&self, vp: &Viewport, julia: bool) -> bool {
        self.render_mode(self.fractal, julia, vp.magnification()).is_direct()
            || self.live_ref_fields(vp, julia, self.export_eff_iter(vp, julia), vp.gpu_scale().delta_exp, vp.precision).is_some()
    }

    /// As [`current_export_request_for`], but reuse a `precomputed` reference recompute when it was
    /// built for this exact frame (matching iteration count + precision) — the tour pipeline
    /// computes frame N+1's reference on a worker while frame N renders. A stale/absent precompute
    /// falls back to a synchronous `recompute_worker`, which is always correct.
    pub(crate) fn current_export_request_with_ref(
        &self,
        vp: &Viewport,
        julia: bool,
        precomputed: Option<RecomputeResult>,
    ) -> fractadyne_gpu::ExportRequest {
        self.build_export_request(
            vp,
            julia,
            precomputed.map_or(RefSource::Fresh, |r| RefSource::Precomputed(Box::new(r))),
        )
    }

    /// The coarse-preview probe's request: this exact reference, no matching, no fallback —
    /// see [`RefSource::ProbeOnly`]. The caller MUST clamp `max_iter` to the orbit length.
    pub(crate) fn current_export_request_probe(
        &self,
        vp: &Viewport,
        julia: bool,
        res: RecomputeResult,
    ) -> fractadyne_gpu::ExportRequest {
        self.build_export_request(vp, julia, RefSource::ProbeOnly(Box::new(res)))
    }

    /// The iteration count an export request for `vp` asks for (before `partial_ref_cap`, which only
    /// a reference that stops short can apply): the auto-iter zoom cap, or the configured count
    /// verbatim when auto-iter is off. Split out of `build_export_request` so ADMISSION PRICING —
    /// the glitch corrector prices its front reference build with this before paying for it —
    /// can never drift from what the builder actually asks.
    pub(crate) fn export_eff_iter(&self, vp: &Viewport, julia: bool) -> u32 {
        if self.render_cfg.auto_iter {
            // Cap at the zoom-appropriate count (boosted by the live adaptive budget — see
            // `export_auto_iter_cap`): avoids noise from over-resolving sub-pixel dust, and keeps
            // the export fast/responsive.
            vp.recommended_max_iter(self.render_cfg.max_iter)
                .min(self.export_auto_iter_cap(vp.log2_magnification(), julia))
        } else {
            // Auto-iter OFF is an explicit instruction — honor the count verbatim (must stay in
            // lock-step with `export_reference_inputs_for` above). Capping it silently rendered
            // deep validation-corpus locations interior-black (their structure escapes above the
            // cap) while Fraktaler-3 used the full count — breaking the corpus contract of "same
            // iterations, both apps".
            self.render_cfg.max_iter
        }
    }

    /// The cycle a Julia view's inside settles onto, when the inside is colored by its basins
    /// (coloring plan D4): found once per Julia constant and degree (`fractadyne_core::cycle`), the
    /// point measured against the cycle's farthest from its barycenter (pauldelbrot's choice: the
    /// count's bands then run one way through every pool). The parameter plane, a family that is not
    /// `z^d + c`, or a constant with no attracting cycle get a basin of period 0, which colors the
    /// inside one color (`fractadyne_gpu::Basin`). `None` when the inside is not the basins.
    pub(crate) fn basin_for(&self, julia: bool) -> Option<fractadyne_gpu::Basin> {
        if self.coloring.interior_of(self.coloring.color_method) != crate::InteriorMode::Basin {
            return None;
        }
        let none = fractadyne_gpu::Basin {
            point: [0.0, 0.0],
            period: 0,
            log2_multiplier: 0.0,
            degree: 2,
            plane: false,
        };
        // `z^d + c`: the families the series approximation covers (Mandelbrot, Multibrot 3-8), and
        // without masses, which move the cycle the CPU would find for the plain step (design/masses.md
        // §11), and whose plane has no period walk (the shader's `period_walk_on`).
        if !self.fractal.caps().series_approximation || self.masses_now().is_some() {
            return Some(none);
        }
        let d = fractadyne_core::formula::power(self.fractal.formula_id());
        // The parameter plane (D4 point 4): each pixel's own cycle, which the period's walk finds.
        if !julia {
            return Some(fractadyne_gpu::Basin::plane(d));
        }
        let key = (self.julia_c.0.to_bits(), self.julia_c.1.to_bits(), d);
        if let Some((k, b)) = self.basin_cache.borrow().as_ref() {
            if *k == key {
                return *b;
            }
        }
        let b = fractadyne_core::cycle::attracting_cycle([self.julia_c.0, self.julia_c.1], d, 200_000, 256).map(|cy| {
            let n = cy.points.len() as f64;
            let (bx, by) = cy.points.iter().fold((0.0, 0.0), |s, p| (s.0 + p[0] / n, s.1 + p[1] / n));
            let point = *cy
                .points
                .iter()
                .max_by(|a, b| (a[0] - bx).hypot(a[1] - by).total_cmp(&(b[0] - bx).hypot(b[1] - by)))
                .expect("a cycle has a point");
            fractadyne_gpu::Basin {
                point,
                period: cy.period() as u32,
                log2_multiplier: cy.log2_multiplier,
                degree: d,
                plane: false,
            }
        });
        let b = Some(b.unwrap_or(none));
        *self.basin_cache.borrow_mut() = Some((key, b));
        b
    }

    /// The masses every frame iterates with (design/masses.md), live and exported, at any depth: the
    /// session's, while one moves an orbit and the fractal takes them ([`FractalKind::takes_masses`]);
    /// else `None`, the fractal's own step bit for bit. A live frame with them is priced at their
    /// cost in the band's own steps ([`Self::trap_price`], `fractadyne_gpu::masses_step_weight`) and
    /// walks in iteration windows like any resumable frame ([`Self::resumable`]; design/masses.md §14).
    /// With a motion, the masses where it has them at its time ([`Self::masses_moved`], design §18),
    /// never with a motion of their own.
    pub(crate) fn masses_now(&self) -> Option<fractadyne_core::masses::Masses> {
        if !self.fractal.takes_masses() {
            return None;
        }
        self.masses_moved()
            .filter(fractadyne_core::masses::Masses::active)
    }

    /// The fractal's capabilities as the view has them now (design/masses.md §11, §15): its own
    /// (`FractalKind::caps`), with the distance estimate, the minibrot finder and the feature solvers
    /// off while masses move the orbits (no derivative is carried, and the plain set's features are not
    /// this picture's). Every control that asks those three asks this, and gives the reason
    /// [`Self::no_derivative_reason`] or `masses_no_solver` when the masses, not the family, are why.
    pub(crate) fn caps_now(&self) -> fractadyne_core::formula::FormulaCaps {
        let mut caps = self.fractal.caps();
        if self.masses_now().is_some() {
            caps.distance_estimate = false;
            caps.nucleus_finder = false;
            caps.feature_solvers = false;
        }
        caps
    }

    /// Why there is no distance estimate here, for a control it grays out: the masses where the family
    /// has one, else the family.
    pub(crate) fn no_derivative_reason(&self) -> String {
        if self.fractal.caps().distance_estimate {
            tr!(masses_no_derivative)
        } else {
            tr!(
                coloring_needs_derivative,
                family = self.fractal.display_name()
            )
        }
    }

    /// The early stop for a view's inside pixels (coloring plan D4 point 3): a Julia view's cycle point
    /// and the radius within which an orbit is settled (`fractadyne_core::cycle::stop_radius`), for an
    /// inside that needs nothing more from the orbit: one color (Solid, or the method's own when it is
    /// not the trap's) or the basins (the shader stops only once their count is read). `None` on the
    /// parameter plane, for another family, a constant that attracts none, a radius below what f32
    /// resolves about the point, an inside that reads the rest of the orbit, a frame that holds the
    /// trap but for the basins (a recolor preview could show it), and with `CYCLE_STOP` 0. Found once
    /// per constant and degree.
    pub(crate) fn cycle_stop_for(&self, julia: bool) -> Option<[f64; 3]> {
        use fractadyne_core::coloring::{InteriorShading, Stat};
        // Not with masses: the cycle and its radius are the plain step's (`attracting_cycle` iterates
        // z^d + c), and the masses move it, so a pixel passing through the plain cycle's disk would be
        // stopped as the inside (design/masses.md §11, §14).
        if !julia
            || crate::tunables::cost().cycle_stop != 1
            || !self.fractal.caps().series_approximation
            || self.masses_now().is_some()
        {
            return None;
        }
        let m = self.coloring.color_method;
        let shading = self.interior_shading_for(m);
        let settled_is_enough = match shading {
            InteriorShading::Solid | InteriorShading::Basin => true,
            InteriorShading::Method => m != crate::ColorMethod::OrbitTrap,
            _ => false,
        };
        let holds_trap = self
            .coloring
            .orbit_stats(RenderMode::Direct)
            .has(Stat::Trap);
        if !settled_is_enough || (holds_trap && shading != InteriorShading::Basin) {
            return None;
        }
        let d = fractadyne_core::formula::power(self.fractal.formula_id());
        let key = (self.julia_c.0.to_bits(), self.julia_c.1.to_bits(), d);
        if let Some((k, s)) = self.cycle_stop_cache.borrow().as_ref() {
            if *k == key {
                return *s;
            }
        }
        let c = [self.julia_c.0, self.julia_c.1];
        let s = fractadyne_core::cycle::attracting_cycle(c, d, 200_000, 256).and_then(|cy| {
            let r = fractadyne_core::cycle::stop_radius(&cy, c, d, Self::CYCLE_STOP_CAP)?;
            let a = cy.points[0];
            (r >= 1.0e-5 * a[0].hypot(a[1]).max(1.0)).then_some([a[0], a[1], r])
        });
        *self.cycle_stop_cache.borrow_mut() = Some((key, s));
        s
    }

    /// The early stop's largest radius (coloring plan D4 point 3): `stop_radius` halves from it until the
    /// period's map sends the disk into a smaller copy of itself.
    const CYCLE_STOP_CAP: f64 = 1.0e-2;

    /// The shared body of the three request builders above; `src` selects where the reference comes
    /// from and changes NOTHING else.
    pub(crate) fn build_export_request(
        &self,
        vp: &Viewport,
        julia: bool,
        src: RefSource,
    ) -> fractadyne_gpu::ExportRequest {
        let width = self.export.width.max(1);
        // height from aspect: span_y/span_x = height_px/width_px (the scale cancels).
        let height = ((width as f64) * vp.height_px / vp.width_px).round().max(1.0) as u32;
        let mag = vp.magnification(); // saturates to ∞ past 1e308×; fine for the mode compares
        let eff_iter = self.export_eff_iter(vp, julia);
        let mode = self.render_mode(self.fractal, julia, mag);
        let precision = vp.precision; // maintained by the viewport; valid at any depth
        let (cx, cy) = vp.center_f64();
        let scale = vp.gpu_scale();
        let delta_exp = scale.delta_exp;

        // Reference orbit + series-approximation + BLA — the slow bignum bundle, computed via the
        // shared `recompute_worker` (same code the live view + the pipelined tour path use, so all
        // three produce byte-identical references). Split timings recorded for `--profile`.
        // Iteration ceiling: lowered only to a PARTIAL reference's last sample (`partial_ref_cap`),
        // by `live_ref_fields` for a borrowed reference and below for a built one.
        let mut req_max_iter = eff_iter;
        let probe = matches!(src, RefSource::ProbeOnly(_));
        let RefFields {
            ref_offset,
            orbit,
            orbit_len,
            crit,
            sa,
            rn,
            rn_bla,
            bla,
            bla_on,
            masses_v,
        } = if !mode.is_direct() {
            // ⭐Borrowed live reference: no bignum, and no `prof.set` (the probe fires many times a
            // second and would otherwise clobber the `--profile` breakdown of the real render).
            // `None` = the cache cannot serve this view, so fall through to a fresh build.
            match match src {
                RefSource::Live => self.live_ref_fields(vp, julia, eff_iter, delta_exp, precision),
                _ => None,
            } {
                Some((fields, capped_iter)) => {
                    req_max_iter = capped_iter;
                    fields
                }
                None => {
                    // ⚠A `Live` request that lands here re-arms the very stall this exists to remove
                    // (cold start, after `invalidate_refs`, or the direct->perturbation crossover of a
                    // dive). Say so: the fallback's own breadcrumb reads `building reference [export]`,
                    // which is indistinguishable from a real export - and counting those crumbs is how
                    // this regression was measured in the first place. An unmeasurable fallback is how
                    // it would come back unnoticed.
                    if matches!(src, RefSource::Live) {
                        crate::diag::breadcrumb(
                            "autopilot probe: no resident reference to borrow - falling back to a fresh main-thread build".to_string(),
                        );
                    }
                    // Reuse the precomputed reference only if it was built for this exact frame's
                    // iteration count + precision; otherwise (stale, or none) compute it now.
                    // Fallback is always safe.
                    let res = match src {
                        RefSource::Precomputed(r)
                            if precomputed_matches(
                                &r,
                                eff_iter,
                                precision,
                                self.bla_aux(),
                                self.custom_reference_key(),
                                self.export_fresh_reference_inputs(vp, julia)
                                    .is_none_or(|i| i.do_sa),
                            ) =>
                        {
                            *r
                        }
                        RefSource::ProbeOnly(r) => *r,
                        _ => {
                            let inputs = self
                                .export_fresh_reference_inputs(vp, julia)
                                .expect("a perturbation view has reference inputs");
                            // A `--render` may have started exactly this build before the window
                            // existed (`start_early_cli_reference`).
                            // Otherwise on a worker, waited for with liveness stamped (a deep build
                            // takes minutes, and that is not a hang) — and an orbit for this view
                            // that lands in the cache meanwhile, a render farm's, is taken
                            // (`wait_reference_watching`, watching with the same request).
                            let watch = self.export_fresh_reference_inputs(vp, julia);
                            take_early_reference(&inputs).unwrap_or_else(|| build_reference_watching("fd-ref-export", inputs, watch))
                        }
                    };
                    self.prof.set(profile::ProfSetup {
                        reference_ms: res.ref_ms,
                        series_ms: res.series_ms,
                        bla_ms: res.bla_ms,
                    });
                    // The tour's frame line says where this frame's reference came from.
                    self.note_ref_source(&res);
                    // ⭐A reference that stopped short of the ask without escaping (the card's orbit
                    // limit, `--set ORBIT_LEN_CAP`) caps the render at its last sample, as the live
                    // view caps its own (`partial_ref_cap`): past it the shader's rebase drew false
                    // escapes inside minibrots. The coarse-preview probe is capped by its caller as
                    // well, and fires too often to log.
                    req_max_iter = partial_ref_cap(res.partial, eff_iter, res.orbit_len);
                    if req_max_iter < eff_iter && !probe {
                        crate::diag::log_line(
                            "ref",
                            &format!(
                                "export: the reference stopped at {} samples without escaping (the orbit \
                                 length limit) - iterations capped at {req_max_iter} of {eff_iter}",
                                res.orbit_len
                            ),
                        );
                    }
                    assemble_ref_fields(vp, precision, delta_exp, res)
                }
            }
        } else {
            RefFields::default()
        };

        let cxh = cx as f32;
        let cyh = cy as f32;
        let center = [cxh, cyh, (cx - cxh as f64) as f32, (cy - cyh as f64) as f32];
        let (jcx, jcy) = self.julia_c;
        let jcxh = jcx as f32;
        let jcyh = jcy as f32;
        let julia_c = [jcxh, jcyh, (jcx - jcxh as f64) as f32, (jcy - jcyh as f64) as f32];
        let (lut, lut_smooth) = self.active_lut();
        // The effective render manifest: kept globally for crash reports (D1.3) and printed
        // under the `req` trace category. This is the record that killed F8 — it states what
        // a render was *actually* asked to do, not what the caller believed.
        let manifest = format!(
            "mode={} iter={eff_iter} orbit_len={orbit_len} sa_skip={} bla_on={bla_on} \
             delta_exp={delta_exp} span_m=({:.6e},{:.6e}) ref_off={:?} prec={precision} \
             size={width}x{height} ss={}",
            mode.to_u32(),
            sa.skip,
            scale.span_mantissa.x,
            scale.span_mantissa.y,
            ref_offset,
            self.export.ss.max(1),
        );
        crate::diag::set_manifest(manifest.clone());
        crate::diag::trace("req", manifest);

        fractadyne_gpu::ExportRequest {
            basin: self.basin_for(julia),
            cycle_stop: self.cycle_stop_for(julia),
            // At any depth, the coarse-preview probe's too (its reference is the live view's, which
            // carries them: design/masses.md §14).
            masses: self.masses_now(),
            width,
            height,
            work_budget: None, // default export tile budget; the tour path overrides per frame
            pass_ms: None,
            tile_px_max: None,
            // The view's rotation (design/view-rotation.md).
            rotation: vp.rotation,
            // Measured by the render when the counts can run that high (coloring plan D2).
            count_base: fractadyne_gpu::CountBase::Auto,
            jitter: [0.0, 0.0],
            ss: self.export.ss.max(1),
            span_mantissa: scale.span_mantissa,
            center,
            ref_offset,
            delta_exp,
            sa_skip: usable_sa_skip(sa.skip, req_max_iter),
            glitch_on: 0, // enabled per-pass by the multi-reference correction path
            vignette: Default::default(), // set per-frame by the tour renderer; off for normal exports
            sa_a: sa.a,
            sa_a_exp: sa.a_exp,
            sa_b: sa.b,
            sa_b_exp: sa.b_exp,
            sa_c: sa.c,
            sa_c_exp: sa.c_exp,
            rn: renorm_uniform(rn.as_ref()),
            rn_bla,
            map: fractadyne_gpu::StripMap::default(), // the affine grid; `--render-expmap` sets a strip
            julia_c,
            orbit,
            orbit_len,
            crit,
            bla,
            bla_on,
            masses_v,
            max_iter: req_max_iter,
            mode: mode.to_u32(),
            formula: self.fractal.formula_id(),
            custom: self.custom_shader_for(self.fractal, julia),
            color_hook: self.color_hook_for(self.fractal),
            hook_params: self.coloring.hook.gpu_params(),
            wrap: self.coloring.wrap.gpu_id(),
            band_texture: self.coloring.band_texturing(),
            stat_layer: self.coloring.stat_layering(),
            stat_bump: self.coloring.stat_bumping(),
            stat_gloss: self.coloring.stat_glossing(),
            // The screen's fit, as the trap's palettes take the screen's window; an offline render
            // measures its own (`fit_layer_to_frame`).
            stat_fit: self.stat_fits_shown((self.dual && julia) as usize),
            stat_hist: Default::default(),
            steps: self.coloring.steps as f32,
            edge: self.effects.edge_shade(),
            grid: self.effects.grid_lines(self.coloring.rays),
            angle: self.coloring.angle_coloring(),
            relief: self.effects.relief_light(),
            julia: julia as u32,
            // WYSIWYG: a GUI export bakes in the live view's auto-normalized palette mapping when
            // it's active (headless CLI runs have no live range → always classic; `--normalize`
            // keeps its own exact two-pass path).
            cycle: self.export_map(julia).cycle,
            offset: self.export_map(julia).offset,
            norm_mode: self.export_map(julia).mode,
            norm_lo: self.export_map(julia).lo,
            equalize: self.export_map(julia).eq,
            palette_fade: fractadyne_gpu::PaletteFade::default(),
            aa_palette: self.palette_aa(),
            aa_sample: 0,
            lut,
            lut_smooth,
            light: self.effects.light as u32,
            light_angle: self.effects.light_angle.to_radians(),
            light_height: self.effects.light_height,
            de_on: self.effects.de as u32,
            de_strength: self.effects.de_strength,
            de_width: self.effects.de_width,
            de_phase: self.effects.de_phase,
            color_method: self.coloring.color_method.gpu_id(),
            // What the picture reads, without the deep G-buffer bundle (`export_orbit_stats`).
            orbit_stats: self.coloring.export_orbit_stats(mode),
            stripe_freq: self.coloring.stripe_freq,
            // The lane statistic's tail: the stripe's, or the orbit's shape's (F3).
            stripe_tail: self.coloring.lane_tail(self.coloring.color_method).0,
            stripe_tail_len: self.coloring.lane_tail(self.coloring.color_method).1,
            shape_kind: self.coloring.orbit_shape,
            trap_type: self.coloring.trap_type.gpu_id(),
            trap_place: self.coloring.trap().place,
            trap_in: self.coloring.trap().inside,
            outline: self.coloring.outline_gpu_for(self.coloring.trap()),
            trap_tail: self.coloring.trap().tail,
            aa_filter: 1,
            interior_col: self.interior_color(),
            // The chosen method's interior: an export never shows a preview.
            interior: self.interior_shade_for(self.coloring.color_method, (self.dual && julia) as usize),
        }
    }
}

/// Convert a live `MandelbrotParams` into an `ExportRequest` that renders the SAME view reusing
/// its already-computed reference orbit (no recompute) — lets the frame-timing harness render each
/// frame exactly as the live view would, without paying the reference cost twice.
pub(crate) fn params_to_request(p: &fractadyne_gpu::MandelbrotParams) -> fractadyne_gpu::ExportRequest {
    fractadyne_gpu::ExportRequest {
        width: p.resolution[0].max(1),
        height: p.resolution[1].max(1),
        work_budget: None,
        pass_ms: None,
        tile_px_max: None,
        rotation: p.rotation,
        basin: p.basin,
        cycle_stop: p.cycle_stop,
        masses: p.masses.clone(),
        masses_v: p.masses_v.clone(),
        // The live view stores its counts as they are (coloring plan D2, stage 1), and so does a
        // render of its frame.
        count_base: fractadyne_gpu::CountBase::Fixed(0),
        jitter: [0.0, 0.0],
        ss: p.ss.max(1),
        span_mantissa: p.span_mantissa,
        center: p.center,
        ref_offset: p.ref_offset,
        delta_exp: p.delta_exp,
        sa_skip: p.sa_skip,
        // Profiling measures cost, not color: the mapping never affects iterate time, so this
        // path stays on the classic linear map regardless of the session's setting.
        norm_mode: 0,
        norm_lo: 0.0,
        equalize: None,
        palette_fade: fractadyne_gpu::PaletteFade::default(),
        aa_palette: fractadyne_gpu::PaletteAa::Off,
        aa_sample: 0,
        glitch_on: 0,
        vignette: p.vignette,
        sa_a: p.sa_a,
        sa_a_exp: p.sa_a_exp,
        sa_b: p.sa_b,
        sa_b_exp: p.sa_b_exp,
        sa_c: p.sa_c,
        sa_c_exp: p.sa_c_exp,
        rn: p.rn,
        rn_bla: p.rn_bla.clone(),
        map: fractadyne_gpu::StripMap::default(),
        julia_c: p.julia_c,
        orbit: p.orbit.clone(),
        orbit_len: p.orbit_len,
        crit: p.crit.clone(),
        bla: p.bla.clone(),
        bla_on: p.bla_on,
        max_iter: p.max_iter,
        mode: p.mode,
        formula: p.formula,
        custom: None,
        // Profiling colors as the method does; `params_to_request_exact` carries the hook.
        color_hook: None,
        hook_params: [0.0; 4],
        wrap: p.wrap,
        band_texture: p.band_texture,
        stat_layer: p.stat_layer,
        stat_bump: p.stat_bump,
        stat_gloss: p.stat_gloss,
        stat_fit: p.stat_fit,
        // A worker's passes count nothing for the window (`twin::headless` drops the sink too).
        stat_hist: Default::default(),
        steps: p.steps,
        edge: p.edge,
        grid: p.grid,
        angle: p.angle,
        relief: p.relief,
        julia: p.julia,
        cycle: p.cycle,
        offset: p.offset,
        lut: p.lut.clone(),
        lut_smooth: p.lut_smooth,
        light: p.light,
        light_angle: p.light_angle,
        light_height: p.light_height,
        de_on: p.de_on,
        de_strength: p.de_strength,
        de_width: p.de_width,
        de_phase: p.de_phase,
        color_method: p.color_method,
        orbit_stats: p.orbit_stats,
        stripe_freq: p.stripe_freq,
        stripe_tail: p.stripe_tail,
        stripe_tail_len: p.stripe_tail_len,
        shape_kind: p.shape_kind,
        trap_type: p.trap_type,
        trap_place: p.trap_place,
        trap_in: p.trap_in,
        outline: p.outline.clone(),
        trap_tail: p.trap_tail,
        aa_filter: p.aa_filter,
        interior_col: p.interior_col,
        interior: p.interior.clone(),
    }
}

/// [`params_to_request`] for COLOR too, at sample position `jitter` (display pixels): the frame's
/// own normalization map, palette anti-aliasing and custom formula. What a supersampling sample
/// rendered on another device must use to fold into the live average (`gpu_worker`,
/// `design/multi-gpu-live.md` L2) — the profiling conversion keeps the linear map on purpose.
pub(crate) fn params_to_request_exact(p: &fractadyne_gpu::MandelbrotParams, jitter: [f32; 2]) -> fractadyne_gpu::ExportRequest {
    fractadyne_gpu::ExportRequest {
        norm_mode: p.norm_mode,
        norm_lo: p.norm_lo,
        equalize: p.equalize,
        aa_palette: p.aa_palette,
        aa_sample: p.aa_sample,
        custom: p.custom.clone(),
        color_hook: p.color_hook.clone(),
        hook_params: p.hook_params,
        wrap: p.wrap,
        band_texture: p.band_texture,
        stat_layer: p.stat_layer,
        stat_bump: p.stat_bump,
        stat_gloss: p.stat_gloss,
        steps: p.steps,
        jitter,
        ..params_to_request(p)
    }
}

impl FractadyneApp {

    /// Owned, `Send` inputs for the reference recompute of an **export** view (single view or one
    /// panel of the dual). Mirrors the live path's `RecomputeInputs`, but with export-appropriate
    /// choices: the orbit is built to exactly `eff_iter` (no live-style spare headroom), and the BLA
    /// `dc_max` is the per-frame-tight bound (no `×2` pan-reuse margin). `None` for the direct path
    /// (`mode == 1`), which iterates from 0 with no reference. Series approximation applies to the
    /// holomorphic polynomial families (Mandelbrot / Multibrot 3-8) with a non-aux coloring method.
    #[allow(clippy::too_many_arguments)] // TODO (hygiene stage 7c): fold into a reference-inputs struct
    /// What an export reference's BLA tree folds into its aggregate lanes now ([`BlaAux`]).
    pub(crate) fn bla_aux(&self) -> BlaAux {
        BlaAux {
            stripe_freq: self.bla_lane_freq(),
            stripe_tail_alpha: self.bla_tail_alpha(),
            trap: self.coloring.trap(),
        }
    }

    pub(crate) fn export_reference_inputs(
        &self,
        vp: &Viewport,
        julia: bool,
        mode: RenderMode,
        eff_iter: u32,
        precision: usize,
        span_mantissa: fractadyne_core::SpanMantissa,
        delta_exp: i32,
    ) -> RecomputeInputs {
        let bla_dc_max = self
            .bla_eligible(mode, julia)
            .then(|| Self::bla_dc_max(span_mantissa, delta_exp));
        // BLA subsumes SA: when a BLA tree is built for this render it skips the same initial
        // iterations the series seed would (measured: gpu-it 22→27 ms at 1e1105×), while the SA
        // coefficient pass is the DOMINANT deep build cost (~9.4 s of a ~10.8 s build at 1e1105×,
        // ~8× the whole build). So compute SA only when no BLA tree will exist for this view
        // (df32-pert mode 0, Multibrot, BLA off/aux-gated) — there it remains the only skip.
        let do_sa = (!mode.is_direct())
            && !julia
            && self.fractal.caps().series_approximation
            && !self.coloring.orbit_stats(mode).blocks_iter_skip()
            && self.render_cfg.series_approx
            && bla_dc_max.is_none();
        let aux = self.bla_aux();
        RecomputeInputs {
            origin: "export",
            blinken: (bl::NO_PANEL_ROLE, 0),
            center_bf: [vp.center_x.clone(), vp.center_y.clone()],
            span: vp.complex_span_fe(),
            span_mantissa,
            delta_exp,
            gpu_iter: eff_iter,
            orbit_len_cap: u32::MAX, // export: full appetite (only the device buffer bounds it)
            precision,
            julia,
            formula: self.fractal.formula_id(),
            custom: self.custom_reference_formula_for(self.fractal),
            masses: self.masses_now(),
            julia_c: self.julia_c,
            do_sa,
            bla_dc_max,
            stripe_freq: aux.stripe_freq,
            stripe_tail_alpha: aux.stripe_tail_alpha,
            trap: aux.trap,
            outline: self.coloring.outline_for(aux.trap),
            // ⭐⭐**MEASURED, and deliberately left OFF.** A GUI export could hand the worker the
            // live view's resident reference and EXTEND it instead of picking and building a
            // fresh one — `try_reuse_reference` does exactly that for the live path, and the
            // saving looked large because `pick_reference` is documented as ~7 s of a ~15 s
            // extreme-depth render.
            //
            // It is not, for an export. Measured by the `RefReuse` selftest case on a 200k-iter
            // orbit: **175 ms fresh vs 159 ms extend at 1e30x, 218 vs 195 at 1e100x** — about a
            // tenth of the REFERENCE build, which is itself a fraction of an export. The pick is
            // the only part reuse skips, and next to iterating 180,000 bignum steps it is small;
            // the 7-of-15-seconds case is one where the pick dominates, not a deep export.
            //
            // ⚠A fresh build is also the SIMPLER contract: an export then depends on nothing but
            // its own request, so a GUI export and a headless `--render` of the same location
            // cannot diverge. Buying ~10% of one phase is not worth giving that up.
            //
            // ⭐The plumbing and the gate both exist, so flipping this is a one-line experiment
            // with a check standing under it — see `selfcheck_reference_reuse`.
            reuse: None,
            stop_at: None,
            spawn_orbit_id: 0, // export never installs into a live cache
            nucleus: nucleus_pick_enabled(),
        }
    }

    /// Can the LIVE view lend its reference orbit for `vp`, right now, with no bignum work?
    ///
    /// ⭐Asks by CALLING `live_ref_fields`, the same function `build_export_request` will call,
    /// rather than by re-deriving its preconditions — a cheaper copy of that test would
    /// eventually disagree with it, and the failure mode is the one below.
    pub(crate) fn live_ref_can_serve(&self, vp: &Viewport, julia: bool) -> bool {
        let eff_iter = self.export_eff_iter(vp, julia);
        let delta_exp = vp.gpu_scale().delta_exp;
        self.live_ref_fields(vp, julia, eff_iter, delta_exp, vp.precision)
            .is_some()
    }

    /// Render the current view small, as a base64 PNG for embedding in a saved view.
    ///
    /// ⭐**Why a `.fdn` wants a picture.** A folder of deep locations is a folder of coordinate
    /// files that look identical; with a thumbnail the same folder becomes a catalog.
    ///
    /// ⛔⭐⭐**IT MUST NEVER BUILD A REFERENCE ORBIT.** The first version called
    /// `current_export_request_for`, which builds a FRESH one synchronously on the UI thread.
    /// At shallow depth that is milliseconds and invisible. At 9.98e60205× with 2,000,000
    /// iterations it is minutes of arbitrary-precision arithmetic, and the app goes
    /// "(Not Responding)" the moment you press Save .fdn — reported from a real session, and
    /// the deeper the view the more certain the hang, which is exactly backwards from where a
    /// user most wants their location saved.
    ///
    /// ⭐So it BORROWS the live view's already-resident orbit (`RefSource::Live`) — no bignum at
    /// all — and returns `None` rather than falling back to building one. ⚠⚠That fallback is
    /// inside `build_export_request` and is silent, so the guard has to happen BEFORE the call:
    /// `RefSource::Live` degrades to a fresh build when the cache cannot serve it.
    ///
    /// ⚠Unlike the Misiurewicz explorer's tiles, this KEEPS the live normalization. That code
    /// documents why a FOREIGN view must not wear the live palette mapping — but this is not a
    /// foreign view, it is the view itself, and the thumbnail's job is to look like the screen.
    pub(crate) fn render_view_thumbnail(
        &self,
        dev: &eframe::wgpu::Device,
        q: &eframe::wgpu::Queue,
    ) -> Option<String> {
        use std::sync::atomic::{AtomicBool, AtomicU32};
        let vp = self.viewport.clone();
        let julia = self.julia_mode;
        // Direct mode needs no reference at all; perturbation modes need one we can borrow.
        let mode = self.render_mode(self.fractal, julia, vp.magnification());
        if !mode.is_direct() && !self.live_ref_can_serve(&vp, julia) {
            crate::diag::log_line(
                "view",
                "thumbnail skipped: no resident reference to borrow, and building one here \
                 would freeze the UI",
            );
            return None;
        }
        let mut req = self.build_export_request(&vp, julia, RefSource::Live);
        req.width = crate::VIEW_THUMB_W;
        req.height = crate::VIEW_THUMB_H;
        // ⭐Supersampled: at 128×96 a deep view is mostly filigree, and one sample per texel
        // turns it into noise that is both uglier and (being noise) markedly larger as a PNG.
        req.ss = 2;
        let (sx, sy) = crate::contain_span(
            req.span_mantissa.x,
            req.span_mantissa.y,
            crate::VIEW_THUMB_W as f64,
            crate::VIEW_THUMB_H as f64,
        );
        req.span_mantissa = fractadyne_core::SpanMantissa::new(sx, sy);
        let progress = AtomicU32::new(0);
        let cancel = AtomicBool::new(false);
        let res = fractadyne_gpu::render_export(dev, q, &req, &progress, &cancel).ok()?;
        // ⚠`to_srgb8`, NOT `to_srgb8_dithered`. The dither exists to hide banding in a big
        // export; here it is per-pixel noise PNG cannot compress, and measured it made the
        // encoded thumbnail LARGER THAN RAW RGB.
        let bytes = fractadyne_export::to_srgb8(&res.pixels);
        let png = fractadyne_export::encode_png_rgba8(res.width, res.height, &bytes).ok()?;
        // ⚠A thumbnail that would dominate the file it rides in is not worth carrying.
        if png.len() > crate::VIEW_THUMB_MAX_BYTES {
            crate::diag::log_line(
                "view",
                &format!(
                    "thumbnail dropped: {} bytes exceeds the {}-byte cap",
                    png.len(),
                    crate::VIEW_THUMB_MAX_BYTES
                ),
            );
            return None;
        }
        Some(fractadyne_text::base64::encode(&png))
    }

    /// The reference-recompute inputs for an export view, or `None` for the direct path (`mode == 1`,
    /// no reference). Computes `mode` / `eff_iter` / `precision` / scale exactly as
    /// The auto-iter zoom cap for exports, scaled by the view's live adaptive `iter_boost`: a GUI
    /// export of a view whose live budget was raised (near-Misiurewicz dense fields escape past
    /// the cap's 256/octave slope — a capped export renders them interior-black, the "black
    /// export" of the 1.7e55× spar view) gets at least the iterations the SCREEN resolved.
    /// Headless CLI runs never adapt (boost stays 1.0), so `--render`/tour/corpus semantics are
    /// unchanged; still bounded by `recommended_max_iter`'s appetite at the call sites.
    fn export_auto_iter_cap(&self, log2mag: f64, julia: bool) -> u32 {
        // A TOUR render has no on-screen view to match, and no live probe ever runs, so the boost
        // stays 1.0 and this "match the screen" cap collapses to the bare `zoom_iter_cap` — the
        // very under-budget the live probe exists to correct. Measured: every deep frame of
        // tours/grand-tour.toml rendered FLAT at iter=82,627 (the cap at 1e94×) while the same
        // view resolves at 545k (maxiter=11 of 129,600 px). Offline video is exactly where the
        // full appetite matters, so the cap does not apply there.
        if self.render_cli.tour.is_some() {
            return u32::MAX;
        }
        let vi = (self.dual && julia) as usize;
        ((zoom_iter_cap(log2mag).max(256) as f64) * self.perf.iter_boost[vi]) as u32
    }

    /// [`current_export_request_with_ref`], so a result built from these inputs matches that frame's
    /// synchronous reference. Used by the tour pipeline to precompute the next frame's reference.
    pub(crate) fn export_reference_inputs_for(
        &self,
        vp: &Viewport,
        julia: bool,
        budget: IterBudget,
    ) -> Option<RecomputeInputs> {
        let log2mag = vp.log2_magnification();
        let mag = vp.magnification();
        let mode = self.render_mode(self.fractal, julia, mag);
        if mode.is_direct() {
            return None;
        }
        let eff_iter = if budget.auto_iter {
            vp.recommended_max_iter(budget.max_iter)
                .min(self.export_auto_iter_cap(log2mag, julia))
        } else {
            // Auto-iter OFF is an explicit instruction — honor the count verbatim. The cap is an
            // auto-mode nicety; applied here it silently rendered deep validation-corpus locations
            // interior-black (their structure escapes above the cap) while Fraktaler-3 used the
            // full count, breaking the corpus contract of "same iterations, both apps".
            budget.max_iter
        };
        let scale = vp.gpu_scale();
        Some(self.export_reference_inputs(vp, julia, mode, eff_iter, vp.precision, scale.span_mantissa, scale.delta_exp))
    }

    /// Kick off an export reference recompute on a worker thread, returning a channel to await it.
    /// The tour renderer spawns frame N+1's reference here while frame N renders on the GPU, then
    /// feeds the result to [`current_export_request_with_ref`]. `None` for the direct path.
    pub(crate) fn spawn_export_reference(
        &self,
        vp: &Viewport,
        julia: bool,
        budget: IterBudget,
    ) -> Option<std::sync::mpsc::Receiver<RecomputeResult>> {
        Some(spawn_reference_build(self.export_reference_inputs_for(vp, julia, budget)?))
    }

    /// [`Self::spawn_export_reference`], keeping the request to watch the orbit cache with while it
    /// builds ([`PendingReference::wait`]) — a tour's lookahead — and handed `reuse`, references it
    /// may take instead of building (the tour's deepest frame's, `scripting::DeepReference`, and in
    /// deepest-first order the deeper frames' already rendered, `scripting::RefChain`): the one
    /// [`pick_reuse`] chooses is taken where the reuse gates admit it for this view
    /// ([`try_reuse_reference`]: its point in the view, its precision enough) and extended where the
    /// view wants more iterations; a fresh one is built where none is admitted.
    pub(crate) fn spawn_export_reference_reusing(&self, vp: &Viewport, julia: bool, budget: IterBudget, reuse: &[&ReuseRef]) -> Option<PendingReference> {
        let watch = self.export_reference_inputs_for(vp, julia, budget);
        let known = watch.as_ref().and_then(cache_best);
        let mut inputs = self.export_reference_inputs_for(vp, julia, budget)?;
        if let Some(r) = pick_reuse(&inputs, reuse) {
            inputs = inputs.with_reuse(r.clone());
        }
        Some(PendingReference { rx: spawn_reference_build(inputs), watch, known })
    }
}
