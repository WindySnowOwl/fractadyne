//! Building the reference: the stripe and trap lanes, the orbit-length cap, the recompute worker and its pick-and-build pipeline (cache lookup, waits, the orbit builds, the series pre-step, the finish), reuse, the export reference worker, and the live reference fields with their BLA and series methods.

use super::*;

/// An export reference build on a worker thread ([`FractadyneApp::spawn_export_reference`]).
pub(crate) fn spawn_reference_build(inputs: RecomputeInputs) -> std::sync::mpsc::Receiver<RecomputeResult> {
    let (tx, rx) = std::sync::mpsc::channel();
    // Fire-and-forget deep-export reference build (see the live-path note above): if the caller
    // drops the returned `rx` (export canceled) the worker finishes and its send is discarded —
    // bounded, self-terminating, not a leak. NOTE for a future `fractadyne-render` extraction:
    // this raw `Receiver` + the `pub` `ExportPrep.rx` should be wrapped behind a method API
    // before crossing a crate boundary.
    spawn_named("fd-ref-export", move || {
        let _busy = crate::blinken::registry::busy(crate::blinken::registry::Role::Export);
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
    rx
}

impl FractadyneApp {
    /// Pick a reference point and compute its high-precision orbit for the current
    /// formula, arranging `Z₀`/`c` for Mandelbrot vs Julia mode. Returns the orbit,
    /// its length, and the chosen reference point (for the δ-offset).
    pub(crate) fn compute_reference(
        &self,
        center_bf: &[fractadyne_core::BigFloat; 2],
        span: (fractadyne_core::FloatExp, fractadyne_core::FloatExp),
        eff_iter: u32,
        precision: usize,
        julia: bool,
        ref_override: Option<[fractadyne_core::BigFloat; 2]>,
    ) -> (
        std::sync::Arc<Vec<[f32; 4]>>,
        u32,
        [fractadyne_core::BigFloat; 2],
        // With the masses' momentum, the reference's V samples (design/masses.md §17); else empty.
        std::sync::Arc<Vec<[f32; 4]>>,
    ) {
        let formula = self.fractal.formula_id();
        let (jcx, jcy) = self.julia_c;
        // A correct perturbation render is invariant to which valid in-view reference is
        // used; `ref_override` lets the validator force a specific reference (Phase 1.2).
        let rp = ref_override.unwrap_or_else(|| {
            fractadyne_core::best_reference(
                center_bf,
                [span.0, span.1],
                formula,
                julia,
                [jcx, jcy],
                eff_iter,
                precision,
            )
        });
        let zero = fractadyne_core::BigFloat::from_f64(0.0, precision);
        let (z0x, z0y, cx0, cy0) = if julia {
            (
                rp[0].clone(),
                rp[1].clone(),
                fractadyne_core::BigFloat::from_f64(jcx, precision),
                fractadyne_core::BigFloat::from_f64(jcy, precision),
            )
        } else {
            (zero.clone(), zero, rp[0].clone(), rp[1].clone())
        };
        // With masses, their orbit: a correction pass's pixels take the masses' term at every step,
        // so the reference they are perturbed from must too (design/masses.md §16 item 5), and with
        // their momentum its velocity (§17).
        let (o, l, v) = match self.masses_now() {
            Some(m) => {
                let (o, l, _, v, trace) = fractadyne_core::reference_orbit_masses_ovt(
                    &z0x, &z0y, &cx0, &cy0, formula, &m, eff_iter, precision, julia,
                );
                let v = fractadyne_gpu::masses_after_orbit(&o, v, &m, &trace);
                (o, l, v)
            }
            None => {
                let (o, l) = fractadyne_core::reference_orbit(
                    &z0x, &z0y, &cx0, &cy0, formula, eff_iter, precision,
                );
                (o, l, Vec::new())
            }
        };
        (std::sync::Arc::new(o), l, rp, std::sync::Arc::new(v))
    }

    /// Assemble an export request's reference fields by BORROWING the live view's resident
    /// reference, plus the iteration ceiling that reference can honestly support. `None` when the
    /// cache cannot serve this view, and the caller must build a fresh one.
    ///
    /// Everything here is a clone of an `Arc` or a small subtraction — no orbit build, no candidate
    /// scan, no BLA build. That is the entire point: this is what makes the autopilot probe cost
    /// nothing instead of a full bignum reference per evaluation.
    ///
    /// The rules below are the LIVE path's rules, deliberately, not simplified versions of them:
    ///
    /// - ⚠**The truncation clamp is `partial`-only.** A `partial` reference stopped at a cap
    ///   without escaping, so a pixel iterating past `orbit_len` rebases past the end of it into
    ///   df32-inaccurate territory and speckles. An ESCAPED-short reference must NOT be clamped:
    ///   those pixels escape rather than rebase, and clamping them collapses every late-escaping
    ///   BOUNDARY pixel to interior — a hard black border with no filament detail, which for the
    ///   probe would read as a huge fake `touches_interior` bonus exactly where it steers.
    /// - ⚠**BLA is speed, never correctness**, so a stale tree is DROPPED rather than rebuilt
    ///   (rebuilding is the cost we came here to avoid). Same staleness tests as the live path: a
    ///   tree built for this orbit, for a `dc_max` at least as large as this view needs, and — when
    ///   the active coloring bakes a parameter into the aggregate lane — for the current parameter.
    /// - SA is carried while this view is inside the radius its build validated it for
    ///   ([`series_fits`]): a dived-in view is, and a wider one is refused it, as the live frame is
    ///   ([`Self::drop_series_past_radius`]).
    pub(crate) fn live_ref_fields(
        &self,
        vp: &Viewport,
        julia: bool,
        eff_iter: u32,
        delta_exp: i32,
        precision: usize,
    ) -> Option<(RefFields, u32)> {
        let vi = (self.dual && julia) as usize;
        let vc = &self.ref_cache[vi];
        let rp = vc.ref_pt.as_ref()?;
        if vc.orbit_len == 0 || vc.orbit.is_empty() {
            return None; // cold start: nothing resident to borrow
        }
        // Nor one built for other values or masses than the view has now (`RefCache::ref_values`):
        // a frame drops such a reference before it draws (`drop_refs_of_other_values`), but an export
        // can be asked between a change and the next frame.
        if vc.ref_values != self.custom_reference_key() {
            return None;
        }
        // Same clamp the live renderer applies to its own dispatch — see the note above.
        let max_iter = partial_ref_cap(vc.partial, eff_iter, vc.orbit_len);
        if max_iter == 0 {
            return None;
        }
        let dx = fractadyne_core::ref_offset_mantissa(&vp.center_x, &rp[0], delta_exp, precision);
        let dy = fractadyne_core::ref_offset_mantissa(&vp.center_y, &rp[1], delta_exp, precision);
        // Keep the cached tree only while it is valid for THIS view; otherwise render without one.
        // The tree's lanes, which only floatexp builds: floatexp's statistics (B3).
        let aux_stale = aux_lanes_stale(
            self.coloring.orbit_stats(RenderMode::Floatexp),
            self.bla_lane_freq() as f32,
            self.bla_tail_alpha(),
            self.coloring.trap(),
            vc,
        );
        let need_log2 = Self::bla_dc_max(vp.gpu_scale().span_mantissa, delta_exp).log2();
        let bla_ok = !vc.bla.is_empty()
            && vc.bla_id == vc.orbit_id
            && need_log2 <= vc.bla_dc_max_log2 + 1.0e-6
            && !aux_stale;
        let (bla, bla_on) = if bla_ok {
            (vc.bla.clone(), 1)
        } else {
            (std::sync::Arc::new(Vec::new()), 0)
        };
        let sa_fits = vc.sa.skip == 0 || {
            let centre = [vp.center_x.clone(), vp.center_y.clone()];
            series_fits(vc.sa_log2_dc, series_log2_dc(&centre, rp, delta_exp, precision, vp.gpu_scale().span_mantissa))
        };
        Some((
            RefFields {
                ref_offset: RefOffset::from_df32(dx, dy),
                orbit: vc.orbit.clone(),
                orbit_len: vc.orbit_len,
                crit: vc.crit.clone(),
                sa: if sa_fits && self.shape_series_ok(vc.sa.skip, vc.sa_shape_ok) {
                    vc.sa
                } else {
                    fractadyne_core::SeriesSkip::NONE
                },
                rn: vc.rn,
                rn_bla: std::sync::Arc::new(Vec::new()),
                bla,
                bla_on,
                masses_v: vc.masses_v.clone(),
            },
            max_iter,
        ))
    }

    /// Build the BLA tree (GPU-flattened) for a Mandelbrot deep view, or `None` when BLA
    /// doesn't apply (disabled, not floatexp/Mandelbrot/non-Julia, or an aux coloring method
    /// that BLA would skip). `dx`/`dy` are the reference-offset mantissas and `span_mantissa`
    /// the view span — both scaled by `2^delta_exp` — used for the worst-case `|δc|`.
    /// Whether BLA applies to this render (deep floatexp `z^d + c`, non-Julia, non-aux coloring).
    pub(crate) fn bla_eligible(&self, mode: RenderMode, julia: bool) -> bool {
        // Accumulated statistics block iteration-skipping — EXCEPT those whose per-BLA-node
        // aggregate is folded on each skip (GPU-validated: the fold render matches the full render),
        // which ride BLA at full speed instead of paying full floatexp iterations, and the final
        // angle, read off the final z, which BLA keeps (coloring plan B8: measured within a nudge of
        // a thousandth of a pixel in every floatexp view of the coloring matrix).
        let orbit_stats = self.coloring.orbit_stats(mode);
        // Statistics with a GPU-validated BLA-skip fold: orbit-trap (all trap types — the `agg_trap`
        // lane is built for the live trap), triangle-inequality (reference-intrinsic aggregate),
        // and stripe-average (Σ stripe terms — freq-specific). The trap-type/frequency the aggregate
        // was built with is tracked so the tree rebuilds when the slider changes (see build_params).
        self.render_cfg.use_bla
            && mode.is_floatexp()
            && !julia
            && self.fractal.caps().bla
            && orbit_stats.rides_bla()
    }

    /// The series approximation view `vi`'s live frames apply: the reference's own, when the view
    /// runs the series (`do_sa`) or the reference is a SHORT ESCAPER — the deep-exterior case a BLA
    /// view runs it for anyway (`sa_short_escaper`: it seeds δz past an early-iteration glitch) —
    /// else none.
    ///
    /// ⭐Decided by the REFERENCE: from the ask it was built for (`orbit_iter`), as `finish_reference`
    /// decided whether to compute the series at all, not from this frame's ask. The live rule read
    /// the frame's `ref_build_iter`, which falls with the depth on a zoom out — crash-1792627197
    /// (2026-10-21), a Home glide from 2^248: the escaped 298,416-sample reference carried a
    /// 298,404-iteration skip, the moving ask fell below twice the orbit (592,562 → 490,875), the
    /// rule dropped the skip, and every pixel went from ~70 iterations to ~300,000 in one pass sized
    /// on the skip's budget. A per-frame check could only ever turn the series OFF (a reference
    /// built without it carries none) and the series stays valid at any ask (`shader_series`
    /// handles an ask below the skip), so it bought nothing but the flip.
    ///
    /// ⚠Valid at any ASK, not at any RADIUS: a view wider than the one its build validated it for
    /// is refused it before this is asked ([`Self::drop_series_past_radius`]), and the flip that
    /// makes is caught by [`series_collapse`] like any other.
    pub(crate) fn live_series(&self, vi: usize, mode: RenderMode, julia: bool, do_sa: bool) -> fractadyne_core::SeriesSkip {
        let rc = &self.ref_cache[vi];
        let short_escaper = self.bla_eligible(mode, julia)
            && self.fractal.caps().series_approximation
            && !rc.partial
            && short_escaper_ask(rc.orbit_len, rc.orbit_iter);
        if (do_sa || short_escaper) && self.shape_series_ok(rc.sa.skip, rc.sa_shape_ok) {
            rc.sa
        } else {
            fractadyne_core::SeriesSkip::NONE
        }
    }

    /// Whether a series of `skip` may seed this frame: any, unless the frame accumulates the orbit's
    /// shape, whose prefix fold holds only while every pixel stays within a BLA step's radius of the
    /// reference (`fractadyne_core::shape_series_cap`; `shape_ok`, `RefCache::sa_shape_ok`): a
    /// reference built for another method can carry a longer one, which the frame then goes without
    /// (BLA alone) until the next build.
    pub(crate) fn shape_series_ok(&self, skip: u32, shape_ok: bool) -> bool {
        skip == 0 || self.coloring.color_method != crate::ColorMethod::OrbitShape || shape_ok
    }

    /// ⭐THE SERIES RADIUS. Drops view `vi`'s series when this view (`centre`, `span_mantissa` ×
    /// 2^`delta_exp`) asks more of it than its build validated ([`series_fits`]), and says whether
    /// it did. A series is walked for one radius (`sa_log2_max_dc`: the reference's offset plus the
    /// half-diagonal) and travels with its reference; the BLA tree is rebuilt when a zoom-out
    /// outgrows it, but nothing re-checked the series, and one rebuild at a time cannot keep up with
    /// a fast zoom-out at depth (~1.1 s a reference at 2^1663: 40 octaves of a Home glide).
    ///
    /// 2026-10-26, the Home glide from 2^1663 on the RTX 3080 (nvlddmkm 153): every frame applied
    /// the 2^1663 series (skip 115,914 of 116,901) to views up to 38 octaves wider. Outside its
    /// radius the seed is wrong: every pixel escaped, each walk read 0.9 ms for 3.46e10 nominal
    /// steps, and the budget sat at its ceiling on a picture that was wrong. Near 2^1625 one
    /// 68,758-iteration tail pass on that budget ran past a second, and the device was lost 3 s
    /// later. The share the budget was measured on never moved (the series never left), so
    /// [`series_collapse`] could not see it. Dropped, the series' share
    /// jumps and the collapse holds this frame and sends the budget back to the bootstrap, where
    /// the honest readings re-climb it. A fresh series comes with the next reference (the zoom-out
    /// rebuild, `bla_out_of_range`) or, for the same orbit, through its no-op install.
    pub(crate) fn drop_series_past_radius(
        &mut self,
        vi: usize,
        centre: &[fractadyne_core::BigFloat; 2],
        delta_exp: i32,
        precision: usize,
        span_mantissa: fractadyne_core::SpanMantissa,
    ) -> bool {
        let vc = &self.ref_cache[vi];
        let Some(rp) = vc.ref_pt.as_ref().filter(|_| vc.sa.skip > 0) else {
            return false;
        };
        let asks = series_log2_dc(centre, rp, delta_exp, precision, span_mantissa);
        let (skip, built) = (vc.sa.skip, vc.sa_log2_dc);
        if series_fits(built, asks) {
            return false;
        }
        let vc = &mut self.ref_cache[vi];
        vc.sa = fractadyne_core::SeriesSkip::NONE;
        vc.sa_log2_dc = f64::NEG_INFINITY;
        let n = &mut self.perf.series_drops[vi.min(1)];
        *n += 1;
        let line = format!(
            "series past its radius v{vi}: skip {skip} validated to |δc| 2^{built:.2}, this view asks 2^{asks:.2} \
             ({:+.2} octaves) — dropped (drop {n} this session)",
            asks - built,
        );
        if n.is_power_of_two() {
            crate::diag::log_line("render", &line);
        } else if crate::diag::trace_on("ref") {
            crate::diag::trace("ref", line);
        }
        true
    }

    /// A [`series_collapse`] on view `vi`: its budget becomes unmeasured, as at an arithmetic-mode
    /// switch (the pacer's memory and the moving scale with it), and `share` becomes the regime the
    /// next readings measure. Always logged: a collapse is a near miss of the lethal band.
    pub(crate) fn series_collapse_reset(&mut self, vi: usize, share: f32, skip: u32) {
        let vb = vi.min(1);
        let (cur, was) = (self.perf.fe_budget[vb], self.perf.series_share[vb]);
        let skip_was = was.map_or(self.perf.last_sa_skip_v[vb], |(_, s)| s);
        self.perf.fe_budget[vb] = 0;
        self.perf.fe_budget_ok[vb] = false; // tiling re-arms once re-converged
        self.perf.motion_step_last[vb] = 0;
        self.perf.motion_work_last[vb] = 0;
        self.reset_moving_scale(vb);
        self.perf.pin_frames_last[vb] = 0;
        self.perf.series_share[vb] = Some((share, skip));
        crate::diag::log_line(
            "render",
            &format!(
                "series collapse v{vi}: skip {skip_was} → {skip}, the pixels' share of the iterations {:.2e} → {share:.2e} \
                 — budget {:.3e} → unmeasured (bootstrap {:.3e}); this frame holds",
                was.map_or(0.0, |(s, _)| s),
                cur as f64,
                self.perf.bootstrap_steps(vb) as f64,
            ),
        );
    }

    /// Conservative worst-case `|δc|` (absolute, `·2^delta_exp`) for any pixel a reference serves:
    /// the view half-diagonal plus the drift the reference stays valid over (recomputed past ~1.5
    /// spans). Deliberately **independent of the current center offset**, so the BLA tree built
    /// with it is valid for every pixel across pans within one reference — letting it be cached per
    /// `orbit_id` instead of rebuilt each frame. A larger `dc_max` only shrinks the skip radii
    /// (safer, never wrong); the few skips lost vs. a per-frame-tight bound are bought back many
    /// times over by not rebuilding the tree every frame.
    pub(crate) fn bla_dc_max(span_mantissa: fractadyne_core::SpanMantissa, delta_exp: i32) -> fractadyne_core::FloatExp {
        let diag = (span_mantissa.x * span_mantissa.x + span_mantissa.y * span_mantissa.y).sqrt();
        fractadyne_core::FloatExp::from_f64((2.5 * diag).max(1e-300)).mul_pow2(delta_exp as f64)
    }

    /// Build the BLA tree (GPU-packed) for a reference orbit + worst-case `|δc|`. `None` if BLA
    /// produced no usable levels. Eligibility (`bla_eligible`) is the caller's gate.
    pub(crate) fn build_bla(
        &self,
        orbit: &[[f32; 4]],
        dc_max: fractadyne_core::FloatExp,
    ) -> Option<std::sync::Arc<Vec<[f32; 4]>>> {
        // None with the masses' momentum (design/masses.md §17): its state is four-dimensional, and its
        // V samples go where a tree would (`RefCache::masses_v`).
        if self.masses_now().is_some_and(|m| m.momentum() != 0.0) {
            return None;
        }
        let formula = self.fractal.formula_id();
        let power = fractadyne_core::formula::power(formula);
        let eps = crate::tunables::cost().bla_eps;
        let aux = aux_agg_from_orbit(
            orbit,
            self.bla_lane_freq(),
            self.bla_tail_alpha(),
            self.coloring.trap(),
            self.coloring.outline_for(self.coloring.trap()),
            power,
        );
        // With masses, their step's tree (design/masses.md §16): the cached reference is theirs (one
        // for other values is dropped before a frame draws, `drop_refs_of_other_values`), and so is
        // its orbit id, which the tree's cache is keyed on.
        let tree = match self.masses_now() {
            Some(m) => fractadyne_core::bla_tree_masses_gpu(orbit, dc_max, eps, aux, formula, &m),
            None => fractadyne_core::bla_tree_gpu(orbit, dc_max, eps, aux, formula),
        };
        if tree.is_empty() {
            return None;
        }
        Some(std::sync::Arc::new(tree))
    }
}
